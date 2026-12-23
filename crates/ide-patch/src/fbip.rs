//! FBIP 8.2 patch export: five project shapes, `target/classes` lookup and the
//! `webapps/fbip` layout.

use crate::{ExportFile, PatchKind, PatchPlan, PatchRow, RowStatus, after};
use std::path::{Path, PathBuf};

/// FBIP project shapes, as detected from the nearest `pom.xml`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProjectType {
    /// Multi-module Maven with `client` / `private` source roots.
    Split,
    /// Single module whose `src/main/java` holds one directory per module.
    Flat,
    /// Single module packed as a war.
    War,
    Unknown,
}

fn read_pom(dir: &Path) -> Option<String> {
    std::fs::read_to_string(dir.join("pom.xml")).ok()
}

/// The nearest directory above `from` (inclusive of `from`'s parents) holding a pom.
fn nearest_pom(from: &Path) -> Option<PathBuf> {
    from.ancestors().skip(1).find(|dir| dir.join("pom.xml").is_file()).map(Path::to_path_buf)
}

pub fn detect_type(dir: &Path) -> ProjectType {
    let Some(pom) = read_pom(dir) else { return ProjectType::Unknown };
    if pom.contains("<packaging>war</packaging>") {
        return ProjectType::War;
    }
    if has_split_sources(dir) {
        return ProjectType::Split;
    }
    if has_module_directories(dir) {
        return ProjectType::Flat;
    }
    ProjectType::Unknown
}

fn has_split_sources(dir: &Path) -> bool {
    let Ok(entries) = std::fs::read_dir(dir) else { return false };
    entries.filter_map(|e| e.ok().map(|e| e.path())).any(|child| {
        child.is_dir()
            && child.file_name().and_then(|n| n.to_str()).is_some_and(|name| !name.starts_with('.'))
            && (child.join("main/java/client").is_dir() || child.join("main/java/private").is_dir())
    })
}

fn has_module_directories(dir: &Path) -> bool {
    let Ok(entries) = std::fs::read_dir(dir.join("src/main/java")) else { return false };
    let count = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|child| {
            child.is_dir()
                && child.file_name().and_then(|n| n.to_str()).is_some_and(|name| !name.starts_with('.'))
                && ["nc", "nccloud", "com"].iter().any(|pkg| child.join(pkg).is_dir())
        })
        .count();
    count > 3
}

/// The directory whose `target/classes` holds this source's classes.
pub fn module_root(path: &str, kind: ProjectType) -> Option<String> {
    let anchor = match kind {
        ProjectType::Split => {
            ["/src/main/java/client/", "/src/main/java/private/"].iter().filter_map(|marker| path.find(marker)).min()?
        }
        ProjectType::Flat => path.find("/src/main/java/")?,
        ProjectType::War => path.find("/src/main/")?,
        ProjectType::Unknown => return None,
    };
    Some(path[..anchor].to_owned())
}

/// The package path (`nc/ui/gl/Foo`) the class file sits at.
pub fn package_path(path: &str, kind: ProjectType) -> Option<String> {
    let rest = match kind {
        ProjectType::Split => {
            after(path, "/src/main/java/client/").or_else(|| after(path, "/src/main/java/private/"))?
        }
        ProjectType::Flat => {
            let rest = after(path, "/src/main/java/")?;
            rest.split_once('/')?.1
        }
        ProjectType::War | ProjectType::Unknown => return None,
    };
    Some(rest.strip_suffix(".java").unwrap_or(rest).to_owned())
}

fn class_files(java: &Path, kind: ProjectType) -> Vec<PathBuf> {
    let normalized = java.to_string_lossy().replace('\\', "/");
    let (Some(root), Some(package)) = (module_root(&normalized, kind), package_path(&normalized, kind)) else {
        return Vec::new();
    };
    let dir =
        Path::new(&root).join("target/classes").join(package.rsplit_once('/').map(|(parent, _)| parent).unwrap_or(""));
    let name = package.rsplit('/').next().unwrap_or(&package);
    let main = dir.join(format!("{name}.class"));
    let mut found = Vec::new();
    if main.is_file() {
        found.push(main);
    }
    if let Ok(entries) = std::fs::read_dir(&dir) {
        let prefix = format!("{name}$");
        let mut inner: Vec<PathBuf> = entries
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|path| {
                path.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with(&prefix) && n.ends_with(".class"))
            })
            .collect();
        inner.sort();
        found.extend(inner);
    }
    found
}

