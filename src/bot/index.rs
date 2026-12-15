use crate::{
    bot::{
        BotContext,
        router::{CallbackInfo, CommandInfo},
        scheme::INDEX_CALLBACK,
        session::{SessionState, Sessions},
        utils::{cancel_button, menu_button},
    },
    db::Database,
};
use anyhow::{Result, anyhow};
use log::{error, info, warn};
use reqwest::{
    Client, IntoUrl, StatusCode,
    header::{AUTHORIZATION, HeaderMap},
};
use scraper::{Html, Selector};
use serde::{Deserialize, de::DeserializeOwned};
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use teloxide::{
    Bot,
    payloads::{SendMessageSetters, SendPhotoSetters},
    requests::Requester,
    types::{
        ChatId, InlineKeyboardButton, InlineKeyboardMarkup, InputFile, Message, ParseMode,
        ReplyMarkup, User, UserId,
    },
};
use tokio::time::sleep;
use url::Url;

#[derive(Clone)]
pub struct ItchApi(Client);

impl ItchApi {
    pub fn new(token: impl AsRef<str>) -> Result<Self> {
        let header = format!("Bearer {}", token.as_ref()).parse()?;
        let mut headers = HeaderMap::new();
        headers.append(AUTHORIZATION, header);

        let client = Client::builder().default_headers(headers).build()?;

        Ok(Self(client))
    }

    async fn get_data<D: DeserializeOwned>(&self, url: impl IntoUrl) -> Result<D> {
        let data = self
            .0
            .get(url)
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;

        Ok(data)
    }

    async fn check_game_index(&self, id: i32, title: &str) -> Result<bool> {
        let url = Url::parse_with_params("https://itch.io/search", &[("q", title)])?;
        let response = self.0.get(url).send().await?;
        let document = Html::parse_document(&response.text().await?);
        let id_str = id.to_string();

        let selector = Selector::parse(".game_cell").unwrap();
        for element in document.select(&selector) {
            if element.attr("data-game_id") == Some(id_str.as_str()) {
                info!("title: {title} Id: {id_str} found");
                return Ok(true);
            }
        }

        info!("title: {title} Id: {id_str} not found.");
        Ok(false)
    }

    async fn get_game_data_by_url(&self, url: Url) -> Result<GameDataByUrl> {
        let url = data_url_from_game_url(url)?;

        let data = self.get_data(url).await?;
        Ok(data)
    }

    async fn get_game_data_by_id(&self, game_id: i32) -> Result<GameDataById> {
        #[derive(Deserialize)]
        struct GameDataResponse {
            game: GameDataById,
        }

        let data: GameDataResponse = self
            .get_data(format!("https://api.itch.io/games/{game_id}"))
            .await?;
        Ok(data.game)
    }
}

fn data_url_from_game_url(mut game_url: Url) -> Result<Url> {
    game_url
        .path_segments_mut()
        .map_err(|_| anyhow!("url crate sucks"))?
        .push("data.json");

    Ok(game_url)
}

#[derive(Deserialize)]
struct GameDataByUrl {
    id: i32,
    title: String,
}

#[derive(Deserialize)]
struct GameDataById {
    title: String,
    url: Url,
}

async fn index(
    ctx: &BotContext,
    chat_id: ChatId,
    user_id: UserId,
    url: &str,
    add_buttons: bool,
) -> Result<bool> {
    if !ctx.limiter.check(user_id) {
        ctx.bot
            .send_message(chat_id, "Между запросами должно пройти 10 секунд.")
            .reply_markup(InlineKeyboardMarkup::new(
                add_buttons.then(|| [menu_button()]),
            ))
            .await?;
        return Ok(true);
    }

    if let Ok(url) = Url::parse(url)
        && let Some(domain) = url.domain()
        && domain.ends_with("itch.io")
    {
        ctx.limiter.write_use(user_id);
        let data = match ctx.itch.get_game_data_by_url(url).await {
            Ok(data) => data,
            Err(err) => {
                error!("error get game data: {err:?}");

                let msg = match err
                    .downcast_ref::<reqwest::Error>()
                    .and_then(|err| err.status())
                {
                    Some(StatusCode::NOT_FOUND) => "Игра не найдена.",
                    Some(StatusCode::TOO_MANY_REQUESTS) => {
                        "Слишком много запросов, попробуйте позже"
                    }
                    _ => "Не удалось получить информацию о игре с серверов itch.io",
                };

                ctx.bot
                    .send_message(chat_id, msg)
                    .reply_markup(InlineKeyboardMarkup::new(
                        add_buttons.then(|| [menu_button()]),
                    ))
                    .await?;

                return Ok(true);
            }
        };

        let is_indexed = ctx
            .itch
            .check_game_index(data.id, data.title.as_str())
            .await?;
        let msg = if is_indexed {
            "Игра уже проиндексирована!"
        } else {
            let changed = ctx.db.add_index_sub(user_id, data.id).await?;
            if changed {
                "Когда игра будет проиндексирована вы получите уведомление."
            } else {
                "Вы уже подписаны на индексацию этой игры."
            }
        };

        let mut send = ctx.bot.send_message(chat_id, msg);
        if add_buttons {
            send.reply_markup = Some(ReplyMarkup::inline_kb([[menu_button()]]))
        }
        send.await?;

        Ok(true)
    } else {
        let mut send = ctx.bot.send_message(
            chat_id,
            "Вы должны указать ссылку на игру с itch.io, начинающаяся с https://",
        );

        if add_buttons {
            send.reply_markup = Some(ReplyMarkup::inline_kb([[cancel_button()]]))
        }

        send.await?;
        Ok(false)
    }
}

