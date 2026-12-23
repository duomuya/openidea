//! iDOC project detection: a multi-module Maven aggregator (`<packaging>pom</packaging>` and
//! `<modules>`) above the file; the module is its first directory, and the services a module
//! is deployed as come from [`services_for_module`].

use crate::after;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Deployed services (`{service}`) a source module ends up in.
pub const ALL_SERVICES: [&str; 4] = ["cloudrecord-file", "cloudrecord-imw", "cloudrecord-metadata", "cloudrecord-web"];

/// Shared library module: its classes are deployed with every service.
pub const SHARED_MODULE: &str = "idoc-core";

/// The services a module is deployed as (the directory name unless the deploy renames it).
pub fn services_for_module(module: &str) -> Vec<String> {
    if module == SHARED_MODULE {
        return ALL_SERVICES.iter().map(|s| (*s).to_owned()).collect();
    }
    let mapped = match module {
        "idoc-service-file" => Some("cloudrecord-file"),
        "idoc-archive-middleground-domain" => Some("cloudrecord-imw"),
        _ => None,
    };
    vec![mapped.unwrap_or(module).to_owned()]
}

#[derive(Clone, Debug)]
pub struct IdocFileInfo {
    pub project_root: PathBuf,
    pub module: String,
    /// Path under `src/main/java` (no `.java`) or `src/main/resources`.
    pub package_path: Option<String>,
}

/// Finds iDOC project membership, caching the "is this a multi-module aggregator" answers.
#[derive(Default)]
pub struct Detector {
    multi_module: HashMap<PathBuf, bool>,
}

impl Detector {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn detect(&mut self, path: &Path) -> Option<IdocFileInfo> {
        let normalized = path.to_string_lossy().replace('\\', "/");
        for dir in path.ancestors().skip(1) {
            let pom = dir.join("pom.xml");
            if pom.is_file() && self.is_multi_module(dir) {
                let module = module_name(&normalized, dir)?;
                return Some(IdocFileInfo {
                    project_root: dir.to_path_buf(),
                    module,
                    package_path: package_path(&normalized),
                });
            }
        }
        None
    }

    fn is_multi_module(&mut self, dir: &Path) -> bool {
        if let Some(cached) = self.multi_module.get(dir) {
            return *cached;
        }
        let result = std::fs::read_to_string(dir.join("pom.xml"))
            .map(|pom| pom.contains("<packaging>pom</packaging>") && pom.contains("<modules>"))
            .unwrap_or(false);
        self.multi_module.insert(dir.to_path_buf(), result);
        result
    }
}

/// The directory under `root` the file belongs to.
fn module_name(normalized: &str, root: &Path) -> Option<String> {
    let root = root.to_string_lossy().replace('\\', "/");
    let relative = normalized.strip_prefix(&format!("{root}/"))?;
    Some(relative.split('/').next().unwrap_or(relative).to_owned())
}

/// `com/yonyou/x/Foo` for Java sources, `mapper/Foo.xml` for resources, `None` elsewhere.
fn package_path(normalized: &str) -> Option<String> {
    if let Some(rest) = after(normalized, "/src/main/java/") {
        return Some(rest.strip_suffix(".java").unwrap_or(rest).to_owned());
    }
    after(normalized, "/src/main/resources/").map(str::to_owned)
}

/// The `.class` files a Java source compiled to: `target/classes` first, then the war
/// output `target/{module}/WEB-INF/classes`; the first directory that has the class
/// wins, its anonymous inner classes (`Foo$*.class`) included.
pub fn find_class_files(java: &Path, module: &str, root: &Path) -> Vec<PathBuf> {
    let normalized = java.to_string_lossy().replace('\\', "/");
    let Some(package) = after(&normalized, "/src/main/java/") else {
        return Vec::new();
    };
    let package = package.strip_suffix(".java").unwrap_or(package);
    let module_dir = root.join(module);
    let candidates = [
        module_dir.join("target/classes").join(format!("{package}.class")),
        module_dir.join("target").join(module).join("WEB-INF/classes").join(format!("{package}.class")),
    ];
    for main_class in candidates {
        if !main_class.is_file() {
            continue;
        }
        let mut classes = vec![main_class.clone()];
        if let (Some(dir), Some(name)) = (main_class.parent(), main_class.file_stem().and_then(|s| s.to_str())) {
            let prefix = format!("{name}$");
            if let Ok(entries) = std::fs::read_dir(dir) {
                let mut inner: Vec<PathBuf> = entries
                    .filter_map(|entry| entry.ok().map(|e| e.path()))
                    .filter(|path| {
                        path.extension().is_some_and(|ext| ext == "class")
                            && path
                                .file_stem()
                                .and_then(|stem| stem.to_str())
                                .is_some_and(|stem| stem.starts_with(&prefix))
                    })
                    .collect();
                inner.sort();
                classes.extend(inner);
            }
        }
        return classes;
    }
    Vec::new()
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

    #[test]
    fn shared_module_deploys_to_every_service() {
        assert_eq!(services_for_module("idoc-core"), ALL_SERVICES.to_vec());
        assert_eq!(services_for_module("idoc-service-file"), vec!["cloudrecord-file"]);
        assert_eq!(services_for_module("cloudrecord-web"), vec!["cloudrecord-web"]);
    }

    #[test]
    fn detects_the_module_and_package() {
        let root = project();
        let java = root.path().join("idoc-core/src/main/java/com/yonyou/core/A.java");
        fs::create_dir_all(java.parent().unwrap()).unwrap();
        fs::write(&java, "").unwrap();
        let mut detector = Detector::new();
        let info = detector.detect(&java).unwrap();
        assert_eq!(info.module, "idoc-core");
        assert_eq!(info.package_path.as_deref(), Some("com/yonyou/core/A"));
        assert_eq!(info.project_root, root.path());
    }

    #[test]
    fn a_pom_without_modules_is_not_the_project_root() {
        let root = project();
        fs::create_dir_all(root.path().join("idoc-core")).unwrap();
        fs::write(root.path().join("idoc-core/pom.xml"), "<project/>").unwrap();
        let java = root.path().join("idoc-core/src/main/java/A.java");
        fs::create_dir_all(java.parent().unwrap()).unwrap();
        fs::write(&java, "").unwrap();
        let info = Detector::new().detect(&java).unwrap();
        assert_eq!(info.module, "idoc-core");
    }

    #[test]
    fn finds_the_war_output_and_anonymous_classes() {
        let root = project();
        let module = root.path().join("idoc-core");
        let classes = module.join("target/idoc-core/WEB-INF/classes/com/yonyou");
        fs::create_dir_all(&classes).unwrap();
        for name in ["A.class", "A$1.class", "A$2.class", "B.class"] {
            fs::write(classes.join(name), "").unwrap();
        }
        let java = module.join("src/main/java/com/yonyou/A.java");
        let found = find_class_files(&java, "idoc-core", root.path());
        assert_eq!(found.len(), 3);
        assert!(found[0].ends_with("A.class"));
        assert!(found.iter().any(|p| p.ends_with("A$2.class")));
        assert!(!found.iter().any(|p| p.ends_with("B.class")));
    }
}
