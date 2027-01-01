use kido::model::{ChannelId, GuildId};
use sqlx::postgres::PgRow;
use sqlx::{FromRow, Row};

use super::{Database, ToSql, id};

pub struct WelcomeSettings {
    pub channel: ChannelId,
    pub message: String,
}

impl FromRow<'_, PgRow> for WelcomeSettings {
    fn from_row(row: &PgRow) -> sqlx::Result<Self> {
        Ok(Self { channel: id(row, "channel_id")?, message: row.try_get("message")? })
    }
}

impl Database {
    pub async fn welcome_settings(&self, guild: GuildId) -> sqlx::Result<Option<WelcomeSettings>> {
        sqlx::query_as("select channel_id, message from welcome_settings where guild_id = $1")
            .bind(guild.sql())
            .fetch_optional(&self.0)
            .await
    }

    pub async fn save_welcome(&self, guild: GuildId, channel: ChannelId, message: &str) -> sqlx::Result<()> {
        sqlx::query(
            "insert into welcome_settings (guild_id, channel_id, message) values ($1, $2, $3)
             on conflict (guild_id) do update set channel_id = excluded.channel_id, message = excluded.message",
        )
        .bind(guild.sql())
        .bind(channel.sql())
        .bind(message)
        .execute(&self.0)
        .await?;
        Ok(())
    }

    /// Returns whether welcome messages were on.
    pub async fn clear_welcome(&self, guild: GuildId) -> sqlx::Result<bool> {
        let deleted =
            sqlx::query("delete from welcome_settings where guild_id = $1").bind(guild.sql()).execute(&self.0).await?;
        Ok(deleted.rows_affected() > 0)
    }
}
