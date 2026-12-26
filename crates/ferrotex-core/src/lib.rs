pub mod auth;
pub mod compiler;
pub mod db;
pub mod diff;
pub mod error;
pub mod log_parser;
pub mod models;
pub mod path_safety;
pub mod snapshots;
pub mod storage;
pub mod synctex;
pub mod templates;

pub use auth::{AuthClaims, AuthService};
pub use compiler::{
    detect_toolchain, resolve_tectonic_bin, CompileBackend, DockerSandboxBackend,
    DockerSandboxConfig, LocalTeXLiveBackend,
};
pub use db::ProjectRepository;
pub use diff::compute_file_diff;
pub use error::CoreError;
pub use log_parser::parse_latex_log;
pub use models::*;
pub use path_safety::{
    clean_canonical_path, normalize_display_path, resolve_within, sanitize_rel_path,
};
pub use snapshots::SnapshotService;
pub use storage::ProjectStorage;
pub use synctex::SyncTexService;