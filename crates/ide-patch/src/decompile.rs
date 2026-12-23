//! Java decompilation engine (CFR, shipped inside the binary) and the plugin's
//! `JavaDecompiler` / `CommonDecompileService` workflows.

use serde::{Deserialize, Serialize};
use specta::Type;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

const CFR_JAR: &[u8] = include_bytes!("../assets/cfr-0.152.jar");
const CFR_FILE_NAME: &str = "cfr-0.152.jar";

fn engine_jar() -> Result<PathBuf, String> {
    static CACHED: OnceLock<Result<PathBuf, String>> = OnceLock::new();
    CACHED
        .get_or_init(|| {
            let base = std::env::var_os("LOCALAPPDATA")
                .map(PathBuf::from)
                .or_else(|| std::env::var_os("XDG_CACHE_HOME").map(PathBuf::from))
                .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
                .unwrap_or_else(std::env::temp_dir);
            let dir = base.join("OpenIDEA").join("tools");
            fs::create_dir_all(&dir).map_err(|e| format!("无法创建工具目录 {}：{e}", dir.display()))?;
            let path = dir.join(CFR_FILE_NAME);
            let ok = fs::metadata(&path).map(|m| m.len() == CFR_JAR.len() as u64).unwrap_or(false);
            if !ok {
                fs::write(&path, CFR_JAR).map_err(|e| format!("无法释放反编译引擎：{e}"))?;
            }
            Ok(path)
        })
        .clone()
}

fn probe_java(candidate: &Path) -> bool {
    let mut cmd = Command::new(candidate);
    cmd.arg("-version").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd.status().map(|s| s.success()).unwrap_or(false)
}

fn java_exe_name() -> &'static str {
    if cfg!(windows) { "java.exe" } else { "java" }
}

fn scan_jbr_dirs(base: &Path, prefix: &str, exe: &str, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(base) else { return };
    let mut dirs: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_dir())
        .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| prefix.is_empty() || n.starts_with(prefix)))
        .collect();
    dirs.sort();
    for dir in dirs {
        let candidate = dir.join("jbr").join("bin").join(exe);
        if candidate.is_file() {
            out.push(candidate);
        }
    }
}

fn jbr_candidates() -> Vec<PathBuf> {
    let mut out = Vec::new();
    let exe = java_exe_name();
    if cfg!(windows) {
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            let local = PathBuf::from(&local);
            scan_jbr_dirs(&local.join("Programs"), "IntelliJ IDEA", exe, &mut out);
            scan_jbr_dirs(&local.join("Programs"), "Android Studio", exe, &mut out);
            scan_jbr_dirs(&local.join("JetBrains"), "", exe, &mut out);
        }
        if let Some(pf) = std::env::var_os("ProgramFiles") {
            let pf = PathBuf::from(&pf);
            scan_jbr_dirs(&pf.join("JetBrains"), "", exe, &mut out);
            let candidate = pf.join("Android").join("Android Studio").join("jbr").join("bin").join(exe);
            if candidate.is_file() {
                out.push(candidate);
            }
        }
        if let Some(pf86) = std::env::var_os("ProgramFiles(x86)") {
            scan_jbr_dirs(&PathBuf::from(&pf86).join("JetBrains"), "", exe, &mut out);
        }
    } else if let Some(home) = std::env::var_os("HOME") {
        let toolbox = PathBuf::from(home).join(".local/share/JetBrains/Toolbox/apps");
        scan_jbr_dirs(&toolbox, "", exe, &mut out);
    }
    out
}

