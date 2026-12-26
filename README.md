<p align="center">
  <img src="./assets/ferrotex-logo-512.png" alt="FerroTeX Logo" width="96" />
</p>

<h1 align="center">FerroTeX</h1>

<p align="center">
  <strong>A fast, self-hosted &amp; portable Overleaf-like LaTeX IDE built with Rust and React.</strong><br />
  Real-time CRDT collaboration, crisp PDF.js preview, bi-directional SyncTeX, custom local source folders,<br />
  and zero-setup compilation via bundled Tectonic — packaged for Web, Linux, and Windows.
</p>

<p align="center">
  <img alt="Rust" src="https://img.shields.io/badge/Rust-Axum_%2B_Yrs-0E4B3B?style=flat-square&logo=rust&logoColor=white" />
  <img alt="Frontend" src="https://img.shields.io/badge/React_19-CodeMirror_6_%2B_PDF.js-176B52?style=flat-square&logo=react&logoColor=white" />
  <img alt="Platforms" src="https://img.shields.io/badge/Platforms-Linux_%7C_Windows_%7C_Docker-E06D3B?style=flat-square" />
  <img alt="License" src="https://img.shields.io/badge/License-MIT-blue?style=flat-square" />
</p>

---

## Features

### LaTeX Authoring & Editing
- **CodeMirror 6 studio**: Syntax highlighting, line numbers, light & dark themes, resizable 3-pane workbench, and debounced auto-compile.
- **Project-wide intelligence**: Autocomplete for `\ref`/`\eqref` across all `.tex` files and `\cite` across all `.bib` files, plus a live document outline.
- **Live KaTeX math preview & Symbol Palette (`Ω`)**: Instant inline/display formula preview when the cursor sits inside math blocks, alongside a categorized palette for Greek letters, operators, relations, and arrows.
- **BibTeX Reference Manager**: Parse, search, and add `.bib` entries manually or import directly by DOI via Crossref, then insert `\cite{key}` in one click.
- **6 built-in templates**: Academic Paper (multi-file with `\input` & `.bib`), Article, Vietnamese Document (XeLaTeX + Unicode fonts), Beamer Slides, Multi-Chapter Book (`\include`), and Blank.

### Multi-Engine Compilation & Zero-Setup Fallback
- **Full TeX Live support**: `pdflatex`, `xelatex`, and `lualatex` via `latexmk` (`-no-shell-escape`, per-project compile locking, subdirectory mirroring for `\include{...}`, and clean rebuilds).
- **Bundled Tectonic fallback**: Ships with static/standalone **Tectonic 0.17.0** as a portable compiler option and automatic fallback when host TeX Live / MiKTeX is unavailable (configurable timeout, defaulting to `600s` for first-time package bundle download).
- **Structured diagnostics**: Rust log parser extracts errors, warnings, and overfull/underfull boxes with file paths, line numbers, inline editor squiggles, and actionable missing-package install hints.
- **Docker sandbox backend**: Optional hardened container compilation (`FERROTEX_COMPILER_BACKEND=docker`) with `--network=none`, `--cap-drop=ALL`, `--security-opt=no-new-privileges`, resource limits, and read-only source mounts.

### Crisp PDF Preview & Bi-Directional SyncTeX
- **Razor-sharp rendering**: Exact 1:1 `devicePixelRatio` PDF.js canvas scaling (with DPR-change listener) plus a **`PDF.js | Native`** viewer toggle.
- **Bi-directional SyncTeX**: Jump from editor cursor to PDF (`Ctrl+Alt+J`) with animated highlight overlay, and double-click anywhere on the PDF to jump back to the exact `.tex` file and line.

### Local-First Storage & Custom Source Folders
- **Link any folder on disk**: Choose a custom source code folder when creating a project or inside **Project Settings** using the native OS folder picker (`zenity`/`kdialog` on Linux, `FolderBrowserDialog` on Windows) or by entering a path directly.
- **Safe by design**: Existing `.tex` files are never overwritten (and `main_file` is auto-detected), `.git/` directories are skipped automatically, build outputs remain isolated inside internal `build/` directories, and deleting a project from FerroTeX **never deletes files in your linked folder**.

