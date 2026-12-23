//! Yonyou FBIP 8.2 / iDOC patch export (`ide-patch`): the dialog's file plan and the export.

use super::{Channel, blocking};
use crate::Host;
use ide_command::command;
use ide_core::{IdeError, IdeResult, IpcPath, RequestId};
use ide_patch::auth::AuthResult;
use ide_patch::decompile::{DecompileMode, DecompileResult};
use ide_patch::frontend::{FrontendExport, FrontendExportRequest, FrontendInfo};
use ide_patch::lang::{LangIndexSummary, LangMatch, LangRead, LangSaveResult, LangSearchType, LangSource};
use ide_patch::name::{self, Stamp};
use ide_patch::ncc::{NccConfig, NccEvent, NccInfo, NccSummary};
use ide_patch::patch_list::PatchListAddResult;
use ide_patch::smart_paste::SmartPasteOutcome;
use ide_patch::{PatchExportRequest, PatchExportResult, PatchKind, PatchPlan, PatchRow, SearchMode};
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn local(paths: Vec<IpcPath>) -> Vec<PathBuf> {
    paths.into_iter().map(|p| p.to_path_buf()).collect()
}

fn selected(paths: &[String]) -> Vec<PathBuf> {
    paths.iter().map(PathBuf::from).collect()
}

/// The dialog's file table for the selection: module / service mapping and class status.
#[command(trust = trusted)]
pub async fn patch_plan(host: &Host, window: &str, kind: PatchKind, paths: Vec<IpcPath>) -> IdeResult<PatchPlan> {
    let project = host.project(window)?;
    let root = project.root.clone();
    let paths = local(paths);
    blocking(move || {
        Ok(match kind {
            PatchKind::Idoc => ide_patch::idoc::plan(&paths),
            PatchKind::Fbip => ide_patch::fbip::plan(&paths),
            PatchKind::Sources => ide_patch::sources::plan(&root, &paths),
        })
    })
    .await
}

/// Files under `root` (or the project) matching `keyword`, mapped for the dialog's table.
#[command(trust = trusted)]
pub async fn patch_search(
    host: &Host,
    window: &str,
    kind: PatchKind,
    root: String,
    keyword: String,
    mode: SearchMode,
) -> IdeResult<Vec<PatchRow>> {
    let project = host.project(window)?;
    let project_root = project.root.clone();
    blocking(move || {
        let search_root = if root.trim().is_empty() { project_root.clone() } else { PathBuf::from(root.trim()) };
        if !search_root.is_dir() {
            return Err(IdeError::invalid("Choose an existing search directory"));
        }
        Ok(ide_patch::search::search(kind, &project_root, &search_root, &keyword, mode))
    })
    .await
}

/// Writes the patch zip (or tool-type package) to the requested directory.
#[command(trust = trusted)]
pub async fn patch_export(host: &Host, window: &str, request: PatchExportRequest) -> IdeResult<PatchExportResult> {
    let project = host.project(window)?;
    let root = project.root.clone();
    blocking(move || export(&root, request)).await
}

fn export(project_root: &Path, request: PatchExportRequest) -> IdeResult<PatchExportResult> {
    if request.export_dir.trim().is_empty() {
        return Err(IdeError::invalid("Choose an export directory"));
    }
    let export_dir = PathBuf::from(request.export_dir.trim());
    std::fs::create_dir_all(&export_dir)?;
    let stamp = Stamp::now();
    let files = selected(&request.paths);
    match request.kind {
        PatchKind::Idoc => export_idoc(&export_dir, &request, stamp, files),
        PatchKind::Fbip => export_fbip(&export_dir, &request, stamp, files),
        PatchKind::Sources => export_sources(project_root, &export_dir, &request, stamp, files),
    }
}

