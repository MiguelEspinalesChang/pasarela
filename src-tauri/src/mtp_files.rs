//! File management on the console over MTP: upload (Mac → console), download
//! (console → Mac), delete and move. The Tauri commands live in `mtp.rs`.
//!
//! Safety rules:
//! - Names that come from the console never leave the folder the user picked on the Mac
//!   ([`safe_local_name`]), and existing Mac files are never overwritten (new files are
//!   created with `create_new`, so a planted symlink is not followed either).
//! - Uploads skip hidden files and symlinks. An existing console file is replaced only when
//!   the user chose [`Conflict::Replace`], and then only after the new copy arrived complete.
//! - Console names compare without letter case (the SD card's file system ignores it).
//! - A folder is never moved into itself or one of its subfolders.

use std::collections::hash_map::{Entry, HashMap};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::time::Duration;

use bytes::Bytes;
use futures::Stream;
use mtp_rs::{ByteRange, CancelToken, Error, NewObjectInfo, ObjectHandle, Storage};
use serde::{Deserialize, Serialize};

const CHUNK: usize = 1024 * 1024;
const CANCEL_IDLE: Duration = Duration::from_secs(2);
/// Deepest folder chain walked when checking a move target.
const MAX_DEPTH: usize = 128;
/// Longest name the console's file system accepts.
const MAX_NAME: usize = 255;

/// What an upload does when the folder already has a file with the same name.
#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Conflict {
    /// Leave the console file alone and report it.
    #[default]
    Skip,
    /// Upload under a temporary name, then delete the old file and rename the new one.
    Replace,
    /// Upload as `name (2).ext`, `name (3).ext`, ...
    KeepBoth,
}

/// Whether two console names collide, ignoring letter case.
fn same_name(a: &str, b: &str) -> bool {
    a == b || a.to_lowercase() == b.to_lowercase()
}

/// `name`, or `name (2).ext`, `name (3).ext`, ... the first one `taken` says is free.
fn numbered_name(name: &str, taken: impl Fn(&str) -> bool) -> String {
    if !taken(name) {
        return name.to_string();
    }
    let (stem, ext) = match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i..]),
        _ => (name, ""),
    };
    (2..)
        .map(|n| format!("{stem} ({n}){ext}"))
        .find(|candidate| !taken(candidate))
        .expect("unbounded range")
}

/// A new name typed by the user: trimmed, one path segment, not empty, not too long.
pub fn valid_name(name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() || name == "." || name == ".." {
        return Err("Type a name.".into());
    }
    if name.contains(['/', '\\']) || name.chars().any(char::is_control) {
        return Err("A name cannot contain / or \\.".into());
    }
    if name.len() > MAX_NAME {
        return Err("That name is too long.".into());
    }
    Ok(name.to_string())
}

/// Result of one file operation, shown to the user.
#[derive(Debug, Default, Clone, Serialize, PartialEq)]
pub struct Summary {
    /// Files (and, for delete/move, objects) handled.
    pub done: usize,
    pub bytes: u64,
    /// One line per item that was left alone, with the reason.
    pub skipped: Vec<String>,
}

/// Progress of a running upload or download.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Progress {
    pub name: String,
    pub done_bytes: u64,
    pub total_bytes: u64,
    pub done_files: usize,
    pub total_files: usize,
}

/// A file or folder name from the console, made safe to create inside a Mac folder.
pub fn safe_local_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() || trimmed.chars().all(|c| c == '.') {
        "_".to_string()
    } else {
        trimmed.to_string()
    }
}

/// `dir/name`, or `dir/name (2).ext`, `dir/name (3).ext`, ... if it already exists.
pub fn unique_path(dir: &Path, name: &str) -> PathBuf {
    let first = dir.join(name);
    if fs::symlink_metadata(&first).is_err() {
        return first;
    }
    let (stem, ext) = match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i..]),
        _ => (name, ""),
    };
    (2..)
        .map(|n| dir.join(format!("{stem} ({n}){ext}")))
        .find(|candidate| fs::symlink_metadata(candidate).is_err())
        .expect("unbounded range")
}

/// Every folder between `root` and `path`'s parent must be a real folder, not a link.
fn check_real_dirs(root: &Path, path: &Path) -> std::io::Result<()> {
    let relative = path.strip_prefix(root).map_err(|_| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "outside the chosen folder",
        )
    })?;
    let mut current = root.to_path_buf();
    let parts: Vec<_> = relative.components().collect();
    for part in &parts[..parts.len().saturating_sub(1)] {
        current.push(part);
        let meta = fs::symlink_metadata(&current)?;
        if !meta.is_dir() || meta.file_type().is_symlink() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "a folder on the way is a link, not copied",
            ));
        }
    }
    Ok(())
}

/// Creates one new folder inside `root`: its parents must be real folders and the folder
/// itself must not exist yet (so an existing link is never followed).
fn create_real_dir(root: &Path, dir: &Path) -> std::io::Result<()> {
    check_real_dirs(root, dir)?;
    fs::create_dir(dir)
}

/// Gives a finished `.part` file its final name without ever replacing a file: a hard link
/// fails if the name exists, so a file created meanwhile gets `name (2)` instead.
/// Falls back to a checked rename on disks without hard links (e.g. exFAT).
fn publish(partial: &Path, local: &Path) -> std::io::Result<PathBuf> {
    let dir = local.parent().unwrap_or(Path::new("."));
    let name = local
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("download")
        .to_string();
    let mut target = local.to_path_buf();
    for _ in 0..1000 {
        match fs::hard_link(partial, &target) {
            Ok(()) => {
                fs::remove_file(partial)?;
                return Ok(target);
            }
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
                target = unique_path(dir, &name);
            }
            Err(_) => {
                if fs::symlink_metadata(&target).is_ok() {
                    target = unique_path(dir, &name);
                }
                fs::rename(partial, &target)?;
                return Ok(target);
            }
        }
    }
    Err(std::io::Error::other("no free name"))
}

fn is_hidden(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.starts_with('.'))
}

// ---------------------------------------------------------------------------
// Upload
// ---------------------------------------------------------------------------

#[derive(Debug, PartialEq)]
enum UploadStep {
    /// Create (or reuse) folder `name` inside folder `parent` (`None` = target folder).
    Folder { parent: Option<usize>, name: String },
    File {
        parent: Option<usize>,
        path: PathBuf,
        name: String,
        size: u64,
    },
}

