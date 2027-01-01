//! gyo, the developer console for the people in `OWNER_IDS`.

use std::time::Duration;

use gyo::{Gyo, Mode, Output, SqlAdapter};
use kido::client::ClientBuilder;
use serde_json::Value;
use sqlx::{AssertSqlSafe, PgPool};

use crate::app::{App, GuildName};
use crate::config::Config;

/// Long enough for the reply to be sent, which happens after the mode has returned.
const REPLY_TIME: Duration = Duration::from_secs(1);

/// The console can read the database and change things on Discord, so without owners it is not even added.
pub fn install(bot: ClientBuilder<App>, config: &Config, pool: PgPool) -> ClientBuilder<App> {
    if config.owners.is_empty() {
        return bot;
    }
    // Only OWNER_IDS counts. gyo would otherwise also let in the application's owner and team.
    let console = Gyo::builder().application_owners(false).prefix("?").slash_command();
    let console = config.owners.iter().fold(console, |console, &owner| console.owner(owner));
    bot.plugin(console.secret(&*config.database_url).sql(ReadOnly(pool)).mode(servers()).mode(shutdown()).build())
}

fn servers() -> Mode<App> {
    Mode::new("servers", "List the servers the bot is in", |ctx| async move {
        let servers = ctx.client().cache().list::<GuildName>(()).await;
        let lines: Vec<_> = servers.iter().map(|(id, name)| format!("{id}  {}", name.0)).collect();
        Ok(Output::code(lines.join("\n")).status(format!("{} servers", servers.len())))
    })
}

fn shutdown() -> Mode<App> {
    Mode::new("shutdown", "Shut the bot down cleanly", |ctx| async move {
        let client = ctx.client().clone();
        tokio::spawn(async move {
            tokio::time::sleep(REPLY_TIME).await;
            client.stop();
        });
        Ok(Output::markdown("Shutting down."))
    })
    .once()
}

/// Lets the console look into the database, but not change it.
struct ReadOnly(PgPool);

impl SqlAdapter for ReadOnly {
    async fn query(&self, query: &str) -> kido::Result<Value> {
        let mut transaction = self.0.begin().await?;
        sqlx::raw_sql("set transaction read only; set local statement_timeout = '10s'")
            .execute(&mut *transaction)
            .await?;
        // PostgreSQL turns the rows into JSON. The query comes from an owner of the bot.
        let query = query.trim().trim_end_matches(';');
        let query = AssertSqlSafe(format!("select coalesce(jsonb_agg(result), '[]') from (\n{query}\n) result"));
        let rows = sqlx::query_scalar(query).fetch_one(&mut *transaction).await?;
        // Nothing was changed, so there is nothing to commit.
        transaction.rollback().await?;
        Ok(rows)
    }
}
