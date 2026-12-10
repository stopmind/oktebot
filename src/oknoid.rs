use crate::{
    config::Config,
    oknoid::IdError::{UserExists, UserNotFound},
};
use futures::{TryStreamExt, stream::StreamExt};
use log::info;
use serde::Serialize;
use sqlx::{Error, FromRow, PgPool, Type, migrate::Migrator};
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet, HashMap},
    fmt::{Display, Formatter},
    sync::{Arc, Mutex},
};
use teloxide::prelude::*;
use thiserror::Error;
use tokio::sync::broadcast;

#[derive(Error, Debug)]
pub enum IdError {
    #[error("db error: {0}")]
    DbError(#[from] sqlx::Error),
    #[error("db initialization failed due migration error: {0}")]
    InitMigrateError(#[from] sqlx::migrate::MigrateError),
    #[error("user already exists: {0}")]
    UserExists(UserId),
    #[error("user not found: {0}")]
    UserNotFound(UserId),
    #[error("invalid role id: {0}")]
    InvalidRole(i32),
}

impl IdError {
    fn map_user_not_found(err: sqlx::Error, id: UserId) -> Self {
        match err {
            Error::RowNotFound => UserNotFound(id),
            err => err.into(),
        }
    }
}

pub type IdResult<T> = Result<T, IdError>;

#[derive(Copy, Clone, Eq, PartialEq, Ord, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Admin = 1,
    SuperAdmin = 2,
    OknoUnit = 3,
    SubmitModerator = 4,
}

impl Display for Role {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Role::Admin => "Admin",
            Role::SuperAdmin => "SuperAdmin",
            Role::OknoUnit => "OknoUnit",
            Role::SubmitModerator => "SubmitModerator",
        })
    }
}

impl Role {
    const fn from_db(val: i32) -> IdResult<Role> {
        macro_rules! chk {
            ($($i:ident),*) => {
                match val {
                    $(x if x == $i as i32 => Ok($i),)*
                    x => Err(IdError::InvalidRole(x))
                }
            };
        }

        use Role::*;
        chk!(Admin, OknoUnit, SubmitModerator)
    }

    const fn to_db(self) -> i32 {
        self as i32
    }
}

#[derive(Copy, Clone, Type)]
#[sqlx(transparent)]
pub struct UserIdDb(i64);

impl From<UserIdDb> for UserId {
    fn from(value: UserIdDb) -> Self {
        UserId(value.0 as u64)
    }
}

impl From<UserId> for UserIdDb {
    fn from(id: UserId) -> Self {
        UserIdDb(id.0 as i64)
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

#[derive(FromRow)]
pub struct DropInfo {
    pub id: DropId,
    pub link: String,
    pub description: Option<String>,
}

#[derive(Default)]
struct UsersNames {
    id_to_names: BTreeMap<UserId, (Arc<str>, Option<Arc<str>>)>,
    username_to_id: HashMap<Arc<str>, UserId>,
    first_name_to_ids: BTreeMap<Arc<str>, BTreeSet<UserId>>,
}

pub struct Names<'s> {
    pub username: Option<Cow<'s, str>>,
    pub first_name: Cow<'s, str>,
}

impl<'s> Display for Names<'s> {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        if let Some(username) = self.username.as_ref() {
            write!(f, "@{}", username)
        } else {
            f.write_str(&self.first_name)
        }
    }
}

impl UsersNames {
    /// returns true if values changed
    fn try_update(&mut self, user_id: UserId, username: Option<&str>, first_name: &str) -> bool {
        if let Some((current_first_name, current_username)) = self.id_to_names.get_mut(&user_id) {
            let first_name_changed = current_first_name.as_ref() != first_name;
            let username_changed = current_username.as_deref() != username;

            if first_name_changed {
                let first_name: Arc<str> = Arc::from(first_name);

                let ids = self.first_name_to_ids.get_mut(current_first_name).expect(
                    "if this first name is current then it must be presented in first_name_to_id",
                );

                ids.remove(&user_id);
                if ids.is_empty() {
                    self.first_name_to_ids.remove(current_first_name);
                }
                *current_first_name = first_name.clone();

                self.first_name_to_ids
                    .entry(first_name)
                    .and_modify(|ids| {
                        ids.insert(user_id);
                    })
                    .or_insert_with(|| BTreeSet::from_iter([user_id]));
            }

            if username_changed {
                let username: Option<Arc<str>> = username.map(Arc::from);
                if let Some(current_username) = current_username {
                    self.username_to_id.remove(current_username);
                }

                if let Some(username) = username.clone() {
                    self.username_to_id.insert(username, user_id);
                }

                *current_username = username;
            }

            first_name_changed | username_changed
        } else {
            self.add(user_id, username, first_name);
            true
        }
    }

