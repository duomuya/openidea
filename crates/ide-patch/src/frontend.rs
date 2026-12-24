//! iDOC front-end patch: runs the front-end project's npm build command and zips the
//! resulting `build/` folder as `YGD_{time}_前端补丁_....zip`
//! (the IntelliJ plugin's `ExportIdocFrontendPatchDialog` / `FrontendPatchRunner`).

use crate::PatchNameInput;
use crate::archive::entry_time;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::HashMap;
use std::fs::File;
use std::io::{self, BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

/// Information about a front-end project root for the dialog.
#[derive(Clone, Debug, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct FrontendInfo {
    /// `scripts` keys starting with `build`, in file order (without `npm run`).
    pub scripts: Vec<String>,
    pub has_package_json: bool,
    pub has_node_modules: bool,
}

/// What the dialog asks to package.
#[derive(Clone, Debug, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct FrontendExportRequest {
    pub root: String,
    pub command: String,
    pub export_dir: String,
    pub name: PatchNameInput,
}

/// Where the front-end patch zip landed.
#[derive(Clone, Debug, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct FrontendExport {
    pub zip_path: String,
    pub patch_name: String,
    pub file_count: usize,
}

/// The `build*` script keys of `package.json` (the plugin's regex over the raw text).
pub fn build_scripts(root: &Path) -> Vec<String> {
    let Ok(content) = std::fs::read_to_string(root.join("package.json")) else { return Vec::new() };
    let bytes = content.as_bytes();
    let mut result: Vec<String> = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'"' {
            i += 1;
            continue;
        }
        let start = i + 1;
        let Some(close_rel) = content[start..].find('"') else { break };
        let close = start + close_rel;
        let key = &content[start..close];
        if key.starts_with("build") {
            let mut k = close + 1;
            while k < bytes.len() && (bytes[k] as char).is_whitespace() {
                k += 1;
            }
            if k < bytes.len() && bytes[k] == b':' && !result.iter().any(|existing| existing == key) {
                result.push(key.to_owned());
            }
        }
        i = close + 1;
    }
    result
}

pub fn info(root: &Path) -> FrontendInfo {
    FrontendInfo {
        scripts: build_scripts(root),
        has_package_json: root.join("package.json").is_file(),
        has_node_modules: root.join("node_modules").is_dir(),
    }
}

fn decode_line(bytes: &[u8]) -> String {
    let text = match std::str::from_utf8(bytes) {
        Ok(text) => text.to_owned(),
        Err(_) => encoding_rs::GBK.decode(bytes).0.into_owned(),
    };
    text.trim_end_matches('\r').to_owned()
}

fn read_lines<R: Read>(reader: R, emit: &(dyn Fn(String) + Sync), output: &mut String) -> io::Result<()> {
    let mut reader = BufReader::new(reader);
    let mut buf = Vec::new();
    loop {
        buf.clear();
        let n = reader.read_until(b'\n', &mut buf)?;
        if n == 0 {
            break;
        }
        if buf.ends_with(b"\n") {
            buf.pop();
        }
        let line = decode_line(&buf);
        output.push_str(&line);
        output.push('\n');
        emit(line);
    }
    Ok(())
}

fn trim_output(output: &str) -> String {
    let count = output.chars().count();
    if count > 2000 {
        let tail: String = output.chars().skip(count - 2000).collect();
        format!("...(截断)\n{tail}")
    } else {
        output.to_owned()
    }
}

