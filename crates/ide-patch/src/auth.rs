//! Aggregated NCC authorization files (`AllActions.xml` / `AllActions_.xml`): collects the
//! `config/action/*.xml` files from every jar under `WEB-INF/lib` and from the `WEB-INF/extend`
//! folders of an NCC Home (the IntelliJ plugin's `AuthFileGenerator`).

use crate::charset;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

const ACTION_DIR_MARK: &str = "config/action";
pub const RAW_FILE_NAME: &str = "AllActions.xml";
pub const URL_FILE_NAME: &str = "AllActions_.xml";

/// Result of generating the aggregated files.
#[derive(Clone, Debug, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AuthResult {
    pub raw_file: String,
    pub url_file: String,
    pub action_file_count: usize,
    pub action_count: usize,
    pub web_inf_dirs: Vec<String>,
    pub warnings: Vec<String>,
}

fn normalized(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// The `WEB-INF` directories to scan: every `hotwebs/{app}/WEB-INF` plus `home/WEB-INF`.
pub fn find_web_inf_dirs(ncc_home: &Path) -> Vec<PathBuf> {
    let mut result = Vec::new();
    if !ncc_home.is_dir() {
        return result;
    }
    let hotwebs = ncc_home.join("hotwebs");
    if hotwebs.is_dir()
        && let Ok(entries) = std::fs::read_dir(&hotwebs)
    {
        let mut dirs: Vec<PathBuf> = entries
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.is_dir())
            .map(|p| p.join("WEB-INF"))
            .filter(|p| p.is_dir())
            .collect();
        dirs.sort();
        result.extend(dirs);
    }
    let direct = ncc_home.join("WEB-INF");
    if direct.is_dir() && !result.contains(&direct) {
        result.push(direct);
    }
    result
}

fn list_jars(lib_dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(lib_dir) else { return Vec::new() };
    let mut jars: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_file())
        .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.to_ascii_lowercase().ends_with(".jar")))
        .collect();
    jars.sort();
    jars
}

fn walk_files(root: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(root) else { return };
    let mut children: Vec<PathBuf> = entries.filter_map(|e| e.ok().map(|e| e.path())).collect();
    children.sort();
    for child in children {
        if child.is_dir() {
            walk_files(&child, out);
        } else if child.is_file() {
            out.push(child);
        }
    }
}

fn append_content(sink: &mut String, data: &[u8], source: &str, warnings: &mut Vec<String>) {
    let encoding = charset::detect(data, None);
    let text = match encoding {
        charset::Encoding::Other(_) => {
            warnings.push(format!("文件解码失败，已按 UTF-8 处理：{source}"));
            String::from_utf8_lossy(data).into_owned()
        }
        _ => charset::decode_with(data, &encoding),
    };
    sink.push_str(&text);
    if !text.is_empty() && !text.ends_with('\n') {
        sink.push('\n');
    }
}

fn collect_from_jar(jar: &Path, sink: &mut String, warnings: &mut Vec<String>) -> usize {
    let mut count = 0usize;
    let file = match File::open(jar) {
        Ok(file) => file,
        Err(e) => {
            warnings.push(format!("读取 jar 失败：{}（{e}）", jar.file_name().unwrap_or_default().to_string_lossy()));
            return 0;
        }
    };
    let mut archive = match zip::ZipArchive::new(file) {
        Ok(archive) => archive,
        Err(e) => {
            warnings.push(format!("读取 jar 失败：{}（{e}）", jar.file_name().unwrap_or_default().to_string_lossy()));
            return 0;
        }
    };
    let names: Vec<String> = (0..archive.len())
        .filter_map(|i| {
            archive.by_index(i).ok().and_then(|entry| entry.name().ok().map(|name| name.replace('\\', "/")))
        })
        .collect();
    let jar_name = jar.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    for i in 0..archive.len() {
        let Ok(mut entry) = archive.by_index(i) else { continue };
        if entry.is_dir() {
            continue;
        }
        let name = names.get(i).cloned().unwrap_or_default();
        if !name.ends_with(".xml") || !name.contains(ACTION_DIR_MARK) {
            continue;
        }
        let mut data = Vec::new();
        if entry.read_to_end(&mut data).is_err() {
            continue;
        }
        let source = format!("{jar_name}!{name}");
        append_content(sink, &data, &source, warnings);
        count += 1;
    }
    count
}

