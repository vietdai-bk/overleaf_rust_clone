use crate::auth_mw::{
    extract_share_token, require_admin, require_edit, require_manage, resolve_auth,
    resolve_project_role,
};
use crate::state::{AppState, ProjectEvent};
use axum::body::Body;
use axum::extract::{DefaultBodyLimit, Multipart, Path, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, patch, post};
use axum::{Json, Router};
use chrono::Utc;
use ferrotex_core::{
    sanitize_rel_path, templates, AuthService, CompileRequest, CompilerEngine,
    CoreError, Project, ProjectRole, ProjectStorage, SnapshotService, SyncTexService,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::path::{Path as StdPath, PathBuf};
use uuid::Uuid;

pub struct ApiError(pub CoreError);

impl From<CoreError> for ApiError {
    fn from(err: CoreError) -> Self {
        Self(err)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let status = match &self.0 {
            CoreError::NotFound(_) => StatusCode::NOT_FOUND,
            CoreError::InvalidPath(_) | CoreError::BadRequest(_) => StatusCode::BAD_REQUEST,
            CoreError::AlreadyExists(_) => StatusCode::CONFLICT,
            CoreError::Unauthorized(_) => StatusCode::UNAUTHORIZED,
            CoreError::Forbidden(_) => StatusCode::FORBIDDEN,
            CoreError::TooManyRequests(_) => StatusCode::TOO_MANY_REQUESTS,
            CoreError::CompileTimeout(_) => StatusCode::GATEWAY_TIMEOUT,
            CoreError::CompileFailed(_) | CoreError::SyncTexFailed(_) => {
                StatusCode::UNPROCESSABLE_ENTITY
            }
            CoreError::Io(_) | CoreError::Db(_) | CoreError::Other(_) => {
                StatusCode::INTERNAL_SERVER_ERROR
            }
        };
        (status, Json(json!({ "error": self.0.to_string() }))).into_response()
    }
}

pub fn api_router() -> Router<AppState> {
    Router::new()
        .route("/health", get(health))
        .route("/templates", get(list_templates))
        .route("/local/pick-folder", post(pick_local_folder))
        // Auth
        .route("/auth/register", post(register))
        .route("/auth/login", post(login))
        .route("/auth/me", get(auth_me))
        .route("/auth/change-password", post(change_password))
        // Admin user management
        .route(
            "/admin/users",
            get(admin_list_users).post(admin_create_user),
        )
        .route(
            "/admin/users/{user_id}",
            patch(admin_update_user).delete(admin_delete_user),
        )
        // Registered user lookup for collaboration invites
        .route("/users/search", get(search_users))
        // Share join & preview
        .route("/share/{token}/info", get(get_share_link_info))
        .route("/share/{token}/join", post(join_by_share_link))
        // Projects
        .route("/projects", get(list_projects).post(create_project))
        .route(
            "/projects/{id}",
            get(get_project).patch(update_project).delete(delete_project),
        )
        // Members & Share links
        .route(
            "/projects/{id}/members",
            get(list_members).post(add_member),
        )
        .route(
            "/projects/{id}/members/{user_id}",
            patch(update_member_role).delete(remove_member),
        )
        .route(
            "/projects/{id}/share-links",
            get(list_share_links).post(create_share_link),
        )
        .route(
            "/projects/{id}/share-links/{link_id}",
            delete(revoke_share_link),
        )
        // Files
        .route("/projects/{id}/files", get(list_files))
        .route(
            "/projects/{id}/file",
            get(read_file).put(write_file).delete(delete_file),
        )
        .route("/projects/{id}/raw", get(read_raw))
        .route("/projects/{id}/folder", post(create_folder))
        .route("/projects/{id}/rename", post(rename_entry))
        .route(
            "/projects/{id}/upload",
            post(upload_files).layer(DefaultBodyLimit::max(100 * 1024 * 1024)),
        )
        // Compile & Preview
        .route("/projects/{id}/compile", post(compile_project))
        .route("/projects/{id}/pdf", get(get_pdf))
        .route("/projects/{id}/log", get(get_log))
        .route("/projects/{id}/synctex/forward", post(synctex_forward))
        .route("/projects/{id}/synctex/inverse", post(synctex_inverse))
        .route("/projects/{id}/export", get(export_zip))
        // Version History (Snapshots & Diff)
        .route(
            "/projects/{id}/snapshots",
            get(list_snapshots).post(create_snapshot),
        )
        .route(
            "/projects/{id}/snapshots/{snap_id}/files",
            get(list_snapshot_files),
        )
        .route(
            "/projects/{id}/snapshots/{snap_id}/diff",
            get(diff_snapshot),
        )
        .route(
            "/projects/{id}/snapshots/{snap_id}/restore",
            post(restore_snapshot),
        )
        // Inline Comments & Review Threads
        .route(
            "/projects/{id}/comments",
            get(list_comments).post(create_comment),
        )
        .route(
            "/projects/{id}/comments/{thread_id}/reply",
            post(reply_comment),
        )
        .route(
            "/projects/{id}/comments/{thread_id}",
            patch(update_comment).delete(delete_comment),
        )
}

// ----------------------------------------------------------------------
// Health & Templates
// ----------------------------------------------------------------------

async fn health(State(state): State<AppState>) -> impl IntoResponse {
    let mut body = json!({
        "status": "ok",
        "version": env!("CARGO_PKG_VERSION"),
        "auth_required": state.auth_required,
        "allow_register": state.allow_register,
        "allow_guest_share": state.allow_guest_share,
        "local_fs_enabled": !state.auth_required,
        "compiler_backend": state.compiler_backend_name,
        "toolchain": state.toolchain,
    });
    if !state.auth_required {
        body["default_data_dir"] = json!(state.storage.data_dir().to_string_lossy());
    }
    Json(body)
}

async fn list_templates() -> impl IntoResponse {
    Json(templates::list_templates())
}

#[derive(Debug, Deserialize, Default)]
struct PickFolderPayload {
    initial_dir: Option<String>,
}

fn user_home_dir() -> Option<PathBuf> {
    if let Ok(home) = std::env::var("HOME") {
        let trimmed = home.trim();
        if !trimmed.is_empty() {
            return Some(PathBuf::from(trimmed));
        }
    }
    #[cfg(windows)]
    {
        if let Ok(profile) = std::env::var("USERPROFILE") {
            let trimmed = profile.trim();
            if !trimmed.is_empty() {
                return Some(PathBuf::from(trimmed));
            }
        }
        if let (Ok(drive), Ok(path)) = (std::env::var("HOMEDRIVE"), std::env::var("HOMEPATH")) {
            let combined = format!("{}{}", drive.trim(), path.trim());
            if !combined.is_empty() {
                return Some(PathBuf::from(combined));
            }
        }
    }
    None
}

fn expand_tilde(raw: &str) -> PathBuf {
    let trimmed = raw.trim();
    if trimmed == "~" {
        if let Some(home) = user_home_dir() {
            return home;
        }
    } else if let Some(rest) = trimmed
        .strip_prefix("~/")
        .or_else(|| trimmed.strip_prefix("~\\"))
    {
        if let Some(home) = user_home_dir() {
            return home.join(rest);
        }
    }
    PathBuf::from(trimmed)
}

async fn normalize_custom_source_dir(raw: &str) -> Result<PathBuf, CoreError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(CoreError::InvalidPath("source folder path must not be empty".into()));
    }
    let path = expand_tilde(trimmed);
    if !path.is_absolute() {
        return Err(CoreError::InvalidPath(
            "source folder path must be an absolute path".into(),
        ));
    }
    tokio::fs::create_dir_all(&path).await?;
    let canon = ferrotex_core::clean_canonical_path(tokio::fs::canonicalize(&path).await?);
    if !canon.is_dir() {
        return Err(CoreError::InvalidPath("source path is not a directory".into()));
    }
    if canon.parent().is_none() {
        return Err(CoreError::InvalidPath(
            "cannot use filesystem root as a project source folder".into(),
        ));
    }
    if let Some(home) = user_home_dir() {
        if let Ok(canon_home_raw) = tokio::fs::canonicalize(&home).await {
            let canon_home = ferrotex_core::clean_canonical_path(canon_home_raw);
            if canon == canon_home {
                return Err(CoreError::InvalidPath(
                    "cannot use your entire home directory as a project source folder; choose a subfolder"
                        .into(),
                ));
            }
        }
    }
    Ok(canon)
}

