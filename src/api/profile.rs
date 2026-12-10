use crate::api::{ApiCtx, ApiResult};
use axum::{
    Json,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::IntoResponse,
};
use serde::{Deserialize, Serialize};
use teloxide::types::UserId;

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
enum NotificationFiler {
    #[default]
    All,
    New,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct NotificationsQuery {
    filter: NotificationFiler,
}

#[derive(Deserialize)]
pub struct PostNotificationRequest {
    title: String,
    body: String,
}

#[derive(Serialize)]
pub struct NotificationResponse {
    id: i32,
    title: String,
    body: String,
}

pub async fn get_notifications(
    State(ctx): State<ApiCtx>,
    Path(user): Path<UserId>,
    Query(query): Query<NotificationsQuery>,
) -> ApiResult {
    let data = match query.filter {
        NotificationFiler::New => ctx.db.get_no_seen_notifications(user).await?,
        NotificationFiler::All => ctx.db.get_all_notifications(user).await?,
    };

    ctx.db.mark_all_notifications_seen(user).await?;

    let response: Vec<_> = data
        .into_iter()
        .map(|notification| NotificationResponse {
            id: notification.id,
            title: notification.title,
            body: notification.body,
        })
        .collect();

    Ok(Json(response).into_response())
}

pub async fn post_notifications(
    State(ctx): State<ApiCtx>,
    Path(user): Path<UserId>,
    headers: HeaderMap,
    Json(payload): Json<PostNotificationRequest>,
) -> ApiResult {
    let token = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|header| header.strip_prefix("Bearer "));

    if token != Some(&ctx.config.internal_api_token) {
        return Ok(StatusCode::UNAUTHORIZED.into_response());
    }

    ctx.db
        .add_notification(user, &payload.title, &payload.body)
        .await?;
    Ok(StatusCode::OK.into_response())
}
