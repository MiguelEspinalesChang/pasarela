# Contributing to Pasarela

Thanks for helping! Pasarela is a community project that gives Mac users a simple way to send files to consoles running DBI.

## Ground rules

- **Open an issue first** for anything bigger than a small fix, so we can agree on the approach.
- **Keep it minimal.** The app aims to show only what is needed. New features should solve a real problem for most users.
- **Be kind.** Respectful, constructive discussion only.
- **No piracy.** Do not post links to copyrighted content, keys or firmware in issues or pull requests.

## Workflow

1. Fork the repository and create a branch from `develop` (`feat/short-name` or `fix/short-name`).
2. Make focused changes, with tests for new behavior.
3. Run the checks:
   ```sh
   pnpm build
   pnpm test:ui
   pnpm test:py
   (cd src-tauri && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test)
   ```
4. Use [Conventional Commits](https://www.conventionalcommits.org): `feat: …`, `fix: …`, `docs: …`.
5. Open a pull request against `develop` and fill in the template.

### Branches

- `develop` is the integration branch. All contributions go here.
- `main` holds releases. The maintainer merges `develop` into `main` through a pull request.

`main` and `develop` are protected:
- Every change goes through a pull request.
- CI must pass.
- The maintainer (code owner) must approve the pull request.
- Force pushes and branch deletion are blocked.

## Releasing

`package.json` holds the app version; Tauri reads it, and `pnpm release` keeps the Cargo files
in step. Every release also raises the macOS build number (`bundle.macOS.bundleVersion`), so a
new DMG replaces the installed app. Never change the bundle identifier (`dev.pasarela.app`).

```sh
pnpm release --dry-run   # show the next version, change nothing
pnpm release             # 1.0.0-beta.2 -> 1.0.0-beta.3, then build the app and DMG
pnpm release patch       # also: minor, major, or an explicit version such as 1.1.0-beta.1
pnpm release --no-build  # bump the version files only
```

The script never commits. If the build fails, fix it and run `pnpm tauri build`; do not bump
again.

## Project layout

- `src-tauri/resources/dbi_server.py` holds the USB protocol adapter. Changes here need fake-device tests in `tests/python/`.
- `src-tauri/src/` holds the Rust core.
- `src-tauri/src/mtp.rs` (commands) and `mtp_files.rs` (upload, download, delete, move) hold the MTP explorer; tests run against `mtp-rs`'s virtual device.
- `index.html` and `src/` hold the UI, in three layers:
  - `src/ui/`: DOM helpers (`$`, `el`, `formatBytes`) and the shared log.
  - `src/components/`: presentational, reusable pieces (breadcrumbs, file list, dropdown, choice bar, progress, confirm button, toast, icons). They take data and callbacks, and never call Tauri.
  - `src/features/`: containers that own state and call the Rust core, such as `mtp-browser.ts` (Browse SD). `src/main.ts` is the Install screen and app shell.
- Pure logic (no DOM) lives in plain modules such as `src/mascot.ts`, `src/explorer.ts` and `src/version.ts`, with tests in `tests/ui/`.
- `odd/` holds design notes and the specification.

## Reporting security issues

Do not open a public issue for security problems. Use GitHub's private **Report a vulnerability** option under the repository's **Security** tab.
