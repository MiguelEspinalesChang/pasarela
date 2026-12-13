//! Locates a python3 that can import pyusb and load libusb.
//! GUI apps on macOS do not inherit the shell PATH, so candidates are explicit.

use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};

pub const INSTALL_HINT: &str = "brew install libusb\n\
python3 -m venv ~/Library/Application\\ Support/Pasarela/venv\n\
~/Library/Application\\ Support/Pasarela/venv/bin/pip install pyusb";

#[derive(Debug, Clone)]
pub struct PythonEnv {
    pub python: PathBuf,
    pub version: String,
}

/// Result of `check_environment`, as sent to the UI.
#[derive(Debug, Clone, Serialize)]
pub struct EnvStatus {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub python: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
}

#[derive(Debug, Deserialize)]
struct CheckOutput {
    ok: bool,
    python: Option<String>,
    message: Option<String>,
}

/// `PASARELA_PYTHON` (developer override), the app venv, then Homebrew and system python.
pub fn candidates() -> Vec<PathBuf> {
    let mut list = Vec::new();
    if let Some(custom) = env::var_os("PASARELA_PYTHON") {
        list.push(PathBuf::from(custom));
    }
    if let Some(home) = env::var_os("HOME") {
        list.push(
            PathBuf::from(home).join("Library/Application Support/Pasarela/venv/bin/python3"),
        );
    }
    list.extend(
        [
            "/opt/homebrew/bin/python3",
            "/usr/local/bin/python3",
            "/usr/bin/python3",
        ]
        .into_iter()
        .map(PathBuf::from),
    );
    list
}

/// Runs `dbi_server.py --check` with each candidate and returns the first that works.
pub fn detect(script: &Path) -> Result<PythonEnv, String> {
    let mut last_error = String::from("python3 was not found");
    for python in candidates() {
        if !python.exists() {
            continue;
        }
        match run_check(&python, script) {
            Ok(version) => return Ok(PythonEnv { python, version }),
            Err(err) => last_error = format!("{}: {err}", python.display()),
        }
    }
    Err(last_error)
}

fn run_check(python: &Path, script: &Path) -> Result<String, String> {
    let output = Command::new(python)
        .arg(script)
        .arg("--check")
        .output()
        .map_err(|err| err.to_string())?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    parse_check(stdout.lines().last().unwrap_or_default())
}

fn parse_check(line: &str) -> Result<String, String> {
    let parsed: CheckOutput =
        serde_json::from_str(line).map_err(|_| "unexpected output from --check".to_string())?;
    if parsed.ok {
        Ok(parsed.python.unwrap_or_else(|| "unknown".into()))
    } else {
        Err(parsed.message.unwrap_or_else(|| "check failed".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_successful_check() {
        let line = r#"{"ok": true, "python": "3.15.2", "arch": "arm64", "libusb": "/opt/homebrew/lib/libusb-1.0.dylib"}"#;
        assert_eq!(parse_check(line).unwrap(), "3.15.2");
    }

    #[test]
    fn parses_failed_check_message() {
        let line = r#"{"ok": false, "message": "pyusb is not installed (pip install pyusb)"}"#;
        assert_eq!(
            parse_check(line).unwrap_err(),
            "pyusb is not installed (pip install pyusb)"
        );
    }

    #[test]
    fn rejects_garbage() {
        assert!(parse_check("Traceback (most recent call last):").is_err());
    }

    #[test]
    fn venv_comes_before_system_pythons() {
        let list = candidates();
        let venv = list
            .iter()
            .position(|p| p.ends_with("Pasarela/venv/bin/python3"));
        let brew = list
            .iter()
            .position(|p| p == Path::new("/opt/homebrew/bin/python3"));
        assert!(venv.unwrap() < brew.unwrap());
    }
}