fn export_idoc(
    export_dir: &Path,
    request: &PatchExportRequest,
    stamp: Stamp,
    files: Vec<PathBuf>,
) -> IdeResult<PatchExportResult> {
    let patch_name = name::idoc(stamp, &request.name);
    let out = ide_patch::idoc::export(&files, request.format, request.include_sources, &request.lib_services);
    if out.files.is_empty() && out.empty_dirs.is_empty() {
        return Err(IdeError::invalid("No files to export: build the project first"));
    }
    let mut package_dir = None;
    let zip_path = if let Some(meta) = &request.tool_package {
        let written = ide_patch::tool_package::write(ide_patch::tool_package::Package {
            export_dir,
            name: &patch_name,
            files: &out.files,
            empty_dirs: &out.empty_dirs,
            meta,
            patch_name: &patch_name,
            keyword: &request.name.jira,
            stamp,
        })?;
        package_dir = Some(written.package_dir.to_string_lossy().into_owned());
        written.zip_file
    } else {
        let zip = export_dir.join(format!("{patch_name}.zip"));
        ide_patch::archive::write_zip(&zip, &out.files, &out.empty_dirs)?;
        zip
    };
    let frontend_folder = if request.create_frontend_folder {
        let folder = export_dir.join(name::idoc_frontend_folder(stamp, &request.name));
        std::fs::create_dir_all(&folder)?;
        Some(folder.to_string_lossy().into_owned())
    } else {
        None
    };
    Ok(PatchExportResult {
        zip_path: zip_path.to_string_lossy().into_owned(),
        file_count: out.files.iter().filter(|f| f.source.is_file()).count() + out.empty_dirs.len(),
        missing_class_count: out.missing_class_count,
        package_dir,
        frontend_folder,
        patch_name,
    })
}

fn export_fbip(
    export_dir: &Path,
    request: &PatchExportRequest,
    stamp: Stamp,
    files: Vec<PathBuf>,
) -> IdeResult<PatchExportResult> {
    let patch_name = name::fbip(stamp, &request.name);
    let out = ide_patch::fbip::export(&files, request.include_sources);
    if out.files.is_empty() {
        return Err(IdeError::invalid("No files to export: build the project first"));
    }
    let zip = export_dir.join(format!("{patch_name}.zip"));
    ide_patch::archive::write_zip(&zip, &out.files, &[])?;
    Ok(PatchExportResult {
        zip_path: zip.to_string_lossy().into_owned(),
        file_count: out.files.iter().filter(|f| f.source.is_file()).count(),
        missing_class_count: out.missing_class_count,
        package_dir: None,
        frontend_folder: None,
        patch_name,
    })
}

fn export_sources(
    project_root: &Path,
    export_dir: &Path,
    request: &PatchExportRequest,
    stamp: Stamp,
    files: Vec<PathBuf>,
) -> IdeResult<PatchExportResult> {
    let zip_name =
        if request.zip_name.trim().is_empty() { name::sources(stamp) } else { request.zip_name.trim().to_owned() };
    let out = ide_patch::sources::export(project_root, &files);
    if out.is_empty() {
        return Err(IdeError::invalid("Choose at least one file"));
    }
    let zip = export_dir.join(format!("{zip_name}.zip"));
    ide_patch::archive::write_zip(&zip, &out, &[])?;
    Ok(PatchExportResult {
        zip_path: zip.to_string_lossy().into_owned(),
        file_count: out.len(),
        missing_class_count: 0,
        package_dir: None,
        frontend_folder: None,
        patch_name: zip_name,
    })
}

/// Front-end project details for the front-end patch dialog: build scripts, package.json, node_modules.
#[command(trust = outside_restricted)]
pub async fn patch_frontend_info(root: String) -> IdeResult<FrontendInfo> {
    blocking(move || Ok(ide_patch::frontend::info(Path::new(root.trim())))).await
}

/// Runs the front-end build (npm install when needed) and zips `build/` as the front-end
/// patch; command output streams on `on_event`; cancellable with `cancel_request(request)`.
#[command(trust = outside_restricted)]
pub async fn patch_frontend_export(
    host: &Host,
    request: RequestId,
    config: FrontendExportRequest,
    on_event: Channel<String>,
) -> IdeResult<FrontendExport> {
    let cancel = host.begin_request(request);
    let patch_name = name::idoc_frontend_folder(Stamp::now(), &config.name);
    let events = on_event.clone();
    let result = blocking(move || {
        let emit = move |line: String| {
            let _ = events.send(line);
        };
        let is_cancelled = move || cancel.is_cancelled();
        ide_patch::frontend::run_export(&config, &patch_name, &emit, &is_cancelled).map_err(IdeError::invalid)
    })
    .await;
    host.end_request(request);
    result
}

