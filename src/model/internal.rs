#![allow(unused)]

use crate::{AError, AResult, config::Config, db::Role};
use futures::TryStreamExt;
use log::error;
use reqwest::{Client, StatusCode};
use reqwest_websocket::{Message, Upgrade, WebSocket};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    fmt::{Display, Formatter},
};
use teloxide::types::{User, UserId};
use thiserror::Error;
use tokio::sync::{
    broadcast,
    broadcast::{Receiver, Sender},
};

#[derive(Debug, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Submission {
    pub id: i32,
    pub user_id: Option<UserId>,
    pub name: String,
    pub link: String,
    pub author: String,
    pub additional_info: Option<String>,
}

#[derive(Deserialize, Clone)]
pub enum Event {
    Notification(Notification),
    Submit(Submission),
}

pub struct Internal {
    client: Client,
    events_receiver: Receiver<Event>,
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

trait UsersResultExt<T> {
    fn not_found_user(self) -> AResult<T>;
}

impl<T> UsersResultExt<T> for reqwest::Result<T> {
    fn not_found_user(self) -> AResult<T> {
        self.map_err(|err| -> AError {
            if err.status() == Some(StatusCode::NOT_FOUND) {
                UserNotFound.into()
            } else {
                err.into()
            }
        })
    }
}

async fn connect_to_events_websocket(client: &Client) -> AResult<WebSocket> {
    client
        .get("ws://_/events_ws")
        .upgrade()
        .send()
        .await?
        .into_websocket()
        .await
        .map_err(Into::into)
}

async fn listen_notifications(websocket: &mut WebSocket, sender: &Sender<Event>) -> AResult<()> {
    while let Some(message) = websocket.try_next().await? {
        if let Message::Text(text) = message {
            let notification = serde_json::from_str(&text)?;
            let _ = sender.send(notification);
        }
    }

    Ok(())
}

async fn events_worker(client: Client, sender: Sender<Event>) {
    let mut websocket = match connect_to_events_websocket(&client).await {
        Ok(websocket) => websocket,
        Err(err) => {
            error!("error connecting to notifications websocket: {}", err);
            return;
        }
    };

    if let Err(err) = listen_notifications(&mut websocket, &sender).await {
        error!("error listening notifications: {}", err);
    }
}

pub enum RespectResult {
    LimitReached,
    SubjectNotFound,
    TargetNotFound,
    Ok,
}

impl Internal {
    pub fn new(config: &Config) -> Self {
        let client = Client::builder()
            .unix_socket(config.internal_api_socket_path.clone())
            .build()
            .unwrap();

        let (sender, receiver) = broadcast::channel(20);

        tokio::spawn(events_worker(client.clone(), sender));

        Self {
            client,
            events_receiver: receiver,
        }
    }

    pub fn get_event_receiver(&self) -> Receiver<Event> {
        self.events_receiver.resubscribe()
    }

    pub async fn is_super_admin(&self, user_id: UserId) -> AResult<bool> {
        let info = self.get_user_info(user_id).await?;
        Ok(info.roles.contains(&Role::SuperAdmin))
    }

    pub async fn has_admin_privileges(&self, user_id: UserId) -> AResult<bool> {
        let info = self.get_user_info(user_id).await?;
        Ok(info.roles.contains(&Role::Admin) || info.roles.contains(&Role::SuperAdmin))
    }

    pub async fn user_exist(&self, user_id: UserId) -> AResult<bool> {
        Ok(self
            .client
            .get(format!("http://_/users/{}", user_id))
            .send()
            .await?
            .status()
            .is_success())
    }

    pub async fn is_user_banned(&self, user_id: UserId) -> AResult<bool> {
        let info = self.get_user_info(user_id).await?;
        Ok(info.is_banned)
    }

    pub async fn resolve_username(&self, username: &str) -> AResult<Option<UserId>> {
        let username = urlencoding::encode(username);
        self.client
            .get(format!("http://_/users/by_username/{username}"))
            .send()
            .await?
            .error_for_status()?
            .json()
            .await
            .map_err(Into::into)
    }

