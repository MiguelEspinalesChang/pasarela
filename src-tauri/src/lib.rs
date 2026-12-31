mod applog;
mod backend;
mod commands;
mod files;
mod links;
mod mtp;
mod mtp_files;
mod python;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::Serialize;
use tauri::path::BaseDirectory;
use tauri::{AppHandle, Emitter, Manager, RunEvent};

use applog::LogFile;
use backend::{Adapter, DbiEvent, Device, Output};
use files::FileList;
use python::PythonEnv;

pub const STOP_GRACE: Duration = Duration::from_secs(1);

#[derive(Default)]
pub struct AppState {
    files: Mutex<FileList>,
    /// Running server adapter and its session id.
    server: Mutex<Option<(u64, Arc<Adapter>)>>,
    /// Running device watcher and its generation id.
    watcher: Mutex<Option<(u64, Arc<Adapter>)>>,
    watcher_gen: AtomicU64,
    devices: Mutex<Vec<Device>>,
    session: AtomicU64,
    env: Mutex<Option<PythonEnv>>,
    script: Mutex<Option<PathBuf>>,
    /// Persistent log file; `None` if the log directory could not be opened.
    log: Mutex<Option<Arc<LogFile>>>,
    /// Serializes starting/stopping the server and the watcher, so two processes never
    /// compete for the USB device and no adapter escapes its slot.
    lifecycle: Mutex<()>,
    /// Set when the app is quitting: nothing may be started after that.
    shutting_down: AtomicBool,
}

/// Payload of the `dbi-event` UI event.
#[derive(Clone, Serialize)]
struct Envelope {
    session: u64,
    payload: DbiEvent,
}

fn emit_dbi(app: &AppHandle, session: u64, payload: DbiEvent) {
    write_log_file(app, &payload);
    let _ = app.emit("dbi-event", Envelope { session, payload });
}

/// Mirrors meaningful events to the log file (never per-chunk progress).
fn write_log_file(app: &AppHandle, event: &DbiEvent) {
    let Some(line) = applog::describe(event) else {
        return;
    };
    let log = app.state::<AppState>().log.lock().unwrap().clone();
    if let Some(log) = log {
        log.write(&line);
    }
}

fn emit_log(app: &AppHandle, message: impl Into<String>) {
    let state = app.state::<AppState>();
    let session = state.session.load(Ordering::SeqCst);
    emit_dbi(
        app,
        session,
        DbiEvent::Log {
            message: message.into(),
        },
    );
}

fn script_path(app: &AppHandle) -> Result<PathBuf, String> {
    app.state::<AppState>()
        .script
        .lock()
        .unwrap()
        .clone()
        .ok_or_else(|| "adapter script not found in app resources".to_string())
}

/// Takes the lifecycle lock, then starts the watcher (see [`start_watcher_locked`]).
pub(crate) fn start_watcher(app: &AppHandle) {
    let state = app.state::<AppState>();
    let _lifecycle = state.lifecycle.lock().unwrap_or_else(|e| e.into_inner());
    start_watcher_locked(app);
}

