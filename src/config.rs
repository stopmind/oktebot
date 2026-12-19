use serde::Deserialize;
use std::{fs, path::Path, sync::Arc};
use teloxide::types::ChatId;
use thiserror::Error;
use url::Url;

#[derive(Error, Debug)]
pub enum ConfigLoadError {
    #[error("failed read config: {0}")]
    Io(#[from] std::io::Error),
    #[error("config parsing error: {0}")]
    Parse(#[from] toml::de::Error),
}

#[derive(Deserialize)]
pub struct Banners {
    pub main: Url,
    pub unit: Url,
    pub support: Url,
    pub top: Url,
    pub index: Url,
}

#[derive(Deserialize)]
pub struct Config {
    pub db_url: String,
    pub token: String,
    pub support_chat: ChatId,
    pub submissions_chat: ChatId,
    pub itch_token: String,
    pub banners: Banners,
    pub internal_api_socket_path: Arc<Path>,
}

impl Config {
    pub fn read(path: impl AsRef<Path>) -> Result<Self, ConfigLoadError> {
        Ok(toml::from_str(fs::read_to_string(path)?.as_str())?)
    }
}
