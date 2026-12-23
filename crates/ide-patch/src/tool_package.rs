//! FBIP tool-type patch package: a directory with `installpatch.xml`, `packmetadata.xml`,
//! `readme.txt` and `replacement/` (the deployed service layout), plus its zip.

use crate::archive;
use crate::name::Stamp;
use crate::{ExportFile, ToolPackageMeta};
use std::collections::BTreeSet;
use std::io;
use std::path::{Path, PathBuf};

pub const REPLACEMENT: &str = "replacement";

const INSTALLPATCH: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<installpatch>\n    {0}\n</installpatch>\n";

const PACKMETADATA: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<packmetadata>\n  <canAppliedMiddleware>{canAppliedMiddleware}</canAppliedMiddleware>\n  <canAppliedDB>{canAppliedDB}</canAppliedDB>\n  <patchType>{patchType}</patchType>\n  <modifiedJavaClasses>{modifiedJavaClasses}</modifiedJavaClasses>\n  <description>{description}</description>\n  <modifiedModules>{modifiedModules}</modifiedModules>\n  <needRecreatedLoginJar>{needRecreatedLoginJar}</needRecreatedLoginJar>\n  <applyVersion>{applyVersion}</applyVersion>\n  <patchName>{patchName}</patchName>\n  <bugs>{bugs}</bugs>\n  <provider>{provider}</provider>\n  <patchPriority>{patchPriority}</patchPriority>\n  <patchVersion>{patchVersion}</patchVersion>\n  <dependInfo>{dependInfo}</dependInfo>\n  <canAppliedOS>{canAppliedOS}</canAppliedOS>\n  <id>{id}</id>\n  <time>{time}</time>\n  <department>{department}</department>\n  <needDeploy>{needDeploy}</needDeploy>\n  <searchKeys>{searchKeys}</searchKeys>\n</packmetadata>\n";

const README: &str = "\n==============================================================================\n1)补丁基本信息\n==============================================================================\n\n\t补丁名称 - {patchName}\n\t补丁编号 - {patchId}\n\t产品版本 - {applyVersion}\n\t补丁修改模块 - {editModule}\n\t补丁依赖信息 - {relyPatch}\n\t适用的中间件平台 - {canAppliedMiddleware}\n\t适用的操作系统平台 - {canAppliedOS}\n\t适用的数据库平台 - {canAppliedDB}\n\t补丁创建时间 - {pathTime}\n\t是否需要部署 - {needDeploy}\n\t是否需要重新生成客户端Applet Jar包 - {rebuildAppletJar}\n\n==============================================================================\n2)补丁安装步骤说明\n==============================================================================\n\n\n\t补丁安装前置准备工作(比如数据备份)\n\t======================================================================\n\t{preWork}\n\n\n\t补丁安装\n\t======================================================================\n\t{patchInstall}\n\n\n\t补丁安装后置工作\n\t======================================================================\n\t{lastWork}\n\n\n\t补丁安装成功的验证工作\n\t======================================================================\n\t{verifyWork}\n\n\n\t其它信息\n\t======================================================================\n\t{otherWork}\n\n==============================================================================\n3)补丁修复bug列表说明\n==============================================================================\n\t{bugs}\n";

const APPLY_VERSION: &str = "1811,1903,2005,2105,2111";
const MIDDLEWARE: &str = "Weblogic,Websphere 7.0,Yonyou Middleware V5,Yonyou Middleware V6";
const DATABASES: &str = "DB2 V9.7,SQL Server 2008 R2,Oracle 10,Oracle 11";
const OSES: &str = "Linux,Windows,AIX,Solaris";

pub struct Written {
    pub package_dir: PathBuf,
    pub zip_file: PathBuf,
    pub file_count: usize,
}

/// One tool-type package to write.
pub struct Package<'a> {
    pub export_dir: &'a Path,
    /// Directory name (the patch name).
    pub name: &'a str,
    pub files: &'a [ExportFile],
    pub empty_dirs: &'a [String],
    pub meta: &'a ToolPackageMeta,
    pub patch_name: &'a str,
    /// Search keyword written to `packmetadata.xml` (the JIRA number).
    pub keyword: &'a str,
    pub stamp: Stamp,
}

