//! NCC patch export (`ExportNCCPatchAction` / `ExportPatchUtil` of the plugin): groups the
//! selected files by their `META-INF/module.xml` module, maps sources to the compiled
//! output under `replacement/…` (or `hotwebs/…` for client code), writes the
//! `installpatch.xml` / `packmetadata.xml` / `readme.txt` trio and zips the folder.

use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const INSTALLPATCH: &str = include_str!("../assets/templete/installpatch.xml");
const PACKMETADATA: &str = include_str!("../assets/templete/packmetadata.xml");
const README: &str = include_str!("../assets/templete/readme.txt");

/// One BUG row of the dialog's defect table.
#[derive(Clone, Debug, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Bug {
    pub bug_num: String,
    pub bug_desc: String,
}

/// A file the dialog exports: its source path and the module the table shows for it
/// (the editable "导出后所属模块" column).
#[derive(Clone, Debug, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct NccPatchFile {
    pub path: String,
    /// The `META-INF/module.xml` `name` the user confirmed (or edited).
    pub module: String,
}

/// Everything the export dialog asks for (the plugin's `PatchInfoVO`).
#[derive(Clone, Debug, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct NccPatchRequest {
    pub patch_id: String,
    pub patch_name: String,
    #[serde(default)]
    pub include_src: bool,
    pub patch_type: String,
    pub priority: String,
    pub refer_patch: String,
    pub edit_module: String,
    pub rely_patch: String,
    pub keyword: String,
    pub patch_desc: String,
    pub export_path: String,
    #[serde(default)]
    pub need_deploy: bool,
    #[serde(default)]
    pub rebuild_applet_jar: bool,
    pub provider: String,
    pub department: String,
    pub apply_version: String,
    pub can_applied_os: String,
    pub can_applied_middleware: String,
    pub can_applied_db: String,
    #[serde(default)]
    pub bugs: Vec<Bug>,
    pub pre_work: String,
    pub patch_install: String,
    pub last_work: String,
    pub verify_work: String,
    pub other_work: String,
    #[serde(default)]
    pub client2_modules: bool,
    #[serde(default)]
    pub client2_ncchr: bool,
    #[serde(default)]
    pub files: Vec<NccPatchFile>,
    /// `NCHomeConfigVO.isAutoClient()` (plugin setting).
    #[serde(default = "default_true")]
    pub auto_client: bool,
}

fn default_true() -> bool {
    true
}

/// One row of the dialog's file table before the export runs.
#[derive(Clone, Debug, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PatchPlanRow {
    /// The `META-INF/module.xml` `name` covering the file (editable in the dialog).
    pub module: String,
    /// The file path with the module root replaced by the module name (the plugin's display).
    pub display_path: String,
    pub path: String,
}

/// Where the export landed.
#[derive(Clone, Debug, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct NccPatchResult {
    pub zip_path: String,
    pub file_count: usize,
}

/// Reads the `name` attribute of the `META-INF/module.xml` under `dir` (or `dir` itself).
pub fn module_xml_name(dir: &Path) -> Option<String> {
    let file = dir.join("META-INF").join("module.xml");
    let bytes = std::fs::read(&file).ok()?;
    let text = encoding_rs::GBK.decode(&bytes).0.into_owned();
    attr(&text, "name").filter(|n| !n.is_empty())
}

/// The `name` attribute of `dir/component.xml` — the descriptor NCC business components
/// carry where they have no `META-INF/module.xml` of their own.
pub(crate) fn component_xml_name(dir: &Path) -> Option<String> {
    let bytes = std::fs::read(dir.join("component.xml")).ok()?;
    let text = encoding_rs::GBK.decode(&bytes).0.into_owned();
    attr(&text, "name").filter(|n| !n.is_empty())
}

/// The plugin's `getModuleName` over a module root: the `META-INF/module.xml` name, else
/// the `component.xml` name, else the directory name (folder-based IDEA modules).
fn module_descriptor_name(root: &Path) -> String {
    module_xml_name(root)
        .or_else(|| component_xml_name(root))
        .unwrap_or_else(|| root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())
}

/// `ExportPatchUtil.findModuleXmlName`: the selected file or directory first recurses down
/// (≤ 5 levels) for the first `META-INF/module.xml`, then the parents are searched upward.
pub fn find_module_xml_name(path: &Path) -> Result<String, String> {
    if let Some(name) = find_downward(path, 0) {
        return Ok(name);
    }
    let mut current = path.parent();
    while let Some(dir) = current {
        // Beyond the plugin's `META-INF/module.xml`: a component's `component.xml`
        // carries the same `name` and must win over a workspace root further up.
        if let Some(name) = module_xml_name(dir).or_else(|| component_xml_name(dir)) {
            return Ok(name);
        }
        current = dir.parent();
    }
    Err(
        "1 未找到module.xml文件,请维护模块下的META-INF/module.xml文件\n2 规则为: \n 2.1 从选中的文件或目录先向下递归,找第一个META-INF下面的module.xml中的模块编码\n  2.2 再向上递归，找到第一个module.xml中的模块编码"
            .to_owned(),
    )
}