/// Runs `command` through `cmd.exe /c` in `work_dir`, streaming merged output lines.
fn run_command(work_dir: &Path, command: &str, emit: &(dyn Fn(String) + Sync)) -> Result<(), String> {
    let mut cmd = if cfg!(windows) {
        let mut c = Command::new("cmd.exe");
        c.args(["/c", command]);
        c
    } else {
        let mut c = Command::new("sh");
        c.args(["-c", command]);
        c
    };
    cmd.current_dir(work_dir).stdout(Stdio::piped()).stderr(Stdio::piped()).stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = cmd.spawn().map_err(|e| format!("Failed to start command `{command}`: {e}"))?;
    let stdout = child.stdout.take().ok_or_else(|| "No stdout from command".to_owned())?;
    let stderr = child.stderr.take().ok_or_else(|| "No stderr from command".to_owned())?;
    let out_mutex = std::sync::Mutex::new(String::new());
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let mut text = String::new();
            let _ = read_lines(stdout, emit, &mut text);
            if let Ok(mut shared) = out_mutex.lock() {
                shared.push_str(&text);
            }
        });
        let mut text = String::new();
        let _ = read_lines(stderr, emit, &mut text);
        if let Ok(mut shared) = out_mutex.lock() {
            shared.push_str(&text);
        }
    });
    let status = child.wait().map_err(|e| format!("Failed waiting for command `{command}`: {e}"))?;
    if !status.success() {
        let output = out_mutex.lock().map(|s| s.clone()).unwrap_or_default();
        return Err(format!(
            "命令执行失败（exitCode={}）:\n{}\n输出:\n{}",
            status.code().unwrap_or(-1),
            command,
            trim_output(output.trim_end())
        ));
    }
    Ok(())
}

