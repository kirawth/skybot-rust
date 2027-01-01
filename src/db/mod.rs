//! Everything that is kept in PostgreSQL. Each file has the queries of one feature.

mod afk;
mod autoroles;
mod cases;
mod logs;
mod reminders;
mod tickets;
mod welcome;

use std::time::Duration;

use kido::model::{ChannelId, GuildId, RoleId, Timestamp, UserId};
use sqlx::postgres::{PgPoolOptions, PgRow};
use sqlx::{PgPool, Row};
use time::OffsetDateTime;

pub use afk::Afk;
pub use cases::{Case, CaseKind, ExpiredBan, NewCase};
pub use logs::{LogSettings, LogTopic};
pub use reminders::Reminder;
pub use tickets::{Ticket, TicketSettings};
pub use welcome::WelcomeSettings;

/// The bot's database.
#[derive(Clone, Debug)]
pub struct Database(PgPool);

impl Database {
    /// Connects and brings the tables up to date.
    pub async fn open(url: &str) -> Result<Self, sqlx::Error> {
        let pool = PgPoolOptions::new().acquire_timeout(Duration::from_secs(10)).connect(url).await?;
        sqlx::migrate!().run(&pool).await?;
        Ok(pool.into())
    }

    pub fn pool(&self) -> &PgPool {
        &self.0
    }
}

impl From<PgPool> for Database {
    fn from(pool: PgPool) -> Self {
        Self(pool)
    }
}

/// An ID as PostgreSQL stores it.
trait ToSql {
    fn sql(self) -> i64;
}

macro_rules! ids {
    ($($id:ty),*) => {$(
        impl ToSql for $id {
            fn sql(self) -> i64 {
                self.get().cast_signed()
            }
        }
    )*};
}

ids!(GuildId, UserId, ChannelId, RoleId);

/// Reads an ID from a column.
fn id<T: From<u64>>(row: &PgRow, column: &str) -> sqlx::Result<T> {
    Ok(row.try_get::<i64, _>(column)?.cast_unsigned().into())
}

/// Reads an ID from a column that may be null.
fn optional_id<T: From<u64>>(row: &PgRow, column: &str) -> sqlx::Result<Option<T>> {
    Ok(row.try_get::<Option<i64>, _>(column)?.map(|id| id.cast_unsigned().into()))
}

fn moment(row: &PgRow, column: &str) -> sqlx::Result<Timestamp> {
    Ok(Timestamp::from_secs(row.try_get::<OffsetDateTime, _>(column)?.unix_timestamp()))
}

fn optional_moment(row: &PgRow, column: &str) -> sqlx::Result<Option<Timestamp>> {
    let moment = row.try_get::<Option<OffsetDateTime>, _>(column)?;
    Ok(moment.map(|moment| Timestamp::from_secs(moment.unix_timestamp())))
}

/// A duration for `make_interval(secs => …)`.
fn seconds(duration: Duration) -> f64 {
    duration.as_secs_f64()
}
