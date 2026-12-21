use crate::{
    AResult,
    bot::{
        BotContext,
        args::{Mention, get_args},
        router::{CallbackInfo, CommandInfo},
        scheme::{
            BIO_CALLBACK, CANCEL_CALLBACK, MENU_CALLBACK, TOP_CALLBACK_PREFIX, UNIT_JOIN_CALLBACK,
        },
        session::{SessionState, Sessions},
        utils,
        utils::{get_exactly_one_user, menu_button},
    },
    config::Config,
    db::Role,
    fmt_callback,
    model::internal::{Internal, RespectResult, UserAlreadyExist, UserInfo, UserNotFound},
};
use std::{fmt::Write, iter, str::FromStr};
use teloxide::{
    Bot,
    payloads::{SendMessageSetters, SendPhotoSetters, SetMessageReactionSetters},
    requests::Requester,
    types::{
        Chat, ChatId, InlineKeyboardButton, InlineKeyboardButtonKind, InlineKeyboardMarkup,
        InputFile, Message, ParseMode, ReactionType, User, UserId,
    },
};

pub async fn check_username(users: &Internal, user: &User) -> AResult<()> {
    users
        .update_user_names(user.id, user.username.as_deref(), user.first_name.as_str())
        .await?;

    Ok(())
}

async fn bio(
    bot: &Bot,
    sessions: &Sessions,
    user_id: UserId,
    chat: &Chat,
    users: &Internal,
) -> anyhow::Result<()> {
    if !users.user_exist(user_id).await? {
        bot.send_message(chat.id, "У вас нет профиля.").await?;
        return Ok(());
    }

    sessions.set(user_id, SessionState::WaitBioMessage);

    bot.send_message(
        chat.id,
        "Отправьте описание для профиля следующим сообщением.",
    )
    .reply_markup(InlineKeyboardMarkup::new([[InlineKeyboardButton::new(
        "Отмена",
        InlineKeyboardButtonKind::CallbackData(CANCEL_CALLBACK.to_string()),
    )]]))
    .await?;
    Ok(())
}

pub async fn on_bio_command(ctx: &BotContext, info: &CommandInfo, _args: ()) -> anyhow::Result<()> {
    bio(
        &ctx.bot,
        &ctx.sessions,
        info.from.id,
        &info.chat,
        &ctx.internal,
    )
    .await?;
    Ok(())
}

pub async fn on_bio_callback(ctx: &BotContext, info: &CallbackInfo, _: ()) -> anyhow::Result<()> {
    bio(
        &ctx.bot,
        &ctx.sessions,
        info.from.id,
        info.message.chat(),
        &ctx.internal,
    )
    .await?;
    Ok(())
}

pub async fn on_bio_message(
    ctx: &BotContext,
    message: &Message,
    (user,): (&User,),
) -> anyhow::Result<()> {
    let Some(text) = message.text() else {
        ctx.bot
            .send_message(message.chat.id, "Отправьте сообщение с текстом!")
            .await?;
        return Ok(());
    };

    if text.trim().is_empty() {
        ctx.bot
            .send_message(message.chat.id, "Описание не может быть пустым! >:(")
            .await?;
        return Ok(());
    }

    ctx.sessions.set(user.id, SessionState::Empty);

    let result = ctx.internal.set_bio(user.id, Some(text)).await;
    if let Err(error) = result {
        ctx.bot
            .send_message(message.chat.id, "Не удалось изменить описание.")
            .reply_markup(InlineKeyboardMarkup::new([[menu_button()]]))
            .await?;
        Err(error)
    } else {
        ctx.bot
            .send_message(message.chat.id, "Описание профиля обновлено.")
            .reply_markup(InlineKeyboardMarkup::new([[menu_button()]]))
            .await?;
        Ok(())
    }
}

