use crate::state::AppState;
use ide_command::desktop_command;
use ide_core::IdeResult;
use ide_host::ops::fs;
use std::path::PathBuf;
use tauri::{State, Window};

/// Opens a project file with its default application (Office, PDF readers). The checks run here,
/// in the backend, instead of widening the webview's opener permissions: the window must be a
/// trusted local project and the file must lie inside it.
#[desktop_command(trust = always)]
#[tauri::command]
#[specta::specta]
pub async fn fs_open_with_system(window: Window, state: State<'_, AppState>, path: PathBuf) -> IdeResult<()> {
    if state.remote_dev.get(window.label()).is_some() {
        return Err(ide_core::IdeError::unavailable("files of a remote window open on their own machine"));
    }
    let target = fs::system_open_target(&state.host, window.label(), path)?;
    state
        .host
        .blocking(move || {
            tauri_plugin_opener::open_path(&target, None::<&str>)
                .map_err(|e| ide_core::IdeError::internal(format!("cannot open with the system application: {e}")))
        })
        .await
}

/// Opens a directory in the file manager, navigating into it. `revealItemInDir` only
/// *selects* a path inside its parent folder — on Windows revealing a directory opens
/// its parent — which is why the patch export's "open the patch folder" buttons navigate
/// instead. The path is an export result the user chose a home for, usually outside the
/// project, and a directory cannot execute anything, so unlike `fs_open_with_system`
/// there is no project-bounds check.
#[desktop_command(trust = always)]
#[tauri::command]
#[specta::specta]
pub async fn fs_open_directory(window: Window, state: State<'_, AppState>, path: PathBuf) -> IdeResult<()> {
    if state.remote_dev.get(window.label()).is_some() {
        return Err(ide_core::IdeError::unavailable("files of a remote window open on their own machine"));
    }
    state.host.require_trust(window.label())?;
    let real = dunce::canonicalize(&path)
        .map_err(|_| ide_core::IdeError::not_found(format!("{}: no such directory", path.display())))?;
    if !real.is_dir() {
        return Err(ide_core::IdeError::invalid(format!("{}: not a directory", path.display())));
    }
    state
        .host
        .blocking(move || {
            tauri_plugin_opener::open_path(&real, None::<&str>)
                .map_err(|e| ide_core::IdeError::internal(format!("cannot open the directory: {e}")))
        })
        .await
}

ide_command::desktop_domain!(fs_open_with_system, fs_open_directory);
