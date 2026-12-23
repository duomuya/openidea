//! NCC decompile tool: scans an NCC Home (modules, hotwebs, external) and decompiles every
//! jar / class directory into `{output_dir}/{home_name}_sourcecode`, with a class index and
//! error log (the IntelliJ plugin's `NccDecompilerDialog` + `JavaDecompiler`).

use crate::decompile::{DecompileStats, Decompiler};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// Module / version information for the dialog.
#[derive(Clone, Debug, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct NccInfo {
    pub modules: Vec<String>,
    pub has_fbip: bool,
    pub has_nccloud: bool,
}

/// Lists `{home}/modules` subdirectory names and probes hotwebs applications.
pub fn info(home: &Path) -> NccInfo {
    let modules = list_dirs(&home.join("modules"))
        .into_iter()
        .filter_map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
        .collect();
    let hw = home.join("hotwebs");
    NccInfo { modules, has_fbip: hw.join("fbip").is_dir(), has_nccloud: hw.join("nccloud").is_dir() }
}

/// What the NCC dialog asks to decompile.
#[derive(Clone, Debug, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct NccConfig {
    pub home: String,
    pub output_dir: String,
    pub modules: Vec<String>,
    pub hotwebs_classes: bool,
    pub hotwebs_lib: bool,
    pub external: bool,
    /// "fbip" (8.1) or "nccloud" (8.0).
    pub webapp: String,
    pub overwrite: bool,
    pub threads: u32,
}

/// One running task shown in the progress line.
#[derive(Clone, Debug, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct NccActiveTask {
    pub desc: String,
    pub elapsed_secs: f64,
}

/// Progress / log events streamed to the dialog.
#[derive(Clone, Debug, Serialize, Deserialize, Type)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum NccEvent {
    Log { message: String },
    Progress { done: usize, total: usize, active: usize, active_tasks: Vec<NccActiveTask>, stats: DecompileStats },
}

/// Final state of a run.
#[derive(Clone, Debug, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct NccSummary {
    pub stopped: bool,
    pub modules: usize,
    pub tasks: usize,
    pub stats: DecompileStats,
    pub index_file: Option<String>,
    pub errors_file: Option<String>,
}

struct NccTask {
    src: PathBuf,
    out: PathBuf,
    is_jar: bool,
    module: String,
    typ: String,
    desc: String,
}

fn list_dirs(dir: &Path) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = fs::read_dir(dir)
        .map(|e| e.filter_map(|x| x.ok().map(|x| x.path())).filter(|p| p.is_dir()).collect())
        .unwrap_or_default();
    dirs.sort();
    dirs
}

fn list_jars(dir: &Path) -> Vec<PathBuf> {
    let mut jars: Vec<PathBuf> = fs::read_dir(dir)
        .map(|entries| {
            entries
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.is_file())
                .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.ends_with(".jar")))
                .collect()
        })
        .unwrap_or_default();
    jars.sort();
    jars
}

fn has_class_recursive(dir: &Path) -> bool {
    let Ok(entries) = fs::read_dir(dir) else { return false };
    for entry in entries.filter_map(|e| e.ok()) {
        let path = entry.path();
        if path.is_dir() {
            if has_class_recursive(&path) {
                return true;
            }
        } else if path.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.ends_with(".class")) {
            return true;
        }
    }
    false
}

fn add_jar_tasks(dir: &Path, out: &Path, module: &str, typ: &str, tasks: &mut Vec<NccTask>) {
    if !dir.is_dir() {
        return;
    }
    for jar in list_jars(dir) {
        let name = jar.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        tasks.push(NccTask {
            src: jar,
            out: out.to_path_buf(),
            is_jar: true,
            module: module.to_owned(),
            typ: typ.to_owned(),
            desc: format!("{module}/{typ}/{name}"),
        });
    }
}

fn add_class_dir(dir: &Path, out: &Path, module: &str, typ: &str, tasks: &mut Vec<NccTask>, desc: Option<String>) {
    if dir.is_dir() && has_class_recursive(dir) {
        tasks.push(NccTask {
            src: dir.to_path_buf(),
            out: out.to_path_buf(),
            is_jar: false,
            module: module.to_owned(),
            typ: typ.to_owned(),
            desc: desc.unwrap_or_else(|| format!("{module}/{typ}")),
        });
    }
}

