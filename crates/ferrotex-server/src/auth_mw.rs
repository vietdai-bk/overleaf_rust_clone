use crate::routes::ApiError;
use crate::state::AppState;
use axum::http::HeaderMap;
use ferrotex_core::{CoreError, ProjectRole};

#[derive(Debug, Clone)]
pub struct AuthUser {
    pub id: String,
    pub email: String,
    pub display_name: String,
    pub color: String,
    pub is_admin: bool,
    pub is_guest: bool,
    pub share_token: Option<String>,
}

pub fn extract_bearer_token(headers: &HeaderMap, query_token: Option<&str>) -> Option<String> {
    if let Some(auth_hdr) = headers.get("authorization").and_then(|v| v.to_str().ok()) {
        if let Some(rest) = auth_hdr
            .strip_prefix("Bearer ")
            .or_else(|| auth_hdr.strip_prefix("bearer "))
        {
            let t = rest.trim();
            if !t.is_empty() {
                return Some(t.to_string());
            }
        }
    }
    query_token
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

pub fn extract_share_token(headers: &HeaderMap, query_share: Option<&str>) -> Option<String> {
    if let Some(v) = headers.get("x-share-token").and_then(|v| v.to_str().ok()) {
        let t = v.trim();
        if !t.is_empty() {
            return Some(t.to_string());
        }
    }
    query_share
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

pub async fn resolve_auth(
    state: &AppState,
    headers: &HeaderMap,
    query_token: Option<&str>,
) -> Result<AuthUser, ApiError> {
    if let Some(token) = extract_bearer_token(headers, query_token) {
        let claims = state.auth.verify_token(&token)?;

        if claims.guest {
            if !state.allow_guest_share {
                return Err(ApiError(CoreError::Forbidden(
                    "guest access is disabled on this server".into(),
                )));
            }
            return Ok(AuthUser {
                id: claims.sub,
                email: claims.email,
                display_name: claims.display_name,
                color: claims.color,
                is_admin: false,
                is_guest: true,
                share_token: claims.share_token,
            });
        }

        // Live database check ensures disabled accounts and revoked tokens are rejected immediately.
        let Some((db_is_admin, disabled, token_version)) =
            state.repo.get_user_auth_state(&claims.sub).await?
        else {
            return Err(ApiError(CoreError::Unauthorized(
                "session expired or account removed".into(),
            )));
        };
        if disabled {
            return Err(ApiError(CoreError::Unauthorized(
                "account has been disabled by an administrator".into(),
            )));
        }
        if token_version != claims.tv {
            return Err(ApiError(CoreError::Unauthorized(
                "session has been revoked; please sign in again".into(),
            )));
        }

        return Ok(AuthUser {
            id: claims.sub,
            email: claims.email,
            display_name: claims.display_name,
            color: claims.color,
            is_admin: db_is_admin,
            is_guest: false,
            share_token: claims.share_token,
        });
    }

    if state.auth_required {
        return Err(ApiError(CoreError::Unauthorized(
            "authentication required".into(),
        )));
    }

    Ok(AuthUser {
        id: state.local_user.id.clone(),
        email: state.local_user.email.clone(),
        display_name: state.local_user.display_name.clone(),
        color: state.local_user.color.clone(),
        is_admin: false,
        is_guest: false,
        share_token: None,
    })
}

pub async fn resolve_project_role(
    state: &AppState,
    auth: &AuthUser,
    project_id: &str,
    share_token: Option<&str>,
) -> Result<ProjectRole, ApiError> {
    if auth.is_guest && !state.allow_guest_share {
        return Err(ApiError(CoreError::Forbidden(
            "guest access is disabled on this server".into(),
        )));
    }

    // 1. Check explicit project membership first (for registered users).
    if !auth.is_guest {
        if let Some(role) = state.repo.get_member_role(project_id, &auth.id).await? {
            return Ok(role);
        }
    }

    // 2. Check share token from header/query or embedded in a guest JWT.
    let effective_share = share_token.or(auth.share_token.as_deref());
    if let Some(tok) = effective_share {
        if let Some(link) = state.repo.get_share_link_by_token(tok).await? {
            if link.project_id == project_id && link.enabled {
                return Ok(link.role);
            }
        }
    }

    // 3. Local-first fallback when auth is disabled and request uses local author.
    if !state.auth_required && !auth.is_guest && auth.id == state.local_user.id {
        return Ok(ProjectRole::Owner);
    }

    Err(ApiError(CoreError::Forbidden(
        "you do not have access to this project".into(),
    )))
}

pub fn require_edit(role: ProjectRole) -> Result<(), ApiError> {
    if role.can_edit() {
        Ok(())
    } else {
        Err(ApiError(CoreError::Forbidden(
            "view-only access cannot modify this project".into(),
        )))
    }
}

pub fn require_manage(role: ProjectRole) -> Result<(), ApiError> {
    if role.can_manage() {
        Ok(())
    } else {
        Err(ApiError(CoreError::Forbidden(
            "only project owners can perform this action".into(),
        )))
    }
}

pub fn require_admin(auth: &AuthUser) -> Result<(), ApiError> {
    if !auth.is_guest && auth.is_admin {
        Ok(())
    } else {
        Err(ApiError(CoreError::Forbidden(
            "administrator privileges required".into(),
        )))
    }
}
