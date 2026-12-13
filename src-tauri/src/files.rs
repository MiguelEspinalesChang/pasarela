//! File list rules: recursive folder expansion, hidden-file skipping and
//! unique display names (the names the console sees).

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct FileEntry {
    pub name: String,
    pub path: PathBuf,
    pub size: u64,
    /// `(st_dev, st_ino)` when the file was added. The adapter serves only this exact file,
    /// so swapping it (or a parent folder) for something else afterwards exposes nothing.
    #[serde(skip)]
    pub id: Option<(u64, u64)>,
}

#[derive(Debug, Default)]
pub struct FileList {
    entries: Vec<FileEntry>,
}

impl FileList {
    pub fn entries(&self) -> &[FileEntry] {
        &self.entries
    }

    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Adds files and folders. Returns warnings for paths that were skipped.
    pub fn add_paths<I, P>(&mut self, paths: I) -> Vec<String>
    where
        I: IntoIterator<Item = P>,
        P: AsRef<Path>,
    {
        let mut warnings = Vec::new();
        for path in paths {
            let mut found = Vec::new();
            collect_files(path.as_ref(), None, &mut found, &mut warnings);
            for (file, size) in found {
                if let Err(warning) = self.add_file(file, size) {
                    warnings.push(warning);
                }
            }
        }
        warnings
    }

    pub fn remove(&mut self, name: &str) -> bool {
        let before = self.entries.len();
        self.entries.retain(|entry| entry.name != name);
        self.entries.len() != before
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    fn add_file(&mut self, path: PathBuf, size: u64) -> Result<(), String> {
        // The console sees the name the user picked (a symlink keeps its own name);
        // duplicates are detected on the resolved path.
        utf8_path(&path)?;
        let base = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default()
            .to_string();
        let path = fs::canonicalize(&path).unwrap_or(path);
        utf8_path(&path)?;
        if self.entries.iter().any(|entry| entry.path == path) {
            return Ok(()); // same file added twice: no-op
        }
        if !is_valid_name(&base) {
            return Err(format!("Skipped {}: invalid file name", path.display()));
        }
        let taken: HashSet<&str> = self
            .entries
            .iter()
            .map(|entry| entry.name.as_str())
            .collect();
        let name = unique_name(&base, &taken);
        let id = file_id(&path);
        self.entries.push(FileEntry {
            name,
            path,
            size,
            id,
        });
        Ok(())
    }
}

/// Names are sent newline-separated and shown on the console, in the app and in the log,
/// so they must not contain line breaks or any other control character (e.g. ESC).
pub fn is_valid_name(name: &str) -> bool {
    !name.is_empty() && !name.chars().any(char::is_control)
}

fn file_id(path: &Path) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    fs::metadata(path).ok().map(|meta| (meta.dev(), meta.ino()))
}

/// The `files` list of the adapter's `set_files` command.
pub fn adapter_list(entries: &[FileEntry]) -> serde_json::Value {
    entries
        .iter()
        .map(|entry| {
            let mut item = serde_json::json!({ "name": entry.name, "path": entry.path });
            if let Some((dev, ino)) = entry.id {
                item["dev"] = dev.into();
                item["ino"] = ino.into();
            }
            item
        })
        .collect()
}

/// Paths travel to the adapter as JSON strings, so they must be valid UTF-8.
fn utf8_path(path: &Path) -> Result<&str, String> {
    path.to_str().ok_or_else(|| {
        format!(
            "Skipped {}: the name is not valid UTF-8",
            path.to_string_lossy()
        )
    })
}

fn is_hidden(path: &Path) -> bool {
    path.file_name()
        .map(|name| name.to_string_lossy().starts_with('.'))
        .unwrap_or(false)
}

/// Paths chosen explicitly by the user (`root` is `None`) are followed even if hidden or a
/// symlink. Inside a chosen folder (`root` is its resolved path), hidden entries and symlinked
/// folders (possible cycles) are skipped, and a symlinked file is followed only when it points
/// inside that folder: a crafted archive must not be able to expose other files.
fn collect_files(
    path: &Path,
    root: Option<&Path>,
    out: &mut Vec<(PathBuf, u64)>,
    warnings: &mut Vec<String>,
) {
    let top_level = root.is_none();
    if !top_level && is_hidden(path) {
        return;
    }
    let link_meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(err) => {
            warnings.push(format!("Skipped {}: {err}", path.display()));
            return;
        }
    };
    let meta = match fs::metadata(path) {
        Ok(meta) => meta,
        Err(err) => {
            warnings.push(format!("Skipped {}: {err}", path.display()));
            return;
        }
    };

    if meta.is_file() {
        if let Some(root) = root {
            if link_meta.file_type().is_symlink() {
                let inside = fs::canonicalize(path)
                    .map(|target| target.starts_with(root))
                    .unwrap_or(false);
                if !inside {
                    warnings.push(format!(
                        "Skipped {}: it links to a file outside the chosen folder",
                        path.display()
                    ));
                    return;
                }
            }
        }
        out.push((path.to_path_buf(), meta.len()));
    } else if meta.is_dir() {
        if !top_level && link_meta.file_type().is_symlink() {
            return;
        }
        let resolved;
        let root = match root {
            Some(root) => root,
            None => {
                resolved = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
                &resolved
            }
        };
        let mut children: Vec<PathBuf> = match fs::read_dir(path) {
            Ok(read) => read
                .filter_map(Result::ok)
                .map(|entry| entry.path())
                .collect(),
            Err(err) => {
                warnings.push(format!("Skipped {}: {err}", path.display()));
                return;
            }
        };
        children.sort();
        for child in children {
            collect_files(&child, Some(root), out, warnings);
        }
    }
}

