//! Home classpath scanning (`LibraryUtil`): the jar and `classes` folders the plugin
//! registers as project libraries, deduplicated by file name with the highest version of
//! each jar kept. Feeds both "更新 Home 类路径" and the middleware / client launches.

use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// One library entry of the Project Structure (the plugin's `Library` groups).
#[derive(Clone, Debug, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct HomeLibrary {
    pub name: String,
    /// Absolute paths: a `classes` / `resources` folder or a `.jar`.
    pub entries: Vec<String>,
}

/// `LibraryUtil.getJarAndClasses(scanPath, hasLibPath)`: the `classes` folder (when it has
/// files) plus the `*.jar` of `scanPath/lib` — or of `scanPath` itself when `has_lib_path`
/// is false.
fn jars_and_classes(scan_path: &Path, has_lib_path: bool, out: &mut Vec<PathBuf>) {
    let classes = scan_path.join("classes");
    if classes.is_dir() && std::fs::read_dir(&classes).map(|mut e| e.next().is_some()).unwrap_or(false) {
        out.push(classes);
    }
    let jar_dir = if has_lib_path { scan_path.join("lib") } else { scan_path.to_path_buf() };
    let Ok(entries) = std::fs::read_dir(&jar_dir) else { return };
    let mut jars: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_file() && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("jar")))
        .collect();
    jars.sort();
    out.extend(jars);
}

/// `JarInfoVO`: `name-version.jar` split into the base name and the version.
fn jar_identity(path: &Path) -> (String, String) {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    // `-([\d.]+)\.jar` — the last `-` run of digits/dots before `.jar`.
    if let Some(stem) = name.strip_suffix(".jar") {
        if let Some(dash) = stem.rfind('-') {
            let version = &stem[dash + 1..];
            if !version.is_empty() && version.chars().all(|c| c.is_ascii_digit() || c == '.') {
                return (stem[..dash].to_owned(), version.to_owned());
            }
        }
    }
    (name, "0".to_owned())
}

/// `LibraryUtil.compareVersions`: numeric segments, missing segments count as 0.
fn compare_versions(a: &str, b: &str) -> std::cmp::Ordering {
    let left: Vec<&str> = a.split('.').collect();
    let right: Vec<&str> = b.split('.').collect();
    for i in 0..left.len().max(right.len()) {
        let l = left.get(i).and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
        let r = right.get(i).and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
        match l.cmp(&r) {
            std::cmp::Ordering::Equal => continue,
            other => return other,
        }
    }
    std::cmp::Ordering::Equal
}

/// `LibraryUtil.getDistinctJarPath`: keep a jar only when its file name was not seen in an
/// earlier library, and among the same base name keep the highest version.
fn dedup(jars: Vec<PathBuf>, seen: &mut HashSet<String>, out: &mut Vec<PathBuf>) {
    // Non-jar entries (classes folders) always pass through.
    let (dirs, jars): (Vec<PathBuf>, Vec<PathBuf>) =
        jars.into_iter().partition(|p| !p.extension().is_some_and(|e| e.eq_ignore_ascii_case("jar")));
    out.extend(dirs);
    // Group the jars by base name to resolve versions inside this batch.
    let mut by_base: Vec<(String, String, PathBuf)> = Vec::new();
    for jar in jars {
        let (base, version) = jar_identity(&jar);
        by_base.push((base, version, jar));
    }
    let mut kept: Vec<PathBuf> = Vec::new();
    let mut i = 0;
    while i < by_base.len() {
        let base = by_base[i].0.clone();
        let mut best = i;
        let mut j = i + 1;
        while j < by_base.len() && by_base[j].0 == base {
            if compare_versions(&by_base[j].1, &by_base[best].1) == std::cmp::Ordering::Greater {
                best = j;
            }
            j += 1;
        }
        let (_, _, path) = &by_base[best];
        let file_name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if !seen.contains(&file_name) {
            seen.insert(file_name);
            kept.push(path.clone());
        }
        i = j;
    }
    out.extend(kept);
}

