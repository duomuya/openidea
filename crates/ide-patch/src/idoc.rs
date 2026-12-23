//! iDOC backend patches: file table rows for the dialog, and the export entries.

use crate::detect::{Detector, SHARED_MODULE, find_class_files, services_for_module};
use crate::{ExportFile, PatchFormat, PatchKind, PatchPlan, PatchRow, RowStatus, after};
use std::path::{Path, PathBuf};

/// Deployed prefix for a service: `webapps/{svc}/WEB-INF` or `{svc}/BOOT-INF`.
pub fn prefix(format: PatchFormat, service: &str) -> String {
    match format {
        PatchFormat::War => format!("webapps/{service}/WEB-INF"),
        PatchFormat::SpringBoot => format!("{service}/BOOT-INF"),
    }
}

/// Rows of the export dialog's table, in selection order.
pub fn plan(paths: &[PathBuf]) -> PatchPlan {
    let collected = crate::collect::collect(paths);
    let mut detector = Detector::new();
    let rows = collected.files.iter().map(|path| row(&mut detector, path)).collect();
    PatchPlan { kind: PatchKind::Idoc, rows, excluded: collected.excluded }
}

pub fn row(detector: &mut Detector, path: &Path) -> PatchRow {
    let file_name = file_name(path);
    let Some(info) = detector.detect(path) else {
        return PatchRow {
            path: path.to_string_lossy().into_owned(),
            file_name,
            module: "-".to_owned(),
            services: Vec::new(),
            shared: false,
            target_path: String::new(),
            status: RowStatus::NotProject,
            detail: String::new(),
            applicable: false,
        };
    };
    let services = services_for_module(&info.module);
    let shared = info.module == SHARED_MODULE;
    if file_name.ends_with(".java") {
        let classes = find_class_files(path, &info.module, &info.project_root);
        let (status, detail, target_path) = if classes.is_empty() {
            (RowStatus::Unmapped, String::new(), String::new())
        } else {
            let detail = if classes.len() > 1 { format!("+{} inner", classes.len() - 1) } else { String::new() };
            (RowStatus::Present, detail, classes[0].to_string_lossy().into_owned())
        };
        PatchRow {
            path: path.to_string_lossy().into_owned(),
            file_name,
            module: info.module,
            services,
            shared,
            target_path,
            status,
            detail,
            applicable: true,
        }
    } else {
        PatchRow {
            path: path.to_string_lossy().into_owned(),
            file_name,
            module: info.module,
            services,
            shared,
            target_path: path.to_string_lossy().into_owned(),
            status: RowStatus::Copy,
            detail: String::new(),
            applicable: true,
        }
    }
}