fn collect_module(dir: &Path, module: &str, out_base: &str, tasks: &mut Vec<NccTask>) {
    let public = PathBuf::from(format!("{out_base}/{module}/src/public"));
    let private = PathBuf::from(format!("{out_base}/{module}/src/private"));
    let client = PathBuf::from(format!("{out_base}/{module}/src/client"));
    add_jar_tasks(&dir.join("lib"), &public, module, "public", tasks);
    add_class_dir(&dir.join("classes"), &public, module, "public", tasks, None);
    add_jar_tasks(&dir.join("META-INF/lib"), &private, module, "private", tasks);
    add_class_dir(&dir.join("META-INF/classes"), &private, module, "private", tasks, None);
    add_jar_tasks(&dir.join("client/lib"), &client, module, "client", tasks);
}

fn collect_external(ncc: &Path, out_base: &str, tasks: &mut Vec<NccTask>) {
    let dir = ncc.join("external");
    if !dir.is_dir() {
        return;
    }
    let base = format!("{out_base}/external");
    let public = PathBuf::from(format!("{base}/src/public"));
    let private = PathBuf::from(format!("{base}/src/private"));
    let client = PathBuf::from(format!("{base}/src/client"));
    add_jar_tasks(&dir.join("lib"), &public, "external", "public", tasks);
    add_class_dir(&dir.join("classes"), &public, "external", "public", tasks, None);
    add_jar_tasks(&dir.join("META-INF/lib"), &private, "external", "private", tasks);
    add_class_dir(&dir.join("META-INF/classes"), &private, "external", "private", tasks, None);
    add_jar_tasks(&dir.join("client/lib"), &client, "external", "client", tasks);
}

fn extract_mod(jar: &str) -> Option<String> {
    if jar.starts_with("ui") && jar.ends_with("_nccloud") { Some(jar[2..jar.len() - 8].to_owned()) } else { None }
}

fn collect_hotwebs(ncc: &Path, out_base: &str, do_classes: bool, do_lib: bool, webapp: &str, tasks: &mut Vec<NccTask>) {
    let hw = ncc.join("hotwebs");
    if !hw.is_dir() {
        return;
    }
    if do_classes {
        add_class_dir(
            &hw.join(webapp).join("WEB-INF/classes"),
            &PathBuf::from(format!("{out_base}/clientAll/src/client")),
            "clientAll",
            "client",
            tasks,
            Some(format!("hotwebs/{webapp}/classes")),
        );
    }
    if !do_lib {
        return;
    }
    for h in list_dirs(&hw) {
        let lib = h.join("WEB-INF/lib");
        if !lib.is_dir() {
            continue;
        }
        let h_name = h.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        for j in list_jars(&lib) {
            let j_name = j.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let jn = j_name.trim_end_matches(".jar");
            let desc = format!("{h_name}/{j_name}");
            if let Some(module) = extract_mod(jn) {
                tasks.push(NccTask {
                    src: j,
                    out: PathBuf::from(format!("{out_base}/{module}/src/client")),
                    is_jar: true,
                    module: module.clone(),
                    typ: "client".to_owned(),
                    desc,
                });
            } else {
                tasks.push(NccTask {
                    src: j,
                    out: PathBuf::from(format!("{out_base}/clientAll/src/client")),
                    is_jar: true,
                    module: "clientAll".to_owned(),
                    typ: "client".to_owned(),
                    desc,
                });
            }
        }
    }
}

fn delete_recursive(root: &Path) {
    let _ = fs::remove_dir_all(root);
}

fn delete_module_dir(out_base: &str, module: &str, log: &(dyn Fn(String) + Sync)) {
    let module_out = Path::new(out_base).join(module);
    if module_out.is_dir() {
        log(format!("覆盖模式: 清空模块目录 {module}"));
        delete_recursive(&module_out);
    }
}

fn format_seconds(seconds: f64) -> String {
    if seconds < 60.0 {
        format!("{seconds:.1}s")
    } else {
        let total = seconds.round() as u64;
        format!("{}m{:02}s", total / 60, total % 60)
    }
}

fn time_hms() -> String {
    jiff::Zoned::now().strftime("%H:%M:%S").to_string()
}

struct ActiveEntry {
    desc: String,
    start: Instant,
}

struct Shared {
    done: AtomicUsize,
    active: Mutex<BTreeMap<usize, ActiveEntry>>,
    decompiler: Decompiler,
    cancel: AtomicBool,
    finished: AtomicBool,
}

fn snapshot_progress(shared: &Shared, total: usize) -> NccEvent {
    let now = Instant::now();
    let (active, active_tasks) = match shared.active.lock() {
        Ok(map) => (
            map.len(),
            map.values()
                .map(|e| NccActiveTask {
                    desc: e.desc.clone(),
                    elapsed_secs: now.duration_since(e.start).as_secs_f64(),
                })
                .collect(),
        ),
        Err(_) => (0, Vec::new()),
    };
    NccEvent::Progress {
        done: shared.done.load(Ordering::Relaxed),
        total,
        active,
        active_tasks,
        stats: shared.decompiler.stats(),
    }
}