/// The plugin's library groups in registration order (the classpath of a launch is the
/// union of these).
fn groups(home: &Path) -> Vec<(String, Vec<PathBuf>)> {
    let mut out: Vec<(String, Vec<PathBuf>)> = Vec::new();
    let mut push = |name: &str, mut entries: Vec<PathBuf>| {
        entries.sort();
        out.push((name.to_owned(), entries));
    };

    let mut ant = Vec::new();
    jars_and_classes(&home.join("ant"), true, &mut ant);
    push("Ant_Library", ant);

    let mut common = Vec::new();
    jars_and_classes(&home.join("external"), true, &mut common);
    jars_and_classes(&home.join("lib"), false, &mut common);
    push("Product_Common_Library", common);

    let mut middleware = Vec::new();
    jars_and_classes(&home.join("middleware"), false, &mut middleware);
    push("Middleware_Library", middleware);

    let mut framework = Vec::new();
    jars_and_classes(&home.join("framework"), false, &mut framework);
    push("Framework_Library", framework);

    // Per-module extension / hyext / plain jars under home/modules.
    let mut module_jars: Vec<(String, Vec<PathBuf>)> = [
        ("Extension_Public_Library", "extension"),
        ("Hyext_Public_Library", "hyext"),
        ("Module_Public_Library", ""),
        ("Extension_Client_Library", "client/extension"),
        ("Hyext_Client_Library", "client/hyext"),
        ("Module_Client_Library", "client"),
        ("Extension_Private_Library", "META-INF/extension"),
        ("Hyext_Private_Library", "META-INF/hyext"),
        ("Module_Private_Library", "META-INF"),
    ]
    .iter()
    .map(|(name, _)| (name.to_string(), Vec::new()))
    .collect();
    if let Ok(modules) = std::fs::read_dir(home.join("modules")) {
        let mut module_dirs: Vec<PathBuf> =
            modules.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.is_dir()).collect();
        module_dirs.sort();
        for module in module_dirs {
            for (name, rel) in [
                ("Extension_Public_Library", "extension"),
                ("Hyext_Public_Library", "hyext"),
                ("Module_Public_Library", ""),
                ("Extension_Client_Library", "client/extension"),
                ("Hyext_Client_Library", "client/hyext"),
                ("Module_Client_Library", "client"),
                ("Extension_Private_Library", "META-INF/extension"),
                ("Hyext_Private_Library", "META-INF/hyext"),
                ("Module_Private_Library", "META-INF"),
            ] {
                if let Some(slot) = module_jars.iter_mut().find(|(n, _)| *n == name) {
                    jars_and_classes(&module.join(rel), true, &mut slot.1);
                }
            }
            // `META-INF/extra` joins the private group without its own lib folder.
            if let Some(slot) = module_jars.iter_mut().find(|(n, _)| *n == "Module_Private_Library") {
                jars_and_classes(&module.join("META-INF").join("extra"), false, &mut slot.1);
            }
        }
    }
    for (name, entries) in module_jars {
        push(&name, entries);
    }

    let mut lang = Vec::new();
    jars_and_classes(&home.join("langlib"), false, &mut lang);
    push("Module_Lang_Library", lang);

    let mut ejb = Vec::new();
    jars_and_classes(&home.join("ejb"), false, &mut ejb);
    push("Generated_EJB", ejb);

    let mut ncc = Vec::new();
    jars_and_classes(&home.join("hotwebs").join("nccloud").join("WEB-INF"), true, &mut ncc);
    push("NCCloud_Library", ncc);

    let mut ncchr = Vec::new();
    jars_and_classes(&home.join("hotwebs").join("ncchr").join("WEB-INF"), true, &mut ncchr);
    push("NCCHr_Library", ncchr);

    let resources = home.join("resources");
    if resources.is_dir() {
        push("resources", vec![resources]);
    }
    out
}