/// Walks the picked Mac paths in pre-order. Hidden entries and symlinks are skipped.
fn plan_upload(paths: &[PathBuf], skipped: &mut Vec<String>) -> Vec<UploadStep> {
    fn walk(
        path: &Path,
        parent: Option<usize>,
        steps: &mut Vec<UploadStep>,
        skipped: &mut Vec<String>,
    ) {
        let name = match path.file_name().and_then(|n| n.to_str()) {
            Some(name) => name.to_string(),
            None => {
                skipped.push(format!("{}: unsupported name", path.display()));
                return;
            }
        };
        if name.starts_with('.') {
            return;
        }
        let meta = match fs::symlink_metadata(path) {
            Ok(meta) => meta,
            Err(err) => {
                skipped.push(format!("{name}: {err}"));
                return;
            }
        };
        if meta.file_type().is_symlink() {
            skipped.push(format!("{name}: links are not copied"));
        } else if meta.is_file() {
            steps.push(UploadStep::File {
                parent,
                path: path.to_path_buf(),
                name,
                size: meta.len(),
            });
        } else if meta.is_dir() {
            steps.push(UploadStep::Folder { parent, name });
            let index = steps.len() - 1;
            let mut children: Vec<PathBuf> = match fs::read_dir(path) {
                Ok(entries) => entries.filter_map(|e| e.ok().map(|e| e.path())).collect(),
                Err(err) => {
                    skipped.push(format!("{}: {err}", path.display()));
                    return;
                }
            };
            children.sort();
            for child in children.iter().filter(|c| !is_hidden(c)) {
                walk(child, Some(index), steps, skipped);
            }
        }
    }
    let mut steps = Vec::new();
    for path in paths {
        walk(path, None, &mut steps, skipped);
    }
    steps
}

fn file_stream(file: File) -> Pin<Box<dyn Stream<Item = std::io::Result<Bytes>> + Send>> {
    Box::pin(futures::stream::unfold(Some(file), |state| async move {
        let mut file = state?;
        let mut buf = vec![0u8; CHUNK];
        match file.read(&mut buf) {
            Ok(0) => None,
            Ok(n) => {
                buf.truncate(n);
                Some((Ok(Bytes::from(buf)), Some(file)))
            }
            Err(err) => Some((Err(err), None)),
        }
    }))
}

/// Names already in a console folder, with whether each is a folder.
async fn children(
    storage: &Storage,
    parent: Option<ObjectHandle>,
    cancel: &CancelToken,
) -> Result<Vec<(String, ObjectHandle, bool)>, Error> {
    let mut listing = storage
        .list_objects_stream_with_cancel(parent, Some(cancel))
        .await?;
    let mut out = Vec::new();
    while let Some(item) = listing.next().await {
        if let Some(object) = item?.object() {
            out.push((object.filename.clone(), object.handle, object.is_folder()));
        }
    }
    Ok(out)
}

/// Message for an object that belongs to another volume than the one the request named.
fn not_here(name: &str) -> String {
    format!("{name}: not on this volume")
}

/// Fails unless `parent` (None = root) is a folder on `storage`.
async fn check_parent(storage: &Storage, parent: Option<ObjectHandle>) -> Result<(), Error> {
    if let Some(handle) = parent {
        let info = storage.get_object_info(handle).await?;
        if info.storage_id != storage.id() || !info.is_folder() {
            return Err(Error::invalid_data(
                "the destination is not a folder on this volume",
            ));
        }
    }
    Ok(())
}

