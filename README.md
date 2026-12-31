<p align="center">
  <img src="public/mascot/pasarela-welcome.png" alt="Pasarela mascot" width="160" />
</p>

<h1 align="center">Pasarela</h1>

<p align="center">
  A community-made macOS app to send files to a console running <a href="https://github.com/rashevskyv/dbi">DBI</a> over USB-C, and to browse and manage its SD card from your Mac.<br/>
  <em>Pasarela</em> is Spanish for "footbridge": a bridge between your Mac and your console.
</p>

---

## Why

DBI's official USB backend (`dbibackend`) is a Python script with a Tk window. On macOS, it works from the terminal, but it is awkward when you want to send many files. Pasarela is a **community project** that gives Mac users a simple, native-feeling alternative:

- Pick files or whole folders (recursively) and press **Start**.
- See which consoles are connected and whether they are ready, before you start.
- Watch real transfer traffic and speed, without invented percentages.
- The app reconnects on its own when the cable is unplugged and plugged back in.
- Browse the console's SD card like a folder: copy files both ways, move, rename, delete and search, all over the same cable.

> Pasarela is not affiliated with DBI's author or with any console manufacturer. Use it only with content you are legally allowed to use.

## Features

| | |
|---|---|
| 🗂 **Two modes, two tabs** | **Install** sends files to DBI's installer (DBIbackend). **Browse SD** opens the console's storage with DBI's MTP responder. The tabs are independent, so browsing never touches an install in progress. |
| 📁 **Files and folders** | A single native picker for files *and* folders, or drag and drop onto the window. Folders are added recursively, hidden files are skipped, and duplicate names get a unique suffix such as `game (2).nsp`. |
| 🔌 **Device check** | Each connected console is labeled **Ready**, **In use by another app** or **Open DBI → Run DBIbackend**. |
| 💾 **File manager** | In Browse SD: copy from and to the Mac (picker or drag and drop from Finder), cut and paste, rename (F2), delete with a two-step confirm, filter the open folder and search the whole volume. A volume menu lists every storage the console offers and opens the largest one. |
| 🛡 **Safe by default** | Existing files are never overwritten unless you choose **Replace**, and a replace keeps the original until the new copy is complete. Read-only volumes stay read-only, names from the console never leave the Mac folder you chose, and every copy can be cancelled. |
| 📊 **Honest progress** | Shows the bytes actually sent per file, the speed and the total. |
| 🔁 **Robust protocol** | Validates every request before answering, recovers from broken transfers and stops cleanly. |
| 🎀 **Mascot** | Pasarela, the mascot, reacts to the real app state: welcome, connecting, sharing or error. |
| 🌓 **Native look** | Light and dark mode, keyboard focus and reduced-motion support. |

## Requirements

