//! Persistent patch list (`~/.fbip_patch_list.txt`): files collected from the project view
//! for a later export, one absolute path per line, shared across sessions (the IntelliJ
//! plugin's `PatchListManager`).

use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::HashSet;
use std::io;
use std::path::{Path, PathBuf};

/// Upper bound of files collected from folders (the plugin's `MAX_FILES`).
pub const MAX_FILES: usize = 5000;

/// Result of adding paths to the list.
#[derive(Clone, Debug, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PatchListAddResult {
    /// New entries added.
    pub added: usize,
    /// Entries of the list whose file currently exists.
    pub total: usize,
    pub list_file: String,
}

fn home_dir() -> PathBuf {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Location of the persistent list file (`~/.fbip_patch_list.txt`).
pub fn list_file() -> PathBuf {
    home_dir().join(".fbip_patch_list.txt")
}

fn read_raw_from(file: &Path) -> Vec<String> {
    let Ok(text) = std::fs::read_to_string(file) else { return Vec::new() };
    let mut out = Vec::new();
    for line in text.lines() {
        let path = line.trim();
        if !path.is_empty() {
            out.push(path.to_owned());
        }
    }
    out
}

/// The paths of the list whose file still exists.
pub fn load_from(file: &Path) -> Vec<String> {
    read_raw_from(file).into_iter().filter(|p| Path::new(p).exists()).collect()
}

/// The paths of `~/.fbip_patch_list.txt` whose file still exists.
pub fn load() -> Vec<String> {
    load_from(&list_file())
}

/// Recursively collects files under `roots`, up to [`MAX_FILES`] entries.
pub fn expand(roots: &[PathBuf]) -> Vec<String> {
    let mut out = Vec::new();
    for root in roots {
        collect(root, &mut out);
        if out.len() >= MAX_FILES {
            break;
        }
    }
    out
}

fn collect(path: &Path, out: &mut Vec<String>) {
    if out.len() >= MAX_FILES {
        return;
    }
    if path.is_dir() {
        let Ok(entries) = std::fs::read_dir(path) else { return };
        let mut children: Vec<PathBuf> = entries.filter_map(|e| e.ok().map(|e| e.path())).collect();
        children.sort();
        for child in children {
            collect(&child, out);
            if out.len() >= MAX_FILES {
                return;
            }
        }
    } else if path.is_file() {
        out.push(path.to_string_lossy().into_owned());
    }
}

fn add_to(file: &Path, roots: &[PathBuf]) -> io::Result<PatchListAddResult> {
    let mut current: Vec<String> = read_raw_from(file);
    let mut seen: HashSet<String> = current.iter().cloned().collect();
    let mut added = 0usize;
    for candidate in expand(roots) {
        let trimmed = candidate.replace('\\', "/").trim().to_owned();
        if !trimmed.is_empty() && seen.insert(trimmed.clone()) {
            current.push(trimmed);
            added += 1;
        }
    }
    if added > 0 {
        if let Some(parent) = file.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut text = String::new();
        for entry in &current {
            text.push_str(entry);
            text.push('\n');
        }
        std::fs::write(file, text)?;
    }
    let total = current.iter().filter(|p| Path::new(p).exists()).count();
    Ok(PatchListAddResult { added, total, list_file: file.to_string_lossy().into_owned() })
}

/// Adds `roots` (files, or folders expanded recursively) to the list; returns counts.
pub fn add(roots: &[PathBuf]) -> io::Result<PatchListAddResult> {
    add_to(&list_file(), roots)
}

fn clear_at(file: &Path) -> io::Result<()> {
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(file, b"")
}

/// Empties the list. Returns how many existing entries it held before.
pub fn clear() -> io::Result<usize> {
    let file = list_file();
    let count = load_from(&file).len();
    clear_at(&file)?;
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_expands_folders_dedupes_and_filters_existing_on_load() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(".fbip_patch_list.txt");
        let a = dir.path().join("a/A.java");
        let b = dir.path().join("b/B.java");
        std::fs::create_dir_all(a.parent().unwrap()).unwrap();
        std::fs::create_dir_all(b.parent().unwrap()).unwrap();
        std::fs::write(&a, "").unwrap();
        std::fs::write(&b, "").unwrap();

        let result = add_to(&file, &[dir.path().join("a"), b.clone(), a.clone()]).unwrap();
        assert_eq!(result.added, 2);
        assert_eq!(result.total, 2);
        // Adding again adds nothing.
        let again = add_to(&file, &[a.clone()]).unwrap();
        assert_eq!(again.added, 0);

        // A missing path stays in the raw list but is not loaded.
        std::fs::write(
            &file,
            format!("{}\n{}\n{}\n", a.display(), b.display(), dir.path().join("gone.java").display()),
        )
        .unwrap();
        assert_eq!(load_from(&file).len(), 2);
        clear_at(&file).unwrap();
        assert!(load_from(&file).is_empty());
    }
}
