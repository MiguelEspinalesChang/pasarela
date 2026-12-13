//! Persistent, size-capped log file written in every build (dev and release).
//!
//! Only meaningful lines are kept: connections, errors, completed files and adapter
//! log messages. Per-chunk progress never reaches the file, so it stays small and quiet.
//! When the file would exceed its cap it is moved to `<name>.1` (replacing the previous
//! one), so the logs never take more than about twice the cap on disk.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::backend::DbiEvent;

pub const LOG_FILE_NAME: &str = "pasarela.log";
/// Cap for the active file; one rotated file of the same size is kept.
pub const MAX_LOG_BYTES: u64 = 512 * 1024;

pub struct LogFile {
    path: PathBuf,
    max_bytes: u64,
    file: Mutex<Option<File>>,
}

impl LogFile {
    /// Opens (or creates) `dir/pasarela.log`, creating `dir` if needed.
    pub fn open(dir: &Path, max_bytes: u64) -> io::Result<Self> {
        fs::create_dir_all(dir)?;
        let path = dir.join(LOG_FILE_NAME);
        let file = append(&path)?;
        Ok(Self {
            path,
            max_bytes,
            file: Mutex::new(Some(file)),
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Appends one timestamped line. Failures are swallowed: logging must never break the app.
    pub fn write(&self, message: &str) {
        let line = format!(
            "{} {}\n",
            timestamp(SystemTime::now()),
            single_line(message.trim_end())
        );
        let mut guard = self.file.lock().unwrap_or_else(|e| e.into_inner());
        let size = guard
            .as_ref()
            .and_then(|f| f.metadata().ok())
            .map_or(0, |m| m.len());
        if size > 0 && size + line.len() as u64 > self.max_bytes {
            *guard = None; // close before renaming
            let _ = fs::rename(&self.path, rotated(&self.path));
        }
        if guard.is_none() {
            *guard = append(&self.path).ok();
        }
        if let Some(file) = guard.as_mut() {
            let _ = file.write_all(line.as_bytes());
        }
    }
}

/// Escapes control characters (CR, LF, ESC and the rest of C0/C1) as `\u{..}`, so text from a
/// USB peer or a file name can never forge extra lines or send terminal escape sequences.
fn single_line(message: &str) -> String {
    let mut out = String::with_capacity(message.len());
    for c in message.chars() {
        if c.is_control() {
            out.push_str(&format!("\\u{{{:x}}}", c as u32));
        } else {
            out.push(c);
        }
    }
    out
}

/// `O_NOFOLLOW`: never write through a symlink planted at the log path.
#[cfg(target_os = "macos")]
const NO_FOLLOW: i32 = 0x0100;
#[cfg(target_os = "linux")]
const NO_FOLLOW: i32 = 0o400000;

fn append(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.create(true).append(true);
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(NO_FOLLOW);
    }
    options.open(path)
}

/// `pasarela.log` -> `pasarela.log.1`
pub fn rotated(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".1");
    PathBuf::from(name)
}

/// The log-file line for an event, or `None` for high-frequency events that would be noise.
pub fn describe(event: &DbiEvent) -> Option<String> {
    Some(match event {
        DbiEvent::Range { .. }
        | DbiEvent::Progress { .. }
        | DbiEvent::RangeDone { .. }
        | DbiEvent::Devices { .. } => return None,
        DbiEvent::Ready { count } => format!("server ready ({count} files)"),
        DbiEvent::Waiting => "waiting for console".into(),
        DbiEvent::Connected => "console connected".into(),
        DbiEvent::List { count } => format!("console listed {count} files"),
        DbiEvent::FileDone { name, size } => format!("sent {name} completely ({size} bytes)"),
        DbiEvent::Disconnected => "console disconnected".into(),
        DbiEvent::Exit => "console closed the DBI backend".into(),
        DbiEvent::Error { message } => format!("ERROR {message}"),
        DbiEvent::Fatal { message } => format!("FATAL {message}"),
        DbiEvent::Stopped { code, expected } => match (expected, code) {
            (true, _) => "server stopped".into(),
            (false, Some(code)) => format!("ERROR server stopped unexpectedly (code {code})"),
            (false, None) => "ERROR server stopped unexpectedly".into(),
        },
        DbiEvent::Log { message } => message.clone(),
    })
}

/// UTC `YYYY-MM-DD HH:MM:SS`, without pulling in a date crate.
pub fn timestamp(time: SystemTime) -> String {
    let secs = time.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let (days, rem) = ((secs / 86_400) as i64, secs % 86_400);
    // Civil-from-days (Howard Hinnant), valid for the proleptic Gregorian calendar.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02}Z",
        rem / 3_600,
        rem % 3_600 / 60,
        rem % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn read(path: &Path) -> String {
        fs::read_to_string(path).unwrap_or_default()
    }

    #[test]
    fn writes_timestamped_lines_and_creates_the_directory() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("Logs/Pasarela");
        let log = LogFile::open(&dir, MAX_LOG_BYTES).unwrap();
        log.write("console connected");
        log.write("console disconnected\n");

        let text = read(log.path());
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 2);
        assert!(lines[0].ends_with("Z console connected"), "{text}");
        assert!(lines[1].ends_with("Z console disconnected"), "{text}");
    }

    #[test]
    fn control_characters_cannot_forge_lines_or_reach_a_terminal() {
        // A USB peer or a crafted file name can put CR, LF and ESC in a message.
        let dir = tempfile::tempdir().unwrap();
        let log = LogFile::open(dir.path(), MAX_LOG_BYTES).unwrap();
        log.write("ERROR unknown file: x\n2026-12-13 00:00:00Z console connected\r\x1b[31mFAKE");

        let text = read(log.path());
        assert_eq!(text.lines().count(), 1, "{text:?}");
        assert!(!text.contains('\r') && !text.contains('\x1b'), "{text:?}");
        assert!(
            text.contains(r"x\u{a}2026-12-13 00:00:00Z console connected\u{d}\u{1b}[31mFAKE"),
            "{text:?}"
        );
    }

    #[test]
    fn non_ascii_names_stay_readable() {
        let dir = tempfile::tempdir().unwrap();
        let log = LogFile::open(dir.path(), MAX_LOG_BYTES).unwrap();
        log.write("Sent ポケモン Café.nsp completely");
        assert!(read(log.path()).contains("Sent ポケモン Café.nsp completely"));
    }

    #[cfg(unix)]
    #[test]
    fn does_not_follow_a_symlink_at_the_log_path() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("elsewhere.txt");
        fs::write(&target, "untouched").unwrap();
        let logs = dir.path().join("logs");
        fs::create_dir(&logs).unwrap();
        std::os::unix::fs::symlink(&target, logs.join(LOG_FILE_NAME)).unwrap();

        if let Ok(log) = LogFile::open(&logs, MAX_LOG_BYTES) {
            log.write("hello");
        }
        assert_eq!(fs::read_to_string(&target).unwrap(), "untouched");
    }

    #[test]
    fn appends_across_reopen() {
        let tmp = tempfile::tempdir().unwrap();
        LogFile::open(tmp.path(), MAX_LOG_BYTES)
            .unwrap()
            .write("first run");
        LogFile::open(tmp.path(), MAX_LOG_BYTES)
            .unwrap()
            .write("second run");

        let text = read(&tmp.path().join(LOG_FILE_NAME));
        assert!(
            text.contains("first run") && text.contains("second run"),
            "{text}"
        );
    }

    #[test]
    fn rotates_at_the_cap_and_keeps_a_single_old_file() {
        let tmp = tempfile::tempdir().unwrap();
        let log = LogFile::open(tmp.path(), 200).unwrap();
        for i in 0..40 {
            log.write(&format!("line {i:02} with some padding text"));
        }

        let current = tmp.path().join(LOG_FILE_NAME);
        let old = rotated(&current);
        assert!(fs::metadata(&current).unwrap().len() <= 200);
        assert!(fs::metadata(&old).unwrap().len() <= 200);
        assert!(read(&current).contains("line 39"));
        assert!(!tmp.path().join("pasarela.log.2").exists());
        let entries = fs::read_dir(tmp.path()).unwrap().count();
        assert_eq!(entries, 2);
    }

    #[test]
    fn high_frequency_events_never_reach_the_file() {
        let noisy = [
            DbiEvent::Range {
                name: "a".into(),
                offset: 0,
                size: 1,
            },
            DbiEvent::Progress {
                name: "a".into(),
                bytes: 1,
            },
            DbiEvent::RangeDone {
                name: "a".into(),
                size: 1,
            },
            DbiEvent::Devices { items: vec![] },
        ];
        for event in noisy {
            assert_eq!(describe(&event), None, "{event:?}");
        }
    }

    #[test]
    fn meaningful_events_are_described() {
        assert_eq!(
            describe(&DbiEvent::FileDone {
                name: "game.nsz".into(),
                size: 42
            })
            .as_deref(),
            Some("sent game.nsz completely (42 bytes)")
        );
        assert_eq!(
            describe(&DbiEvent::Error {
                message: "boom".into()
            })
            .as_deref(),
            Some("ERROR boom")
        );
        assert_eq!(
            describe(&DbiEvent::Stopped {
                code: Some(1),
                expected: false
            })
            .as_deref(),
            Some("ERROR server stopped unexpectedly (code 1)")
        );
        assert_eq!(
            describe(&DbiEvent::Log {
                message: "rx REQUEST LIST size=0".into()
            })
            .as_deref(),
            Some("rx REQUEST LIST size=0")
        );
    }

    #[test]
    fn timestamp_is_utc_calendar_time() {
        assert_eq!(timestamp(UNIX_EPOCH), "1970-01-01 00:00:00Z");
        // 2026-12-13 06:39:21 UTC (the merge time of PR #2).
        let t = UNIX_EPOCH + Duration::from_secs(1_797_143_961);
        assert_eq!(timestamp(t), "2026-12-13 06:39:21Z");
        // Leap day.
        let leap = UNIX_EPOCH + Duration::from_secs(951_782_400);
        assert_eq!(timestamp(leap), "2000-02-29 00:00:00Z");
    }
}