async fn send_profile(
    bot: &Bot,
    users: &Internal,
    chat_id: ChatId,
    user_id: UserId,
    is_me: bool,
    menu_button: bool,
) -> anyhow::Result<()> {
    let info = match users.get_user_info(user_id).await {
        Ok(info) => info,
        Err(err) if err.is::<UserNotFound>() && is_me => {
            bot.send_message(chat_id, "Вы не зарегистрированы!")
                .reply_markup(InlineKeyboardMarkup::new([
                    menu_button.then(|| InlineKeyboardButton::callback("В меню", MENU_CALLBACK))
                ]))
                .await?;

            return Ok(());
        }
        Err(err) => return Err(err),
    };

    let mut text = if let Some(username) = info.username.as_deref() {
        format!("> Username: {username}\n")
    } else {
        format!("> First name: {}\n", info.first_name)
    };

    if let Some(bio) = info.bio.as_ref() {
        writeln!(text, "> Bio: {bio}")?;
    }

    writeln!(
        text,
        "> Reputation: {} ⚡\n> Respect: {}",
        info.reputation, info.respect
    )?;

    for role in info.roles {
        writeln!(text, "> {role}")?;
    }

    bot.send_message(chat_id, text)
        .reply_markup(InlineKeyboardMarkup::new([iter::chain(
            is_me.then(|| {
                InlineKeyboardButton::callback(
                    if info.bio.is_some() {
                        "Изменить bio"
                    } else {
                        "Добавить bio"
                    },
                    BIO_CALLBACK,
                )
            }),
            menu_button.then(|| InlineKeyboardButton::callback("В меню", MENU_CALLBACK)),
        )]))
        .await?;
    Ok(())
}

pub async fn on_info_command(
    ctx: &BotContext,
    info: &CommandInfo,
    (mention,): (Mention,),
) -> anyhow::Result<()> {
    let user_id = get_exactly_one_user(&ctx.bot, &ctx.internal, info.chat.id, &mention).await?;
    send_profile(&ctx.bot, &ctx.internal, info.chat.id, user_id, false, false).await?;
    Ok(())
}

pub async fn on_me_command(ctx: &BotContext, info: &CommandInfo, _args: ()) -> anyhow::Result<()> {
    send_profile(
        &ctx.bot,
        &ctx.internal,
        info.chat.id,
        info.from.id,
        true,
        false,
    )
    .await
}

pub async fn on_me_callback(ctx: &BotContext, info: &CallbackInfo, _: ()) -> anyhow::Result<()> {
    let chat_id = info.message.chat().id;
    send_profile(&ctx.bot, &ctx.internal, chat_id, info.from.id, true, true).await?;
    Ok(())
}

pub async fn on_profile_callback(
    ctx: &BotContext,
    info: &CallbackInfo,
    (user_id,): (u64,),
) -> anyhow::Result<()> {
    let chat_id = info.message.chat().id;
    let user_id = UserId(user_id);

    send_profile(&ctx.bot, &ctx.internal, chat_id, user_id, false, false).await?;
    Ok(())
}

pub async fn on_add_admin_command(
    ctx: &BotContext,
    info: &CommandInfo,
    (mention,): (Mention,),
) -> anyhow::Result<()> {
    let id = get_exactly_one_user(&ctx.bot, &ctx.internal, info.chat.id, &mention).await?;

    let changed = ctx.internal.give_role(id, Role::Admin).await?;
    let msg = if changed {
        "Пользователь назначен админом."
    } else {
        "Пользователь уже является админом."
    };

    ctx.bot.send_message(info.chat.id, msg).await?;

    Ok(())
}

pub async fn on_del_admin(
    ctx: &BotContext,
    info: &CommandInfo,
    (mention,): (Mention,),
) -> anyhow::Result<()> {
    let id = get_exactly_one_user(&ctx.bot, &ctx.internal, info.chat.id, &mention).await?;

    let changed = ctx.internal.take_role(id, Role::Admin).await?;
    let msg = if changed {
        "Пользователь более не является админом."
    } else {
        "Пользователь не админ."
    };

    ctx.bot.send_message(info.chat.id, msg).await?;

    Ok(())
}

pub async fn on_change_rep(
    ctx: &BotContext,
    info: &CommandInfo,
    (mention, rep): (Mention, i32),
) -> anyhow::Result<()> {
    let target_id = get_exactly_one_user(&ctx.bot, &ctx.internal, info.chat.id, &mention).await?;
    let new_rep = ctx.internal.add_reputation(target_id, rep).await?;

    ctx.bot
        .send_message(info.chat.id, format!("Обновленная репутация: {new_rep}"))
        .await?;

    Ok(())
}

