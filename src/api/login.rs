use std::collections::BTreeSet;

use crate::{
    api::{ApiCtx, ApiResult},
    oknoid::{IdEvent, Role},
};
use axum::{
    Json,
    extract::{Path, State, WebSocketUpgrade, ws::WebSocket},
    response::{IntoResponse, Response},
};
use futures::SinkExt;
use log::{error, warn};
use reqwest::StatusCode;
use serde::Serialize;
use teloxide::types::UserId;
use tokio::sync::broadcast::error::RecvError;

#[derive(Serialize)]
pub struct UserResponse {
    pub id: UserId,
    pub username: Option<String>,
    pub first_name: String,
    pub roles: BTreeSet<Role>,
    pub is_banned: bool,
    pub reputation: i32,
    pub bio: Option<String>,
}

pub async fn auth(State(ctx): State<ApiCtx>, Path(token): Path<String>) -> Response {
    match ctx.login.check_token(token.as_str()) {
        Ok(user_id) => match ctx.db.get_user_info(user_id).await {
            Ok(user) => Json(UserResponse {
                id: user_id,
                username: user.username,
                first_name: user.first_name,
                roles: user.roles,
                is_banned: user.is_banned,
                reputation: user.reputation,
                bio: user.bio,
            })
            .into_response(),
            Err(err) => {
                error!("login failed: {err}");
                StatusCode::UNAUTHORIZED.into_response()
            }
        },
        Err(err) => {
            error!("token validation error: {err}");
            StatusCode::UNAUTHORIZED.into_response()
        }
    }
}

pub async fn ban(
    State(ctx): State<ApiCtx>,
    Path((token, user)): Path<(String, UserId)>,
) -> ApiResult {
    let Ok(admin) = ctx.login.check_token(token.as_str()) else {
        return Ok(StatusCode::UNAUTHORIZED.into_response());
    };

    if !ctx.db.check_user_privileges(admin).await? {
        return Ok(StatusCode::FORBIDDEN.into_response());
    };

    ctx.db.set_user_banned(user, true).await?;
    Ok(StatusCode::OK.into_response())
}

pub async fn events_ws(State(ctx): State<ApiCtx>, upgrade: WebSocketUpgrade) -> Response {
    upgrade.on_upgrade(|mut socket| async move {
        let mut receiver = ctx.db.get_events_receiver();

        loop {
            match receiver.recv().await {
                Ok(event) => {
                    if let Err(err) = send_event(&mut socket, event).await {
                        error!("failed to send event: {err}");
                    }
                }
                Err(RecvError::Lagged(count)) => {
                    warn!("websocket connection dropped {count} events");
                }
                Err(RecvError::Closed) => {
                    error!("events channel closed!");
                    let _ = socket.close().await;
                    break;
                }
            }
        }
    })
}

async fn send_event(socket: &mut WebSocket, event: IdEvent) -> anyhow::Result<()> {
    socket.send(serde_json::to_string(&event)?.into()).await?;

    Ok(())
}