/// Copies Mac files and folders into `parent` on the console.
pub async fn upload(
    storage: &Storage,
    parent: Option<ObjectHandle>,
    paths: &[PathBuf],
    conflict: Conflict,
    cancel: &CancelToken,
    on_progress: &(dyn Fn(Progress) + Send + Sync),
) -> Result<Summary, Error> {
    check_parent(storage, parent).await?;
    let mut summary = Summary::default();
    let steps = plan_upload(paths, &mut summary.skipped);
    let total_files = steps
        .iter()
        .filter(|s| matches!(s, UploadStep::File { .. }))
        .count();
    let total_bytes: u64 = steps
        .iter()
        .map(|s| match s {
            UploadStep::File { size, .. } => *size,
            UploadStep::Folder { .. } => 0,
        })
        .sum();

    // Console handle of each planned folder (None if it could not be created).
    let mut folders: Vec<Option<ObjectHandle>> = vec![None; steps.len()];
    // Existing names per console folder, fetched once.
    let mut existing: HashMap<Option<ObjectHandle>, Vec<(String, ObjectHandle, bool)>> =
        HashMap::new();

    for (index, step) in steps.iter().enumerate() {
        let (step_parent, name) = match step {
            UploadStep::Folder { parent, name } | UploadStep::File { parent, name, .. } => {
                (*parent, name)
            }
        };
        let target = match step_parent {
            None => parent,
            Some(i) => match folders[i] {
                Some(handle) => Some(handle),
                None => continue, // its folder failed; already reported
            },
        };
        if let Entry::Vacant(slot) = existing.entry(target) {
            slot.insert(children(storage, target, cancel).await?);
        }
        let here = existing.get_mut(&target).expect("just inserted");
        let clash = here.iter().find(|(n, _, _)| same_name(n, name)).cloned();

        match step {
            UploadStep::Folder { .. } => match clash {
                Some((_, handle, true)) => folders[index] = Some(handle),
                Some(_) => summary
                    .skipped
                    .push(format!("{name}: a file with this name already exists")),
                None => match storage.create_folder(target, name).await {
                    Ok(handle) => {
                        here.push((name.clone(), handle, true));
                        folders[index] = Some(handle);
                    }
                    Err(err) if err.is_disconnected() || matches!(err, Error::Cancelled) => {
                        return Err(err)
                    }
                    Err(err) => summary.skipped.push(format!("{name}: {err}")),
                },
            },
            UploadStep::File { path, size, .. } => {
                // Name to upload under, and the console file it replaces afterwards.
                let (upload_name, replaces) = match (clash, conflict) {
                    (None, _) => (name.clone(), None),
                    (Some((_, _, true)), _) => {
                        summary
                            .skipped
                            .push(format!("{name}: a folder with this name is already here"));
                        continue;
                    }
                    (Some(_), Conflict::Skip) => {
                        summary
                            .skipped
                            .push(format!("{name}: already on the console, not replaced"));
                        continue;
                    }
                    (Some((_, old, false)), Conflict::Replace) => {
                        let temp = numbered_name(&format!(".pasarela-{name}.part"), |n| {
                            here.iter().any(|(m, _, _)| same_name(m, n))
                        });
                        (temp, Some(old))
                    }
                    (Some(_), Conflict::KeepBoth) => (
                        numbered_name(name, |n| here.iter().any(|(m, _, _)| same_name(m, n))),
                        None,
                    ),
                };
                if cancel.is_cancelled() {
                    return Err(Error::Cancelled);
                }
                let file = match File::open(path) {
                    Ok(file) => file,
                    Err(err) => {
                        summary.skipped.push(format!("{name}: {err}"));
                        continue;
                    }
                };
                let base = summary.bytes;
                let done_files = summary.done;
                let result = storage
                    .upload_with_progress(
                        target,
                        NewObjectInfo::file(upload_name.clone(), *size),
                        file_stream(file),
                        |p: mtp_rs::Progress| {
                            on_progress(Progress {
                                name: name.clone(),
                                done_bytes: base + p.bytes_transferred,
                                total_bytes,
                                done_files,
                                total_files,
                            });
                            if cancel.is_cancelled() {
                                ControlFlow::Break(())
                            } else {
                                ControlFlow::Continue(())
                            }
                        },
                    )
                    .await;
                match result {
                    Ok(handle) => {
                        if let Some(old) = replaces {
                            // The new copy is complete: only now touch the old file.
                            let backup = numbered_name(&format!(".pasarela-{name}.old"), |n| {
                                here.iter().any(|(m, _, _)| same_name(m, n))
                            });
                            let (problem, kept) = match swap_in(storage, handle, old, name, &backup)
                                .await
                            {
                                Swap::Replaced => (None, true),
                                Swap::BackupLeft(err) => {
                                    summary.skipped.push(format!(
                                        "{name}: replaced, but the old copy is still on the console as {backup} ({err})"
                                    ));
                                    (Some(err), true)
                                }
                                Swap::Unchanged(err) => {
                                    summary.skipped.push(format!(
                                        "{name}: not replaced, the console file is unchanged ({err})"
                                    ));
                                    (Some(err), false)
                                }
                                Swap::Broken(err) => {
                                    summary.skipped.push(format!(
                                        "{name}: not replaced ({err}); the original is now named {backup} and the new copy {upload_name}"
                                    ));
                                    (Some(err), false)
                                }
                            };
                            if problem.as_ref().is_some_and(Error::is_disconnected) {
                                summary
                                    .skipped
                                    .push("stopped: the console was disconnected".into());
                                return Ok(summary);
                            }
                            if !kept {
                                continue;
                            }
                            here.retain(|(_, h, _)| *h != old);
                        }
                        here.push((
                            if replaces.is_some() {
                                name.clone()
                            } else {
                                upload_name.clone()
                            },
                            handle,
                            false,
                        ));
                        summary.done += 1;
                        summary.bytes += size;
                    }
                    Err(err) => {
                        // Never leave a truncated file that looks complete.
                        if let Some(partial) = err.partial {
                            let _ = storage.delete(partial).await;
                        }
                        let source = err.source;
                        if source.is_disconnected() || matches!(source, Error::Cancelled) {
                            return Err(source);
                        }
                        summary.skipped.push(format!("{name}: {source}"));
                    }
                }
            }
        }
    }
    on_progress(Progress {
        name: String::new(),
        done_bytes: summary.bytes,
        total_bytes,
        done_files: summary.done,
        total_files,
    });
    Ok(summary)
}

/// The two console calls a replace needs (a trait, so tests can make each one fail).
trait Objects {
    async fn rename(&self, handle: ObjectHandle, name: &str) -> Result<(), Error>;
    async fn delete(&self, handle: ObjectHandle) -> Result<(), Error>;
}

impl Objects for Storage {
    async fn rename(&self, handle: ObjectHandle, name: &str) -> Result<(), Error> {
        Storage::rename(self, handle, name).await
    }
    async fn delete(&self, handle: ObjectHandle) -> Result<(), Error> {
        Storage::delete(self, handle).await
    }
}

/// How replacing a console file ended.
#[derive(Debug)]
enum Swap {
    /// The new copy has the name; the old file is gone.
    Replaced,
    /// Replaced, but the old file is still there under the backup name.
    BackupLeft(Error),
    /// Nothing changed: the old file keeps its name and the new copy was removed.
    Unchanged(Error),
    /// The old file is under the backup name and the new copy under its temporary name.
    Broken(Error),
}

/// Replaces `old` with the finished upload `new`: the old file is only renamed out of the
/// way (to `backup`) until the new copy has its final name, and is put back on failure.
async fn swap_in(
    objects: &impl Objects,
    new: ObjectHandle,
    old: ObjectHandle,
    name: &str,
    backup: &str,
) -> Swap {
    if let Err(err) = objects.rename(old, backup).await {
        let _ = objects.delete(new).await;
        return Swap::Unchanged(err);
    }
    if let Err(err) = objects.rename(new, name).await {
        return match objects.rename(old, name).await {
            Ok(()) => {
                let _ = objects.delete(new).await;
                Swap::Unchanged(err)
            }
            Err(_) => Swap::Broken(err),
        };
    }
    match objects.delete(old).await {
        Ok(()) => Swap::Replaced,
        Err(err) => Swap::BackupLeft(err),
    }
}

// ---------------------------------------------------------------------------
// Download
// ---------------------------------------------------------------------------