### Real-Time Collaboration, Review & History
- **CRDT collaboration (`yrs` / `yjs`)**: Simultaneous editing over `/ws/doc/{id}` with live cursors, presence avatars, per-user undo/redo, read-only enforcement for viewers, and persisted `.yrs` room state (no duplication across server restarts).
- **Auth, roles & share links**: Argon2id password hashing and HS256 JWT tokens, local-first mode by default (`FERROTEX_AUTH_REQUIRED=false`), `owner`/`editor`/`viewer` roles, email invites, and `/?share=<token>` links with account or guest join.
- **Version history & diffs**: Labeled and throttled auto-compile snapshots stored in SQLite, unified diffs (`similar`), and full-project or single-file restore with automatic `"Before restore"` backups synced live into open CRDT rooms.
- **Inline comments & review threads**: Select any line or snippet (`Ctrl+Shift+M`) to start threaded comments with replies, resolve/reopen, live WebSocket updates, and editor highlights.

### Single-Binary & Portable Packaging
- **Embedded web UI (`rust-embed`)**: The compiled `web/dist` frontend is embedded right into the Rust binary — no separate web server needed.
- **Linux Local Web (`.AppImage` & `.deb`)**: Tiny standalone launchers (`~13–18 MB`) that start a local server and open directly in your default browser, complete with `--status` and `--stop` management.
- **Windows x64 Portable (`.zip`)**: Cross-compiled GUI-subsystem `FerroTeX.exe` (zero console window flash, embedded `.ico`) bundled with `tectonic.exe`, desktop shortcut helper, and stop script.
- **Linux Electron Desktop (`.AppImage` & `.deb`)**: Self-contained desktop window wrapping the embedded Rust backend and bundled Tectonic.

---

## Quick Start

### 1. Build Portable Local Web App (Linux)
Produces lightweight `.AppImage` and `.deb` packages that open directly in your default browser:

```bash
./scripts/build-portable-web-linux.sh
# Outputs:
#   dist-web-linux/FerroTeX-Web-0.1.0-linux-x86_64.AppImage
#   dist-web-linux/FerroTeX-Web-0.1.0-linux-amd64.deb
```

Run and manage the Local Web launcher:

```bash
./dist-web-linux/FerroTeX-Web-0.1.0-linux-x86_64.AppImage          # start & open browser
./dist-web-linux/FerroTeX-Web-0.1.0-linux-x86_64.AppImage --status # check status
./dist-web-linux/FerroTeX-Web-0.1.0-linux-x86_64.AppImage --stop   # stop background server
```

### 2. Build Portable Local Web App (Windows x64)
Cross-compiles on Linux using Docker (`mingw-w64`) and packages a zero-dependency `.zip`:

```bash
./scripts/build-portable-windows.sh
# Output:
#   dist-windows/FerroTeX-Web-0.1.0-windows-x64.zip
```

On Windows: extract the entire archive, then double-click `FerroTeX.exe` (optional: `Create-Desktop-Shortcut.vbs` to pin to Desktop, `Stop-FerroTeX.bat` to stop the background server).

### 3. Build Portable Electron Desktop App (Linux)
```bash
./scripts/build-portable-linux.sh
# Outputs:
#   desktop-electron/dist/FerroTeX-0.1.0-linux-x86_64.AppImage
#   desktop-electron/dist/FerroTeX-0.1.0-linux-amd64.deb
```

### 4. Development Mode
Prerequisites: Rust stable, Node.js 20+, and optionally TeX Live (`pdflatex`, `xelatex`, `lualatex`, `latexmk`, `synctex`).

```bash
# Terminal 1: Rust backend (http://127.0.0.1:8080)
cargo run -p ferrotex-server

# Terminal 2: Vite frontend dev server (http://localhost:5173)
cd web
npm install
npm run dev
```

### 5. Single-Binary Production Server
```bash
cd web && npm install && npm run build && cd ..
cargo run --release -p ferrotex-server
# Open http://127.0.0.1:8080
```

### 6. Docker Deployment
```bash
# Self-hosted server with TeX Live included
docker compose up --build

# Build the standalone hardened TeX Live sandbox image
docker compose --profile sandbox build texlive-sandbox
```

---

## Where Project Files Are Stored

LaTeX source files are stored as plain files on disk — never locked inside a proprietary format:

