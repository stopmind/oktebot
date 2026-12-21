use crate::bot::{BotContext, router::CommandInfo};
use teloxide::{payloads::SendMessageSetters, requests::Requester, types::ParseMode};

pub async fn on_random_command(
    ctx: &BotContext,
    info: &CommandInfo,
    _args: (),
) -> anyhow::Result<()> {
    let sub = ctx.internal.random().await?;
    let text = format!(
        "И вам выпааалл....\n{} by {}\n\n<a href=\"https://oknoweb.ru/submissions/{}\">ссылка ссылка ссылка\nссылка ссылка ссылка</a>",
        sub.name, sub.author, sub.id
    );
    ctx.bot
        .send_message(info.chat.id, text)
        .parse_mode(ParseMode::Html)
        .await?;
    Ok(())
}