/// Copies console files and folders into the Mac folder `dest`.
pub async fn download(
    storage: &Storage,
    handles: &[ObjectHandle],
    dest: &Path,
    cancel: &CancelToken,
    on_progress: &(dyn Fn(Progress) + Send + Sync),
) -> Result<Summary, Error> {
    // Plan first: (handle, local path, size) for files, local folders to create.
    let mut files: Vec<(ObjectHandle, PathBuf, String, u64)> = Vec::new();
    let mut dirs: Vec<PathBuf> = Vec::new();
    let mut summary = Summary::default();
    let mut stack: Vec<(ObjectHandle, PathBuf)> = Vec::new();
    for handle in handles {
        let info = storage.get_object_info(*handle).await?;
        if info.storage_id != storage.id() {
            summary.skipped.push(not_here(&info.filename));
            continue;
        }
        let local = unique_path(dest, &safe_local_name(&info.filename));
        if info.is_folder() {
            dirs.push(local.clone());
            stack.push((info.handle, local));
        } else {
            files.push((info.handle, local, info.filename.clone(), info.size));
        }
    }
    while let Some((folder, local_dir)) = stack.pop() {
        for (name, handle, is_folder) in children(storage, Some(folder), cancel).await? {
            let safe = safe_local_name(&name);
            // Inside a new folder, names only clash with siblings planned in this run.
            let mut local = local_dir.join(&safe);
            let mut n = 2;
            while dirs.contains(&local) || files.iter().any(|f| f.1 == local) {
                local = local_dir.join(format!("{safe} ({n})"));
                n += 1;
            }
            if is_folder {
                dirs.push(local.clone());
                stack.push((handle, local));
            } else {
                let size = storage.get_object_info(handle).await?.size;
                files.push((handle, local, name, size));
            }
        }
    }

    let total_files = files.len();
    let total_bytes: u64 = files.iter().map(|f| f.3).sum();
    // Parents come before their children in `dirs`.
    for dir in &dirs {
        if let Err(err) = create_real_dir(dest, dir) {
            summary.skipped.push(format!("{}: {err}", dir.display()));
        }
    }
    for (handle, local, name, _) in &files {
        if cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        if let Err(err) = check_real_dirs(dest, local) {
            summary.skipped.push(format!("{name}: {err}"));
            continue;
        }
        let partial = local.with_file_name(format!(
            "{}.part",
            local
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("download")
        ));
        let mut out = match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&partial)
        {
            Ok(file) => file,
            Err(err) => {
                summary.skipped.push(format!("{name}: {err}"));
                continue;
            }
        };
        let base = summary.bytes;
        let mut written = 0u64;
        let result: Result<(), Error> = async {
            let mut stream = storage.download(*handle, ByteRange::Full).await?;
            while let Some(chunk) = stream.next_chunk().await {
                if cancel.is_cancelled() {
                    let _ = stream.cancel(CANCEL_IDLE).await;
                    return Err(Error::Cancelled);
                }
                let chunk = chunk?;
                out.write_all(&chunk).map_err(|err| Error::Io {
                    message: err.to_string(),
                })?;
                written += chunk.len() as u64;
                on_progress(Progress {
                    name: name.clone(),
                    done_bytes: base + written,
                    total_bytes,
                    done_files: summary.done,
                    total_files,
                });
            }
            Ok(())
        }
        .await;
        drop(out);
        match result.and_then(|()| {
            publish(&partial, local)
                .map(|_| ())
                .map_err(|err| Error::Io {
                    message: err.to_string(),
                })
        }) {
            Ok(()) => {
                summary.done += 1;
                summary.bytes += written;
            }
            Err(err) => {
                let _ = fs::remove_file(&partial);
                if err.is_disconnected() || matches!(err, Error::Cancelled) {
                    return Err(err);
                }
                summary.skipped.push(format!("{name}: {err}"));
            }
        }
    }
    on_progress(Progress {
        name: String::new(),
        done_bytes: summary.bytes,
        total_bytes,
        done_files: summary.done,
        total_files,
    });
    Ok(summary)
}

// ---------------------------------------------------------------------------
// Delete and move
// ---------------------------------------------------------------------------

/// Deletes objects; folders are emptied first (children before their folder).
pub async fn delete(
    storage: &Storage,
    handles: &[ObjectHandle],
    cancel: &CancelToken,
) -> Result<Summary, Error> {
    let mut summary = Summary::default();
    for handle in handles {
        let info = storage.get_object_info(*handle).await?;
        if info.storage_id != storage.id() {
            summary.skipped.push(not_here(&info.filename));
            continue;
        }
        let mut stack = vec![(info.handle, info.is_folder(), false)];
        while let Some((handle, folder, expanded)) = stack.pop() {
            if folder && !expanded {
                stack.push((handle, true, true));
                for (_, child, is_folder) in children(storage, Some(handle), cancel).await? {
                    stack.push((child, is_folder, false));
                }
            } else {
                storage.delete_with_cancel(handle, Some(cancel)).await?;
                summary.done += 1;
            }
        }
    }
    Ok(summary)
}

/// Renames one object; refuses a name another item in its folder already has.
pub async fn rename(
    storage: &Storage,
    handle: ObjectHandle,
    new_name: &str,
    cancel: &CancelToken,
) -> Result<Summary, Error> {
    let mut summary = Summary::default();
    let info = storage.get_object_info(handle).await?;
    if info.storage_id != storage.id() {
        summary.skipped.push(not_here(&info.filename));
        return Ok(summary);
    }
    let parent = (info.parent != ObjectHandle::ROOT).then_some(info.parent);
    let siblings = children(storage, parent, cancel).await?;
    if siblings
        .iter()
        .any(|(name, h, _)| *h != handle && same_name(name, new_name))
    {
        summary.skipped.push(format!(
            "{}: an item named {new_name} is already here",
            info.filename
        ));
        return Ok(summary);
    }
    if info.filename != new_name {
        storage.rename(handle, new_name).await?;
    }
    summary.done = 1;
    Ok(summary)
}

// ---------------------------------------------------------------------------
// Search
// ---------------------------------------------------------------------------

/// A folder on the way to a search result.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Crumb {
    pub handle: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Hit {
    pub handle: String,
    pub name: String,
    pub folder: bool,
    pub size: u64,
    /// Folders from the volume root down to the one holding this item.
    pub path: Vec<Crumb>,
}

#[derive(Debug, Default, Clone, Serialize, PartialEq)]
pub struct Found {
    pub hits: Vec<Hit>,
    /// True when the search stopped at `limit` results.
    pub truncated: bool,
}