fn find_downward(dir: &Path, depth: usize) -> Option<String> {
    if depth > 5 {
        return None;
    }
    if let Some(name) = module_xml_name(dir).or_else(|| component_xml_name(dir)) {
        return Some(name);
    }
    let Ok(entries) = std::fs::read_dir(dir) else { return None };
    let mut children: Vec<PathBuf> = entries.filter_map(|e| e.ok().map(|e| e.path())).collect();
    children.sort();
    for child in children {
        if child.is_dir()
            && let Some(name) = find_downward(&child, depth + 1)
        {
            return Some(name);
        }
    }
    None
}

/// The `name` attribute of the first element in `text` (the `<?xml …?>` declaration and
/// comments are skipped).
fn attr(text: &str, attr: &str) -> Option<String> {
    let mut rest = text;
    loop {
        let start = rest.find('<')?;
        let after = &rest[start + 1..];
        if after.starts_with('?') || after.starts_with('!') {
            // Declaration / comment / doctype: continue after its `>` (comments end at `-->`).
            let skip =
                if after.starts_with("!--") { rest[start..].find("-->")? + 3 } else { rest[start..].find('>')? + 1 };
            rest = &rest[start + skip..];
            continue;
        }
        let tag_end = rest[start..].find('>')? + start;
        let tag = &rest[start..tag_end];
        let needle = format!("{attr}=\"");
        // Whole attribute only: `name="x"` must not match inside `displayname="x"`.
        let mut from = 0;
        let value_start = loop {
            let rel = tag[from..].find(&needle)? + from;
            if rel == 0 || tag.as_bytes()[rel - 1].is_ascii_whitespace() {
                break rel + needle.len();
            }
            from = rel + 1;
        };
        let value_end = tag[value_start..].find('"')? + value_start;
        return Some(tag[value_start..value_end].to_owned());
    }
}

/// The plugin's dialog table: module name and display path per selected file. A selected
/// directory expands through [`collect_files`] exactly like `ExportPatchUtil.getFile`, so
/// the export loop (which skips non-files) sees every file under it.
pub fn plan(paths: &[String]) -> Vec<PatchPlanRow> {
    let mut files: Vec<PathBuf> = Vec::new();
    for path in paths {
        collect_files(Path::new(path), &mut files);
    }
    files
        .iter()
        .map(|p| {
            let module = find_module_xml_name(p).unwrap_or_else(|_| {
                p.parent().and_then(|d| d.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
            });
            let display_path = display_path(p, &module);
            PatchPlanRow { module, display_path, path: p.to_string_lossy().replace('\\', "/") }
        })
        .collect()
}

/// The file path with its module root replaced by the module name (the plugin's
/// `path.replace(modulePath, module.getName())`).
fn display_path(path: &Path, module: &str) -> String {
    let normalized = path.to_string_lossy().replace('\\', "/");
    if let Some(root) = module_root_of(path) {
        let root = root.to_string_lossy().replace('\\', "/");
        if let Some(rest) = normalized.strip_prefix(&root) {
            return format!("/{module}{rest}");
        }
    }
    normalized
}

/// The nearest ancestor holding a module descriptor: `META-INF/module.xml` (workspace
/// modules) or `component.xml` (business components) — the folders the IDEA plugin
/// groups by through `ModuleManager`, so a component is never named after a workspace
/// root that sits above it.
fn module_root_of(path: &Path) -> Option<PathBuf> {
    let mut current = Some(path);
    while let Some(dir) = current {
        if dir.join("META-INF").join("module.xml").is_file() || dir.join("component.xml").is_file() {
            return Some(dir.to_path_buf());
        }
        current = dir.parent();
    }
    None
}

/// The source root of an NCC source file (`…/src/{public,private,client}/…`) and the
/// path below it, or `None` when the file is not under a source root.
fn source_relative(path: &str) -> Option<(&'static str, String)> {
    for marker in ["/src/public/", "/src/private/", "/src/client/"] {
        if let Some(index) = path.find(marker) {
            return Some((&marker[1..marker.len() - 1], path[index + marker.len()..].to_owned()));
        }
    }
    None
}

/// The compiler output root: IDEA's `out/production/<project>` (the reference project's
/// layout) or the `target/classes` of the module / project that openidea builds.
fn output_roots(project_root: &Path, module_root: &Path) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    let project_name = project_root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    roots.push(project_root.join("out").join("production").join(project_name));
    roots.push(module_root.join("target").join("classes"));
    roots.push(project_root.join("target").join("classes"));
    // Any other `out/production/<name>` the IDE may have used.
    if let Ok(entries) = std::fs::read_dir(project_root.join("out").join("production")) {
        for entry in entries.filter_map(|e| e.ok().map(|e| e.path())) {
            if entry.is_dir() && !roots.contains(&entry) {
                roots.push(entry);
            }
        }
    }
    roots
}

/// Copies `source` to `target`, creating parent directories (`CompatibleFileUtil.copy`).
fn copy_file(source: &Path, target: &Path) -> Result<(), String> {
    if !source.is_file() {
        return Err(format!("Source file does not exist: {}", source.display()));
    }
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("Cannot create {}: {e}", parent.display()))?;
    }
    std::fs::copy(source, target)
        .map_err(|e| format!("Cannot copy {} to {}: {e}", source.display(), target.display()))?;
    // Keep the source's date on platforms where `fs::copy` does not: the patch zip's
    // entry times are read from the copied files (Windows' CopyFileEx already does).
    if let (Ok(time), Ok(file)) =
        (std::fs::metadata(source).and_then(|m| m.modified()), std::fs::File::options().write(true).open(target))
    {
        let _ = file.set_modified(time);
    }
    Ok(())
}

