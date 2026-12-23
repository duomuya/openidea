//! Search a project or directory for files to add to the export table, by file name or
//! by text inside text files (the IntelliJ plugin's PatchSearchService).

use crate::{PatchKind, PatchRow, SearchMode};
use std::fs;
use std::path::{Path, PathBuf};

const SKIP_DIRS: &[&str] = &["target", "build", "out", "bin", ".git", ".idea", ".svn", ".gradle", "node_modules"];
const TEXT_EXTENSIONS: &[&str] = &[
    ".java",
    ".xml",
    ".properties",
    ".yml",
    ".yaml",
    ".json",
    ".txt",
    ".html",
    ".htm",
    ".js",
    ".jsx",
    ".ts",
    ".css",
    ".sql",
    ".ftl",
    ".vm",
    ".jsp",
    ".vue",
    ".md",
    ".sh",
    ".bat",
];
const MAX_CONTENT_SIZE: u64 = 2 * 1024 * 1024;
const MAX_RESULTS: usize = 2000;
const MAX_CANDIDATES: usize = 200_000;

/// Hits with their module / service mapping for `kind`, sorted by path.
pub fn search(kind: PatchKind, project_root: &Path, root: &Path, keyword: &str, mode: SearchMode) -> Vec<PatchRow> {
    let needle = keyword.trim().to_lowercase();
    if needle.is_empty() || !root.is_dir() {
        return Vec::new();
    }
    let mut files = Vec::new();
    collect_files(root, &mut files);
    files.sort();
    files.truncate(MAX_CANDIDATES);
    let mut detector = crate::detect::Detector::new();
    let mut hits = Vec::new();
    for file in files {
        if hits.len() >= MAX_RESULTS {
            break;
        }
        let name = file.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
        let matched = match mode {
            SearchMode::Name => name.contains(&needle),
            SearchMode::Content => matches_content(&file, &name, &needle),
        };
        if matched {
            hits.push(match kind {
                PatchKind::Idoc => crate::idoc::row(&mut detector, &file),
                PatchKind::Fbip => crate::fbip::row(&file),
                PatchKind::Sources => crate::sources::row(project_root, &file),
            });
        }
    }
    hits
}

/// Files below `root`, skipping build output and VCS / IDE metadata.
fn collect_files(root: &Path, out: &mut Vec<PathBuf>) {
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        if out.len() >= MAX_CANDIDATES {
            return;
        }
        let Ok(entries) = fs::read_dir(&dir) else { continue };
        for entry in entries.filter_map(|e| e.ok()) {
            let path = entry.path();
            let Ok(file_type) = entry.file_type() else { continue };
            if file_type.is_dir() {
                let name = entry.file_name();
                let name = name.to_string_lossy();
                if !SKIP_DIRS.contains(&name.as_ref()) {
                    stack.push(path);
                }
            } else if path.is_file() {
                out.push(path);
            }
        }
    }
}

/// Text files under the size limit whose content holds `needle` (UTF-8, falling back
/// to GBK for older projects).
fn matches_content(file: &Path, lower_name: &str, needle: &str) -> bool {
    if !TEXT_EXTENSIONS.iter().any(|ext| lower_name.ends_with(ext)) {
        return false;
    }
    let Ok(meta) = fs::metadata(file) else { return false };
    if meta.len() > MAX_CONTENT_SIZE {
        return false;
    }
    let Ok(bytes) = fs::read(file) else { return false };
    let text = String::from_utf8_lossy(&bytes);
    if text.to_lowercase().contains(needle) {
        return true;
    }
    if text.contains('\u{FFFD}') {
        let (gbk, _, _) = encoding_rs::GBK.decode(&bytes);
        return gbk.to_lowercase().contains(needle);
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::RowStatus;

    fn project() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("pom.xml"),
            "<project><packaging>pom</packaging><modules><module>cloudrecord-web</module></modules></project>",
        )
        .unwrap();
        dir
    }

    fn source(root: &Path, relative: &str, text: &[u8]) -> PathBuf {
        let path = root.join("cloudrecord-web/src/main/java").join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
        path
    }

    #[test]
    fn name_search_matches_case_insensitively_and_skips_target() {
        let root = project();
        source(root.path(), "com/yonyou/OrderService.java", b"class OrderService {}");
        let built = root.path().join("cloudrecord-web/target/classes/com/yonyou/OrderService.class");
        fs::create_dir_all(built.parent().unwrap()).unwrap();
        fs::write(&built, "").unwrap();
        let hits = search(PatchKind::Idoc, root.path(), root.path(), "orderservice", SearchMode::Name);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].module, "cloudrecord-web");
        assert_eq!(hits[0].status, RowStatus::Present);
        assert!(hits[0].path.ends_with("OrderService.java"));
    }

    #[test]
    fn content_search_reads_text_and_gbk_files() {
        let root = project();
        source(root.path(), "com/yonyou/A.java", b"class A { String s = \"Hello World\"; }");
        source(root.path(), "com/yonyou/B.java", &[0xD6, 0xD0, 0xCE, 0xC4]);
        let hits = search(PatchKind::Idoc, root.path(), root.path(), "hello world", SearchMode::Content);
        assert_eq!(hits.len(), 1);
        assert!(hits[0].file_name == "A.java");
        let gbk = search(PatchKind::Idoc, root.path(), root.path(), "中文", SearchMode::Content);
        assert_eq!(gbk.len(), 1);
        assert_eq!(gbk[0].file_name, "B.java");
    }

    #[test]
    fn empty_keyword_or_missing_directory_finds_nothing() {
        let root = project();
        source(root.path(), "com/yonyou/A.java", b"");
        assert!(search(PatchKind::Idoc, root.path(), root.path(), "  ", SearchMode::Name).is_empty());
        assert!(search(PatchKind::Idoc, root.path(), &root.path().join("missing"), "A", SearchMode::Name).is_empty());
    }
}