/// Finds items whose name contains `query` (any letter case) anywhere on the volume.
/// MTP has no search request, so this walks folder by folder; cancel stops it.
pub async fn search(
    storage: &Storage,
    query: &str,
    limit: usize,
    cancel: &CancelToken,
) -> Result<Found, Error> {
    let needle = query.trim().to_lowercase();
    let mut found = Found::default();
    if needle.is_empty() {
        return Ok(found);
    }
    let mut folders: Vec<(Option<ObjectHandle>, Vec<Crumb>)> = vec![(None, Vec::new())];
    while let Some((parent, path)) = folders.pop() {
        if cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        if path.len() > MAX_DEPTH {
            continue;
        }
        let mut listing = storage
            .list_objects_stream_with_cancel(parent, Some(cancel))
            .await?;
        while let Some(item) = listing.next().await {
            let Some(object) = item?.object() else {
                continue;
            };
            let handle = object.handle.0.to_string();
            if object.filename.to_lowercase().contains(&needle) {
                if found.hits.len() == limit {
                    found.truncated = true;
                    return Ok(found);
                }
                found.hits.push(Hit {
                    handle: handle.clone(),
                    name: object.filename.clone(),
                    folder: object.is_folder(),
                    size: object.size,
                    path: path.clone(),
                });
            }
            if object.is_folder() {
                let mut inner = path.clone();
                inner.push(Crumb {
                    handle,
                    name: object.filename.clone(),
                });
                folders.push((Some(object.handle), inner));
            }
        }
    }
    Ok(found)
}

/// True if `target` is `object` or sits somewhere inside it.
async fn is_inside(
    storage: &Storage,
    target: Option<ObjectHandle>,
    object: ObjectHandle,
) -> Result<bool, Error> {
    let mut current = target;
    for _ in 0..MAX_DEPTH {
        match current {
            None => return Ok(false),
            Some(handle) if handle == object => return Ok(true),
            Some(handle) if handle == ObjectHandle::ROOT => return Ok(false),
            Some(handle) => {
                let parent = storage.get_object_info(handle).await?.parent;
                current = (parent != ObjectHandle::ROOT).then_some(parent);
            }
        }
    }
    Err(Error::invalid_data("folder chain too deep"))
}

