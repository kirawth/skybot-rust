use kido::model::{ChannelId, GuildId, RoleId, UserId};
use sqlx::postgres::PgRow;
use sqlx::{FromRow, Row};

use super::{Database, ToSql, id, optional_id};

#[derive(Clone, Debug)]
pub struct Ticket {
    pub id: i64,
    pub opener: UserId,
    /// `None` while the channel is being created.
    pub channel: Option<ChannelId>,
    pub subject: String,
    pub claimed_by: Option<UserId>,
}

impl FromRow<'_, PgRow> for Ticket {
    fn from_row(row: &PgRow) -> sqlx::Result<Self> {
        Ok(Self {
            id: row.try_get("id")?,
            opener: id(row, "opener_id")?,
            channel: optional_id(row, "channel_id")?,
            subject: row.try_get("subject")?,
            claimed_by: optional_id(row, "claimed_by")?,
        })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct TicketSettings {
    pub category: ChannelId,
    pub staff_role: RoleId,
    pub transcripts: Option<ChannelId>,
}

impl FromRow<'_, PgRow> for TicketSettings {
    fn from_row(row: &PgRow) -> sqlx::Result<Self> {
        Ok(Self {
            category: id(row, "category_id")?,
            staff_role: id(row, "staff_role_id")?,
            transcripts: optional_id(row, "transcript_channel_id")?,
        })
    }
}

impl Database {
    pub async fn ticket_settings(&self, guild: GuildId) -> sqlx::Result<Option<TicketSettings>> {
        sqlx::query_as("select * from ticket_settings where guild_id = $1")
            .bind(guild.sql())
            .fetch_optional(&self.0)
            .await
    }

    pub async fn save_ticket_settings(&self, guild: GuildId, settings: TicketSettings) -> sqlx::Result<()> {
        sqlx::query(
            "insert into ticket_settings (guild_id, category_id, staff_role_id, transcript_channel_id)
             values ($1, $2, $3, $4)
             on conflict (guild_id) do update set category_id = excluded.category_id,
                 staff_role_id = excluded.staff_role_id, transcript_channel_id = excluded.transcript_channel_id",
        )
        .bind(guild.sql())
        .bind(settings.category.sql())
        .bind(settings.staff_role.sql())
        .bind(settings.transcripts.map(ToSql::sql))
        .execute(&self.0)
        .await?;
        Ok(())
    }

    /// Returns `None` if the member already has an open ticket. The unique index decides, so a double click
    /// cannot open two.
    pub async fn reserve_ticket(&self, guild: GuildId, opener: UserId, subject: &str) -> sqlx::Result<Option<i64>> {
        sqlx::query_scalar(
            "insert into tickets (guild_id, opener_id, subject) values ($1, $2, $3)
             on conflict (guild_id, opener_id) where closed_at is null do nothing returning id",
        )
        .bind(guild.sql())
        .bind(opener.sql())
        .bind(subject)
        .fetch_optional(&self.0)
        .await
    }

    pub async fn release_ticket(&self, id: i64) -> sqlx::Result<()> {
        sqlx::query("delete from tickets where id = $1").bind(id).execute(&self.0).await?;
        Ok(())
    }

    /// Drops reservations that were left behind when the bot stopped while it created a channel.
    pub async fn release_unfinished_tickets(&self) -> sqlx::Result<()> {
        sqlx::query("delete from tickets where channel_id is null").execute(&self.0).await?;
        Ok(())
    }

    pub async fn set_ticket_channel(&self, id: i64, channel: ChannelId) -> sqlx::Result<()> {
        sqlx::query("update tickets set channel_id = $2 where id = $1")
            .bind(id)
            .bind(channel.sql())
            .execute(&self.0)
            .await?;
        Ok(())
    }

    pub async fn open_ticket_of(&self, guild: GuildId, opener: UserId) -> sqlx::Result<Option<Ticket>> {
        sqlx::query_as("select * from tickets where guild_id = $1 and opener_id = $2 and closed_at is null")
            .bind(guild.sql())
            .bind(opener.sql())
            .fetch_optional(&self.0)
            .await
    }

    pub async fn open_ticket_in(&self, channel: ChannelId) -> sqlx::Result<Option<Ticket>> {
        sqlx::query_as("select * from tickets where channel_id = $1 and closed_at is null")
            .bind(channel.sql())
            .fetch_optional(&self.0)
            .await
    }

    /// Returns whether nobody had claimed the ticket yet.
    pub async fn claim_ticket(&self, id: i64, staff: UserId) -> sqlx::Result<bool> {
        let claimed = sqlx::query("update tickets set claimed_by = $2 where id = $1 and claimed_by is null")
            .bind(id)
            .bind(staff.sql())
            .execute(&self.0)
            .await?;
        Ok(claimed.rows_affected() > 0)
    }

    pub async fn close_ticket_in(&self, channel: ChannelId) -> sqlx::Result<()> {
        sqlx::query("update tickets set closed_at = now() where channel_id = $1 and closed_at is null")
            .bind(channel.sql())
            .execute(&self.0)
            .await?;
        Ok(())
    }
}
