#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

if ! pkg-config --exists webkit2gtk-4.1 2>/dev/null; then
  echo "Missing Linux WebKitGTK development libraries required by Tauri v2."
  echo "Install them on Ubuntu/Debian with:"
  echo "  sudo apt update && sudo apt install -y \\"
  echo "    libwebkit2gtk-4.1-dev build-essential curl wget file libxdo-dev \\"
  echo "    libssl-dev libayatana-appindicator3-dev librsvg2-dev libsoup-3.0-dev"
  exit 1
fi

if ! command -v cargo-tauri >/dev/null 2>&1 && ! cargo tauri --version >/dev/null 2>&1; then
  echo "Missing Tauri CLI."
  echo "Install it with:"
  echo "  cargo install tauri-cli --version '^2'"
  exit 1
fi

echo "==> Building frontend (web/dist)..."
(cd "$ROOT_DIR/web" && npm ci && npm run build)

echo "==> Building FerroTeX Linux desktop bundle (.deb / .AppImage)..."
(cd "$ROOT_DIR/desktop/src-tauri" && cargo tauri build)

echo "==> Done! Bundles are available under desktop/src-tauri/target/release/bundle/"
