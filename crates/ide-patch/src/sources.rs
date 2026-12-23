//! Export selected files as they are, keeping the project's folder structure in the zip.

use crate::{ExportFile, PatchKind, PatchPlan, PatchRow, RowStatus};
use std::path::{Path, PathBuf};

/// Path inside the zip: relative to the project root when the file is inside it.
pub fn zip_path(project_root: &Path, path: &Path) -> String {
    let relative = path.strip_prefix(project_root).unwrap_or(path);
    relative.to_string_lossy().replace('\\', "/")
}

pub fn plan(project_root: &Path, paths: &[PathBuf]) -> PatchPlan {
    let collected = crate::collect::collect(paths);
    let rows = collected.files.iter().map(|path| row(project_root, path)).collect();
    PatchPlan { kind: PatchKind::Sources, rows, excluded: collected.excluded }
}

/// One table row for a file: copied to its path relative to the project root.
pub fn row(project_root: &Path, path: &Path) -> PatchRow {
    PatchRow {
        path: path.to_string_lossy().into_owned(),
        file_name: path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
        module: "-".to_owned(),
        services: Vec::new(),
        shared: false,
        target_path: zip_path(project_root, path),
        status: RowStatus::Copy,
        detail: String::new(),
        applicable: true,
    }
}

pub fn export(project_root: &Path, selected: &[PathBuf]) -> Vec<ExportFile> {
    selected
        .iter()
        .filter(|path| path.is_file())
        .map(|path| ExportFile::new(path, zip_path(project_root, path), false))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_paths_relative_to_the_project() {
        let root = Path::new("/work/proj");
        assert_eq!(zip_path(root, Path::new("/work/proj/a/b.txt")), "a/b.txt");
        assert_eq!(zip_path(root, Path::new("/elsewhere/c.txt")), "/elsewhere/c.txt");
    }
}