async fn top(
    bot: &Bot,
    users: &Internal,
    config: &Config,
    chat_id: ChatId,
    page: u32,
) -> anyhow::Result<()> {
    const PAGE_SIZE: u32 = 20;
    let top_data = users.get_top(page * PAGE_SIZE, PAGE_SIZE).await?;
    let users_count = users.users_count().await?;
    let pages_count = users_count.div_ceil(PAGE_SIZE);

    let mut text = format!(
        "<b>Таблица репутации OknoMembers:</b> ({users_count} пользователей, страница {}/{pages_count})\n",
        page + 1
    );
    for (i, (_, rep, names)) in top_data.into_iter().enumerate() {
        match (i, page) {
            (0, 0) => writeln!(
                &mut text,
                "&gt; <tg-emoji emoji-id=\"5388614717164005740\">🪷</tg-emoji> <b>{names}</b> - {rep} rep."
            )?,
            (1, 0) => writeln!(
                &mut text,
                "&gt; <tg-emoji emoji-id=\"5388967879439852799\">🌸</tg-emoji> <b>{names}</b> - {rep} rep."
            )?,
            (2, 0) => writeln!(
                &mut text,
                "&gt; <tg-emoji emoji-id=\"5388956849963837711\">🌸</tg-emoji> <b>{names}</b> - {rep} rep."
            )?,
            _ => writeln!(&mut text, "&gt; <b>{names}</b> - {rep} rep.")?,
        }
    }

    let markup = InlineKeyboardMarkup::new(
        [
            (page > 0).then(|| {
                [InlineKeyboardButton::callback(
                    "< Предыдущая страница",
                    fmt_callback![TOP_CALLBACK_PREFIX, page - 1],
                )]
            }),
            (page + 1 < pages_count).then(|| {
                [InlineKeyboardButton::callback(
                    "Следующая страница >",
                    fmt_callback![TOP_CALLBACK_PREFIX, page + 1],
                )]
            }),
            Some([menu_button()]),
        ]
        .into_iter()
        .flatten(),
    );

    bot.send_photo(chat_id, InputFile::url(config.banners.top.clone()))
        .caption(text)
        .parse_mode(ParseMode::Html)
        .reply_markup(markup)
        .await?;

    Ok(())
}

pub async fn on_top_command(ctx: &BotContext, info: &CommandInfo, _args: ()) -> anyhow::Result<()> {
    top(&ctx.bot, &ctx.internal, &ctx.config, info.chat.id, 0).await
}

pub async fn on_top_callback(
    ctx: &BotContext,
    info: &CallbackInfo,
    (page,): (u32,),
) -> anyhow::Result<()> {
    let chat = info.message.chat();
    top(&ctx.bot, &ctx.internal, &ctx.config, chat.id, page).await?;
    Ok(())
}

async fn change_banned_state_command(
    ctx: &BotContext,
    info: &CommandInfo,
    mention: Mention,
    banned: bool,
) -> anyhow::Result<()> {
    let target = get_exactly_one_user(&ctx.bot, &ctx.internal, info.chat.id, &mention).await?;

    let changed = ctx.internal.set_user_banned(target, banned).await?;
    let response = if banned {
        if changed {
            "Пользователь забанен."
        } else {
            "Пользователь уже был забанен."
        }
    } else {
        if changed {
            "Пользователь более не забанен."
        } else {
            "Пользователь не был забанен."
        }
    };

    ctx.bot.send_message(info.chat.id, response).await?;
    Ok(())
}

pub async fn on_ban_command(
    ctx: &BotContext,
    info: &CommandInfo,
    (mention,): (Mention,),
) -> anyhow::Result<()> {
    change_banned_state_command(ctx, info, mention, true).await
}

pub async fn on_unban_command(
    ctx: &BotContext,
    info: &CommandInfo,
    (mention,): (Mention,),
) -> anyhow::Result<()> {
    change_banned_state_command(ctx, info, mention, false).await
}

#[derive(Eq, PartialEq)]
pub enum RegistrationPath {
    Command,
    Menu,
    OknoUnit,
}

async fn on_reg(
    ctx: &BotContext,
    from: &User,
    chat: &Chat,
    path: RegistrationPath,
) -> anyhow::Result<()> {
    match ctx
        .internal
        .register_user(from.id, from.username.as_deref(), from.first_name.as_ref())
        .await
    {
        Err(err) if err.is::<UserAlreadyExist>() => {
            ctx.bot
                .send_message(chat.id, "Вы уже были зарегистрированы.")
                .await?;
        }
        Err(err) => return Err(err),
        Ok(_) => {
            use RegistrationPath::*;
            let msg = if path == OknoUnit {
                "Вы были зарегистрированы, теперь вы можете стать OknoUnit! Также рекомендуем добавить описание профиля."
            } else {
                "Вы были зарегистрированы! Рекомендуем добавить описание профиля."
            };

            let mut keyboard = InlineKeyboardMarkup::new([(path == OknoUnit)
                .then(|| InlineKeyboardButton::callback("Стать OknoUnit", UNIT_JOIN_CALLBACK))]);

            keyboard = keyboard.append_row(
                [
                    Some(InlineKeyboardButton::callback("Добавить bio", BIO_CALLBACK)),
                    (path != Command).then(menu_button),
                ]
                .into_iter()
                .flatten(),
            );

            ctx.bot
                .send_message(chat.id, msg)
                .reply_markup(keyboard)
                .await?;
        }
    }

    Ok(())
}

