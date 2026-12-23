//! NCC multi-language resources: indexing langlib jars, `resources/lang` patch files and the
//! front-end `standard` JSON files, searching by keyword, reading and editing (saving jar
//! entries creates a HOME patch under `resources/lang`). Mirrors the IntelliJ plugin's
//! `MultiLangIndex` / `LangSource` / `MultiLangFinderDialog`.

use crate::charset::{self, Encoding};
use crate::name::Stamp;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

/// Where a multi-language resource lives.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum LangKind {
    /// Inside a jar under `langlib` (read-only; saving creates a HOME patch).
    Jar,
    /// Under `resources/lang` (editable in place).
    Patch,
    /// Front-end `standard` JSON (editable in place).
    Front,
}

/// One indexed multi-language resource.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LangSource {
    pub kind: LangKind,
    pub jar: Option<String>,
    pub file: Option<String>,
    pub entry_name: Option<String>,
    pub relative_path: String,
}

impl LangSource {
    fn segments(&self) -> Vec<String> {
        let path = self.relative_path.replace('\\', "/");
        let trimmed = path.trim_start_matches('/').to_owned();
        if trimmed.is_empty() { Vec::new() } else { trimmed.split('/').map(str::to_owned).collect() }
    }

    /// 资源模块名，用于拼 HOME 补丁目录。
    pub fn resmodule(&self) -> String {
        let arr = self.segments();
        if arr.is_empty() {
            return String::new();
        }
        if self.kind == LangKind::Front {
            return arr[0].clone();
        }
        let index = if self.kind == LangKind::Patch { 3 } else { 2 };
        arr.get(index).cloned().unwrap_or_default()
    }

    /// 语言类型，如 simpchn / tradchn / english。
    pub fn language_type(&self) -> String {
        let arr = self.segments();
        if arr.is_empty() {
            return String::new();
        }
        if self.kind == LangKind::Front {
            return arr.get(4).cloned().unwrap_or_default();
        }
        let index = if self.kind == LangKind::Patch { 2 } else { 1 };
        arr.get(index).cloned().unwrap_or_default()
    }

    pub fn str_language_type(&self) -> String {
        match self.language_type().as_str() {
            "simpchn" => "简体".to_owned(),
            "tradchn" => "繁体".to_owned(),
            "english" => "英文".to_owned(),
            other => other.to_owned(),
        }
    }

    pub fn file_name(&self) -> String {
        let arr = self.segments();
        arr.last().cloned().unwrap_or_default()
    }

    pub fn display_path(&self) -> String {
        if self.kind == LangKind::Front
            && let Some(file) = &self.file
        {
            return file.clone();
        }
        self.relative_path.clone()
    }

    pub fn display_name(&self) -> String {
        if self.kind == LangKind::Jar
            && let Some(jar) = &self.jar
        {
            let jar_name = Path::new(jar).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            return format!("{jar_name}!{}", self.relative_path);
        }
        self.display_path()
    }

    /// 保存目标：jar 内的文件生成 HOME 补丁，其余原地保存。
    pub fn resolve_save_target(&self, home: &Path) -> PathBuf {
        if self.kind != LangKind::Jar {
            if let Some(file) = &self.file {
                return PathBuf::from(file);
            }
            return home.join(self.relative_path.replace('/', std::path::MAIN_SEPARATOR_STR));
        }
        home.join("resources").join("lang").join(self.language_type()).join(self.resmodule()).join(self.file_name())
    }

    fn default_fallback(&self) -> Encoding {
        if self.kind == LangKind::Front { Encoding::Utf8 } else { Encoding::Utf16Be }
    }

