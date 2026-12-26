#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
OUT_DIR="${ROOT_DIR}/dist-web-linux"
CACHE_DIR="${OUT_DIR}/.cache"
BUILD_DIR="${OUT_DIR}/.build"
VERSION="0.1.0"
TECTONIC_VERSION="0.17.0"
TECTONIC_URL="https://github.com/tectonic-typesetting/tectonic/releases/download/tectonic%40${TECTONIC_VERSION}/tectonic-${TECTONIC_VERSION}-x86_64-unknown-linux-musl.tar.gz"
RUNTIME_URL="https://github.com/AppImage/type2-runtime/releases/download/continuous/runtime-x86_64"
FALLBACK_RUNTIME="${HOME}/.cache/electron-builder/appimage-12.0.1/appimage-12.0.1-qkv17/runtime-x64"
ICON_SRC="${ROOT_DIR}/desktop/src-tauri/icons/icon.png"

export PATH="${HOME}/.cargo/bin:${PATH}"

rm -rf "${BUILD_DIR}"
mkdir -p "${CACHE_DIR}" "${BUILD_DIR}"

echo "==> [1/6] Building frontend (web/dist)"
(cd "${ROOT_DIR}/web" && npm run build)

echo "==> [2/6] Building release ferrotex-server (with embedded web/dist)"
(cd "${ROOT_DIR}" && cargo build --release -p ferrotex-server)

echo "==> [3/6] Ensuring static musl Tectonic ${TECTONIC_VERSION}"
TECTONIC_BIN=""
if [[ -x "${ROOT_DIR}/desktop-electron/bin/tectonic" ]]; then
  TECTONIC_BIN="${ROOT_DIR}/desktop-electron/bin/tectonic"
elif [[ -x "${CACHE_DIR}/tectonic" ]]; then
  TECTONIC_BIN="${CACHE_DIR}/tectonic"
else
  TMP_TAR="$(mktemp /tmp/tectonic-XXXXXX.tar.gz)"
  curl -fsSL -o "${TMP_TAR}" "${TECTONIC_URL}"
  tar -xzf "${TMP_TAR}" -C "${CACHE_DIR}"
  rm -f "${TMP_TAR}"
  chmod +x "${CACHE_DIR}/tectonic"
  TECTONIC_BIN="${CACHE_DIR}/tectonic"
fi
"${TECTONIC_BIN}" --version

echo "==> [4/6] Ensuring AppImage type2-runtime"
RUNTIME_BIN="${CACHE_DIR}/runtime-x86_64"
if [[ ! -f "${RUNTIME_BIN}" ]]; then
  if curl -fsSL -o "${RUNTIME_BIN}.tmp" "${RUNTIME_URL}"; then
    mv -f "${RUNTIME_BIN}.tmp" "${RUNTIME_BIN}"
    chmod +x "${RUNTIME_BIN}"
    echo "Downloaded static type2-runtime from GitHub."
  else
    rm -f "${RUNTIME_BIN}.tmp"
    if [[ -f "${FALLBACK_RUNTIME}" ]]; then
      echo "Download failed; falling back to cached electron-builder AppImage runtime."
      cp -f "${FALLBACK_RUNTIME}" "${RUNTIME_BIN}"
      chmod +x "${RUNTIME_BIN}"
    else
      echo "ERROR: No AppImage runtime available." >&2
      exit 1
    fi
  fi
fi

echo "==> [5/6] Building Local Web AppImage"
APPDIR="${BUILD_DIR}/AppDir"
mkdir -p "${APPDIR}/usr/bin"
cp -f "${ROOT_DIR}/target/release/ferrotex-server" "${APPDIR}/usr/bin/ferrotex-server"
cp -f "${TECTONIC_BIN}" "${APPDIR}/usr/bin/tectonic"
chmod +x "${APPDIR}/usr/bin/ferrotex-server" "${APPDIR}/usr/bin/tectonic"

if [[ -f "${ICON_SRC}" ]]; then
  cp -f "${ICON_SRC}" "${APPDIR}/ferrotex.png"
  cp -f "${ICON_SRC}" "${APPDIR}/.DirIcon"
fi

cat > "${APPDIR}/ferrotex-web.desktop" <<'EOF'
[Desktop Entry]
Type=Application
Name=FerroTeX (Local Web)
Comment=Portable Overleaf-like LaTeX IDE (opens in browser)
Exec=ferrotex-server --desktop-web
Icon=ferrotex
Terminal=false
Categories=Office;Education;
EOF