pub async fn on_index_url_message(
    ctx: &BotContext,
    message: &Message,
    (user,): (&User,),
) -> Result<()> {
    let finished = index(
        ctx,
        message.chat.id,
        user.id,
        message.text().unwrap_or(""),
        true,
    )
    .await?;

    if finished {
        ctx.sessions.set(user.id, SessionState::Empty);
    }

    Ok(())
}

async fn start_index_dialogue(
    bot: &Bot,
    limiter: &Limiter,
    sessions: &Sessions,
    chat_id: ChatId,
    user_id: UserId,
) -> Result<()> {
    if !limiter.check(user_id) {
        bot.send_message(chat_id, "Между запросами должно пройти 2 минуты.")
            .reply_markup(InlineKeyboardMarkup::new([[menu_button()]]))
            .await?;
        return Ok(());
    }

    sessions.set(user_id, SessionState::WaitIndexUrl);
    bot.send_message(chat_id, "Введите ссылку на игру с itch.io")
        .reply_markup(InlineKeyboardMarkup::new([[cancel_button()]]))
        .await?;
    Ok(())
}

pub async fn on_index_command(
    ctx: &BotContext,
    info: &CommandInfo,
    (url,): (String,),
) -> Result<()> {
    if url.is_empty() {
        start_index_dialogue(
            &ctx.bot,
            &ctx.limiter,
            &ctx.sessions,
            info.chat.id,
            info.from.id,
        )
        .await?;
    } else {
        index(ctx, info.chat.id, info.from.id, url.as_str(), false).await?;
    }

    Ok(())
}

pub async fn on_index_callback(ctx: &BotContext, info: &CallbackInfo, (): ()) -> Result<()> {
    start_index_dialogue(
        &ctx.bot,
        &ctx.limiter,
        &ctx.sessions,
        info.message.chat().id,
        info.from.id,
    )
    .await?;
    Ok(())
}

pub async fn on_index_help_callback(ctx: &BotContext, info: &CallbackInfo, (): ()) -> Result<()> {
    ctx.bot.send_photo(info.message.chat().id, InputFile::url(ctx.config.banners.index.clone()))
        .caption("<b>OknoIndexCheck</b> — удобный <b>инструмент</b>, чтобы разобраться в индексации ваших игр на itch io.

Отправляйте itch.io <b>ссылку</b>, чтобы проверить <b>проиндексирована</b> ли ваша игра. Если <b>нет</b>, то бот уведомит вас позже, когда индексация игры произойдет

<i>Подробнее об индексации</i> &gt; <a href=\"https://t.me/oknogmdv/2706\">пост</a>")
        .parse_mode(ParseMode::Html)
        .reply_markup(InlineKeyboardMarkup::new([
            [InlineKeyboardButton::callback("Проверить", INDEX_CALLBACK)],
            [menu_button()]
        ]))
        .await?;
    Ok(())
}

async fn check_games(bot: &Bot, db: &Database, itch: &ItchApi) -> Result<()> {
    let full_game_check = async |game_id: i32| -> Result<(GameDataById, bool)> {
        let data = itch.get_game_data_by_id(game_id).await?;
        itch.check_game_index(game_id, data.title.as_str())
            .await
            .map(|is_indexed| (data, is_indexed))
    };

    let notify_user = async |user_id, url: &Url, title: &str| -> Result<()> {
        let msg = format!("Игра <b>{title}</b> была проиндексирована: {}", url);
        bot.send_message(user_id, msg)
            .parse_mode(ParseMode::Html)
            .await?;
        Ok(())
    };

    info!("start games index check");

    let subs = db.get_all_index_subs().await?;
    let mut indexed_games: BTreeMap<_, (Url, String)> = BTreeMap::new();

    for (user_id, game_id) in subs {
        if let Some((url, title)) = indexed_games.get(&game_id) {
            notify_user(user_id, url, title.as_str()).await?;
        } else {
            loop {
                match full_game_check(game_id).await {
                    Ok((data, is_indexed)) => {
                        if is_indexed {
                            info!("game indexed: {game_id}");
                            notify_user(user_id, &data.url, data.title.as_str()).await?;
                            indexed_games.insert(game_id, (data.url, data.title));
                            db.remove_index_subs(game_id).await?;
                        }
                        break;
                    }
                    Err(err)
                        if let Some(err) = err.downcast_ref::<reqwest::Error>()
                            && err.status() == Some(StatusCode::TOO_MANY_REQUESTS) =>
                    {
                        warn!("too many requests while checking games, sleep");
                        sleep(Duration::from_mins(1)).await;
                    }
                    Err(err) => {
                        error!("failed to check game {game_id}: {err}");
                        break;
                    }
                }
            }
        }
    }

    Ok(())
}

pub async fn check_games_index_worker(bot: Bot, itch: ItchApi, db: Arc<Database>) {
    loop {
        if let Err(err) = check_games(&bot, &db, &itch).await {
            error!("error check games index: {err}");
        }
        sleep(Duration::from_hours(1)).await;
    }
}

const TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Default)]
pub struct Limiter {
    data: Mutex<BTreeMap<UserId, Instant>>,
}

impl Limiter {
    /// true if timeout finished
    fn check(&self, user_id: UserId) -> bool {
        self.data
            .lock()
            .unwrap()
            .get(&user_id)
            .is_none_or(|data| data.elapsed() > TIMEOUT)
    }

    fn write_use(&self, user_id: UserId) {
        self.data.lock().unwrap().insert(user_id, Instant::now());
    }

    pub async fn worker(self: Arc<Self>) {
        sleep(Duration::from_mins(15)).await;
        self.data
            .lock()
            .unwrap()
            .retain(|_, data| data.elapsed() < TIMEOUT);
    }
}