/// Moves objects into folder `to_parent` (`None` = root) of storage `to`.
pub async fn move_objects(
    from: &Storage,
    handles: &[ObjectHandle],
    to: &Storage,
    to_parent: Option<ObjectHandle>,
    cancel: &CancelToken,
) -> Result<Summary, Error> {
    let mut summary = Summary::default();
    check_parent(to, to_parent).await?;
    let present = children(to, to_parent, cancel).await?;
    for handle in handles {
        if cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        let info = from.get_object_info(*handle).await?;
        if info.storage_id != from.id() {
            summary.skipped.push(not_here(&info.filename));
            continue;
        }
        let current_parent = (info.parent != ObjectHandle::ROOT).then_some(info.parent);
        if from.id() == to.id() && current_parent == to_parent {
            summary
                .skipped
                .push(format!("{}: already in this folder", info.filename));
            continue;
        }
        if from.id() == to.id() && info.is_folder() && is_inside(to, to_parent, info.handle).await?
        {
            summary.skipped.push(format!(
                "{}: a folder cannot be moved into itself",
                info.filename
            ));
            continue;
        }
        if present
            .iter()
            .any(|(name, _, _)| same_name(name, &info.filename))
        {
            summary.skipped.push(format!(
                "{}: the destination already has an item with this name",
                info.filename
            ));
            continue;
        }
        let new_storage = (from.id() != to.id()).then(|| to.id());
        match from
            .move_object(
                info.handle,
                to_parent.unwrap_or(ObjectHandle::ROOT),
                new_storage,
            )
            .await
        {
            Ok(()) => summary.done += 1,
            Err(err) if err.is_disconnected() => return Err(err),
            Err(err) => summary.skipped.push(format!("{}: {err}", info.filename)),
        }
    }
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mtp_rs::virtual_device::{VirtualDeviceConfig, VirtualStorageConfig};
    use mtp_rs::MtpDevice;
    use std::sync::Mutex;

    fn block<T>(future: impl std::future::Future<Output = T>) -> T {
        tauri::async_runtime::block_on(future)
    }

    fn device(dirs: &[&Path]) -> MtpDevice {
        let config = VirtualDeviceConfig {
            manufacturer: "Acme".into(),
            model: "Console".into(),
            serial: format!("pasarela-files-{}", dirs[0].display()),
            storages: dirs
                .iter()
                .enumerate()
                .map(|(i, dir)| VirtualStorageConfig {
                    description: format!("{}: Storage", i + 1),
                    capacity: 64 * 1024 * 1024,
                    backing_dir: dir.to_path_buf(),
                    read_only: false,
                })
                .collect(),
            event_poll_interval: Duration::ZERO,
            watch_backing_dirs: false,
            ..Default::default()
        };
        block(MtpDevice::builder().open_virtual(config)).unwrap()
    }

    fn handle_of(storage: &Storage, parent: Option<ObjectHandle>, name: &str) -> ObjectHandle {
        block(children(storage, parent, &CancelToken::new()))
            .unwrap()
            .into_iter()
            .find(|(n, _, _)| n == name)
            .unwrap_or_else(|| panic!("{name} not found"))
            .1
    }

    fn names(storage: &Storage, parent: Option<ObjectHandle>) -> Vec<String> {
        let mut out: Vec<String> = block(children(storage, parent, &CancelToken::new()))
            .unwrap()
            .into_iter()
            .map(|(n, _, _)| n)
            .collect();
        out.sort();
        out
    }

    fn no_progress() -> impl Fn(Progress) + Send + Sync {
        |_| {}
    }

    #[test]
    fn safe_local_name_keeps_files_inside_the_target_folder() {
        assert_eq!(safe_local_name("game.nsp"), "game.nsp");
        assert_eq!(safe_local_name("../../etc/passwd"), ".._.._etc_passwd");
        assert_eq!(safe_local_name(".."), "_");
        assert_eq!(safe_local_name("."), "_");
        assert_eq!(safe_local_name(""), "_");
        assert_eq!(safe_local_name("a:b\\c\nd"), "a_b_c_d");
    }

    #[test]
    fn unique_path_never_reuses_an_existing_name() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(unique_path(dir.path(), "a.nsp"), dir.path().join("a.nsp"));
        fs::write(dir.path().join("a.nsp"), b"x").unwrap();
        fs::write(dir.path().join("a (2).nsp"), b"x").unwrap();
        assert_eq!(
            unique_path(dir.path(), "a.nsp"),
            dir.path().join("a (3).nsp")
        );
        fs::create_dir(dir.path().join("roms")).unwrap();
        assert_eq!(unique_path(dir.path(), "roms"), dir.path().join("roms (2)"));
    }

    #[test]
    fn upload_copies_files_and_folders_and_skips_hidden_and_existing() {
        let sd = tempfile::tempdir().unwrap();
        fs::write(sd.path().join("taken.txt"), b"old").unwrap();
        let mac = tempfile::tempdir().unwrap();
        fs::write(mac.path().join("taken.txt"), b"new").unwrap();
        fs::write(mac.path().join(".DS_Store"), b"x").unwrap();
        fs::create_dir_all(mac.path().join("roms/n64")).unwrap();
        fs::write(mac.path().join("roms/n64/game.z64"), vec![7u8; 3000]).unwrap();
        fs::write(mac.path().join("roms/.hidden"), b"x").unwrap();
        std::os::unix::fs::symlink("/etc/hosts", mac.path().join("roms/link")).unwrap();

        let device = device(&[sd.path()]);
        let storage = block(device.storages()).unwrap().remove(0);
        let last = Mutex::new(None);
        let summary = block(upload(
            &storage,
            None,
            &[
                mac.path().join("roms"),
                mac.path().join("taken.txt"),
                mac.path().join(".DS_Store"),
            ],
            Conflict::Skip,
            &CancelToken::new(),
            &|p| *last.lock().unwrap() = Some(p),
        ))
        .unwrap();

        assert_eq!(summary.done, 1);
        assert_eq!(summary.bytes, 3000);
        assert_eq!(
            summary.skipped,
            vec![
                "link: links are not copied".to_string(),
                "taken.txt: already on the console, not replaced".to_string(),
            ]
        );
        assert_eq!(names(&storage, None), vec!["roms", "taken.txt"]);
        let roms = handle_of(&storage, None, "roms");
        assert_eq!(names(&storage, Some(roms)), vec!["n64"]);
        let n64 = handle_of(&storage, Some(roms), "n64");
        assert_eq!(names(&storage, Some(n64)), vec!["game.z64"]);
        assert_eq!(fs::read(sd.path().join("taken.txt")).unwrap(), b"old");
        let done = last.lock().unwrap().clone().unwrap();
        assert_eq!(
            (done.done_files, done.total_files, done.done_bytes),
            (1, 2, 3000)
        );
    }

    #[test]
    fn upload_into_an_existing_folder_merges() {
        let sd = tempfile::tempdir().unwrap();
        fs::create_dir(sd.path().join("roms")).unwrap();
        fs::write(sd.path().join("roms").join("a.z64"), b"a").unwrap();
        let mac = tempfile::tempdir().unwrap();
        fs::create_dir(mac.path().join("roms")).unwrap();
        fs::write(mac.path().join("roms/b.z64"), b"b").unwrap();
        let device = device(&[sd.path()]);
        let storage = block(device.storages()).unwrap().remove(0);
        let summary = block(upload(
            &storage,
            None,
            &[mac.path().join("roms")],
            Conflict::Skip,
            &CancelToken::new(),
            &no_progress(),
        ))
        .unwrap();
        assert_eq!(summary.done, 1);
        let roms = handle_of(&storage, None, "roms");
        assert_eq!(names(&storage, Some(roms)), vec!["a.z64", "b.z64"]);
    }

    #[test]
    fn a_cancelled_upload_stops() {
        let sd = tempfile::tempdir().unwrap();
        let mac = tempfile::tempdir().unwrap();
        fs::write(mac.path().join("a.bin"), vec![1u8; 10]).unwrap();
        let device = device(&[sd.path()]);
        let storage = block(device.storages()).unwrap().remove(0);
        let cancel = CancelToken::new();
        cancel.cancel();
        let err = block(upload(
            &storage,
            None,
            &[mac.path().join("a.bin")],
            Conflict::Skip,
            &cancel,
            &no_progress(),
        ))
        .unwrap_err();
        assert!(matches!(err, Error::Cancelled));
        assert!(names(&storage, None).is_empty());
    }

    #[test]
    fn download_copies_files_and_folders_without_overwriting() {
        let sd = tempfile::tempdir().unwrap();
        fs::create_dir_all(sd.path().join("roms/n64")).unwrap();
        fs::write(sd.path().join("roms/n64/game.z64"), vec![9u8; 2048]).unwrap();
        fs::write(sd.path().join("save.dat"), b"save").unwrap();
        let mac = tempfile::tempdir().unwrap();
        fs::write(mac.path().join("save.dat"), b"mine").unwrap();

        let device = device(&[sd.path()]);
        let storage = block(device.storages()).unwrap().remove(0);
        let handles = vec![
            handle_of(&storage, None, "roms"),
            handle_of(&storage, None, "save.dat"),
        ];
        let summary = block(download(
            &storage,
            &handles,
            mac.path(),
            &CancelToken::new(),
            &no_progress(),
        ))
        .unwrap();

        assert_eq!(summary.done, 2);
        assert_eq!(summary.bytes, 2052);
        assert!(summary.skipped.is_empty());
        assert_eq!(fs::read(mac.path().join("save.dat")).unwrap(), b"mine");
        assert_eq!(fs::read(mac.path().join("save (2).dat")).unwrap(), b"save");
        assert_eq!(
            fs::read(mac.path().join("roms/n64/game.z64")).unwrap(),
            vec![9u8; 2048]
        );
        let leftovers: Vec<_> = fs::read_dir(mac.path())
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().ends_with(".part"))
            .collect();
        assert!(leftovers.is_empty());
    }

    #[test]
    fn delete_removes_files_and_whole_folders() {
        let sd = tempfile::tempdir().unwrap();
        fs::create_dir_all(sd.path().join("roms/n64")).unwrap();
        fs::write(sd.path().join("roms/n64/game.z64"), b"g").unwrap();
        fs::write(sd.path().join("roms/readme.txt"), b"r").unwrap();
        fs::write(sd.path().join("keep.txt"), b"k").unwrap();
        fs::write(sd.path().join("gone.txt"), b"g").unwrap();
        let device = device(&[sd.path()]);
        let storage = block(device.storages()).unwrap().remove(0);
        let handles = vec![
            handle_of(&storage, None, "roms"),
            handle_of(&storage, None, "gone.txt"),
        ];
        let summary = block(delete(&storage, &handles, &CancelToken::new())).unwrap();
        assert_eq!(summary.done, 5);
        assert_eq!(names(&storage, None), vec!["keep.txt"]);
        assert!(!sd.path().join("roms").exists());
    }

    #[test]
    fn move_puts_objects_in_another_folder() {
        let sd = tempfile::tempdir().unwrap();
        fs::create_dir(sd.path().join("roms")).unwrap();
        fs::write(sd.path().join("game.z64"), b"g").unwrap();
        let device = device(&[sd.path()]);
        let storage = block(device.storages()).unwrap().remove(0);
        let roms = handle_of(&storage, None, "roms");
        let game = handle_of(&storage, None, "game.z64");
        let summary = block(move_objects(
            &storage,
            &[game],
            &storage,
            Some(roms),
            &CancelToken::new(),
        ))
        .unwrap();
        assert_eq!(summary.done, 1);
        assert_eq!(names(&storage, None), vec!["roms"]);
        assert_eq!(names(&storage, Some(roms)), vec!["game.z64"]);
    }

    #[test]
    fn move_refuses_a_folder_into_itself_and_name_clashes() {
        let sd = tempfile::tempdir().unwrap();
        fs::create_dir_all(sd.path().join("roms/n64")).unwrap();
        fs::write(sd.path().join("roms/a.z64"), b"1").unwrap();
        fs::write(sd.path().join("a.z64"), b"2").unwrap();
        let device = device(&[sd.path()]);
        let storage = block(device.storages()).unwrap().remove(0);
        let roms = handle_of(&storage, None, "roms");
        let n64 = handle_of(&storage, Some(roms), "n64");
        let a = handle_of(&storage, None, "a.z64");
        let cancel = CancelToken::new();

        let into_self = block(move_objects(
            &storage,
            &[roms],
            &storage,
            Some(n64),
            &cancel,
        ))
        .unwrap();
        assert_eq!(into_self.done, 0);
        assert_eq!(
            into_self.skipped,
            vec!["roms: a folder cannot be moved into itself"]
        );

        let clash = block(move_objects(&storage, &[a], &storage, Some(roms), &cancel)).unwrap();
        assert_eq!(clash.done, 0);
        assert_eq!(
            clash.skipped,
            vec!["a.z64: the destination already has an item with this name"]
        );

        let same = block(move_objects(&storage, &[a], &storage, None, &cancel)).unwrap();
        assert_eq!(same.skipped, vec!["a.z64: already in this folder"]);
        assert_eq!(fs::read(sd.path().join("a.z64")).unwrap(), b"2");
    }

    #[test]
    fn upload_replaces_an_existing_file_when_asked() {
        let sd = tempfile::tempdir().unwrap();
        fs::write(sd.path().join("Taken.TXT"), b"old").unwrap();
        let mac = tempfile::tempdir().unwrap();
        fs::write(mac.path().join("taken.txt"), b"new!").unwrap();
        let device = device(&[sd.path()]);
        let storage = block(device.storages()).unwrap().remove(0);

        let summary = block(upload(
            &storage,
            None,
            &[mac.path().join("taken.txt")],
            Conflict::Replace,
            &CancelToken::new(),
            &no_progress(),
        ))
        .unwrap();

        assert_eq!((summary.done, summary.skipped.len()), (1, 0));
        assert_eq!(names(&storage, None), vec!["taken.txt"]);
        let handle = handle_of(&storage, None, "taken.txt");
        assert_eq!(block(storage.download_to_vec(handle)).unwrap(), b"new!");
    }

    #[test]
    fn upload_keeps_both_with_a_numbered_name() {
        let sd = tempfile::tempdir().unwrap();
        fs::write(sd.path().join("game.nsp"), b"old").unwrap();
        fs::write(sd.path().join("game (2).nsp"), b"old2").unwrap();
        let mac = tempfile::tempdir().unwrap();
        fs::write(mac.path().join("game.nsp"), b"new").unwrap();
        let device = device(&[sd.path()]);
        let storage = block(device.storages()).unwrap().remove(0);

        let summary = block(upload(
            &storage,
            None,
            &[mac.path().join("game.nsp")],
            Conflict::KeepBoth,
            &CancelToken::new(),
            &no_progress(),
        ))
        .unwrap();

        assert_eq!(summary.done, 1);
        assert_eq!(
            names(&storage, None),
            vec!["game (2).nsp", "game (3).nsp", "game.nsp"]
        );
        let old = handle_of(&storage, None, "game.nsp");
        assert_eq!(block(storage.download_to_vec(old)).unwrap(), b"old");
    }

    #[test]
    fn rename_changes_the_name_and_refuses_clashes() {
        let sd = tempfile::tempdir().unwrap();
        fs::write(sd.path().join("a.txt"), b"a").unwrap();
        fs::write(sd.path().join("b.txt"), b"b").unwrap();
        let device = device(&[sd.path()]);
        let storage = block(device.storages()).unwrap().remove(0);
        let a = handle_of(&storage, None, "a.txt");

        let clash = block(rename(&storage, a, "B.txt", &CancelToken::new())).unwrap();
        assert_eq!(
            (clash.done, clash.skipped),
            (
                0,
                vec!["a.txt: an item named B.txt is already here".to_string()]
            )
        );
        let done = block(rename(&storage, a, "c.txt", &CancelToken::new())).unwrap();
        assert_eq!(done.done, 1);
        assert_eq!(names(&storage, None), vec!["b.txt", "c.txt"]);
        // A case-only change of the same item is allowed.
        let c = handle_of(&storage, None, "c.txt");
        assert_eq!(
            block(rename(&storage, c, "C.txt", &CancelToken::new()))
                .unwrap()
                .done,
            1
        );
    }

    #[test]
    fn valid_name_rejects_paths_and_empty_names() {
        assert_eq!(valid_name("  new.nsp "), Ok("new.nsp".to_string()));
        for bad in ["", "   ", ".", "..", "a/b", "a\\b", "a\u{0}b"] {
            assert!(valid_name(bad).is_err(), "{bad:?}");
        }
        assert!(valid_name(&"x".repeat(256)).is_err());
    }

    #[test]
    fn search_finds_names_anywhere_with_their_folder_path() {
        let sd = tempfile::tempdir().unwrap();
        fs::create_dir_all(sd.path().join("tico/roms/n64")).unwrap();
        fs::write(sd.path().join("tico/roms/n64/Pokemon Stadium 2.z64"), b"p").unwrap();
        fs::write(sd.path().join("pokemon.txt"), b"t").unwrap();
        fs::write(sd.path().join("other.bin"), b"o").unwrap();
        let device = device(&[sd.path()]);
        let storage = block(device.storages()).unwrap().remove(0);

        let found = block(search(&storage, "POKEMON", 10, &CancelToken::new())).unwrap();
        let mut hits: Vec<(String, Vec<String>)> = found
            .hits
            .iter()
            .map(|h| {
                (
                    h.name.clone(),
                    h.path.iter().map(|f| f.name.clone()).collect(),
                )
            })
            .collect();
        hits.sort();
        assert_eq!(
            hits,
            vec![
                (
                    "Pokemon Stadium 2.z64".to_string(),
                    vec!["tico".to_string(), "roms".to_string(), "n64".to_string()]
                ),
                ("pokemon.txt".to_string(), vec![]),
            ]
        );
        assert!(!found.truncated);

        let capped = block(search(&storage, "o", 1, &CancelToken::new())).unwrap();
        assert_eq!((capped.hits.len(), capped.truncated), (1, true));
    }

    /// Records the rename/delete calls of a replace, failing the step named in `fail`.
    struct FakeObjects {
        fail: &'static [&'static str],
        calls: Mutex<Vec<String>>,
    }

    impl Objects for FakeObjects {
        async fn rename(&self, handle: ObjectHandle, name: &str) -> Result<(), Error> {
            let call = format!("rename {} -> {name}", handle.0);
            self.calls.lock().unwrap().push(call.clone());
            if self.fail.contains(&call.as_str()) {
                return Err(Error::invalid_data("refused"));
            }
            Ok(())
        }
        async fn delete(&self, handle: ObjectHandle) -> Result<(), Error> {
            let call = format!("delete {}", handle.0);
            self.calls.lock().unwrap().push(call.clone());
            if self.fail.contains(&call.as_str()) {
                return Err(Error::invalid_data("refused"));
            }
            Ok(())
        }
    }

    fn swap_with(fail: &'static [&'static str]) -> (Swap, Vec<String>) {
        let fake = FakeObjects {
            fail,
            calls: Mutex::new(Vec::new()),
        };
        let swap = block(swap_in(
            &fake,
            ObjectHandle(2),
            ObjectHandle(1),
            "a.nsp",
            ".old",
        ));
        (swap, fake.calls.into_inner().unwrap())
    }

    #[test]
    fn replace_keeps_the_original_until_the_new_copy_has_its_name() {
        let (swap, calls) = swap_with(&[]);
        assert!(matches!(swap, Swap::Replaced));
        assert_eq!(
            calls,
            vec!["rename 1 -> .old", "rename 2 -> a.nsp", "delete 1"]
        );
    }

    #[test]
    fn a_failed_replace_puts_the_original_back() {
        let (swap, calls) = swap_with(&["rename 2 -> a.nsp"]);
        assert!(matches!(swap, Swap::Unchanged(_)));
        assert_eq!(
            calls,
            vec![
                "rename 1 -> .old",
                "rename 2 -> a.nsp",
                "rename 1 -> a.nsp",
                "delete 2"
            ]
        );

        let (swap, calls) = swap_with(&["rename 1 -> .old"]);
        assert!(matches!(swap, Swap::Unchanged(_)));
        assert_eq!(calls, vec!["rename 1 -> .old", "delete 2"]);

        let (swap, _) = swap_with(&["rename 2 -> a.nsp", "rename 1 -> a.nsp"]);
        assert!(matches!(swap, Swap::Broken(_)));

        let (swap, _) = swap_with(&["delete 1"]);
        assert!(matches!(swap, Swap::BackupLeft(_)));
    }

    #[test]
    fn changes_refuse_objects_from_another_volume() {
        let sd = tempfile::tempdir().unwrap();
        let nand = tempfile::tempdir().unwrap();
        fs::write(nand.path().join("system.bin"), b"s").unwrap();
        fs::create_dir(nand.path().join("dir")).unwrap();
        let device = device(&[sd.path(), nand.path()]);
        let mut storages = block(device.storages()).unwrap();
        let nand_storage = storages.remove(1);
        let sd_storage = storages.remove(0);
        let file = handle_of(&nand_storage, None, "system.bin");
        let dir = handle_of(&nand_storage, None, "dir");
        let cancel = CancelToken::new();

        let deleted = block(delete(&sd_storage, &[file], &cancel)).unwrap();
        let renamed = block(rename(&sd_storage, file, "x.bin", &cancel)).unwrap();
        let moved = block(move_objects(
            &sd_storage,
            &[file],
            &sd_storage,
            None,
            &cancel,
        ))
        .unwrap();
        for summary in [&deleted, &renamed, &moved] {
            assert_eq!(summary.done, 0);
            assert_eq!(
                summary.skipped,
                vec!["system.bin: not on this volume".to_string()]
            );
        }
        let mac = tempfile::tempdir().unwrap();
        fs::write(mac.path().join("new.bin"), b"n").unwrap();
        let err = block(upload(
            &sd_storage,
            Some(dir),
            &[mac.path().join("new.bin")],
            Conflict::Skip,
            &cancel,
            &no_progress(),
        ))
        .unwrap_err();
        assert!(
            err.to_string().contains("not a folder on this volume"),
            "{err}"
        );
        assert_eq!(names(&nand_storage, None), vec!["dir", "system.bin"]);
        assert!(names(&nand_storage, Some(dir)).is_empty());
    }

    #[test]
    fn publish_never_replaces_a_file_that_appeared_meanwhile() {
        let dir = tempfile::tempdir().unwrap();
        let partial = dir.path().join("a.bin.part");
        fs::write(&partial, b"new").unwrap();
        // Someone created the final name after the plan was made.
        fs::write(dir.path().join("a.bin"), b"theirs").unwrap();
        let published = publish(&partial, &dir.path().join("a.bin")).unwrap();
        assert_eq!(published, dir.path().join("a (2).bin"));
        assert_eq!(fs::read(dir.path().join("a.bin")).unwrap(), b"theirs");
        assert_eq!(fs::read(&published).unwrap(), b"new");
        assert!(!partial.exists());
    }

    #[test]
    fn new_download_folders_are_never_symlinks() {
        let dir = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(outside.path(), dir.path().join("roms")).unwrap();
        assert!(create_real_dir(dir.path(), &dir.path().join("roms")).is_err());
        assert!(create_real_dir(dir.path(), &dir.path().join("roms/n64")).is_err());
        create_real_dir(dir.path(), &dir.path().join("games")).unwrap();
        assert!(dir.path().join("games").is_dir());
        assert!(fs::read_dir(outside.path()).unwrap().next().is_none());
    }
}