cat > "${APPDIR}/AppRun" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
HERE="$(dirname "$(readlink -f "$0")")"
export FERROTEX_TECTONIC_BIN="${HERE}/usr/bin/tectonic"
export FERROTEX_STATIC_DIR=""
exec "${HERE}/usr/bin/ferrotex-server" --desktop-web "$@"
EOF
chmod +x "${APPDIR}/AppRun"

SQFS="${BUILD_DIR}/ferrotex-web.squashfs"
APPIMAGE_OUT="${OUT_DIR}/FerroTeX-Web-${VERSION}-linux-x86_64.AppImage"
mksquashfs "${APPDIR}" "${SQFS}" -root-owned -noappend -comp gzip -quiet
cat "${RUNTIME_BIN}" "${SQFS}" > "${APPIMAGE_OUT}.tmp"
chmod +x "${APPIMAGE_OUT}.tmp"
mv -f "${APPIMAGE_OUT}.tmp" "${APPIMAGE_OUT}"

echo "==> [6/6] Building Local Web .deb package"
DEB_ROOT="${BUILD_DIR}/deb-root"
mkdir -p \
  "${DEB_ROOT}/DEBIAN" \
  "${DEB_ROOT}/opt/ferrotex-web" \
  "${DEB_ROOT}/usr/bin" \
  "${DEB_ROOT}/usr/share/applications" \
  "${DEB_ROOT}/usr/share/icons/hicolor/256x256/apps"

cp -f "${ROOT_DIR}/target/release/ferrotex-server" "${DEB_ROOT}/opt/ferrotex-web/ferrotex-server"
cp -f "${TECTONIC_BIN}" "${DEB_ROOT}/opt/ferrotex-web/tectonic"
chmod +x "${DEB_ROOT}/opt/ferrotex-web/ferrotex-server" "${DEB_ROOT}/opt/ferrotex-web/tectonic"

cat > "${DEB_ROOT}/usr/bin/ferrotex-web" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
export FERROTEX_TECTONIC_BIN="/opt/ferrotex-web/tectonic"
export FERROTEX_STATIC_DIR=""
exec /opt/ferrotex-web/ferrotex-server --desktop-web "$@"
EOF
chmod +x "${DEB_ROOT}/usr/bin/ferrotex-web"

if [[ -f "${ICON_SRC}" ]]; then
  cp -f "${ICON_SRC}" "${DEB_ROOT}/usr/share/icons/hicolor/256x256/apps/ferrotex-web.png"
fi

cat > "${DEB_ROOT}/usr/share/applications/ferrotex-web.desktop" <<'EOF'
[Desktop Entry]
Type=Application
Name=FerroTeX (Local Web)
Comment=Portable Overleaf-like LaTeX IDE (opens in browser)
Exec=/usr/bin/ferrotex-web
Icon=ferrotex-web
Terminal=false
Categories=Office;Education;
Actions=Stop;

[Desktop Action Stop]
Name=Stop FerroTeX Local Web
Exec=/usr/bin/ferrotex-web --stop
EOF

cat > "${DEB_ROOT}/DEBIAN/control" <<EOF
Package: ferrotex-web
Version: ${VERSION}
Section: editors
Priority: optional
Architecture: amd64
Maintainer: FerroTeX <dev@ferrotex.dev>
Depends: libc6, xdg-utils
Description: FerroTeX Local Web LaTeX IDE (opens in browser)
 Portable Overleaf-like LaTeX IDE powered by Rust, Yjs CRDT, and bundled
 Tectonic. Launches a local server and opens directly in your default browser.
EOF

DEB_OUT="${OUT_DIR}/FerroTeX-Web-${VERSION}-linux-amd64.deb"
if dpkg-deb --help | grep -q -- '--root-owner-group'; then
  dpkg-deb --root-owner-group --build "${DEB_ROOT}" "${DEB_OUT}"
else
  dpkg-deb --build "${DEB_ROOT}" "${DEB_OUT}"
fi

rm -rf "${BUILD_DIR}"

echo ""
echo "==> Build complete! Local Web artifacts:"
ls -lh "${APPIMAGE_OUT}" "${DEB_OUT}"