async fn dir_has_visible_entries(dir: &StdPath) -> Result<bool, CoreError> {
    let mut rd = tokio::fs::read_dir(dir).await?;
    while let Some(entry) = rd.next_entry().await? {
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if !name_str.starts_with('.') {
            return Ok(true);
        }
    }
    Ok(false)
}

fn collect_tex_candidates(root: &StdPath, dir: &StdPath, depth: usize, out: &mut Vec<(usize, String, bool)>) {
    if depth > 4 || out.len() >= 100 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = rd.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if name_str == ".git" || name_str.starts_with('.') {
            continue;
        }
        let path = entry.path();
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_dir() {
            collect_tex_candidates(root, &path, depth + 1, out);
        } else if ft.is_file()
            && path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("tex"))
        {
            if let Ok(rel) = path.strip_prefix(root) {
                let rel_str = ferrotex_core::normalize_display_path(rel);
                let has_docclass = std::fs::read(&path)
                    .ok()
                    .map(|b| String::from_utf8_lossy(&b).contains("\\documentclass"))
                    .unwrap_or(false);
                out.push((depth, rel_str, has_docclass));
            }
        }
    }
}

async fn detect_existing_main_file(dir: &StdPath) -> Option<String> {
    let dir_buf = dir.to_path_buf();
    tokio::task::spawn_blocking(move || {
        if dir_buf.join("main.tex").is_file() {
            return Some("main.tex".to_string());
        }
        let mut candidates = Vec::new();
        collect_tex_candidates(&dir_buf, &dir_buf, 0, &mut candidates);
        if let Some((_, rel, _)) = candidates.iter().find(|(d, _, dc)| *d == 0 && *dc) {
            return Some(rel.clone());
        }
        if let Some((_, rel, _)) = candidates.iter().find(|(_, _, dc)| *dc) {
            return Some(rel.clone());
        }
        candidates.first().map(|(_, rel, _)| rel.clone())
    })
    .await
    .ok()
    .flatten()
}

async fn pick_local_folder(
    State(state): State<AppState>,
    headers: HeaderMap,
    payload: Option<Json<PickFolderPayload>>,
) -> Result<impl IntoResponse, ApiError> {
    let _auth = resolve_auth(&state, &headers, None).await?;
    if state.auth_required {
        return Err(ApiError(CoreError::Forbidden(
            "native folder picker is only available in local single-user mode".into(),
        )));
    }

    let initial = payload
        .and_then(|Json(p)| p.initial_dir)
        .map(|s| expand_tilde(&s))
        .filter(|p| p.exists());

    #[cfg(windows)]
    {
        let mut ps_script = String::from(
            "[Console]::OutputEncoding = [System.Text.Encoding]::UTF8; \
             Add-Type -AssemblyName System.Windows.Forms; \
             $d = New-Object System.Windows.Forms.FolderBrowserDialog; \
             $d.Description = 'Select LaTeX Source Folder'; \
             $d.ShowNewFolderButton = $true; ",
        );
        if let Some(ref dir) = initial {
            let escaped = dir.to_string_lossy().replace('\'', "''");
            ps_script.push_str(&format!("$d.SelectedPath = '{escaped}'; "));
        }
        ps_script.push_str(
            "if ($d.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) { \
             [Console]::Out.Write($d.SelectedPath) }",
        );

        let mut cmd = tokio::process::Command::new("powershell");
        cmd.creation_flags(0x0800_0000)
            .args([
                "-NoProfile",
                "-STA",
                "-WindowStyle",
                "Hidden",
                "-Command",
                &ps_script,
            ]);
        let output = cmd.output().await.map_err(CoreError::Io)?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            return Err(ApiError(CoreError::Other(format!(
                "Folder picker failed: {stderr}"
            ))));
        }
        let chosen = String::from_utf8_lossy(&output.stdout).trim().to_string();
        return if chosen.is_empty() {
            Ok(Json(json!({ "path": serde_json::Value::Null })))
        } else {
            Ok(Json(json!({ "path": chosen })))
        };
    }

    #[cfg(not(windows))]
    {
        let mut zenity = tokio::process::Command::new("zenity");
        zenity
            .arg("--file-selection")
            .arg("--directory")
            .arg("--title=Select LaTeX Source Folder");
        if let Some(ref dir) = initial {
            let mut s = dir.to_string_lossy().into_owned();
            if !s.ends_with('/') {
                s.push('/');
            }
            zenity.arg(format!("--filename={s}"));
        }

        let output = match zenity.output().await {
            Ok(out) => out,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                let mut kdialog = tokio::process::Command::new("kdialog");
                kdialog.arg("--getexistingdirectory");
                if let Some(ref dir) = initial {
                    kdialog.arg(dir);
                } else if let Some(home) = user_home_dir() {
                    kdialog.arg(home);
                }
                match kdialog.output().await {
                    Ok(out) => out,
                    Err(kerr) if kerr.kind() == std::io::ErrorKind::NotFound => {
                        return Err(ApiError(CoreError::Other(
                            "No native folder picker (zenity/kdialog) installed; enter the folder path manually."
                                .into(),
                        )));
                    }
                    Err(kerr) => return Err(ApiError(CoreError::Io(kerr))),
                }
            }
            Err(err) => return Err(ApiError(CoreError::Io(err))),
        };

        match output.status.code() {
            Some(0) => {
                let chosen = String::from_utf8_lossy(&output.stdout).trim().to_string();
                if chosen.is_empty() {
                    Ok(Json(json!({ "path": serde_json::Value::Null })))
                } else {
                    Ok(Json(json!({ "path": chosen })))
                }
            }
            Some(1) | Some(5) => Ok(Json(json!({ "path": serde_json::Value::Null }))),
            _ => {
                let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
                Err(ApiError(CoreError::Other(format!(
                    "Folder picker failed: {stderr}"
                ))))
            }
        }
    }
}

// ----------------------------------------------------------------------
// Auth Endpoints
// ----------------------------------------------------------------------

#[derive(Debug, Deserialize)]
struct RegisterPayload {
    email: String,
    display_name: String,
    password: String,
}

fn client_ip(headers: &HeaderMap) -> String {
    if let Some(ip) = headers
        .get("cf-connecting-ip")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return ip.to_string();
    }
    if let Some(ip) = headers
        .get("x-forwarded-for")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.split(',').next())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return ip.to_string();
    }
    "unknown".to_string()
}

async fn register(
    State(state): State<AppState>,
    Json(payload): Json<RegisterPayload>,
) -> Result<impl IntoResponse, ApiError> {
    if !state.allow_register {
        return Err(ApiError(CoreError::Forbidden(
            "public registration is disabled; please ask the administrator for an account".into(),
        )));
    }
    let hash = AuthService::hash_password(&payload.password)?;
    let user = state
        .repo
        .create_user(&payload.email, &payload.display_name, &hash)
        .await?;
    let token = state.auth.issue_user_token(&user)?;
    Ok((StatusCode::CREATED, Json(json!({ "token": token, "user": user }))))
}

#[derive(Debug, Deserialize)]
struct LoginPayload {
    email: String,
    password: String,
}

async fn login(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<LoginPayload>,
) -> Result<impl IntoResponse, ApiError> {
    let ip = client_ip(&headers);
    let email_norm = payload.email.trim().to_ascii_lowercase();
    let rl_key = format!("{ip}|{email_norm}");
    state.check_login_rate_limit(&rl_key).await?;

    let Some((user, hash)) = state.repo.get_user_by_email(&email_norm).await? else {
        state.record_login_failure(&rl_key).await;
        return Err(ApiError(CoreError::Unauthorized(
            "invalid email or password".into(),
        )));
    };
    if hash.is_empty() || !AuthService::verify_password(&payload.password, &hash) {
        state.record_login_failure(&rl_key).await;
        return Err(ApiError(CoreError::Unauthorized(
            "invalid email or password".into(),
        )));
    }
    if user.disabled {
        return Err(ApiError(CoreError::Forbidden(
            "account has been disabled by an administrator".into(),
        )));
    }
    state.clear_login_failures(&rl_key).await;
    let token = state.auth.issue_user_token(&user)?;
    Ok(Json(json!({ "token": token, "user": user })))
}

