//! Locates a python3 that can import pyusb and load libusb.
//! GUI apps on macOS do not inherit the shell PATH, so candidates are explicit.

use std::env;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

const HOMEBREW_INSTALL: &str = "/bin/bash -c \"$(curl -fsSL https://raw.githubusercontent.com/Homebrew/install/HEAD/install.sh)\"";
const PYTHON_INSTALL: &str = "xcode-select --install";
const LIBUSB_INSTALL: &str = "brew install libusb";
/// Right after installing Homebrew on Apple Silicon, `brew` is not on PATH yet.
const LIBUSB_INSTALL_FRESH_BREW: &str = if cfg!(target_arch = "aarch64") {
    "/opt/homebrew/bin/brew install libusb"
} else {
    LIBUSB_INSTALL
};
const PYUSB_INSTALL: &str = "python3 -m venv ~/Library/Application\\ Support/Pasarela/venv\n\
~/Library/Application\\ Support/Pasarela/venv/bin/pip install pyusb==1.3.1";

const BREW_PATHS: [&str; 2] = ["/opt/homebrew/bin/brew", "/usr/local/bin/brew"];
const LIBUSB_PATHS: [&str; 2] = [
    "/opt/homebrew/lib/libusb-1.0.dylib",
    "/usr/local/lib/libusb-1.0.dylib",
];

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
    /// What to install, in install order (e.g. `["libusb", "pyusb"]`).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub missing: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct CheckOutput {
    ok: bool,
    python: Option<String>,
    message: Option<String>,
    #[serde(default)]
    missing: Vec<String>,
}

/// A python that ran `--check` but is not usable.
#[derive(Debug, Clone, PartialEq)]
pub struct CheckFailure {
    pub message: String,
    /// Requirements the adapter reported missing (`pyusb`, `libusb`); empty if unknown.
    pub missing: Vec<String>,
}

/// What exists on this Mac, as far as the app can tell.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub python: bool,
    pub libusb: bool,
    pub homebrew: bool,
}

/// Only the steps this Mac needs, in the order they must run.
#[derive(Debug, Clone, PartialEq)]
pub struct InstallPlan {
    pub missing: Vec<String>,
    /// Numbered shell commands, ready to copy.
    pub hint: String,
}

/// Why no usable python was found, with the plan to fix it.
#[derive(Debug, Clone, PartialEq)]
pub struct Diagnosis {
    pub message: String,
    pub plan: InstallPlan,
}

/// Builds the install steps from what is present and what the best python reported missing.
pub fn install_plan(found: &Found, reported: &[String]) -> InstallPlan {
    let reported_has = |item: &str| reported.iter().any(|m| m == item);
    let needs_python = !found.python;
    let needs_libusb = !found.libusb || reported_has("libusb");
    // A new python never has pyusb; an unknown failure is treated as pyusb missing too.
    let needs_pyusb = needs_python || reported_has("pyusb") || reported.is_empty();
    let needs_homebrew = needs_libusb && !found.homebrew;

    // (name, note shown after the name, command)
    let mut steps: Vec<(&str, &str, &str)> = Vec::new();
    if needs_homebrew {
        steps.push(("Homebrew", "", HOMEBREW_INSTALL));
    }
    if needs_python {
        // xcode-select only opens an installer window and returns immediately.
        steps.push((
            "Python 3",
            " (finish the installer window before the next step)",
            PYTHON_INSTALL,
        ));
    }
    if needs_libusb {
        let command = if needs_homebrew {
            LIBUSB_INSTALL_FRESH_BREW
        } else {
            LIBUSB_INSTALL
        };
        steps.push(("libusb", "", command));
    }
    if needs_pyusb {
        steps.push(("pyusb", "", PYUSB_INSTALL));
    }
    let hint = steps
        .iter()
        .enumerate()
        .map(|(i, (name, note, command))| format!("# {}. {name}{note}\n{command}", i + 1))
        .collect::<Vec<_>>()
        .join("\n\n");
    InstallPlan {
        missing: steps.iter().map(|(name, _, _)| name.to_string()).collect(),
        hint,
    }
}

