#![allow(unused)]

use crate::{AResult, config::Config, db::Role};
use reqwest::Client;
use serde::Deserialize;
use std::{
    collections::BTreeSet,
    fmt::{Display, Formatter},
};
use teloxide::types::UserId;
use thiserror::Error;
use tokio::sync::broadcast::Receiver;

pub struct Users {
    client: Client,
}

#[derive(Deserialize)]
pub struct Names {
    pub username: Option<String>,
    pub first_name: String,
}

impl Display for Names {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        if let Some(username) = &self.username {
            write!(f, "@{username}")
        } else {
            f.write_str(&self.first_name)
        }
    }
}

#[derive(Deserialize, Clone)]
pub struct Notification {
    pub id: i32,
    pub user_id: UserId,
    pub title: String,
    pub body: String,
}

#[derive(Error, Debug)]
#[error("user not found")]
pub struct UserNotFound;

#[derive(Error, Debug)]
#[error("user already exists")]
pub struct UserAlreadyExist;

impl Users {
    pub fn new(config: &Config) -> Self {
        Self {
            client: Client::builder()
                .unix_socket(config.internal_api_socket_path.clone())
                .build()
                .unwrap(),
        }
    }

    pub fn get_notifications_receiver(&self) -> Receiver<Notification> {
        todo!()
    }

    pub async fn is_super_admin(&self, user_id: UserId) -> AResult<bool> {
        todo!()
    }

    pub async fn has_admin_privileges(&self, user_id: UserId) -> AResult<bool> {
        todo!()
    }

    pub async fn user_exist(&self, user_id: UserId) -> AResult<bool> {
        todo!()
    }

    pub async fn is_user_banned(&self, user_id: UserId) -> AResult<bool> {
        todo!()
    }

    pub async fn resolve_username(&self, username: &str) -> AResult<Option<UserId>> {
        todo!()
    }

    pub async fn resolve_first_name(&self, first_name: &str) -> AResult<Vec<UserId>> {
        todo!()
    }

    pub async fn get_user_names(&self, user_id: UserId) -> AResult<Names> {
        todo!()
    }

    pub async fn request_token(&self, user_id: UserId) -> AResult<String> {
        todo!()
    }

    pub async fn revoke_token(&self, user_id: UserId) -> AResult<()> {
        todo!()
    }

    pub async fn update_user_names(
        &self,
        user_id: UserId,
        username: Option<&str>,
        first_name: &str,
    ) -> AResult<()> {
        todo!()
    }

    pub async fn set_bio(&self, user_id: UserId, bio: Option<&str>) -> AResult<()> {
        todo!()
    }

    pub async fn get_user_info(&self, user_id: UserId) -> AResult<UserInfo> {
        todo!()
    }

    pub async fn give_role(&self, user_id: UserId, role: Role) -> AResult<bool> {
        todo!()
    }

    pub async fn take_role(&self, user_id: UserId, role: Role) -> AResult<bool> {
        todo!()
    }

    pub async fn have_role(&self, user_id: UserId, role: Role) -> AResult<bool> {
        todo!()
    }

    pub async fn add_reputation(&self, user_id: UserId, points: i32) -> AResult<i32> {
        todo!()
    }

    pub async fn remove_user(&self, user_id: UserId) -> AResult<()> {
        todo!()
    }

    pub async fn send_notification(&self, user_id: UserId, title: &str, body: &str) -> AResult<()> {
        todo!()
    }

    pub async fn users_count(&self) -> AResult<u32> {
        todo!()
    }

    pub async fn get_top(&self, offset: u32, size: u32) -> AResult<Vec<(UserId, i32, Names)>> {
        todo!()
    }

    pub async fn set_user_banned(&self, user_id: UserId, banned: bool) -> AResult<bool> {
        todo!()
    }

    pub async fn register_user(
        &self,
        user_id: UserId,
        username: Option<&str>,
        first_name: &str,
    ) -> AResult<()> {
        todo!()
    }

    pub async fn get_users_with_role(&self, role: Role) -> AResult<Vec<UserId>> {
        todo!()
    }
}

#[derive(Default)]
pub struct UserInfo {
    pub username: Option<String>,
    pub first_name: String,
    pub roles: BTreeSet<Role>,
    pub is_banned: bool,
    pub reputation: i32,
    pub bio: Option<String>,
}
