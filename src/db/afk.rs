use kido::model::{GuildId, Timestamp, UserId};
use sqlx::postgres::PgRow;
use sqlx::{FromRow, Row};

use super::{Database, ToSql, id, moment};

pub struct Afk {
    pub user: UserId,
    pub status: String,
    pub since: Timestamp,
}

impl FromRow<'_, PgRow> for Afk {
    fn from_row(row: &PgRow) -> sqlx::Result<Self> {
        Ok(Self { user: id(row, "user_id")?, status: row.try_get("status")?, since: moment(row, "since")? })
    }
}

impl Database {
    pub async fn set_afk(&self, guild: GuildId, user: UserId, status: &str) -> sqlx::Result<()> {
        sqlx::query(
            "insert into afk (guild_id, user_id, status) values ($1, $2, $3)
             on conflict (guild_id, user_id) do update set status = excluded.status, since = now()",
        )
        .bind(guild.sql())
        .bind(user.sql())
        .bind(status)
        .execute(&self.0)
        .await?;
        Ok(())
    }

    /// Returns whether the member was AFK.
    pub async fn clear_afk(&self, guild: GuildId, user: UserId) -> sqlx::Result<bool> {
        let deleted = sqlx::query("delete from afk where guild_id = $1 and user_id = $2")
            .bind(guild.sql())
            .bind(user.sql())
            .execute(&self.0)
            .await?;
        Ok(deleted.rows_affected() > 0)
    }

    /// Those of the users who are AFK.
    pub async fn afk_among(&self, guild: GuildId, users: &[UserId]) -> sqlx::Result<Vec<Afk>> {
        let users: Vec<_> = users.iter().map(|user| user.sql()).collect();
        sqlx::query_as("select user_id, status, since from afk where guild_id = $1 and user_id = any($2)")
            .bind(guild.sql())
            .bind(users)
            .fetch_all(&self.0)
            .await
    }
}
