# Pasarela — feature log

Objective: build Pasarela v1, a macOS Tauri 2 app that serves files to a DBI console over USB through a headless Python adapter.
Branch: `feat/initial-app` · Delivery: ask-on-risk · Runners: `python3 -m unittest`, `cargo test`, `npm run build`.
Full specification: `../PASARELA.md` (sections referenced as §N).

## Specs

- S1 (§1, §3): Tauri 2 + Rust core + vanilla TS/Vite frontend with Tailwind CSS v4, and a headless Python adapter `dbi_server.py`. "la aplicaion tiene que tener una interface moderna y funcional con solo lo necesario."
- S2 (§2, §5): Adapter implements the DBI protocol (LIST, FILE_RANGE, EXIT; `0x057E:0x3000`; EP OUT `0x01` / IN `0x81`; header `<4sIII`), JSON-lines contract on stdin/stdout, validation before commit, recovery by reconnect, short USB timeouts for stop, EOF/quit shutdown, libusb explicit loading, `--check` mode.
- S3 (§4): File list rules — recursive folders, skip hidden, unique names `game (2).nsp`, duplicate path no-op, reject names with `\n`/`\r`, list frozen while server runs.
- S4 (§5 Detección, §6, §7): Device watcher `--watch` with states `ready` / `busy` / `wrong_mode`; "validemos los dispositivos que tengan acceso o estan conectados cuando se esta haciendo la seneccion."; never runs at the same time as the server.
- S5 (§6): Rust core — python discovery (venv first), child lifecycle (single instance, wait, stderr to log, session_id, kill on exit), Tauri commands table, minimal capabilities and CSP.
- S6 (§7): UI — status pill, devices panel, drop zone + Add files / Add folder, file list with lock while running, honest progress, Start/Stop rules, error states, collapsible log, environment banner. Tailwind v4 via `@tailwindcss/vite`.
- S7 (§9): Verification — Rust unit tests, Python fake-device tests, manual hardware checks, bundle from Finder.
- S8 (v1.0, L13): "para la vercion 1.0 arregla que anque este corriendo en build siempre vamos a guardar los logs en un archivo pequeno que no haga ruido y no sea muy pesado." Persistent log file also in release builds, quiet (no extra UI noise) and size-capped (rotation).
- S10 (L17, L18): "agrega un apatado de ayuda y agradecimiento donde salga la vercion tambien del app y para cualquer duda pon el link de git. no pongas mi correo ni nada comprometedor." + "agrega un menu bread crumbs para major experiencia y pueda regresar al inicio". Help page with app version, GitHub link for questions, thanks; breadcrumb back to Home.
- S11 (L20, L21): "corre una duditoria de seguridad, no queremos que por nuestra app se abra una brecha en la maquina que perjudique al usuario. y cambios npm por pnpm" + "ok corrije lo que se encotro y toma encuenta las recomendaciones de los agentes. al terminar pasale todo esto a un agente de codex para que nos haga una segunda revicion". Fix the confirmed audit finding, apply the agents' recommendations, then a Codex second review.
- S9 (final release, L13, revised L19): "entonces descartemos la opcion 2 y 3 mantengamos una instalacion liviana una ves instalada el app revisamos si estan todas las dependencias si estan procedemos normal si no mostramos el mensaje de lo que se necesita instalar para correr el app." Light app (nothing bundled or downloaded); on launch it checks the Mac and, if something is missing, shows exactly what (Homebrew, Python 3, libusb, pyusb) with only the needed commands, in order.

## Tasks

