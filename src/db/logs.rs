use kido::model::{ChannelId, GuildId};
use kido::prelude::Choice;
use sqlx::postgres::PgRow;
use sqlx::{FromRow, Row};

use super::{Database, ToSql, id};

/// What a log entry is about. Each server chooses which ones it wants.
#[derive(Clone, Copy, Debug, PartialEq, Eq, sqlx::Type, Choice)]
#[sqlx(type_name = "log_topic", rename_all = "lowercase")]
pub enum LogTopic {
    Messages,
    Members,
    Server,
    Moderation,
    Tickets,
}

impl LogTopic {
    pub const ALL: [Self; 5] = [Self::Messages, Self::Members, Self::Server, Self::Moderation, Self::Tickets];
}

pub struct LogSettings {
    pub channel: ChannelId,
    pub topics: Vec<LogTopic>,
}

impl FromRow<'_, PgRow> for LogSettings {
    fn from_row(row: &PgRow) -> sqlx::Result<Self> {
        Ok(Self { channel: id(row, "channel_id")?, topics: row.try_get("topics")? })
    }
}

impl Database {
    pub async fn log_settings(&self, guild: GuildId) -> sqlx::Result<Option<LogSettings>> {
        sqlx::query_as("select channel_id, topics from log_settings where guild_id = $1")
            .bind(guild.sql())
            .fetch_optional(&self.0)
            .await
    }

    pub async fn set_log_channel(&self, guild: GuildId, channel: ChannelId) -> sqlx::Result<()> {
        sqlx::query(
            "insert into log_settings (guild_id, channel_id) values ($1, $2)
             on conflict (guild_id) do update set channel_id = excluded.channel_id",
        )
        .bind(guild.sql())
        .bind(channel.sql())
        .execute(&self.0)
        .await?;
        Ok(())
    }

    /// Returns whether logging was on.
    pub async fn set_log_topics(&self, guild: GuildId, topics: &[LogTopic]) -> sqlx::Result<bool> {
        let updated = sqlx::query("update log_settings set topics = $2 where guild_id = $1")
            .bind(guild.sql())
            .bind(topics)
            .execute(&self.0)
            .await?;
        Ok(updated.rows_affected() > 0)
    }

    /// Returns whether logging was on.
    pub async fn clear_log_settings(&self, guild: GuildId) -> sqlx::Result<bool> {
        let deleted =
            sqlx::query("delete from log_settings where guild_id = $1").bind(guild.sql()).execute(&self.0).await?;
        Ok(deleted.rows_affected() > 0)
    }
}
