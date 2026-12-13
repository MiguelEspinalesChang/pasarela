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
   npm run build
   npm run test:ui
   npm run test:py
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

## Project layout

- `src-tauri/resources/dbi_server.py` holds the USB protocol adapter. Changes here need fake-device tests in `tests/python/`.
- `src-tauri/src/` holds the Rust core.
- `index.html` and `src/` hold the UI. Pose and state logic lives in `src/mascot.ts`, with tests in `tests/ui/`.
- `odd/` holds design notes and the specification.

## Reporting security issues

Do not open a public issue for security problems. Use GitHub's private **Report a vulnerability** option under the repository's **Security** tab.