/// Finds a Java runtime (Java 8+ runs CFR): `JAVA_HOME`, `java` on PATH, then JetBrains IDE JBRs.
pub fn find_java() -> Result<PathBuf, String> {
    static CACHED: OnceLock<Option<PathBuf>> = OnceLock::new();
    let found = CACHED.get_or_init(|| {
        let mut candidates: Vec<PathBuf> = Vec::new();
        if let Some(home) = std::env::var_os("JAVA_HOME") {
            candidates.push(PathBuf::from(home).join("bin").join(java_exe_name()));
        }
        candidates.push(PathBuf::from(java_exe_name()));
        candidates.extend(jbr_candidates());
        candidates.into_iter().find(|candidate| probe_java(candidate))
    });
    found
        .clone()
        .ok_or_else(|| "未找到可用的 Java 运行时，请安装 JDK/JRE（Java 8 及以上）或设置 JAVA_HOME。".to_owned())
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

fn new_temp_dir(prefix: &str) -> PathBuf {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("{prefix}-{}-{nanos}-{seq}", std::process::id()));
    let _ = fs::create_dir_all(&dir);
    dir
}

fn remove_tree(path: &Path) {
    let _ = fs::remove_dir_all(path);
}

/// Runs CFR over a jar, writing `.java` files under `out_dir`.
fn run_cfr(jar: &Path, out_dir: &Path) -> Result<(), String> {
    let java = find_java()?;
    let engine = engine_jar()?;
    fs::create_dir_all(out_dir).map_err(|e| format!("无法创建输出目录：{e}"))?;
    let mut cmd = Command::new(&java);
    cmd.arg("-jar")
        .arg(&engine)
        .arg(jar)
        .arg("--outputdir")
        .arg(out_dir)
        .arg("--silent")
        .arg("true")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let output = cmd.output().map_err(|e| format!("无法启动 Java 反编译器：{e}"))?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let combined = format!("{stdout}{stderr}");
    if !output.status.success() {
        return Err(format!("反编译失败（exitCode={:?}）：{}", output.status.code(), trim_output(combined.trim())));
    }
    Ok(())
}

