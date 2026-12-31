//! Wired MTP explorer for DBI's "Start MTP connection" mode, built on `mtp-rs`.
//!
//! Independent from the DBIbackend adapter: its own state and its own commands, so the
//! Install flow never depends on it. Storage and object handles are `u64`, so they travel
//! to the UI as strings (JS numbers lose precision above 2^53).
//!
//! Every device operation is bounded: listings stop at [`MAX_ENTRIES`] and after
//! [`LIST_TIMEOUT`], and can be cancelled without waiting for the device lock.
//!
//! Known limit (upstream, `mtp-rs` 0.43): a single data container is buffered up to the
//! length the device declares, so a malicious USB device could make one response huge.

use std::path::PathBuf;
use std::sync::Mutex as SyncMutex;
use std::time::Duration;

use mtp_rs::{CancelToken, Error, ListingItem, MtpDevice, ObjectHandle, Storage, StorageId};
use serde::Serialize;
use tauri::async_runtime::Mutex;
use tauri::{AppHandle, State};

use crate::emit_log;
use crate::mtp_files::{self, Conflict, Found, Progress, Summary};

/// USB vendor ID of the console. Other MTP devices (phones, cameras) are ignored.
pub const CONSOLE_VID: u16 = 0x057E;
/// Most entries shown for one folder; keeps the UI responsive on huge folders.
pub const MAX_ENTRIES: usize = 2000;
/// A folder listing that takes longer than this is cancelled.
pub const LIST_TIMEOUT: Duration = Duration::from_secs(30);
/// Best-effort `CloseSession` never blocks longer than this.
pub const CLOSE_TIMEOUT: Duration = Duration::from_secs(2);

pub const NO_DEVICE: &str =
    "No console in MTP mode found. On the console open DBI, choose Start MTP connection, then connect the USB-C cable.";
pub const EXCLUSIVE_ACCESS: &str =
    "Another app is using the console. Quit Image Capture, Photos and Android File Transfer, then run `killall ptpcamerad` in Terminal and press Connect again.";
pub const DISCONNECTED: &str = "The console was disconnected. Press Connect to try again.";
pub const NOT_CONNECTED: &str = "Not connected. Press Connect first.";
pub const CANCELLED: &str =
    "The folder took too long to load or was cancelled. Press Refresh to try again.";

#[derive(Default)]
pub struct MtpState {
    device: Mutex<Option<MtpDevice>>,
    /// Cancels the running listing. Kept outside `device` so Disconnect never waits for it.
    cancel: SyncMutex<Option<CancelToken>>,
}

