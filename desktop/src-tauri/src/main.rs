#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use ferrotex_server::ServerConfig;
use std::path::PathBuf;
use tauri::{Manager, WebviewUrl};

fn main() {
    let remote_url = std::env::var("FERROTEX_REMOTE_URL")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    tauri::Builder::default()
        .setup(move |app| {
            let target_url = if let Some(url) = remote_url.clone() {
                url
            } else {
                let data_dir = app
                    .path()
                    .app_data_dir()
                    .unwrap_or_else(|_| PathBuf::from("./data"));

                let static_dir = resolve_static_dir();
                let compiler_backend = std::env::var("FERROTEX_COMPILER_BACKEND")
                    .unwrap_or_else(|_| "local".to_string());
                let docker_image = std::env::var("FERROTEX_DOCKER_IMAGE")
                    .unwrap_or_else(|_| "ferrotex-texlive:latest".to_string());

                let config = ServerConfig {
                    host: "127.0.0.1".to_string(),
                    port: 0,
                    data_dir,
                    static_dir,
                    auth_required: false,
                    jwt_secret: std::env::var("FERROTEX_JWT_SECRET").ok(),
                    compiler_backend,
                    docker_image,
                };

                let runtime = tokio::runtime::Runtime::new()
                    .expect("failed to initialize tokio runtime");
                let (addr, handle) = runtime
                    .block_on(ferrotex_server::start_server(config))
                    .expect("failed to start embedded FerroTeX server");

                // Keep the tokio runtime and server handle alive for the lifetime of the app.
                std::thread::spawn(move || {
                    let _ = runtime.block_on(handle);
                });

                format!("http://{addr}")
            };

            if let Some(window) = app.get_webview_window("main") {
                if let Ok(parsed) = target_url.parse() {
                    let _ = window.navigate(parsed);
                }
            } else {
                let parsed: tauri::Url = target_url.parse()?;
                tauri::WebviewWindowBuilder::new(app, "main", WebviewUrl::External(parsed))
                    .title("FerroTeX — LaTeX Studio")
                    .inner_size(1440.0, 900.0)
                    .min_inner_size(960.0, 640.0)
                    .build()?;
            }

            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running FerroTeX desktop application");
}

fn resolve_static_dir() -> Option<PathBuf> {
    if let Ok(dir) = std::env::var("FERROTEX_STATIC_DIR") {
        let p = PathBuf::from(dir);
        if p.join("index.html").exists() {
            return Some(p);
        }
    }
    let candidates = [
        PathBuf::from("./web/dist"),
        PathBuf::from("../../web/dist"),
    ];
    candidates
        .into_iter()
        .find(|p| p.join("index.html").exists())
}