| ID  | Specs | Route  | Status | Evidence |
| --- | ----- | ------ | ------ | -------- |
| T1  | S1    | inline | done | scaffold; `npm run build` OK |
| T2  | S2    | inline | done | 26 unittest OK; `--check`/`--watch`/serve smoke on real libusb |
| T3  | S4    | inline | done | watcher tests; hardware check passed (L15) |
| T4  | S3    | inline | done | `files.rs` 10 tests |
| T5  | S5    | inline | done | 20 cargo tests, clippy clean; app launched in `tauri dev` and stopped with no orphans |
| T6  | S6    | inline | done | UI + mascot (see `mascot-interface.md`); folder picker fix |
| T7  | S7    | inline | done; icon in Finder/Dock pending user look | real console (L12, L15); `tauri build` → `.app` 13 MB + `.dmg` 8 MB, adhoc-signed, launched, no orphans (L16) |
| T8  | S8    | inline | done | `src-tauri/src/applog.rs`, 6 cargo tests; release bundle wrote `~/Library/Logs/dev.pasarela.app/pasarela.log` (L16) |
| T10 | S10   | inline | done | help page + breadcrumbs; links allowlisted in Rust (`links.rs`, 2 tests); `navigation.ts` 2 tests; headless render (L18) |
| T11 | S11   | inline | done | pnpm migration (4f1efce); audit run-1 (1 low confirmed, 8 hardening notes); fixes + tests in this commit; Codex review next (L21) |
| T9  | S9    | inline | done | `--check` reports every missing piece; Rust `install_plan` (8 tests); banner rendered headless (L19) |

## Log

