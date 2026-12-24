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

/// The zip timestamp of a source file: its modification time in local civil time (the DOS
/// timestamp stores local time, which the file managers show), falling back to the format's
/// 1980 epoch when the file has no readable time. Without this every entry is written as
/// 1980-01-01 and the extracted files carry that date too.
pub(crate) fn entry_time(path: &Path) -> zip::DateTime {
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
        writer.start_file(name, options().last_modified_time(entry_time(&file.source))).map_err(io::Error::other)?;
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
        let options = options().last_modified_time(entry_time(&path));
        if path.is_dir() {
            writer.add_directory(format!("{relative}/"), options).map_err(io::Error::other)?;
        } else {
            writer.start_file(relative, options).map_err(io::Error::other)?;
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

    #[test]
    fn zip_entry_times_come_from_the_source_files() {
        // The default DateTime is 1980-01-01; a freshly written file carries the current year,
        // so anything below 2020 means the mtime was dropped.
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("A.class");
        std::fs::write(&source, "bytes").unwrap();
        let zip = dir.path().join("patch.zip");
        write_zip(&zip, &[ExportFile::new(&source, "a/A.class", true)], &[]).unwrap();
        let mut archive = zip::ZipArchive::new(File::open(&zip).unwrap()).unwrap();
        let entry = archive.by_name("a/A.class").unwrap();
        let year = entry.last_modified().map(|t| t.year()).unwrap_or(0);
        assert!(year >= 2020, "stamped {year}");
    }

    #[test]
    fn directory_zip_entry_times_come_from_the_source_files() {
        let dir = tempfile::tempdir().unwrap();
        let pkg = dir.path().join("pkg");
        std::fs::create_dir_all(pkg.join("lib")).unwrap();
        let jar = pkg.join("lib/x.jar");
        std::fs::write(&jar, "jar").unwrap();
        let zip = dir.path().join("pkg.zip");
        write_dir_zip(&pkg, &zip).unwrap();
        let mut archive = zip::ZipArchive::new(File::open(&zip).unwrap()).unwrap();
        let entry = archive.by_name("lib/x.jar").unwrap();
        let year = entry.last_modified().map(|t| t.year()).unwrap_or(0);
        assert!(year >= 2020, "stamped {year}");
    }
}