/// Smart paste: writes clipboard Java source under `dir/<package>/<Class>.java`.
#[command(trust = outside_restricted)]
pub async fn patch_smart_paste(dir: String, text: String, overwrite: bool) -> IdeResult<SmartPasteOutcome> {
    blocking(move || ide_patch::smart_paste::paste(Path::new(dir.trim()), &text, overwrite).map_err(IdeError::invalid))
        .await
}

/// Adds files (folders expanded recursively) to the persistent patch list.
#[command(trust = outside_restricted)]
pub async fn patch_list_add(paths: Vec<IpcPath>) -> IdeResult<PatchListAddResult> {
    let paths = local(paths);
    blocking(move || ide_patch::patch_list::add(&paths).map_err(|e| IdeError::internal(e.to_string()))).await
}

/// The persistent patch list entries whose file still exists.
#[command(trust = outside_restricted)]
pub async fn patch_list_load() -> IdeResult<Vec<String>> {
    blocking(|| Ok(ide_patch::patch_list::load())).await
}

/// Empties the persistent patch list; returns how many existing entries it held.
#[command(trust = outside_restricted)]
pub async fn patch_list_clear() -> IdeResult<usize> {
    blocking(|| ide_patch::patch_list::clear().map_err(|e| IdeError::internal(e.to_string()))).await
}

/// The `WEB-INF` directories under an NCC Home (for the auth file dialog's scan hint).
#[command(trust = outside_restricted)]
pub async fn patch_auth_scan_dirs(home: String) -> IdeResult<Vec<String>> {
    blocking(move || {
        Ok(ide_patch::auth::find_web_inf_dirs(Path::new(home.trim()))
            .into_iter()
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .collect())
    })
    .await
}

/// Aggregates the NCC `config/action` authorization files into `AllActions.xml` /
/// `AllActions_.xml`; progress lines stream on `on_event`.
#[command(trust = outside_restricted)]
pub async fn patch_auth_generate(
    host: &Host,
    request: RequestId,
    home: String,
    output_dir: String,
    on_event: Channel<String>,
) -> IdeResult<AuthResult> {
    let cancel = host.begin_request(request);
    let events = on_event.clone();
    let result = blocking(move || {
        let emit = move |line: String| {
            let _ = events.send(line);
        };
        let is_cancelled = move || cancel.is_cancelled();
        ide_patch::auth::generate(Path::new(home.trim()), Path::new(output_dir.trim()), &emit, &is_cancelled)
            .map_err(IdeError::invalid)
    })
    .await;
    host.end_request(request);
    result
}

/// Finds the NCC Home at or above `start` (the open project folder), if any.
#[command(trust = outside_restricted)]
pub async fn patch_lang_locate_home(start: Option<String>) -> IdeResult<Option<String>> {
    blocking(move || {
        let start = start.filter(|s| !s.trim().is_empty()).map(PathBuf::from);
        Ok(ide_patch::lang::locate_home(start.as_deref()).map(|p| p.to_string_lossy().replace('\\', "/")))
    })
    .await
}

/// Builds (and caches) the multi-language index of an NCC Home.
#[command(trust = outside_restricted)]
pub async fn patch_lang_index(
    host: &Host,
    request: RequestId,
    home: String,
    on_event: Channel<String>,
) -> IdeResult<LangIndexSummary> {
    let cancel = host.begin_request(request);
    let events = on_event.clone();
    let result = blocking(move || {
        let emit = move |line: String| {
            let _ = events.send(line);
        };
        let is_cancelled = move || cancel.is_cancelled();
        ide_patch::lang::build_index(Path::new(home.trim()), &emit, &is_cancelled).map_err(IdeError::invalid)
    })
    .await;
    host.end_request(request);
    result
}