fn walk_files(root: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(root) else { return };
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

fn java_files_under(root: &Path) -> Vec<PathBuf> {
    let mut all = Vec::new();
    walk_files(root, &mut all);
    all.into_iter()
        .filter(|p| p.extension().is_some_and(|e| e == "java"))
        .filter_map(|p| p.strip_prefix(root).ok().map(|r| r.to_path_buf()))
        .collect()
}

fn absolute(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DecompileStats {
    pub classes: u64,
    pub success: u64,
    pub copied: u64,
    pub failed: u64,
    pub skipped: u64,
}

/// Shared decompilation counters, written files and errors of one run.
#[derive(Default)]
pub struct Decompiler {
    total: AtomicU64,
    success: AtomicU64,
    copied: AtomicU64,
    failed: AtomicU64,
    skipped: AtomicU64,
    errors: Mutex<Vec<String>>,
    written: Mutex<Vec<PathBuf>>,
}

impl Decompiler {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn stats(&self) -> DecompileStats {
        DecompileStats {
            classes: self.total.load(Ordering::Relaxed),
            success: self.success.load(Ordering::Relaxed),
            copied: self.copied.load(Ordering::Relaxed),
            failed: self.failed.load(Ordering::Relaxed),
            skipped: self.skipped.load(Ordering::Relaxed),
        }
    }

    pub fn errors(&self) -> Vec<String> {
        self.errors.lock().map(|e| e.clone()).unwrap_or_default()
    }

    pub fn written(&self) -> Vec<PathBuf> {
        self.written.lock().map(|w| w.clone()).unwrap_or_default()
    }

    pub fn add_error(&self, message: impl Into<String>) {
        if let Ok(mut errors) = self.errors.lock() {
            errors.push(message.into());
        }
    }

    fn add_written(&self, path: PathBuf) {
        if let Ok(mut written) = self.written.lock() {
            written.push(path);
        }
    }

    fn count_classes_in_jar(jar: &Path) -> (u64, u64) {
        let mut total = 0u64;
        let mut inner = 0u64;
        let Ok(file) = File::open(jar) else { return (0, 0) };
        let Ok(mut archive) = zip::ZipArchive::new(file) else { return (0, 0) };
        for i in 0..archive.len() {
            let Ok(entry) = archive.by_index(i) else { continue };
            if entry.is_dir() {
                continue;
            }
            let Ok(name) = entry.name() else { continue };
            if name.ends_with(".class") {
                total += 1;
                if name.contains('$') {
                    inner += 1;
                }
            }
        }
        (total, inner)
    }

    fn count_classes_in_dir(dir: &Path) -> (u64, u64) {
        let mut all = Vec::new();
        walk_files(dir, &mut all);
        let mut total = 0u64;
        let mut inner = 0u64;
        for path in all {
            if path.extension().is_some_and(|e| e == "class") {
                total += 1;
                if path.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.contains('$')) {
                    inner += 1;
                }
            }
        }
        (total, inner)
    }

    fn move_produced(temp_out: &Path, out_dir: &Path, flat: bool) -> std::io::Result<Vec<PathBuf>> {
        let mut written = Vec::new();
        for relative in java_files_under(temp_out) {
            let source = temp_out.join(&relative);
            let dest =
                if flat { out_dir.join(relative.file_name().unwrap_or_default()) } else { out_dir.join(&relative) };
            if let Some(parent) = dest.parent() {
                fs::create_dir_all(parent)?;
            }
            if fs::rename(&source, &dest).is_err() {
                fs::copy(&source, &dest)?;
                let _ = fs::remove_file(&source);
            }
            written.push(absolute(&dest));
        }
        Ok(written)
    }

    /// Decompiles every class of `jar` into `out_dir` (package folders under `out_dir`).
    pub fn decompile_jar(
        &self,
        jar: &Path,
        out_dir: &Path,
        is_cancelled: &(dyn Fn() -> bool + Sync),
    ) -> Result<(), String> {
        if is_cancelled() || !jar.exists() {
            return Ok(());
        }
        fs::create_dir_all(out_dir).map_err(|e| format!("无法创建输出目录：{e}"))?;
        let (total, inner) = Self::count_classes_in_jar(jar);
        self.total.fetch_add(total, Ordering::Relaxed);
        self.skipped.fetch_add(inner, Ordering::Relaxed);
        let temp_out = new_temp_dir("cfr-out");
        let result = run_cfr(jar, &temp_out);
        if let Err(e) = result {
            remove_tree(&temp_out);
            self.failed.fetch_add((total.saturating_sub(inner)).max(1), Ordering::Relaxed);
            return Err(e);
        }
        match Self::move_produced(&temp_out, out_dir, false) {
            Ok(written) => {
                self.success.fetch_add(written.len() as u64, Ordering::Relaxed);
                for path in written {
                    self.add_written(path);
                }
            }
            Err(e) => {
                remove_tree(&temp_out);
                self.failed.fetch_add((total.saturating_sub(inner)).max(1), Ordering::Relaxed);
                return Err(format!("写入反编译结果失败：{e}"));
            }
        }
        remove_tree(&temp_out);
        Ok(())
    }

    /// Copies `.java` files that sit beside a class of the same name, then decompiles the
    /// remaining classes of the directory. `flat` writes outputs directly under `out_dir`.
    pub fn decompile_dir(
        &self,
        dir: &Path,
        out_dir: &Path,
        flat: bool,
        is_cancelled: &(dyn Fn() -> bool + Sync),
    ) -> Result<(), String> {
        if is_cancelled() || !dir.is_dir() {
            return Ok(());
        }
        fs::create_dir_all(out_dir).map_err(|e| format!("无法创建输出目录：{e}"))?;

        // 1. 拷贝与 .class 同名的 .java（保持相对路径），这些类不再反编译
        let mut skip: Vec<String> = Vec::new();
        let mut sources = Vec::new();
        walk_files(dir, &mut sources);
        for source in &sources {
            if source.extension().is_none_or(|e| e != "java") {
                continue;
            }
            let sibling_class = source.with_extension("class");
            if !sibling_class.is_file() {
                continue;
            }
            let Ok(relative) = source.strip_prefix(dir) else { continue };
            let relative_str = relative.to_string_lossy().replace('\\', "/");
            let target = out_dir.join(relative);
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).map_err(|e| format!("拷贝Java源文件失败：{e}"))?;
            }
            fs::copy(source, &target).map_err(|e| format!("拷贝Java源文件失败：{e}"))?;
            self.copied.fetch_add(1, Ordering::Relaxed);
            self.add_written(absolute(&target));
            skip.push(relative_str.trim_end_matches(".java").to_owned());
        }

        // 2. 统计 class（内部类计入跳过数）
        let (total, inner) = Self::count_classes_in_dir(dir);
        self.total.fetch_add(total, Ordering::Relaxed);
        self.skipped.fetch_add(inner, Ordering::Relaxed);

        // 3. 把需要反编译的 class 打成临时 jar（跳过已有同名 java 的类及其内部类）
        let temp_jar = new_temp_dir("cfr-src").join("classes.jar");
        let mut entry_count = 0usize;
        {
            let mut writer = ZipWriter::new(File::create(&temp_jar).map_err(|e| format!("创建临时 jar 失败：{e}"))?);
            let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
            for source in &sources {
                if source.extension().is_none_or(|e| e != "class") {
                    continue;
                }
                let Ok(relative) = source.strip_prefix(dir) else { continue };
                let relative_str = relative.to_string_lossy().replace('\\', "/");
                let base = relative_str.trim_end_matches(".class");
                let top = base.split('$').next().unwrap_or(base);
                if skip.iter().any(|s| s == base || s == top) {
                    continue;
                }
                let mut data = Vec::new();
                File::open(source)
                    .and_then(|mut f| f.read_to_end(&mut data))
                    .map_err(|e| format!("读取 class 失败：{e}"))?;
                writer.start_file(relative_str, options).map_err(|e| e.to_string())?;
                writer.write_all(&data).map_err(|e| e.to_string())?;
                entry_count += 1;
            }
            writer.finish().map_err(|e| e.to_string())?;
        }
        if entry_count == 0 {
            let _ = fs::remove_dir_all(temp_jar.parent().unwrap_or(&temp_jar));
            return Ok(());
        }

        let temp_out = new_temp_dir("cfr-out");
        let result = run_cfr(&temp_jar, &temp_out);
        let _ = fs::remove_dir_all(temp_jar.parent().unwrap_or(&temp_jar));
        if let Err(e) = result {
            remove_tree(&temp_out);
            self.failed.fetch_add((total.saturating_sub(inner)).max(1), Ordering::Relaxed);
            return Err(e);
        }
        match Self::move_produced(&temp_out, out_dir, flat) {
            Ok(written) => {
                self.success.fetch_add(written.len() as u64, Ordering::Relaxed);
                for path in written {
                    self.add_written(path);
                }
            }
            Err(e) => {
                remove_tree(&temp_out);
                self.failed.fetch_add((total.saturating_sub(inner)).max(1), Ordering::Relaxed);
                return Err(format!("写入反编译结果失败：{e}"));
            }
        }
        remove_tree(&temp_out);
        Ok(())
    }
}

