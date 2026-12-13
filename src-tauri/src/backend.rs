//! Adapter child process: spawn, JSON-lines I/O, graceful stop and exit reporting.

use std::io::{self, BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Device {
    pub id: String,
    pub vid: String,
    pub pid: String,
    pub state: String,
    pub serial: Option<String>,
}

/// Events printed by `dbi_server.py`, plus `stopped` and `log` added by the core.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum DbiEvent {
    Ready {
        count: u64,
    },
    Waiting,
    Connected,
    List {
        count: u64,
    },
    Range {
        name: String,
        offset: u64,
        size: u64,
    },
    Progress {
        name: String,
        bytes: u64,
    },
    RangeDone {
        name: String,
        size: u64,
    },
    /// Every byte of the file has been served at least once in this session.
    FileDone {
        name: String,
        size: u64,
    },
    Disconnected,
    Exit,
    Error {
        message: String,
    },
    Fatal {
        message: String,
    },
    Devices {
        items: Vec<Device>,
    },
    Stopped {
        code: Option<i32>,
        expected: bool,
    },
    Log {
        message: String,
    },
}

/// Lines that are not valid events are kept as log lines instead of being lost.
pub fn parse_line(line: &str) -> DbiEvent {
    serde_json::from_str(line).unwrap_or_else(|_| DbiEvent::Log {
        message: line.to_string(),
    })
}

pub enum Output {
    Event(DbiEvent),
    Stderr(String),
}

pub struct Adapter {
    child: Arc<Mutex<Child>>,
    stdin: Mutex<Option<ChildStdin>>,
    stopping: Arc<AtomicBool>,
}

impl Adapter {
    /// Spawns `python script args...`. `on_output` gets every stdout event and stderr line;
    /// `on_exit(code, expected)` runs once after stdout closes and the process is reaped.
    pub fn spawn<F, X>(
        python: &Path,
        script: &Path,
        args: &[&str],
        on_output: F,
        on_exit: X,
    ) -> io::Result<Self>
    where
        F: Fn(Output) + Send + Sync + 'static,
        X: FnOnce(Option<i32>, bool) + Send + 'static,
    {
        let mut child = crate::python::adapter_command(python, script)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let stdin = child.stdin.take();
        let stdout = child.stdout.take().expect("stdout is piped");
        let stderr = child.stderr.take().expect("stderr is piped");

        let child = Arc::new(Mutex::new(child));
        let stopping = Arc::new(AtomicBool::new(false));
        let on_output = Arc::new(on_output);

        {
            let on_output = on_output.clone();
            thread::spawn(move || {
                for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                    on_output(Output::Stderr(line));
                }
            });
        }
        {
            let child = child.clone();
            let stopping = stopping.clone();
            thread::spawn(move || {
                for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                    if !line.trim().is_empty() {
                        on_output(Output::Event(parse_line(&line)));
                    }
                }
                let code = reap(&child);
                on_exit(code, stopping.load(Ordering::SeqCst));
            });
        }

        Ok(Self {
            child,
            stdin: Mutex::new(stdin),
            stopping,
        })
    }

    /// Sends one JSON line to the adapter's stdin.
    pub fn send(&self, line: &str) -> io::Result<()> {
        let mut guard = self.stdin.lock().unwrap();
        let stdin = guard
            .as_mut()
            .ok_or_else(|| io::Error::new(io::ErrorKind::BrokenPipe, "adapter stdin is closed"))?;
        stdin.write_all(line.as_bytes())?;
        stdin.write_all(b"\n")?;
        stdin.flush()
    }

    /// Asks the adapter to quit (command + EOF), then kills it after `grace`.
    /// Returns true once the process has exited; false if it is still alive after the kill.
    pub fn stop(&self, grace: Duration) -> bool {
        // The deadline starts before the quit message, so the kill always comes on time.
        let deadline = Instant::now() + grace;
        self.stopping.store(true, Ordering::SeqCst);
        let _ = self.send(r#"{"cmd":"quit"}"#);
        self.stdin.lock().unwrap().take();
        let mut killed = false;
        loop {
            if self.has_exited() {
                return true;
            }
            let now = Instant::now();
            if !killed && now >= deadline {
                let _ = self.child.lock().unwrap().kill();
                killed = true;
            } else if killed && now >= deadline + KILL_WAIT {
                return false;
            }
            thread::sleep(Duration::from_millis(20));
        }
    }

    /// True once the process has exited (it may not be reaped by the reader yet).
    /// A failed status query is not proof of exit.
    pub fn has_exited(&self) -> bool {
        matches!(self.child.lock().unwrap().try_wait(), Ok(Some(_)))
    }

    /// Immediate kill, used on app exit.
    pub fn kill(&self) {
        self.stopping.store(true, Ordering::SeqCst);
        let _ = self.child.lock().unwrap().kill();
    }
}

/// How long `stop` waits for the process to die after the kill signal.
const KILL_WAIT: Duration = Duration::from_secs(2);

