use crate::bot::{BotContext, router::CommandInfo, scheme::REG_CALLBACK};
use log::error;
use teloxide::{
    payloads::SendMessageSetters,
    requests::Requester,
    types::{InlineKeyboardButton, InlineKeyboardMarkup, ParseMode},
};

pub async fn on_auth_command(ctx: &BotContext, info: &CommandInfo, _: ()) -> anyhow::Result<()> {
    if !ctx.db.users_exist(info.from.id).await? {
        ctx.bot
            .send_message(
                info.chat.id,
                "Чтобы получить токен, вам нужно создать профиль!",
            )
            .reply_markup(InlineKeyboardMarkup::new([[
                InlineKeyboardButton::callback("Регистрация", REG_CALLBACK),
            ]]))
            .await?;
        return Ok(());
    }

    match ctx.login.create_token(info.from.id) {
        Ok(token) => {
            let msg = format!("Ваш токен: <code>{token}</code>, его время действия ограничено!");
            ctx.bot
                .send_message(info.chat.id, msg)
                .parse_mode(ParseMode::Html)
                .await?;
            Ok(())
        }
        Err(err) => {
            error!(
                "Failed to get token for user {} ({}): {err}",
                info.from.username.as_ref().unwrap_or(&info.from.first_name),
                info.from.id
            );

            ctx.bot
                .send_message(info.chat.id, "Не удалось получить токен, попробуйте позже.")
                .await?;

            Ok(())
        }
    }
}

pub async fn on_deactivate_command(
    ctx: &BotContext,
    info: &CommandInfo,
    _: (),
) -> anyhow::Result<()> {
    let msg = if ctx.login.remove(info.from.id) {
        "Ваш токен отозван."
    } else {
        "У вас нет активного токена."
    };

    ctx.bot.send_message(info.chat.id, msg).await?;
    Ok(())
}