    pub fn read_bytes(&self) -> Result<Vec<u8>, String> {
        match self.kind {
            LangKind::Jar => {
                let jar = self.jar.as_ref().ok_or_else(|| format!("jar 未打开：{}", self.relative_path))?;
                let entry_name =
                    self.entry_name.as_ref().ok_or_else(|| format!("jar 未打开：{}", self.relative_path))?;
                let file = File::open(jar).map_err(|e| format!("读取 jar 失败：{jar}（{e}）"))?;
                let mut archive = zip::ZipArchive::new(file).map_err(|e| format!("读取 jar 失败：{jar}（{e}）"))?;
                let mut entry =
                    archive.by_name(entry_name).map_err(|e| format!("读取 jar 条目失败：{entry_name}（{e}）"))?;
                let mut bytes = Vec::new();
                entry.read_to_end(&mut bytes).map_err(|e| format!("读取 jar 条目失败：{e}"))?;
                Ok(bytes)
            }
            _ => {
                let file = self.file.as_ref().ok_or_else(|| format!("文件不存在：{}", self.relative_path))?;
                std::fs::read(file).map_err(|e| format!("读取文件失败：{file}（{e}）"))
            }
        }
    }
}

/// Search scope.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum LangSearchType {
    All,
    Back,
    Front,
}

/// One hit line (0-based line number).
#[derive(Clone, Debug, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LangHit {
    pub line_num: usize,
    pub line: String,
}

/// A file with its hit lines.
#[derive(Clone, Debug, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LangMatch {
    pub source: LangSource,
    pub hits: Vec<LangHit>,
}

/// Installed language metadata from `ierp/language/*.lang`.
#[derive(Clone, Debug, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LanguageInfo {
    pub code: String,
    pub display_name: String,
    pub ncmark: String,
    pub order: String,
    pub translator_class_name: String,
}

impl LanguageInfo {
    pub fn label(&self) -> String {
        if self.display_name.is_empty() { self.code.clone() } else { self.display_name.clone() }
    }
}

/// Summary returned after building the index.
#[derive(Clone, Debug, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LangIndexSummary {
    pub home: String,
    pub source_count: usize,
    pub languages: Vec<String>,
    pub warnings: Vec<String>,
}

/// A read resource for the editor.
#[derive(Clone, Debug, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LangRead {
    pub content: String,
    pub encoding: String,
    pub had_bom: bool,
}

/// Where a save landed, with the backup made when the target existed.
#[derive(Clone, Debug, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LangSaveResult {
    pub target: String,
    pub backup: Option<String>,
    pub warning: Option<String>,
}

struct LangIndex {
    home: PathBuf,
    sources: Vec<LangSource>,
}

static INDEX: OnceLock<Mutex<Option<LangIndex>>> = OnceLock::new();

fn index_slot() -> &'static Mutex<Option<LangIndex>> {
    INDEX.get_or_init(|| Mutex::new(None))
}

fn walk_matching(root: &Path, out: &mut Vec<PathBuf>, matches: &dyn Fn(&Path) -> bool) {
    let Ok(entries) = std::fs::read_dir(root) else { return };
    let mut children: Vec<PathBuf> = entries.filter_map(|e| e.ok().map(|e| e.path())).collect();
    children.sort();
    for child in children {
        if child.is_dir() {
            walk_matching(&child, out, matches);
        } else if child.is_file() && matches(&child) {
            out.push(child);
        }
    }
}

fn has_ext_lower(path: &Path, ext: &str) -> bool {
    path.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.to_ascii_lowercase().ends_with(ext))
}

fn list_jars(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    walk_matching(dir, &mut out, &|p| has_ext_lower(p, ".jar"));
    out.sort();
    out
}

fn is_ncc_home(dir: &Path) -> bool {
    dir.is_dir()
        && (dir.join("ierp").join("language").is_dir() || dir.join("langlib").is_dir() || dir.join("hotwebs").is_dir())
}

/// Finds an NCC Home at or above `start`.
pub fn locate_home(start: Option<&Path>) -> Option<PathBuf> {
    let start = start?;
    let mut current = if start.is_absolute() { start.to_path_buf() } else { std::env::current_dir().ok()?.join(start) };
    if !current.is_dir() {
        current = current.parent()?.to_path_buf();
    }
    for _ in 0..32 {
        if is_ncc_home(&current) {
            return Some(current);
        }
        match current.parent() {
            Some(parent) => current = parent.to_path_buf(),
            None => break,
        }
    }
    None
}

