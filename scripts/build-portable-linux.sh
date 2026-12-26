#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
ELECTRON_DIR="${ROOT_DIR}/desktop-electron"
BIN_DIR="${ELECTRON_DIR}/bin"
TECTONIC_VERSION="0.17.0"
TECTONIC_URL="https://github.com/tectonic-typesetting/tectonic/releases/download/tectonic%40${TECTONIC_VERSION}/tectonic-${TECTONIC_VERSION}-x86_64-unknown-linux-musl.tar.gz"

export PATH="${HOME}/.cargo/bin:${PATH}"

mkdir -p "${BIN_DIR}"

echo "==> [1/5] Building frontend (web/dist)"
(cd "${ROOT_DIR}/web" && npm run build)

echo "==> [2/5] Building release ferrotex-server (with embedded web/dist)"
(cd "${ROOT_DIR}" && cargo build --release -p ferrotex-server)

echo "==> [3/5] Ensuring static musl Tectonic ${TECTONIC_VERSION}"
if [[ ! -x "${BIN_DIR}/tectonic" ]]; then
  TMP_TAR="$(mktemp /tmp/tectonic-XXXXXX.tar.gz)"
  trap 'rm -f "${TMP_TAR}"' EXIT
  curl -fsSL -o "${TMP_TAR}" "${TECTONIC_URL}"
  tar -xzf "${TMP_TAR}" -C "${BIN_DIR}"
  chmod +x "${BIN_DIR}/tectonic"
  rm -f "${TMP_TAR}"
fi
"${BIN_DIR}/tectonic" --version

echo "==> [4/5] Copying ferrotex-server into desktop-electron/bin"
cp -f "${ROOT_DIR}/target/release/ferrotex-server" "${BIN_DIR}/ferrotex-server"
chmod +x "${BIN_DIR}/ferrotex-server"

if [[ -f "${ROOT_DIR}/desktop/src-tauri/icons/icon.png" ]]; then
  cp -f "${ROOT_DIR}/desktop/src-tauri/icons/icon.png" "${ELECTRON_DIR}/icon.png"
fi

echo "==> [5/5] Packaging portable Linux app (.AppImage and .deb)"
(
  cd "${ELECTRON_DIR}"
  if [[ ! -d node_modules ]]; then
    npm install
  fi
  npm run dist
)

echo ""
echo "==> Build complete! Artifacts:"
ls -lh "${ELECTRON_DIR}/dist/"*.AppImage "${ELECTRON_DIR}/dist/"*.deb