async fn auth_me(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<impl IntoResponse, ApiError> {
    let auth = resolve_auth(&state, &headers, None).await?;
    Ok(Json(json!({
        "auth_required": state.auth_required,
        "allow_register": state.allow_register,
        "allow_guest_share": state.allow_guest_share,
        "user": {
            "id": auth.id,
            "email": auth.email,
            "display_name": auth.display_name,
            "color": auth.color,
            "is_admin": auth.is_admin,
            "is_guest": auth.is_guest,
        }
    })))
}

#[derive(Debug, Deserialize)]
struct ChangePasswordPayload {
    current_password: String,
    new_password: String,
}

async fn change_password(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<ChangePasswordPayload>,
) -> Result<impl IntoResponse, ApiError> {
    let auth = resolve_auth(&state, &headers, None).await?;
    if auth.is_guest || auth.id == state.local_user.id {
        return Err(ApiError(CoreError::Forbidden(
            "only registered accounts can change passwords".into(),
        )));
    }
    let Some((_, current_hash)) = state.repo.get_user_by_email(&auth.email).await? else {
        return Err(ApiError(CoreError::NotFound("account not found".into())));
    };
    if !AuthService::verify_password(&payload.current_password, &current_hash) {
        return Err(ApiError(CoreError::Unauthorized(
            "current password is incorrect".into(),
        )));
    }
    let new_hash = AuthService::hash_password(&payload.new_password)?;
    let updated = state.repo.update_own_password(&auth.id, &new_hash).await?;
    let token = state.auth.issue_user_token(&updated)?;
    Ok(Json(json!({ "token": token, "user": updated })))
}

// ----------------------------------------------------------------------
// Admin User Provisioning Endpoints
// ----------------------------------------------------------------------

async fn admin_list_users(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<impl IntoResponse, ApiError> {
    let auth = resolve_auth(&state, &headers, None).await?;
    require_admin(&auth)?;
    let users = state.repo.list_users_with_stats().await?;
    let active_ws_rooms = state.collab.room_count().await;
    let total_users = users.len();
    Ok(Json(json!({
        "users": users,
        "stats": {
            "total_users": total_users,
            "active_ws_rooms": active_ws_rooms,
            "max_concurrent_compiles": state.max_concurrent_compiles,
            "available_compile_slots": state.compile_semaphore.available_permits(),
        }
    })))
}

#[derive(Debug, Deserialize)]
struct AdminCreateUserPayload {
    email: String,
    display_name: String,
    password: String,
    #[serde(default)]
    is_admin: bool,
}

async fn admin_create_user(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<AdminCreateUserPayload>,
) -> Result<impl IntoResponse, ApiError> {
    let auth = resolve_auth(&state, &headers, None).await?;
    require_admin(&auth)?;
    let hash = AuthService::hash_password(&payload.password)?;
    let user = state
        .repo
        .create_user_with_role(&payload.email, &payload.display_name, &hash, payload.is_admin)
        .await?;
    Ok((StatusCode::CREATED, Json(user)))
}

#[derive(Debug, Deserialize)]
struct AdminUpdateUserPayload {
    display_name: Option<String>,
    is_admin: Option<bool>,
    disabled: Option<bool>,
    password: Option<String>,
    #[serde(default)]
    revoke_sessions: bool,
}

async fn admin_update_user(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(user_id): Path<String>,
    Json(payload): Json<AdminUpdateUserPayload>,
) -> Result<impl IntoResponse, ApiError> {
    let auth = resolve_auth(&state, &headers, None).await?;
    require_admin(&auth)?;
    if user_id == auth.id && (payload.disabled == Some(true) || payload.is_admin == Some(false)) {
        return Err(ApiError(CoreError::BadRequest(
            "cannot disable or remove admin role from your own account".into(),
        )));
    }
    let new_hash = match payload.password.as_deref().filter(|p| !p.is_empty()) {
        Some(p) => Some(AuthService::hash_password(p)?),
        None => None,
    };
    let updated = state
        .repo
        .admin_update_user(
            &user_id,
            payload.display_name.as_deref(),
            payload.is_admin,
            payload.disabled,
            new_hash.as_deref(),
            payload.revoke_sessions,
        )
        .await?;
    Ok(Json(updated))
}

async fn admin_delete_user(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(user_id): Path<String>,
) -> Result<impl IntoResponse, ApiError> {
    let auth = resolve_auth(&state, &headers, None).await?;
    require_admin(&auth)?;
    if user_id == auth.id {
        return Err(ApiError(CoreError::BadRequest(
            "cannot delete your own admin account".into(),
        )));
    }
    state.repo.admin_delete_user(&user_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

// ----------------------------------------------------------------------
// Projects
// ----------------------------------------------------------------------

async fn list_projects(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<impl IntoResponse, ApiError> {
    let auth = resolve_auth(&state, &headers, None).await?;
    if auth.is_guest {
        if let Some(ref st) = auth.share_token {
            if let Some(link) = state.repo.get_share_link_by_token(st).await? {
                if let Ok(mut proj) = state.repo.get_project(&link.project_id).await {
                    proj.role = Some(link.role);
                    return Ok(Json(vec![proj]));
                }
            }
        }
        return Ok(Json(Vec::<Project>::new()));
    }
    let include_unowned = !state.auth_required && auth.id == state.local_user.id;
    let projects = state
        .repo
        .list_projects_for_user(&auth.id, include_unowned)
        .await?;
    Ok(Json(projects))
}

#[derive(Debug, Deserialize)]
struct CreateProjectPayload {
    name: String,
    #[serde(default = "default_template")]
    template: String,
    compiler: Option<CompilerEngine>,
    #[serde(default)]
    source_dir: Option<String>,
}

fn default_template() -> String {
    "paper".to_string()
}

pub async fn create_project_from_template(
    state: &AppState,
    name: &str,
    template_id: &str,
    compiler_override: Option<CompilerEngine>,
    source_dir: Option<&str>,
    owner_id: Option<&str>,
) -> Result<Project, CoreError> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(CoreError::InvalidPath("project name must not be empty".into()));
    }

    let custom_dir = match source_dir.map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => {
            if state.auth_required {
                return Err(CoreError::Forbidden(
                    "custom local source folders are disabled when auth is required".into(),
                ));
            }
            Some(normalize_custom_source_dir(raw).await?)
        }
        None => None,
    };

    let seed = templates::get_template(template_id);
    let now = Utc::now();
    let project_id = Uuid::new_v4().to_string();

    let (main_file, should_seed) = if let Some(ref dir) = custom_dir {
        let non_empty = dir_has_visible_entries(dir).await?;
        if non_empty {
            let detected = detect_existing_main_file(dir)
                .await
                .unwrap_or_else(|| seed.main_file.to_string());
            (detected, false)
        } else {
            (seed.main_file.to_string(), true)
        }
    } else {
        (seed.main_file.to_string(), true)
    };

    let project = Project {
        id: project_id,
        name: trimmed.to_string(),
        main_file,
        compiler: compiler_override.unwrap_or(seed.default_compiler),
        source_dir: custom_dir.as_ref().map(|p| p.to_string_lossy().into_owned()),
        role: Some(ProjectRole::Owner),
        created_at: now,
        updated_at: now,
    };

    if let Some(dir) = custom_dir {
        state.storage.set_custom_src_dir(&project.id, Some(dir));
    }
    state.storage.init_project_dir(&project.id).await?;
    if should_seed {
        for (rel, content) in seed.files {
            state.storage.write_text_file(&project.id, rel, content).await?;
        }
    }
    state.repo.create_project(&project).await?;
    if let Some(uid) = owner_id {
        let _ = state
            .repo
            .add_project_member(&project.id, uid, ProjectRole::Owner)
            .await;
    }
    Ok(project)
}

async fn create_project(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<CreateProjectPayload>,
) -> Result<impl IntoResponse, ApiError> {
    let auth = resolve_auth(&state, &headers, None).await?;
    if auth.is_guest {
        return Err(ApiError(CoreError::Forbidden(
            "guest accounts cannot create new projects".into(),
        )));
    }
    let project = create_project_from_template(
        &state,
        &payload.name,
        &payload.template,
        payload.compiler,
        payload.source_dir.as_deref(),
        Some(&auth.id),
    )
    .await?;
    Ok((StatusCode::CREATED, Json(project)))
}

async fn get_project(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, ApiError> {
    let auth = resolve_auth(&state, &headers, None).await?;
    let share = extract_share_token(&headers, None);
    let role = resolve_project_role(&state, &auth, &id, share.as_deref()).await?;
    let mut project = state.repo.get_project(&id).await?;
    project.role = Some(role);
    Ok(Json(project))
}

#[derive(Debug, Deserialize)]
struct UpdateProjectPayload {
    name: Option<String>,
    main_file: Option<String>,
    compiler: Option<CompilerEngine>,
    #[serde(default)]
    source_dir: Option<String>,
    #[serde(default)]
    copy_files: Option<bool>,
}

async fn update_project(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(payload): Json<UpdateProjectPayload>,
) -> Result<impl IntoResponse, ApiError> {
    let auth = resolve_auth(&state, &headers, None).await?;
    let share = extract_share_token(&headers, None);
    let role = resolve_project_role(&state, &auth, &id, share.as_deref()).await?;
    require_edit(role)?;

    if let Some(ref mf) = payload.main_file {
        sanitize_rel_path(mf)?;
    }
    if let Some(ref n) = payload.name {
        if n.trim().is_empty() {
            return Err(ApiError(CoreError::InvalidPath(
                "project name must not be empty".into(),
            )));
        }
    }

    let mut source_dir_update: Option<Option<String>> = None;
    let mut detected_main_file: Option<String> = None;
    let mut source_changed = false;

    if let Some(ref raw_sd) = payload.source_dir {
        if state.auth_required {
            return Err(ApiError(CoreError::Forbidden(
                "custom local source folders are disabled when auth is required".into(),
            )));
        }
        let existing = state.repo.get_project(&id).await?;
        state.collab.flush_all_dirty(&state.storage).await;
        state.collab.close_project_rooms(&id).await;

        let old_src = state.storage.src_dir(&id);
        let (new_custom, target_dir) = if raw_sd.trim().is_empty() {
            (None, state.storage.project_root(&id).join("src"))
        } else {
            let canon = normalize_custom_source_dir(raw_sd).await?;
            (Some(canon.clone()), canon)
        };

        tokio::fs::create_dir_all(&target_dir)
            .await
            .map_err(CoreError::Io)?;
        if payload.copy_files.unwrap_or(false) && old_src != target_dir && old_src.exists() {
            ProjectStorage::copy_src_contents(&old_src, &target_dir).await?;
        }

        state.storage.set_custom_src_dir(&id, new_custom.clone());
        source_dir_update = Some(new_custom.map(|p| p.to_string_lossy().into_owned()));
        source_changed = true;

        if payload.main_file.is_none() && !target_dir.join(&existing.main_file).exists() {
            detected_main_file = detect_existing_main_file(&target_dir).await;
        }
    }

    let effective_main = payload.main_file.as_deref().or(detected_main_file.as_deref());
    let source_dir_arg = source_dir_update
        .as_ref()
        .map(|opt| opt.as_deref());

    let mut updated = state
        .repo
        .update_project(
            &id,
            payload.name.as_deref(),
            effective_main,
            payload.compiler,
            source_dir_arg,
        )
        .await?;
    updated.role = Some(role);

    if source_changed {
        state
            .emit(
                &id,
                ProjectEvent::FilesUpdated {
                    project_id: id.clone(),
                },
            )
            .await;
    }

    Ok(Json(updated))
}

async fn delete_project(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, ApiError> {
    let auth = resolve_auth(&state, &headers, None).await?;
    let share = extract_share_token(&headers, None);
    let role = resolve_project_role(&state, &auth, &id, share.as_deref()).await?;
    require_manage(role)?;

    state.collab.close_project_rooms(&id).await;
    state.repo.delete_project(&id).await?;
    let _ = state.storage.delete_project_dir(&id).await;
    state.last_compile_cache.write().await.remove(&id);
    state.event_channels.write().await.remove(&id);
    state.project_locks.lock().await.remove(&id);
    Ok(StatusCode::NO_CONTENT)
}

// ----------------------------------------------------------------------
// Members & Share Links
// ----------------------------------------------------------------------

async fn list_members(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, ApiError> {
    let auth = resolve_auth(&state, &headers, None).await?;
    let share = extract_share_token(&headers, None);
    let _ = resolve_project_role(&state, &auth, &id, share.as_deref()).await?;
    let members = state.repo.list_project_members(&id).await?;
    Ok(Json(members))
}

#[derive(Debug, Deserialize)]
struct UserSearchQuery {
    q: Option<String>,
    project_id: Option<String>,
}

async fn search_users(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<UserSearchQuery>,
) -> Result<impl IntoResponse, ApiError> {
    let auth = resolve_auth(&state, &headers, None).await?;
    if auth.is_guest {
        return Err(ApiError(CoreError::Forbidden(
            "guest accounts cannot search users".into(),
        )));
    }
    let users = state
        .repo
        .search_active_users(
            query.q.as_deref().unwrap_or(""),
            query.project_id.as_deref(),
            10,
        )
        .await?;
    let hits: Vec<_> = users
        .into_iter()
        .map(|u| {
            json!({
                "id": u.id,
                "email": u.email,
                "display_name": u.display_name,
                "color": u.color,
            })
        })
        .collect();
    Ok(Json(hits))
}

#[derive(Debug, Deserialize)]
struct AddMemberPayload {
    #[serde(default)]
    user_id: Option<String>,
    #[serde(default)]
    query: Option<String>,
    #[serde(default)]
    email: Option<String>,
    #[serde(default)]
    role: ProjectRole,
}

async fn add_member(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(payload): Json<AddMemberPayload>,
) -> Result<impl IntoResponse, ApiError> {
    let auth = resolve_auth(&state, &headers, None).await?;
    let share = extract_share_token(&headers, None);
    let role = resolve_project_role(&state, &auth, &id, share.as_deref()).await?;
    require_manage(role)?;

    if payload.role == ProjectRole::Owner {
        return Err(ApiError(CoreError::BadRequest(
            "cannot assign owner role via invite".into(),
        )));
    }

    let user = if let Some(uid) = payload.user_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        if uid == "local-user" {
            return Err(ApiError(CoreError::NotFound(
                "No registered account found.".into(),
            )));
        }
        let u = state.repo.get_user_by_id(uid).await?;
        if u.disabled {
            return Err(ApiError(CoreError::BadRequest(
                "Cannot invite a disabled account.".into(),
            )));
        }
        u
    } else {
        let identifier = payload
            .query
            .as_deref()
            .or(payload.email.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                ApiError(CoreError::BadRequest(
                    "Please enter a display name or email address.".into(),
                ))
            })?;

        if let Some((u, _)) = state.repo.get_user_by_email(identifier).await? {
            if u.id == "local-user" {
                return Err(ApiError(CoreError::NotFound(format!(
                    "No registered account found for \"{identifier}\". Only users with an existing account can be invited."
                ))));
            }
            if u.disabled {
                return Err(ApiError(CoreError::BadRequest(
                    "Cannot invite a disabled account.".into(),
                )));
            }
            u
        } else {
            let matches = state.repo.find_active_users_by_display_name(identifier).await?;
            match matches.len() {
                0 => {
                    return Err(ApiError(CoreError::NotFound(format!(
                        "No registered account found for \"{identifier}\". Only users with an existing account can be invited."
                    ))));
                }
                1 => matches.into_iter().next().unwrap(),
                _ => {
                    return Err(ApiError(CoreError::BadRequest(
                        "Multiple accounts share that display name; please select one from the suggestions or enter their email.".into(),
                    )));
                }
            }
        }
    };

    if let Some(ProjectRole::Owner) = state.repo.get_member_role(&id, &user.id).await? {
        return Err(ApiError(CoreError::BadRequest(
            "cannot change the role of a project owner".into(),
        )));
    }
    state
        .repo
        .add_project_member(&id, &user.id, payload.role)
        .await?;
    state
        .emit(
            &id,
            ProjectEvent::MembersUpdated {
                project_id: id.clone(),
            },
        )
        .await;
    let members = state.repo.list_project_members(&id).await?;
    Ok((StatusCode::CREATED, Json(members)))
}

#[derive(Debug, Deserialize)]
struct UpdateMemberRolePayload {
    role: ProjectRole,
}

async fn update_member_role(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((id, user_id)): Path<(String, String)>,
    Json(payload): Json<UpdateMemberRolePayload>,
) -> Result<impl IntoResponse, ApiError> {
    let auth = resolve_auth(&state, &headers, None).await?;
    let share = extract_share_token(&headers, None);
    let role = resolve_project_role(&state, &auth, &id, share.as_deref()).await?;
    require_manage(role)?;

    if payload.role == ProjectRole::Owner {
        return Err(ApiError(CoreError::BadRequest(
            "cannot promote member to owner".into(),
        )));
    }
    let Some(target_role) = state.repo.get_member_role(&id, &user_id).await? else {
        return Err(ApiError(CoreError::NotFound("member not found".into())));
    };
    if target_role == ProjectRole::Owner {
        return Err(ApiError(CoreError::BadRequest(
            "cannot change the role of a project owner".into(),
        )));
    }

    state
        .repo
        .add_project_member(&id, &user_id, payload.role)
        .await?;
    state
        .emit(
            &id,
            ProjectEvent::MembersUpdated {
                project_id: id.clone(),
            },
        )
        .await;
    let members = state.repo.list_project_members(&id).await?;
    Ok(Json(members))
}

async fn remove_member(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((id, user_id)): Path<(String, String)>,
) -> Result<impl IntoResponse, ApiError> {
    let auth = resolve_auth(&state, &headers, None).await?;
    let share = extract_share_token(&headers, None);
    let role = resolve_project_role(&state, &auth, &id, share.as_deref()).await?;

    let is_self_leave = !auth.is_guest && user_id == auth.id && role != ProjectRole::Owner;
    if !is_self_leave {
        require_manage(role)?;
    }

    if let Some(ProjectRole::Owner) = state.repo.get_member_role(&id, &user_id).await? {
        return Err(ApiError(CoreError::BadRequest(
            "cannot remove a project owner".into(),
        )));
    }

    state.repo.remove_project_member(&id, &user_id).await?;
    state
        .emit(
            &id,
            ProjectEvent::MembersUpdated {
                project_id: id.clone(),
            },
        )
        .await;
    Ok(StatusCode::NO_CONTENT)
}

async fn get_share_link_info(
    State(state): State<AppState>,
    Path(token): Path<String>,
) -> Result<impl IntoResponse, ApiError> {
    let Some(link) = state.repo.get_share_link_by_token(&token).await? else {
        return Err(ApiError(CoreError::NotFound(
            "share link is invalid or revoked".into(),
        )));
    };
    let project = state.repo.get_project(&link.project_id).await?;
    Ok(Json(json!({
        "project_name": project.name,
        "role": link.role,
        "allow_guest_share": state.allow_guest_share,
    })))
}

async fn list_share_links(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, ApiError> {
    let auth = resolve_auth(&state, &headers, None).await?;
    let share = extract_share_token(&headers, None);
    let role = resolve_project_role(&state, &auth, &id, share.as_deref()).await?;
    require_manage(role)?;
    let links = state.repo.list_share_links(&id).await?;
    Ok(Json(links))
}

#[derive(Debug, Deserialize)]
struct CreateShareLinkPayload {
    #[serde(default = "default_viewer")]
    role: ProjectRole,
}

fn default_viewer() -> ProjectRole {
    ProjectRole::Viewer
}

async fn create_share_link(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(payload): Json<CreateShareLinkPayload>,
) -> Result<impl IntoResponse, ApiError> {
    let auth = resolve_auth(&state, &headers, None).await?;
    let share = extract_share_token(&headers, None);
    let role = resolve_project_role(&state, &auth, &id, share.as_deref()).await?;
    require_manage(role)?;

    let link = state
        .repo
        .create_share_link(&id, payload.role, &auth.id)
        .await?;
    Ok((StatusCode::CREATED, Json(link)))
}

async fn revoke_share_link(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((id, link_id)): Path<(String, String)>,
) -> Result<impl IntoResponse, ApiError> {
    let auth = resolve_auth(&state, &headers, None).await?;
    let share = extract_share_token(&headers, None);
    let role = resolve_project_role(&state, &auth, &id, share.as_deref()).await?;
    require_manage(role)?;

    state.repo.revoke_share_link(&id, &link_id).await?;
    state
        .emit(
            &id,
            ProjectEvent::MembersUpdated {
                project_id: id.clone(),
            },
        )
        .await;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Deserialize)]
struct JoinSharePayload {
    display_name: Option<String>,
}

async fn join_by_share_link(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(token): Path<String>,
    payload: Option<Json<JoinSharePayload>>,
) -> Result<impl IntoResponse, ApiError> {
    let Some(link) = state.repo.get_share_link_by_token(&token).await? else {
        return Err(ApiError(CoreError::NotFound(
            "share link is invalid or revoked".into(),
        )));
    };
    let mut project = state.repo.get_project(&link.project_id).await?;
    project.role = Some(link.role);

    let has_bearer = headers.get("authorization").is_some();
    if !state.allow_guest_share && !has_bearer {
        return Err(ApiError(CoreError::Forbidden(
            "guest access is disabled; please sign in with an account issued by the administrator"
                .into(),
        )));
    }

    if has_bearer {
        let auth = resolve_auth(&state, &headers, None).await?;
        if !auth.is_guest {
            let existing = state.repo.get_member_role(&project.id, &auth.id).await?;
            let final_role = match existing {
                Some(ProjectRole::Owner) => ProjectRole::Owner,
                Some(ProjectRole::Editor) => ProjectRole::Editor,
                _ => {
                    state
                        .repo
                        .add_project_member(&project.id, &auth.id, link.role)
                        .await?;
                    state
                        .emit(
                            &project.id,
                            ProjectEvent::MembersUpdated {
                                project_id: project.id.clone(),
                            },
                        )
                        .await;
                    link.role
                }
            };
            project.role = Some(final_role);
        }
        return Ok(Json(json!({
            "project": project,
            "role": project.role,
            "share_token": link.token,
        })));
    }

    let guest_name = payload
        .and_then(|p| p.0.display_name)
        .unwrap_or_else(|| "Guest".to_string());
    let (guest_jwt, guest_user) = state.auth.issue_guest_token(&guest_name, &link.token)?;

    Ok(Json(json!({
        "token": guest_jwt,
        "user": {
            "id": guest_user.id,
            "email": guest_user.email,
            "display_name": guest_user.display_name,
            "color": guest_user.color,
            "is_guest": true,
        },
        "project": project,
        "role": link.role,
        "share_token": link.token,
    })))
}

// ----------------------------------------------------------------------
// Files
// ----------------------------------------------------------------------

async fn list_files(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, ApiError> {
    let auth = resolve_auth(&state, &headers, None).await?;
    let share = extract_share_token(&headers, None);
    let _ = resolve_project_role(&state, &auth, &id, share.as_deref()).await?;
    state.repo.get_project(&id).await?;
    let files = state.storage.list_files(&id).await?;
    Ok(Json(files))
}

#[derive(Debug, Deserialize)]
struct PathQuery {
    path: String,
    token: Option<String>,
    share: Option<String>,
}

#[derive(Debug, Serialize)]
struct ReadFileResponse {
    path: String,
    content: String,
    is_binary: bool,
}

async fn read_file(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Query(query): Query<PathQuery>,
) -> Result<impl IntoResponse, ApiError> {
    let auth = resolve_auth(&state, &headers, query.token.as_deref()).await?;
    let share = extract_share_token(&headers, query.share.as_deref());
    let _ = resolve_project_role(&state, &auth, &id, share.as_deref()).await?;
    state.repo.get_project(&id).await?;
    let clean = ferrotex_core::normalize_display_path(&sanitize_rel_path(&query.path)?);
    let _ = state.collab.flush_room(&id, &clean, &state.storage).await;
    let (content, is_binary) = state.storage.read_text_file(&id, &clean).await?;
    Ok(Json(ReadFileResponse {
        path: clean,
        content,
        is_binary,
    }))
}

async fn read_raw(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Query(query): Query<PathQuery>,
) -> Result<Response, ApiError> {
    let auth = resolve_auth(&state, &headers, query.token.as_deref()).await?;
    let share = extract_share_token(&headers, query.share.as_deref());
    let _ = resolve_project_role(&state, &auth, &id, share.as_deref()).await?;
    state.repo.get_project(&id).await?;
    let bytes = state.storage.read_raw_file(&id, &query.path).await?;
    let mime = mime_guess::from_path(&query.path).first_or_octet_stream();
    let resp = Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, mime.as_ref())
        .header(header::CACHE_CONTROL, "no-store")
        .body(Body::from(bytes))
        .unwrap();
    Ok(resp)
}

#[derive(Debug, Deserialize)]
struct WriteFilePayload {
    path: String,
    content: String,
}

async fn write_file(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(payload): Json<WriteFilePayload>,
) -> Result<impl IntoResponse, ApiError> {
    let auth = resolve_auth(&state, &headers, None).await?;
    let share = extract_share_token(&headers, None);
    let role = resolve_project_role(&state, &auth, &id, share.as_deref()).await?;
    require_edit(role)?;

    state.repo.get_project(&id).await?;
    let saved = state
        .storage
        .write_text_file(&id, &payload.path, &payload.content)
        .await?;
    state
        .collab
        .replace_doc_content(&id, &saved, &payload.content, &state.storage)
        .await;
    state.repo.touch_project(&id).await?;
    state
        .emit(
            &id,
            ProjectEvent::FilesUpdated {
                project_id: id.clone(),
            },
        )
        .await;
    Ok(Json(json!({ "path": saved })))
}

#[derive(Debug, Deserialize)]
struct FolderPayload {
    path: String,
}

async fn create_folder(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(payload): Json<FolderPayload>,
) -> Result<impl IntoResponse, ApiError> {
    let auth = resolve_auth(&state, &headers, None).await?;
    let share = extract_share_token(&headers, None);
    let role = resolve_project_role(&state, &auth, &id, share.as_deref()).await?;
    require_edit(role)?;

    state.repo.get_project(&id).await?;
    let created = state.storage.create_dir(&id, &payload.path).await?;
    state.repo.touch_project(&id).await?;
    state
        .emit(
            &id,
            ProjectEvent::FilesUpdated {
                project_id: id.clone(),
            },
        )
        .await;
    Ok((StatusCode::CREATED, Json(json!({ "path": created }))))
}

#[derive(Debug, Deserialize)]
struct RenamePayload {
    from: String,
    to: String,
}

async fn rename_entry(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(payload): Json<RenamePayload>,
) -> Result<impl IntoResponse, ApiError> {
    let auth = resolve_auth(&state, &headers, None).await?;
    let share = extract_share_token(&headers, None);
    let role = resolve_project_role(&state, &auth, &id, share.as_deref()).await?;
    require_edit(role)?;

    let project = state.repo.get_project(&id).await?;
    let old_norm = ferrotex_core::normalize_display_path(&sanitize_rel_path(&payload.from)?);
    let _ = state.collab.flush_prefix(&id, &old_norm, &state.storage).await;
    let new_path = state
        .storage
        .rename_path(&id, &payload.from, &payload.to)
        .await?;
    state.collab.rename_doc_room(&id, &old_norm, &new_path).await;

    let old_prefix = format!("{old_norm}/");
    let updated_main_file = if project.main_file == old_norm {
        Some(new_path.clone())
    } else {
        project
            .main_file
            .strip_prefix(&old_prefix)
            .map(|rest| format!("{new_path}/{rest}"))
    };

    if let Some(ref new_main) = updated_main_file {
        let _ = state
            .repo
            .update_project(&id, None, Some(new_main), None, None)
            .await;
    } else {
        let _ = state.repo.touch_project(&id).await;
    }
    state
        .emit(
            &id,
            ProjectEvent::FilesUpdated {
                project_id: id.clone(),
            },
        )
        .await;
    Ok(Json(json!({
        "path": new_path,
        "main_file": updated_main_file.unwrap_or(project.main_file),
    })))
}

async fn delete_file(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Query(query): Query<PathQuery>,
) -> Result<impl IntoResponse, ApiError> {
    let auth = resolve_auth(&state, &headers, query.token.as_deref()).await?;
    let share = extract_share_token(&headers, query.share.as_deref());
    let role = resolve_project_role(&state, &auth, &id, share.as_deref()).await?;
    require_edit(role)?;

    state.repo.get_project(&id).await?;
    let norm = ferrotex_core::normalize_display_path(&sanitize_rel_path(&query.path)?);
    state.collab.remove_doc_room(&id, &norm).await;
    state.storage.delete_path(&id, &query.path).await?;
    state.repo.touch_project(&id).await?;
    state
        .emit(
            &id,
            ProjectEvent::FilesUpdated {
                project_id: id.clone(),
            },
        )
        .await;
    Ok(StatusCode::NO_CONTENT)
}

async fn upload_files(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    mut multipart: Multipart,
) -> Result<impl IntoResponse, ApiError> {
    let auth = resolve_auth(&state, &headers, None).await?;
    let share = extract_share_token(&headers, None);
    let role = resolve_project_role(&state, &auth, &id, share.as_deref()).await?;
    require_edit(role)?;

    state.repo.get_project(&id).await?;
    let mut target_dir: Option<String> = None;
    let mut empty_dirs: Vec<String> = Vec::new();
    let mut pending_rel_path: Option<String> = None;
    let mut pending: Vec<(String, Vec<u8>)> = Vec::new();

    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| CoreError::Other(e.to_string()))?
    {
        let name = field.name().unwrap_or("").to_string();
        if name == "dir" {
            let txt = field
                .text()
                .await
                .map_err(|e| CoreError::Other(e.to_string()))?;
            let trimmed = txt.trim().trim_matches('/');
            if !trimmed.is_empty() {
                target_dir = Some(ferrotex_core::normalize_display_path(&sanitize_rel_path(
                    trimmed,
                )?));
            }
            continue;
        }
        if name == "empty_dir" {
            let txt = field
                .text()
                .await
                .map_err(|e| CoreError::Other(e.to_string()))?;
            let trimmed = txt.trim().trim_matches('/');
            if !trimmed.is_empty() {
                empty_dirs.push(trimmed.replace('\\', "/"));
            }
            continue;
        }
        if name == "path" {
            let txt = field
                .text()
                .await
                .map_err(|e| CoreError::Other(e.to_string()))?;
            let trimmed = txt.trim().trim_start_matches('/');
            pending_rel_path = if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.replace('\\', "/"))
            };
            continue;
        }
        let file_name = field
            .file_name()
            .map(|s| s.to_string())
            .unwrap_or_default();
        let override_rel = pending_rel_path.take();
        if file_name.is_empty() && override_rel.is_none() {
            continue;
        }
        let resolved_name = override_rel
            .filter(|s| !s.is_empty())
            .unwrap_or(file_name)
            .replace('\\', "/");
        let bytes = field
            .bytes()
            .await
            .map_err(|e| CoreError::Other(e.to_string()))?;
        pending.push((resolved_name, bytes.to_vec()));
    }

    let mut created_dirs = Vec::new();
    for raw_dir in empty_dirs {
        let clean_dir = ferrotex_core::normalize_display_path(&sanitize_rel_path(&raw_dir)?);
        if clean_dir.split('/').any(|seg| seg == ".git") {
            continue;
        }
        let full_dir = match &target_dir {
            Some(dir) => format!("{dir}/{clean_dir}"),
            None => clean_dir,
        };
        let created = state.storage.create_dir(&id, &full_dir).await?;
        created_dirs.push(created);
    }

    let mut uploaded = Vec::new();
    for (rel_name, bytes) in pending {
        let clean_rel = ferrotex_core::normalize_display_path(&sanitize_rel_path(&rel_name)?);
        if clean_rel.split('/').any(|seg| seg == ".git") {
            continue;
        }
        let rel = match &target_dir {
            Some(dir) => format!("{dir}/{clean_rel}"),
            None => clean_rel,
        };
        let saved = state.storage.write_binary_file(&id, &rel, &bytes).await?;
        if !ProjectStorage::is_binary_extension(StdPath::new(&saved)) {
            if let Ok(text) = std::str::from_utf8(&bytes) {
                state
                    .collab
                    .replace_doc_content(&id, &saved, text, &state.storage)
                    .await;
            }
        }
        uploaded.push(saved);
    }

    state.repo.touch_project(&id).await?;
    state
        .emit(
            &id,
            ProjectEvent::FilesUpdated {
                project_id: id.clone(),
            },
        )
        .await;
    Ok(Json(json!({
        "uploaded": uploaded,
        "created_dirs": created_dirs,
    })))
}