fn any_exists(paths: &[&str]) -> bool {
    paths.iter().any(|p| Path::new(p).exists())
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
/// Otherwise reports what is missing, based on the python closest to working.
pub fn detect(script: &Path) -> Result<PythonEnv, Diagnosis> {
    let mut python_found = false;
    let mut best: Option<(PathBuf, CheckFailure)> = None;
    for python in candidates() {
        if !python.exists() {
            continue;
        }
        python_found = true;
        match run_check(&python, script, CHECK_TIMEOUT) {
            Ok(version) => return Ok(PythonEnv { python, version }),
            Err(failure) => {
                // Fewest known gaps wins; an unknown failure (empty list) ranks last.
                let rank = |f: &CheckFailure| match f.missing.len() {
                    0 => usize::MAX,
                    n => n,
                };
                if best.as_ref().is_none_or(|(_, b)| rank(&failure) < rank(b)) {
                    best = Some((python, failure));
                }
            }
        }
    }

    let (message, reported) = match &best {
        Some((python, failure)) => (
            format!("{}: {}", python.display(), failure.message),
            failure.missing.clone(),
        ),
        None => ("python3 was not found".to_string(), Vec::new()),
    };
    let found = Found {
        python: python_found,
        // Without a python the adapter cannot check libusb: look for the file instead.
        libusb: if best.is_some() {
            !reported.iter().any(|m| m == "libusb")
        } else {
            any_exists(&LIBUSB_PATHS)
        },
        homebrew: any_exists(&BREW_PATHS),
    };
    Err(Diagnosis {
        message,
        plan: install_plan(&found, &reported),
    })
}

/// `python -E script`: `-E` ignores PYTHONPATH, PYTHONSTARTUP and the other `PYTHON*`
/// variables, so the user's shell environment cannot change what the bundled adapter runs.
/// (`-I` would also hide user site-packages, where `pip install --user pyusb` puts pyusb.)
pub fn adapter_command(python: &Path, script: &Path) -> Command {
    let mut command = Command::new(python);
    command.arg("-E").arg(script);
    command
}

/// A broken interpreter or a startup hook must not freeze the environment check.
const CHECK_TIMEOUT: Duration = Duration::from_secs(15);

fn run_check(python: &Path, script: &Path, timeout: Duration) -> Result<String, CheckFailure> {
    let failure = |message: String| CheckFailure {
        message,
        missing: Vec::new(),
    };
    let mut child = adapter_command(python, script)
        .arg("--check")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|err| failure(err.to_string()))?;
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(failure(format!(
                    "did not answer within {} s",
                    timeout.as_secs_f32()
                )));
            }
        }
    }
    // --check prints one short JSON line; never read more than a pipe's worth.
    let mut stdout = Vec::new();
    if let Some(out) = child.stdout.take() {
        let _ = out.take(64 * 1024).read_to_end(&mut stdout);
    }
    let stdout = String::from_utf8_lossy(&stdout);
    parse_check(stdout.lines().last().unwrap_or_default())
}

