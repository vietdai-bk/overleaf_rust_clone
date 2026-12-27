use crate::auth_mw::{extract_share_token, resolve_auth, resolve_project_role};
use crate::state::AppState;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
pub struct ProjectWsQuery {
    pub token: Option<String>,
    pub share: Option<String>,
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
    if let Err(err) = resolve_project_role(&state, &auth, &project_id, share.as_deref()).await {
        return err.into_response();
    }

    ws.on_upgrade(move |socket| handle_project_events(socket, state, project_id))
}

async fn handle_project_events(socket: WebSocket, state: AppState, project_id: String) {
    let mut rx = state.subscribe(&project_id).await;
    let (mut sender, mut receiver) = socket.split();

    let send_task = tokio::spawn(async move {
        while let Ok(event) = rx.recv().await {
            if let Ok(json) = serde_json::to_string(&event) {
                if sender.send(Message::Text(json.into())).await.is_err() {
                    break;
                }
            }
        }
    });

    while let Some(Ok(msg)) = receiver.next().await {
        match msg {
            Message::Close(_) => break,
            Message::Ping(_) | Message::Pong(_) => {}
            _ => {}
        }
    }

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

    while let Some(Ok(msg)) = receiver.next().await {
        match msg {
            Message::Binary(bytes) => {
                let replies = room.handle_client_message(peer_id, &bytes, can_edit).await;
                for reply in replies {
                    if out_tx.send(reply).await.is_err() {
                        break;
                    }
                }
            }
            Message::Close(_) => break,
            Message::Ping(_) | Message::Pong(_) | Message::Text(_) => {}
        }
    }

    room.disconnect_peer(peer_id).await;
    let _ = state.collab.flush_room(&project_id, &rel_path, &state.storage).await;
    bcast_task.abort();
    send_task.abort();
}