// ----------------------------------------------------------------------
// Compile, PDF, SyncTeX, Export
// ----------------------------------------------------------------------

#[derive(Debug, Deserialize)]
struct AuthQuery {
    token: Option<String>,
    share: Option<String>,
}

async fn compile_project(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    payload: Option<Json<CompileRequest>>,
) -> Result<impl IntoResponse, ApiError> {
    let auth = resolve_auth(&state, &headers, None).await?;
    let share = extract_share_token(&headers, None);
    let role = resolve_project_role(&state, &auth, &id, share.as_deref()).await?;
    require_edit(role)?;

    let project = state.repo.get_project(&id).await?;
    let req = payload.map(|p| p.0).unwrap_or_default();
    let engine = req.compiler.unwrap_or(project.compiler);
    let main_file = req.main_file.unwrap_or_else(|| project.main_file.clone());

    let lock = state.project_lock(&id).await;
    let _guard = lock.lock().await;

    // Flush any live CRDT edits to disk before compiling.
    let _ = state.collab.flush_project(&id, &state.storage).await;

    state
        .emit(
            &id,
            ProjectEvent::CompileStarted {
                project_id: id.clone(),
            },
        )
        .await;

    let src_dir = state.storage.src_dir(&id);
    let build_dir = state.storage.build_dir(&id);
    let _compile_permit = state
        .compile_semaphore
        .acquire()
        .await
        .map_err(|_| CoreError::Other("compile queue closed".into()))?;
    let result = state
        .compiler
        .compile(&src_dir, &build_dir, &main_file, engine, req.clean)
        .await?;

    let _ = state.repo.record_compile(&id, &result).await;
    state
        .last_compile_cache
        .write()
        .await
        .insert(id.clone(), result.clone());
    state
        .emit(
            &id,
            ProjectEvent::CompileFinished {
                project_id: id.clone(),
                result: result.clone(),
            },
        )
        .await;

    // Auto-snapshot in background on clean compile (throttled & hash-deduplicated).
    if result.success {
        let bg_state = state.clone();
        let pid = id.clone();
        let aid = auth.id.clone();
        let aname = auth.display_name.clone();
        tokio::spawn(async move {
            if let Ok(Some(_)) = SnapshotService::capture_snapshot(
                &bg_state.repo,
                &bg_state.storage,
                &pid,
                &aid,
                &aname,
                None,
                true,
            )
            .await
            {
                bg_state
                    .emit(&pid, ProjectEvent::SnapshotsUpdated { project_id: pid.clone() })
                    .await;
            }
        });
    }

    Ok(Json(result))
}

