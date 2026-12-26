#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
OUT_DIR="${ROOT_DIR}/dist-windows"
CACHE_DIR="${OUT_DIR}/.cache"
STAGE_DIR="${OUT_DIR}/FerroTeX-Windows"
VERSION="0.1.0"
TECTONIC_VERSION="0.17.0"
TECTONIC_URL="https://github.com/tectonic-typesetting/tectonic/releases/download/tectonic%40${TECTONIC_VERSION}/tectonic-${TECTONIC_VERSION}-x86_64-pc-windows-msvc.zip"
BUILDER_IMAGE="ferrotex-win-builder:latest"

mkdir -p "${CACHE_DIR}"

echo "==> [1/6] Ensuring Windows .ico icon"
if [[ ! -f "${ROOT_DIR}/assets/ferrotex.ico" ]]; then
  /usr/bin/python3 - <<PY
from PIL import Image
img = Image.open("${ROOT_DIR}/assets/ferrotex-logo-512.png").convert("RGBA")
img.save(
    "${ROOT_DIR}/assets/ferrotex.ico",
    format="ICO",
    sizes=[(16,16),(32,32),(48,48),(64,64),(128,128),(256,256)],
)
PY
fi

echo "==> [2/6] Building frontend (web/dist)"
(cd "${ROOT_DIR}/web" && npm run build)

echo "==> [3/6] Building Docker Windows cross-compiler image (${BUILDER_IMAGE})"
docker build -t "${BUILDER_IMAGE}" -f "${ROOT_DIR}/docker/Dockerfile.win-builder" "${ROOT_DIR}/docker"

echo "==> [4/6] Cross-compiling FerroTeX for x86_64-pc-windows-gnu"
mkdir -p "${ROOT_DIR}/target-win"
docker run --rm \
  -v "${ROOT_DIR}:/work" \
  -v ferrotex-win-cargo-cache:/usr/local/cargo/registry \
  -v ferrotex-win-cargo-git:/usr/local/cargo/git \
  -e CARGO_TARGET_DIR=/work/target-win \
  -e "RUSTFLAGS=-C target-feature=+crt-static -C link-arg=-static-libgcc" \
  "${BUILDER_IMAGE}" \
  bash -c '
    set -euo pipefail
    export PATH="/usr/local/cargo/bin:${PATH}"
    cargo build --release --target x86_64-pc-windows-gnu -p ferrotex-server --bin ferrotex-web --bin ferrotex-server
    echo "--- DLL imports: ferrotex-web.exe ---"
    x86_64-w64-mingw32-objdump -p /work/target-win/x86_64-pc-windows-gnu/release/ferrotex-web.exe | grep "DLL Name:" || true
    chown -R '"$(id -u):$(id -g)"' /work/target-win
  '

echo "==> [5/6] Downloading Tectonic ${TECTONIC_VERSION} for Windows x64"
TECTONIC_EXE="${CACHE_DIR}/tectonic.exe"
if [[ ! -f "${TECTONIC_EXE}" ]]; then
  TMP_ZIP="$(mktemp /tmp/tectonic-win-XXXXXX.zip)"
  trap 'rm -f "${TMP_ZIP}"' EXIT
  curl -fsSL -o "${TMP_ZIP}" "${TECTONIC_URL}"
  unzip -jo "${TMP_ZIP}" "tectonic.exe" -d "${CACHE_DIR}"
  rm -f "${TMP_ZIP}"
fi

echo "==> [6/6] Assembling FerroTeX-Web-${VERSION}-windows-x64.zip"
rm -rf "${STAGE_DIR}"
mkdir -p "${STAGE_DIR}"

cp -f "${ROOT_DIR}/target-win/x86_64-pc-windows-gnu/release/ferrotex-web.exe" "${STAGE_DIR}/FerroTeX.exe"
cp -f "${TECTONIC_EXE}" "${STAGE_DIR}/tectonic.exe"

cat > "${STAGE_DIR}/Stop-FerroTeX.bat" <<'EOF'
@echo off
"%~dp0FerroTeX.exe" --stop
echo.
pause
EOF

cat > "${STAGE_DIR}/Create-Desktop-Shortcut.vbs" <<'EOF'
Set oWS = WScript.CreateObject("WScript.Shell")
sDesktop = oWS.SpecialFolders("Desktop")
sScriptDir = CreateObject("Scripting.FileSystemObject").GetParentFolderName(WScript.ScriptFullName)
sExe = sScriptDir & "\FerroTeX.exe"
Set oLink = oWS.CreateShortcut(sDesktop & "\FerroTeX.lnk")
oLink.TargetPath = sExe
oLink.WorkingDirectory = sScriptDir
oLink.IconLocation = sExe & ",0"
oLink.Description = "FerroTeX — Portable LaTeX Studio (Local Web)"
oLink.Save
MsgBox "Created FerroTeX shortcut on your Desktop!", 64, "FerroTeX"
EOF

cat > "${STAGE_DIR}/README-Windows.txt" <<'EOF'
FerroTeX Local Web — Windows x64 Portable
=========================================

Huong dan nhanh (Vietnamese):
1. Giai nen toan bo thu muc nay (khong chay truc tiep trong file .zip).
2. Bam dup FerroTeX.exe -> trinh duyet mac dinh tu dong mo giao dien FerroTeX local.
   (Tuy chon: bam dup Create-Desktop-Shortcut.vbs de ghim bieu tuong FerroTeX ra Desktop.)
3. Khi can tat server chay nen: bam dup Stop-FerroTeX.bat.
4. Du lieu mac dinh luu tai %LOCALAPPDATA%\FerroTeX\data (co the chon folder source rieng ngay trong app!).
5. Lan bien dich dau tien bang Tectonic can ket noi internet de tai goi TeX (timeout 10 phut).
   Cac lan sau chi mat < 1 giay. Neu may da cai MiKTeX / TeX Live, app se tu dong uu tien dung.

Quick Start (English):
1. Extract this entire folder before running.
2. Double-click FerroTeX.exe to start the local server and open your default browser.
   (Optional: double-click Create-Desktop-Shortcut.vbs to pin a shortcut to Desktop.)
3. Double-click Stop-FerroTeX.bat to stop the background server.
4. Default storage: %LOCALAPPDATA%\FerroTeX\data (you can pick any custom source folder inside the app).
5. First Tectonic compile downloads the TeX bundle automatically (600s timeout).
EOF

ZIP_OUT="${OUT_DIR}/FerroTeX-Web-${VERSION}-windows-x64.zip"
rm -f "${ZIP_OUT}"
(cd "${OUT_DIR}" && zip -r -9 "${ZIP_OUT}" "FerroTeX-Windows")

echo ""
echo "==> Windows portable build complete!"
ls -lh "${ZIP_OUT}"
unzip -l "${ZIP_OUT}"
