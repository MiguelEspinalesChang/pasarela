//! Wired MTP explorer for DBI's "Start MTP connection" mode, built on `mtp-rs`.
//!
//! Independent from the DBIbackend adapter: its own state and its own commands, so the
//! Install flow never depends on it. Storage and object handles are `u64`, so they travel
//! to the UI as strings (JS numbers lose precision above 2^53).

use mtp_rs::{Error, MtpDevice, ObjectHandle, StorageId};
use serde::Serialize;
use tauri::async_runtime::Mutex;
use tauri::{AppHandle, State};

use crate::emit_log;

/// USB vendor ID of the console. Other MTP devices (phones, cameras) are ignored.
pub const CONSOLE_VID: u16 = 0x057E;

pub const NO_DEVICE: &str =
    "No console in MTP mode found. On the console open DBI, choose Start MTP connection, then connect the USB-C cable.";
pub const EXCLUSIVE_ACCESS: &str =
    "Another app is using the console. Quit Image Capture, Photos and Android File Transfer, then run `killall ptpcamerad` in Terminal and press Connect again.";
pub const DISCONNECTED: &str = "The console was disconnected. Press Connect to try again.";
pub const NOT_CONNECTED: &str = "Not connected. Press Connect first.";

#[derive(Default)]
pub struct MtpState {
    device: Mutex<Option<MtpDevice>>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct StorageEntry {
    pub id: String,
    pub name: String,
    pub free: u64,
    pub total: u64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Connection {
    pub model: String,
    pub storages: Vec<StorageEntry>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Entry {
    pub handle: String,
    pub name: String,
    pub folder: bool,
    pub size: u64,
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
            }
        })
        .collect();
    Ok(Connection { model, storages })
}

/// Lists one folder (`None` = storage root), folders first, then by name.
pub async fn list(
    device: &MtpDevice,
    storage: StorageId,
    parent: Option<ObjectHandle>,
) -> Result<Vec<Entry>, Error> {
    let storage = device.storage(storage).await?;
    let mut entries: Vec<Entry> = storage
        .list_objects(parent)
        .await?
        .into_iter()
        .map(|object| Entry {
            handle: object.handle.0.to_string(),
            folder: object.is_folder(),
            size: if object.is_folder() { 0 } else { object.size },
            name: object.filename,
        })
        .collect();
    sort_entries(&mut entries);
    Ok(entries)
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
        other => format!("MTP error: {other}"),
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
pub async fn mtp_connect(
    app: AppHandle,
    state: State<'_, MtpState>,
) -> Result<Connection, String> {
    let mut slot = state.device.lock().await;
    if let Some(previous) = slot.take() {
        let _ = previous.close().await;
    }
    let result = async {
        let device = open_console().await?;
        let connection = describe(&device).await?;
        Ok::<_, Error>((device, connection))
    }
    .await;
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
) -> Result<Vec<Entry>, String> {
    let storage = StorageId(parse_id(&storage)?);
    let parent = parent.as_deref().map(parse_id).transpose()?.map(ObjectHandle);
    let mut slot = state.device.lock().await;
    let device = slot.as_ref().ok_or_else(|| NOT_CONNECTED.to_string())?;
    match list(device, storage, parent).await {
        Ok(entries) => Ok(entries),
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
    if let Some(device) = state.device.lock().await.take() {
        let _ = device.close().await;
        emit_log(&app, "MTP: disconnected");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use mtp_rs::virtual_device::{VirtualDeviceConfig, VirtualStorageConfig};
    use std::fs;
    use std::time::Duration;

    fn open_virtual(dir: &std::path::Path) -> MtpDevice {
        let config = VirtualDeviceConfig {
            manufacturer: "Nintendo".into(),
            model: "Switch".into(),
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
        fs::create_dir(dir.path().join("switch")).unwrap();
        fs::create_dir(dir.path().join("Nintendo")).unwrap();
        fs::write(dir.path().join("b.nsp"), vec![0u8; 300]).unwrap();
        fs::write(dir.path().join("A.txt"), b"hello").unwrap();
        fs::write(dir.path().join("switch").join("dbi.nro"), vec![1u8; 42]).unwrap();
        dir
    }

    #[test]
    fn describe_lists_the_storages() {
        let dir = sd_card();
        let device = open_virtual(dir.path());
        let connection = tauri::async_runtime::block_on(describe(&device)).unwrap();
        assert_eq!(connection.model, "Nintendo Switch");
        assert_eq!(connection.storages.len(), 1);
        assert_eq!(connection.storages[0].name, "1: SD Card");
        assert!(parse_id(&connection.storages[0].id).is_ok());
    }

    #[test]
    fn list_root_puts_folders_first_sorted_by_name() {
        let dir = sd_card();
        let device = open_virtual(dir.path());
        let storage = tauri::async_runtime::block_on(describe(&device)).unwrap().storages[0]
            .id
            .clone();
        let entries = tauri::async_runtime::block_on(list(
            &device,
            StorageId(parse_id(&storage).unwrap()),
            None,
        ))
        .unwrap();
        let view: Vec<(&str, bool, u64)> = entries
            .iter()
            .map(|e| (e.name.as_str(), e.folder, e.size))
            .collect();
        assert_eq!(
            view,
            vec![
                ("Nintendo", true, 0),
                ("switch", true, 0),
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
            parse_id(&tauri::async_runtime::block_on(describe(&device)).unwrap().storages[0].id)
                .unwrap(),
        );
        let root = tauri::async_runtime::block_on(list(&device, storage, None)).unwrap();
        let switch = root.iter().find(|e| e.name == "switch").unwrap();
        let parent = ObjectHandle(parse_id(&switch.handle).unwrap());
        let entries = tauri::async_runtime::block_on(list(&device, storage, Some(parent))).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].name, "dbi.nro");
        assert_eq!(entries[0].size, 42);
        assert!(!entries[0].folder);
    }

    #[test]
    fn user_messages_guide_the_user() {
        assert_eq!(user_message(&Error::ExclusiveAccess), EXCLUSIVE_ACCESS);
        assert!(EXCLUSIVE_ACCESS.contains("killall ptpcamerad"));
        assert_eq!(user_message(&Error::NoDevice), NO_DEVICE);
        assert_eq!(user_message(&Error::Disconnected), DISCONNECTED);
        assert_eq!(user_message(&Error::Timeout), "MTP error: operation timed out");
    }

    #[test]
    fn parse_id_rejects_non_numbers() {
        assert_eq!(parse_id("42"), Ok(42));
        assert!(parse_id("").is_err());
        assert!(parse_id("-1").is_err());
        assert!(parse_id("1e3").is_err());
    }
}
