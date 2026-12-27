pub mod auth_mw;
pub mod collab;
pub mod embedded_ui;
pub mod launcher;
pub mod routes;
pub mod state;
pub mod ws;

use axum::http::{header, HeaderValue};
use axum::middleware::{self, Next};
use axum::routing::get;
use axum::Router;
use ferrotex_core::{
    clean_canonical_path, detect_toolchain, AuthService, CompileBackend, DockerSandboxBackend,
    DockerSandboxConfig, LocalTeXLiveBackend, ProjectRepository, ProjectRole, ProjectStorage,
};
use state::AppState;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tower_http::cors::{AllowOrigin, Any, CorsLayer};
use tower_http::services::{ServeDir, ServeFile};
use tower_http::trace::TraceLayer;

fn parse_bool_env(name: &str, default: bool) -> bool {
    std::env::var(name)
        .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
        .unwrap_or(default)
}

async fn security_headers(
    req: axum::extract::Request,
    next: Next,
) -> axum::response::Response {
    let mut resp = next.run(req).await;
    let headers = resp.headers_mut();
    headers.entry(header::X_CONTENT_TYPE_OPTIONS).or_insert_with(|| HeaderValue::from_static("nosniff"));
    headers.entry(header::X_FRAME_OPTIONS).or_insert_with(|| HeaderValue::from_static("SAMEORIGIN"));
    headers.entry(header::REFERRER_POLICY).or_insert_with(|| HeaderValue::from_static("no-referrer"));
    resp
}

#[derive(Debug, Clone)]
pub struct ServerConfig {
    pub host: String,
    pub port: u16,
    pub data_dir: PathBuf,
    pub static_dir: Option<PathBuf>,
    pub auth_required: bool,
    pub allow_register: bool,
    pub allow_guest_share: bool,
    pub cors_origin: Option<String>,
    pub jwt_secret: Option<String>,
    pub compiler_backend: String,
    pub docker_image: String,
}

impl ServerConfig {
    pub fn from_env() -> Self {
        let host = std::env::var("FERROTEX_HOST").unwrap_or_else(|_| "127.0.0.1".to_string());
        let port: u16 = std::env::var("FERROTEX_PORT")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(8080);
        let data_dir = PathBuf::from(
            std::env::var("FERROTEX_DATA_DIR").unwrap_or_else(|_| "./data".to_string()),
        );
        let static_dir = match std::env::var("FERROTEX_STATIC_DIR") {
            Ok(val) => {
                let trimmed = val.trim();
                if trimmed.is_empty() {
                    None
                } else {
                    Some(PathBuf::from(trimmed))
                }
            }
            Err(_) => Some(PathBuf::from("./web/dist")),
        };
        let auth_required = parse_bool_env("FERROTEX_AUTH_REQUIRED", false);
        let allow_register = parse_bool_env("FERROTEX_ALLOW_REGISTER", true);
        let allow_guest_share = parse_bool_env("FERROTEX_ALLOW_GUEST_SHARE", true);
        let cors_origin = std::env::var("FERROTEX_CORS_ORIGIN")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let jwt_secret = std::env::var("FERROTEX_JWT_SECRET").ok();
        let compiler_backend = std::env::var("FERROTEX_COMPILER_BACKEND")
            .unwrap_or_else(|_| "local".to_string())
            .trim()
            .to_ascii_lowercase();
        let docker_image = std::env::var("FERROTEX_DOCKER_IMAGE")
            .unwrap_or_else(|_| "ferrotex-texlive:latest".to_string());

        Self {
            host,
            port,
            data_dir,
            static_dir,
            auth_required,
            allow_register,
            allow_guest_share,
            cors_origin,
            jwt_secret,
            compiler_backend,
            docker_image,
        }
    }
}