fn parse_check(line: &str) -> Result<String, CheckFailure> {
    let parsed: CheckOutput = serde_json::from_str(line).map_err(|_| CheckFailure {
        message: "unexpected output from --check".to_string(),
        missing: Vec::new(),
    })?;
    if parsed.ok {
        Ok(parsed.python.unwrap_or_else(|| "unknown".into()))
    } else {
        Err(CheckFailure {
            message: parsed.message.unwrap_or_else(|| "check failed".into()),
            missing: parsed.missing,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hanging_interpreter_times_out_instead_of_blocking_the_app() {
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("hang.py");
        std::fs::write(&script, "import time\ntime.sleep(30)\n").unwrap();

        let started = std::time::Instant::now();
        let failure =
            run_check(Path::new("python3"), &script, Duration::from_millis(500)).unwrap_err();

        assert!(started.elapsed() < Duration::from_secs(5));
        assert!(
            failure.message.contains("did not answer"),
            "{}",
            failure.message
        );
    }

    #[test]
    fn parses_successful_check() {
        let line = r#"{"ok": true, "python": "3.15.2", "arch": "arm64", "libusb": "/opt/homebrew/lib/libusb-1.0.dylib"}"#;
        assert_eq!(parse_check(line).unwrap(), "3.15.2");
    }

    #[test]
    fn parses_failed_check_message() {
        let line = r#"{"ok": false, "message": "pyusb is not installed (pip install pyusb)"}"#;
        assert_eq!(
            parse_check(line).unwrap_err().message,
            "pyusb is not installed (pip install pyusb)"
        );
    }

    #[test]
    fn parses_every_missing_requirement() {
        let line =
            r#"{"ok": false, "missing": ["pyusb", "libusb"], "message": "Missing: pyusb, libusb"}"#;
        assert_eq!(parse_check(line).unwrap_err().missing, ["pyusb", "libusb"]);
    }

    fn missing(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn only_pyusb_missing_asks_only_for_pyusb() {
        let plan = install_plan(
            &Found {
                python: true,
                libusb: true,
                homebrew: true,
            },
            &missing(&["pyusb"]),
        );
        assert_eq!(plan.missing, ["pyusb"]);
        assert!(plan.hint.starts_with("# 1. pyusb"), "{}", plan.hint);
        assert!(plan.hint.contains("venv/bin/pip install pyusb"));
        assert!(!plan.hint.contains("brew install"));
    }

    #[test]
    fn libusb_without_homebrew_installs_homebrew_first() {
        let found = Found {
            python: true,
            libusb: false,
            homebrew: false,
        };
        let plan = install_plan(&found, &missing(&["pyusb", "libusb"]));
        assert_eq!(plan.missing, ["Homebrew", "libusb", "pyusb"]);
        let brew = plan.hint.find("# 1. Homebrew").unwrap();
        let libusb = plan.hint.find("# 2. libusb").unwrap();
        let pyusb = plan.hint.find("# 3. pyusb").unwrap();
        assert!(brew < libusb && libusb < pyusb, "{}", plan.hint);
    }

    #[cfg(target_arch = "aarch64")]
    #[test]
    fn fresh_homebrew_is_called_by_full_path() {
        // A just-installed Homebrew is not on PATH in the same Terminal session.
        let plan = install_plan(
            &Found {
                python: true,
                libusb: false,
                homebrew: false,
            },
            &missing(&["libusb"]),
        );
        assert!(
            plan.hint.contains("/opt/homebrew/bin/brew install libusb"),
            "{}",
            plan.hint
        );
    }

    #[test]
    fn existing_homebrew_uses_plain_brew() {
        let plan = install_plan(
            &Found {
                python: true,
                libusb: false,
                homebrew: true,
            },
            &missing(&["libusb"]),
        );
        assert!(plan.hint.contains("\nbrew install libusb"), "{}", plan.hint);
    }

    #[test]
    fn python_step_says_to_finish_the_installer_first() {
        let plan = install_plan(
            &Found {
                python: false,
                libusb: true,
                homebrew: true,
            },
            &[],
        );
        assert!(
            plan.hint
                .contains("# 1. Python 3 (finish the installer window before the next step)"),
            "{}",
            plan.hint
        );
    }

    #[test]
    fn no_python_installs_python_then_pyusb() {
        // Without python nothing could be checked: libusb comes from the filesystem probe.
        let plan = install_plan(
            &Found {
                python: false,
                libusb: true,
                homebrew: true,
            },
            &[],
        );
        assert_eq!(plan.missing, ["Python 3", "pyusb"]);
        assert!(plan.hint.contains("xcode-select --install"));
    }

    #[test]
    fn nothing_installed_lists_everything_in_order() {
        let plan = install_plan(
            &Found {
                python: false,
                libusb: false,
                homebrew: false,
            },
            &[],
        );
        assert_eq!(plan.missing, ["Homebrew", "Python 3", "libusb", "pyusb"]);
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
