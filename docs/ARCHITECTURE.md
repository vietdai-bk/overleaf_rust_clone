# FerroTeX Architecture

FerroTeX is a local-first and web-capable collaborative LaTeX IDE designed to provide an Overleaf-class experience built on a Rust core, an Axum HTTP/WebSocket backend, and a React + CodeMirror 6 + PDF.js frontend, packaged later with Tauri v2 for Linux desktop.

## High-Level Components

```text
+-------------------------------------------------------------------+
|                     Frontend (web/ - React + TS)                  |
|  File Tree & Outline | CodeMirror 6 Editor | PDF.js + SyncTeX     |
|                      | Lint + Logs Drawer  | Resizable 3-Pane IDE |
+----------------------------------+--------------------------------+
                                   | HTTP REST (/api/*) + WS (/ws/*)
+----------------------------------v--------------------------------+
|               crates/ferrotex-server (Axum 0.8)                   |
|  Project CRUD | File I/O & Upload | Compile Queue | SyncTeX API   |
|  Zip Export   | Static SPA Serving| WebSocket Event Broadcast     |
+----------------------------------+--------------------------------+
                                   |
+----------------------------------v--------------------------------+
|                  crates/ferrotex-core (Rust)                      |
|  ProjectRepository (SQLite) | ProjectStorage (src/ + build/)      |
|  CompileBackend (Local TeX Live via latexmk) | Log Parser         |
|  SyncTexService (forward + inverse) | Templates | Path Safety     |
+-------------------------------------------------------------------+
```

## Workspace Layout

- `crates/ferrotex-core`: Domain models, SQLite persistence (`sqlx`), safe filesystem storage, LaTeX starter templates, pluggable compiler backend (`LocalTeXLiveBackend`), structured TeX log parser, and SyncTeX forward/inverse integration.
- `crates/ferrotex-server`: Axum 0.8 server exposing `/api/*` REST endpoints, `/ws/projects/{id}` WebSocket notifications, automatic starter project seeding, and optional static SPA serving from `FERROTEX_STATIC_DIR`.
- `web`: Vite + React + TypeScript workbench using CodeMirror 6 (custom LaTeX highlighting, project-aware `\ref`/`\cite` autocomplete, inline lint diagnostics) and `pdfjs-dist` (HiDPI canvas rendering, zoom, SyncTeX forward highlight & inverse double-click jump).

## Storage Layout

```text
<FERROTEX_DATA_DIR>/
├── ferrotex.db                 # SQLite project metadata & compile history
└── projects/
    └── <project_id>/
        ├── src/                # Editable LaTeX source files, images, .bib
        └── build/              # latexmk artifacts (.pdf, .log, .aux, .synctex.gz)
```

Keeping `src/` and `build/` strictly separated keeps the file tree clean, simplifies zip export, and maps cleanly to Docker container bind mounts in future phases.

## Security & Compilation Safety

- All project-relative file paths pass through `path_safety::resolve_within`, rejecting empty paths, absolute paths, `..` traversal, null bytes, and Windows drive prefixes.
- `LocalTeXLiveBackend` invokes `latexmk` with `-norc`, `-interaction=nonstopmode`, `-file-line-error`, `-synctex=1`, and `-no-shell-escape`, under a 60-second timeout with `kill_on_drop(true)`.
- Per-project async mutexes serialize concurrent compiles on the same project so build artifacts cannot corrupt each other.

## WebSocket Protocol (Phase 2 Active)

- `/ws/projects/{id}?token=...&share=...` streams JSON `ProjectEvent` frames (`compile_started`, `compile_finished`, `files_updated`, `comments_updated`, `snapshots_updated`).
- `/ws/doc/{id}?path=...&token=...&share=...` carries binary `y-protocols/sync` and `y-protocols/awareness` frames bridged directly to server-side `yrs` 0.28 `DocRoom` instances (`CollabHub`), enforcing `owner`/`editor` vs `viewer` read-only permissions and flushing dirty documents to disk every 2 seconds plus before compile/snapshot/export.

## Roadmap

- **Phase 1 (Complete)**: Single-user core IDE, multi-file projects, starter templates (including Vietnamese XeLaTeX), `pdflatex`/`xelatex`/`lualatex` via `latexmk`, structured log parser with inline editor diagnostics, PDF.js viewer with forward/inverse SyncTeX, zip export, and light/dark scholarly UI.
- **Phase 2 (Complete)**: Real-time multi-user collaboration via `yrs`/`yjs` CRDT + cursor awareness over WebSockets, Argon2id + HS256 JWT authentication (with local-first default mode), project roles & share links (account or guest join), SQLite version history snapshots with structured unified diffs & restore, and line-anchored inline review comment threads.
- **Phase 3 (Complete)**: Hardened `DockerSandboxBackend` (`--network=none`, `--cap-drop=ALL`, read-only source mount, container-aware SyncTeX), embeddable `ferrotex_server::start_server` library + Tauri v2 Linux desktop app (`desktop/`), Docker deployment (`docker/Dockerfile.texlive`, `docker/Dockerfile.server`, `docker-compose.yml`), BibTeX reference manager with Crossref DOI import, live KaTeX math preview, categorized symbol palette, and project settings/clean recompile modal.