- macOS 12 or later (Apple Silicon or Intel)
- DBI on the console, with a USB-C cable
- For the **Install** tab only: [Homebrew](https://brew.sh), Python 3 with `pyusb`, and `libusb`. **Browse SD** needs nothing extra.

```sh
brew install libusb
python3 -m venv ~/Library/Application\ Support/Pasarela/venv
~/Library/Application\ Support/Pasarela/venv/bin/pip install pyusb==1.3.1
```

Pasarela looks for Python in that virtual environment first, then in the Homebrew and system locations. The app stays small: it does not bundle or download any of these. When it opens, it checks the Mac. If everything is there, it starts normally. If something is missing, it lists exactly what (Homebrew, Python 3, libusb or pyusb) and shows only the commands this Mac needs, in order, ready to copy.

## Usage

### Install (DBIbackend)

1. On the console, open **DBI** and choose **Run DBIbackend**. The exact menu name depends on your DBI version.
2. Connect the console to your Mac with a USB-C cable.
3. In Pasarela, open the **Install** tab and add files or folders. The console card should say **Ready**.
4. Press **Start**. The files appear in DBI. Install them from the console.
5. Press **Stop** when you are done.

The file list is locked while the server runs. To change it, stop the server, edit the list and start again.

### Browse SD (MTP)

1. On the console, open **DBI** and choose **Start MTP connection** (the menu name depends on your DBI version).
2. Connect the cable, open the **Browse SD** tab and press **Connect**.
3. Pick a volume from the menu (the largest one opens first) and open folders by clicking their names.
4. Use the toolbar, or the shortcuts: ⌘X cut, ⌘V paste, F2 rename, ⌘⌫ delete, ⌘A select all, ⌘F filter. Press **Enter** in the search field to search the whole volume; a result opens its folder.
5. Press **Disconnect** when you are done, then press B on the console to stop the responder.

If Pasarela says another app is using the console, macOS's photo service (`ptpcamerad`) may have claimed it. Close Image Capture and Photos, or run `killall ptpcamerad`, then press **Connect** again.

## Development

You need [Node.js](https://nodejs.org) 22 or later with [pnpm](https://pnpm.io) (`corepack enable pnpm`), [Rust](https://rustup.rs) (stable), and the requirements above.

```sh
git clone https://github.com/MiguelEspinalesChang/pasarela.git
cd pasarela
pnpm start
```

`pnpm start` runs `scripts/dev.sh`. On the first run it installs the packages with pnpm and creates a project-local `.venv` with `pyusb`. Then it opens the app in development mode. To use another Python, set `PASARELA_PYTHON=/path/to/python`.

### Troubleshooting with a console

```sh
pnpm start:debug    # same as pnpm start, with PASARELA_DEBUG=1
```

Debug mode writes every USB protocol header the adapter sends or receives to the app's **Log** panel, for example `rx REQUEST LIST size=0` or `tx RESPONSE LIST size=19`. It also logs each requested file range and any data it ignores. Include these lines when you report a problem.

### Log file

Every build, including the installed app, also writes a log file:

```
~/Library/Logs/dev.pasarela.app/pasarela.log
```

It records connections, errors, completed files and adapter messages, never per-chunk progress. When it reaches 512 KB it is renamed to `pasarela.log.1` and a new file starts, so the logs never take more than about 1 MB. Attach it when you report a problem.

### Tests

```sh
pnpm test:py                    # Python adapter (fake USB device, no hardware)
pnpm test:ui                    # UI logic: mascot, explorer, version (node:test)
(cd src-tauri && cargo test)    # Rust core, MTP file operations on a virtual device
pnpm build                      # type-check and build the frontend
```

### Build the app

```sh
pnpm tauri build    # produces Pasarela.app and a .dmg in src-tauri/target/release/bundle
```

### Release a new version

```sh
pnpm release              # next pre-release, e.g. 1.0.0-beta.2 → 1.0.0-beta.3
pnpm release patch        # or minor, major, or an exact version such as 1.1.0
pnpm release --dry-run    # show what would change
```

`pnpm release` bumps the version in `package.json`, `Cargo.toml` and `Cargo.lock`, raises the macOS build number by one and builds the app. It never commits. The version and build date appear in the app, behind the version button in the corner. The bundle identifier never changes, so dragging the new app into **Applications** replaces the old one.

Pasarela is not distributed through the App Store and is not notarized by Apple, so macOS shows **"Pasarela.app" Not Opened** the first time. To open it, click **Done**, then go to **System Settings → Privacy & Security**, scroll down to the message about Pasarela and click **Open Anyway**. You can also run `xattr -dr com.apple.quarantine Pasarela.app` once.

## How it works

```
┌─────────────── Pasarela.app ───────────────┐
│  UI (TypeScript + Tailwind CSS)            │
│     ▲ events               │ commands      │
│  Rust core (Tauri 2)                       │
│     ▲ JSON lines (stdout)  │ JSON (stdin)  │
│  python3 dbi_server.py   │  mtp-rs (Rust)  │
│  (Install, child process)│  (Browse SD)    │
└─────────────┬────────────┴────────┬────────┘
              │ pyusb / libusb      │ MTP over USB
              ▼                     ▼
               Console running DBI
```

| Part | Path | Role |
|---|---|---|
| Adapter | `src-tauri/resources/dbi_server.py` | Implements the DBI USB protocol (`LIST`, `FILE_RANGE`, `EXIT`) without a GUI. Also has `--watch` (device detection) and `--check` (environment check) modes. |
| Core | `src-tauri/src/` | Builds the file list, finds Python, manages the adapter and watcher processes, and exposes Tauri commands. |
| MTP | `src-tauri/src/mtp.rs`, `mtp_files.rs` | Browse SD: connects to DBI's MTP responder and copies, moves, renames, deletes and searches files. |
| UI | `index.html`, `src/` | Single-window interface and mascot. `src/ui` holds DOM helpers, `src/components` reusable pieces, `src/features` the screens' logic. |
| Spec | `odd/` | Design notes and task logs. |

## Contributing

Contributions are welcome. Please read [CONTRIBUTING.md](CONTRIBUTING.md) first. In short:

- Open an issue before large changes.
- Branch from `develop` and open a pull request against `develop`. `main` only receives releases from `develop`. Direct pushes to both are blocked.
- Keep tests green and add tests for new behavior.
- Use [Conventional Commits](https://www.conventionalcommits.org).

## Credits

- [DBI](https://github.com/rashevskyv/dbi) by rashevskyv. Pasarela's adapter is an independent implementation of the USB protocol used by the official `dbibackend` script. It contains no code from DBI.
- Browse SD uses [mtp-rs](https://crates.io/crates/mtp-rs) to talk MTP.
- Built with [Tauri](https://tauri.app), [Tailwind CSS](https://tailwindcss.com), [pyusb](https://github.com/pyusb/pyusb) and [libusb](https://libusb.info).

## License

Pasarela is free software under the [GNU General Public License v3.0](LICENSE). You can use, study, share and modify it. If you distribute a modified version, you must publish its source code under the same license.
