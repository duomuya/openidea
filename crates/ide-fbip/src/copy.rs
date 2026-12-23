//! Copy-to-Home actions (`CopyYyconfigAndUpmToHomeAction` / `CopyResourcesToHomeAction`):
//! yyconfig folders into `hotwebs/nccloud/WEB-INF/extend`, `*.upm` / `*.rest` into the
//! module's `META-INF`, and every `resources` folder into `home/resources`.

use serde::{Deserialize, Serialize};
use specta::Type;
use std::path::{Path, PathBuf};

/// What one copy run touched.
#[derive(Clone, Debug, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CopyResult {
    pub yyconfig_dirs: usize,
    pub meta_files: usize,
    pub resources_dirs: usize,
    /// `home/modules/<name>/META-INF` targets that received `.upm` / `.rest` files.
    pub meta_targets: Vec<String>,
}

/// `ExportPatchUtil.findModuleXmlName` (same rules) for a path inside a module.
fn module_name_of(path: &Path) -> Option<String> {
    let mut current = Some(path);
    while let Some(dir) = current {
        if let Some(name) = crate::patch::module_xml_name(dir) {
            return Some(name);
        }
        current = dir.parent();
    }
    None
}

/// Walks up from `path` for a `META-INF/module.xml` — used when the selection is a file.
fn module_name_for_file(path: &Path) -> Option<String> {
    module_name_of(path)
}

/// The nearest ancestor holding `META-INF/module.xml` (the module root).
fn module_root(path: &Path) -> Option<PathBuf> {
    let mut current = Some(path);
    while let Some(dir) = current {
        if dir.join("META-INF").join("module.xml").is_file() {
            return Some(dir.to_path_buf());
        }
        current = dir.parent();
    }
    None
}

fn copy_dir(from: &Path, to: &Path) -> Result<usize, String> {
    let mut count = 0;
    let Ok(entries) = std::fs::read_dir(from) else { return Ok(0) };
    for entry in entries.filter_map(|e| e.ok().map(|e| e.path())) {
        if entry.is_dir() {
            count += copy_dir(&entry, &to.join(entry.file_name().unwrap_or_default()))?;
        } else {
            let target = to.join(entry.file_name().unwrap_or_default());
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            std::fs::copy(&entry, &target).map_err(|e| e.to_string())?;
            count += 1;
        }
    }
    Ok(count)
}

/// `findAndProcessModules`: every module below `root` (or the root itself when it holds a
/// `META-INF/module.xml`), plus the module covering a selected file.
fn collect_modules(root: &Path, out: &mut Vec<PathBuf>) {
    if root.join("META-INF").join("module.xml").is_file() {
        out.push(root.to_path_buf());
        return;
    }
    let Ok(entries) = std::fs::read_dir(root) else { return };
    let mut children: Vec<PathBuf> = entries.filter_map(|e| e.ok().map(|e| e.path())).collect();
    children.sort();
    for child in children {
        if child.is_dir() && !child.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.')) {
            collect_modules(&child, out);
        }
    }
}

/// `CopyYyconfigAndUpmToHomeAction`: yyconfig folders → `hotwebs/nccloud/WEB-INF/extend`,
/// `*.upm` / `*.rest` under the module → `home/modules/<module>/META-INF`.
pub fn copy_yyconfig_and_meta(home: &Path, selections: &[String]) -> Result<CopyResult, String> {
    let mut result = CopyResult::default();
    let mut modules: Vec<PathBuf> = Vec::new();
    for selection in selections {
        let path = Path::new(selection);
        if path.is_dir() {
            collect_modules(path, &mut modules);
        } else if let Some(root) = module_root(path) {
            if !modules.contains(&root) {
                modules.push(root);
            }
        }
    }
    modules.sort();
    modules.dedup();

    for module in &modules {
        // yyconfig: `src/client/yyconfig` anywhere below the module.
        let mut yyconfigs = Vec::new();
        find_dir_named(module, "yyconfig", &mut yyconfigs, 0);
        for dir in &yyconfigs {
            // Only the ones under src/client (the plugin checks `<module>/src/client/yyconfig`).
            let normalized = dir.to_string_lossy().replace('\\', "/");
            if normalized.contains("src/client/yyconfig") {
                let target = home.join("hotwebs").join("nccloud").join("WEB-INF").join("extend").join("yyconfig");
                copy_dir(dir, &target)?;
                result.yyconfig_dirs += 1;
            }
        }
        // *.upm / *.rest under any META-INF of the module.
        let mut meta_files = Vec::new();
        find_meta_descriptors(module, &mut meta_files);
        if !meta_files.is_empty() {
            let name = module_name_of(module)
                .unwrap_or_else(|| module.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
            let target = home.join("modules").join(&name).join("META-INF");
            std::fs::create_dir_all(&target).map_err(|e| e.to_string())?;
            for file in &meta_files {
                let file_name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                std::fs::copy(file, target.join(&file_name)).map_err(|e| e.to_string())?;
                result.meta_files += 1;
            }
            result.meta_targets.push(target.to_string_lossy().replace('\\', "/"));
        }
    }
    Ok(result)
}

/// Finds directories named `name` below `root` (the plugin recurses without a depth cap
/// but only ever meets it under `src/client`).
fn find_dir_named(root: &Path, name: &str, out: &mut Vec<PathBuf>, depth: usize) {
    if depth > 12 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(root) else { return };
    for entry in entries.filter_map(|e| e.ok().map(|e| e.path())) {
        if !entry.is_dir() {
            continue;
        }
        if entry.file_name().is_some_and(|n| n == name) {
            out.push(entry.clone());
        }
        find_dir_named(&entry, name, out, depth + 1);
    }
}

/// `.upm` / `.rest` files under any `META-INF` directory of the module.
fn find_meta_descriptors(root: &Path, out: &mut Vec<PathBuf>) {
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for entry in entries.filter_map(|e| e.ok().map(|e| e.path())) {
            if entry.is_dir() {
                stack.push(entry);
                continue;
            }
            let is_meta = entry.parent().and_then(|p| p.file_name()).is_some_and(|n| n == "META-INF");
            let lower = entry.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
            if is_meta && (lower.ends_with(".upm") || lower.ends_with(".rest")) {
                out.push(entry);
            }
        }
    }
}