impl MtpState {
    fn cancel_running(&self) {
        if let Some(token) = self.cancel.lock().unwrap().take() {
            token.cancel();
        }
    }
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct StorageEntry {
    pub id: String,
    pub name: String,
    pub free: u64,
    pub total: u64,
    /// The storage accepts uploads, deletes and renames.
    pub writable: bool,
}

/// What the device says it supports. A strong hint, not a guarantee (see mtp-rs docs).
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Abilities {
    pub upload: bool,
    pub delete: bool,
    pub rename: bool,
    #[serde(rename = "move")]
    pub move_: bool,
    pub copy: bool,
    pub create_folder: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Connection {
    pub model: String,
    pub storages: Vec<StorageEntry>,
    pub capabilities: Abilities,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Entry {
    pub handle: String,
    pub name: String,
    pub folder: bool,
    pub size: u64,
}

/// One folder's content, plus what could not be shown.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Listing {
    pub entries: Vec<Entry>,
    /// Objects the device listed but whose details could not be read.
    pub skipped: usize,
    /// True when the folder has more than the entries returned.
    pub truncated: bool,
}

/// Device model and its storages (SD card, NAND, installed games, ...).
pub async fn describe(device: &MtpDevice) -> Result<Connection, Error> {
    let info = device.device_info();
    let model = format!("{} {}", info.manufacturer, info.model)
        .trim()
        .to_string();
    let storages = device
        .storages()
        .await?
        .iter()
        .map(|storage| {
            let info = storage.info();
            StorageEntry {
                id: storage.id().0.to_string(),
                name: info.description.clone(),
                free: info.free_space,
                total: info.total_capacity,
                writable: info.is_writable,
            }
        })
        .collect();
    let caps = device.capabilities();
    let capabilities = Abilities {
        upload: caps.can_upload,
        delete: caps.can_delete,
        rename: caps.can_rename,
        move_: caps.can_move,
        copy: caps.can_copy,
        create_folder: caps.can_create_folder,
    };
    Ok(Connection {
        model,
        storages,
        capabilities,
    })
}

/// One log line with what the console allows, for diagnosing write problems.
pub fn capabilities_summary(connection: &Connection) -> String {
    let yes = |b: bool| if b { "yes" } else { "no" };
    let c = &connection.capabilities;
    let names = |writable: bool| {
        let list: Vec<&str> = connection
            .storages
            .iter()
            .filter(|s| s.writable == writable)
            .map(|s| s.name.as_str())
            .collect();
        if list.is_empty() {
            "none".to_string()
        } else {
            list.join(", ")
        }
    };
    format!(
        "upload={} delete={} rename={} move={} copy={} create_folder={}; writable: {}; read-only: {}",
        yes(c.upload),
        yes(c.delete),
        yes(c.rename),
        yes(c.move_),
        yes(c.copy),
        yes(c.create_folder),
        names(true),
        names(false),
    )
}

/// Lists one folder (`None` = storage root), folders first, then by name. Stops after
/// `limit` entries and whenever `cancel` fires.
pub async fn list(
    device: &MtpDevice,
    storage: StorageId,
    parent: Option<ObjectHandle>,
    cancel: &CancelToken,
    limit: usize,
) -> Result<Listing, Error> {
    let storage = device.storage(storage).await?;
    let mut stream = storage
        .list_objects_stream_with_cancel(parent, Some(cancel))
        .await?;
    let mut entries = Vec::new();
    let mut skipped = 0;
    let mut truncated = false;
    while let Some(item) = stream.next().await {
        match item? {
            ListingItem::Object(object) => {
                if entries.len() == limit {
                    truncated = true;
                    break;
                }
                entries.push(Entry {
                    handle: object.handle.0.to_string(),
                    folder: object.is_folder(),
                    size: if object.is_folder() { 0 } else { object.size },
                    name: object.filename,
                });
            }
            ListingItem::Skipped(_) => skipped += 1,
        }
    }
    sort_entries(&mut entries);
    Ok(Listing {
        entries,
        skipped,
        truncated,
    })
}

pub fn sort_entries(entries: &mut [Entry]) {
    entries.sort_by(|a, b| {
        b.folder
            .cmp(&a.folder)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
}

pub fn parse_id(value: &str) -> Result<u64, String> {
    value
        .parse::<u64>()
        .map_err(|_| format!("invalid MTP id: {value:?}"))
}

/// A message the user can act on.
pub fn user_message(err: &Error) -> String {
    if err.is_exclusive_access() {
        return EXCLUSIVE_ACCESS.to_string();
    }
    if err.is_disconnected() {
        return DISCONNECTED.to_string();
    }
    match err {
        Error::NoDevice => NO_DEVICE.to_string(),
        Error::Cancelled => CANCELLED.to_string(),
        other => format!("MTP error: {other}"),
    }
}

/// Sends a bounded, best-effort `CloseSession` (dropping an `MtpDevice` does not).
async fn close_quietly(device: MtpDevice) {
    let _ = tokio::time::timeout(CLOSE_TIMEOUT, device.close()).await;
}

/// Cancels any listing and closes the device. Used when the app quits.
pub async fn shutdown(state: &MtpState) {
    state.cancel_running();
    let device = match tokio::time::timeout(CLOSE_TIMEOUT, state.device.lock()).await {
        Ok(mut slot) => slot.take(),
        Err(_) => None,
    };
    if let Some(device) = device {
        close_quietly(device).await;
    }
}

async fn open_console() -> Result<MtpDevice, Error> {
    let console = MtpDevice::list_devices()?
        .into_iter()
        .find(|device| device.vendor_id == CONSOLE_VID)
        .ok_or(Error::NoDevice)?;
    MtpDevice::open_by_location(console.location_id).await
}

#[tauri::command]
pub async fn mtp_connect(app: AppHandle, state: State<'_, MtpState>) -> Result<Connection, String> {
    state.cancel_running();
    let mut slot = state.device.lock().await;
    if let Some(previous) = slot.take() {
        close_quietly(previous).await;
    }
    let result = match open_console().await {
        Ok(device) => match describe(&device).await {
            Ok(connection) => Ok((device, connection)),
            Err(err) => {
                // Opened but unusable: still end the session on the console.
                close_quietly(device).await;
                Err(err)
            }
        },
        Err(err) => Err(err),
    };
    match result {
        Ok((device, connection)) => {
            emit_log(
                &app,
                format!(
                    "MTP: connected to {} ({} storages)",
                    connection.model,
                    connection.storages.len()
                ),
            );
            emit_log(&app, format!("MTP: {}", capabilities_summary(&connection)));
            *slot = Some(device);
            Ok(connection)
        }
        Err(err) => {
            emit_log(&app, format!("MTP: connect failed: {err}"));
            Err(user_message(&err))
        }
    }
}

#[tauri::command]
pub async fn mtp_list(
    app: AppHandle,
    state: State<'_, MtpState>,
    storage: String,
    parent: Option<String>,
) -> Result<Listing, String> {
    let storage = StorageId(parse_id(&storage)?);
    let parent = parent
        .as_deref()
        .map(parse_id)
        .transpose()?
        .map(ObjectHandle);

    let cancel = CancelToken::new();
    if let Some(previous) = state.cancel.lock().unwrap().replace(cancel.clone()) {
        previous.cancel();
    }
    let timer = {
        let cancel = cancel.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(LIST_TIMEOUT).await;
            cancel.cancel();
        })
    };

    let mut slot = state.device.lock().await;
    let result = match slot.as_ref() {
        Some(device) => list(device, storage, parent, &cancel, MAX_ENTRIES).await,
        None => {
            timer.abort();
            return Err(NOT_CONNECTED.to_string());
        }
    };
    timer.abort();
    match result {
        Ok(listing) => {
            if listing.skipped > 0 || listing.truncated {
                emit_log(
                    &app,
                    format!(
                        "MTP: partial listing ({} unreadable, truncated: {})",
                        listing.skipped, listing.truncated
                    ),
                );
            }
            Ok(listing)
        }
        Err(err) => {
            emit_log(&app, format!("MTP: listing failed: {err}"));
            if err.is_disconnected() {
                slot.take();
            }
            Err(user_message(&err))
        }
    }
}

#[tauri::command]
pub async fn mtp_disconnect(app: AppHandle, state: State<'_, MtpState>) -> Result<(), String> {
    // Cancel first, so a slow listing releases the device lock quickly.
    state.cancel_running();
    if let Some(device) = state.device.lock().await.take() {
        close_quietly(device).await;
        emit_log(&app, "MTP: disconnected");
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// File management (Phase 2)
// ---------------------------------------------------------------------------

pub const READ_ONLY: &str = "This storage is read-only on the console.";

/// Starts a cancellable operation, cancelling any previous one.
fn begin(state: &MtpState) -> CancelToken {
    let cancel = CancelToken::new();
    if let Some(previous) = state.cancel.lock().unwrap().replace(cancel.clone()) {
        previous.cancel();
    }
    cancel
}

/// Emits `mtp-progress` at most every 100 ms, plus the final report.
fn progress_emitter(app: &AppHandle) -> impl Fn(Progress) + Send + Sync {
    use std::time::Instant;
    use tauri::Emitter;
    let app = app.clone();
    let last = SyncMutex::new(Instant::now() - Duration::from_secs(1));
    move |progress: Progress| {
        let mut last = last.lock().unwrap();
        if progress.name.is_empty() || last.elapsed() >= Duration::from_millis(100) {
            *last = Instant::now();
            let _ = app.emit("mtp-progress", &progress);
        }
    }
}

fn handles(values: &[String]) -> Result<Vec<ObjectHandle>, String> {
    values
        .iter()
        .map(|v| parse_id(v).map(ObjectHandle))
        .collect()
}

fn parent_handle(parent: Option<String>) -> Result<Option<ObjectHandle>, String> {
    Ok(parent
        .as_deref()
        .map(parse_id)
        .transpose()?
        .map(ObjectHandle))
}

async fn storage_of(device: &MtpDevice, id: &str, write: bool) -> Result<Storage, String> {
    let storage = device
        .storage(StorageId(parse_id(id)?))
        .await
        .map_err(|err| user_message(&err))?;
    if write && !storage.info().is_writable {
        return Err(READ_ONLY.to_string());
    }
    Ok(storage)
}

fn finish(
    app: &AppHandle,
    what: &str,
    result: Result<Summary, Error>,
    slot: &mut Option<MtpDevice>,
) -> Result<Summary, String> {
    match result {
        Ok(summary) => {
            emit_log(
                app,
                format!(
                    "MTP: {what}: {} done, {} skipped",
                    summary.done,
                    summary.skipped.len()
                ),
            );
            for line in &summary.skipped {
                emit_log(app, format!("MTP:   skipped {line}"));
            }
            Ok(summary)
        }
        Err(err) => {
            emit_log(app, format!("MTP: {what} failed: {err}"));
            if err.is_disconnected() {
                slot.take();
            }
            Err(user_message(&err))
        }
    }
}

/// Copies Mac files or folders into a console folder.
#[tauri::command]
pub async fn mtp_upload(
    app: AppHandle,
    state: State<'_, MtpState>,
    storage: String,
    parent: Option<String>,
    paths: Vec<String>,
    conflict: Option<Conflict>,
) -> Result<Summary, String> {
    let parent = parent_handle(parent)?;
    let paths: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    if paths.iter().any(|p| !p.is_absolute()) {
        return Err("Only absolute paths can be copied.".into());
    }
    let cancel = begin(&state);
    let mut slot = state.device.lock().await;
    let device = slot.as_ref().ok_or_else(|| NOT_CONNECTED.to_string())?;
    let storage = storage_of(device, &storage, true).await?;
    let result = mtp_files::upload(
        &storage,
        parent,
        &paths,
        conflict.unwrap_or_default(),
        &cancel,
        &progress_emitter(&app),
    )
    .await;
    finish(&app, "copy to console", result, &mut slot)
}

/// Copies console files or folders into a Mac folder.
#[tauri::command]
pub async fn mtp_download(
    app: AppHandle,
    state: State<'_, MtpState>,
    storage: String,
    handles: Vec<String>,
    dest: String,
) -> Result<Summary, String> {
    let objects = self::handles(&handles)?;
    let dest = PathBuf::from(dest);
    if !dest.is_absolute() || !dest.is_dir() {
        return Err("Pick an existing folder on your Mac.".into());
    }
    let cancel = begin(&state);
    let mut slot = state.device.lock().await;
    let device = slot.as_ref().ok_or_else(|| NOT_CONNECTED.to_string())?;
    let storage = storage_of(device, &storage, false).await?;
    let result =
        mtp_files::download(&storage, &objects, &dest, &cancel, &progress_emitter(&app)).await;
    finish(&app, "copy to Mac", result, &mut slot)
}

/// Deletes console files or folders (folders with everything inside).
#[tauri::command]
pub async fn mtp_delete(
    app: AppHandle,
    state: State<'_, MtpState>,
    storage: String,
    handles: Vec<String>,
) -> Result<Summary, String> {
    let objects = self::handles(&handles)?;
    let cancel = begin(&state);
    let mut slot = state.device.lock().await;
    let device = slot.as_ref().ok_or_else(|| NOT_CONNECTED.to_string())?;
    let storage = storage_of(device, &storage, true).await?;
    let result = mtp_files::delete(&storage, &objects, &cancel).await;
    finish(&app, "delete", result, &mut slot)
}

/// Moves console objects (cut + paste) into another folder or storage.
#[tauri::command]
pub async fn mtp_move(
    app: AppHandle,
    state: State<'_, MtpState>,
    from: String,
    handles: Vec<String>,
    to: String,
    parent: Option<String>,
) -> Result<Summary, String> {
    let objects = self::handles(&handles)?;
    let parent = parent_handle(parent)?;
    let cancel = begin(&state);
    let mut slot = state.device.lock().await;
    let device = slot.as_ref().ok_or_else(|| NOT_CONNECTED.to_string())?;
    let from = storage_of(device, &from, true).await?;
    let to = storage_of(device, &to, true).await?;
    let result = mtp_files::move_objects(&from, &objects, &to, parent, &cancel).await;
    finish(&app, "move", result, &mut slot)
}

/// Renames one file or folder.
#[tauri::command]
pub async fn mtp_rename(
    app: AppHandle,
    state: State<'_, MtpState>,
    storage: String,
    handle: String,
    name: String,
) -> Result<Summary, String> {
    let handle = ObjectHandle(parse_id(&handle)?);
    let name = mtp_files::valid_name(&name)?;
    let cancel = begin(&state);
    let mut slot = state.device.lock().await;
    let device = slot.as_ref().ok_or_else(|| NOT_CONNECTED.to_string())?;
    let storage = storage_of(device, &storage, true).await?;
    let result = mtp_files::rename(&storage, handle, &name, &cancel).await;
    finish(&app, "rename", result, &mut slot)
}

/// Most results a volume search returns.
const MAX_HITS: usize = 200;

/// Searches a whole volume by name.
#[tauri::command]
pub async fn mtp_search(
    app: AppHandle,
    state: State<'_, MtpState>,
    storage: String,
    query: String,
) -> Result<Found, String> {
    let cancel = begin(&state);
    let mut slot = state.device.lock().await;
    let device = slot.as_ref().ok_or_else(|| NOT_CONNECTED.to_string())?;
    let storage = storage_of(device, &storage, false).await?;
    match mtp_files::search(&storage, &query, MAX_HITS, &cancel).await {
        Ok(found) => {
            emit_log(
                &app,
                format!(
                    "MTP: search {query:?}: {} found{}",
                    found.hits.len(),
                    if found.truncated {
                        " (first results only)"
                    } else {
                        ""
                    }
                ),
            );
            Ok(found)
        }
        Err(err) => {
            if err.is_disconnected() {
                slot.take();
            }
            Err(user_message(&err))
        }
    }
}

/// Cancels the running listing or file operation.
#[tauri::command]
pub fn mtp_cancel(state: State<'_, MtpState>) {
    state.cancel_running();
}

/// Native picker for files and folders to copy to the console.
#[tauri::command]
pub async fn mtp_pick_upload() -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(|| {
        rfd::FileDialog::new()
            .set_title("Copy to the console")
            .pick_files_or_folders()
            .unwrap_or_default()
            .into_iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect()
    })
    .await
    .map_err(|err| err.to_string())
}

/// Native picker for the Mac folder that receives a download.
#[tauri::command]
pub async fn mtp_pick_folder() -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(|| {
        rfd::FileDialog::new()
            .set_title("Copy to this folder on your Mac")
            .pick_folder()
            .map(|p| p.to_string_lossy().into_owned())
    })
    .await
    .map_err(|err| err.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use mtp_rs::virtual_device::{VirtualDeviceConfig, VirtualStorageConfig};
    use std::fs;
    use std::time::Duration;

    fn open_virtual(dir: &std::path::Path) -> MtpDevice {
        let config = VirtualDeviceConfig {
            manufacturer: "Acme".into(),
            model: "Console".into(),
            serial: format!("pasarela-test-{}", dir.display()),
            storages: vec![VirtualStorageConfig {
                description: "1: SD Card".into(),
                capacity: 64 * 1024 * 1024,
                backing_dir: dir.to_path_buf(),
                read_only: false,
            }],
            event_poll_interval: Duration::ZERO,
            watch_backing_dirs: false,
            ..Default::default()
        };
        tauri::async_runtime::block_on(MtpDevice::builder().open_virtual(config)).unwrap()
    }

    fn sd_card() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("apps")).unwrap();
        fs::create_dir(dir.path().join("Games")).unwrap();
        fs::write(dir.path().join("b.nsp"), vec![0u8; 300]).unwrap();
        fs::write(dir.path().join("A.txt"), b"hello").unwrap();
        fs::write(dir.path().join("apps").join("dbi.nro"), vec![1u8; 42]).unwrap();
        dir
    }

    #[test]
    fn describe_lists_the_storages() {
        let dir = sd_card();
        let device = open_virtual(dir.path());
        let connection = tauri::async_runtime::block_on(describe(&device)).unwrap();
        assert_eq!(connection.model, "Acme Console");
        assert_eq!(connection.storages.len(), 1);
        assert_eq!(connection.storages[0].name, "1: SD Card");
        assert!(parse_id(&connection.storages[0].id).is_ok());
    }

    #[test]
    fn describe_reports_what_the_device_allows() {
        let dir = sd_card();
        let ro = tempfile::tempdir().unwrap();
        let config = VirtualDeviceConfig {
            manufacturer: "Acme".into(),
            model: "Console".into(),
            serial: format!("pasarela-caps-{}", dir.path().display()),
            storages: vec![
                VirtualStorageConfig {
                    description: "1: SD Card".into(),
                    capacity: 64 * 1024 * 1024,
                    backing_dir: dir.path().to_path_buf(),
                    read_only: false,
                },
                VirtualStorageConfig {
                    description: "4: Installed games".into(),
                    capacity: 64 * 1024 * 1024,
                    backing_dir: ro.path().to_path_buf(),
                    read_only: true,
                },
            ],
            event_poll_interval: Duration::ZERO,
            watch_backing_dirs: false,
            ..Default::default()
        };
        let device =
            tauri::async_runtime::block_on(MtpDevice::builder().open_virtual(config)).unwrap();
        let connection = tauri::async_runtime::block_on(describe(&device)).unwrap();
        let writable: Vec<(&str, bool)> = connection
            .storages
            .iter()
            .map(|s| (s.name.as_str(), s.writable))
            .collect();
        assert_eq!(
            writable,
            vec![("1: SD Card", true), ("4: Installed games", false)]
        );
        assert!(connection.capabilities.upload);
        assert!(connection.capabilities.delete);
        assert!(connection.capabilities.create_folder);
        assert_eq!(
            capabilities_summary(&connection),
            "upload=yes delete=yes rename=yes move=yes copy=yes create_folder=yes; writable: 1: SD Card; read-only: 4: Installed games"
        );
    }

    #[test]
    fn list_root_puts_folders_first_sorted_by_name() {
        let dir = sd_card();
        let device = open_virtual(dir.path());
        let storage = tauri::async_runtime::block_on(describe(&device))
            .unwrap()
            .storages[0]
            .id
            .clone();
        let listing = tauri::async_runtime::block_on(list(
            &device,
            StorageId(parse_id(&storage).unwrap()),
            None,
            &CancelToken::new(),
            MAX_ENTRIES,
        ))
        .unwrap();
        assert_eq!(listing.skipped, 0);
        assert!(!listing.truncated);
        let view: Vec<(&str, bool, u64)> = listing
            .entries
            .iter()
            .map(|e| (e.name.as_str(), e.folder, e.size))
            .collect();
        assert_eq!(
            view,
            vec![
                ("apps", true, 0),
                ("Games", true, 0),
                ("A.txt", false, 5),
                ("b.nsp", false, 300),
            ]
        );
    }

    #[test]
    fn list_opens_a_subfolder_by_handle() {
        let dir = sd_card();
        let device = open_virtual(dir.path());
        let storage = StorageId(
            parse_id(
                &tauri::async_runtime::block_on(describe(&device))
                    .unwrap()
                    .storages[0]
                    .id,
            )
            .unwrap(),
        );
        let cancel = CancelToken::new();
        let root =
            tauri::async_runtime::block_on(list(&device, storage, None, &cancel, MAX_ENTRIES))
                .unwrap()
                .entries;
        let apps = root.iter().find(|e| e.name == "apps").unwrap();
        let parent = ObjectHandle(parse_id(&apps.handle).unwrap());
        let entries = tauri::async_runtime::block_on(list(
            &device,
            storage,
            Some(parent),
            &cancel,
            MAX_ENTRIES,
        ))
        .unwrap()
        .entries;
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].name, "dbi.nro");
        assert_eq!(entries[0].size, 42);
        assert!(!entries[0].folder);
    }

    fn root_storage(device: &MtpDevice) -> StorageId {
        StorageId(
            parse_id(
                &tauri::async_runtime::block_on(describe(device))
                    .unwrap()
                    .storages[0]
                    .id,
            )
            .unwrap(),
        )
    }

    #[test]
    fn list_stops_at_the_limit_and_says_so() {
        let dir = sd_card();
        let device = open_virtual(dir.path());
        let storage = root_storage(&device);
        let listing =
            tauri::async_runtime::block_on(list(&device, storage, None, &CancelToken::new(), 2))
                .unwrap();
        assert_eq!(listing.entries.len(), 2);
        assert!(listing.truncated);
    }

    #[test]
    fn a_cancelled_listing_stops_with_a_clear_message() {
        let dir = sd_card();
        let device = open_virtual(dir.path());
        let storage = root_storage(&device);
        let cancel = CancelToken::new();
        cancel.cancel();
        let err =
            tauri::async_runtime::block_on(list(&device, storage, None, &cancel, MAX_ENTRIES))
                .unwrap_err();
        assert_eq!(user_message(&err), CANCELLED);
    }

    #[test]
    fn shutdown_closes_an_open_device_and_empties_the_slot() {
        let dir = sd_card();
        let state = MtpState::default();
        *tauri::async_runtime::block_on(state.device.lock()) = Some(open_virtual(dir.path()));
        tauri::async_runtime::block_on(shutdown(&state));
        assert!(tauri::async_runtime::block_on(state.device.lock()).is_none());
    }

    #[test]
    fn user_messages_guide_the_user() {
        assert_eq!(user_message(&Error::ExclusiveAccess), EXCLUSIVE_ACCESS);
        assert!(EXCLUSIVE_ACCESS.contains("killall ptpcamerad"));
        assert_eq!(user_message(&Error::NoDevice), NO_DEVICE);
        assert_eq!(user_message(&Error::Disconnected), DISCONNECTED);
        assert_eq!(
            user_message(&Error::Timeout),
            "MTP error: operation timed out"
        );
    }

    #[test]
    fn parse_id_rejects_non_numbers() {
        assert_eq!(parse_id("42"), Ok(42));
        assert!(parse_id("").is_err());
        assert!(parse_id("-1").is_err());
        assert!(parse_id("1e3").is_err());
    }
}