/// Starts the device watcher unless it or the server is already running or the app is quitting.
/// The caller must hold `AppState::lifecycle`.
pub(crate) fn start_watcher_locked(app: &AppHandle) {
    let state = app.state::<AppState>();
    if state.shutting_down.load(Ordering::SeqCst) || state.server.lock().unwrap().is_some() {
        return;
    }
    let mut watcher = state.watcher.lock().unwrap();
    if watcher.is_some() {
        return;
    }
    let (Some(env), Ok(script)) = (state.env.lock().unwrap().clone(), script_path(app)) else {
        return;
    };

    let on_output = {
        let app = app.clone();
        move |output: Output| match output {
            Output::Event(DbiEvent::Devices { items }) => {
                *app.state::<AppState>().devices.lock().unwrap() = items.clone();
                let _ = app.emit("devices-event", serde_json::json!({ "items": items }));
            }
            Output::Event(DbiEvent::Fatal { message } | DbiEvent::Error { message }) => {
                emit_log(&app, format!("Device watcher: {message}"))
            }
            Output::Event(_) => {}
            Output::Stderr(line) => emit_log(&app, format!("watcher: {line}")),
        }
    };
    let generation = state.watcher_gen.fetch_add(1, Ordering::SeqCst) + 1;
    let on_exit = {
        let app = app.clone();
        move |code: Option<i32>, expected: bool| {
            let state = app.state::<AppState>();
            {
                let mut watcher = state.watcher.lock().unwrap();
                if matches!(watcher.as_ref(), Some((id, _)) if *id == generation) {
                    watcher.take();
                }
            }
            state.devices.lock().unwrap().clear();
            let _ = app.emit("devices-event", serde_json::json!({ "items": [] }));
            if !expected {
                emit_log(
                    &app,
                    format!("Device watcher stopped unexpectedly (code {code:?})"),
                );
            }
        }
    };

    match Adapter::spawn(&env.python, &script, &["--watch"], on_output, on_exit) {
        Ok(adapter) => *watcher = Some((generation, Arc::new(adapter))),
        Err(err) => {
            drop(watcher);
            emit_log(app, format!("Could not start device watcher: {err}"));
        }
    }
}

/// Stops the watcher and waits for it, so the server can own the USB device.
/// Stops the watcher. Returns false if its process is still alive (it may hold the device).
pub(crate) fn stop_watcher(app: &AppHandle) -> bool {
    let watcher = app.state::<AppState>().watcher.lock().unwrap().take();
    match watcher {
        Some((_, watcher)) => watcher.stop(STOP_GRACE),
        None => true,
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .manage(AppState::default())
        .manage(mtp::MtpState::default())
        .setup(|app| {
            let script = app
                .path()
                .resolve("resources/dbi_server.py", BaseDirectory::Resource)?;
            *app.state::<AppState>().script.lock().unwrap() = Some(script);

            // ~/Library/Logs/<identifier>/pasarela.log, in every build. A failure only
            // disables the file; the app keeps working with the in-window log.
            if let Ok(dir) = app.path().app_log_dir() {
                if let Ok(log) = LogFile::open(&dir, applog::MAX_LOG_BYTES) {
                    log.write(&format!("Pasarela {} started", app.package_info().version));
                    *app.state::<AppState>().log.lock().unwrap() = Some(Arc::new(log));
                }
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::check_environment,
            commands::pick_paths,
            commands::add_paths,
            commands::remove_file,
            commands::clear_files,
            commands::list_files,
            commands::list_devices,
            commands::start_server,
            commands::stop_server,
            commands::open_link,
            commands::reveal_log_file,
            mtp::mtp_connect,
            mtp::mtp_list,
            mtp::mtp_disconnect,
            mtp::mtp_upload,
            mtp::mtp_download,
            mtp::mtp_delete,
            mtp::mtp_move,
            mtp::mtp_rename,
            mtp::mtp_search,
            mtp::mtp_cancel,
            mtp::mtp_pick_upload,
            mtp::mtp_pick_folder,
        ])
        .build(tauri::generate_context!())
        .expect("error while building Pasarela")
        .run(|app, event| {
            if matches!(event, RunEvent::ExitRequested { .. } | RunEvent::Exit) {
                let state = app.state::<AppState>();
                // First: a server exiting below must not start a new watcher.
                state.shutting_down.store(true, Ordering::SeqCst);
                let server = state.server.lock().unwrap().take();
                let watcher = state.watcher.lock().unwrap().take();
                for (_, adapter) in server.into_iter().chain(watcher) {
                    adapter.kill();
                }
                // End the console's MTP session; bounded, so quitting never hangs.
                tauri::async_runtime::block_on(mtp::shutdown(&app.state::<mtp::MtpState>()));
            }
        });
}
