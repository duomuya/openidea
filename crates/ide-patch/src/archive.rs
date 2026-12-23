//! Zip writing: the patch zip (files plus empty `lib` directories) and the directory zip of
//! a tool-type patch package.

use crate::ExportFile;
use std::collections::HashSet;
use std::fs::File;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

fn options() -> SimpleFileOptions {
    SimpleFileOptions::default().compression_method(CompressionMethod::Deflated)
}

fn entry_name(target: &str) -> String {
    target.replace('\\', "/").trim_start_matches('/').to_owned()
}

/// Writes `files` (deduplicated by target path, missing sources skipped) and the empty
/// directories (`lib/`), and returns how many files went in.
pub fn write_zip(zip_path: &Path, files: &[ExportFile], empty_dirs: &[String]) -> io::Result<usize> {
    if let Some(parent) = zip_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut writer = ZipWriter::new(File::create(zip_path)?);
    let mut written = HashSet::new();
    let mut count = 0;
    for file in files {
        if !file.source.is_file() {
            continue;
        }
        let name = entry_name(&file.target);
        if name.is_empty() || !written.insert(name.clone()) {
            continue;
        }
        writer.start_file(name, options()).map_err(io::Error::other)?;
        io::copy(&mut File::open(&file.source)?, &mut writer)?;
        count += 1;
    }
    for dir in empty_dirs {
        let name = entry_name(dir);
        if name.is_empty() {
            continue;
        }
        let name = if name.ends_with('/') { name } else { format!("{name}/") };
        if written.insert(name.clone()) {
            writer.add_directory(name, options()).map_err(io::Error::other)?;
        }
    }
    writer.finish().map_err(io::Error::other)?;
    Ok(count)
}

/// Zips a directory's contents (paths relative to it, directories as empty entries).
pub fn write_dir_zip(dir: &Path, zip_path: &Path) -> io::Result<()> {
    let mut paths = Vec::new();
    collect(dir, &mut paths)?;
    paths.sort();
    let mut writer = ZipWriter::new(File::create(zip_path)?);
    for path in paths {
        let relative = path.strip_prefix(dir).map_err(io::Error::other)?.to_string_lossy().replace('\\', "/");
        if path.is_dir() {
            writer.add_directory(format!("{relative}/"), options()).map_err(io::Error::other)?;
        } else {
            writer.start_file(relative, options()).map_err(io::Error::other)?;
            io::copy(&mut File::open(&path)?, &mut writer)?;
        }
    }
    writer.finish().map_err(io::Error::other)?;
    Ok(())
}

fn collect(dir: &Path, out: &mut Vec<PathBuf>) -> io::Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        out.push(path.clone());
        if path.is_dir() {
            collect(&path, out)?;
        }
    }
    Ok(())
}

/// Copies a file, creating its parent directory. Used by the tool package writer.
pub fn copy_to(source: &Path, destination: &Path) -> io::Result<()> {
    if let Some(parent) = destination.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::copy(source, destination)?;
    Ok(())
}

/// Writes UTF-8 text, creating the parent directory.
pub fn write_text(path: &Path, text: &str) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut file = File::create(path)?;
    file.write_all(text.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    #[test]
    fn deduplicates_targets_and_skips_missing_sources() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("a.txt");
        std::fs::write(&source, "hello").unwrap();
        let zip = dir.path().join("patch.zip");
        let files = vec![
            ExportFile::new(&source, "webapps/x/WEB-INF/classes/a.txt", false),
            ExportFile::new(&source, "webapps/x/WEB-INF/classes/a.txt", false),
            ExportFile::new(dir.path().join("missing.txt"), "b.txt", false),
        ];
        let count = write_zip(&zip, &files, &["webapps/x/WEB-INF/lib".into()]).unwrap();
        assert_eq!(count, 1);
        let mut archive = zip::ZipArchive::new(File::open(&zip).unwrap()).unwrap();
        assert_eq!(archive.len(), 2);
        assert!(archive.by_name("webapps/x/WEB-INF/lib/").is_ok());
        let mut text = String::new();
        archive.by_name("webapps/x/WEB-INF/classes/a.txt").unwrap().read_to_string(&mut text).unwrap();
        assert_eq!(text, "hello");
    }
}
