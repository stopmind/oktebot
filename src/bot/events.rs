use std::borrow::Cow;
use crate::bot::BotContext;
use log::error;
use std::sync::Arc;
use teloxide::payloads::SendMessageSetters;
use teloxide::prelude::Requester;
use teloxide::types::ParseMode;
use tokio::sync::broadcast::error::RecvError;
use crate::model::internal::{Event, Notification, Submission};

async fn send_notification(ctx: &BotContext, notification: Notification) {
    let text = format!("<b>{}</b>\n\n{}", notification.title, notification.body);
    if let Err(err) = ctx
        .bot
        .send_message(notification.user_id, text)
        .parse_mode(ParseMode::Html)
        .await {
        error!("Failed to send user notification: {}", err);
    }
}

async fn send_submit(ctx: &BotContext, submission: Submission) {
    let text = format!(
        "<i>ТОЛЬКО ЧТО БЫЛ ПРИНЯТ НОВЫЙ САБМИТ</i>\n{} by {}\n{}\n<a href=\"https://oknoweb.ru/submissions/{}\">ссылка ссылка ссылка\nссылка ссылка ссылка</a>\n",
        submission.name,
        submission.author,
        if let Some(info) = submission.additional_info {
            Cow::Owned(
                info.replace('<', ";lt")
                    .replace('>', ";gt")
            )
        } else {
            Cow::Borrowed("<i>Нет описания.</i>")
        },
        submission.id,
    );
    if let Err(err) = ctx
        .bot
        .send_message(ctx.config.submissions_chat, text)
        .parse_mode(ParseMode::Html)
        .await {
        error!("Failed to send submit notification: {}", err);
    }
}

pub async fn events_worker(ctx: Arc<BotContext>) {
    let mut receiver = ctx.internal.get_event_receiver();
    loop {
        match receiver.recv().await {
            Ok(Event::Notification(notification)) => {
                send_notification(&ctx, notification).await;
            },
            Ok(Event::Submit(submission)) => {
                send_submit(&ctx, submission).await;
            }
            Err(RecvError::Closed) => break,
            Err(err) => error!("{err}"),
        }
    }
}