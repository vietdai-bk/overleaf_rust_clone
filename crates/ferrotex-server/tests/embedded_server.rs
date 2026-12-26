use ferrotex_server::ServerConfig;
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

async fn http_json(
    addr: std::net::SocketAddr,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (u16, String) {
    let mut stream = TcpStream::connect(addr).await.unwrap();
    let payload = body.map(|b| serde_json::to_string(&b).unwrap()).unwrap_or_default();
    let req = if payload.is_empty() {
        format!("{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n")
    } else {
        format!(
            "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
            payload.len()
        )
    };
    stream.write_all(req.as_bytes()).await.unwrap();
    let mut raw = String::new();
    stream.read_to_string(&mut raw).await.unwrap();
    let status_line = raw.lines().next().unwrap_or("");
    let code: u16 = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let body_str = raw.split("\r\n\r\n").nth(1).unwrap_or("").to_string();
    (code, body_str)
}

#[tokio::test]
async fn embedded_server_starts_on_ephemeral_port_and_serves_health() {
    let tmp = tempfile::tempdir().unwrap();
    let config = ServerConfig {
        host: "127.0.0.1".to_string(),
        port: 0,
        data_dir: tmp.path().to_path_buf(),
        static_dir: None,
        auth_required: false,
        jwt_secret: None,
        compiler_backend: "local".to_string(),
        docker_image: "ferrotex-texlive:latest".to_string(),
    };

    let (addr, handle) = ferrotex_server::start_server(config).await.unwrap();
    assert_ne!(addr.port(), 0);

    let (code, body) = http_json(addr, "GET", "/api/health", None).await;
    handle.abort();

    assert_eq!(code, 200, "unexpected status: {code} body: {body}");
    assert!(
        body.contains("\"compiler_backend\":\"local\""),
        "missing compiler_backend in health response: {body}"
    );
    assert!(
        body.contains("\"local_fs_enabled\":true"),
        "missing local_fs_enabled in health response: {body}"
    );
}

#[tokio::test]
async fn custom_source_dir_create_move_and_safe_delete() {
    let data_tmp = tempfile::tempdir().unwrap();
    let ext_empty = tempfile::tempdir().unwrap();
    let ext_existing = tempfile::tempdir().unwrap();
    let ext_moved = tempfile::tempdir().unwrap();

    // Seed an existing LaTeX project in `ext_existing` (must NOT be overwritten!).
    let original_tex = "\\documentclass{article}\n\\begin{document}\nExisting paper.\n\\end{document}\n";
    tokio::fs::write(ext_existing.path().join("paper.tex"), original_tex)
        .await
        .unwrap();
    tokio::fs::create_dir_all(ext_existing.path().join(".git"))
        .await
        .unwrap();
    tokio::fs::write(ext_existing.path().join(".git/HEAD"), "ref: refs/heads/main\n")
        .await
        .unwrap();

    let config = ServerConfig {
        host: "127.0.0.1".to_string(),
        port: 0,
        data_dir: data_tmp.path().to_path_buf(),
        static_dir: None,
        auth_required: false,
        jwt_secret: None,
        compiler_backend: "local".to_string(),
        docker_image: "ferrotex-texlive:latest".to_string(),
    };

    let (addr, handle) = ferrotex_server::start_server(config).await.unwrap();

    // 1. Empty external folder -> seeds main.tex into external folder, build/ stays in data_dir.
    let (code, body) = http_json(
        addr,
        "POST",
        "/api/projects",
        Some(json!({
            "name": "External Empty",
            "template": "blank",
            "compiler": "pdflatex",
            "source_dir": ext_empty.path().to_string_lossy(),
        })),
    )
    .await;
    assert_eq!(code, 201, "create empty failed: {body}");
    let p1: Value = serde_json::from_str(&body).unwrap();
    let p1_id = p1["id"].as_str().unwrap().to_string();
    assert!(ext_empty.path().join("main.tex").exists());
    assert!(data_tmp.path().join("projects").join(&p1_id).join("build").exists());

    // 2. Pre-populated external folder -> preserves paper.tex, detects main_file, skips .git.
    let (code, body) = http_json(
        addr,
        "POST",
        "/api/projects",
        Some(json!({
            "name": "External Existing",
            "template": "paper",
            "compiler": "pdflatex",
            "source_dir": ext_existing.path().to_string_lossy(),
        })),
    )
    .await;
    assert_eq!(code, 201, "create existing failed: {body}");
    let p2: Value = serde_json::from_str(&body).unwrap();
    let p2_id = p2["id"].as_str().unwrap().to_string();
    assert_eq!(p2["main_file"].as_str(), Some("paper.tex"));
    let disk_tex = tokio::fs::read_to_string(ext_existing.path().join("paper.tex"))
        .await
        .unwrap();
    assert_eq!(disk_tex, original_tex);

    let (code, files_body) = http_json(addr, "GET", &format!("/api/projects/{p2_id}/files"), None).await;
    assert_eq!(code, 200, "list files failed: {files_body}");
    assert!(!files_body.contains(".git"), ".git should be hidden: {files_body}");
    assert!(files_body.contains("paper.tex"));

    // 3. Move source_dir with copy_files: true -> copies paper.tex into ext_moved.
    let (code, body) = http_json(
        addr,
        "PATCH",
        &format!("/api/projects/{p2_id}"),
        Some(json!({
            "source_dir": ext_moved.path().to_string_lossy(),
            "copy_files": true,
        })),
    )
    .await;
    assert_eq!(code, 200, "patch source_dir failed: {body}");
    assert!(ext_moved.path().join("paper.tex").exists());
    let (code, read_body) = http_json(
        addr,
        "GET",
        &format!("/api/projects/{p2_id}/file?path=paper.tex"),
        None,
    )
    .await;
    assert_eq!(code, 200, "read moved file failed: {read_body}");
    assert!(read_body.contains("Existing paper."));

    // 4. Delete project -> removes DB + internal build dir, preserves external source folders!
    let (code, _) = http_json(addr, "DELETE", &format!("/api/projects/{p2_id}"), None).await;
    assert_eq!(code, 204);
    assert!(!data_tmp.path().join("projects").join(&p2_id).exists());
    assert!(ext_moved.path().join("paper.tex").exists());
    assert!(ext_existing.path().join("paper.tex").exists());

    // Also compile p1 to make sure external src + internal build works end-to-end.
    if ferrotex_core::detect_toolchain().pdflatex && ferrotex_core::detect_toolchain().latexmk {
        let (code, comp_body) = http_json(
            addr,
            "POST",
            &format!("/api/projects/{p1_id}/compile"),
            Some(json!({ "clean": true })),
        )
        .await;
        assert_eq!(code, 200, "compile failed: {comp_body}");
        let comp: Value = serde_json::from_str(&comp_body).unwrap();
        assert_eq!(comp["success"], json!(true), "compile not ok: {comp_body}");
        assert_eq!(comp["pdf_ready"], json!(true));
    }

    handle.abort();
}
