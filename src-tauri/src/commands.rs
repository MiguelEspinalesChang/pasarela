//! Tauri commands. Blocking work runs on a blocking thread, never on the UI thread.

use std::sync::atomic::Ordering;
use std::sync::Arc;

use serde_json::json;
use tauri::{AppHandle, Manager};

use crate::backend::{Adapter, DbiEvent, Device, Output};
use crate::files::FileEntry;
use crate::python::{self, EnvStatus};
use crate::{
    emit_dbi, emit_log, script_path, start_watcher, start_watcher_locked, stop_watcher, AppState,
    STOP_GRACE,
};

const LIST_LOCKED: &str = "The file list is locked while the server is running. Stop it first.";

async fn blocking<T, F>(task: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, String> + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(task)
        .await
        .map_err(|err| err.to_string())?
}

fn server_running(app: &AppHandle) -> bool {
    app.state::<AppState>().server.lock().unwrap().is_some()
}

fn file_snapshot(app: &AppHandle) -> Vec<FileEntry> {
    app.state::<AppState>()
        .files
        .lock()
        .unwrap()
        .entries()
        .to_vec()
}

#[tauri::command]
pub async fn check_environment(app: AppHandle) -> Result<EnvStatus, String> {
    blocking(move || {
        let script = script_path(&app)?;
        let status = match python::detect(&script) {
            Ok(env) => {
                let version = env.version.clone();
                *app.state::<AppState>().env.lock().unwrap() = Some(env);
                start_watcher(&app);
                EnvStatus {
                    ok: true,
                    python: Some(version),
                    message: None,
                    hint: None,
                    missing: Vec::new(),
                }
            }
            Err(diagnosis) => {
                *app.state::<AppState>().env.lock().unwrap() = None;
                emit_log(
                    &app,
                    format!(
                        "Missing requirements: {} ({})",
                        diagnosis.plan.missing.join(", "),
                        diagnosis.message
                    ),
                );
                EnvStatus {
                    ok: false,
                    python: None,
                    message: Some(diagnosis.message),
                    hint: Some(diagnosis.plan.hint),
                    missing: diagnosis.plan.missing,
                }
            }
        };
        Ok(status)
    })
    .await
}

/// Native picker that accepts files and folders in the same panel (multi-select).
#[tauri::command]
pub async fn pick_paths() -> Result<Vec<String>, String> {
    blocking(|| {
        let picked = rfd::FileDialog::new()
            .set_title("Add files or folders")
            .pick_files_or_folders()
            .unwrap_or_default();
        Ok(picked
            .into_iter()
            .map(|path| path.to_string_lossy().into_owned())
            .collect())
    })
    .await
}

#[tauri::command]
pub async fn add_paths(app: AppHandle, paths: Vec<String>) -> Result<Vec<FileEntry>, String> {
    blocking(move || {
        if server_running(&app) {
            return Err(LIST_LOCKED.into());
        }
        let warnings = app
            .state::<AppState>()
            .files
            .lock()
            .unwrap()
            .add_paths(&paths);
        for warning in warnings {
            emit_log(&app, warning);
        }
        Ok(file_snapshot(&app))
    })
    .await
}

#[tauri::command]
pub fn remove_file(app: AppHandle, name: String) -> Result<Vec<FileEntry>, String> {
    if server_running(&app) {
        return Err(LIST_LOCKED.into());
    }
    app.state::<AppState>().files.lock().unwrap().remove(&name);
    Ok(file_snapshot(&app))
}

#[tauri::command]
pub fn clear_files(app: AppHandle) -> Result<Vec<FileEntry>, String> {
    if server_running(&app) {
        return Err(LIST_LOCKED.into());
    }
    app.state::<AppState>().files.lock().unwrap().clear();
    Ok(file_snapshot(&app))
}

#[tauri::command]
pub fn list_files(app: AppHandle) -> Vec<FileEntry> {
    file_snapshot(&app)
}

#[tauri::command]
pub fn list_devices(app: AppHandle) -> Vec<Device> {
    app.state::<AppState>().devices.lock().unwrap().clone()
}

