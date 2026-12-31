# MTP explorer — feature log

Objective: prototype a wired MTP explorer for the console's SD card with `mtp-rs`, in its own tab, without touching DBIbackend.
Branch: `feat/mtp-explorer` · Delivery: ask-on-risk · Runners: `cargo test`, `pnpm build`, `pnpm test:ui`.
Plan: `../MTP-EXPLORER.md`.

## Specs

- S1 (L1): "ok agamos la prueba solo por cable mtp-rs." Wired MTP only, using the `mtp-rs` crate.
- S2 (L1): "has un MD de plan" — plan document `odd/MTP-EXPLORER.md`.
- S3 (L1): "has cambios en la interface del menu para que tengamos los 2 protocolos separados para no romper lo que ya tenemos." Two separate tabs (DBIbackend install / MTP browse); existing DBIbackend behavior unchanged.

## Tasks

| ID | Specs | Route  | Status | Evidence |
| -- | ----- | ------ | ------ | -------- |
| T1 | S2    | inline | done   | `odd/MTP-EXPLORER.md` |
| T2 | S3    | inline | todo   | |
| T3 | S1    | inline | todo   | |
| T4 | S1    | manual | todo   | hardware check by the user |

Routes: inline, no writer trigger (one person, sequential, ~500 lines). Risk: item 5 (new dependency `mtp-rs`).

## Log

- L1 (2026-12-31): "ok agamos la prueba solo por cable mtp-rs. has un MD de plan y has cambios en la interface del menu para que tengamos los 2 protocolos separados para no romper lo que ya tenemos."
- L2: Research (same day): DBI README — MTP responder over USB, FTP on ports 5000/6000; `mtp-rs` README — macOS `ptpcamerad` claims MTP devices, `Error::is_exclusive_access()` detects it. Watcher (`dbi_server.py` `classify_device`) only claims PID `0x3000`, so it does not interfere with MTP.