fn strip_prolog(text: &str) -> &str {
    let mut rest = text.trim_start_matches('\u{FEFF}').trim_start();
    loop {
        if rest.starts_with("<?") {
            if let Some(end) = rest.find("?>") {
                rest = rest[end + 2..].trim_start();
                continue;
            }
            return "";
        }
        if rest.starts_with("<!--") {
            if let Some(end) = rest.find("-->") {
                rest = rest[end + 3..].trim_start();
                continue;
            }
            return "";
        }
        if rest.starts_with("<!") {
            if let Some(end) = rest.find('>') {
                rest = rest[end + 1..].trim_start();
                continue;
            }
            return "";
        }
        return rest;
    }
}

fn parse_tag_attributes(tag: &str) -> Vec<(String, String)> {
    let mut attrs = Vec::new();
    let bytes = tag.as_bytes();
    let mut i = 1; // skip '<'
    while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'>' && bytes[i] != b'/' {
        i += 1;
    }
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] == b'>' || bytes[i] == b'/' {
            break;
        }
        let name_start = i;
        while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'=' && bytes[i] != b'>' {
            i += 1;
        }
        let name = tag[name_start..i].to_owned();
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b'=' {
            continue;
        }
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || (bytes[i] != b'"' && bytes[i] != b'\'') {
            continue;
        }
        let quote = bytes[i];
        i += 1;
        let value_start = i;
        while i < bytes.len() && bytes[i] != quote {
            i += 1;
        }
        let value = tag[value_start..i.min(bytes.len())].to_owned();
        if i < bytes.len() {
            i += 1;
        }
        attrs.push((name, value));
    }
    attrs
}

fn parse_lang_file(bytes: &[u8]) -> Option<LanguageInfo> {
    let text = charset::decode(bytes, None);
    let rest = strip_prolog(&text);
    if !rest.starts_with('<') {
        return None;
    }
    let tag_end = rest.find('>')?;
    let tag = &rest[..=tag_end];
    let name_end =
        tag[1..].find(|c: char| c.is_whitespace() || c == '>' || c == '/').map(|o| o + 1).unwrap_or(tag.len());
    if &tag[1..name_end] != "language" {
        return None;
    }
    let attrs = parse_tag_attributes(tag);
    let attr =
        |key: &str| -> String { attrs.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone()).unwrap_or_default() };
    let translator = rest[tag_end + 1..]
        .find("<translatorClassName>")
        .map(|start| {
            let after = &rest[tag_end + 1 + start + "<translatorClassName>".len()..];
            match after.find("</translatorClassName>") {
                Some(end) => after[..end].to_owned(),
                None => String::new(),
            }
        })
        .unwrap_or_default();
    Some(LanguageInfo {
        code: attr("code"),
        display_name: attr("displayName"),
        ncmark: attr("ncmark"),
        order: attr("order"),
        translator_class_name: translator,
    })
}

fn load_install_languages(home: &Path, warnings: &mut Vec<String>) -> Vec<LanguageInfo> {
    let mut languages = Vec::new();
    let dir = home.join("ierp").join("language");
    let Ok(entries) = std::fs::read_dir(&dir) else { return languages };
    let mut files: Vec<PathBuf> =
        entries.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.is_file() && has_ext_lower(p, ".lang")).collect();
    files.sort();
    for file in files {
        match std::fs::read(&file).ok().and_then(|bytes| parse_lang_file(&bytes)) {
            Some(info) => languages.push(info),
            None => warnings.push(format!(
                "解析多语定义失败：{}（无法解析）",
                file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
            )),
        }
    }
    languages
}

