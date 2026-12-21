use crate::{
    bot::{
        index::{ItchApi, Limiter},
        router::{CallbackInfo, CommandInfo},
        scheme::{
            HELP_CALLBACK, INDEX_HELP_CALLBACK, ME_CALLBACK, REG_CALLBACK, SUPPORT_CALLBACK,
            TOP_CALLBACK, UNIT_INFO_CALLBACK, scheme,
        },
        session::{SessionState, Sessions},
        utils::menu_button,
    },
    config::Config,
    db::Database,
    model::internal::Internal,
};
use log::{error, info};
use std::sync::Arc;
use teloxide::{
    RequestError,
    prelude::*,
    types::{
        BotCommand, Chat, InlineKeyboardButton, InlineKeyboardMarkup, InputFile, Me, ParseMode,
    },
};

mod args;
mod auth;
mod events;
pub mod index;
mod oknounit;
pub mod profile;
mod router;
pub mod scheme;
pub mod session;
mod submissions;
pub mod support;
pub mod utils;

pub struct BotContext {
    pub bot: Bot,
    pub itch: ItchApi,
    pub config: Arc<Config>,
    pub db: Arc<Database>,
    pub me: Me,
    pub sessions: Sessions,
    pub limiter: Arc<Limiter>,
    pub internal: Internal,
}

pub async fn start_bot(
    config: Arc<Config>,
    db: Arc<Database>,
    inernal: Internal,
) -> anyhow::Result<()> {
    info!("starting bot...");

    let bot = Bot::new(config.token.clone());

    tokio::spawn({
        let bot = bot.clone();
        async move {
            if let Err(err) = set_commands(&bot).await {
                error!("{}", err);
            }
        }
    });

    let itch = ItchApi::new(&config.itch_token)?;
    tokio::spawn({
        let bot = bot.clone();
        let db = db.clone();
        let itch = itch.clone();
        index::check_games_index_worker(bot, itch, db)
    });

    let limiter = Arc::new(Limiter::default());

    tokio::spawn(limiter.clone().worker());

    let me = bot.get_me().await?;

    let ctx = Arc::new(BotContext {
        bot,
        itch,
        config,
        db,
        me,
        sessions: Sessions::default(),
        limiter,
        internal: inernal,
    });

    tokio::spawn(events::events_worker(ctx.clone()));

    let router = Arc::new(scheme());
    router.handle_updates(ctx).await;

    Ok(())
}

pub async fn invalid_usage_message(bot: &Bot, chat_id: ChatId) -> Result<(), RequestError> {
    bot.send_message(
        chat_id,
        "Неправильное использование команды. Ознакомьтесь со справкой.",
    )
    .reply_markup(InlineKeyboardMarkup::new([[
        InlineKeyboardButton::callback("Справка", HELP_CALLBACK),
    ]]))
    .await?;
    Ok(())
}

pub async fn on_cancel_callback(
    ctx: &BotContext,
    info: &CallbackInfo,
    _args: (),
) -> anyhow::Result<()> {
    ctx.sessions.set(info.from.id, SessionState::Empty);
    ctx.bot
        .send_message(info.message.chat().id, "Отменено.")
        .reply_markup(InlineKeyboardMarkup::new([[menu_button()]]))
        .await?;

    Ok(())
}

pub async fn send_help_message(
    bot: &Bot,
    chat_id: ChatId,
    users: &Internal,
    user_id: UserId,
) -> anyhow::Result<()> {
    let is_superadmin = users.is_super_admin(user_id).await?;
    let is_admin = is_superadmin || users.has_admin_privileges(user_id).await?;

    let mut text = "\
        <b>Общая информация:</b>\n\
        Для регистрации нужно прописать /start в личных сообщениях.\n\
        Пользователь указывается как @username или id пользователя.\n\
        \n\
        <b>Команды:</b>\n\
        /help - эта справка.\n\
        /menu - главное меню.\n\
        /support - отправть сообщение в тех. поддержку, работает только в ЛС.\n\
        /me - показать свой профиль.\n\
        /info <code>&lt;пользователь&gt;</code> - запросить профиль пользователя.\n\
        /bio - установить описание профиля.\n\
        /top - топ пользователей по репутации.\n\
        /unit - информация о OKNO Unit.\n\
        /feedback <code>&lt;drop id&gt;</code> - оставить фидбек по id дропа.\n\
        /index <code>&lt;ссылка на игру с itch.io&gt;</code> - подписатся на индесирование игры с itch.io.\n\
        /auth - получить токен для входа.\n\
        /deact - деактивировать токен.\n\
        /reg - регистрация.\n\
        /forget - удаления профиля.\n\
        /random - рандомный сабмит.\n\
        /itch - itch пользователя.\n\
        /youtube - youtube пользователя.\n\
        /telegram - telegram канал пользователя.\n\
        /soundcloud - soundcloud пользователя.\n\
        /bandcamp - bandcamp пользователя.\n\
        /github - github пользователя.\n\
        /boosty - boosty пользователя.\n\
    "
    .to_owned();

    if is_admin {
        text.push_str("\n\
            <b>Команды админов:</b>\n\
            /rep <code>&lt;пользователь&gt;</code> <code>&lt;значение&gt;</code> - изменить репутацию пользователя на указанное значение.\n\
        ");
    }

    if is_superadmin {
        text.push_str(
            "\n\
            <b>Команды СУПЕРадминов:</b>\n\
            /add_admin <code>&lt;пользователь&gt;</code> - добавить админа.\n\
            /del_admin <code>&lt;пользователь&gt;</code> - убрать админа.\n\
            /add_mod <code>&lt;пользователь&gt;</code> - добавить модератора сабмитов.\n\
            /del_mod <code>&lt;пользователь&gt;</code> - убрать модератора сабмитов.\n\
            /drop <code>&lt;ссылка&gt;</code> <code>&lt;описание(опционально)&gt;</code> - создать новый дроп.\n\
            /ban <code>&lt;пользователь&gt;</code> - забанить пользователя.\n\
            /unban <code>&lt;пользователь&gt;</code> - разбанить пользователя.\n\
            /notify <code>&lt;заголовок&gt;</code> - начать рассылку уведомления.
        ",
        );
    }

    bot.send_message(chat_id, text)
        .parse_mode(ParseMode::Html)
        .await?;
    Ok(())
}

