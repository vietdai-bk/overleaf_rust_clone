use crate::ServerConfig;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[cfg(windows)]
fn configure_hidden(cmd: &mut Command) {
    use std::os::windows::process::CommandExt;
    cmd.creation_flags(CREATE_NO_WINDOW);
}

#[derive(Debug, Default)]
struct CliArgs {
    desktop_web: bool,
    no_open: bool,
    port: Option<u16>,
    stop: bool,
    status: bool,
    help: bool,
}

#[derive(Debug, serde::Serialize, serde::Deserialize)]
struct LocalState {
    pid: u32,
    port: u16,
    url: String,
}

fn parse_args() -> Result<CliArgs, String> {
    let mut cli = CliArgs::default();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--desktop-web" | "--open-browser" => cli.desktop_web = true,
            "--no-open" => cli.no_open = true,
            "--stop" => cli.stop = true,
            "--status" => cli.status = true,
            "-h" | "--help" => cli.help = true,
            "--port" => {
                let val = args
                    .next()
                    .ok_or_else(|| "missing value after --port".to_string())?;
                let parsed = val
                    .parse::<u16>()
                    .map_err(|_| format!("invalid port value: {val}"))?;
                cli.port = Some(parsed);
            }
            other if other.starts_with("--port=") => {
                let val = &other["--port=".len()..];
                let parsed = val
                    .parse::<u16>()
                    .map_err(|_| format!("invalid port value: {val}"))?;
                cli.port = Some(parsed);
            }
            other => {
                return Err(format!("unknown argument: {other}"));
            }
        }
    }
    Ok(cli)
}

fn print_help() {
    println!(
        "FerroTeX Server / Local Web Launcher\n\n\
         Usage:\n  \
           ferrotex-server [OPTIONS]\n\n\
         Options:\n  \
           --desktop-web, --open-browser  Run in Local Web App mode (opens default browser)\n  \
           --no-open                      Do not automatically open the browser\n  \
           --port <PORT>                  Listen on a specific port on 127.0.0.1\n  \
           --status                       Check whether a Local Web instance is running\n  \
           --stop                         Stop the running Local Web instance\n  \
           -h, --help                     Show this help message"
    );
}

fn resolve_local_paths() -> (PathBuf, PathBuf) {
    if let Ok(env_data) = std::env::var("FERROTEX_DATA_DIR") {
        let trimmed = env_data.trim();
        if !trimmed.is_empty() {
            let data_dir = PathBuf::from(trimmed);
            let state_base = data_dir
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .map(Path::to_path_buf)
                .unwrap_or_else(|| data_dir.clone());
            return (data_dir, state_base.join("ferrotex-local.json"));
        }
    }

    let base = default_app_data_base();
    (base.join("data"), base.join("ferrotex-local.json"))
}

fn default_app_data_base() -> PathBuf {
    #[cfg(windows)]
    {
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            let trimmed = local.trim();
            if !trimmed.is_empty() {
                return PathBuf::from(trimmed).join("FerroTeX");
            }
        }
        if let Ok(profile) = std::env::var("USERPROFILE") {
            let trimmed = profile.trim();
            if !trimmed.is_empty() {
                return PathBuf::from(trimmed).join("FerroTeX");
            }
        }
        PathBuf::from(".")
    }
    #[cfg(not(windows))]
    {
        if let Ok(xdg) = std::env::var("XDG_DATA_HOME") {
            let trimmed = xdg.trim();
            if !trimmed.is_empty() {
                return PathBuf::from(trimmed).join("ferrotex");
            }
        }
        if let Ok(home) = std::env::var("HOME") {
            let trimmed = home.trim();
            if !trimmed.is_empty() {
                return PathBuf::from(trimmed).join(".local/share/ferrotex");
            }
        }
        PathBuf::from(".")
    }
}

fn read_state(state_file: &Path) -> Option<LocalState> {
    let raw = std::fs::read_to_string(state_file).ok()?;
    serde_json::from_str::<LocalState>(&raw).ok()
}

fn write_state(state_file: &Path, state: &LocalState) -> std::io::Result<()> {
    if let Some(parent) = state_file.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(state)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    std::fs::write(state_file, json)
}

fn remove_state_if_owner(state_file: &Path, pid: u32) {
    if let Some(state) = read_state(state_file) {
        if state.pid == pid {
            let _ = std::fs::remove_file(state_file);
        }
    }
}

async fn is_health_ok(port: u16) -> bool {
    let addr = format!("127.0.0.1:{port}");
    let connect = tokio::time::timeout(Duration::from_millis(500), TcpStream::connect(&addr)).await;
    let Ok(Ok(mut stream)) = connect else {
        return false;
    };

    let req = b"GET /api/health HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n";
    if tokio::time::timeout(Duration::from_millis(500), stream.write_all(req))
        .await
        .is_err()
    {
        return false;
    }

    let mut resp = String::new();
    if tokio::time::timeout(Duration::from_millis(500), stream.read_to_string(&mut resp))
        .await
        .is_err()
    {
        return false;
    }

    resp.contains("200 OK") && resp.contains("\"status\":\"ok\"")
}

fn open_browser(url: &str) {
    #[cfg(windows)]
    {
        let mut cmd = Command::new("cmd");
        configure_hidden(&mut cmd);
        let res = cmd
            .args(["/C", "start", "", url])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        if res.is_err() {
            eprintln!("Could not open a browser automatically. Open this URL manually: {url}");
        }
    }
    #[cfg(not(windows))]
    {
        for bin in ["xdg-open", "sensible-browser", "google-chrome", "chromium", "firefox"] {
            let res = Command::new(bin)
                .arg(url)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn();
            if res.is_ok() {
                return;
            }
        }
        eprintln!("Could not open a browser automatically. Open this URL manually: {url}");
    }
}