    fn add(&mut self, user_id: UserId, username: Option<&str>, first_name: &str) {
        let username: Option<Arc<str>> = username.map(Arc::from);
        let first_name: Arc<str> = Arc::from(first_name);

        self.id_to_names
            .insert(user_id, (first_name.clone(), username.clone()));
        self.first_name_to_ids
            .entry(first_name)
            .and_modify(|ids| {
                ids.insert(user_id);
            })
            .or_insert_with(|| BTreeSet::from_iter([user_id]));
        if let Some(username) = username {
            self.username_to_id.insert(username, user_id);
        }
    }

    fn contains_user(&self, user_id: UserId) -> bool {
        self.id_to_names.contains_key(&user_id)
    }

    fn get_names(&self, user_id: UserId) -> Option<Names<'_>> {
        self.id_to_names
            .get(&user_id)
            .map(|(first_name, username)| Names {
                username: username.as_deref().map(Cow::Borrowed),
                first_name: first_name.as_ref().into(),
            })
    }

    fn get_ids_by_first_name(&self, first_name: &str) -> Option<impl Iterator<Item = UserId>> {
        self.first_name_to_ids
            .get(first_name)
            .map(|ids| ids.iter().copied())
    }

    fn get_id_by_username(&self, username: &str) -> Option<UserId> {
        self.username_to_id.get(username).copied()
    }

    fn remove(&mut self, user_id: UserId) -> bool {
        let Some((firstname, username)) = self.id_to_names.remove(&user_id) else {
            return false;
        };

        self.first_name_to_ids.remove(&firstname);
        if let Some(username) = username {
            self.username_to_id.remove(&username);
        }

        true
    }
}

#[derive(Serialize, Copy, Clone)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum IdEvent {
    Ban { user_id: UserId },
}

pub struct Notification {
    pub id: i32,
    pub title: String,
    pub body: String,
}

#[derive(Clone)]
pub struct NewNotificationEvent {
    pub user: UserId,
    pub title: String,
    pub body: String,
}

pub struct OknoId {
    pool: PgPool,
    config: Arc<Config>,
    users_names: Mutex<UsersNames>,
    events_sender: broadcast::Sender<IdEvent>,
    notification_sender: broadcast::Sender<NewNotificationEvent>,
}

pub type DropId = i32;

//noinspection ALL
static MIGRATOR: Migrator = sqlx::migrate!();

impl OknoId {
    pub async fn open(config: Arc<Config>) -> IdResult<Self> {
        let pool = PgPool::connect(config.db_url.as_str()).await?;

        MIGRATOR.run(&pool).await?;

        let users_names = Self::load_users_names(&pool).await?;

        info!("Id database loaded.");

        Ok(OknoId {
            pool,
            config,
            users_names: users_names.into(),
            events_sender: broadcast::Sender::new(16),
            notification_sender: broadcast::Sender::new(16),
        })
    }

    async fn load_users_names(db: &PgPool) -> IdResult<UsersNames> {
        let mut names = UsersNames::default();

        let rows = sqlx::query_as::<_, (UserIdDb, Option<String>, String)>(
            "SELECT id, username, firstname FROM users",
        )
        .fetch_all(db)
        .await?;

        for (id, username, firstname) in rows {
            names.add(id.into(), username.as_deref(), firstname.as_str());
        }

        Ok(names)
    }
}