pub async fn on_reg_command(ctx: &BotContext, info: &CommandInfo, _: ()) -> anyhow::Result<()> {
    on_reg(ctx, &info.from, &info.chat, RegistrationPath::Command).await
}

pub async fn on_reg_callback(ctx: &BotContext, info: &CallbackInfo, _: ()) -> anyhow::Result<()> {
    on_reg(ctx, &info.from, info.message.chat(), RegistrationPath::Menu).await
}

pub async fn on_unit_reg_callback(
    ctx: &BotContext,
    info: &CallbackInfo,
    _: (),
) -> anyhow::Result<()> {
    on_reg(
        ctx,
        &info.from,
        info.message.chat(),
        RegistrationPath::OknoUnit,
    )
    .await
}

pub async fn on_forget_command(ctx: &BotContext, info: &CommandInfo, _: ()) -> anyhow::Result<()> {
    match ctx.internal.remove_user(info.from.id).await {
        Err(err) if err.is::<UserNotFound>() =>
            ctx.bot.send_message(info.chat.id, "Вы и не были зарегистрированы. К чему же такая паника?").await?,
        Err(err) => return Err(err),
        Ok(_) =>
            ctx.bot.send_message(info.chat.id, "Ваш профиль был удален. Более у вас нет НИЧЕГО: НИ РОЛЕЙ, НИ РЕПУТАЦИИ, НИ ФИДБЕКА! ВЫ НИКТО!").await?
    };

    Ok(())
}

pub async fn on_add_moderator_command(
    ctx: &BotContext,
    info: &CommandInfo,
    (mention,): (Mention,),
) -> anyhow::Result<()> {
    let id = get_exactly_one_user(&ctx.bot, &ctx.internal, info.chat.id, &mention).await?;

    let changed = ctx.internal.give_role(id, Role::SubmitModerator).await?;
    let msg = if changed {
        "Пользователь назначен модератором сабмитов."
    } else {
        "Пользователь уже является модератором сабмитов."
    };

    ctx.bot.send_message(info.chat.id, msg).await?;

    Ok(())
}

pub async fn on_del_moderator_command(
    ctx: &BotContext,
    info: &CommandInfo,
    (mention,): (Mention,),
) -> anyhow::Result<()> {
    let id = get_exactly_one_user(&ctx.bot, &ctx.internal, info.chat.id, &mention).await?;

    let changed = ctx.internal.take_role(id, Role::SubmitModerator).await?;
    let msg = if changed {
        "Пользователь более не является модератором сабмитов."
    } else {
        "Пользователь не модератор."
    };

    ctx.bot.send_message(info.chat.id, msg).await?;

    Ok(())
}

pub async fn on_notify_command(ctx: &BotContext, info: &CommandInfo, _: ()) -> anyhow::Result<()> {
    let args = get_args(&info.text).trim_end();

    if args.is_empty() {
        ctx.bot
            .send_message(info.chat.id, "Заголовок не может быть пустым")
            .await?;
        return Ok(());
    }

    ctx.sessions.set(
        info.from.id,
        SessionState::WaitNotificationBody {
            title: args.to_string(),
        },
    );
    ctx.bot
        .send_message(info.chat.id, "Отправьте содержимое уведомления")
        .await?;

    Ok(())
}

pub async fn on_notify_body(
    ctx: &BotContext,
    message: &Message,
    (user, title): (&User, String),
) -> anyhow::Result<()> {
    let body = message.text().map(String::from).unwrap_or_default();
    ctx.sessions.set(
        user.id,
        SessionState::WaitNotificationTargets { title, body },
    );
    ctx.bot
        .send_message(
            message.chat.id,
            "Теперь отправьте список пользователей, разделяйте через пробел.",
        )
        .await?;
    Ok(())
}

pub async fn on_notify_targets(
    ctx: &BotContext,
    message: &Message,
    (user, title, body): (&User, String, String),
) -> anyhow::Result<()> {
    let mentions = message.text().map(String::from).unwrap_or_default();
    let mentions = mentions.split(" ");
    let mut users = vec![];

    for mention in mentions {
        let Ok(mention) = Mention::from_str(mention) else {
            ctx.bot
                .send_message(
                    message.chat.id,
                    format!("Некоректное упоминание: {mention}"),
                )
                .reply_markup(InlineKeyboardMarkup::new([[
                    InlineKeyboardButton::callback(CANCEL_CALLBACK, "Отмена"),
                ]]))
                .await?;
            return Ok(());
        };

        let user_id =
            get_exactly_one_user(&ctx.bot, &ctx.internal, message.chat.id, &mention).await?;
        users.push(user_id);
    }

    ctx.sessions.set(user.id, SessionState::Empty);

    for user_id in users {
        ctx.internal
            .send_notification(user_id, &title, &body)
            .await?;
    }

    ctx.bot
        .send_message(message.chat.id, "Уведомление было отправлено!")
        .await?;
    Ok(())
}