fn collect_from_directory(root: &Path, sink: &mut String, warnings: &mut Vec<String>) -> usize {
    if !root.is_dir() {
        return 0;
    }
    let mut files = Vec::new();
    walk_files(root, &mut files);
    files.sort();
    let mut count = 0usize;
    for candidate in files {
        let name = normalized(&candidate);
        if !(name.ends_with(".xml") && name.contains(ACTION_DIR_MARK)) {
            continue;
        }
        match std::fs::read(&candidate) {
            Ok(data) => {
                let file_name = candidate.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                append_content(sink, &data, &file_name, warnings);
                count += 1;
            }
            Err(e) => warnings.push(format!("读取文件失败：{}（{e}）", candidate.display())),
        }
    }
    count
}

/// Rewrites `toUrl` for one `<name>` entry (`pubapp.action.bill` → `/nccloud/pubapp/action/bill.do`).
fn to_url(name: &str) -> String {
    let path = name.replace('.', "/");
    if path.starts_with("nccloud/") { format!("/{path}.do") } else { format!("/nccloud/{path}.do") }
}

/// Replaces every non-empty `<name>...</name>` with its URL form.
pub fn to_url_form(content: &str) -> String {
    let mut out = String::with_capacity(content.len());
    let mut rest = content;
    while let Some(start) = rest.find("<name>") {
        out.push_str(&rest[..start]);
        let after = &rest[start + "<name>".len()..];
        let Some(end) = after.find("</name>") else {
            out.push_str(&rest[start..]);
            return out;
        };
        let inner = &after[..end];
        // `/name>([^<]*)<\/name>/` only matches when there is no `<` inside.
        if inner.contains('<') {
            // Skip past this "<name>" and keep scanning.
            out.push_str("<name>");
            rest = after;
            continue;
        }
        let trimmed = inner.trim();
        if trimmed.is_empty() {
            out.push_str("<name>");
            out.push_str(inner);
            out.push_str("</name>");
        } else {
            out.push_str("<name>");
            out.push_str(&to_url(trimmed));
            out.push_str("</name>");
        }
        rest = &after[end + "</name>".len()..];
    }
    out.push_str(rest);
    out
}

/// Number of non-empty `<name>` entries.
pub fn count_names(content: &str) -> usize {
    let mut count = 0usize;
    let mut rest = content;
    while let Some(start) = rest.find("<name>") {
        let after = &rest[start + "<name>".len()..];
        let Some(end) = after.find("</name>") else { break };
        let inner = &after[..end];
        if !inner.contains('<') {
            if !inner.trim().is_empty() {
                count += 1;
            }
            rest = &after[end + "</name>".len()..];
        } else {
            rest = after;
        }
    }
    count
}