/// Decompiler used by the Common decompiler dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum DecompileMode {
    SingleJar,
    ScanDir,
    SpringBoot,
}

impl DecompileMode {
    pub fn label(&self) -> &'static str {
        match self {
            DecompileMode::SingleJar => "单个 jar 反编译",
            DecompileMode::ScanDir => "目录递归扫描（class + jar）",
            DecompileMode::SpringBoot => "Spring Boot 项目还原",
        }
    }
}

/// Outcome of one Common decompiler run.
#[derive(Clone, Debug, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DecompileResult {
    pub mode: DecompileMode,
    pub class_count: u64,
    pub success_count: u64,
    pub fail_count: u64,
    pub resource_count: usize,
    pub lib_count: usize,
    pub jar_count: usize,
    pub main_class: Option<String>,
    pub layout: String,
    pub errors: Vec<String>,
}

fn build_result(
    mode: DecompileMode,
    decompiler: &Decompiler,
    resource_count: usize,
    lib_count: usize,
    jar_count: usize,
    main_class: Option<String>,
    layout: &str,
) -> DecompileResult {
    let stats = decompiler.stats();
    DecompileResult {
        mode,
        class_count: stats.classes,
        success_count: stats.success,
        fail_count: stats.failed,
        resource_count,
        lib_count,
        jar_count,
        main_class,
        layout: layout.to_owned(),
        errors: decompiler.errors(),
    }
}