pub async fn on_help_callback(
    ctx: &BotContext,
    info: &CallbackInfo,
    _args: (),
) -> anyhow::Result<()> {
    let chat_id = info.message.chat().id;
    send_help_message(&ctx.bot, chat_id, &ctx.internal, info.from.id).await?;
    Ok(())
}

pub async fn on_help_command(ctx: &BotContext, info: &CommandInfo, _: ()) -> anyhow::Result<()> {
    send_help_message(&ctx.bot, info.chat.id, &ctx.internal, info.from.id).await?;
    Ok(())
}

pub async fn set_commands(bot: &Bot) -> anyhow::Result<()> {
    bot.set_my_commands([
        BotCommand::new("menu", "главное меню"),
        BotCommand::new("help", "полная справка"),
        BotCommand::new("support", "отправить сообщение в тех поддержку"),
        BotCommand::new("me", "показать свой профиль"),
        BotCommand::new("bio", "установить описание профиля"),
        BotCommand::new("top", "топ пользователей по репутации"),
        BotCommand::new("unit", "информация о OknoUnit"),
        BotCommand::new("index", "проверить индексацию игры"),
        BotCommand::new("auth", "получить токен входа"),
        BotCommand::new("reg", "регистрация"),
        BotCommand::new("forget", "удалить профиль"),
        BotCommand::new("random", "рандомный сабмит"),
        BotCommand::new("itch", "itch пользователя"),
        BotCommand::new("youtube", "youtube пользователя"),
        BotCommand::new("telegram", "telegram канал пользователя"),
        BotCommand::new("soundcloud", "soundcloud пользователя"),
        BotCommand::new("bandcamp", "bandcamp пользователя"),
        BotCommand::new("github", "github пользователя"),
        BotCommand::new("boosty", "boosty пользователя"),
    ])
    .await?;

    Ok(())
}

pub async fn main_menu(
    bot: &Bot,
    config: &Config,
    chat: &Chat,
    users: &Internal,
    user_id: UserId,
) -> anyhow::Result<()> {
    let text = "\
        <b>OknoServant</b> - это ваш <b>помощник</b> в нашем <b>комьюнити</b>. Система <b>репутации</b>, <b>OknoUnit</b> и <b>тех.поддержка</b> - все в одном месте.\n\
        \n\
        <i>С чем я могу вам помочь?</i>";

    let button = if users.user_exist(user_id).await? {
        InlineKeyboardButton::callback("Мой профиль", ME_CALLBACK)
    } else {
        InlineKeyboardButton::callback("Регистрация", REG_CALLBACK)
    };

    bot.send_photo(chat.id, InputFile::url(config.banners.main.clone()))
        .caption(text)
        .reply_markup(InlineKeyboardMarkup::new([
            vec![InlineKeyboardButton::callback(
                "Топ OknoMembers",
                TOP_CALLBACK,
            )],
            vec![
                InlineKeyboardButton::callback("OknoUnit", UNIT_INFO_CALLBACK),
                InlineKeyboardButton::callback("Тех. поддержка", SUPPORT_CALLBACK),
            ],
            vec![
                InlineKeyboardButton::url("t.me/oknogmdv", "https://t.me/oknogmdv".parse()?),
                InlineKeyboardButton::url("oknoweb.ru", "https://oknoweb.ru".parse()?),
            ],
            vec![InlineKeyboardButton::callback(
                "Index Check",
                INDEX_HELP_CALLBACK,
            )],
            vec![button],
        ]))
        .parse_mode(ParseMode::Html)
        .await?;

    Ok(())
}

pub async fn on_main_menu_command(
    ctx: &BotContext,
    info: &CommandInfo,
    _: (),
) -> anyhow::Result<()> {
    main_menu(
        &ctx.bot,
        &ctx.config,
        &info.chat,
        &ctx.internal,
        info.from.id,
    )
    .await
}

pub async fn on_main_menu_callback(
    ctx: &BotContext,
    info: &CallbackInfo,
    _: (),
) -> anyhow::Result<()> {
    main_menu(
        &ctx.bot,
        &ctx.config,
        info.message.chat(),
        &ctx.internal,
        info.from.id,
    )
    .await?;
    Ok(())
}