/// `ExportPatchUtil.getFile`: every file under the selection except `component.xml`,
/// `.svn`, `.git` and `.ds_store`.
fn collect_files(path: &Path, out: &mut Vec<PathBuf>) {
    let name = path.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    let full = path.to_string_lossy().to_lowercase();
    if name == "component.xml" || full.contains(".svn") || full.contains(".git") || full.contains(".ds_store") {
        return;
    }
    if path.is_file() {
        out.push(path.to_path_buf());
        return;
    }
    let Ok(entries) = std::fs::read_dir(path) else { return };
    let mut children: Vec<PathBuf> = entries.filter_map(|e| e.ok().map(|e| e.path())).collect();
    children.sort();
    for child in children {
        collect_files(&child, out);
    }
}

/// The compiled class for `source` (plus its `Name$*.class` inner classes) under the first
/// existing output root; `Err` mirrors the plugin's "未取到编译后文件" message.
fn export_class_file(
    _source: &Path,
    relative: &str,
    output_roots: &[PathBuf],
    target_dir: &Path,
    class_names: &mut Vec<String>,
) -> Result<(), String> {
    let class_rel = relative.strip_suffix(".java").map(|s| format!("{s}.class")).unwrap_or_else(|| relative.to_owned());
    let mut found = None;
    for root in output_roots {
        let candidate = root.join(&class_rel);
        if candidate.is_file() {
            found = Some(candidate);
            break;
        }
    }
    let main = found.ok_or_else(|| {
        format!(
            "未取到编译后文件:{}",
            output_roots.first().map(|r| r.join(&class_rel).display().to_string()).unwrap_or_default()
        )
    })?;
    let stem = main.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let prefix = format!("{stem}$");
    let parent = main.parent().ok_or_else(|| "class file has no parent".to_owned())?;
    let mut entries: Vec<PathBuf> = std::fs::read_dir(parent)
        .map_err(|e| e.to_string())?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n == format!("{stem}.class") || n.starts_with(&prefix) && n.ends_with(".class"))
        })
        .collect();
    entries.sort();
    if entries.is_empty() {
        return Err(format!("未取到编译后文件:{}", main.display()));
    }
    for class_file in entries {
        let file_name = class_file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let target = target_dir.join(&class_rel).with_file_name(&file_name);
        copy_file(&class_file, &target)?;
        let rel = class_file
            .strip_prefix(output_roots.iter().find(|r| class_file.starts_with(*r)).unwrap())
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or_default();
        class_names.push(rel.strip_suffix(".class").unwrap_or(&rel).replace('/', "."));
    }
    Ok(())
}

/// The zip timestamp of a source file: its modification time in local civil time (the DOS
/// timestamp stores local time, which the file managers show), falling back to the format's
/// 1980 epoch when the file has no readable time. Without this every entry is written as
/// 1980-01-01 and the extracted files carry that date too.
fn entry_time(path: &Path) -> zip::DateTime {
    std::fs::metadata(path)
        .ok()
        .and_then(|meta| meta.modified().ok())
        .and_then(|time| jiff::Timestamp::try_from(time).ok())
        .map(|time| time.to_zoned(jiff::tz::TimeZone::system()))
        .and_then(|zoned| {
            zip::DateTime::from_date_and_time(
                zoned.year().try_into().ok()?,
                zoned.month() as u8,
                zoned.day() as u8,
                zoned.hour() as u8,
                zoned.minute() as u8,
                zoned.second() as u8,
            )
            .ok()
        })
        .unwrap_or_default()
}

/// The zip of the patch folder: entries stored uncompressed, paths relative to the folder
/// (`ZipUtil.toZip`).
fn zip_dir(dir: &Path, zip_path: &Path) -> Result<usize, String> {
    use zip::write::SimpleFileOptions;
    use zip::{CompressionMethod, ZipWriter};

    let mut writer = ZipWriter::new(std::fs::File::create(zip_path).map_err(|e| e.to_string())?);
    let mut count = 0usize;
    let mut stack = vec![(dir.to_path_buf(), String::new())];
    let mut entries = Vec::new();
    while let Some((path, prefix)) = stack.pop() {
        let Ok(read) = std::fs::read_dir(&path) else { continue };
        for entry in read.filter_map(|e| e.ok().map(|e| e.path())) {
            let name = entry.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let entry_prefix = format!("{prefix}{name}");
            if entry.is_dir() {
                stack.push((entry, format!("{entry_prefix}/")));
            } else {
                entries.push((entry, entry_prefix));
            }
        }
    }
    entries.sort_by(|a, b| a.1.cmp(&b.1));
    for (file, entry_name) in entries {
        let options = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Stored)
            .last_modified_time(entry_time(&file));
        writer.start_file(&entry_name, options).map_err(|e| e.to_string())?;
        let mut input = std::fs::File::open(&file).map_err(|e| e.to_string())?;
        std::io::copy(&mut input, &mut writer).map_err(|e| e.to_string())?;
        count += 1;
    }
    writer.finish().map_err(|e| e.to_string())?;
    Ok(count)
}

