//! Expands the project view / changes selection into files, dropping build output and
//! VCS metadata directories (what the IntelliJ plugin skips with `target` and the IDE's
//! exclude roots).

use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// Directories never walked: build output and IDE/VCS metadata.
fn skipped(name: &str) -> bool {
    name.starts_with('.') || name == "target"
}

#[derive(Clone, Debug, Default)]
pub struct Collected {
    pub files: Vec<PathBuf>,
    pub excluded: usize,
}

pub fn collect(paths: &[PathBuf]) -> Collected {
    let mut files = Vec::new();
    let mut excluded = 0;
    let mut seen = HashSet::new();
    for path in paths {
        if seen.insert(path.clone()) {
            if path.is_dir() {
                walk(path, &mut files, &mut excluded, &mut seen);
            } else if path.is_file() {
                files.push(path.clone());
            }
        }
    }
    files.sort();
    Collected { files, excluded }
}

fn walk(dir: &Path, files: &mut Vec<PathBuf>, excluded: &mut usize, seen: &mut HashSet<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut children: Vec<PathBuf> = entries.filter_map(|e| e.ok().map(|e| e.path())).collect();
    children.sort();
    for child in children {
        let Some(name) = child.file_name().and_then(|n| n.to_str()) else { continue };
        if child.is_dir() {
            if skipped(name) {
                *excluded += 1;
                continue;
            }
            if seen.insert(child.clone()) {
                walk(&child, files, excluded, seen);
            }
        } else if seen.insert(child.clone()) {
            files.push(child);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn walks_folders_but_not_target_or_hidden_directories() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("src/a")).unwrap();
        std::fs::create_dir_all(dir.path().join("target/classes")).unwrap();
        std::fs::create_dir_all(dir.path().join(".git")).unwrap();
        std::fs::write(dir.path().join("src/a/A.java"), "").unwrap();
        std::fs::write(dir.path().join("target/classes/A.class"), "").unwrap();
        std::fs::write(dir.path().join(".git/HEAD"), "").unwrap();
        let collected = collect(&[dir.path().to_path_buf()]);
        assert_eq!(collected.files.len(), 1);
        assert!(collected.files[0].ends_with("src/a/A.java"));
        assert_eq!(collected.excluded, 2);
    }
}
