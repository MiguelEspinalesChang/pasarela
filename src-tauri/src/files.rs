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
            collect_files(path.as_ref(), true, &mut found, &mut warnings);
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
        let base = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let path = fs::canonicalize(&path).unwrap_or(path);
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
        self.entries.push(FileEntry { name, path, size });
        Ok(())
    }
}

/// Names are sent newline-separated, so they must not contain line breaks.
pub fn is_valid_name(name: &str) -> bool {
    !name.is_empty() && !name.contains('\n') && !name.contains('\r')
}

fn is_hidden(path: &Path) -> bool {
    path.file_name()
        .map(|name| name.to_string_lossy().starts_with('.'))
        .unwrap_or(false)
}

/// `top_level` paths were chosen explicitly by the user: they are followed even
/// if hidden or a symlink. Inside folders, hidden entries and symlinked folders
/// (possible cycles) are skipped; symlinked files are followed.
fn collect_files(
    path: &Path,
    top_level: bool,
    out: &mut Vec<(PathBuf, u64)>,
    warnings: &mut Vec<String>,
) {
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
        out.push((path.to_path_buf(), meta.len()));
    } else if meta.is_dir() {
        if !top_level && link_meta.file_type().is_symlink() {
            return;
        }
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
            collect_files(&child, false, out, warnings);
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
    fn symlinked_files_are_followed_and_symlinked_folders_are_not() {
        let dir = tempfile::tempdir().unwrap();
        let target = tempfile::tempdir().unwrap();
        write(&target.path().join("linked.nsp"), 5);
        let root = dir.path().join("root");
        fs::create_dir_all(&root).unwrap();
        std::os::unix::fs::symlink(target.path().join("linked.nsp"), root.join("file-link.nsp"))
            .unwrap();
        std::os::unix::fs::symlink(&root, root.join("loop")).unwrap();

        let mut list = FileList::default();
        list.add_paths([&root]);

        assert_eq!(names(&list), ["file-link.nsp"]);
        assert_eq!(list.entries()[0].size, 5);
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
