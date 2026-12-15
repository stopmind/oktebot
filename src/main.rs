mod bot;
mod config;
mod db;
pub mod model;

use crate::{bot::start_bot, config::Config, db::Database, model::users::Users};
use log::{LevelFilter, error};
use std::{env, sync::Arc};

type AResult<T> = anyhow::Result<T>;
type AError = anyhow::Error;

async fn start() -> anyhow::Result<()> {
    let config_path = env::var("OKTEBOT_CONFIG");
    let config_path = config_path
        .as_ref()
        .map(String::as_str)
        .unwrap_or("/etc/oktebot.toml");

    let config = Arc::new(Config::read(config_path)?);

    let db = Arc::new(Database::open(&config.db_url).await?);
    let users = Users::new(&config);

    start_bot(config, db, users).await
}

#[tokio::main()]
async fn main() {
    stop_log::init(None, LevelFilter::Info);
    if let Err(e) = start().await {
        error!("{}", e);
    }
}