fn index_jar(jar: &Path, out: &mut Vec<LangSource>, warnings: &mut Vec<String>) -> usize {
    let mut count = 0usize;
    let jar_name = jar.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let file = match File::open(jar) {
        Ok(file) => file,
        Err(e) => {
            warnings.push(format!("读取 jar 失败：{jar_name}（{e}）"));
            return 0;
        }
    };
    let mut archive = match zip::ZipArchive::new(file) {
        Ok(archive) => archive,
        Err(e) => {
            warnings.push(format!("读取 jar 失败：{jar_name}（{e}）"));
            return 0;
        }
    };
    let jar_path = jar.to_string_lossy().replace('\\', "/");
    for i in 0..archive.len() {
        let Ok(entry) = archive.by_index(i) else { continue };
        if entry.is_dir() {
            continue;
        }
        let Ok(name) = entry.name() else { continue };
        let name = name.replace('\\', "/");
        if !name.to_ascii_lowercase().ends_with(".properties") {
            continue;
        }
        out.push(LangSource {
            kind: LangKind::Jar,
            jar: Some(jar_path.clone()),
            file: None,
            entry_name: Some(name.clone()),
            relative_path: name,
        });
        count += 1;
    }
    count
}

/// Builds and caches the multi-language index for `home`.
pub fn build_index(
    home: &Path,
    emit: &(dyn Fn(String) + Sync),
    is_cancelled: &(dyn Fn() -> bool + Sync),
) -> Result<LangIndexSummary, String> {
    if !home.is_dir() {
        return Err(format!("NCC Home 目录不存在：{}", home.display()));
    }
    let mut warnings = Vec::new();
    let mut sources = Vec::new();

    emit("读取已安装多语...".to_owned());
    let languages = load_install_languages(home, &mut warnings);

    emit("索引 langlib 多语 jar...".to_owned());
    let mut jar_count = 0usize;
    for jar in list_jars(&home.join("langlib")) {
        if is_cancelled() {
            return Err("已取消".to_owned());
        }
        jar_count += index_jar(&jar, &mut sources, &mut warnings);
    }
    if jar_count == 0 {
        warnings.push("未找到 langlib 下的多语 jar。".to_owned());
    }

    emit("索引补丁多语文件...".to_owned());
    let lang_dir = home.join("resources").join("lang");
    if lang_dir.is_dir() {
        let mut files = Vec::new();
        walk_matching(&lang_dir, &mut files, &|p| has_ext_lower(p, ".properties"));
        files.sort();
        for file in files {
            let relative = file
                .strip_prefix(home)
                .map(|p| p.to_string_lossy().replace('\\', "/"))
                .unwrap_or_else(|_| file.to_string_lossy().into_owned());
            sources.push(LangSource {
                kind: LangKind::Patch,
                jar: None,
                file: Some(file.to_string_lossy().replace('\\', "/")),
                entry_name: None,
                relative_path: relative,
            });
        }
    }

    emit("索引前端多语...".to_owned());
    for webapp in ["nccloud", "fbip"] {
        let resources = home.join("hotwebs").join(webapp).join("resources");
        if !resources.is_dir() {
            continue;
        }
        let mut module_dirs: Vec<PathBuf> = std::fs::read_dir(&resources)
            .map(|entries| entries.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.is_dir()).collect())
            .unwrap_or_default();
        module_dirs.sort();
        for module in module_dirs {
            let standard = module.join("public").join("lang").join("standard");
            if !standard.is_dir() {
                continue;
            }
            let mut files = Vec::new();
            walk_matching(&standard, &mut files, &|p| has_ext_lower(p, ".json"));
            files.sort();
            for file in files {
                let relative = file
                    .strip_prefix(&resources)
                    .map(|p| p.to_string_lossy().replace('\\', "/"))
                    .unwrap_or_else(|_| file.to_string_lossy().into_owned());
                sources.push(LangSource {
                    kind: LangKind::Front,
                    jar: None,
                    file: Some(file.to_string_lossy().replace('\\', "/")),
                    entry_name: None,
                    relative_path: relative,
                });
            }
        }
    }

    let summary = LangIndexSummary {
        home: home.to_string_lossy().into_owned(),
        source_count: sources.len(),
        languages: languages.iter().map(LanguageInfo::label).collect(),
        warnings: warnings.clone(),
    };
    let mut slot = index_slot().lock().map_err(|_| "索引状态不可用".to_owned())?;
    *slot = Some(LangIndex { home: home.to_path_buf(), sources });
    Ok(summary)
}