fn pick_local_port(explicit_port: Option<u16>) -> u16 {
    if let Some(port) = explicit_port {
        return port;
    }
    if let Ok(env_port) = std::env::var("FERROTEX_PORT") {
        if let Ok(parsed) = env_port.trim().parse::<u16>() {
            return parsed;
        }
    }
    if let Ok(listener) = std::net::TcpListener::bind(("127.0.0.1", 8080)) {
        drop(listener);
        return 8080;
    }
    0
}

fn terminate_process(pid: u32) -> bool {
    #[cfg(windows)]
    {
        let mut cmd = Command::new("taskkill");
        configure_hidden(&mut cmd);
        cmd.args(["/PID", &pid.to_string(), "/T", "/F"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    }
    #[cfg(not(windows))]
    {
        Command::new("kill")
            .arg("-TERM")
            .arg(pid.to_string())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    }
}

async fn handle_status(state_file: &Path) -> i32 {
    let Some(state) = read_state(state_file) else {
        println!("FerroTeX Local Web is not running.");
        return 1;
    };
    if is_health_ok(state.port).await {
        println!(
            "FerroTeX Local Web is running (pid={}, url={})",
            state.pid, state.url
        );
        0
    } else {
        let _ = std::fs::remove_file(state_file);
        println!("FerroTeX Local Web is not running (cleaned up stale state file).");
        1
    }
}

async fn handle_stop(state_file: &Path) -> i32 {
    let Some(state) = read_state(state_file) else {
        println!("FerroTeX Local Web is not running.");
        return 0;
    };

    if is_health_ok(state.port).await {
        let _ = terminate_process(state.pid);
        for _ in 0..30 {
            if !is_health_ok(state.port).await {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    let _ = std::fs::remove_file(state_file);
    println!("Stopped FerroTeX Local Web (pid={}).", state.pid);
    0
}

async fn wait_for_shutdown(handle: tokio::task::JoinHandle<()>) {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        let mut sigterm = signal(SignalKind::terminate()).ok();
        tokio::select! {
            _ = handle => {},
            _ = tokio::signal::ctrl_c() => {
                tracing::info!("Received Ctrl+C, shutting down FerroTeX Local Web");
            },
            _ = async {
                if let Some(ref mut s) = sigterm {
                    s.recv().await;
                } else {
                    std::future::pending::<()>().await;
                }
            } => {
                tracing::info!("Received SIGTERM, shutting down FerroTeX Local Web");
            },
        }
    }
    #[cfg(not(unix))]
    {
        tokio::select! {
            _ = handle => {},
            _ = tokio::signal::ctrl_c() => {
                tracing::info!("Received Ctrl+C, shutting down FerroTeX Local Web");
            },
        }
    }
}

pub async fn run_cli(
    default_desktop_web: bool,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let mut cli = match parse_args() {
        Ok(c) => c,
        Err(msg) => {
            eprintln!("Error: {msg}\nRun with --help for usage.");
            std::process::exit(2);
        }
    };

    if default_desktop_web {
        cli.desktop_web = true;
    }

    if cli.help {
        print_help();
        return Ok(());
    }

    let (local_data_dir, state_file) = resolve_local_paths();

    if cli.status {
        std::process::exit(handle_status(&state_file).await);
    }
    if cli.stop {
        std::process::exit(handle_stop(&state_file).await);
    }

    tracing_subscriber::registry()
        .with(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "ferrotex_server=info,ferrotex_core=info,tower_http=info".into()),
        )
        .with(tracing_subscriber::fmt::layer())
        .init();

    if !cli.desktop_web {
        let mut config = ServerConfig::from_env();
        if let Some(port) = cli.port {
            config.port = port;
        }
        let (_addr, handle) = crate::start_server(config).await?;
        let _ = handle.await;
        return Ok(());
    }

    // Local Web App mode: reuse existing healthy instance if present.
    if let Some(existing) = read_state(&state_file) {
        if is_health_ok(existing.port).await {
            println!("FerroTeX Local Web is already running at {}", existing.url);
            if !cli.no_open {
                open_browser(&existing.url);
            }
            return Ok(());
        }
        let _ = std::fs::remove_file(&state_file);
    }

    let mut config = ServerConfig::from_env();
    config.host = "127.0.0.1".to_string();
    config.port = pick_local_port(cli.port);
    config.data_dir = local_data_dir.clone();
    if std::env::var("FERROTEX_STATIC_DIR")
        .map(|s| s.trim().is_empty())
        .unwrap_or(true)
    {
        config.static_dir = None;
    }

    let (addr, handle) = crate::start_server(config).await?;
    let url = format!("http://127.0.0.1:{}/", addr.port());
    let pid = std::process::id();

    let state = LocalState {
        pid,
        port: addr.port(),
        url: url.clone(),
    };
    if let Err(err) = write_state(&state_file, &state) {
        tracing::warn!(?err, path = %state_file.display(), "Failed to write local state file");
    }

    println!("==========================================");
    println!("FerroTeX Local Web running at {url}");
    println!("Data directory: {}", local_data_dir.display());
    println!("State file:     {}", state_file.display());
    println!("To stop:        Ctrl+C or run with --stop");
    println!("==========================================");

    if !cli.no_open {
        let open_url = url.clone();
        std::thread::spawn(move || open_browser(&open_url));
    }

    let abort_handle = handle.abort_handle();
    wait_for_shutdown(handle).await;
    abort_handle.abort();
    remove_state_if_owner(&state_file, pid);
    Ok(())
}