```text
<DATA_DIR>/
├── ferrotex.db                      # SQLite: projects, snapshots, comments, users
└── projects/
    └── <project-id>/
        ├── src/                     # Default source folder (unless linked to a custom folder)
        └── build/                   # Compiled PDF, logs, aux, SyncTeX, and .crdt/ state
```

| Mode | Default `<DATA_DIR>` |
| --- | --- |
| Local Web (Linux) | `~/.local/share/ferrotex/data` |
| Local Web (Windows) | `%LOCALAPPDATA%\FerroTeX\data` |
| Electron Desktop (Linux) | `~/.config/ferrotex-desktop/data` |
| Direct server / dev mode | `./data` |

You can override `<DATA_DIR>` globally with `FERROTEX_DATA_DIR`, or link any individual project to an arbitrary folder on disk inside the app UI.

---

## Configuration (Environment Variables)

| Variable | Default | Description |
| --- | --- | --- |
| `FERROTEX_HOST` | `127.0.0.1` | Bind host address |
| `FERROTEX_PORT` | `8080` | Bind port (Local Web mode falls back to a free port if `8080` is busy) |
| `FERROTEX_DATA_DIR` | `./data` | Directory for SQLite DB, `.jwt_secret`, and project workspaces |
| `FERROTEX_STATIC_DIR` | `./web/dist` | Serve frontend from disk if present; empty or missing uses the embedded SPA |
| `FERROTEX_AUTH_REQUIRED` | `false` | Set `true` to require JWT login for all API/WebSocket routes |
| `FERROTEX_JWT_SECRET` | auto-generated | Optional HS256 signing key (otherwise saved to `<data_dir>/.jwt_secret`) |
| `FERROTEX_COMPILER_BACKEND` | `local` | `local` (host TeX Live with Tectonic fallback) or `docker` (sandbox container) |
| `FERROTEX_DOCKER_IMAGE` | `ferrotex-texlive:latest` | Image used when `FERROTEX_COMPILER_BACKEND=docker` |
| `FERROTEX_TECTONIC_BIN` | auto-detected | Explicit path to the `tectonic` / `tectonic.exe` binary |
| `FERROTEX_TECTONIC_TIMEOUT_SECS` | `600` | Timeout in seconds for Tectonic compilations (minimum `30`) |
| `FERROTEX_REMOTE_URL` | *(unset)* | Optional remote FerroTeX server URL for Electron / Tauri desktop clients |

### CLI Flags (`ferrotex-server` / `ferrotex-web`)

| Flag | Description |
| --- | --- |
| `--desktop-web`, `--open-browser` | Launch in Local Web App mode and open the default browser |
| `--no-open` | Skip automatically opening the browser |
| `--port <PORT>` | Override the listening port on `127.0.0.1` |
| `--status` | Check whether a Local Web instance is running |
| `--stop` | Gracefully stop the running Local Web instance |

---

## Keyboard Shortcuts

| Shortcut | Action |
| --- | --- |
| `Ctrl+S` | Save & compile |
| `Ctrl+Enter` | Compile project |
| `Ctrl+Alt+J` | Forward SyncTeX (editor → PDF) |
| `Ctrl+Shift+M` | Add inline review comment |
| Double-click PDF | Inverse SyncTeX (PDF → editor) |

---

## Project Structure

```text
.
├── assets/                   # App logo PNG and multi-size Windows .ico
├── crates/
│   ├── ferrotex-core/        # SQLite repository, storage, compilers, log parser, SyncTeX, auth, diffs
│   └── ferrotex-server/      # Axum REST/WS server, Yrs CRDT hub, embedded SPA, Local Web launcher
├── web/                      # React 19 + TypeScript + CodeMirror 6 + PDF.js + KaTeX frontend
├── desktop-electron/         # Portable Electron desktop wrapper (Linux)
├── desktop/                  # Tauri v2 desktop scaffold (Linux)
├── docker/                   # Server, TeX Live sandbox, and Windows MinGW cross-builder Dockerfiles
├── scripts/                  # Portable build scripts for Linux and Windows
└── docs/ARCHITECTURE.md      # Detailed architecture overview
```

---

## Testing & Verification

```bash
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cd web && npm run build
```

See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) for architecture details and design notes.

## License

MIT