/// The project name (highest pom) and module name of a file.
fn project_and_module(path: &str, kind: ProjectType) -> (String, String) {
    let dir = Path::new(path);
    let mut module = "-".to_owned();
    let mut project = "未知项目".to_owned();
    match kind {
        ProjectType::Split | ProjectType::Flat | ProjectType::War => {
            let poms: Vec<PathBuf> =
                dir.ancestors().skip(1).filter(|d| d.join("pom.xml").is_file()).map(Path::to_path_buf).collect();
            // A split project's name is its top aggregator; flat and war projects use the nearest pom.
            let named = if kind == ProjectType::Split { poms.last() } else { poms.first() };
            if let Some(pom) = named {
                project = pom.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or(project);
            }
            match kind {
                ProjectType::Split => {
                    if let Some(deepest) = poms.first() {
                        module = deepest.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or(module);
                    }
                }
                ProjectType::Flat => {
                    if let Some(rest) = after(path, "/src/main/java/") {
                        module = rest.split('/').next().unwrap_or(rest).to_owned();
                    }
                }
                _ => {}
            }
        }
        ProjectType::Unknown => {}
    }
    (project, module)
}

pub fn plan(paths: &[PathBuf]) -> PatchPlan {
    let collected = crate::collect::collect(paths);
    let rows = collected.files.iter().map(|path| row(path)).collect();
    PatchPlan { kind: PatchKind::Fbip, rows, excluded: collected.excluded }
}

pub fn row(path: &Path) -> PatchRow {
    let normalized = path.to_string_lossy().replace('\\', "/");
    let file_name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let kind = nearest_pom(path).map(|dir| detect_type(&dir)).unwrap_or(ProjectType::Unknown);
    let (project, module) = project_and_module(&normalized, kind);
    let status = if file_name.ends_with(".java") && kind != ProjectType::Unknown {
        let classes = class_files(path, kind);
        if classes.is_empty() {
            RowStatus::Unmapped
        } else if kind == ProjectType::War {
            // War modules keep sources under `src/main/java`; the plugin maps only A/B classes.
            RowStatus::Unmapped
        } else {
            RowStatus::Present
        }
    } else {
        RowStatus::Copy
    };
    let target_path = if status == RowStatus::Present {
        class_files(path, kind)[0].to_string_lossy().into_owned()
    } else {
        normalized.clone()
    };
    PatchRow {
        path: normalized,
        file_name,
        module,
        services: vec![project],
        shared: false,
        target_path,
        status,
        detail: String::new(),
        applicable: true,
    }
}

#[derive(Clone, Debug, Default)]
pub struct FbipExport {
    pub files: Vec<ExportFile>,
    pub missing_class_count: usize,
}