/// Starts the DBI server and returns its session id.
#[tauri::command]
pub async fn start_server(app: AppHandle) -> Result<u64, String> {
    blocking(move || {
        let state = app.state::<AppState>();
        let _lifecycle = state.lifecycle.lock().unwrap_or_else(|e| e.into_inner());
        if state.shutting_down.load(Ordering::SeqCst) {
            return Err("Pasarela is quitting.".into());
        }
        if server_running(&app) {
            return Err("The server is already running.".into());
        }
        let files = file_snapshot(&app);
        if files.is_empty() {
            return Err("Add at least one file first.".into());
        }
        let env = state
            .env
            .lock()
            .unwrap()
            .clone()
            .ok_or("Python with pyusb is not available. Check the environment first.")?;
        let script = script_path(&app)?;

        // The watcher and the server must never compete for the device.
        if !stop_watcher(&app) {
            return Err("The device monitor did not stop, so the USB device may still be in use. Try again.".into());
        }

        let session = state.session.fetch_add(1, Ordering::SeqCst) + 1;
        let on_output = {
            let app = app.clone();
            move |output: Output| match output {
                Output::Event(event) => emit_dbi(&app, session, event),
                Output::Stderr(line) => emit_dbi(&app, session, DbiEvent::Log { message: format!("adapter: {line}") }),
            }
        };
        let on_exit = {
            let app = app.clone();
            move |code: Option<i32>, expected: bool| {
                {
                    let state = app.state::<AppState>();
                    let mut server = state.server.lock().unwrap();
                    if matches!(server.as_ref(), Some((id, _)) if *id == session) {
                        server.take();
                    }
                }
                emit_dbi(&app, session, DbiEvent::Stopped { code, expected });
                start_watcher(&app);
            }
        };

        let adapter = Adapter::spawn(&env.python, &script, &[], on_output, on_exit).map_err(|err| {
            start_watcher_locked(&app);
            format!("Could not start the adapter: {err}")
        })?;
        let adapter = Arc::new(adapter);
        *state.server.lock().unwrap() = Some((session, adapter.clone()));
        // If the adapter died before the slot was filled, on_exit could not clear it.
        if adapter.has_exited() {
            let mut server = state.server.lock().unwrap();
            if matches!(server.as_ref(), Some((id, _)) if *id == session) {
                server.take();
            }
        }

        let payload = json!({
            "cmd": "set_files",
            "files": crate::files::adapter_list(&files),
        });
        if let Err(err) = adapter.send(&payload.to_string()) {
            let _ = adapter.stop(STOP_GRACE);
            return Err(format!("Could not send the file list: {err}"));
        }
        Ok(session)
    })
    .await
}

#[tauri::command]
pub async fn stop_server(app: AppHandle) -> Result<(), String> {
    blocking(move || {
        let state = app.state::<AppState>();
        let _lifecycle = state.lifecycle.lock().unwrap_or_else(|e| e.into_inner());
        // Keep the slot until the process is confirmed gone, so a new server can never
        // start next to one that still holds the device.
        let server = state.server.lock().unwrap().clone();
        let Some((session, adapter)) = server else {
            return Ok(());
        };
        if !adapter.stop(STOP_GRACE) {
            return Err("The server did not stop. Unplug the console and try again.".into());
        }
        let mut slot = state.server.lock().unwrap();
        if matches!(slot.as_ref(), Some((id, _)) if *id == session) {
            slot.take();
        }
        Ok(())
    })
    .await
}

/// Opens one of the fixed project links (see `links.rs`) in the default browser.
#[tauri::command]
pub fn open_link(target: String) -> Result<(), String> {
    let url = crate::links::link_url(&target).ok_or_else(|| format!("unknown link: {target}"))?;
    std::process::Command::new("open")
        .arg(url)
        .spawn()
        .map(|_| ())
        .map_err(|err| format!("could not open the browser: {err}"))
}

/// Shows the log file in Finder.
#[tauri::command]
pub fn reveal_log_file(app: AppHandle) -> Result<(), String> {
    let log = app.state::<AppState>().log.lock().unwrap().clone();
    let path = log
        .map(|log| log.path().to_path_buf())
        .ok_or("the log file is not available")?;
    std::process::Command::new("open")
        .arg("-R")
        .arg(path)
        .spawn()
        .map(|_| ())
        .map_err(|err| format!("could not open Finder: {err}"))
}