    pub async fn resolve_first_name(&self, first_name: &str) -> AResult<Vec<UserId>> {
        let first_name = urlencoding::encode(first_name);
        self.client
            .get(format!("http://_/users/by_first_name/{first_name}"))
            .send()
            .await?
            .error_for_status()?
            .json()
            .await
            .map_err(Into::into)
    }

    pub async fn get_user_names(&self, user_id: UserId) -> AResult<Names> {
        let info = self.get_user_info(user_id).await?;
        Ok(Names {
            username: info.username,
            first_name: info.first_name,
        })
    }

    pub async fn request_token(&self, user_id: UserId) -> AResult<String> {
        self.client
            .get(format!("http://_/users/{user_id}/token"))
            .send()
            .await?
            .error_for_status()
            .not_found_user()?
            .text()
            .await
            .map_err(Into::into)
    }

    pub async fn revoke_token(&self, user_id: UserId) -> AResult<()> {
        self.client
            .delete(format!("http://_/users/{user_id}/token"))
            .send()
            .await?
            .error_for_status()
            .not_found_user()?;
        Ok(())
    }

    pub async fn update_user_names(
        &self,
        user_id: UserId,
        username: Option<&str>,
        first_name: &str,
    ) -> AResult<()> {
        #[derive(Serialize)]
        struct UpdateRequest<'s> {
            username: Option<&'s str>,
            first_name: &'s str,
        }

        self.client
            .post(format!("http://_/users/{user_id}/update_names"))
            .json(&UpdateRequest {
                username,
                first_name,
            })
            .send()
            .await?;
        Ok(())
    }

    pub async fn set_bio(&self, user_id: UserId, bio: Option<&str>) -> AResult<()> {
        self.client
            .post(format!("http://_/users/{user_id}/bio"))
            .json(&bio)
            .send()
            .await?
            .error_for_status()
            .not_found_user()?;
        Ok(())
    }

    pub async fn get_user_info(&self, user_id: UserId) -> AResult<UserInfo> {
        self.client
            .get(format!("http://_/users/{user_id}"))
            .send()
            .await?
            .error_for_status()
            .not_found_user()?
            .json()
            .await
            .map_err(Into::into)
    }

    pub async fn give_role(&self, user_id: UserId, role: Role) -> AResult<bool> {
        self.client
            .post(format!("http://_/users/{user_id}/give_role"))
            .json(&role)
            .send()
            .await?
            .error_for_status()
            .not_found_user()?
            .json()
            .await
            .map_err(Into::into)
    }

    pub async fn take_role(&self, user_id: UserId, role: Role) -> AResult<bool> {
        self.client
            .post(format!("http://_/users/{user_id}/take_role"))
            .json(&role)
            .send()
            .await?
            .error_for_status()
            .not_found_user()?
            .json()
            .await
            .map_err(Into::into)
    }

    pub async fn have_role(&self, user_id: UserId, role: Role) -> AResult<bool> {
        let info = self.get_user_info(user_id).await?;
        Ok(info.roles.contains(&role))
    }

    pub async fn add_reputation(&self, user_id: UserId, points: i32) -> AResult<i32> {
        self.client
            .post(format!("http://_/users/{user_id}/add_rep"))
            .json(&points)
            .send()
            .await?
            .error_for_status()
            .not_found_user()?
            .json()
            .await
            .map_err(Into::into)
    }

    pub async fn remove_user(&self, user_id: UserId) -> AResult<()> {
        self.client
            .delete(format!("http://_/users/{user_id}"))
            .send()
            .await?
            .error_for_status()
            .not_found_user()?;
        Ok(())
    }

    pub async fn send_notification(&self, user_id: UserId, title: &str, body: &str) -> AResult<()> {
        #[derive(Serialize)]
        struct Request<'a> {
            title: &'a str,
            body: &'a str,
        }

