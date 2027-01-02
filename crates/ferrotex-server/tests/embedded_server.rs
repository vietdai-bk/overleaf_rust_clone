use ferrotex_core::{AuthService, ProjectRepository};
use ferrotex_server::ServerConfig;
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

async fn http_json_auth(
    addr: std::net::SocketAddr,
    method: &str,
    path: &str,
    body: Option<Value>,
    bearer: Option<&str>,
) -> (u16, String) {
    let mut stream = TcpStream::connect(addr).await.unwrap();
    let payload = body
        .map(|b| serde_json::to_string(&b).unwrap())
        .unwrap_or_default();
    let auth_hdr = bearer
        .map(|t| format!("Authorization: Bearer {t}\r\n"))
        .unwrap_or_default();
    let req = if payload.is_empty() {
        format!("{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\n{auth_hdr}Connection: close\r\n\r\n")
    } else {
        format!(
            "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\n{auth_hdr}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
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

async fn http_json(
    addr: std::net::SocketAddr,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (u16, String) {
    http_json_auth(addr, method, path, body, None).await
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
        allow_register: true,
        allow_guest_share: true,
        cors_origin: None,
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
    let original_tex =
        "\\documentclass{article}\n\\begin{document}\nExisting paper.\n\\end{document}\n";
    tokio::fs::write(ext_existing.path().join("paper.tex"), original_tex)
        .await
        .unwrap();
    tokio::fs::create_dir_all(ext_existing.path().join(".git"))
        .await
        .unwrap();
    tokio::fs::write(
        ext_existing.path().join(".git/HEAD"),
        "ref: refs/heads/main\n",
    )
    .await
    .unwrap();

    let config = ServerConfig {
        host: "127.0.0.1".to_string(),
        port: 0,
        data_dir: data_tmp.path().to_path_buf(),
        static_dir: None,
        auth_required: false,
        allow_register: true,
        allow_guest_share: true,
        cors_origin: None,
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

    let (code, files_body) =
        http_json(addr, "GET", &format!("/api/projects/{p2_id}/files"), None).await;
    assert_eq!(code, 200, "list files failed: {files_body}");
    assert!(
        !files_body.contains(".git"),
        ".git should be hidden: {files_body}"
    );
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

#[tokio::test]
async fn hardened_auth_admin_provisioning_revocation_and_rate_limit() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = ProjectRepository::connect(&tmp.path().join("ferrotex.db"))
        .await
        .unwrap();
    let admin_hash = AuthService::hash_password("AdminSecret!123").unwrap();
    repo.bootstrap_admin_user("admin@lab.test", "Lab Admin", &admin_hash)
        .await
        .unwrap();

    let config = ServerConfig {
        host: "127.0.0.1".to_string(),
        port: 0,
        data_dir: tmp.path().to_path_buf(),
        static_dir: None,
        auth_required: true,
        allow_register: false,
        allow_guest_share: false,
        cors_origin: Some("https://latex.example.test".to_string()),
        jwt_secret: Some("test-hardened-jwt-secret-key-0123456789".to_string()),
        compiler_backend: "local".to_string(),
        docker_image: "ferrotex-texlive:latest".to_string(),
    };

    let (addr, handle) = ferrotex_server::start_server(config).await.unwrap();

    // 1. Health hides default_data_dir in auth mode and reports closed policies.
    let (code, health_body) = http_json(addr, "GET", "/api/health", None).await;
    assert_eq!(code, 200);
    assert!(health_body.contains("\"allow_register\":false"));
    assert!(health_body.contains("\"allow_guest_share\":false"));
    assert!(!health_body.contains("default_data_dir"));

    // 2. Public registration is blocked (403).
    let (code, _) = http_json(
        addr,
        "POST",
        "/api/auth/register",
        Some(json!({
            "email": "intruder@lab.test",
            "display_name": "Intruder",
            "password": "Password123!"
        })),
    )
    .await;
    assert_eq!(code, 403);

    // 3. Admin logs in and provisions a user.
    let (code, login_body) = http_json(
        addr,
        "POST",
        "/api/auth/login",
        Some(json!({ "email": "admin@lab.test", "password": "AdminSecret!123" })),
    )
    .await;
    assert_eq!(code, 200, "admin login failed: {login_body}");
    let admin_login: Value = serde_json::from_str(&login_body).unwrap();
    let admin_token = admin_login["token"].as_str().unwrap().to_string();
    assert_eq!(admin_login["user"]["is_admin"], json!(true));

    let (code, created_body) = http_json_auth(
        addr,
        "POST",
        "/api/admin/users",
        Some(json!({
            "email": "member@lab.test",
            "display_name": "Member",
            "password": "MemberPass!123"
        })),
        Some(&admin_token),
    )
    .await;
    assert_eq!(code, 201, "admin create user failed: {created_body}");
    let created: Value = serde_json::from_str(&created_body).unwrap();
    let member_id = created["id"].as_str().unwrap().to_string();

    // 4. Member logs in, cannot access /api/admin/users (403).
    let (code, member_login_body) = http_json(
        addr,
        "POST",
        "/api/auth/login",
        Some(json!({ "email": "member@lab.test", "password": "MemberPass!123" })),
    )
    .await;
    assert_eq!(code, 200);
    let member_token = serde_json::from_str::<Value>(&member_login_body).unwrap()["token"]
        .as_str()
        .unwrap()
        .to_string();

    let (code, _) = http_json_auth(addr, "GET", "/api/admin/users", None, Some(&member_token)).await;
    assert_eq!(code, 403);

    // 5. Anonymous guest join is blocked when allow_guest_share=false (403).
    let (code, proj_body) = http_json_auth(
        addr,
        "POST",
        "/api/projects",
        Some(json!({ "name": "Private", "template": "blank" })),
        Some(&member_token),
    )
    .await;
    assert_eq!(code, 201);
    let proj_id = serde_json::from_str::<Value>(&proj_body).unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let (code, link_body) = http_json_auth(
        addr,
        "POST",
        &format!("/api/projects/{proj_id}/share-links"),
        Some(json!({ "role": "viewer" })),
        Some(&member_token),
    )
    .await;
    assert_eq!(code, 201);
    let share_tok = serde_json::from_str::<Value>(&link_body).unwrap()["token"]
        .as_str()
        .unwrap()
        .to_string();
    let (code, _) = http_json(
        addr,
        "POST",
        &format!("/api/share/{share_tok}/join"),
        Some(json!({ "display_name": "Freeloader" })),
    )
    .await;
    assert_eq!(code, 403);

    // 6. Admin disables member -> existing JWT immediately returns 401!
    let (code, _) = http_json_auth(
        addr,
        "PATCH",
        &format!("/api/admin/users/{member_id}"),
        Some(json!({ "disabled": true })),
        Some(&admin_token),
    )
    .await;
    assert_eq!(code, 200);
    let (code, _) = http_json_auth(addr, "GET", "/api/auth/me", None, Some(&member_token)).await;
    assert_eq!(code, 401);

    // 7. Login brute-force protection triggers 429 after 8 failed attempts.
    for i in 0..8 {
        let (code, _) = http_json(
            addr,
            "POST",
            "/api/auth/login",
            Some(json!({ "email": "brute@lab.test", "password": format!("wrong-{i}") })),
        )
        .await;
        assert_eq!(code, 401);
    }
    let (code, _) = http_json(
        addr,
        "POST",
        "/api/auth/login",
        Some(json!({ "email": "brute@lab.test", "password": "wrong-final" })),
    )
    .await;
    assert_eq!(code, 429);

    handle.abort();
}

async fn http_multipart(
    addr: std::net::SocketAddr,
    path: &str,
    boundary: &str,
    body: &[u8],
) -> (u16, String) {
    let mut stream = TcpStream::connect(addr).await.unwrap();
    let header = format!(
        "POST {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: multipart/form-data; boundary={boundary}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(header.as_bytes()).await.unwrap();
    stream.write_all(body).await.unwrap();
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
async fn upload_folder_nested_and_move_entries_via_rename() {
    let data_tmp = tempfile::tempdir().unwrap();
    let config = ServerConfig {
        host: "127.0.0.1".to_string(),
        port: 0,
        data_dir: data_tmp.path().to_path_buf(),
        static_dir: None,
        auth_required: false,
        allow_register: true,
        allow_guest_share: true,
        cors_origin: None,
        jwt_secret: None,
        compiler_backend: "local".to_string(),
        docker_image: "ferrotex-texlive:latest".to_string(),
    };

    let (addr, handle) = ferrotex_server::start_server(config).await.unwrap();

    // Create a project.
    let (code, body) = http_json(
        addr,
        "POST",
        "/api/projects",
        Some(json!({ "name": "Folder Upload Test", "template": "blank" })),
    )
    .await;
    assert_eq!(code, 201, "{body}");
    let proj_id = serde_json::from_str::<Value>(&body).unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();

    // 1. Multipart upload into `assets` with nested relative paths, empty_dir, and .git/HEAD (must skip .git).
    let boundary = "----FerroTeXBoundaryTest";
    let mut mp = Vec::new();
    let push_text = |buf: &mut Vec<u8>, name: &str, val: &str| {
        buf.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{val}\r\n"
            )
            .as_bytes(),
        );
    };
    let push_file = |buf: &mut Vec<u8>, rel_path: &str, filename: &str, data: &[u8]| {
        push_text(buf, "path", rel_path);
        buf.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{filename}\"\r\nContent-Type: application/octet-stream\r\n\r\n"
            )
            .as_bytes(),
        );
        buf.extend_from_slice(data);
        buf.extend_from_slice(b"\r\n");
    };

    push_text(&mut mp, "dir", "assets");
    push_text(&mut mp, "empty_dir", "imgs/empty_sub");
    push_file(&mut mp, "imgs/fig1.png", "fig1.png", b"PNG1");
    push_file(&mut mp, "imgs/sub/fig2.png", "fig2.png", b"PNG2");
    push_file(&mut mp, ".git/HEAD", "HEAD", b"ref: refs/heads/main\n");
    mp.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());

    let (code, up_body) = http_multipart(
        addr,
        &format!("/api/projects/{proj_id}/upload"),
        boundary,
        &mp,
    )
    .await;
    assert_eq!(code, 200, "upload failed: {up_body}");
    let up_json: Value = serde_json::from_str(&up_body).unwrap();
    let uploaded = up_json["uploaded"].as_array().unwrap();
    assert_eq!(uploaded.len(), 2, "{up_body}");
    assert!(uploaded.iter().any(|v| v == "assets/imgs/fig1.png"));
    assert!(uploaded.iter().any(|v| v == "assets/imgs/sub/fig2.png"));
    assert_eq!(up_json["created_dirs"], json!(["assets/imgs/empty_sub"]));

    // 2. Verify file list includes empty_sub and excludes .git.
    let (code, list_body) = http_json(addr, "GET", &format!("/api/projects/{proj_id}/files"), None).await;
    assert_eq!(code, 200);
    assert!(list_body.contains("assets/imgs/empty_sub"), "{list_body}");
    assert!(list_body.contains("assets/imgs/fig1.png"), "{list_body}");
    assert!(list_body.contains("assets/imgs/sub/fig2.png"), "{list_body}");
    assert!(!list_body.contains(".git"), "{list_body}");

    // 3. Create notes.tex at root and move it into `chapters/notes.tex`.
    let (code, _) = http_json(
        addr,
        "PUT",
        &format!("/api/projects/{proj_id}/file"),
        Some(json!({ "path": "notes.tex", "content": "Hello notes" })),
    )
    .await;
    assert_eq!(code, 200);
    let (code, ren_body) = http_json(
        addr,
        "POST",
        &format!("/api/projects/{proj_id}/rename"),
        Some(json!({ "from": "notes.tex", "to": "chapters/notes.tex" })),
    )
    .await;
    assert_eq!(code, 200, "{ren_body}");
    assert_eq!(
        serde_json::from_str::<Value>(&ren_body).unwrap()["path"],
        "chapters/notes.tex"
    );

    // 4. Move main.tex into `src_doc/main.tex` and set it as main, then move folder `src_doc` -> `paper/src_doc` and verify main_file updates automatically.
    let (code, _) = http_json(
        addr,
        "POST",
        &format!("/api/projects/{proj_id}/rename"),
        Some(json!({ "from": "main.tex", "to": "src_doc/main.tex" })),
    )
    .await;
    assert_eq!(code, 200);
    let (code, folder_ren_body) = http_json(
        addr,
        "POST",
        &format!("/api/projects/{proj_id}/rename"),
        Some(json!({ "from": "src_doc", "to": "paper/src_doc" })),
    )
    .await;
    assert_eq!(code, 200, "{folder_ren_body}");
    let folder_ren_json: Value = serde_json::from_str(&folder_ren_body).unwrap();
    assert_eq!(folder_ren_json["path"], "paper/src_doc");
    assert_eq!(folder_ren_json["main_file"], "paper/src_doc/main.tex");

    // 5. Moving a folder into itself must fail with 400.
    let (code, _) = http_json(
        addr,
        "POST",
        &format!("/api/projects/{proj_id}/rename"),
        Some(json!({ "from": "chapters", "to": "chapters/sub/chapters" })),
    )
    .await;
    assert_eq!(code, 400);

    handle.abort();
}

#[tokio::test]
async fn collaboration_invite_roles_share_links_and_live_edit_sync() {
    let data_tmp = tempfile::tempdir().unwrap();
    let config = ServerConfig {
        host: "127.0.0.1".to_string(),
        port: 0,
        data_dir: data_tmp.path().to_path_buf(),
        static_dir: None,
        auth_required: true,
        allow_register: true,
        allow_guest_share: false,
        cors_origin: None,
        jwt_secret: Some("collab-test-secret-0123456789abcdef".to_string()),
        compiler_backend: "local".to_string(),
        docker_image: "ferrotex-texlive:latest".to_string(),
    };

    let (addr, handle) = ferrotex_server::start_server(config).await.unwrap();

    let register_user = |email: &'static str, name: &'static str| async move {
        let (code, body) = http_json(
            addr,
            "POST",
            "/api/auth/register",
            Some(json!({ "email": email, "display_name": name, "password": "password123" })),
        )
        .await;
        assert_eq!(code, 201, "{body}");
        let parsed: Value = serde_json::from_str(&body).unwrap();
        (
            parsed["token"].as_str().unwrap().to_string(),
            parsed["user"]["id"].as_str().unwrap().to_string(),
        )
    };

    let (owner_tok, _owner_id) = register_user("owner@collab.test", "Owner").await;
    let (user_b_tok, user_b_id) = register_user("viewer@collab.test", "User B").await;
    let (user_c_tok, user_c_id) = register_user("editlink@collab.test", "User C").await;
    let (user_d_tok, _user_d_id) = register_user("viewlink@collab.test", "User D").await;

    let (code, proj_body) = http_json_auth(
        addr,
        "POST",
        "/api/projects",
        Some(json!({ "name": "Collab Paper", "template": "blank" })),
        Some(&owner_tok),
    )
    .await;
    assert_eq!(code, 201, "{proj_body}");
    let proj_id = serde_json::from_str::<Value>(&proj_body).unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();

    // 1. Search registered users by display name, then invite User B by display name as viewer.
    let (code, search_body) = http_json_auth(
        addr,
        "GET",
        &format!("/api/users/search?q=User%20B&project_id={proj_id}"),
        None,
        Some(&owner_tok),
    )
    .await;
    assert_eq!(code, 200, "{search_body}");
    assert!(search_body.contains("viewer@collab.test"), "{search_body}");

    // Non-existent account must be rejected (404).
    let (code, _) = http_json_auth(
        addr,
        "POST",
        &format!("/api/projects/{proj_id}/members"),
        Some(json!({ "query": "nobody@fake.test", "role": "editor" })),
        Some(&owner_tok),
    )
    .await;
    assert_eq!(code, 404);

    let (code, _) = http_json_auth(
        addr,
        "POST",
        &format!("/api/projects/{proj_id}/members"),
        Some(json!({ "query": "User B", "role": "viewer" })),
        Some(&owner_tok),
    )
    .await;
    assert_eq!(code, 201);

    // After joining, User B is excluded from search for this project.
    let (code, search_after) = http_json_auth(
        addr,
        "GET",
        &format!("/api/users/search?q=User%20B&project_id={proj_id}"),
        None,
        Some(&owner_tok),
    )
    .await;
    assert_eq!(code, 200);
    assert!(!search_after.contains("viewer@collab.test"), "{search_after}");

    let (code, _) = http_json_auth(
        addr,
        "GET",
        &format!("/api/projects/{proj_id}/file?path=main.tex"),
        None,
        Some(&user_b_tok),
    )
    .await;
    assert_eq!(code, 200);

    let (code, _) = http_json_auth(
        addr,
        "PUT",
        &format!("/api/projects/{proj_id}/file"),
        Some(json!({ "path": "main.tex", "content": "hack" })),
        Some(&user_b_tok),
    )
    .await;
    assert_eq!(code, 403);

    let (code, _) = http_json_auth(
        addr,
        "POST",
        &format!("/api/projects/{proj_id}/compile"),
        Some(json!({})),
        Some(&user_b_tok),
    )
    .await;
    assert_eq!(code, 403);

    // 2. Owner upgrades User B to editor -> can now edit.
    let (code, _) = http_json_auth(
        addr,
        "PATCH",
        &format!("/api/projects/{proj_id}/members/{user_b_id}"),
        Some(json!({ "role": "editor" })),
        Some(&owner_tok),
    )
    .await;
    assert_eq!(code, 200);

    let (code, _) = http_json_auth(
        addr,
        "PUT",
        &format!("/api/projects/{proj_id}/file"),
        Some(json!({ "path": "main.tex", "content": "\\documentclass{article}\n\\begin{document}Synced!\\end{document}" })),
        Some(&user_b_tok),
    )
    .await;
    assert_eq!(code, 200);

    // 3. Create edit and view share links; verify public /info endpoint and join behavior.
    let (code, edit_link_body) = http_json_auth(
        addr,
        "POST",
        &format!("/api/projects/{proj_id}/share-links"),
        Some(json!({ "role": "editor" })),
        Some(&owner_tok),
    )
    .await;
    assert_eq!(code, 201);
    let edit_tok = serde_json::from_str::<Value>(&edit_link_body).unwrap()["token"]
        .as_str()
        .unwrap()
        .to_string();

    let (code, view_link_body) = http_json_auth(
        addr,
        "POST",
        &format!("/api/projects/{proj_id}/share-links"),
        Some(json!({ "role": "viewer" })),
        Some(&owner_tok),
    )
    .await;
    assert_eq!(code, 201);
    let view_tok = serde_json::from_str::<Value>(&view_link_body).unwrap()["token"]
        .as_str()
        .unwrap()
        .to_string();

    let (code, info_body) = http_json(addr, "GET", &format!("/api/share/{edit_tok}/info"), None).await;
    assert_eq!(code, 200, "{info_body}");
    let info_json: Value = serde_json::from_str(&info_body).unwrap();
    assert_eq!(info_json["project_name"], "Collab Paper");
    assert_eq!(info_json["role"], "editor");

    let (code, _) = http_json_auth(
        addr,
        "POST",
        &format!("/api/share/{edit_tok}/join"),
        None,
        Some(&user_c_tok),
    )
    .await;
    assert_eq!(code, 200);
    let (code, _) = http_json_auth(
        addr,
        "PUT",
        &format!("/api/projects/{proj_id}/file"),
        Some(json!({ "path": "notes.tex", "content": "From edit link" })),
        Some(&user_c_tok),
    )
    .await;
    assert_eq!(code, 200);

    let (code, _) = http_json_auth(
        addr,
        "POST",
        &format!("/api/share/{view_tok}/join"),
        None,
        Some(&user_d_tok),
    )
    .await;
    assert_eq!(code, 200);
    let (code, _) = http_json_auth(
        addr,
        "PUT",
        &format!("/api/projects/{proj_id}/file"),
        Some(json!({ "path": "notes.tex", "content": "Blocked" })),
        Some(&user_d_tok),
    )
    .await;
    assert_eq!(code, 403);

    // 4. User C leaves project -> loses access immediately.
    let (code, _) = http_json_auth(
        addr,
        "DELETE",
        &format!("/api/projects/{proj_id}/members/{user_c_id}"),
        None,
        Some(&user_c_tok),
    )
    .await;
    assert_eq!(code, 204);
    let (code, _) = http_json_auth(
        addr,
        "GET",
        &format!("/api/projects/{proj_id}"),
        None,
        Some(&user_c_tok),
    )
    .await;
    assert_eq!(code, 403);

    handle.abort();
}