impl OknoId {
    pub async fn register_user(&self, id: UserId, info: UserInfo) -> IdResult<()> {
        {
            let mut users = self.users_names.lock().unwrap();
            if users.contains_user(id) {
                return Err(UserExists(id));
            }

            users.add(id, info.username.as_deref(), &info.first_name);
        }

        sqlx::query(
            "INSERT INTO users (id, reputation, bio, username, firstname) VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(UserIdDb::from(id))
        .bind(info.reputation)
        .bind(info.bio)
        .bind(info.username)
        .bind(info.first_name)
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    pub async fn update_names(
        &self,
        id: UserId,
        username: Option<&str>,
        first_name: &str,
    ) -> IdResult<()> {
        let updated = {
            let mut users = self.users_names.lock().unwrap();
            users.try_update(id, username, first_name)
        };

        if updated {
            sqlx::query("UPDATE users SET username = $1, firstname = $2 WHERE id = $3")
                .bind(username)
                .bind(first_name)
                .bind(UserIdDb::from(id))
                .execute(&self.pool)
                .await?;
        }

        Ok(())
    }

    pub fn resolve_username(&self, username: &str) -> Option<UserId> {
        self.users_names
            .lock()
            .unwrap()
            .get_id_by_username(username)
    }

    pub fn get_user_names(&self, id: UserId) -> Option<Names<'static>> {
        let users = self.users_names.lock().unwrap();

        users.get_names(id).map(|n| Names {
            username: n.username.map(|s| s.into_owned().into()),
            first_name: n.first_name.into_owned().into(),
        })
    }

    pub async fn set_bio(&self, id: UserId, bio: Option<&str>) -> IdResult<()> {
        let affected = sqlx::query("UPDATE users SET bio = $1 WHERE id = $2")
            .bind(bio)
            .bind(UserIdDb::from(id))
            .execute(&self.pool)
            .await?
            .rows_affected();

        if affected == 0 {
            Err(UserNotFound(id))
        } else {
            Ok(())
        }
    }

    pub async fn get_user_info(&self, id: UserId) -> IdResult<UserInfo> {
        let (username, first_name, reputation, bio, is_banned) = sqlx::query_as(
            "SELECT username, firstname, reputation, bio, banned FROM users WHERE id = $1",
        )
        .bind(UserIdDb::from(id))
        .fetch_one(&self.pool)
        .await
        .map_err(|e| IdError::map_user_not_found(e, id))?;

        Ok(UserInfo {
            username,
            first_name,
            roles: self.get_roles(id).await?,
            reputation,
            bio,
            is_banned,
        })
    }

    pub fn is_super_admin(&self, id: UserId) -> bool {
        self.config.super_admins.contains(&id)
    }

    pub async fn add_reputation(&self, id: UserId, val: i32) -> IdResult<i32> {
        let result = sqlx::query_as::<'_, _, (_,)>(
            "\
                UPDATE users \
                SET reputation = reputation + $1 \
                WHERE id = $2 \
                RETURNING reputation \
                ",
        )
        .bind(val)
        .bind(UserIdDb::from(id))
        .fetch_one(&self.pool)
        .await
        .map_err(|e| IdError::map_user_not_found(e, id))?;

        Ok(result.0)
    }

    pub async fn get_roles(&self, id: UserId) -> IdResult<BTreeSet<Role>> {
        let raw_ids = sqlx::query_as("SELECT role FROM users_roles WHERE user_id = $1")
            .bind(UserIdDb::from(id))
            .fetch_all(&self.pool)
            .await?;

        let mut roles = <IdResult<BTreeSet<_>>>::from_iter(
            raw_ids.into_iter().map(|r: (_,)| Role::from_db(r.0)),
        )?;

        if self.is_super_admin(id) {
            roles.insert(Role::SuperAdmin);
        }

        Ok(roles)
    }

    /// returns true if user didn't have role
    pub async fn give_role(&self, id: UserId, role: Role) -> IdResult<bool> {
        Ok(sqlx::query(
            "INSERT INTO users_roles (user_id, role) VALUES ($1, $2) ON CONFLICT DO NOTHING",
        )
        .bind(UserIdDb::from(id))
        .bind(role.to_db())
        .execute(&self.pool)
        .await?
        .rows_affected()
            == 1)
    }
    /// returns true if user did have role
    pub async fn take_role(&self, id: UserId, role: Role) -> IdResult<bool> {
        Ok(
            sqlx::query("DELETE FROM users_roles WHERE user_id = $1 AND role = $2")
                .bind(UserIdDb::from(id))
                .bind(role.to_db())
                .execute(&self.pool)
                .await?
                .rows_affected()
                == 1,
        )
    }
    pub async fn check_role(&self, id: UserId, role: Role) -> IdResult<bool> {
        let (has_role,) = sqlx::query_as(
            "SELECT EXISTS(SELECT 1 FROM users_roles WHERE user_id = $1 AND role = $2)",
        )
        .bind(UserIdDb::from(id))
        .bind(role.to_db())
        .fetch_one(&self.pool)
        .await?;

        Ok(has_role)
    }

    pub async fn check_user_privileges(&self, id: UserId) -> IdResult<bool> {
        Ok(self.is_super_admin(id) || self.check_role(id, Role::Admin).await?)
    }