macro_rules! link_command_handler {
    ($name:ident => $link:ident) => {
        pub async fn $name(ctx: &BotContext, info: &CommandInfo, _: ()) -> anyhow::Result<()> {
            let user_id =
                if let Some(user) = info.reply_to_message.as_ref().and_then(|m| m.from.as_ref()) {
                    user.id
                } else {
                    let args = get_args(&info.text).trim_end();
                    if let Ok(mention) = Mention::from_str(args) {
                        utils::get_exactly_one_user(&ctx.bot, &ctx.internal, info.chat.id, &mention)
                            .await?
                    } else {
                        ctx.bot
                            .send_message(info.chat.id, "Некорректное использование команды.")
                            .await?;
                        return Ok(());
                    }
                };

            let res = ctx.internal.get_user_info(user_id).await;
            let link = match res {
                Err(err) if err.is::<UserNotFound>() => {
                    ctx.bot
                        .send_message(info.chat.id, "У пользователя нет профиля.")
                        .await?;
                    return Ok(());
                }
                Ok(UserInfo {
                    $link: Some(link), ..
                }) => link,
                Ok(..) => {
                    ctx.bot
                        .send_message(info.chat.id, "У пользователя не указана эта ссылка.")
                        .await?;
                    return Ok(());
                }
                Err(err) => return Err(err),
            };

            ctx.bot.send_message(info.chat.id, link).await?;
            Ok(())
        }
    };
}

link_command_handler!(on_itch_command => itch);
link_command_handler!(on_youtube_command => youtube);
link_command_handler!(on_telegram_command => tg_channel);
link_command_handler!(on_soundcloud_command => soundcloud);
link_command_handler!(on_bandcamp_command => bandcamp);
link_command_handler!(on_github_command => github);
link_command_handler!(on_boosty_command => boosty);

async fn respect_command_base<'a, F>(
    ctx: &'a BotContext,
    info: &CommandInfo,
    action: fn(&'a Internal, UserId, UserId) -> F,
) -> AResult<()>
where
    F: Future<Output = AResult<RespectResult>> + Send + Sync + 'a,
{
    let user_id = if let Some(user) = info.reply_to_message.as_ref().and_then(|m| m.from.as_ref()) {
        user.id
    } else {
        let args = get_args(&info.text).trim_end();
        if let Ok(mention) = Mention::from_str(args) {
            get_exactly_one_user(&ctx.bot, &ctx.internal, info.chat.id, &mention).await?
        } else {
            ctx.bot
                .send_message(info.chat.id, "Некорректное использование команды.")
                .await?;
            return Ok(());
        }
    };

    if user_id == info.from.id {
        ctx.bot
            .set_message_reaction(info.chat.id, info.message_id)
            .reaction([ReactionType::Emoji {
                emoji: "💔".to_string(),
            }])
            .await?;
        return Ok(());
    }

    let result = action(&ctx.internal, info.from.id, user_id).await?;

    let emoji = match result {
        RespectResult::LimitReached => "😭",
        RespectResult::Ok => "👌",
        RespectResult::SubjectNotFound => {
            ctx.bot
                .send_message(
                    info.chat.id,
                    "Пользователь не имеет профиля, так что ему нельзя выразить респект.",
                )
                .await?;
            return Ok(());
        }
        RespectResult::TargetNotFound => {
            ctx.bot
                .send_message(
                    info.chat.id,
                    "Чтобы выразить респект, нужно создать профиль.",
                )
                .await?;
            return Ok(());
        }
    };

    ctx.bot
        .set_message_reaction(info.chat.id, info.message_id)
        .reaction([ReactionType::Emoji {
            emoji: emoji.to_string(),
        }])
        .await?;

    Ok(())
}

pub async fn on_respect_command(ctx: &BotContext, info: &CommandInfo, _: ()) -> anyhow::Result<()> {
    respect_command_base(ctx, info, Internal::respect_user).await
}

pub async fn on_disrespect_command(
    ctx: &BotContext,
    info: &CommandInfo,
    _: (),
) -> anyhow::Result<()> {
    respect_command_base(ctx, info, Internal::disrespect_user).await
}