/// `LibraryUtil.initLibrary`: every home library with cross-library jar de-duplication.
pub fn home_libraries(home: &Path) -> Vec<HomeLibrary> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for (name, entries) in groups(home) {
        let mut kept = Vec::new();
        dedup(entries, &mut seen, &mut kept);
        if !kept.is_empty() {
            out.push(HomeLibrary {
                name,
                entries: kept.iter().map(|p| p.to_string_lossy().replace('\\', "/")).collect(),
            });
        }
    }
    out
}

/// The launch classpath: every home jar / classes folder, plus the compiled output of the
/// opened project (`out/production/*`, `target/classes`).
pub fn launch_classpath(home: &Path, project_root: &Path) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out: Vec<PathBuf> = Vec::new();
    for lib in home_libraries(home) {
        let entries: Vec<PathBuf> = lib.entries.iter().map(PathBuf::from).collect();
        dedup(entries, &mut seen, &mut out);
    }
    // Compiled output of this project.
    let mut outputs = Vec::new();
    if let Ok(entries) = std::fs::read_dir(project_root.join("out").join("production")) {
        for entry in entries.filter_map(|e| e.ok().map(|e| e.path())) {
            if entry.is_dir() {
                outputs.push(entry);
            }
        }
    }
    for candidate in [project_root.join("target").join("classes")] {
        if candidate.is_dir() {
            outputs.push(candidate);
        }
    }
    for dir in outputs {
        if seen.insert(dir.to_string_lossy().to_lowercase()) {
            out.push(dir);
        }
    }
    out.iter().map(|p| p.to_string_lossy().replace('\\', "/")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scans_library_groups_and_dedups_jars() {
        let home = tempfile::tempdir().unwrap();
        let root = home.path();
        for rel in [
            "ant/lib/a-common-1.0.jar",
            "lib/a-common-1.0.jar", // same file name in a later library: dropped
            "lib/both-1.0.jar",
            "lib/both-2.0.jar", // same batch, higher version wins
            "lib/unique.jar",
            "middleware/core.jar",
            "hotwebs/nccloud/WEB-INF/lib/web.jar",
            "hotwebs/nccloud/WEB-INF/classes/com/x/Y.class",
            "resources/lang/z.properties",
        ] {
            let path = root.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, b"x").unwrap();
        }
        let libs = home_libraries(root);
        let names: Vec<&str> = libs.iter().map(|l| l.name.as_str()).collect();
        assert!(names.contains(&"Ant_Library"), "{names:?}");
        assert!(names.contains(&"Product_Common_Library"));
        assert!(names.contains(&"Middleware_Library"));
        assert!(names.contains(&"NCCloud_Library"));
        assert!(names.contains(&"resources"));

        let all: Vec<&String> = libs.iter().flat_map(|l| l.entries.iter()).collect();
        // Same file name across libraries: only the first library keeps it.
        let commons: Vec<&&String> = all.iter().filter(|e| e.contains("a-common")).collect();
        assert_eq!(commons.len(), 1, "{all:?}");
        assert!(commons[0].contains("ant/lib/a-common-1.0.jar"), "{commons:?}");
        // Same base name inside one batch: the higher version wins.
        let both: Vec<&&String> = all.iter().filter(|e| e.contains("both-")).collect();
        assert_eq!(both.len(), 1, "{all:?}");
        assert!(both[0].contains("both-2.0.jar"), "{both:?}");
        // The classes folder is an entry of NCCloud_Library.
        assert!(all.iter().any(|e| e.contains("WEB-INF/classes")), "{all:?}");
    }

    #[test]
    fn launch_classpath_includes_project_output() {
        let home = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(project.path().join("out/production/ws")).unwrap();
        std::fs::create_dir_all(home.path().join("middleware")).unwrap();
        std::fs::write(home.path().join("middleware/core.jar"), b"x").unwrap();
        let cp = launch_classpath(home.path(), project.path());
        assert!(cp.iter().any(|e| e.ends_with("core.jar")), "{cp:?}");
        assert!(cp.iter().any(|e| e.contains("out/production/ws")), "{cp:?}");
    }
}