fn copy_directory(src: &Path, dest: &Path) -> io::Result<()> {
    std::fs::create_dir_all(dest)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let target = dest.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_directory(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

fn zip_directory(source_dir: &Path, prefix: &str, zip_file: &Path) -> io::Result<usize> {
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    let mut writer = ZipWriter::new(File::create(zip_file)?);
    let mut count = 0usize;

    fn walk(
        file: &Path,
        entry: &str,
        writer: &mut ZipWriter<File>,
        options: SimpleFileOptions,
        count: &mut usize,
    ) -> io::Result<()> {
        // Entry times come from the source files: the default DateTime is 1980-01-01.
        let options = options.last_modified_time(entry_time(file));
        if file.is_dir() {
            writer.add_directory(entry, options).map_err(io::Error::other)?;
            let mut children: Vec<PathBuf> =
                std::fs::read_dir(file)?.filter_map(|e| e.ok().map(|e| e.path())).collect();
            children.sort();
            for child in children {
                let name = child.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let child_entry = format!("{entry}{name}{}", if child.is_dir() { "/" } else { "" });
                walk(&child, &child_entry, writer, options, count)?;
            }
        } else {
            writer.start_file(entry, options).map_err(io::Error::other)?;
            io::copy(&mut File::open(file)?, writer)?;
            *count += 1;
        }
        Ok(())
    }

    walk(source_dir, prefix, &mut writer, options, &mut count)?;
    writer.finish().map_err(io::Error::other)?;
    Ok(count)
}

fn remove_dir(path: &Path) -> io::Result<()> {
    if path.exists() { std::fs::remove_dir_all(path) } else { Ok(()) }
}

/// Runs `npm install` if needed, the build command, moves `build/` to the patch folder,
/// zips it and deletes the folder. Log lines stream through `emit`.
pub fn run_export(
    request: &FrontendExportRequest,
    patch_name: &str,
    emit: &(dyn Fn(String) + Sync),
    is_cancelled: &(dyn Fn() -> bool + Sync),
) -> Result<FrontendExport, String> {
    let root = PathBuf::from(request.root.trim());
    let export_dir = PathBuf::from(request.export_dir.trim());
    let command = request.command.trim();
    if command.is_empty() {
        return Err("打包命令为空".to_owned());
    }
    if !root.is_dir() {
        return Err(format!("前端项目根目录不存在:\n{}", root.display()));
    }

    // 1. node_modules 检查：缺失时先 npm install
    if !root.join("node_modules").is_dir() {
        emit("未检测到 node_modules，正在执行 npm install...".to_owned());
        run_command(&root, "npm install", emit)?;
    }
    if is_cancelled() {
        return Err("已取消".to_owned());
    }

    // 2. 执行打包命令
    emit(format!("正在执行打包命令: {command}"));
    run_command(&root, command, emit)?;
    if is_cancelled() {
        return Err("已取消".to_owned());
    }

    // 3. 定位 build 目录
    let build_dir = root.join("build");
    if !build_dir.is_dir() {
        return Err(format!("打包完成后未找到 build 目录: {}", build_dir.display()));
    }

    // 4. 重命名 build → 补丁名文件夹
    std::fs::create_dir_all(&export_dir).map_err(|e| format!("无法创建导出目录: {} ({e})", export_dir.display()))?;
    let patch_folder = export_dir.join(patch_name);
    if patch_folder.exists() {
        remove_dir(&patch_folder).map_err(|e| format!("无法清理旧补丁目录: {e}"))?;
    }
    if std::fs::rename(&build_dir, &patch_folder).is_err() {
        copy_directory(&build_dir, &patch_folder).map_err(|e| format!("复制 build 目录失败: {e}"))?;
        remove_dir(&build_dir).map_err(|e| format!("删除 build 目录失败: {e}"))?;
    }

    // 5. 压缩补丁名文件夹为 zip
    emit("正在压缩补丁包...".to_owned());
    let zip_file = export_dir.join(format!("{patch_name}.zip"));
    let prefix = format!("{patch_name}/");
    let file_count = zip_directory(&patch_folder, &prefix, &zip_file).map_err(|e| format!("压缩失败: {e}"))?;

    // 6. 删除补丁名文件夹（保留 zip）
    remove_dir(&patch_folder).map_err(|e| format!("删除补丁目录失败: {e}"))?;

    Ok(FrontendExport {
        zip_path: zip_file.to_string_lossy().into_owned(),
        patch_name: patch_name.to_owned(),
        file_count,
    })
}

/// Unused helper kept for parity with the plugin's configuration map shape.
#[allow(dead_code)]
type ConfigMap = HashMap<String, String>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_build_scripts_in_order() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("package.json"),
            r#"{"name":"x","scripts":{"dev":"vite","build":"vite build","build:prod":"vite build --mode prod","test":"vitest"}}"#,
        )
        .unwrap();
        assert_eq!(build_scripts(dir.path()), vec!["build", "build:prod"]);
        let frontend_info = info(dir.path());
        assert!(frontend_info.has_package_json);
        assert!(!frontend_info.has_node_modules);
        std::fs::create_dir_all(dir.path().join("node_modules")).unwrap();
        assert!(info(dir.path()).has_node_modules);
    }

    #[test]
    fn zips_folder_with_prefix_and_directories() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("patch");
        std::fs::create_dir_all(src.join("assets")).unwrap();
        std::fs::write(src.join("index.html"), "hi").unwrap();
        std::fs::write(src.join("assets/app.js"), "js").unwrap();
        let zip = dir.path().join("patch.zip");
        let count = zip_directory(&src, "patch/", &zip).unwrap();
        assert_eq!(count, 2);
        let mut archive = zip::ZipArchive::new(File::open(&zip).unwrap()).unwrap();
        let mut names: Vec<String> = Vec::new();
        for i in 0..archive.len() {
            names.push(archive.by_index(i).unwrap().name().unwrap().into_owned());
        }
        names.sort();
        assert_eq!(names, vec!["patch/", "patch/assets/", "patch/assets/app.js", "patch/index.html"]);
    }

    #[test]
    fn zip_entry_times_come_from_the_source_files() {
        // The default DateTime is 1980-01-01; a freshly written file carries the current year,
        // so anything below 2020 means the mtime was dropped.
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("patch");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("index.html"), "hi").unwrap();
        let zip = dir.path().join("patch.zip");
        zip_directory(&src, "patch/", &zip).unwrap();
        let mut archive = zip::ZipArchive::new(File::open(&zip).unwrap()).unwrap();
        let entry = archive.by_name("patch/index.html").unwrap();
        let year = entry.last_modified().map(|t| t.year()).unwrap_or(0);
        assert!(year >= 2020, "stamped {year}");
    }
}