- L1 (2026-12-12, user, original request): "necesito que me ayudes a platear una aplicacion de rust para mac. esta consiste en usar las librerias de python libusb python-tk pip3 install pyusb curl -LO https://raw.githubusercontent.com/rashevskyv/dbi/main/dbibackend python3 dbibackend la idea es hacer un aplicacion sensilla donde abra un puerto de trasferencia yo indique la carpeta o los archivos que quiero compartir. esto ya lo probe en mi maquina y hice los comandos desde la termninal y pude compartir un archivo pero la idea es compartir varios a otras maquinas o consolas externas que se conectan via usb-c a mi maquina. la aplicaion tiene que tener una interface moderna y funcional con solo lo necesario."
- L2 (2026-12-12, decisions): wrap Python (not native Rust); own headless adapter; Tauri 2; list frozen while running (v1).
- L3 (2026-12-12, user): "ok si ya estamos usando node. agreguemos intefaces con tailwindcss y validemos los dispositivos que tengan acceso o estan conectados cuando se esta haciendo la seneccion."
- L4 (2026-12-12, user): "ok inicia con el proyecto."
- L5 (2026-12-12, env): node 22.19, npm 10.9, python3 3.15 (Homebrew, arm64), libusb at `/opt/homebrew/lib/libusb-1.0.dylib`. Missing: Rust toolchain (cargo/rustc), pyusb. T4/T5 blocked until Rust is installed (needs user approval). Engram mirror pending (tools unavailable in this session).
- L6 (2026-12-12, progress): adapter + UI committed. Rust core and icons written but not compiled; waiting for user approval to install the Rust toolchain (rustup). Dev venv at `.venv` (gitignored) has pyusb; use `PASARELA_PYTHON=.venv/bin/python` in dev.
- L7 (2026-12-12, user): "deten el proyecto. si corre pero no me deja seleccionar toda una carpeta para compartir" — repro: user used the "Add files" button; that panel only accepts files. Fix: single "Add files or folders…" button backed by `pick_paths` (rfd `pick_files_or_folders`), tauri-plugin-dialog removed. Checks: npm build OK, clippy clean, cargo test 20 OK, unittest 26 OK. Manual check of the panel pending (user).
- L8 (2026-12-12, publish): public repo https://github.com/MiguelEspinalesChang/pasarela (GPL-3.0), history squashed into one initial commit, `develop` is the default branch, rulesets active on `main` and `develop` (status check `test` and some options still to add by the user). Spec copy synced to `odd/PASARELA.md`.
- L9 (2026-12-12, user): "ok haslos" — before hardware tests: (1) `PASARELA_DEBUG=1` / `npm run start:debug` logs every protocol header, range and ignored data to the Log panel; (2) ACK validation relaxed to magic-only, unexpected type logged as a warning (dbibackend never checks it). RED 5 failing -> GREEN: unittest 32, cargo 21, ui 10, build, clippy.
- L10 (2026-12-12, user): "corrije todo en esta misma rama" — Codex review fixes: (1) Start/Stop button disabled while "Starting…" (`src/controls.ts`, pure + tested); (2) `Adapter::stop` waits for the process to exit after kill and returns bool; `start_server` refuses if the watcher is still alive; (3) storage `OSError` during seek/read becomes a contextual error and a session reset instead of crashing the adapter. RED 3 -> GREEN: unittest 33, ui 17, cargo 21, build, clippy.
- L11 (2026-12-12, user, hardware test 1): flicker between mascot poses and a progress bar that kept restarting; `Disgaea_4.nsz` "no se transfirio corectamente". Cause: every 1 MiB range toggled `transferring`/`connected`, and the indeterminate bar was recreated on each render. Fix: transfer ends after 2 s without ranges (`src/transfer.ts`), determinate bar with %. Disgaea: the log shows every byte served (last range ends at file size); DBI aborted on the `.ncz` ("requires mode …") → file-side, not Pasarela.
- L12 (2026-12-13, user, hardware test 2): `Triangle_Strategy.nsz` installed correctly; mascot and bar OK. "agrega alertas en la app cuando se pase un archivo corectamente y verfica para ver si podemos hacer algo con esa falsa alarma." Done: adapter emits `file_done` when the served byte ranges cover the whole file (toast "sent", not "installed": DBI never reports install results); a USB error between requests is now a quiet disconnect (log line), mid-transfer errors stay errors. Checks: unittest 37, ui 21, cargo 21, tsc, build. Hardware check of the toast pending.
- L13 (2026-12-13, user): "manda un agente de codex que nos revise. tambien agrega un tarea que para la vercion 1.0 arregla que anque este corriendo en build siempre vamos a guardar los logs en un archivo pequeno que no haga ruido y no sea muy pesado. agrega una tarea que para la vercion final el instalador de silcone descargue y cargue todas las dependencias que necesitamos o informq al usuario lo que se requiere para que funcione." → T8, T9 added; Codex review of the uncommitted changes launched.
- L14 (2026-12-13, Codex review of uncommitted changes): 2 × P2, both verified in code and fixed. (1) `progress` did not refresh activity, so a range >2 s dropped the bar mid-transfer → `transferEnded(..., inFlight)` plus activity on each progress. (2) File % summed bytes per range, so repeated/overlapping reads could show 100% early → UI keeps merged spans (`addSpan`/`coveredBytes` in `src/transfer.ts`); footer "Sent" still counts all traffic. RED (missing helpers) → GREEN: ui 24, unittest 37, cargo 21, tsc, build.
- L15 (2026-12-13, user): "las pruebas con la consola pasaron. y la carpeta se compation bien. tacha esas tareas y continua con las demas" — hardware checks passed: "sent" toast, quiet idle disconnect, device watcher states (T3), whole-folder sharing (L7 fix). Next: native bundle (T7, mascot T5), T8 log file, `.atl/` ignored.
- L16 (2026-12-13, progress): native bundle built and launched from `target/release/bundle` (no orphan adapters on quit). Outside the dev `.venv`, Homebrew python3 lacks pyusb; the app falls back to `/usr/bin/python3` 3.9.6, which has it on this Mac — input for T9 (other Macs may have neither). T8: persistent log file in every build, `~/Library/Logs/dev.pasarela.app/pasarela.log`, 512 KB cap + one `.1` rotation (~1 MB max), only meaningful events (no range/progress/devices). No new dependencies. Tests were written together with the module (no separate RED run). Checks: cargo 27, clippy -D warnings, fmt, unittest 37, ui 24, build.
- L17 (2026-12-13, user): "has la opcion 1 aunque pese mas. trata de empaquetar todo lo mas que se pueda sin comprometer la instalacion. ademas antes de esa tarea agrega un apatado de ayuda y agradecimiento donde salga la vercion tambien del app y para cualquer duda pon el link de git. no pongas mi correo ni nada comprometedor."
- L18 (2026-12-13, user, mid-task): "agrega un menu bread crumbs para major experiencia y pueda regresar al inicio" — the app had a single screen, so help became its own page (was a modal) with `Home › Help & thanks`; Home, "Back to home" and Escape return. No personal data: only the public repo URL. Links open through `open_link` with a fixed allowlist (the webview never passes a URL); "Show log file" reveals the T8 log in Finder. Checks: ui 26, cargo 29, clippy -D warnings, tsc, build; rendered headless with a mocked Tauri API.
- L19 (2026-12-13, user): "has que el app evalue si ya estan todas las dependencias el la maquina entonces solo se instala el app." then "entonces descartemos la opcion 2 y 3 mantengamos una instalacion liviana una ves instalada el app revisamos si estan todas las dependencias si estan procedemos normal si no mostramos el mensaje de lo que se necesita instalar para correr el app." Also "dejalo como esta esta app no la vamos a publicar el app store" (Gatekeeper "Open Anyway" documented; no notarization). The bundled-runtime approach (CPython 3.13.18 + pyusb 1.3.1 + libusb 1.0.30 built for macOS 12, 44 MB app; independent verifier: no blockers) was dropped before commit; a backup patch was kept outside the repo. Findings worth keeping if it returns: Homebrew libusb targets `minos 26.0`, and the macOS 27 SDK exposes `pipe2` to libusb's configure. Implemented instead: `--check` lists every missing piece (`missing: [pyusb, libusb]`, not only the first error); Rust builds an install plan from what exists (python, libusb, Homebrew) in order Homebrew → Python 3 → libusb → pyusb; a fresh Homebrew on Apple Silicon is called by full path; the Python step warns to finish the installer window; the diagnosis also goes to the log file. Checks: unittest OK, cargo 37, clippy -D warnings, fmt, ui 26, tsc, build; banner rendered headless. `cargo clean` freed 6.8 GB (target is gitignored; tracked files are 13 MB).
- L20 (2026-12-13, user): "por ultimo corre una duditoria de seguridad, no queremos que por nuestra app se abra una brecha en la maquina que perjudique al usuario. y cambios npm por pnpm". pnpm: imported package-lock into pnpm-lock with identical versions, `packageManager: pnpm@11.1.2`, CI/dev/docs switched (commit 4f1efce). Audit (quick profile, report outside the repo in ~/security-audit-skill/pasarela/run-1): USB peer limited to the exact-name allowlist with bounds checked before RESPONSE; no DOM injection sink; strict CSP, core:default only; argv-only spawns; CI read-only. One low finding confirmed by an independent verifier: CR/LF/ESC from a USB peer's requested name or a crafted file name forged lines in pasarela.log. Deferred to a next pass: `--watch` mode and child-process lifecycle.
- L21 (2026-12-13, user): "ok corrije lo que se encotro y toma encuenta las recomendaciones de los agentes. al terminar pasale todo esto a un agente de codex para que nos haga una segunda revicion". Done:
  - the log escapes control characters and opens with O_NOFOLLOW;
  - names with any control character are rejected (Rust and Python);
  - non-UTF-8 paths are rejected;
  - symlinked files inside a picked folder that point outside it are skipped with a warning;
  - the adapter opens with O_NONBLOCK, then fstats and refuses non-regular files;
  - zero-size ranges are ignored and spans are capped at 1024 (adapter and UI; the hunter's harness went from 12.43 s to 0.27 s CPU for 16k requests);
  - python runs with `-E`. `-I` was rejected because /usr/bin/python3 has pyusb in user site-packages;
  - CI actions are pinned by SHA and pyusb is pinned to 1.3.1.

  Not done: restricting `add_paths` to picker/drop results. That is defense in depth with no reachable path (no webview injection sink), and binding drag-drop on the Rust side would race the JS drop handler. Left for the Codex review to weigh.
- L22 (2026-12-13, user): "toma encuenta lo que nos recomienda codex pero solo lo que nos puede interezar." Codex (read-only, on f382fd9) confirmed the log fix and the hardening. It raised one conditional medium issue: selection was bound to a path, so a swap by another local user plus a cooperating USB peer could serve another file. It also listed lifecycle hardening. Applied:
  - file identity (st_dev, st_ino) recorded by Rust and enforced by the adapter;
  - a lifecycle mutex serializing server/watcher start/stop;
  - a shutting_down barrier (no watcher restart on quit);
  - stop_server keeps the slot until exit is confirmed and reports failure;
  - has_exited no longer treats a try_wait error as an exit;
  - the stop deadline now starts before the quit write;
  - `--check` has a 15 s timeout and bounded output;
  - the raw fd is closed if fdopen fails;
  - the add_span comment is fixed.

  Skipped as not worth it for this app:
  - pip `--require-hashes` (an unreadable user hint; the version is pinned);
  - `add_paths` provenance binding (no reachable path; needs a drag-drop refactor);
  - skipping serial reads for non-0x3000 PIDs (no impact).