fn save_index(
    index_root: &str,
    entries: &BTreeSet<String>,
    append: bool,
    log: &(dyn Fn(String) + Sync),
) -> Option<String> {
    let file = Path::new(index_root).join("class_index.txt");
    let mut all: BTreeSet<String> = BTreeSet::new();
    if append && file.is_file() {
        if let Ok(text) = fs::read_to_string(&file) {
            for line in text.lines() {
                let line = line.trim();
                if line.is_empty() || line.starts_with('=') {
                    continue;
                }
                all.insert(line.to_owned());
            }
        }
    }
    all.extend(entries.iter().cloned());
    let mut content = format!("=== 类索引 === 共{}个\n\n", all.len());
    for entry in &all {
        content.push_str(entry);
        content.push('\n');
    }
    match fs::write(&file, content.as_bytes()) {
        Ok(()) => {
            log(format!("索引: {}", file.display()));
            Some(file.to_string_lossy().into_owned())
        }
        Err(_) => None,
    }
}

fn save_errors(index_root: &str, errors: &[String], log: &(dyn Fn(String) + Sync)) -> Option<String> {
    if errors.is_empty() {
        return None;
    }
    let stamp = jiff::Zoned::now().strftime("%Y%m%d_%H%M%S").to_string();
    let file = Path::new(index_root).join(format!("errors_{stamp}.log"));
    let mut content = format!("=== 错误 === 共{}个\n\n", errors.len());
    for error in errors {
        content.push_str(error);
        content.push('\n');
    }
    match fs::write(&file, content.as_bytes()) {
        Ok(()) => {
            log(format!("错误日志: {}", file.display()));
            Some(file.to_string_lossy().into_owned())
        }
        Err(_) => None,
    }
}

