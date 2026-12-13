#!/usr/bin/env sh
# Starts Pasarela in development mode: `pnpm start`.
# Sets up Rust and a project-local Python with pyusb when needed.
set -e
cd "$(dirname "$0")/.."

# Rust installed with rustup may not be on PATH in every shell.
if ! command -v cargo >/dev/null 2>&1 && [ -f "$HOME/.cargo/env" ]; then
  . "$HOME/.cargo/env"
fi
if ! command -v cargo >/dev/null 2>&1; then
  echo "Rust is not installed. Install it from https://rustup.rs and try again." >&2
  exit 1
fi

# libusb is required by pyusb.
if [ ! -e /opt/homebrew/lib/libusb-1.0.dylib ] && [ ! -e /usr/local/lib/libusb-1.0.dylib ]; then
  echo "Warning: libusb not found. Install it with: brew install libusb" >&2
fi

# Project-local Python with pyusb (created on first run).
if [ -z "$PASARELA_PYTHON" ]; then
  if [ ! -x .venv/bin/python ]; then
    echo "Creating .venv with pyusb..."
    python3 -m venv .venv
    .venv/bin/pip install --quiet "pyusb==1.3.1"
  fi
  PASARELA_PYTHON="$PWD/.venv/bin/python"
  export PASARELA_PYTHON
fi

if ! command -v pnpm >/dev/null 2>&1; then
  echo "pnpm is not installed. Run: corepack enable pnpm (or see https://pnpm.io/installation)" >&2
  exit 1
fi
[ -d node_modules ] || pnpm install --frozen-lockfile

exec pnpm tauri dev