    pub async fn get_top(
        &self,
        offset: u32,
        limit: u32,
    ) -> IdResult<Vec<(UserId, i32, Names<'static>)>> {
        sqlx::query_as(
            "SELECT id, reputation FROM users ORDER BY reputation DESC LIMIT $1 OFFSET $2",
        )
        .bind(limit as i32)
        .bind(offset as i32)
        .fetch(&self.pool)
        .map(|res| {
            let (id, rep) = res?;
            let id = UserIdDb::into(id);
            Ok((id, rep, self.get_user_names(id).ok_or(UserNotFound(id))?))
        })
        .try_collect()
        .await
    }

    pub async fn get_users_by_role(&self, role: Role) -> IdResult<Vec<UserId>> {
        sqlx::query_as::<_, (UserIdDb,)>("SELECT user_id FROM users_roles WHERE role = $1")
            .bind(role.to_db())
            .fetch(&self.pool)
            .map(|id| Ok(UserId::from(id?.0)))
            .try_collect()
            .await
    }
    pub async fn get_latest_drops(&self, offset: u32, limit: u32) -> IdResult<Vec<DropInfo>> {
        sqlx::query_as(
            "SELECT id, link, description FROM drops ORDER BY id DESC LIMIT $1 OFFSET $2",
        )
        .bind(limit as i32)
        .bind(offset as i32)
        .fetch_all(&self.pool)
        .await
        .map_err(IdError::from)
    }
    pub async fn add_drop(&self, link: &str, description: Option<&str>) -> IdResult<DropId> {
        sqlx::query_as("INSERT INTO drops (link, description) VALUES ($1, $2) RETURNING id")
            .bind(link)
            .bind(description)
            .fetch_one(&self.pool)
            .await
            .map(|(id,)| id)
            .map_err(IdError::from)
    }
    pub async fn get_drop(&self, id: DropId) -> IdResult<DropInfo> {
        sqlx::query_as("SELECT id, link, description FROM drops WHERE id = $1")
            .bind(id)
            .fetch_one(&self.pool)
            .await
            .map_err(IdError::from)
    }

    /// returns true if drop hadn't been completed by user
    pub async fn mark_drop_completed(&self, id: DropId, user: UserId) -> IdResult<bool> {
        sqlx::query(
            "INSERT INTO drops_accepted (user_id, drop_id) VALUES ($1, $2) ON CONFLICT DO NOTHING",
        )
        .bind(UserIdDb::from(user))
        .bind(id)
        .execute(&self.pool)
        .await
        .map(|res| res.rows_affected() == 1)
        .map_err(IdError::from)
    }
    pub async fn check_drop_completed(&self, id: DropId, user: UserId) -> IdResult<bool> {
        sqlx::query_as(
            "SELECT EXISTS(SELECT 1 FROM drops_accepted WHERE user_id = $1 AND drop_id = $2)",
        )
        .bind(UserIdDb::from(user))
        .bind(id)
        .fetch_one(&self.pool)
        .await
        .map(|(completed,)| completed)
        .map_err(IdError::from)
    }

    pub async fn check_drop_exists(&self, id: DropId) -> IdResult<bool> {
        sqlx::query_as("SELECT EXISTS(SELECT 1 FROM drops WHERE id = $1)")
            .bind(id)
            .fetch_one(&self.pool)
            .await
            .map(|(exists,)| exists)
            .map_err(IdError::from)
    }

    pub async fn users_count(&self) -> IdResult<u32> {
        sqlx::query_as("SELECT COUNT(*) FROM users")
            .fetch_one(&self.pool)
            .await
            .map(|(count,): (i64,)| count as u32)
            .map_err(IdError::from)
    }

    pub fn check_user_exists(&self, user: UserId) -> bool {
        self.users_names.lock().unwrap().contains_user(user)
    }

    pub async fn is_user_banned(&self, id: UserId) -> IdResult<bool> {
        let (is_banned,) = sqlx::query_as("SELECT banned FROM users WHERE id = $1")
            .bind(UserIdDb::from(id))
            .fetch_one(&self.pool)
            .await
            .map_err(|e| IdError::map_user_not_found(e, id))?;

        Ok(is_banned)
    }

    // true if changed
    pub async fn set_user_banned(&self, id: UserId, banned: bool) -> IdResult<bool> {
        if self.is_user_banned(id).await? == banned {
            return Ok(false);
        };

        sqlx::query("UPDATE users SET banned = $1 WHERE id = $2")
            .bind(banned)
            .bind(UserIdDb::from(id))
            .execute(&self.pool)
            .await?;

        if banned {
            let _ = self.events_sender.send(IdEvent::Ban { user_id: id });
        }

        Ok(true)
    }

