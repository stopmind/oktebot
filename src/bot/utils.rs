use crate::{
    AResult,
    bot::{
        BotContext,
        args::Mention,
        scheme::{CANCEL_CALLBACK, MENU_CALLBACK},
    },
    model::internal::Internal,
};
use anyhow::bail;
use reqwest::Client;
use serde_json::json;
use std::fmt::Write;
use teloxide::{
    Bot,
    requests::Requester,
    types::{Chat, ChatId, ChatKind, InlineKeyboardButton, UserId},
};

pub fn menu_button() -> InlineKeyboardButton {
    InlineKeyboardButton::callback("В меню", MENU_CALLBACK)
}

pub fn cancel_button() -> InlineKeyboardButton {
    InlineKeyboardButton::callback("Отмена", CANCEL_CALLBACK)
}

pub async fn resolve_mention(users: &Internal, mention: &Mention) -> AResult<Vec<UserId>> {
    let results = match mention {
        Mention::Username(username) => users.resolve_username(username).await?.map(|id| vec![id]),
        Mention::UserId(id) => users.user_exist(*id).await?.then(|| vec![*id]),
        Mention::Firstname(first_name) => {
            let ids = users.resolve_first_name(first_name).await?;
            Some(ids)
        }
    };

    Ok(results.unwrap_or_default())
}

pub async fn user_not_found(bot: &Bot, chat_id: ChatId) -> AResult<()> {
    bot.send_message(chat_id, "Пользователь не найден!").await?;
    Ok(())
}

pub async fn multiple_users_found(
    bot: &Bot,
    users: &Internal,
    chat_id: ChatId,
    users_id: impl Iterator<Item = UserId>,
) -> AResult<()> {
    let mut message = "Найдено несколько пользователей, выберите одного и используйте команду повторно, указав id или username:\n".to_owned();
    for user_id in users_id {
        let names = users.get_user_names(user_id).await?;
        writeln!(message, "> {names} id: {user_id}").expect("writing to string cannot fail");
    }

    bot.send_message(chat_id, message).await?;
    Ok(())
}

pub async fn get_exactly_one_user(
    bot: &Bot,
    users: &Internal,
    chat_id: ChatId,
    mention: &Mention,
) -> AResult<UserId> {
    let mut targets = resolve_mention(users, mention).await?;

    if targets.len() > 1 {
        multiple_users_found(bot, users, chat_id, targets.into_iter()).await?;
        bail!("multiple users found")
    }

    let Some(target) = targets.pop() else {
        user_not_found(bot, chat_id).await?;
        bail!("no users found")
    };

    Ok(target)
}

#[macro_export]
macro_rules! fmt_callback {
    [$name:expr $(, $arg:expr)*] => {
        {
            use std::fmt::Write;
            let mut result = format!("{}", $name);
            $(write!(result, ":{}", $arg).unwrap();)*
            result
        }
    };
}

const INVALID_USAGE_MSG: &str = "Некорректное использование команды.";

pub async fn invalid_usage(ctx: &BotContext, chat: &Chat, user_id: UserId) -> AResult<()> {
    if matches!(chat.kind, ChatKind::Private(..)) {
        ctx.bot.send_message(chat.id, INVALID_USAGE_MSG).await?;
    } else {
        let client = Client::new();
        let url = format!(
            "https://api.telegram.org/bot{}/sendMessage",
            ctx.config.token
        );

        let payload = json!({
            "chat_id": chat.id.0,
            "receiver_user_id": user_id.0,
            "text": INVALID_USAGE_MSG
        });

        client
            .post(url)
            .json(&payload)
            .send()
            .await?
            .error_for_status()?;
    }

    Ok(())
}