pub fn export(selected: &[PathBuf], include_sources: bool) -> FbipExport {
    let mut out = FbipExport::default();
    for path in selected {
        let kind = nearest_pom(path).map(|root| detect_type(&root)).unwrap_or(ProjectType::Unknown);
        let normalized = path.to_string_lossy().replace('\\', "/");
        let file_name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if file_name.ends_with(".java") {
            if kind != ProjectType::Split && kind != ProjectType::Flat {
                out.missing_class_count += 1;
                continue;
            }
            let classes = class_files(path, kind);
            if classes.is_empty() {
                out.missing_class_count += 1;
                continue;
            }
            for class in &classes {
                let class_path = class.to_string_lossy().replace('\\', "/");
                if let Some(relative) = after(&class_path, "/target/classes/") {
                    out.files.push(ExportFile::new(class, format!("webapps/fbip/WEB-INF/classes/{relative}"), true));
                }
            }
            if include_sources && let Some(package) = package_path(&normalized, kind) {
                out.files.push(ExportFile::new(path, format!("webapps/fbip/WEB-INF/classes/{package}.java"), false));
            }
        } else {
            if !path.is_file() {
                continue;
            }
            let target = if let Some(relative) = after(&normalized, "/src/main/webapp/") {
                format!("webapps/fbip/{relative}")
            } else if let Some(relative) = after(&normalized, "/src/main/resources/") {
                format!("webapps/fbip/WEB-INF/classes/{relative}")
            } else {
                format!("webapps/fbip/{file_name}")
            };
            out.files.push(ExportFile::new(path, target, false));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn pom(dir: &Path, content: &str) {
        fs::write(dir.join("pom.xml"), content).unwrap();
    }

    #[test]
    fn detects_split_and_flat_projects() {
        let split = tempfile::tempdir().unwrap();
        pom(split.path(), "<project/>");
        fs::create_dir_all(split.path().join("m1/src/main/java/client/nc")).unwrap();
        pom(&split.path().join("m1"), "<project/>");
        assert_eq!(detect_type(&split.path().join("m1")), ProjectType::Split);

        let flat = tempfile::tempdir().unwrap();
        pom(flat.path(), "<project/>");
        for name in ["a", "b", "c", "d"] {
            fs::create_dir_all(flat.path().join(format!("src/main/java/{name}/nc"))).unwrap();
        }
        assert_eq!(detect_type(flat.path()), ProjectType::Flat);

        let war = tempfile::tempdir().unwrap();
        pom(war.path(), "<project><packaging>war</packaging></project>");
        assert_eq!(detect_type(war.path()), ProjectType::War);
    }

    #[test]
    fn maps_split_sources_to_classes_and_sources() {
        let root = tempfile::tempdir().unwrap();
        pom(root.path(), "<project/>");
        fs::create_dir_all(root.path().join("m1")).unwrap();
        pom(&root.path().join("m1"), "<project/>");
        let java = root.path().join("m1/src/main/java/client/nc/gl/Voucher.java");
        fs::create_dir_all(java.parent().unwrap()).unwrap();
        fs::write(&java, "").unwrap();
        let class = root.path().join("m1/target/classes/nc/gl/Voucher.class");
        fs::create_dir_all(class.parent().unwrap()).unwrap();
        fs::write(&class, "").unwrap();
        fs::write(root.path().join("m1/target/classes/nc/gl/Voucher$1.class"), "").unwrap();

        let plan = plan(std::slice::from_ref(&java));
        assert_eq!(plan.rows[0].status, RowStatus::Present);
        assert_eq!(plan.rows[0].module, "m1");

        let out = export(&[java], true);
        let targets: Vec<&str> = out.files.iter().map(|f| f.target.as_str()).collect();
        assert!(targets.contains(&"webapps/fbip/WEB-INF/classes/nc/gl/Voucher.class"));
        assert!(targets.contains(&"webapps/fbip/WEB-INF/classes/nc/gl/Voucher$1.class"));
        assert!(targets.contains(&"webapps/fbip/WEB-INF/classes/nc/gl/Voucher.java"));
    }

    #[test]
    fn resources_and_webapp_files_keep_their_folders() {
        let root = tempfile::tempdir().unwrap();
        pom(root.path(), "<project/>");
        let xml = root.path().join("m1/src/main/resources/config/a.xml");
        fs::create_dir_all(xml.parent().unwrap()).unwrap();
        fs::write(&xml, "").unwrap();
        let jsp = root.path().join("m1/src/main/webapp/pages/list.jsp");
        fs::create_dir_all(jsp.parent().unwrap()).unwrap();
        fs::write(&jsp, "").unwrap();
        let out = export(&[xml, jsp], false);
        let targets: Vec<&str> = out.files.iter().map(|f| f.target.as_str()).collect();
        assert!(targets.contains(&"webapps/fbip/WEB-INF/classes/config/a.xml"));
        assert!(targets.contains(&"webapps/fbip/pages/list.jsp"));
    }
}