/// Runs the configured decompilation. Logs and progress stream through `emit`.
pub fn run(
    config: &NccConfig,
    emit: Arc<dyn Fn(NccEvent) + Send + Sync>,
    is_cancelled: Arc<dyn Fn() -> bool + Send + Sync>,
) -> Result<NccSummary, String> {
    let log_emit = Arc::clone(&emit);
    let log = move |message: String| log_emit(NccEvent::Log { message });
    let home_text = config.home.trim();
    let out_text = config.output_dir.trim();
    if home_text.is_empty() || out_text.is_empty() {
        return Err("请填写路径".to_owned());
    }
    let ncc_home = PathBuf::from(home_text);
    if !ncc_home.is_dir() {
        return Err("NCC目录不存在".to_owned());
    }
    let home_name = ncc_home
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| "ncc".to_owned());
    let effective_out = format!("{}/{}_sourcecode", out_text.replace('\\', "/"), home_name);
    let webapp = if config.webapp == "nccloud" { "nccloud" } else { "fbip" };
    let threads = config.threads.max(1) as usize;

    log("=== NCC反编译工具 ===".to_owned());
    log("反编译器: CFR 0.152 (Java 字节码反编译器)".to_owned());
    log(format!("NCC: {home_text}"));
    log(format!("输出: {effective_out}"));
    log(format!("输出模式: {}", if config.overwrite { "覆盖" } else { "追加" }));
    log(format!(
        "hotwebs: classes={}, lib={}{}",
        config.hotwebs_classes,
        config.hotwebs_lib,
        if config.hotwebs_classes { format!(", 应用={webapp}") } else { String::new() }
    ));
    log(format!("external: {}", config.external));
    log(format!("线程: {threads}"));
    log("=====================\n".to_owned());

    fs::create_dir_all(&effective_out).map_err(|e| format!("无法创建输出目录：{e}"))?;

    let mut tasks: Vec<NccTask> = Vec::new();
    let mut scanned_modules = 0usize;
    let mut stopped = false;

    if !config.modules.is_empty() {
        log(format!("扫描已选模块({}个)...", config.modules.len()));
        let selected: BTreeSet<&str> = config.modules.iter().map(String::as_str).collect();
        for m in list_dirs(&ncc_home.join("modules")) {
            let name = m.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            if !selected.contains(name.as_str()) {
                continue;
            }
            if is_cancelled() {
                stopped = true;
                break;
            }
            scanned_modules += 1;
            if config.overwrite {
                delete_module_dir(&effective_out, &name, &log);
            }
            collect_module(&m, &name, &effective_out, &mut tasks);
        }
    }
    if !stopped && (config.hotwebs_classes || config.hotwebs_lib) {
        log("扫描hotwebs...".to_owned());
        if config.overwrite {
            delete_module_dir(&effective_out, "clientAll", &log);
        }
        collect_hotwebs(&ncc_home, &effective_out, config.hotwebs_classes, config.hotwebs_lib, webapp, &mut tasks);
    }
    if !stopped && config.external {
        log("扫描external...".to_owned());
        if config.overwrite {
            delete_module_dir(&effective_out, "external", &log);
        }
        if !ncc_home.join("external").is_dir() {
            log("未找到 external 目录，跳过".to_owned());
        }
        collect_external(&ncc_home, &effective_out, &mut tasks);
    }

    let total = tasks.len();
    log(format!("扫描完成: {scanned_modules}模块, {total}任务\n"));

    let shared = Arc::new(Shared {
        done: AtomicUsize::new(0),
        active: Mutex::new(BTreeMap::new()),
        decompiler: Decompiler::new(),
        cancel: AtomicBool::new(false),
        finished: AtomicBool::new(false),
    });

    if !stopped && total > 0 {
        let queue: Arc<Mutex<VecDeque<(usize, NccTask)>>> =
            Arc::new(Mutex::new(tasks.into_iter().enumerate().collect()));
        let remaining = Arc::new((Mutex::new(threads), Condvar::new()));

        for _ in 0..threads {
            let queue = Arc::clone(&queue);
            let shared = Arc::clone(&shared);
            let remaining = Arc::clone(&remaining);
            let emit = Arc::clone(&emit);
            let is_cancelled = Arc::clone(&is_cancelled);
            std::thread::spawn(move || {
                loop {
                    if shared.cancel.load(Ordering::Relaxed) || is_cancelled() {
                        shared.cancel.store(true, Ordering::Relaxed);
                        break;
                    }
                    let next = queue.lock().ok().and_then(|mut q| q.pop_front());
                    let Some((index, task)) = next else { break };
                    emit(NccEvent::Log { message: format!("[{}] 开始: {}", time_hms(), task.desc) });
                    if let Ok(mut active) = shared.active.lock() {
                        active.insert(index, ActiveEntry { desc: task.desc.clone(), start: Instant::now() });
                    }
                    let start = Instant::now();
                    let cancelled = Arc::clone(&is_cancelled);
                    let result = if task.is_jar {
                        shared.decompiler.decompile_jar(&task.src, &task.out, cancelled.as_ref())
                    } else {
                        shared.decompiler.decompile_dir(&task.src, &task.out, false, cancelled.as_ref())
                    };
                    if let Ok(mut active) = shared.active.lock() {
                        active.remove(&index);
                    }
                    match result {
                        Ok(()) => {
                            if !shared.cancel.load(Ordering::Relaxed) && !is_cancelled() {
                                shared.done.fetch_add(1, Ordering::Relaxed);
                                emit(NccEvent::Log {
                                    message: format!(
                                        "[{}] 完成(耗时 {}): {}",
                                        time_hms(),
                                        format_seconds(start.elapsed().as_secs_f64()),
                                        task.desc
                                    ),
                                });
                            }
                        }
                        Err(e) => {
                            shared
                                .decompiler
                                .add_error(format!("[{}/{}] {} - {}", task.module, task.typ, task.desc, e));
                            emit(NccEvent::Log { message: format!("[{}] 失败: {}", time_hms(), task.desc) });
                        }
                    }
                }
                if let Ok(mut count) = remaining.0.lock() {
                    *count -= 1;
                    remaining.1.notify_all();
                }
            });
        }

        // Progress ticker.
        {
            let shared = Arc::clone(&shared);
            let emit = Arc::clone(&emit);
            std::thread::spawn(move || {
                while !shared.finished.load(Ordering::Relaxed) {
                    emit(snapshot_progress(&shared, total));
                    std::thread::sleep(Duration::from_millis(500));
                }
            });
        }

        // Wait for the workers (or for Stop).
        let mut count = remaining.0.lock().map_err(|_| "状态锁不可用".to_owned())?;
        loop {
            if *count == 0 {
                break;
            }
            if is_cancelled() {
                shared.cancel.store(true, Ordering::Relaxed);
                stopped = true;
                break;
            }
            let (guard, _) =
                remaining.1.wait_timeout(count, Duration::from_millis(200)).map_err(|_| "状态锁不可用".to_owned())?;
            count = guard;
        }
        drop(count);
        shared.finished.store(true, Ordering::Relaxed);
        emit(snapshot_progress(&shared, total));
    } else if !stopped {
        log("无任务".to_owned());
    }

    if is_cancelled() {
        stopped = true;
        shared.cancel.store(true, Ordering::Relaxed);
    }
    shared.finished.store(true, Ordering::Relaxed);

    // Index entries: written .java files relative to the raw output directory.
    let index_root = out_text;
    let index_root_abs = std::path::absolute(Path::new(index_root)).unwrap_or_else(|_| PathBuf::from(index_root));
    let mut entries = BTreeSet::new();
    for abs in shared.decompiler.written() {
        let Ok(rel) = abs.strip_prefix(&index_root_abs) else { continue };
        let rel = rel.to_string_lossy().replace('\\', "/");
        let rel = rel.strip_suffix(".java").unwrap_or(&rel).to_owned();
        entries.insert(rel);
    }
    let index_file = save_index(index_root, &entries, !config.overwrite, &log);
    let errors_file = save_errors(index_root, &shared.decompiler.errors(), &log);

    Ok(NccSummary {
        stopped,
        modules: scanned_modules,
        tasks: total,
        stats: shared.decompiler.stats(),
        index_file,
        errors_file,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn info_lists_modules_and_hotwebs() {
        let home = tempfile::tempdir().unwrap();
        fs::create_dir_all(home.path().join("modules/b")).unwrap();
        fs::create_dir_all(home.path().join("modules/a")).unwrap();
        fs::create_dir_all(home.path().join("hotwebs/nccloud")).unwrap();
        let info = info(home.path());
        assert_eq!(info.modules, vec!["a", "b"]);
        assert!(info.has_nccloud);
        assert!(!info.has_fbip);
    }

    #[test]
    fn extracts_ui_module_names_from_hotwebs_jars() {
        assert_eq!(extract_mod("uierp_nccloud").as_deref(), Some("erp"));
        assert_eq!(extract_mod("some_jar"), None);
        assert_eq!(extract_mod("ui_nccloud").as_deref(), Some(""));
    }

    #[test]
    fn scans_modules_hotwebs_and_external_tasks() {
        let home = tempfile::tempdir().unwrap();
        let module = home.path().join("modules/erm");
        fs::create_dir_all(module.join("lib")).unwrap();
        fs::write(module.join("lib/a.jar"), b"notajar").unwrap();
        fs::create_dir_all(module.join("classes/com/x")).unwrap();
        fs::write(module.join("classes/com/x/A.class"), b"x").unwrap();
        fs::create_dir_all(home.path().join("hotwebs/fbip/WEB-INF/classes/com/x")).unwrap();
        fs::write(home.path().join("hotwebs/fbip/WEB-INF/classes/com/x/B.class"), b"x").unwrap();
        fs::create_dir_all(home.path().join("hotwebs/fbip/WEB-INF/lib")).unwrap();
        fs::write(home.path().join("hotwebs/fbip/WEB-INF/lib/uierp_nccloud.jar"), b"x").unwrap();
        fs::create_dir_all(home.path().join("external/lib")).unwrap();
        fs::write(home.path().join("external/lib/ext.jar"), b"x").unwrap();

        let mut tasks = Vec::new();
        collect_module(&module, "erm", "out", &mut tasks);
        assert_eq!(tasks.len(), 2);
        assert!(tasks[0].out.ends_with("out/erm/src/public"));
        collect_hotwebs(home.path(), "out", true, true, "fbip", &mut tasks);
        assert!(tasks.iter().any(|t| t.desc == "hotwebs/fbip/classes"));
        assert!(tasks.iter().any(|t| t.module == "erp" && t.desc == "fbip/uierp_nccloud.jar"));
        collect_external(home.path(), "out", &mut tasks);
        assert!(tasks.iter().any(|t| t.module == "external" && t.typ == "public"));
    }

    #[test]
    fn run_with_no_tasks_writes_index_and_summary() {
        let home = tempfile::tempdir().unwrap();
        let out = tempfile::tempdir().unwrap();
        fs::create_dir_all(home.path().join("modules/empty")).unwrap();
        let config = NccConfig {
            home: home.path().to_string_lossy().into_owned(),
            output_dir: out.path().to_string_lossy().into_owned(),
            modules: vec!["empty".into()],
            hotwebs_classes: false,
            hotwebs_lib: false,
            external: false,
            webapp: "fbip".into(),
            overwrite: false,
            threads: 2,
        };
        let emit: Arc<dyn Fn(NccEvent) + Send + Sync> = Arc::new(|_| {});
        let summary = run(&config, emit, Arc::new(|| false)).unwrap();
        assert_eq!(summary.tasks, 0);
        assert_eq!(summary.modules, 1);
        assert!(!summary.stopped);
        assert!(Path::new(summary.index_file.as_deref().unwrap()).is_file());
    }
}