/// Splits text into lines like `BufferedReader.readLine` (handles CRLF, LF and CR).
fn text_lines(content: &str) -> Vec<&str> {
    let mut lines = Vec::new();
    let bytes = content.as_bytes();
    let mut start = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        match bytes[i] {
            b'\n' => {
                lines.push(&content[start..i]);
                i += 1;
                start = i;
            }
            b'\r' => {
                lines.push(&content[start..i]);
                if i + 1 < bytes.len() && bytes[i + 1] == b'\n' {
                    i += 2;
                } else {
                    i += 1;
                }
                start = i;
            }
            _ => i += 1,
        }
    }
    if start < bytes.len() {
        lines.push(&content[start..]);
    }
    lines
}

/// The lines containing `keyword` (case-sensitive).
pub fn find_hits(content: &str, keyword: &str) -> Vec<LangHit> {
    if keyword.is_empty() {
        return Vec::new();
    }
    let mut hits = Vec::new();
    for (index, line) in text_lines(content).into_iter().enumerate() {
        if line.contains(keyword) {
            hits.push(LangHit { line_num: index, line: line.to_owned() });
        }
    }
    hits
}

fn same_home(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(x), Ok(y)) => x == y,
        _ => a.to_string_lossy().replace('\\', "/").eq_ignore_ascii_case(&b.to_string_lossy().replace('\\', "/")),
    }
}

/// Searches the cached index for `keyword` in `home`.
pub fn search_index(
    home: &Path,
    keyword: &str,
    search_type: LangSearchType,
    emit: &(dyn Fn(String) + Sync),
) -> Result<Vec<LangMatch>, String> {
    let slot = index_slot().lock().map_err(|_| "索引状态不可用".to_owned())?;
    let Some(index) = slot.as_ref() else {
        return Err("请先建立索引。".to_owned());
    };
    if !same_home(&index.home, home) {
        return Err("请先建立索引。".to_owned());
    }
    if keyword.is_empty() {
        return Ok(Vec::new());
    }
    let matches_type = |source: &LangSource| match search_type {
        LangSearchType::All => true,
        LangSearchType::Back => source.kind != LangKind::Front,
        LangSearchType::Front => source.kind == LangKind::Front,
    };
    let mut out = Vec::new();
    let mut open_jar: Option<(String, zip::ZipArchive<File>)> = None;
    let mut open_jar_failed: Option<String> = None;
    for source in index.sources.iter().filter(|s| matches_type(s)) {
        let bytes = match source.kind {
            LangKind::Jar => {
                let Some(jar) = source.jar.as_ref() else { continue };
                if open_jar.as_ref().is_none_or(|(path, _)| path != jar) {
                    emit(format!(
                        "检索 {}",
                        Path::new(jar).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
                    ));
                    open_jar = None;
                    open_jar_failed = None;
                    match File::open(jar).ok().and_then(|f| zip::ZipArchive::new(f).ok()) {
                        Some(archive) => open_jar = Some((jar.clone(), archive)),
                        None => open_jar_failed = Some(jar.clone()),
                    }
                }
                if open_jar_failed.is_some() {
                    continue;
                }
                let Some((_, archive)) = open_jar.as_mut() else { continue };
                let Some(entry_name) = source.entry_name.as_ref() else { continue };
                let Ok(mut entry) = archive.by_name(entry_name) else { continue };
                let mut bytes = Vec::new();
                if entry.read_to_end(&mut bytes).is_err() {
                    continue;
                }
                bytes
            }
            _ => {
                let Some(file) = source.file.as_ref() else { continue };
                match std::fs::read(file) {
                    Ok(bytes) => bytes,
                    Err(_) => continue,
                }
            }
        };
        let content = charset::decode(&bytes, Some(source.default_fallback()));
        let hits = find_hits(&content, keyword);
        if !hits.is_empty() {
            out.push(LangMatch { source: source.clone(), hits });
        }
    }
    Ok(out)
}