/// Replaces `{key}` placeholders (`StringUtils.format` semantics: `{name}` only).
fn format(template: &str, values: &BTreeMap<String, String>) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        let Some(end) = rest[start..].find('}') else {
            out.push_str(&rest[start..]);
            return out;
        };
        let key = &rest[start + 1..start + end];
        out.push_str(values.get(key).map(String::as_str).unwrap_or(""));
        rest = &rest[start + end + 1..];
    }
    out.push_str(rest);
    out
}

fn uuid_like() -> String {
    let nanos = jiff::Timestamp::now().as_nanosecond() as u128;
    let mixed = nanos
        ^ ((std::process::id() as u128) << 96)
        ^ (std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.subsec_nanos() as u128)
            .unwrap_or(0)
            << 32);
    let hex = format!("{mixed:032x}");
    format!("{}-{}-4{}-a{}-{}", &hex[0..8], &hex[8..12], &hex[13..16], &hex[17..20], &hex[20..32])
}

/// Runs the whole export: validate, map files, write the trio, zip.
///
/// `is_ncchome` is `home/hotwebs/nccloud` existing (the plugin's `isNCCHome`).
pub fn export(request: &NccPatchRequest, project_root: &Path, is_ncchome: bool) -> Result<NccPatchResult, String> {
    let patch_name = request.patch_name.trim();
    if patch_name.is_empty()
        || patch_name.contains("..")
        || patch_name.contains('/')
        || patch_name.contains('\\')
        || patch_name.contains(':')
    {
        return Err("补丁名称包含非法字符，拒绝导出".into());
    }
    let export_base = Path::new(request.export_path.trim());
    if request.export_path.trim().is_empty() {
        return Err("请选择导出目录".into());
    }
    let patch_dir = export_base.join(patch_name);
    let temp = patch_dir.join("replacement");
    // Resolve the base before writing; `patch_name` is already rejected when it holds
    // `..` or a separator, so `base/<patch>/replacement` cannot escape it.
    let base_canon = std::fs::canonicalize(export_base).unwrap_or_else(|_| export_base.to_path_buf());
    let temp_canon = base_canon.join(patch_name).join("replacement");
    if !temp_canon.starts_with(&base_canon) {
        return Err("导出路径越界，已拒绝".into());
    }
    std::fs::create_dir_all(&temp).map_err(|e| e.to_string())?;

    // Group the selected files under their module roots (longest root wins, like the
    // plugin's longest-prefix match over IDEA module paths).
    let mut module_roots: Vec<(PathBuf, String)> = Vec::new();
    for file in &request.files {
        let path = Path::new(&file.path);
        if let Some(root) = module_root_of(path) {
            if !module_roots.iter().any(|(r, _)| *r == root) {
                let name = module_descriptor_name(&root);
                module_roots.push((root, name));
            }
        }
    }
    module_roots.sort_by_key(|(root, _)| std::cmp::Reverse(root.as_os_str().len()));

    let mut class_names: Vec<String> = Vec::new();
    let mut file_count = 0usize;

    for file in &request.files {
        let source = Path::new(&file.path);
        if !source.is_file() {
            continue;
        }
        let module_root = module_roots
            .iter()
            .find(|(root, _)| source.starts_with(root))
            .map(|(root, name)| (root.clone(), name.clone()));
        let (module_root, module_name) = match module_root {
            Some(found) => found,
            None => {
                // A file outside every module.xml root: fall back to its own upward search.
                let name = find_module_xml_name(source).unwrap_or_else(|_| file.module.clone());
                let root = source.parent().map(Path::to_path_buf).unwrap_or_else(|| project_root.to_path_buf());
                (root, name)
            }
        };
        // The dialog's editable column wins over the detected name.
        let module_name = if file.module.trim().is_empty() { module_name } else { file.module.trim().to_owned() };

        let normalized = source.to_string_lossy().replace('\\', "/");
        let is_ncc_module = !module_root.join("pom.xml").is_file();
        let out_roots = output_roots(project_root, &module_root);

        if is_ncc_module && let Some((source_root, relative)) = source_relative(&normalized) {
            let _ = source_root;
            if normalized.contains("/src/public/") {
                let target_base = temp.join("modules").join(&module_name).join("classes");
                if relative.ends_with(".java") {
                    export_class_file(source, &relative, &out_roots, &target_base, &mut class_names)?;
                    if request.include_src {
                        copy_file(source, &target_base.join(&relative))?;
                        file_count += 1;
                    }
                } else {
                    // Resources reach the patch through the compiler output, as IDEA copies
                    // them there; fall back to the source when no build produced it.
                    let from_output = out_roots.iter().map(|r| r.join(&relative)).find(|p| p.is_file());
                    let from = from_output.as_deref().unwrap_or(source);
                    copy_file(from, &target_base.join(&relative))?;
                    file_count += 1;
                }
                continue;
            }
            if normalized.contains("/src/private/") {
                let target_base = temp.join("modules").join(&module_name).join("META-INF").join("classes");
                if relative.ends_with(".java") {
                    export_class_file(source, &relative, &out_roots, &target_base, &mut class_names)?;
                    if request.include_src {
                        copy_file(source, &target_base.join(&relative))?;
                        file_count += 1;
                    }
                } else {
                    let from_output = out_roots.iter().map(|r| r.join(&relative)).find(|p| p.is_file());
                    copy_file(from_output.as_deref().unwrap_or(source), &target_base.join(&relative))?;
                    file_count += 1;
                }
                continue;
            }
            if normalized.contains("/src/client/") {
                let auto_client = request.auto_client;
                let is_nccloud = if auto_client { is_ncchome } else { !request.client2_modules };
                let client2_ncchr = if auto_client { false } else { request.client2_ncchr };
                if relative.starts_with("yyconfig/modules/") || relative.contains("/yyconfig/modules/") {
                    let target = temp.join("hotwebs/nccloud/WEB-INF/extend").join(&relative);
                    copy_file(source, &target)?;
                    file_count += 1;
                    continue;
                }
                let target_base = if client2_ncchr {
                    temp.join("hotwebs/ncchr/WEB-INF/classes")
                } else if is_nccloud {
                    temp.join("hotwebs/nccloud/WEB-INF/classes")
                } else {
                    temp.join("modules").join(&module_name).join("client").join("classes")
                };
                if relative.ends_with(".java") {
                    export_class_file(source, &relative, &out_roots, &target_base, &mut class_names)?;
                    if request.include_src {
                        copy_file(source, &target_base.join(&relative))?;
                        file_count += 1;
                    }
                } else {
                    let from_output = out_roots.iter().map(|r| r.join(&relative)).find(|p| p.is_file());
                    copy_file(from_output.as_deref().unwrap_or(source), &target_base.join(&relative))?;
                    file_count += 1;
                }
                continue;
            }
            // Not under src/{public,private,client}: fall through to the generic rules.
        }

        if is_ncc_module {
            if normalized.contains("/uap_special/src")
                && normalized.ends_with(".java")
                && (normalized.contains("/external/")
                    || normalized.contains("/framework/")
                    || normalized.contains("/lib/"))
            {
                let after = normalized.split("/uap_special/src").nth(1).unwrap_or("");
                let start = ["/nc/", "/nccloud/", "/uap/"].iter().filter_map(|m| after.find(m)).min().unwrap_or(0);
                let relative = &after[start..];
                let target_base = temp.join("external").join("classes");
                export_class_file(source, relative, &out_roots, &target_base, &mut class_names)?;
                if request.include_src {
                    copy_file(source, &target_base.join(relative))?;
                    file_count += 1;
                }
                continue;
            }
            if let Some(index) = normalized.find("/resources") {
                let relative = &normalized[index + "/resources".len()..];
                copy_file(source, &temp.join("resources").join(relative.trim_start_matches('/')))?;
                file_count += 1;
                continue;
            }
            if let Some(index) = normalized.find("/META-INF") {
                let relative = &normalized[index + "/META-INF".len()..];
                copy_file(
                    source,
                    &temp.join("modules").join(&module_name).join("META-INF").join(relative.trim_start_matches('/')),
                )?;
                file_count += 1;
                continue;
            }
            if let Some(index) = normalized.find("/METADATA") {
                let relative = &normalized[index + "/METADATA".len()..];
                copy_file(
                    source,
                    &temp.join("modules").join(&module_name).join("METADATA").join(relative.trim_start_matches('/')),
                )?;
                file_count += 1;
                continue;
            }
            if normalized.to_lowercase().ends_with(".sql") {
                let relative = source
                    .strip_prefix(&module_root)
                    .map(|p| p.to_string_lossy().replace('\\', "/"))
                    .unwrap_or_default();
                copy_file(source, &patch_dir.join("sql").join(relative.trim_start_matches('/')))?;
                file_count += 1;
                continue;
            }
            if normalized.to_lowercase().contains("/hotwebs/src/api") && normalized.to_lowercase().ends_with(".md") {
                let after = normalized.split_once("src").map(|(_, r)| r).unwrap_or("");
                copy_file(source, &temp.join("hotwebs/nccloud/resources").join(after.trim_start_matches('/')))?;
                file_count += 1;
                continue;
            }
            if normalized.to_lowercase().contains("/script/") && normalized.to_lowercase().ends_with(".xml") {
                continue;
            }
            let relative =
                source.strip_prefix(&module_root).map(|p| p.to_string_lossy().replace('\\', "/")).unwrap_or_default();
            copy_file(source, &patch_dir.join(relative.trim_start_matches('/')))?;
            file_count += 1;
            continue;
        }

        // Non-NCC (Maven) module: classes land in hotwebs/ncchr, the rest in the module.
        let after_src = normalized.split_once("/src").map(|(_, r)| r.to_owned()).unwrap_or_default();
        let relative = after_src.strip_prefix("/src").unwrap_or(&after_src).to_owned();
        if relative.ends_with(".java") {
            let target_base = temp.join("hotwebs").join("ncchr").join("WEB-INF").join("classes");
            export_class_file(source, &relative, &out_roots, &target_base, &mut class_names)?;
            if request.include_src {
                copy_file(source, &target_base.join(&relative))?;
                file_count += 1;
            }
        } else {
            let target_base = temp.join("modules").join(&module_name).join("classes");
            let from_output = out_roots.iter().map(|r| r.join(&relative)).find(|p| p.is_file());
            copy_file(from_output.as_deref().unwrap_or(source), &target_base.join(&relative))?;
            file_count += 1;
        }
    }

    if file_count == 0 && class_names.is_empty() {
        return Err("没有找到任何需要导出的文件，无法导出补丁".into());
    }

    write_trio(request, &patch_dir, &temp, &class_names)?;
    let zip_path = export_base.join(format!("{patch_name}.zip"));
    if patch_dir.read_dir().map_err(|e| e.to_string())?.next().is_none() {
        return Err("补丁文件夹为空，无法生成补丁".into());
    }
    zip_dir(&patch_dir, &zip_path)?;
    // The zip is the only deliverable: drop the folder it was built from.
    std::fs::remove_dir_all(&patch_dir).map_err(|e| format!("Cannot remove {}: {e}", patch_dir.display()))?;
    Ok(NccPatchResult { zip_path: zip_path.to_string_lossy().replace('\\', "/"), file_count })
}