/// Scans `home`, writes `AllActions.xml` and `AllActions_.xml` into `output_dir`.
pub fn generate(
    home: &Path,
    output_dir: &Path,
    emit: &(dyn Fn(String) + Sync),
    is_cancelled: &(dyn Fn() -> bool + Sync),
) -> Result<AuthResult, String> {
    let web_inf_dirs = find_web_inf_dirs(home);
    if web_inf_dirs.is_empty() {
        return Err(format!(
            "未找到 WEB-INF 目录，请确认 NCC Home 根目录是否正确。\n期望结构：{}\\hotwebs\\{{nccloud|fbip}}\\WEB-INF",
            home.display()
        ));
    }
    let mut jars: Vec<PathBuf> = Vec::new();
    let mut extend_dirs: Vec<PathBuf> = Vec::new();
    for web_inf in &web_inf_dirs {
        jars.extend(list_jars(&web_inf.join("lib")));
        extend_dirs.push(web_inf.join("extend"));
    }
    let mut warnings = Vec::new();
    let mut sink = String::new();
    let mut action_file_count = 0usize;
    emit(format!("扫描 WEB-INF：{} 个，lib 下 jar：{} 个", web_inf_dirs.len(), jars.len()));
    for jar in &jars {
        if is_cancelled() {
            return Err("已取消".to_owned());
        }
        let before = action_file_count;
        action_file_count += collect_from_jar(jar, &mut sink, &mut warnings);
        if action_file_count > before {
            emit(format!(
                "  {} → 鉴权配置 {} 个",
                jar.file_name().unwrap_or_default().to_string_lossy(),
                action_file_count - before
            ));
        }
    }
    for extend_dir in &extend_dirs {
        if is_cancelled() {
            return Err("已取消".to_owned());
        }
        let before = action_file_count;
        action_file_count += collect_from_directory(extend_dir, &mut sink, &mut warnings);
        if action_file_count > before {
            emit(format!("  extend → 鉴权配置 {} 个", action_file_count - before));
        }
    }
    if action_file_count == 0 {
        warnings.push("未找到任何 config/action 下的鉴权配置文件，请确认 NCC Home 路径是否正确。".to_owned());
    }
    let raw_content = sink;
    let url_content = to_url_form(&raw_content);
    let action_count = count_names(&raw_content);

    std::fs::create_dir_all(output_dir).map_err(|e| format!("创建输出目录失败：{e}"))?;
    let raw_file = output_dir.join(RAW_FILE_NAME);
    let url_file = output_dir.join(URL_FILE_NAME);
    std::fs::write(&raw_file, raw_content.as_bytes()).map_err(|e| format!("写入 {} 失败：{e}", raw_file.display()))?;
    std::fs::write(&url_file, url_content.as_bytes()).map_err(|e| format!("写入 {} 失败：{e}", url_file.display()))?;

    Ok(AuthResult {
        raw_file: normalized(&raw_file),
        url_file: normalized(&url_file),
        action_file_count,
        action_count,
        web_inf_dirs: web_inf_dirs.iter().map(|p| normalized(p)).collect(),
        warnings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;
    use zip::{CompressionMethod, ZipWriter};

    fn jar_with(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut buf = std::io::Cursor::new(Vec::new());
        {
            let mut writer = ZipWriter::new(&mut buf);
            let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
            for (name, data) in files {
                writer.start_file(*name, options).unwrap();
                writer.write_all(data).unwrap();
            }
            writer.finish().unwrap();
        }
        buf.into_inner()
    }

    #[test]
    fn url_form_rewrites_only_name_elements() {
        let content = "<root><item><name>pubapp.action.bill</name><attr>a.b</attr></item>\n<item><name> nccloud/x.y </name></item><name></name></root>";
        let urls = to_url_form(content);
        assert!(urls.contains("<name>/nccloud/pubapp/action/bill.do</name>"));
        assert!(urls.contains("<attr>a.b</attr>"));
        assert!(urls.contains("<name>/nccloud/x/y.do</name>"));
        assert!(urls.contains("<name></name>"));
        assert_eq!(count_names(content), 2);
    }

    #[test]
    fn generates_from_jars_and_extend_with_gbk_files() {
        let home = tempfile::tempdir().unwrap();
        let webinf = home.path().join("hotwebs/fbip/WEB-INF");
        std::fs::create_dir_all(webinf.join("lib")).unwrap();
        std::fs::create_dir_all(webinf.join("extend/config/action")).unwrap();
        // GBK encoded action file.
        let gbk = charset::encode("<a><name>pubapp.bill</name><desc>中文</desc></a>", &charset::Encoding::Gbk, false);
        std::fs::write(webinf.join("lib/mod.jar"), jar_with(&[("config/action/a.xml", &gbk), ("other.txt", b"x")]))
            .unwrap();
        std::fs::write(webinf.join("extend/config/action/b.xml"), b"<b><name>ext.mod</name></b>").unwrap();
        let out = tempfile::tempdir().unwrap();
        let logs = std::sync::Mutex::new(Vec::new());
        let result = generate(home.path(), out.path(), &|line| logs.lock().unwrap().push(line), &|| false).unwrap();
        assert_eq!(result.action_file_count, 2);
        assert_eq!(result.action_count, 2);
        let raw = std::fs::read_to_string(&result.raw_file).unwrap();
        assert!(raw.contains("中文"));
        let urls = std::fs::read_to_string(&result.url_file).unwrap();
        assert!(urls.contains("/nccloud/pubapp/bill.do"));
        assert!(urls.contains("/nccloud/ext/mod.do"));
        assert!(result.warnings.is_empty());
    }

    #[test]
    fn reports_missing_web_inf() {
        let home = tempfile::tempdir().unwrap();
        let out = tempfile::tempdir().unwrap();
        let err = generate(home.path(), out.path(), &|_| {}, &|| false).unwrap_err();
        assert!(err.contains("未找到 WEB-INF 目录"));
    }
}