        self.client
            .post(format!("http://_/users/{user_id}/notifications"))
            .json(&Request { title, body })
            .send()
            .await?
            .error_for_status()?;
        Ok(())
    }

    pub async fn users_count(&self) -> AResult<u32> {
        self.client
            .get("http://_/users/count")
            .send()
            .await?
            .error_for_status()?
            .json()
            .await
            .map_err(Into::into)
    }

    pub async fn get_top(&self, offset: u32, count: u32) -> AResult<Vec<(UserId, i32, Names)>> {
        #[derive(Deserialize)]
        struct TopResponse {
            id: UserId,
            rep: i32,
            username: Option<String>,
            first_name: String,
        }

        let response: Vec<_> = self
            .client
            .get(format!("http://_/top?offset={}&count={}", offset, count))
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;

        let top = response
            .into_iter()
            .map(
                |TopResponse {
                     id,
                     rep,
                     username,
                     first_name,
                 }| {
                    (
                        id,
                        rep,
                        Names {
                            username,
                            first_name,
                        },
                    )
                },
            )
            .collect();

        Ok(top)
    }

    pub async fn set_user_banned(&self, user_id: UserId, banned: bool) -> AResult<bool> {
        self.client
            .post(format!("http://_/users/{user_id}/banned"))
            .json(&banned)
            .send()
            .await?
            .error_for_status()
            .not_found_user()?
            .json()
            .await
            .map_err(Into::into)
    }

    pub async fn register_user(
        &self,
        id: UserId,
        username: Option<&str>,
        first_name: &str,
    ) -> AResult<()> {
        #[derive(Serialize)]
        struct RegisterRequest<'a> {
            id: UserId,
            username: Option<&'a str>,
            first_name: &'a str,
        }

        self.client
            .post("http://_/users")
            .json(&RegisterRequest {
                id,
                username,
                first_name,
            })
            .send()
            .await?
            .error_for_status()
            .map_err(|err| -> AError {
                if err.status() == Some(StatusCode::CONFLICT) {
                    UserAlreadyExist.into()
                } else {
                    err.into()
                }
            });
        Ok(())
    }

    pub async fn get_users_with_role(&self, role: Role) -> AResult<Vec<UserId>> {
        self.client
            .get(format!("http://_/users/with_role/{role}"))
            .send()
            .await?
            .error_for_status()?
            .json()
            .await
            .map_err(Into::into)
    }

    pub async fn random(&self) -> AResult<Submission> {
        self.client
            .get("http://_/submissions/random")
            .send()
            .await?
            .error_for_status()?
            .json()
            .await
            .map_err(Into::into)
    }

    pub async fn respect_user(&self, subject: UserId, target: UserId) -> AResult<RespectResult> {
        let response = self
            .client
            .post(format!("http://_/users/{subject}/add_respect_usage"))
            .send()
            .await?;

        if response.status() == StatusCode::NOT_FOUND {
            return Ok(RespectResult::SubjectNotFound);
        }

        let limit: bool = response.error_for_status()?.json().await?;

        if limit {
            return Ok(RespectResult::LimitReached);
        };

        let response = self
            .client
            .post(format!("http://_/users/{target}/respect"))
            .send()
            .await?;

        if response.status() == StatusCode::NOT_FOUND {
            return Ok(RespectResult::TargetNotFound);
        }

        response.error_for_status()?;
        Ok(RespectResult::Ok)
    }

    pub async fn disrespect_user(&self, subject: UserId, target: UserId) -> AResult<RespectResult> {
        let response = self
            .client
            .post(format!("http://_/users/{subject}/add_disrespect_usage"))
            .send()
            .await?;

        if response.status() == StatusCode::NOT_FOUND {
            return Ok(RespectResult::SubjectNotFound);
        }

        let limit: bool = response.error_for_status()?.json().await?;

        if limit {
            return Ok(RespectResult::LimitReached);
        };

        let response = self
            .client
            .post(format!("http://_/users/{target}/disrespect"))
            .send()
            .await?;

        if response.status() == StatusCode::NOT_FOUND {
            return Ok(RespectResult::TargetNotFound);
        }

        response.error_for_status()?;
        Ok(RespectResult::Ok)
    }
}

#[derive(Default, Deserialize)]
pub struct UserInfo {
    pub username: Option<String>,
    pub first_name: String,
    pub roles: BTreeSet<Role>,
    pub is_banned: bool,
    pub reputation: i32,
    pub bio: Option<String>,
    pub itch: Option<String>,
    pub youtube: Option<String>,
    pub tg_channel: Option<String>,
    pub soundcloud: Option<String>,
    pub bandcamp: Option<String>,
    pub github: Option<String>,
    pub boosty: Option<String>,
    pub site: Option<String>,
    pub respect: i32,
}