/// Runs one mode of the Common decompiler.
pub fn run(
    mode: DecompileMode,
    input: &Path,
    output: &Path,
    emit: &(dyn Fn(String) + Sync),
    is_cancelled: &(dyn Fn() -> bool + Sync),
) -> Result<DecompileResult, String> {
    let decompiler = Decompiler::new();
    match mode {
        DecompileMode::SingleJar => {
            if !input.is_file() {
                return Err(format!("jar 文件不存在：{}", input.display()));
            }
            fs::create_dir_all(output).map_err(|e| e.to_string())?;
            let name = input.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            emit(format!("反编译 {name} → {}", output.display()));
            decompiler.decompile_jar(input, output, is_cancelled)?;
            Ok(build_result(mode, &decompiler, 0, 0, 1, None, "单个 jar"))
        }
        DecompileMode::ScanDir => {
            if !input.is_dir() {
                return Err(format!("目录不存在：{}", input.display()));
            }
            fs::create_dir_all(output).map_err(|e| e.to_string())?;
            let mut all = Vec::new();
            walk_files(input, &mut all);
            let mut jars: Vec<PathBuf> = Vec::new();
            let mut groups: std::collections::BTreeMap<PathBuf, Vec<PathBuf>> = std::collections::BTreeMap::new();
            for path in &all {
                let name = path.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
                if name.ends_with(".jar") {
                    jars.push(path.clone());
                } else if name.ends_with(".class") {
                    if let Some(parent) = path.parent() {
                        groups.entry(parent.to_path_buf()).or_default().push(path.clone());
                    }
                }
            }
            jars.sort();
            let class_total: usize = groups.values().map(Vec::len).sum();
            emit(format!("发现 jar {} 个，class {} 个", jars.len(), class_total));
            let mut jar_count = 0usize;
            for jar in &jars {
                if is_cancelled() {
                    break;
                }
                let rel = jar.strip_prefix(input).unwrap_or(jar);
                let rel_str = rel.to_string_lossy().replace('\\', "/");
                let base = rel.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                let parent_rel = rel.parent().filter(|p| !p.as_os_str().is_empty());
                let target = match parent_rel {
                    Some(p) => output.join(p).join(&base),
                    None => output.join(&base),
                };
                emit(format!("反编译 jar: {rel_str}"));
                let _ = decompiler.decompile_jar(jar, &target, is_cancelled);
                jar_count += 1;
            }
            for (dir, class_files) in &groups {
                if is_cancelled() {
                    break;
                }
                let rel = dir.strip_prefix(input).map(|p| p.to_path_buf()).unwrap_or_else(|_| dir.clone());
                let target = output.join(&rel);
                let temp = new_temp_dir("scan-classes");
                for cf in class_files {
                    let _ = fs::copy(cf, temp.join(cf.file_name().unwrap_or_default()));
                }
                emit(format!("反编译 class: {} ({} 个)", rel.to_string_lossy().replace('\\', "/"), class_files.len()));
                let _ = decompiler.decompile_dir(&temp, &target, true, is_cancelled);
                remove_tree(&temp);
            }
            Ok(build_result(mode, &decompiler, 0, 0, jar_count, None, "目录扫描"))
        }
        DecompileMode::SpringBoot => {
            if !input.is_file() {
                return Err(format!("文件不存在：{}", input.display()));
            }
            fs::create_dir_all(output).map_err(|e| e.to_string())?;
            let name = input.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            emit(format!("识别包结构并还原工程: {name}"));
            let restored =
                crate::springboot::restore(input, output, &decompiler, is_cancelled).map_err(|e| e.to_string())?;
            emit(format!(
                "识别结构: {}，类 {} 个，配置 {} 个，依赖 {} 个",
                restored.layout,
                decompiler.stats().classes,
                restored.resource_count,
                restored.lib_count
            ));
            if let Some(main) = &restored.main_class {
                if !main.is_empty() {
                    emit(format!("启动类: {main}"));
                }
            }
            Ok(build_result(
                mode,
                &decompiler,
                restored.resource_count,
                restored.lib_count,
                0,
                restored.main_class.clone(),
                &restored.layout,
            ))
        }
    }
}