async fn get_pdf(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<AuthQuery>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let auth = resolve_auth(&state, &headers, query.token.as_deref()).await?;
    let share = extract_share_token(&headers, query.share.as_deref());
    let _ = resolve_project_role(&state, &auth, &id, share.as_deref()).await?;

    let project = state.repo.get_project(&id).await?;
    let pdf_path = state.storage.pdf_path(&id, &project.main_file)?;
    if !pdf_path.exists() {
        return Err(ApiError(CoreError::NotFound(
            "PDF has not been compiled yet".into(),
        )));
    }
    let bytes = tokio::fs::read(&pdf_path).await.map_err(CoreError::from)?;
    let resp = Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/pdf")
        .header(header::CACHE_CONTROL, "no-store")
        .body(Body::from(bytes))
        .unwrap();
    Ok(resp)
}

async fn get_log(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, ApiError> {
    let auth = resolve_auth(&state, &headers, None).await?;
    let share = extract_share_token(&headers, None);
    let _ = resolve_project_role(&state, &auth, &id, share.as_deref()).await?;

    state.repo.get_project(&id).await?;
    if let Some(cached) = state.last_compile_cache.read().await.get(&id).cloned() {
        return Ok(Json(Some(cached)));
    }
    let from_db = state.repo.last_compile(&id).await?;
    if let Some(ref res) = from_db {
        state
            .last_compile_cache
            .write()
            .await
            .insert(id.clone(), res.clone());
    }
    Ok(Json(from_db))
}

#[derive(Debug, Deserialize)]
struct SyncTexForwardPayload {
    file: String,
    line: u32,
    #[serde(default)]
    column: u32,
}

async fn synctex_forward(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(payload): Json<SyncTexForwardPayload>,
) -> Result<impl IntoResponse, ApiError> {
    let auth = resolve_auth(&state, &headers, None).await?;
    let share = extract_share_token(&headers, None);
    let _ = resolve_project_role(&state, &auth, &id, share.as_deref()).await?;

    let project = state.repo.get_project(&id).await?;
    let targets = SyncTexService::forward(
        &state.storage.src_dir(&id),
        &state.storage.build_dir(&id),
        &project.main_file,
        &payload.file,
        payload.line.max(1),
        payload.column,
    )
    .await?;
    Ok(Json(json!({ "targets": targets })))
}

#[derive(Debug, Deserialize)]
struct SyncTexInversePayload {
    page: u32,
    x: f64,
    y: f64,
}

async fn synctex_inverse(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(payload): Json<SyncTexInversePayload>,
) -> Result<impl IntoResponse, ApiError> {
    let auth = resolve_auth(&state, &headers, None).await?;
    let share = extract_share_token(&headers, None);
    let _ = resolve_project_role(&state, &auth, &id, share.as_deref()).await?;

    let project = state.repo.get_project(&id).await?;
    let result = SyncTexService::inverse(
        &state.storage.src_dir(&id),
        &state.storage.build_dir(&id),
        &project.main_file,
        payload.page.max(1),
        payload.x.max(0.0),
        payload.y.max(0.0),
    )
    .await?;
    Ok(Json(json!({ "result": result })))
}

async fn export_zip(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<AuthQuery>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let auth = resolve_auth(&state, &headers, query.token.as_deref()).await?;
    let share = extract_share_token(&headers, query.share.as_deref());
    let _ = resolve_project_role(&state, &auth, &id, share.as_deref()).await?;

    let _ = state.collab.flush_project(&id, &state.storage).await;
    let project = state.repo.get_project(&id).await?;
    let bytes = state.storage.export_zip_bytes(&id).await?;
    let safe_name: String = project
        .name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let filename = if safe_name.is_empty() {
        "ferrotex-project.zip".to_string()
    } else {
        format!("{safe_name}.zip")
    };

    let resp = Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/zip")
        .header(
            header::CONTENT_DISPOSITION,
            format!("attachment; filename=\"{filename}\""),
        )
        .body(Body::from(bytes))
        .unwrap();
    Ok(resp)
}

// ----------------------------------------------------------------------
// Version History (Snapshots & Diff)
// ----------------------------------------------------------------------

async fn list_snapshots(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, ApiError> {
    let auth = resolve_auth(&state, &headers, None).await?;
    let share = extract_share_token(&headers, None);
    let _ = resolve_project_role(&state, &auth, &id, share.as_deref()).await?;

    let snaps = state.repo.list_snapshots(&id).await?;
    Ok(Json(snaps))
}

#[derive(Debug, Deserialize)]
struct CreateSnapshotPayload {
    label: Option<String>,
}

async fn create_snapshot(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    payload: Option<Json<CreateSnapshotPayload>>,
) -> Result<impl IntoResponse, ApiError> {
    let auth = resolve_auth(&state, &headers, None).await?;
    let share = extract_share_token(&headers, None);
    let role = resolve_project_role(&state, &auth, &id, share.as_deref()).await?;
    require_edit(role)?;

    let _ = state.collab.flush_project(&id, &state.storage).await;
    let label = payload.and_then(|p| p.0.label);
    let snap = SnapshotService::capture_snapshot(
        &state.repo,
        &state.storage,
        &id,
        &auth.id,
        &auth.display_name,
        label.as_deref(),
        false,
    )
    .await?
    .ok_or_else(|| CoreError::Other("failed to capture snapshot".into()))?;

    state
        .emit(
            &id,
            ProjectEvent::SnapshotsUpdated {
                project_id: id.clone(),
            },
        )
        .await;
    Ok((StatusCode::CREATED, Json(snap)))
}

async fn list_snapshot_files(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((id, snap_id)): Path<(String, String)>,
) -> Result<impl IntoResponse, ApiError> {
    let auth = resolve_auth(&state, &headers, None).await?;
    let share = extract_share_token(&headers, None);
    let _ = resolve_project_role(&state, &auth, &id, share.as_deref()).await?;

    let _ = state.repo.get_snapshot(&id, &snap_id).await?;
    let files = state.repo.list_snapshot_file_metas(&snap_id).await?;
    Ok(Json(files))
}

#[derive(Debug, Deserialize)]
struct DiffQuery {
    against: Option<String>,
}

async fn diff_snapshot(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((id, snap_id)): Path<(String, String)>,
    Query(query): Query<DiffQuery>,
) -> Result<impl IntoResponse, ApiError> {
    let auth = resolve_auth(&state, &headers, None).await?;
    let share = extract_share_token(&headers, None);
    let _ = resolve_project_role(&state, &auth, &id, share.as_deref()).await?;

    if query.against.is_none() || query.against.as_deref() == Some("current") {
        let _ = state.collab.flush_project(&id, &state.storage).await;
    }

    let diff = SnapshotService::diff_snapshot(
        &state.repo,
        &state.storage,
        &id,
        &snap_id,
        query.against.as_deref(),
    )
    .await?;
    Ok(Json(diff))
}

#[derive(Debug, Deserialize)]
struct RestorePayload {
    path: Option<String>,
}

async fn restore_snapshot(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((id, snap_id)): Path<(String, String)>,
    payload: Option<Json<RestorePayload>>,
) -> Result<impl IntoResponse, ApiError> {
    let auth = resolve_auth(&state, &headers, None).await?;
    let share = extract_share_token(&headers, None);
    let role = resolve_project_role(&state, &auth, &id, share.as_deref()).await?;
    require_edit(role)?;

    let _ = state.collab.flush_project(&id, &state.storage).await;
    let only_path = payload.and_then(|p| p.0.path);
    let changes = SnapshotService::restore_snapshot(
        &state.repo,
        &state.storage,
        &id,
        &snap_id,
        &auth.id,
        &auth.display_name,
        only_path.as_deref(),
    )
    .await?;

    for (path, content_opt) in &changes {
        match content_opt {
            Some(text) => {
                state
                    .collab
                    .replace_doc_content(&id, path, text, &state.storage)
                    .await
            }
            None => state.collab.remove_doc_room(&id, path).await,
        }
    }

    state
        .emit(
            &id,
            ProjectEvent::FilesUpdated {
                project_id: id.clone(),
            },
        )
        .await;
    state
        .emit(
            &id,
            ProjectEvent::SnapshotsUpdated {
                project_id: id.clone(),
            },
        )
        .await;
    Ok(Json(json!({ "restored": changes.len() })))
}

// ----------------------------------------------------------------------
// Inline Comments & Review Threads
// ----------------------------------------------------------------------

#[derive(Debug, Deserialize)]
struct CommentsQuery {
    file: Option<String>,
    #[serde(default = "default_true")]
    include_resolved: bool,
}

fn default_true() -> bool {
    true
}

async fn list_comments(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Query(query): Query<CommentsQuery>,
) -> Result<impl IntoResponse, ApiError> {
    let auth = resolve_auth(&state, &headers, None).await?;
    let share = extract_share_token(&headers, None);
    let _ = resolve_project_role(&state, &auth, &id, share.as_deref()).await?;

    let threads = state
        .repo
        .list_comment_threads(&id, query.file.as_deref(), query.include_resolved)
        .await?;
    Ok(Json(threads))
}

#[derive(Debug, Deserialize)]
struct CreateCommentPayload {
    file_path: String,
    line_start: u32,
    line_end: Option<u32>,
    quote: Option<String>,
    body: String,
}

async fn create_comment(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(payload): Json<CreateCommentPayload>,
) -> Result<impl IntoResponse, ApiError> {
    let auth = resolve_auth(&state, &headers, None).await?;
    let share = extract_share_token(&headers, None);
    let role = resolve_project_role(&state, &auth, &id, share.as_deref()).await?;
    require_edit(role)?;

    let clean_path = ferrotex_core::normalize_display_path(&sanitize_rel_path(&payload.file_path)?);
    let thread = state
        .repo
        .create_comment_thread(
            &id,
            &clean_path,
            payload.line_start,
            payload.line_end.unwrap_or(payload.line_start),
            payload.quote.as_deref(),
            &auth.id,
            &auth.display_name,
            &auth.color,
            &payload.body,
        )
        .await?;
    state
        .emit(
            &id,
            ProjectEvent::CommentsUpdated {
                project_id: id.clone(),
            },
        )
        .await;
    Ok((StatusCode::CREATED, Json(thread)))
}

#[derive(Debug, Deserialize)]
struct ReplyCommentPayload {
    body: String,
}

async fn reply_comment(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((id, thread_id)): Path<(String, String)>,
    Json(payload): Json<ReplyCommentPayload>,
) -> Result<impl IntoResponse, ApiError> {
    let auth = resolve_auth(&state, &headers, None).await?;
    let share = extract_share_token(&headers, None);
    let role = resolve_project_role(&state, &auth, &id, share.as_deref()).await?;
    require_edit(role)?;

    let thread = state
        .repo
        .add_comment_reply(
            &id,
            &thread_id,
            &auth.id,
            &auth.display_name,
            &auth.color,
            &payload.body,
        )
        .await?;
    state
        .emit(
            &id,
            ProjectEvent::CommentsUpdated {
                project_id: id.clone(),
            },
        )
        .await;
    Ok(Json(thread))
}

#[derive(Debug, Deserialize)]
struct UpdateCommentPayload {
    resolved: bool,
}

async fn update_comment(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((id, thread_id)): Path<(String, String)>,
    Json(payload): Json<UpdateCommentPayload>,
) -> Result<impl IntoResponse, ApiError> {
    let auth = resolve_auth(&state, &headers, None).await?;
    let share = extract_share_token(&headers, None);
    let role = resolve_project_role(&state, &auth, &id, share.as_deref()).await?;
    require_edit(role)?;

    let thread = state
        .repo
        .set_comment_resolved(&id, &thread_id, payload.resolved)
        .await?;
    state
        .emit(
            &id,
            ProjectEvent::CommentsUpdated {
                project_id: id.clone(),
            },
        )
        .await;
    Ok(Json(thread))
}

async fn delete_comment(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((id, thread_id)): Path<(String, String)>,
) -> Result<impl IntoResponse, ApiError> {
    let auth = resolve_auth(&state, &headers, None).await?;
    let share = extract_share_token(&headers, None);
    let role = resolve_project_role(&state, &auth, &id, share.as_deref()).await?;
    require_edit(role)?;

    state.repo.delete_comment_thread(&id, &thread_id).await?;
    state
        .emit(
            &id,
            ProjectEvent::CommentsUpdated {
                project_id: id.clone(),
            },
        )
        .await;
    Ok(StatusCode::NO_CONTENT)
}