/// Polls for exit without holding the lock, so `stop`/`kill` can still reach the child.
fn reap(child: &Mutex<Child>) -> Option<i32> {
    loop {
        match child.lock().unwrap().try_wait() {
            Ok(Some(status)) => return status.code(),
            Ok(None) => {}
            Err(_) => return None,
        }
        thread::sleep(Duration::from_millis(50));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn parses_adapter_events() {
        assert_eq!(parse_line(r#"{"event":"waiting"}"#), DbiEvent::Waiting);
        assert_eq!(
            parse_line(r#"{"event":"range","name":"game.nsp","offset":0,"size":1048576}"#),
            DbiEvent::Range {
                name: "game.nsp".into(),
                offset: 0,
                size: 1_048_576
            }
        );
        assert_eq!(
            parse_line(r#"{"event":"range_done","name":"a","size":3}"#),
            DbiEvent::RangeDone {
                name: "a".into(),
                size: 3
            }
        );
        assert_eq!(
            parse_line(r#"{"event":"file_done","name":"game.nsz","size":42}"#),
            DbiEvent::FileDone {
                name: "game.nsz".into(),
                size: 42
            }
        );
        assert_eq!(
            parse_line(
                r#"{"event":"devices","items":[{"id":"1-3","vid":"057e","pid":"3000","state":"ready","serial":null}]}"#
            ),
            DbiEvent::Devices {
                items: vec![Device {
                    id: "1-3".into(),
                    vid: "057e".into(),
                    pid: "3000".into(),
                    state: "ready".into(),
                    serial: None
                }]
            }
        );
    }

    #[test]
    fn adapter_log_events_reach_the_ui_as_log() {
        assert_eq!(
            parse_line(r#"{"event":"log","message":"rx REQUEST LIST size=0"}"#),
            DbiEvent::Log {
                message: "rx REQUEST LIST size=0".into()
            }
        );
    }

    #[test]
    fn unknown_lines_become_log_events() {
        assert_eq!(
            parse_line("hello"),
            DbiEvent::Log {
                message: "hello".into()
            }
        );
        assert_eq!(
            parse_line(r#"{"event":"mystery"}"#),
            DbiEvent::Log {
                message: r#"{"event":"mystery"}"#.into()
            }
        );
    }

    #[test]
    fn events_serialize_with_event_tag() {
        let json = serde_json::to_value(DbiEvent::Stopped {
            code: Some(0),
            expected: true,
        })
        .unwrap();
        assert_eq!(
            json,
            serde_json::json!({"event": "stopped", "code": 0, "expected": true})
        );
    }

    /// Spawns a tiny Python script standing in for the adapter.
    type Spawned = (
        Adapter,
        mpsc::Receiver<String>,
        mpsc::Receiver<(Option<i32>, bool)>,
        tempfile::TempDir,
    );

    fn spawn_script(source: &str) -> Spawned {
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("fake.py");
        std::fs::write(&script, source).unwrap();
        let (out_tx, out_rx) = mpsc::channel();
        let (exit_tx, exit_rx) = mpsc::channel();
        let out_tx = Mutex::new(out_tx);
        let adapter = Adapter::spawn(
            Path::new("python3"),
            &script,
            &[],
            move |output| {
                let text = match output {
                    Output::Event(event) => serde_json::to_string(&event).unwrap(),
                    Output::Stderr(line) => format!("stderr:{line}"),
                };
                out_tx.lock().unwrap().send(text).unwrap();
            },
            move |code, expected| exit_tx.send((code, expected)).unwrap(),
        )
        .unwrap();
        (adapter, out_rx, exit_rx, dir)
    }

    #[test]
    fn adapter_ignores_python_environment_variables() {
        // PYTHONPATH / PYTHONSTARTUP from the user's environment must not change the adapter.
        let (_adapter, out, _exit, _dir) = spawn_script(
            "import sys, json\n\
             print(json.dumps({'event': 'log', 'message': str(sys.flags.ignore_environment)}), flush=True)\n",
        );
        assert_eq!(
            out.recv_timeout(Duration::from_secs(5)).unwrap(),
            r#"{"event":"log","message":"1"}"#
        );
    }

    #[test]
    fn stop_sends_quit_and_reports_expected_exit() {
        let (adapter, out, exit, _dir) = spawn_script(
            "import sys, json\n\
             print(json.dumps({'event': 'waiting'}), flush=True)\n\
             for line in sys.stdin:\n    pass\n",
        );
        assert_eq!(
            out.recv_timeout(Duration::from_secs(5)).unwrap(),
            r#"{"event":"waiting"}"#
        );

        adapter.stop(Duration::from_secs(2));

        let (code, expected) = exit.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(code, Some(0));
        assert!(expected);
    }

    #[test]
    fn stop_kills_an_adapter_that_ignores_quit() {
        let (adapter, _out, exit, _dir) =
            spawn_script("import time\nwhile True:\n    time.sleep(1)\n");

        assert!(adapter.stop(Duration::from_millis(200)));
        // The handoff to the server relies on the process being gone when stop returns.
        assert!(adapter.has_exited());

        let (code, expected) = exit.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(code, None); // killed by signal
        assert!(expected);
    }

    #[test]
    fn crash_is_reported_as_unexpected_with_stderr() {
        let (_adapter, out, exit, _dir) =
            spawn_script("import sys\nsys.stderr.write('boom\\n')\nsys.exit(3)\n");

        let (code, expected) = exit.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(code, Some(3));
        assert!(!expected);
        assert_eq!(
            out.recv_timeout(Duration::from_secs(5)).unwrap(),
            "stderr:boom"
        );
    }
}
