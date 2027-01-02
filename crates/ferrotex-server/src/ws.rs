use crate::auth_mw::{extract_share_token, resolve_auth, resolve_project_role, AuthUser};
use crate::state::{AppState, ProjectEvent, ProjectPresenceEntry};
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use ferrotex_core::ProjectRole;
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
pub struct ProjectWsQuery {
    pub token: Option<String>,
    pub share: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ClientPresenceMsg {
    #[serde(rename = "type")]
    msg_type: String,
    path: Option<String>,
}

pub async fn project_ws(
    Path(project_id): Path<String>,
    Query(query): Query<ProjectWsQuery>,
    headers: HeaderMap,
    State(state): State<AppState>,
    ws: WebSocketUpgrade,
) -> Response {
    let auth = match resolve_auth(&state, &headers, query.token.as_deref()).await {
        Ok(u) => u,
        Err(err) => return err.into_response(),
    };
    let share = extract_share_token(&headers, query.share.as_deref());
    let role = match resolve_project_role(&state, &auth, &project_id, share.as_deref()).await {
        Ok(r) => r,
        Err(err) => return err.into_response(),
    };

    ws.on_upgrade(move |socket| handle_project_events(socket, state, project_id, auth, role))
}

async fn handle_project_events(
    socket: WebSocket,
    state: AppState,
    project_id: String,
    auth: AuthUser,
    role: ProjectRole,
) {
    let session_id = state.alloc_presence_session_id();
    let mut rx = state.subscribe(&project_id).await;
    let (mut sender, mut receiver) = socket.split();

    let (out_tx, mut out_rx) = tokio::sync::mpsc::channel::<String>(64);

    let initial_users = state
        .register_presence(
            &project_id,
            session_id,
            ProjectPresenceEntry {
                user_id: auth.id,
                display_name: auth.display_name,
                color: auth.color,
                role,
                active_file: None,
            },
        )
        .await;
    let init_event = ProjectEvent::PresenceUpdated {
        project_id: project_id.clone(),
        users: initial_users.clone(),
    };
    if let Ok(json) = serde_json::to_string(&init_event) {
        let _ = out_tx.send(json).await;
    }
    state.emit(&project_id, init_event).await;

    let fwd_tx = out_tx.clone();
    let event_task = tokio::spawn(async move {
        while let Ok(event) = rx.recv().await {
            if let Ok(json) = serde_json::to_string(&event) {
                if fwd_tx.send(json).await.is_err() {
                    break;
                }
            }
        }
    });

    let send_task = tokio::spawn(async move {
        while let Some(text) = out_rx.recv().await {
            if sender.send(Message::Text(text.into())).await.is_err() {
                break;
            }
        }
    });

    while let Some(Ok(msg)) = receiver.next().await {
        match msg {
            Message::Text(txt) => {
                if let Ok(parsed) = serde_json::from_str::<ClientPresenceMsg>(&txt) {
                    if parsed.msg_type == "active_file" {
                        let clean_file = parsed.path.as_deref().and_then(|p| {
                            let trimmed = p.trim();
                            if trimmed.is_empty() {
                                return None;
                            }
                            ferrotex_core::sanitize_rel_path(trimmed)
                                .ok()
                                .map(|rel| ferrotex_core::normalize_display_path(&rel))
                        });
                        let users = state
                            .update_presence_file(&project_id, session_id, clean_file)
                            .await;
                        state
                            .emit(
                                &project_id,
                                ProjectEvent::PresenceUpdated {
                                    project_id: project_id.clone(),
                                    users,
                                },
                            )
                            .await;
                    }
                }
            }
            Message::Close(_) => break,
            Message::Ping(_) | Message::Pong(_) => {}
            _ => {}
        }
    }

    let remaining = state.unregister_presence(&project_id, session_id).await;
    state
        .emit(
            &project_id,
            ProjectEvent::PresenceUpdated {
                project_id: project_id.clone(),
                users: remaining,
            },
        )
        .await;
    event_task.abort();
    send_task.abort();
}

#[derive(Debug, Deserialize)]
pub struct DocWsQuery {
    pub path: String,
    pub token: Option<String>,
    pub share: Option<String>,
}

pub async fn doc_ws(
    Path(project_id): Path<String>,
    Query(query): Query<DocWsQuery>,
    headers: HeaderMap,
    State(state): State<AppState>,
    ws: WebSocketUpgrade,
) -> Response {
    let auth = match resolve_auth(&state, &headers, query.token.as_deref()).await {
        Ok(u) => u,
        Err(err) => return err.into_response(),
    };
    let share = extract_share_token(&headers, query.share.as_deref());
    let role = match resolve_project_role(&state, &auth, &project_id, share.as_deref()).await {
        Ok(r) => r,
        Err(err) => return err.into_response(),
    };

    let clean_path = match ferrotex_core::sanitize_rel_path(&query.path) {
        Ok(p) => ferrotex_core::normalize_display_path(&p),
        Err(err) => return (StatusCode::BAD_REQUEST, err.to_string()).into_response(),
    };

    let room = match state
        .collab
        .get_or_load_room(&project_id, &clean_path, &state.storage)
        .await
    {
        Ok(r) => r,
        Err(err) => return crate::routes::ApiError(err).into_response(),
    };

    let can_edit = role.can_edit();
    ws.on_upgrade(move |socket| {
        handle_doc_socket(socket, state, project_id, clean_path, room, can_edit)
    })
}

async fn handle_doc_socket(
    socket: WebSocket,
    state: AppState,
    project_id: String,
    rel_path: String,
    room: std::sync::Arc<crate::collab::DocRoom>,
    can_edit: bool,
) {
    let peer_id = state.collab.alloc_peer_id();
    let mut rx = room.subscribe();
    let mut proj_rx = state.subscribe(&project_id).await;
    let (mut sender, mut receiver) = socket.split();

    // Outgoing direct replies + broadcasts share one bounded channel.
    let (out_tx, mut out_rx) = tokio::sync::mpsc::channel::<Vec<u8>>(256);

    for init_frame in room.initial_messages().await {
        let _ = out_tx.send(init_frame).await;
    }

    let send_task = tokio::spawn(async move {
        while let Some(frame) = out_rx.recv().await {
            if sender.send(Message::Binary(frame.into())).await.is_err() {
                break;
            }
        }
    });

    let bcast_tx = out_tx.clone();
    let bcast_task = tokio::spawn(async move {
        while let Ok((origin_peer, frame)) = rx.recv().await {
            if origin_peer != peer_id && bcast_tx.send(frame).await.is_err() {
                break;
            }
        }
    });

    loop {
        tokio::select! {
            maybe_msg = receiver.next() => {
                match maybe_msg {
                    Some(Ok(Message::Binary(bytes))) => {
                        let replies = room.handle_client_message(peer_id, &bytes, can_edit).await;
                        for reply in replies {
                            if out_tx.send(reply).await.is_err() {
                                break;
                            }
                        }
                    }
                    Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                    Some(Ok(Message::Ping(_))) | Some(Ok(Message::Pong(_))) | Some(Ok(Message::Text(_))) => {}
                }
            }
            ev = proj_rx.recv() => {
                if let Ok(ProjectEvent::MembersUpdated { .. }) = ev {
                    // Force clean reconnect so clients re-authorize with updated role/access.
                    break;
                }
            }
        }
    }

    room.disconnect_peer(peer_id).await;
    let _ = state.collab.flush_room(&project_id, &rel_path, &state.storage).await;
    bcast_task.abort();
    send_task.abort();
}