/// `CopyResourcesToHomeAction`: every `resources` folder below each module root →
/// `home/resources`.
pub fn copy_resources(home: &Path, selections: &[String]) -> Result<CopyResult, String> {
    let mut result = CopyResult::default();
    let mut roots: Vec<PathBuf> = Vec::new();
    for selection in selections {
        let path = Path::new(selection);
        if path.is_dir() {
            roots.push(path.to_path_buf());
        } else if let Some(root) = module_root(path) {
            roots.push(root);
        } else if let Some(parent) = path.parent() {
            roots.push(parent.to_path_buf());
        }
    }
    roots.sort();
    roots.dedup();
    let target = home.join("resources");
    for root in &roots {
        let mut resource_dirs = Vec::new();
        find_dir_named(root, "resources", &mut resource_dirs, 0);
        for dir in &resource_dirs {
            copy_dir(dir, &target)?;
            result.resources_dirs += 1;
        }
    }
    Ok(result)
}

/// `UpdataClassesAction` needs to know whether the home has an action index to refresh;
/// the classpath rescan itself is `crate::classpath::home_libraries`.
pub fn has_yyconfig(home: &Path) -> bool {
    home.join("hotwebs").join("nccloud").join("WEB-INF").join("extend").join("yyconfig").join("modules").is_dir()
        || home.join("hotwebs").join("fbip").join("WEB-INF").join("extend").join("yyconfig").join("modules").is_dir()
}

/// Exposed for the copy actions: the module name of a selected file.
pub fn file_module_name(path: &Path) -> Option<String> {
    module_name_for_file(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn workspace() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for module in ["erm", "fct"] {
            let base = dir.path().join(module);
            std::fs::create_dir_all(base.join("META-INF")).unwrap();
            std::fs::write(base.join("META-INF/module.xml"), format!("<module name=\"{module}\"></module>")).unwrap();
            std::fs::create_dir_all(base.join("src/client/yyconfig/modules/demo")).unwrap();
            std::fs::write(base.join("src/client/yyconfig/modules/demo/a.xml"), "<a/>").unwrap();
            std::fs::create_dir_all(base.join("META-INF")).unwrap();
            std::fs::write(base.join("META-INF/demo.upm"), "<upm/>").unwrap();
            std::fs::create_dir_all(base.join("resources/lang")).unwrap();
            std::fs::write(base.join("resources/lang/x.properties"), "k=v").unwrap();
        }
        dir
    }

    #[test]
    fn copies_yyconfig_upm_and_resources_into_home() {
        let ws = workspace();
        let home = tempfile::tempdir().unwrap();
        let selections = vec![
            ws.path().join("erm").to_string_lossy().replace('\\', "/"),
            ws.path().join("fct/src/client/yyconfig/modules/demo/a.xml").to_string_lossy().replace('\\', "/"),
        ];
        let result = copy_yyconfig_and_meta(home.path(), &selections).unwrap();
        // erm + fct (the file's module).
        assert_eq!(result.yyconfig_dirs, 2, "{result:?}");
        assert_eq!(result.meta_files, 2, "{result:?}");
        assert!(home.path().join("hotwebs/nccloud/WEB-INF/extend/yyconfig/modules/demo/a.xml").is_file());
        assert!(home.path().join("modules/erm/META-INF/demo.upm").is_file());
        assert!(home.path().join("modules/fct/META-INF/demo.upm").is_file());

        let res = copy_resources(home.path(), &[ws.path().join("erm").to_string_lossy().replace('\\', "/")]).unwrap();
        assert_eq!(res.resources_dirs, 1);
        assert!(home.path().join("resources/lang/x.properties").is_file());
    }
}
