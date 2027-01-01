use std::time::Duration;

use kido::model::{GuildId, Timestamp, UserId};
use sqlx::postgres::PgRow;
use sqlx::{FromRow, Row};

use super::{Database, ToSql, id, moment, optional_moment, seconds};

#[derive(Clone, Copy, Debug, PartialEq, Eq, sqlx::Type)]
#[sqlx(type_name = "case_kind", rename_all = "lowercase")]
pub enum CaseKind {
    Ban,
    Unban,
    Kick,
    Timeout,
    Untimeout,
    Warn,
}

/// Something a moderator did, under a number that counts up in each server.
#[derive(Clone, Debug)]
pub struct Case {
    pub number: i32,
    pub kind: CaseKind,
    pub target: UserId,
    pub moderator: UserId,
    pub reason: Option<String>,
    pub created_at: Timestamp,
    pub expires_at: Option<Timestamp>,
    pub removed_at: Option<Timestamp>,
}

impl FromRow<'_, PgRow> for Case {
    fn from_row(row: &PgRow) -> sqlx::Result<Self> {
        Ok(Self {
            number: row.try_get("number")?,
            kind: row.try_get("kind")?,
            target: id(row, "target_id")?,
            moderator: id(row, "moderator_id")?,
            reason: row.try_get("reason")?,
            created_at: moment(row, "created_at")?,
            expires_at: optional_moment(row, "expires_at")?,
            removed_at: optional_moment(row, "removed_at")?,
        })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct NewCase<'a> {
    pub guild: GuildId,
    pub kind: CaseKind,
    pub target: UserId,
    pub moderator: UserId,
    pub reason: Option<&'a str>,
    /// How long a timeout or temporary ban lasts.
    pub lasts: Option<Duration>,
}

/// A temporary ban that is over.
#[derive(Clone, Copy, Debug)]
pub struct ExpiredBan {
    pub guild: GuildId,
    pub user: UserId,
    pub case: i32,
}

impl FromRow<'_, PgRow> for ExpiredBan {
    fn from_row(row: &PgRow) -> sqlx::Result<Self> {
        Ok(Self { guild: id(row, "guild_id")?, user: id(row, "user_id")?, case: row.try_get("case_number")? })
    }
}

impl Database {
    /// Saves a case under the next number of its server. A temporary ban is scheduled to end, and any other
    /// ban or unban cancels what was scheduled.
    pub async fn create_case(&self, new: NewCase<'_>) -> sqlx::Result<Case> {
        let mut transaction = self.0.begin().await?;
        let case: Case = sqlx::query_as(
            "with counter as (
                 insert into case_counters (guild_id, last_number) values ($1, 1)
                 on conflict (guild_id) do update set last_number = case_counters.last_number + 1
                 returning last_number
             )
             insert into cases (guild_id, number, kind, target_id, moderator_id, reason, expires_at)
             select $1, last_number, $2, $3, $4, $5, now() + make_interval(secs => $6) from counter
             returning *",
        )
        .bind(new.guild.sql())
        .bind(new.kind)
        .bind(new.target.sql())
        .bind(new.moderator.sql())
        .bind(new.reason)
        .bind(new.lasts.map(seconds))
        .fetch_one(&mut *transaction)
        .await?;

        if matches!(new.kind, CaseKind::Ban | CaseKind::Unban) {
            sqlx::query("delete from temporary_bans where guild_id = $1 and user_id = $2")
                .bind(new.guild.sql())
                .bind(new.target.sql())
                .execute(&mut *transaction)
                .await?;
        }
        if new.kind == CaseKind::Ban && new.lasts.is_some() {
            sqlx::query(
                "insert into temporary_bans (guild_id, user_id, case_number, expires_at)
                 select guild_id, target_id, number, expires_at from cases where guild_id = $1 and number = $2",
            )
            .bind(new.guild.sql())
            .bind(case.number)
            .execute(&mut *transaction)
            .await?;
        }
        transaction.commit().await?;
        Ok(case)
    }

    pub async fn case(&self, guild: GuildId, number: i32) -> sqlx::Result<Option<Case>> {
        sqlx::query_as("select * from cases where guild_id = $1 and number = $2")
            .bind(guild.sql())
            .bind(number)
            .fetch_optional(&self.0)
            .await
    }

    /// A page of a member's cases, newest first, and how many there are. With `only_warnings`, the other
    /// cases and removed warnings are left out.
    pub async fn cases_of(
        &self,
        guild: GuildId,
        target: UserId,
        only_warnings: bool,
        (limit, offset): (i64, i64),
    ) -> sqlx::Result<(Vec<Case>, i64)> {
        let total = sqlx::query_scalar(
            "select count(*) from cases
             where guild_id = $1 and target_id = $2 and (not $3 or (kind = 'warn' and removed_at is null))",
        )
        .bind(guild.sql())
        .bind(target.sql())
        .bind(only_warnings)
        .fetch_one(&self.0)
        .await?;
        let cases = sqlx::query_as(
            "select * from cases
             where guild_id = $1 and target_id = $2 and (not $3 or (kind = 'warn' and removed_at is null))
             order by number desc limit $4 offset $5",
        )
        .bind(guild.sql())
        .bind(target.sql())
        .bind(only_warnings)
        .bind(limit)
        .bind(offset)
        .fetch_all(&self.0)
        .await?;
        Ok((cases, total))
    }

    pub async fn set_case_reason(&self, guild: GuildId, number: i32, reason: &str) -> sqlx::Result<()> {
        sqlx::query("update cases set reason = $3 where guild_id = $1 and number = $2")
            .bind(guild.sql())
            .bind(number)
            .bind(reason)
            .execute(&self.0)
            .await?;
        Ok(())
    }

    /// Returns whether there was such a warning that had not been removed yet.
    pub async fn remove_warning(&self, guild: GuildId, number: i32) -> sqlx::Result<bool> {
        let removed = sqlx::query(
            "update cases set removed_at = now()
             where guild_id = $1 and number = $2 and kind = 'warn' and removed_at is null",
        )
        .bind(guild.sql())
        .bind(number)
        .execute(&self.0)
        .await?;
        Ok(removed.rows_affected() > 0)
    }

    pub async fn expired_bans(&self) -> sqlx::Result<Vec<ExpiredBan>> {
        sqlx::query_as(
            "select guild_id, user_id, case_number from temporary_bans where expires_at <= now()
             order by expires_at limit 50",
        )
        .fetch_all(&self.0)
        .await
    }

    pub async fn postpone_unban(&self, ban: ExpiredBan, wait: Duration) -> sqlx::Result<()> {
        sqlx::query(
            "update temporary_bans set expires_at = now() + make_interval(secs => $3)
             where guild_id = $1 and user_id = $2",
        )
        .bind(ban.guild.sql())
        .bind(ban.user.sql())
        .bind(seconds(wait))
        .execute(&self.0)
        .await?;
        Ok(())
    }

    /// Lets a temporary ban last forever, because somebody else lifted it or the bot cannot.
    pub async fn forget_temporary_ban(&self, guild: GuildId, user: UserId) -> sqlx::Result<()> {
        sqlx::query("delete from temporary_bans where guild_id = $1 and user_id = $2")
            .bind(guild.sql())
            .bind(user.sql())
            .execute(&self.0)
            .await?;
        Ok(())
    }
}