pub async fn start_server(
    config: ServerConfig,
) -> Result<(SocketAddr, tokio::task::JoinHandle<()>), Box<dyn std::error::Error + Send + Sync>> {
    tokio::fs::create_dir_all(&config.data_dir).await?;
    let data_dir = clean_canonical_path(tokio::fs::canonicalize(&config.data_dir).await?);
    let db_path = data_dir.join("ferrotex.db");
    let repo = ProjectRepository::connect(&db_path).await?;
    let storage = ProjectStorage::new(&data_dir);
    for proj in repo.list_projects().await? {
        if let Some(ref sd) = proj.source_dir {
            let trimmed = sd.trim();
            if !trimmed.is_empty() {
                storage.set_custom_src_dir(&proj.id, Some(PathBuf::from(trimmed)));
            }
        }
    }
    let toolchain = detect_toolchain();

    let (compiler, backend_name): (Arc<dyn CompileBackend>, String) =
        if config.compiler_backend == "docker" {
            let docker_cfg = DockerSandboxConfig {
                image: config.docker_image.clone(),
                ..DockerSandboxConfig::default()
            };
            (
                Arc::new(DockerSandboxBackend::new(docker_cfg)),
                "docker".to_string(),
            )
        } else {
            (
                Arc::new(LocalTeXLiveBackend::default()),
                "local".to_string(),
            )
        };

    let auth = Arc::new(AuthService::load_or_create(&data_dir, config.jwt_secret).await?);
    let local_user = repo.ensure_local_user().await?;

    if let (Ok(admin_email), Ok(admin_pass)) = (
        std::env::var("FERROTEX_BOOTSTRAP_ADMIN_EMAIL"),
        std::env::var("FERROTEX_BOOTSTRAP_ADMIN_PASSWORD"),
    ) {
        let email = admin_email.trim();
        let pass = admin_pass.trim();
        if !email.is_empty() && !pass.is_empty() {
            let name = std::env::var("FERROTEX_BOOTSTRAP_ADMIN_NAME")
                .unwrap_or_else(|_| "Administrator".to_string());
            let hash = AuthService::hash_password(pass)?;
            let admin = repo.bootstrap_admin_user(email, &name, &hash).await?;
            tracing::info!(admin_email = %admin.email, "Bootstrapped admin account");
        }
    }

    tracing::info!(
        ?toolchain,
        compiler_backend = %backend_name,
        auth_required = config.auth_required,
        allow_register = config.allow_register,
        allow_guest_share = config.allow_guest_share,
        data_dir = %data_dir.display(),
        "FerroTeX starting"
    );

    let state = AppState::new(
        repo,
        storage,
        compiler,
        backend_name,
        toolchain,
        auth,
        config.auth_required,
        config.allow_register,
        config.allow_guest_share,
        local_user.clone(),
    );

    if !config.auth_required && state.repo.list_projects().await?.is_empty() {
        let seeded = routes::create_project_from_template(
            &state,
            "FerroTeX Sample Paper",
            "paper",
            None,
            None,
            Some(&local_user.id),
        )
        .await?;
        let _ = state
            .repo
            .add_project_member(&seeded.id, &local_user.id, ProjectRole::Owner)
            .await;
        tracing::info!(project_id = %seeded.id, "Seeded initial sample project");
    }

    let flusher_state = state.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(2));
        let mut ticks: u64 = 0;
        loop {
            interval.tick().await;
            ticks = ticks.wrapping_add(1);
            if ticks.is_multiple_of(30) {
                let evicted = flusher_state
                    .collab
                    .evict_idle_rooms(&flusher_state.storage)
                    .await;
                if evicted > 0 {
                    tracing::debug!(evicted, "Evicted idle CRDT rooms");
                }
            } else {
                flusher_state
                    .collab
                    .flush_all_dirty(&flusher_state.storage)
                    .await;
            }
        }
    });

    let cors = match config.cors_origin.as_deref() {
        Some(origin) => match HeaderValue::from_str(origin) {
            Ok(val) => CorsLayer::new()
                .allow_origin(AllowOrigin::exact(val))
                .allow_methods(Any)
                .allow_headers(Any),
            Err(_) => CorsLayer::new()
                .allow_origin(Any)
                .allow_methods(Any)
                .allow_headers(Any),
        },
        None => CorsLayer::new()
            .allow_origin(Any)
            .allow_methods(Any)
            .allow_headers(Any),
    };

    let app = Router::new()
        .nest("/api", routes::api_router())
        .route("/ws/projects/{id}", get(ws::project_ws))
        .route("/ws/doc/{id}", get(ws::doc_ws))
        .with_state(state);

    let app = match config.static_dir {
        Some(static_dir) if static_dir.exists() && static_dir.join("index.html").exists() => {
            let index_file = static_dir.join("index.html");
            tracing::info!(static_dir = %static_dir.display(), "Serving frontend SPA from disk");
            let serve_dir = ServeDir::new(&static_dir).not_found_service(ServeFile::new(index_file));
            app.fallback_service(serve_dir)
        }
        _ => {
            tracing::info!("Serving embedded frontend SPA");
            app.fallback(embedded_ui::serve_embedded_spa)
        }
    };

    let app = app
        .layer(middleware::from_fn(security_headers))
        .layer(cors)
        .layer(TraceLayer::new_for_http());

    let addr: SocketAddr = format!("{}:{}", config.host, config.port).parse()?;
    let listener = tokio::net::TcpListener::bind(addr).await?;
    let local_addr = listener.local_addr()?;
    tracing::info!("FerroTeX listening on http://{local_addr}");

    let handle = tokio::spawn(async move {
        if let Err(err) = axum::serve(listener, app).await {
            tracing::error!(?err, "FerroTeX server terminated with error");
        }
    });

    Ok((local_addr, handle))
}