    pub fn get_ids_by_first_name(&self, first_name: &str) -> Vec<UserId> {
        self.users_names
            .lock()
            .unwrap()
            .get_ids_by_first_name(first_name)
            .map(Vec::from_iter)
            .unwrap_or_default()
    }

    pub async fn get_drops_count(&self) -> IdResult<u32> {
        sqlx::query_as("SELECT COUNT(*) FROM drops")
            .fetch_one(&self.pool)
            .await
            .map(|(count,): (i64,)| count as u32)
            .map_err(IdError::from)
    }

    /// return true if user wasn't subscribed to this game
    pub async fn add_index_sub(&self, user: UserId, game_id: i32) -> IdResult<bool> {
        sqlx::query(
            "
WITH _ AS (INSERT INTO index_games (id) VALUES ($1) ON CONFLICT DO NOTHING)
INSERT INTO index_games_users (game_id, user_id) VALUES ($1, $2) ON CONFLICT DO NOTHING
",
        )
        .bind(game_id)
        .bind(UserIdDb::from(user))
        .execute(&self.pool)
        .await
        .map(|res| res.rows_affected() == 1)
        .map_err(IdError::from)
    }

    pub async fn remove_index_subs(&self, game_id: i32) -> IdResult<()> {
        sqlx::query("DELETE FROM index_games WHERE id = $1")
            .bind(game_id)
            .execute(&self.pool)
            .await?;

        Ok(())
    }

    pub async fn get_all_index_subs(&self) -> IdResult<Vec<(UserId, i32)>> {
        sqlx::query_as("SELECT user_id, game_id FROM index_games_users")
            .fetch(&self.pool)
            .map(|res| {
                let res: (i64, i32) = res?;
                Ok((UserId(res.0 as u64), res.1))
            })
            .try_collect()
            .await
    }

    pub fn get_events_receiver(&self) -> broadcast::Receiver<IdEvent> {
        self.events_sender.subscribe()
    }

    pub async fn remove_user(&self, user: UserId) -> IdResult<()> {
        if !self.users_names.lock().unwrap().remove(user) {
            return Err(IdError::UserNotFound(user));
        }

        sqlx::query("DELETE FROM users WHERE id = $1")
            .bind(user.0 as i64)
            .execute(&self.pool)
            .await?;

        Ok(())
    }

    pub async fn users_exist(&self, user: UserId) -> IdResult<bool> {
        sqlx::query_as("SELECT EXISTS(SELECT 1 FROM users WHERE id = $1)")
            .bind(user.0 as i64)
            .fetch_one(&self.pool)
            .await
            .map(|(v,)| v)
            .map_err(IdError::from)
    }

    pub async fn add_notification(&self, user: UserId, title: &str, body: &str) -> IdResult<()> {
        sqlx::query("INSERT INTO notifications (user_id, title, body) VALUES ($1, $2, $3)")
            .bind(user.0 as i64)
            .bind(title)
            .bind(body)
            .execute(&self.pool)
            .await?;

        let _ = self.notification_sender.send(NewNotificationEvent {
            user,
            title: title.to_owned(),
            body: body.to_owned(),
        });

        Ok(())
    }

    pub async fn get_all_notifications(&self, user: UserId) -> IdResult<Vec<Notification>> {
        let data = sqlx::query_as("SELECT id, title, body FROM notifications WHERE user_id = $1")
            .bind(user.0 as i64)
            .fetch(&self.pool)
            .map(|res| res.map(|(id, title, body)| Notification { id, title, body }))
            .try_collect()
            .await?;

        Ok(data)
    }

    pub async fn get_no_seen_notifications(&self, user: UserId) -> IdResult<Vec<Notification>> {
        let data = sqlx::query_as(
            "SELECT id, title, body FROM notifications WHERE user_id = $1 AND seen = false",
        )
        .bind(user.0 as i64)
        .fetch(&self.pool)
        .map(|res| res.map(|(id, title, body)| Notification { id, title, body }))
        .try_collect()
        .await?;

        Ok(data)
    }

    pub async fn mark_all_notifications_seen(&self, user: UserId) -> IdResult<()> {
        sqlx::query("UPDATE notifications SET seen = true WHERE user_id = $1")
            .bind(user.0 as i64)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub fn get_notifications_receiver(&self) -> broadcast::Receiver<NewNotificationEvent> {
        self.notification_sender.subscribe()
    }
}