/// Searches the multi-language index for `keyword` (case-sensitive).
#[command(trust = outside_restricted)]
pub async fn patch_lang_search(
    home: String,
    keyword: String,
    mode: LangSearchType,
    on_event: Channel<String>,
) -> IdeResult<Vec<LangMatch>> {
    let events = on_event.clone();
    blocking(move || {
        let emit = move |line: String| {
            let _ = events.send(line);
        };
        ide_patch::lang::search_index(Path::new(home.trim()), &keyword, mode, &emit).map_err(IdeError::invalid)
    })
    .await
}

/// Reads one multi-language resource for editing (detected encoding + BOM state).
#[command(trust = outside_restricted)]
pub async fn patch_lang_read(source: LangSource) -> IdeResult<LangRead> {
    blocking(move || ide_patch::lang::read_source(&source).map_err(IdeError::invalid)).await
}

/// Saves a multi-language resource (jar entries write a HOME patch; an existing target is
/// backed up first; the original encoding and BOM are kept).
#[command(trust = outside_restricted)]
pub async fn patch_lang_save(
    home: String,
    source: LangSource,
    content: String,
    target: Option<String>,
) -> IdeResult<LangSaveResult> {
    blocking(move || {
        ide_patch::lang::save_source(Path::new(home.trim()), &source, &content, target.as_deref())
            .map_err(IdeError::invalid)
    })
    .await
}

/// NCC modules and hotwebs applications of an NCC Home.
#[command(trust = outside_restricted)]
pub async fn patch_ncc_info(home: String) -> IdeResult<NccInfo> {
    blocking(move || Ok(ide_patch::ncc::info(Path::new(home.trim())))).await
}

/// Scans and decompiles the selected NCC modules / hotwebs / external folders; log and
/// progress stream on `on_event`; cancellable with `cancel_request(request)`.
#[command(trust = outside_restricted)]
pub async fn patch_ncc_decompile(
    host: &Host,
    request: RequestId,
    config: NccConfig,
    on_event: Channel<NccEvent>,
) -> IdeResult<NccSummary> {
    let cancel = host.begin_request(request);
    let events = on_event.clone();
    let emit: Arc<dyn Fn(NccEvent) + Send + Sync> = Arc::new(move |event| {
        let _ = events.send(event);
    });
    let is_cancelled: Arc<dyn Fn() -> bool + Send + Sync> = Arc::new(move || cancel.is_cancelled());
    let result = blocking(move || ide_patch::ncc::run(&config, emit, is_cancelled).map_err(IdeError::invalid)).await;
    host.end_request(request);
    result
}

/// Common decompiler: single jar, directory scan, or Spring Boot project restoration;
/// log lines stream on `on_event`; cancellable with `cancel_request(request)`.
#[command(trust = outside_restricted)]
pub async fn patch_decompile_run(
    host: &Host,
    request: RequestId,
    mode: DecompileMode,
    input: String,
    output: String,
    on_event: Channel<String>,
) -> IdeResult<DecompileResult> {
    let cancel = host.begin_request(request);
    let events = on_event.clone();
    let result = blocking(move || {
        let emit = move |line: String| {
            let _ = events.send(line);
        };
        let is_cancelled = move || cancel.is_cancelled();
        ide_patch::decompile::run(mode, Path::new(input.trim()), Path::new(output.trim()), &emit, &is_cancelled)
            .map_err(IdeError::invalid)
    })
    .await;
    host.end_request(request);
    result
}

ide_command::domain!(
    patch:
    patch_plan,
    patch_export,
    patch_search,
    patch_frontend_info,
    patch_frontend_export,
    patch_smart_paste,
    patch_list_add,
    patch_list_load,
    patch_list_clear,
    patch_auth_scan_dirs,
    patch_auth_generate,
    patch_lang_locate_home,
    patch_lang_index,
    patch_lang_search,
    patch_lang_read,
    patch_lang_save,
    patch_ncc_info,
    patch_ncc_decompile,
    patch_decompile_run
);