/// Reads a resource for editing, with its detected encoding and BOM state.
pub fn read_source(source: &LangSource) -> Result<LangRead, String> {
    let bytes = source.read_bytes()?;
    let had_bom = charset::has_bom(&bytes);
    let encoding = charset::detect(&bytes, None);
    let content = if bytes.is_empty() { String::new() } else { charset::decode_with(&bytes, &encoding) };
    Ok(LangRead { content, encoding: encoding.name(), had_bom })
}

fn backup_file(target: &Path) -> std::io::Result<PathBuf> {
    // yyyyMMdd_HHmmss from the 14-digit compact stamp.
    let compact = Stamp::now().compact();
    let stamp = if compact.len() >= 14 { format!("{}_{}", &compact[0..8], &compact[8..14]) } else { compact };
    let name = target.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let backup = target.with_file_name(format!("{name}_backup_{stamp}"));
    std::fs::copy(target, &backup)?;
    Ok(backup)
}

/// Writes `content` to the save target (or `target` for Save As), backing up an existing file
/// and keeping the original file's encoding and BOM.
pub fn save_source(
    home: &Path,
    source: &LangSource,
    content: &str,
    target: Option<&str>,
) -> Result<LangSaveResult, String> {
    let target_path = match target {
        Some(value) if !value.trim().is_empty() => PathBuf::from(value.trim()),
        _ => source.resolve_save_target(home),
    };
    let original = source.read_bytes().unwrap_or_default();
    let encoding = charset::detect(&original, None);
    let had_bom = charset::has_bom(&original);

    let mut backup = None;
    let mut warning = None;
    if target_path.exists() {
        match backup_file(&target_path) {
            Ok(path) => backup = Some(path.to_string_lossy().replace('\\', "/")),
            Err(e) => warning = Some(format!("⚠ 备份失败（继续保存）：{e}")),
        }
    }
    charset::write(&target_path, content, &encoding, had_bom).map_err(|e| format!("保存失败：{e}"))?;
    Ok(LangSaveResult { target: target_path.to_string_lossy().replace('\\', "/"), backup, warning })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;
    use zip::{CompressionMethod, ZipWriter};

    fn make_jar(path: &Path, files: &[(&str, &[u8])]) {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        let mut writer = ZipWriter::new(File::create(path).unwrap());
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        for (name, data) in files {
            writer.start_file(*name, options).unwrap();
            writer.write_all(data).unwrap();
        }
        writer.finish().unwrap();
    }

    fn ncc_home() -> tempfile::TempDir {
        let home = tempfile::tempdir().unwrap();
        let props = "key.hello=Hello World\nkey.other=其他\n";
        let utf16: Vec<u8> = props.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
        make_jar(&home.path().join("langlib/mod.jar"), &[("uyonyou/simpchn/res/a.properties", &utf16)]);
        std::fs::create_dir_all(home.path().join("resources/lang/simpchn/res")).unwrap();
        std::fs::write(home.path().join("resources/lang/simpchn/res/p.properties"), "patch.hello=Hello patch\n")
            .unwrap();
        std::fs::create_dir_all(home.path().join("hotwebs/nccloud/resources/pub/public/lang/standard/simpchn"))
            .unwrap();
        std::fs::write(
            home.path().join("hotwebs/nccloud/resources/pub/public/lang/standard/simpchn/common.json"),
            "{\"a\":\"Hello front\"}\n",
        )
        .unwrap();
        std::fs::create_dir_all(home.path().join("ierp/language")).unwrap();
        std::fs::write(
            home.path().join("ierp/language/zh.lang"),
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?><language code=\"zh\" displayName=\"中文\" ncmark=\"Y\" order=\"1\"><translatorClassName>t.Clz</translatorClassName></language>",
        )
        .unwrap();
        home
    }

    #[test]
    fn builds_index_and_searches_all_back_and_front() {
        let home = ncc_home();
        let summary = build_index(home.path(), &|_| {}, &|| false).unwrap();
        assert_eq!(summary.source_count, 3);
        assert_eq!(summary.languages, vec!["中文"]);

        let all = search_index(home.path(), "Hello", LangSearchType::All, &|_| {}).unwrap();
        assert_eq!(all.len(), 3);
        let back = search_index(home.path(), "Hello", LangSearchType::Back, &|_| {}).unwrap();
        assert_eq!(back.len(), 2);
        let front = search_index(home.path(), "Hello", LangSearchType::Front, &|_| {}).unwrap();
        assert_eq!(front.len(), 1);
        assert_eq!(front[0].source.kind, LangKind::Front);
        assert_eq!(front[0].hits[0].line_num, 0);
        // Case-sensitive.
        assert!(search_index(home.path(), "HELLO", LangSearchType::All, &|_| {}).unwrap().is_empty());
    }

    #[test]
    fn derives_language_type_resmodule_and_save_target() {
        let home = ncc_home();
        build_index(home.path(), &|_| {}, &|| false).unwrap();
        let matches = search_index(home.path(), "Hello World", LangSearchType::All, &|_| {}).unwrap();
        let jar_source = &matches[0].source;
        assert_eq!(jar_source.kind, LangKind::Jar);
        assert_eq!(jar_source.language_type(), "simpchn");
        assert_eq!(jar_source.resmodule(), "res");
        assert_eq!(jar_source.str_language_type(), "简体");
        assert_eq!(jar_source.file_name(), "a.properties");
        let target = jar_source.resolve_save_target(home.path());
        assert!(target.ends_with("resources/lang/simpchn/res/a.properties"));
        let display = jar_source.display_name();
        assert!(display.starts_with("mod.jar!uyonyou/simpchn"));
    }

    #[test]
    fn reads_and_saves_preserving_encoding_and_backing_up() {
        let home = ncc_home();
        build_index(home.path(), &|_| {}, &|| false).unwrap();
        // Patch file: UTF-8, editable in place, existing target gets a backup.
        let matches = search_index(home.path(), "patch", LangSearchType::Back, &|_| {}).unwrap();
        let patch = &matches[0].source;
        let read = read_source(patch).unwrap();
        assert_eq!(read.encoding, "UTF-8");
        assert!(!read.had_bom);
        let saved = save_source(home.path(), patch, "patch.hello=Hi\n", None).unwrap();
        assert!(saved.backup.is_some());
        assert_eq!(std::fs::read_to_string(&saved.target).unwrap(), "patch.hello=Hi\n");
        // Jar entry: saving writes a HOME patch, encoding preserved (UTF-16LE without BOM).
        let jar_matches = search_index(home.path(), "Hello World", LangSearchType::All, &|_| {}).unwrap();
        let jar_source = &jar_matches[0].source;
        let read = read_source(jar_source).unwrap();
        assert_eq!(read.encoding, "UTF-16LE");
        let saved = save_source(home.path(), jar_source, "key.hello=Patched\n", None).unwrap();
        assert!(saved.target.ends_with("resources/lang/simpchn/res/a.properties"));
        let bytes = std::fs::read(&saved.target).unwrap();
        assert_eq!(detect_for_test(&bytes), "UTF-16LE");
        assert_eq!(read_source(jar_source).unwrap().content.contains("Hello World"), true);
    }

    fn detect_for_test(bytes: &[u8]) -> String {
        charset::detect(bytes, None).name()
    }

    #[test]
    fn locates_ncc_home_above_a_start_directory() {
        let home = ncc_home();
        let nested = home.path().join("hotwebs/nccloud/resources");
        assert_eq!(locate_home(Some(&nested)), Some(home.path().to_path_buf()));
        let other = tempfile::tempdir().unwrap();
        assert_eq!(locate_home(Some(other.path())), None);
    }
}
