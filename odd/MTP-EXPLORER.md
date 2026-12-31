# MTP explorer — plan

Goal: let Pasarela open the console's SD card from the Mac, the way Windows Explorer does,
through DBI's **Start MTP connection** over USB-C. Wired only: no FTP or Wi-Fi.

This is a prototype. Its first question is whether a Mac app can own the MTP device at all
(see Risk 1). Everything else depends on that answer.

## Why MTP and why `mtp-rs`

- DBI ships an MTP responder (main menu → *Start MTP connection*, hotkey **X**). It exposes the
  SD card, internal memory, installed games and saves as MTP storages.
- Windows speaks MTP natively, which is why it "just works" there. macOS does not.
- [`mtp-rs`](https://crates.io/crates/mtp-rs) is a pure-Rust, async MTP client built on `nusb`:
  no libmtp, no libusb, no C toolchain. It fits the Tauri Rust core directly.
- Rejected: `libmtp-rs` (alpha, last release 2020, needs libmtp from Homebrew).
- Rejected for now: DBI's FTP server (Wi-Fi only; the user asked for cable only).

## Ground rules

1. **Do not break DBIbackend.** The existing *Install* flow (Python adapter, watcher, server)
   is untouched. MTP lives in its own Rust module (`src-tauri/src/mtp.rs`), its own state
   and its own commands.
2. **Two protocols, two tabs.** The header gets a tab bar: *Install (DBIbackend)* and
   *Browse SD (MTP)*. The footer (Start, speed, sent) belongs to Install only.
3. **No USB conflict.** The Python watcher only claims the device when its PID is `0x3000`
   (DBIbackend). In MTP mode the console reports another PID, so the watcher leaves it alone.
4. **The user decides** about `ptpcamerad`. Pasarela never kills system processes on its own.

## Risks

| # | Risk | Mitigation |
|---|------|------------|
| 1 | macOS `ptpcamerad` grabs MTP/PTP devices on connect, so other apps get *exclusive access* errors. | Detect it with `Error::is_exclusive_access()` and show the user the commands to run (quit Image Capture / Android File Transfer, `killall ptpcamerad`). Verify on real hardware. |
| 2 | Users report DBI MTP dropping on Macs after ~1 s (the Mac charges from the console). | Test with different cables/ports; log every connect/disconnect. |
| 3 | `mtp-rs` is pre-1.0; minors may break. | Pin `0.43` and keep the MTP code in one module. |
| 4 | Storage and object handles are `u64`; JS numbers lose precision above 2^53. | Send handles to the UI as strings. |
| 5 | The Python watcher used to read the serial of any console-vendor device on every scan. | Fixed: it claims and reads only a console in DBIbackend mode (`device_item` in `dbi_server.py`). |
| 6 | **Accepted risk (upstream):** `mtp-rs` buffers one data container up to the length the device declares (~4 GB max), so a malicious USB device could exhaust memory. | Needs physical access with a fake device. Report upstream to `mtp-rs`; revisit before a stable release. |
| 7 | Slow or huge folders could block the app. | Listings stop at 2,000 entries and after 30 s, can be cancelled by Disconnect, and the UI says when a list is partial. |
| 8 | Second audit (Codex): replace deleted the old file before the new one had its name; an open Replace question could apply to another folder; Delete stayed armed when the selection grew; handles from another volume skipped the read-only check; Disconnect was ignored while busy; a failed refresh left a stale screen; download could replace a file created meanwhile. | Fixed with tests: backup-rename swap with rollback, answers bound to connection + volume + folder, disarm on selection change, `storage_id` checked before every change, cancel-then-disconnect, refresh errors surface, hard-link publish that never replaces. |
| 9 | Download folders could be swapped for a link by another program running as the same user, between our check and the write. | Narrowed (new folders made one by one, links refused on the way) and accepted: such a program can already write anywhere the user can. A full fix needs descriptor-relative file APIs. |

## Phases

### Phase 1 — Prototype: connect and browse (this branch)

- [x] Plan document (this file).
- [x] UI: tab bar with the two protocols; Install view unchanged.
- [x] Rust: `mtp_connect`, `mtp_list`, `mtp_disconnect` commands with `mtp-rs`.
- [x] UI: Browse view — connect, pick a storage, open folders, go up, see sizes.
- [x] Friendly error for exclusive access (`ptpcamerad`).
- [x] Codex audit fixes: bounded and cancellable listings, partial-list warning, `CloseSession` on failed connect and on quit, watcher leaves MTP consoles alone, tab focus.
- [ ] **Hardware check on the real console** (the go/no-go for the whole feature).

### Phase 2 — Transfers (after a successful hardware check)

- Download a file or folder from the console to the Mac, with progress.
- Upload files from the Mac (drag and drop onto the open folder), with progress.
- Create folder, delete, rename.

### Phase 3 — Polish

- Hot-plug: refresh automatically when the console connects or disconnects.
- Remember the last open folder per storage.
- Help page: how to start MTP in DBI and how to deal with `ptpcamerad`.

## How to test Phase 1

1. `pnpm start`.
2. On the console: DBI → **Start MTP connection**. Connect the USB-C cable.
3. In Pasarela: **Browse SD (MTP)** tab → **Connect**.
4. Expected: the storages appear (SD card, NAND, …); opening `1: SD Card` lists its folders.
5. If you get the *another app is using the console* message, run the commands it shows and
   press **Connect** again. Write down which one was needed.