/// Writes `installpatch.xml`, `packmetadata.xml` and `readme.txt` beside `replacement/`.
fn write_trio(request: &NccPatchRequest, patch_dir: &Path, temp: &Path, class_names: &[String]) -> Result<(), String> {
    let now = jiff::Zoned::now();
    let time = now.strftime("%Y-%m-%d %H:%M:%S").to_string();
    let patch_id = if request.patch_id.trim().is_empty() { uuid_like() } else { request.patch_id.trim().to_owned() };

    // installpatch.xml: one <copy> per direct child of replacement/.
    let mut copies = String::new();
    let mut children: Vec<String> = std::fs::read_dir(temp)
        .map_err(|e| e.to_string())?
        .filter_map(|e| e.ok().map(|e| e.file_name().to_string_lossy().into_owned()))
        .collect();
    children.sort();
    for child in children {
        copies.push_str(&format!("<copy><from>/replacement/{child}/</from><to>/{child}/</to></copy>\r\n"));
    }
    let installpatch = INSTALLPATCH.replace("{0}", &copies);
    std::fs::write(patch_dir.join("installpatch.xml"), installpatch.as_bytes()).map_err(|e| e.to_string())?;

    fn insert(values: &mut BTreeMap<String, String>, key: &str, value: String) {
        values.insert(key.to_owned(), value);
    }
    let mut values: BTreeMap<String, String> = BTreeMap::new();
    insert(&mut values, "patchId", patch_id.clone());
    insert(&mut values, "patchName", request.patch_name.trim().to_owned());
    insert(&mut values, "includeSrc", request.include_src.to_string());
    insert(&mut values, "patchType", request.patch_type.clone());
    insert(&mut values, "priority", request.priority.clone());
    insert(&mut values, "referPatch", request.refer_patch.clone());
    insert(&mut values, "editModule", request.edit_module.clone());
    insert(&mut values, "relyPatch", request.rely_patch.clone());
    insert(&mut values, "keyword", request.keyword.clone());
    insert(&mut values, "patchDesc", request.patch_desc.clone());
    insert(&mut values, "exportPath", request.export_path.clone());
    insert(&mut values, "needDeploy", request.need_deploy.to_string());
    insert(&mut values, "rebuildAppletJar", request.rebuild_applet_jar.to_string());
    insert(&mut values, "provider", request.provider.clone());
    insert(&mut values, "department", request.department.clone());
    insert(&mut values, "applyVersion", request.apply_version.clone());
    insert(&mut values, "canAppliedOS", request.can_applied_os.clone());
    insert(&mut values, "canAppliedMiddleware", request.can_applied_middleware.clone());
    insert(&mut values, "canAppliedDB", request.can_applied_db.clone());
    insert(&mut values, "preWork", request.pre_work.clone());
    insert(&mut values, "patchInstall", request.patch_install.clone());
    insert(&mut values, "lastWork", request.last_work.clone());
    insert(&mut values, "verifyWork", request.verify_work.clone());
    insert(&mut values, "otherWork", request.other_work.clone());
    // packmetadata extras
    insert(
        &mut values,
        "modifiedJavaClasses",
        class_names.iter().map(|n| n.strip_suffix(".class").unwrap_or(n)).collect::<Vec<_>>().join(","),
    );
    insert(&mut values, "description", request.patch_desc.clone());
    insert(&mut values, "modifiedModules", request.edit_module.clone());
    insert(&mut values, "needRecreatedLoginJar", request.rebuild_applet_jar.to_string());
    insert(&mut values, "bugs", request.bugs.iter().map(|b| b.bug_num.clone()).collect::<Vec<_>>().join(","));
    insert(&mut values, "patchPriority", request.priority.clone());
    insert(&mut values, "patchVersion", request.refer_patch.clone());
    insert(&mut values, "dependInfo", request.rely_patch.clone());
    insert(&mut values, "id", patch_id.clone());
    insert(&mut values, "time", time.clone());
    insert(&mut values, "searchKeys", request.keyword.clone());
    std::fs::write(patch_dir.join("packmetadata.xml"), format(PACKMETADATA, &values).as_bytes())
        .map_err(|e| e.to_string())?;

    insert(
        &mut values,
        "bugs",
        request.bugs.iter().map(|b| format!("{} - {}", b.bug_num, b.bug_desc)).collect::<Vec<_>>().join("\n\t"),
    );
    insert(&mut values, "pathTime", time);
    std::fs::write(patch_dir.join("readme.txt"), format(README, &values).as_bytes()).map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `F:\yonyou_project_code\xbzq\xbzqtmp`-shaped workspace: root module.xml plus
    /// component modules with their own META-INF/module.xml.
    fn workspace() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join("META-INF")).unwrap();
        std::fs::write(
            root.join("META-INF/module.xml"),
            "<?xml version=\"1.0\" encoding='gb2312'?>\n<module name=\"ws\"></module>",
        )
        .unwrap();
        for module in ["erm", "fct"] {
            let base = root.join(module);
            std::fs::create_dir_all(base.join("META-INF")).unwrap();
            std::fs::create_dir_all(base.join("src/public/nc/test")).unwrap();
            std::fs::create_dir_all(base.join("src/client/nc/test")).unwrap();
            std::fs::create_dir_all(base.join("resources")).unwrap();
            std::fs::write(
                base.join("META-INF/module.xml"),
                format!("<?xml version=\"1.0\" encoding='gb2312'?>\n<module name=\"{module}\"></module>"),
            )
            .unwrap();
            std::fs::write(base.join("src/public/nc/test/A.java"), "class A {}").unwrap();
            std::fs::write(base.join("src/public/nc/test/config.xml"), "<cfg/>").unwrap();
            std::fs::write(base.join("src/client/nc/test/Client.java"), "class C {}").unwrap();
            std::fs::write(base.join("resources/app.properties"), "k=v").unwrap();
        }
        dir
    }

    #[test]
    fn finds_module_names_down_then_up() {
        let ws = workspace();
        // A file inside the component finds its own module.xml on the way up.
        let java = ws.path().join("erm/src/public/nc/test/A.java");
        assert_eq!(find_module_xml_name(&java).unwrap(), "erm");
        // A directory recurses down first.
        assert_eq!(find_module_xml_name(&ws.path()).unwrap(), "ws");
        assert_eq!(find_module_xml_name(&ws.path().join("fct")).unwrap(), "fct");
    }

    #[test]
    fn plan_shows_the_module_and_display_path() {
        let ws = workspace();
        let java = ws.path().join("erm/src/public/nc/test/A.java");
        let rows = plan(&[java.to_string_lossy().replace('\\', "/")]);
        assert_eq!(rows[0].module, "erm");
        assert!(rows[0].display_path.starts_with("/erm/"), "{}", rows[0].display_path);
    }

    #[test]
    fn plan_expands_a_selected_directory_and_skips_excluded_files() {
        let ws = workspace();
        // `ExportPatchUtil.getFile` never exports component.xml.
        std::fs::write(ws.path().join("erm/component.xml"), "<component/>").unwrap();
        let dir = ws.path().join("erm").to_string_lossy().replace('\\', "/");
        let rows = plan(&[dir]);
        let paths: Vec<&str> = rows.iter().map(|r| r.path.as_str()).collect();
        assert!(paths.iter().any(|p| p.ends_with("/src/public/nc/test/A.java")), "{paths:?}");
        assert!(paths.iter().any(|p| p.ends_with("/resources/app.properties")), "{paths:?}");
        assert!(!paths.iter().any(|p| p.contains("component.xml")), "{paths:?}");
        assert!(rows.iter().all(|r| r.module == "erm"), "{rows:?}");
    }

    /// The user's workspace: a root `META-INF/module.xml` named after the project, with
    /// business components below that carry only `component.xml`. Exporting a component's
    /// files must name the component (`erm`), never the project root (`arcp`).
    #[test]
    fn component_xml_names_the_module_over_the_workspace_root() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("arcp");
        std::fs::create_dir_all(root.join("META-INF")).unwrap();
        std::fs::write(
            root.join("META-INF/module.xml"),
            "<?xml version=\"1.0\" encoding='gb2312'?>\n<module name=\"arcp\"></module>",
        )
        .unwrap();
        let comp = root.join("erm");
        std::fs::create_dir_all(comp.join("src/public/nc/test")).unwrap();
        // displayname must not be mistaken for the name attribute.
        std::fs::write(
            comp.join("component.xml"),
            "<?xml version=\"1.0\" encoding='gb2312'?>\n<module displayname=\"用友erm\" name=\"erm\"></module>",
        )
        .unwrap();
        let java = comp.join("src/public/nc/test/A.java");
        std::fs::write(&java, "class A {}").unwrap();

        assert_eq!(find_module_xml_name(&java).unwrap(), "erm");
        assert_eq!(module_root_of(&java).unwrap(), comp);
        assert_eq!(module_descriptor_name(&comp), "erm");
        let rows = plan(&[java.to_string_lossy().replace('\\', "/")]);
        assert_eq!(rows[0].module, "erm");
        assert!(rows[0].display_path.starts_with("/erm/"), "{}", rows[0].display_path);
    }

    #[test]
    fn exports_replacement_layout_and_zip() {
        let ws = workspace();
        let out = tempfile::tempdir().unwrap();
        // A compiler output IDEA would have produced: out/production/<ws>/nc/test/A.class
        let ws_name = ws.path().file_name().unwrap().to_string_lossy().into_owned();
        let classes = ws.path().join("out/production").join(&ws_name).join("nc/test");
        std::fs::create_dir_all(&classes).unwrap();
        std::fs::write(classes.join("A.class"), b"cafe").unwrap();
        std::fs::write(classes.join("A$1.class"), b"cafe").unwrap();

        let java = ws.path().join("erm/src/public/nc/test/A.java");
        let xml = ws.path().join("erm/src/public/nc/test/config.xml");
        let request = NccPatchRequest {
            patch_name: "patch_测试_V1".into(),
            export_path: out.path().to_string_lossy().into_owned(),
            include_src: true,
            patch_type: "BUG修复补丁".into(),
            priority: "高危补丁".into(),
            provider: "yonyou".into(),
            department: "1".into(),
            apply_version: "1811,1903".into(),
            can_applied_os: "Linux,Windows".into(),
            can_applied_middleware: "Weblogic".into(),
            can_applied_db: "Oracle 11".into(),
            bugs: vec![Bug { bug_num: "1001".into(), bug_desc: "登录失败".into() }],
            auto_client: true,
            files: vec![
                NccPatchFile { path: java.to_string_lossy().replace('\\', "/"), module: String::new() },
                NccPatchFile { path: xml.to_string_lossy().replace('\\', "/"), module: String::new() },
            ],
            ..NccPatchRequest::default()
        };
        let result = export(&request, ws.path(), true).unwrap();

        use std::io::Read;
        let patch_dir = out.path().join("patch_测试_V1");
        // The zip is the only deliverable: the folder it was built from is removed.
        assert!(!patch_dir.exists());
        let zip_file = std::fs::File::open(&result.zip_path).unwrap();
        let mut zip = zip::ZipArchive::new(zip_file).unwrap();
        let mut names: Vec<String> = Vec::new();
        for i in 0..zip.len() {
            names.push(zip.by_index(i).unwrap().name().unwrap().into_owned());
        }
        // public java → classes (class + inner + source), public resource → classes
        for expected in [
            "replacement/modules/erm/classes/nc/test/A.class",
            "replacement/modules/erm/classes/nc/test/A$1.class",
            "replacement/modules/erm/classes/nc/test/A.java",
            "replacement/modules/erm/classes/nc/test/config.xml",
        ] {
            assert!(names.iter().any(|n| n == expected), "{expected} missing from {names:?}");
        }
        // The trio.
        let mut install = String::new();
        zip.by_name("installpatch.xml").unwrap().read_to_string(&mut install).unwrap();
        assert!(install.contains("<from>/replacement/modules/</from>"), "{install}");
        let mut meta = String::new();
        zip.by_name("packmetadata.xml").unwrap().read_to_string(&mut meta).unwrap();
        assert!(meta.contains("<modifiedJavaClasses>"), "{meta}");
        assert!(meta.contains("nc.test.A"), "{meta}");
        assert!(meta.contains("<bugs>1001</bugs>"));
        assert!(meta.contains("<patchName>patch_测试_V1</patchName>"));
        let mut readme = String::new();
        zip.by_name("readme.txt").unwrap().read_to_string(&mut readme).unwrap();
        assert!(readme.contains("1001 - 登录失败"));
        assert!(result.file_count >= 2);
    }

    #[test]
    fn client_java_goes_to_hotwebs_when_the_home_is_nccloud() {
        let ws = workspace();
        let out = tempfile::tempdir().unwrap();
        let ws_name = ws.path().file_name().unwrap().to_string_lossy().into_owned();
        let classes = ws.path().join("out/production").join(&ws_name).join("nc/test");
        std::fs::create_dir_all(&classes).unwrap();
        std::fs::write(classes.join("Client.class"), b"cafe").unwrap();

        let client = ws.path().join("fct/src/client/nc/test/Client.java");
        let request = NccPatchRequest {
            patch_name: "patch_client".into(),
            export_path: out.path().to_string_lossy().into_owned(),
            auto_client: true,
            files: vec![NccPatchFile { path: client.to_string_lossy().replace('\\', "/"), module: String::new() }],
            ..NccPatchRequest::default()
        };
        let result = export(&request, ws.path(), true).unwrap();
        // The folder built for the zip is removed; the zip carries the hotwebs entry.
        assert!(!out.path().join("patch_client").exists());
        let mut zip = zip::ZipArchive::new(std::fs::File::open(&result.zip_path).unwrap()).unwrap();
        assert!(zip.by_name("replacement/hotwebs/nccloud/WEB-INF/classes/nc/test/Client.class").is_ok());
    }

    #[test]
    fn rejects_illegal_patch_names() {
        let ws = workspace();
        let out = tempfile::tempdir().unwrap();
        for bad in ["", "a/b", "a\\b", "a:b", "..x"] {
            let request = NccPatchRequest {
                patch_name: bad.into(),
                export_path: out.path().to_string_lossy().into_owned(),
                ..NccPatchRequest::default()
            };
            assert!(export(&request, ws.path(), true).is_err(), "{bad}");
        }
    }

    #[test]
    fn zip_entry_times_come_from_the_source_files() {
        // The default DateTime is 1980-01-01; a freshly written file carries the current year,
        // so anything below 2020 means the mtime was dropped.
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("patch");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("A.java"), "class A {}").unwrap();
        let zip = dir.path().join("p.zip");
        zip_dir(&src, &zip).unwrap();
        let mut archive = zip::ZipArchive::new(std::fs::File::open(&zip).unwrap()).unwrap();
        let entry = archive.by_name("A.java").unwrap();
        let year = entry.last_modified().map(|t| t.year()).unwrap_or(0);
        assert!(year >= 2020, "stamped {year}");
    }
}
