use std::time::Duration;

use kido::model::{ChannelId, Timestamp, UserId};
use sqlx::postgres::PgRow;
use sqlx::{FromRow, Row};

use super::{Database, ToSql, id, moment, seconds};

#[derive(Clone, Debug)]
pub struct Reminder {
    pub id: i64,
    pub user: UserId,
    pub channel: ChannelId,
    pub text: String,
    pub created_at: Timestamp,
    pub due_at: Timestamp,
}

impl FromRow<'_, PgRow> for Reminder {
    fn from_row(row: &PgRow) -> sqlx::Result<Self> {
        Ok(Self {
            id: row.try_get("id")?,
            user: id(row, "user_id")?,
            channel: id(row, "channel_id")?,
            text: row.try_get("text")?,
            created_at: moment(row, "created_at")?,
            due_at: moment(row, "due_at")?,
        })
    }
}

impl Database {
    /// Saves a reminder. Returns `None` if the user already has `limit` of them.
    pub async fn create_reminder(
        &self,
        user: UserId,
        channel: ChannelId,
        text: &str,
        wait: Duration,
        limit: i64,
    ) -> sqlx::Result<Option<Reminder>> {
        sqlx::query_as(
            "insert into reminders (user_id, channel_id, text, due_at)
             select $1, $2, $3, now() + make_interval(secs => $4)
             where (select count(*) from reminders where user_id = $1 and delivered_at is null) < $5
             returning *",
        )
        .bind(user.sql())
        .bind(channel.sql())
        .bind(text)
        .bind(seconds(wait))
        .bind(limit)
        .fetch_optional(&self.0)
        .await
    }

    pub async fn reminders(&self, user: UserId) -> sqlx::Result<Vec<Reminder>> {
        sqlx::query_as("select * from reminders where user_id = $1 and delivered_at is null order by due_at")
            .bind(user.sql())
            .fetch_all(&self.0)
            .await
    }

    /// Returns whether the user had a reminder with this ID.
    pub async fn delete_reminder(&self, id: i64, user: UserId) -> sqlx::Result<bool> {
        let deleted = sqlx::query("delete from reminders where id = $1 and user_id = $2 and delivered_at is null")
            .bind(id)
            .bind(user.sql())
            .execute(&self.0)
            .await?;
        Ok(deleted.rows_affected() > 0)
    }

    pub async fn due_reminders(&self) -> sqlx::Result<Vec<Reminder>> {
        sqlx::query_as(
            "select * from reminders where delivered_at is null and due_at <= now() order by due_at limit 50",
        )
        .fetch_all(&self.0)
        .await
    }

    pub async fn mark_delivered(&self, id: i64) -> sqlx::Result<()> {
        sqlx::query("update reminders set delivered_at = now() where id = $1").bind(id).execute(&self.0).await?;
        Ok(())
    }

    /// Tries a reminder again later.
    pub async fn postpone_reminder(&self, id: i64, wait: Duration) -> sqlx::Result<()> {
        sqlx::query("update reminders set due_at = now() + make_interval(secs => $2) where id = $1")
            .bind(id)
            .bind(seconds(wait))
            .execute(&self.0)
            .await?;
        Ok(())
    }

    /// Schedules a delivered reminder again. Returns `None` if the user has no such reminder.
    pub async fn snooze_reminder(&self, id: i64, user: UserId, wait: Duration) -> sqlx::Result<Option<Reminder>> {
        sqlx::query_as(
            "update reminders set due_at = now() + make_interval(secs => $3), delivered_at = null
             where id = $1 and user_id = $2 and delivered_at is not null returning *",
        )
        .bind(id)
        .bind(user.sql())
        .bind(seconds(wait))
        .fetch_optional(&self.0)
        .await
    }

    /// Drops reminders that were delivered more than a day ago.
    pub async fn delete_old_reminders(&self) -> sqlx::Result<()> {
        sqlx::query("delete from reminders where delivered_at < now() - interval '1 day'").execute(&self.0).await?;
        Ok(())
    }
}
