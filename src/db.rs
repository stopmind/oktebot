use futures::{TryStreamExt, stream::StreamExt};
use log::info;
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgPool, Type, migrate::Migrator};
use std::fmt::{Display, Formatter};
use teloxide::prelude::*;
use thiserror::Error;

#[derive(Error, Debug)]
pub enum DbError {
    #[error("db error: {0}")]
    DbError(#[from] sqlx::Error),
    #[error("db initialization failed due migration error: {0}")]
    InitMigrateError(#[from] sqlx::migrate::MigrateError),
}

pub type IdResult<T> = Result<T, DbError>;

#[derive(Copy, Clone, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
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

#[derive(FromRow)]
pub struct DropInfo {
    pub id: DropId,
    pub link: String,
    pub description: Option<String>,
}

pub struct Database {
    pool: PgPool,
}

pub type DropId = i32;

//noinspection ALL
static MIGRATOR: Migrator = sqlx::migrate!();

impl Database {
    pub async fn open(url: &str) -> IdResult<Self> {
        let pool = PgPool::connect(url).await?;

        MIGRATOR.run(&pool).await?;

        info!("Id database loaded.");

        Ok(Database { pool })
    }
}

impl Database {
    pub async fn get_latest_drops(&self, offset: u32, limit: u32) -> IdResult<Vec<DropInfo>> {
        sqlx::query_as(
            "SELECT id, link, description FROM drops ORDER BY id DESC LIMIT $1 OFFSET $2",
        )
        .bind(limit as i32)
        .bind(offset as i32)
        .fetch_all(&self.pool)
        .await
        .map_err(DbError::from)
    }
    pub async fn add_drop(&self, link: &str, description: Option<&str>) -> IdResult<DropId> {
        sqlx::query_as("INSERT INTO drops (link, description) VALUES ($1, $2) RETURNING id")
            .bind(link)
            .bind(description)
            .fetch_one(&self.pool)
            .await
            .map(|(id,)| id)
            .map_err(DbError::from)
    }
    pub async fn get_drop(&self, id: DropId) -> IdResult<DropInfo> {
        sqlx::query_as("SELECT id, link, description FROM drops WHERE id = $1")
            .bind(id)
            .fetch_one(&self.pool)
            .await
            .map_err(DbError::from)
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
        .map_err(DbError::from)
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
        .map_err(DbError::from)
    }

    pub async fn check_drop_exists(&self, id: DropId) -> IdResult<bool> {
        sqlx::query_as("SELECT EXISTS(SELECT 1 FROM drops WHERE id = $1)")
            .bind(id)
            .fetch_one(&self.pool)
            .await
            .map(|(exists,)| exists)
            .map_err(DbError::from)
    }

    pub async fn get_drops_count(&self) -> IdResult<u32> {
        sqlx::query_as("SELECT COUNT(*) FROM drops")
            .fetch_one(&self.pool)
            .await
            .map(|(count,): (i64,)| count as u32)
            .map_err(DbError::from)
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
        .map_err(DbError::from)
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
}