fn file_name(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

#[derive(Clone, Debug, Default)]
pub struct IdocExport {
    pub files: Vec<ExportFile>,
    pub empty_dirs: Vec<String>,
    pub missing_class_count: usize,
}

/// Export entries for the checked rows: one per service for shared modules, resources
/// copied under `classes`, `lib` directories kept empty.
pub fn export(selected: &[PathBuf], format: PatchFormat, include_sources: bool, lib_services: &[String]) -> IdocExport {
    let mut detector = Detector::new();
    let mut out = IdocExport::default();
    for path in selected {
        let Some(info) = detector.detect(path) else { continue };
        let services = services_for_module(&info.module);
        if path.extension().is_some_and(|e| e == "java") {
            let classes = find_class_files(path, &info.module, &info.project_root);
            if classes.is_empty() {
                out.missing_class_count += 1;
            }
            for service in &services {
                let classes_prefix = format!("{}/classes/", prefix(format, service));
                for class in &classes {
                    let normalized = class.to_string_lossy().replace('\\', "/");
                    if let Some(relative) = class_relative(&normalized) {
                        out.files.push(ExportFile::new(class, format!("{classes_prefix}{relative}"), true));
                    }
                }
                if include_sources
                    && let Some(package) = &info.package_path
                    && path.is_file()
                {
                    out.files.push(ExportFile::new(path, format!("{classes_prefix}{package}.java"), false));
                }
            }
        } else {
            if !path.is_file() {
                continue;
            }
            let normalized = path.to_string_lossy().replace('\\', "/");
            let fallback = file_name(path);
            let relative = after(&normalized, "/src/main/resources/").unwrap_or(&fallback);
            for service in &services {
                out.files.push(ExportFile::new(path, format!("{}/classes/{relative}", prefix(format, service)), false));
            }
        }
    }
    for service in lib_services {
        out.empty_dirs.push(format!("{}/lib", prefix(format, service)));
    }
    out
}

/// A class file's path under `classes/`: `target/classes` or a war's `WEB-INF/classes`.
fn class_relative(class: &str) -> Option<String> {
    after(class, "/target/classes/").or_else(|| after(class, "/WEB-INF/classes/")).map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn project() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("pom.xml"),
            "<project><packaging>pom</packaging><modules><module>idoc-core</module></modules></project>",
        )
        .unwrap();
        dir
    }

    fn source(root: &Path, module: &str, relative: &str, name: &str) -> PathBuf {
        let path = root.join(module).join("src/main/java").join(relative).join(format!("{name}.java"));
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "").unwrap();
        path
    }

    fn class_file(root: &Path, module: &str, relative: &str, name: &str) -> PathBuf {
        let path = root.join(module).join("target/classes").join(relative).join(format!("{name}.class"));
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "").unwrap();
        path
    }

    #[test]
    fn shared_module_rows_name_all_services() {
        let root = project();
        let java = source(root.path(), "idoc-core", "com/yonyou", "A");
        class_file(root.path(), "idoc-core", "com/yonyou", "A");
        let plan = plan(&[java]);
        assert_eq!(plan.rows.len(), 1);
        let row = &plan.rows[0];
        assert_eq!(row.module, "idoc-core");
        assert!(row.shared);
        assert_eq!(row.services.len(), 4);
        assert_eq!(row.status, RowStatus::Present);
    }

    #[test]
    fn missing_classes_are_reported_and_skipped() {
        let root = project();
        let java = source(root.path(), "idoc-core", "com/yonyou", "A");
        assert_eq!(plan(std::slice::from_ref(&java)).rows[0].status, RowStatus::Unmapped);
        // No class files: only the Java source is exported when sources are included.
        let out = export(std::slice::from_ref(&java), PatchFormat::War, true, &[]);
        assert_eq!(out.missing_class_count, 1);
        assert_eq!(out.files.len(), 4);
        assert!(out.files.iter().all(|f| f.target.ends_with("/classes/com/yonyou/A.java")));
        let no_sources = export(&[java], PatchFormat::War, false, &[]);
        assert_eq!(no_sources.missing_class_count, 1);
        assert!(no_sources.files.is_empty());
    }

    #[test]
    fn war_and_boot_inf_layouts() {
        let root = project();
        let java = source(root.path(), "cloudrecord-web", "com/yonyou", "A");
        class_file(root.path(), "cloudrecord-web", "com/yonyou", "A");
        let war = export(std::slice::from_ref(&java), PatchFormat::War, true, &[]);
        let targets: Vec<&str> = war.files.iter().map(|f| f.target.as_str()).collect();
        assert!(targets.contains(&"webapps/cloudrecord-web/WEB-INF/classes/com/yonyou/A.class"));
        assert!(targets.contains(&"webapps/cloudrecord-web/WEB-INF/classes/com/yonyou/A.java"));
        let boot = export(&[java], PatchFormat::SpringBoot, false, &["cloudrecord-web".into()]);
        assert_eq!(boot.files[0].target, "cloudrecord-web/BOOT-INF/classes/com/yonyou/A.class");
        assert_eq!(boot.empty_dirs, vec!["cloudrecord-web/BOOT-INF/lib"]);
    }

    #[test]
    fn resources_copy_under_classes() {
        let root = project();
        let xml = root.path().join("cloudrecord-imw/src/main/resources/mapper/Foo.xml");
        fs::create_dir_all(xml.parent().unwrap()).unwrap();
        fs::write(&xml, "<mapper/>").unwrap();
        let out = export(&[xml], PatchFormat::War, false, &[]);
        assert_eq!(out.files[0].target, "webapps/cloudrecord-imw/WEB-INF/classes/mapper/Foo.xml");
    }
}