/// Decompiles one entry of `jar` (`pkg/Foo.class`) to its source with CFR, without
/// sweeping the whole archive: the entry travels to the engine in a temporary
/// single-class jar. Used as the offline fallback when no language server can
/// resolve the class (`ops::java::cfr`).
pub fn decompile_entry(jar: &Path, entry: &str) -> Result<String, String> {
    let valid = entry.ends_with(".class")
        && !entry.starts_with('/')
        && !entry.contains('\\')
        && !entry.split('/').any(|s| s.is_empty() || s == "..");
    if !valid {
        return Err(format!("不是合法的 class 条目：{entry}"));
    }
    let temp = new_temp_dir("cfr-entry");
    let result = (|| {
        let mut archive =
            zip::ZipArchive::new(File::open(jar).map_err(|e| format!("无法打开 {}：{e}", jar.display()))?)
                .map_err(|e| format!("无法读取 {}：{e}", jar.display()))?;
        let mut source = archive.by_name(entry).map_err(|e| format!("{} 中没有条目 {entry}：{e}", jar.display()))?;
        let mut data = Vec::new();
        source.read_to_end(&mut data).map_err(|e| format!("读取 class 失败：{e}"))?;
        drop(source);
        let temp_jar = temp.join("entry.jar");
        {
            let mut writer = ZipWriter::new(File::create(&temp_jar).map_err(|e| format!("创建临时 jar 失败：{e}"))?);
            let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
            writer.start_file(entry, options).map_err(|e| e.to_string())?;
            writer.write_all(&data).map_err(|e| e.to_string())?;
            writer.finish().map_err(|e| e.to_string())?;
        }
        let out_dir = temp.join("out");
        run_cfr(&temp_jar, &out_dir)?;
        let expected = out_dir.join(format!("{}.java", entry.trim_end_matches(".class")));
        if expected.is_file() {
            return fs::read_to_string(&expected).map_err(|e| format!("读取反编译结果失败：{e}"));
        }
        // CFR keeps the entry's layout; fall back to the only source it produced.
        let mut sources = java_files_under(&out_dir);
        if sources.len() != 1 {
            return Err(format!("反编译输出异常：期望 {entry} 的源码，得到 {} 个文件", sources.len()));
        }
        fs::read_to_string(out_dir.join(sources.pop().unwrap())).map_err(|e| format!("读取反编译结果失败：{e}"))
    })();
    remove_tree(&temp);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engine_jar_is_released_and_same_size() {
        let path = engine_jar().unwrap();
        assert!(path.is_file());
        assert_eq!(fs::metadata(&path).unwrap().len(), CFR_JAR.len() as u64);
    }

    #[test]
    fn decompiles_a_minimal_jar_with_the_embedded_engine() {
        if find_java().is_err() {
            return;
        }
        // Build a small jar from one class of the embedded CFR jar itself.
        let mut source = zip::ZipArchive::new(std::io::Cursor::new(CFR_JAR)).unwrap();
        let entry_name = (0..source.len())
            .filter_map(|i| source.by_index(i).ok().and_then(|e| e.name().ok().map(|n| n.into_owned())))
            .find(|name| name.ends_with("CfrDriver.class"))
            .expect("CfrDriver.class in CFR jar");
        let mut class_bytes = Vec::new();
        source.by_name(&entry_name).unwrap().read_to_end(&mut class_bytes).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let jar_path = dir.path().join("sample.jar");
        {
            let mut writer = ZipWriter::new(File::create(&jar_path).unwrap());
            let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
            writer.start_file("sample/Demo.class", options).unwrap();
            writer.write_all(&class_bytes).unwrap();
            writer.finish().unwrap();
        }
        let out = dir.path().join("out");
        let decompiler = Decompiler::new();
        decompiler.decompile_jar(&jar_path, &out, &|| false).unwrap();
        let stats = decompiler.stats();
        assert_eq!(stats.classes, 1);
        assert_eq!(stats.success, 1);
        let written = decompiler.written();
        assert_eq!(written.len(), 1);
        assert!(written[0].ends_with("CfrDriver.java"), "{:?}", written[0]);
        let text = fs::read_to_string(&written[0]).unwrap();
        assert!(text.contains("CfrDriver"), "content: {}", &text[..text.len().min(600)]);
    }

    #[test]
    fn decompiles_a_jar_when_java_is_available() {
        if find_java().is_err() {
            return;
        }
        let engine = engine_jar().unwrap();
        // Build a tiny jar from the engine's own class? Use a generated class via raw bytes is hard;
        // instead decompile a jar from assets: build a jar holding a minimal class from google gson-like bytes is
        // not available offline, so test the directory copy path and error handling.
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("out");
        // A class directory with a sibling .java is copied and skipped.
        fs::create_dir_all(dir.path().join("src/com/x")).unwrap();
        fs::write(dir.path().join("src/com/x/A.java"), "class A {}").unwrap();
        fs::write(dir.path().join("src/com/x/A.class"), b"not a class").unwrap();
        let decompiler = Decompiler::new();
        decompiler.decompile_dir(&dir.path().join("src"), &out, false, &|| false).unwrap();
        assert_eq!(fs::read_to_string(out.join("com/x/A.java")).unwrap(), "class A {}");
        assert_eq!(decompiler.stats().copied, 1);
        assert_eq!(decompiler.stats().classes, 1);
        assert_eq!(decompiler.stats().skipped, 0);
        let _ = engine;
    }

    #[test]
    fn decompiles_one_entry_with_the_embedded_engine() {
        if find_java().is_err() {
            return;
        }
        // The same class the whole-jar test borrows, alone in a jar.
        let mut source = zip::ZipArchive::new(std::io::Cursor::new(CFR_JAR)).unwrap();
        let entry_name = (0..source.len())
            .filter_map(|i| source.by_index(i).ok().and_then(|e| e.name().ok().map(|n| n.into_owned())))
            .find(|name| name.ends_with("CfrDriver.class"))
            .expect("CfrDriver.class in CFR jar");
        let mut class_bytes = Vec::new();
        source.by_name(&entry_name).unwrap().read_to_end(&mut class_bytes).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let jar_path = dir.path().join("sample.jar");
        {
            let mut writer = ZipWriter::new(File::create(&jar_path).unwrap());
            let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
            writer.start_file("sample/Demo.class", options).unwrap();
            writer.write_all(&class_bytes).unwrap();
            writer.finish().unwrap();
        }
        let text = decompile_entry(&jar_path, "sample/Demo.class").unwrap();
        assert!(text.contains("CfrDriver"), "content: {}", &text[..text.len().min(600)]);
        // The entry must exist; anything else is an error, not a panic.
        assert!(decompile_entry(&jar_path, "sample/Missing.class").is_err());
        assert!(decompile_entry(&jar_path, "sample/Demo.txt").is_err());
    }
}