/// Writes the package directory and its zip; returns both paths and the number of files.
pub fn write(package: Package<'_>) -> io::Result<Written> {
    let Package { export_dir, name: package_name, files, empty_dirs, meta, patch_name, keyword, stamp } = package;
    let package_dir = export_dir.join(package_name);
    let replacement = package_dir.join(REPLACEMENT);
    std::fs::create_dir_all(&replacement)?;

    let mut count = 0;
    for file in files {
        if !file.source.is_file() {
            continue;
        }
        let target = file.target.replace('\\', "/").trim_start_matches('/').to_owned();
        archive::copy_to(&file.source, &replacement.join(&target))?;
        count += 1;
    }
    for dir in empty_dirs {
        std::fs::create_dir_all(replacement.join(dir.replace('\\', "/").trim_start_matches('/')))?;
    }

    let mut top_dirs = BTreeSet::new();
    if let Ok(entries) = std::fs::read_dir(&replacement) {
        for entry in entries.flatten() {
            if let Some(name) = entry.file_name().to_str() {
                top_dirs.insert(name.to_owned());
            }
        }
    }
    let copies: String = top_dirs
        .iter()
        .map(|dir| format!("<copy><from>/{REPLACEMENT}/{dir}/</from><to>/{dir}/</to></copy>\r\n"))
        .collect();
    archive::write_text(&package_dir.join("installpatch.xml"), &INSTALLPATCH.replace("{0}", &copies))?;

    let classes: Vec<String> = files.iter().filter(|f| f.class_file).filter_map(class_name).collect();
    let classes = dedupe(classes).join(",");
    let patch_id = uuid();
    let time = stamp.readable();
    let metadata = [
        ("canAppliedMiddleware", MIDDLEWARE.to_owned()),
        ("canAppliedDB", DATABASES.to_owned()),
        ("patchType", meta.patch_type.clone()),
        ("modifiedJavaClasses", classes),
        ("description", patch_name.to_owned()),
        ("modifiedModules", String::new()),
        ("needRecreatedLoginJar", "false".to_owned()),
        ("applyVersion", APPLY_VERSION.to_owned()),
        ("patchName", patch_name.to_owned()),
        ("bugs", String::new()),
        ("provider", meta.provider.clone()),
        ("patchPriority", meta.priority.clone()),
        ("patchVersion", String::new()),
        ("dependInfo", String::new()),
        ("canAppliedOS", OSES.to_owned()),
        ("id", patch_id.clone()),
        ("time", time.clone()),
        ("department", meta.department.clone()),
        ("needDeploy", "false".to_owned()),
        ("searchKeys", keyword.to_owned()),
    ];
    archive::write_text(&package_dir.join("packmetadata.xml"), &format(PACKMETADATA, &metadata))?;

    let readme = [
        ("patchName", patch_name.to_owned()),
        ("patchId", patch_id),
        ("applyVersion", APPLY_VERSION.to_owned()),
        ("editModule", String::new()),
        ("relyPatch", String::new()),
        ("canAppliedMiddleware", MIDDLEWARE.to_owned()),
        ("canAppliedOS", OSES.to_owned()),
        ("canAppliedDB", DATABASES.to_owned()),
        ("pathTime", time),
        ("needDeploy", "false".to_owned()),
        ("rebuildAppletJar", "false".to_owned()),
        ("preWork", String::new()),
        ("patchInstall", String::new()),
        ("lastWork", String::new()),
        ("verifyWork", String::new()),
        ("otherWork", String::new()),
        ("bugs", String::new()),
    ];
    archive::write_text(&package_dir.join("readme.txt"), &format(README, &readme))?;

    let zip_file = export_dir.join(format!("{package_name}.zip"));
    archive::write_dir_zip(&package_dir, &zip_file)?;
    Ok(Written { package_dir, zip_file, file_count: count })
}

fn class_name(file: &ExportFile) -> Option<String> {
    let target = file.target.replace('\\', "/");
    let index = target.find("classes/")?;
    let rest = target[index + "classes/".len()..].strip_suffix(".class")?;
    Some(rest.replace('/', "."))
}

fn dedupe(values: Vec<String>) -> Vec<String> {
    let mut seen = BTreeSet::new();
    values.into_iter().filter(|value| seen.insert(value.clone())).collect()
}

fn format(template: &str, values: &[(&str, String)]) -> String {
    values.iter().fold(template.to_owned(), |text, (key, value)| text.replace(&format!("{{{key}}}"), value))
}

/// A random (version 4) UUID without another dependency: time + process id.
fn uuid() -> String {
    let nanos = jiff::Timestamp::now().as_nanosecond() as u128;
    let mixed = nanos ^ ((std::process::id() as u128) << 64);
    let hex = format!("{mixed:032x}");
    format!("{}-{}-4{}-a{}-{}", &hex[0..8], &hex[8..12], &hex[13..16], &hex[17..20], &hex[20..32])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ExportFile;

    #[test]
    fn writes_templates_replacement_and_zip() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("A.class");
        std::fs::write(&source, "x").unwrap();
        let files = vec![ExportFile::new(&source, "cloudrecord-web/WEB-INF/classes/com/Foo.class", true)];
        let meta = ToolPackageMeta::default();
        let written = write(Package {
            export_dir: dir.path(),
            name: "YGD_test",
            files: &files,
            empty_dirs: &["cloudrecord-web/WEB-INF/lib".into()],
            meta: &meta,
            patch_name: "YGD_test",
            keyword: "NC-1",
            stamp: Stamp::now(),
        })
        .unwrap();
        assert_eq!(written.file_count, 1);
        assert!(written.package_dir.join("installpatch.xml").is_file());
        assert!(written.package_dir.join("readme.txt").is_file());
        assert!(written.package_dir.join("replacement/cloudrecord-web/WEB-INF/lib").is_dir());
        assert!(written.zip_file.is_file());
        let metadata = std::fs::read_to_string(written.package_dir.join("packmetadata.xml")).unwrap();
        assert!(metadata.contains("<modifiedJavaClasses>com.Foo</modifiedJavaClasses>"));
        let install = std::fs::read_to_string(written.package_dir.join("installpatch.xml")).unwrap();
        assert!(install.contains("<to>/cloudrecord-web/</to>"));
    }
}