/// `game.nsp` -> `game (2).nsp` -> `game (3).nsp` ...
pub fn unique_name(base: &str, taken: &HashSet<&str>) -> String {
    if !taken.contains(base) {
        return base.to_string();
    }
    let path = Path::new(base);
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ext = path
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    (2..)
        .map(|n| format!("{stem} ({n}){ext}"))
        .find(|candidate| !taken.contains(candidate.as_str()))
        .expect("an unused name always exists")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::{self, File};
    use std::io::Write;

    fn write(path: &Path, bytes: usize) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        File::create(path)
            .unwrap()
            .write_all(&vec![0u8; bytes])
            .unwrap();
    }

    fn names(list: &FileList) -> Vec<&str> {
        list.entries().iter().map(|e| e.name.as_str()).collect()
    }

    #[test]
    fn folders_are_expanded_recursively_in_sorted_order() {
        let dir = tempfile::tempdir().unwrap();
        write(&dir.path().join("b.nsp"), 3);
        write(&dir.path().join("a.nsp"), 1);
        write(&dir.path().join("sub/deep/c.xci"), 2);

        let mut list = FileList::default();
        let warnings = list.add_paths([dir.path()]);

        assert!(warnings.is_empty());
        assert_eq!(names(&list), ["a.nsp", "b.nsp", "c.xci"]);
        assert_eq!(list.entries()[0].size, 1);
        assert_eq!(list.entries()[2].size, 2);
    }

    #[test]
    fn hidden_files_and_folders_inside_folders_are_skipped() {
        let dir = tempfile::tempdir().unwrap();
        write(&dir.path().join("game.nsp"), 1);
        write(&dir.path().join(".DS_Store"), 1);
        write(&dir.path().join(".hidden/x.nsp"), 1);

        let mut list = FileList::default();
        list.add_paths([dir.path()]);

        assert_eq!(names(&list), ["game.nsp"]);
    }

    #[test]
    fn explicitly_chosen_hidden_file_is_added() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(".secret.nsp");
        write(&file, 1);

        let mut list = FileList::default();
        list.add_paths([&file]);

        assert_eq!(names(&list), [".secret.nsp"]);
    }

    #[test]
    fn colliding_names_get_a_counter_before_the_extension() {
        let dir = tempfile::tempdir().unwrap();
        for folder in ["one", "two", "three"] {
            write(&dir.path().join(folder).join("game.nsp"), 1);
        }

        let mut list = FileList::default();
        list.add_paths([
            dir.path().join("one"),
            dir.path().join("two"),
            dir.path().join("three"),
        ]);

        assert_eq!(names(&list), ["game.nsp", "game (2).nsp", "game (3).nsp"]);
    }

    #[test]
    fn adding_the_same_path_twice_is_a_no_op() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("game.nsp");
        write(&file, 1);

        let mut list = FileList::default();
        list.add_paths([&file]);
        list.add_paths([&file, &dir.path().to_path_buf()]);

        assert_eq!(names(&list), ["game.nsp"]);
    }

    #[test]
    fn names_with_line_breaks_are_rejected_with_a_warning() {
        let dir = tempfile::tempdir().unwrap();
        write(&dir.path().join("bad\nname.nsp"), 1);
        write(&dir.path().join("ok.nsp"), 1);

        let mut list = FileList::default();
        let warnings = list.add_paths([dir.path()]);

        assert_eq!(names(&list), ["ok.nsp"]);
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("invalid file name"));
    }

    #[test]
    fn missing_path_produces_a_warning() {
        let mut list = FileList::default();
        let warnings = list.add_paths(["/definitely/not/here.nsp"]);

        assert!(list.is_empty());
        assert_eq!(warnings.len(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn symlinked_files_inside_the_folder_are_followed_and_symlinked_folders_are_not() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("root");
        write(&root.join("games/real.nsp"), 5);
        std::os::unix::fs::symlink(root.join("games/real.nsp"), root.join("file-link.nsp"))
            .unwrap();
        std::os::unix::fs::symlink(&root, root.join("loop")).unwrap();

        let mut list = FileList::default();
        list.add_paths([&root]);

        // Both names resolve to the same file, so the first one found wins.
        assert_eq!(names(&list), ["file-link.nsp"]);
        assert_eq!(list.entries()[0].size, 5);
    }

    #[test]
    fn symlinked_file_pointing_outside_the_chosen_folder_is_skipped_with_a_warning() {
        // A crafted archive could hide a link to a private file under a game-like name.
        let dir = tempfile::tempdir().unwrap();
        let private = tempfile::tempdir().unwrap();
        write(&private.path().join("secret.txt"), 5);
        let root = dir.path().join("root");
        write(&root.join("game.nsp"), 1);
        std::os::unix::fs::symlink(private.path().join("secret.txt"), root.join("bonus.nsp"))
            .unwrap();

        let mut list = FileList::default();
        let warnings = list.add_paths([&root]);

        assert_eq!(names(&list), ["game.nsp"]);
        assert_eq!(warnings.len(), 1);
        assert!(
            warnings[0].contains("bonus.nsp") && warnings[0].contains("outside"),
            "{warnings:?}"
        );
    }

    #[test]
    fn explicitly_chosen_symlinked_file_is_followed() {
        let dir = tempfile::tempdir().unwrap();
        write(&dir.path().join("real.nsp"), 4);
        let link = dir.path().join("link.nsp");
        std::os::unix::fs::symlink(dir.path().join("real.nsp"), &link).unwrap();

        let mut list = FileList::default();
        assert!(list.add_paths([&link]).is_empty());
        assert_eq!(names(&list), ["link.nsp"]);
    }

    #[test]
    fn names_with_control_characters_are_rejected() {
        let dir = tempfile::tempdir().unwrap();
        write(&dir.path().join("ok.nsp"), 1);
        write(&dir.path().join("bad\u{1b}[31m.nsp"), 1);
        write(&dir.path().join("tab\there.nsp"), 1);

        let mut list = FileList::default();
        let warnings = list.add_paths([dir.path()]);

        assert_eq!(names(&list), ["ok.nsp"]);
        assert_eq!(warnings.len(), 2, "{warnings:?}");
    }

    #[test]
    fn non_utf8_paths_are_rejected() {
        // APFS refuses such names, but other volumes allow them; serializing one would panic.
        use std::os::unix::ffi::OsStrExt;
        let path = Path::new(std::ffi::OsStr::from_bytes(b"/Volumes/usb/\xff.nsp"));
        assert!(utf8_path(path).is_err());
        assert!(utf8_path(Path::new("/Volumes/usb/ok.nsp")).is_ok());
    }

    #[test]
    fn adapter_list_carries_the_identity_of_the_file_that_was_added() {
        use std::os::unix::fs::MetadataExt;
        let dir = tempfile::tempdir().unwrap();
        write(&dir.path().join("game.nsp"), 3);
        let mut list = FileList::default();
        list.add_paths([dir.path()]);

        let meta = fs::metadata(dir.path().join("game.nsp")).unwrap();
        let payload = adapter_list(list.entries());
        let entry = &payload[0];
        assert_eq!(entry["name"], "game.nsp");
        assert_eq!(entry["dev"], meta.dev());
        assert_eq!(entry["ino"], meta.ino());
        assert!(entry["path"].as_str().unwrap().ends_with("game.nsp"));
    }

    #[test]
    fn non_ascii_names_are_kept() {
        let dir = tempfile::tempdir().unwrap();
        write(&dir.path().join("ポケモン Café.nsp"), 1);

        let mut list = FileList::default();
        assert!(list.add_paths([dir.path()]).is_empty());
        assert_eq!(names(&list), ["ポケモン Café.nsp"]);
    }

    #[test]
    fn remove_and_clear() {
        let dir = tempfile::tempdir().unwrap();
        write(&dir.path().join("a.nsp"), 1);
        write(&dir.path().join("b.nsp"), 1);
        let mut list = FileList::default();
        list.add_paths([dir.path()]);

        assert!(list.remove("a.nsp"));
        assert!(!list.remove("a.nsp"));
        assert_eq!(names(&list), ["b.nsp"]);
        list.clear();
        assert!(list.is_empty());
    }

    #[test]
    fn unique_name_without_extension() {
        let taken: HashSet<&str> = ["README"].into_iter().collect();
        assert_eq!(unique_name("README", &taken), "README (2)");
    }
}
