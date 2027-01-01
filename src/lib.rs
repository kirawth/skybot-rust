//! SkyBot, a self-hosted Discord bot. `main.rs` only reads the settings and calls [`run`].

pub mod app;
pub mod config;
pub mod db;
pub mod duration;
pub mod error;
pub mod features;
pub mod jobs;
pub mod permissions;
pub mod ui;

use kido::cache::{Caching, InMemory, Policy};
use kido::client::ClientBuilder;
use kido::prelude::*;

use crate::app::{App, GuildName, RoleName};
use crate::config::Config;
use crate::db::Database;

const REMEMBERED_ROLES: usize = 50_000;

/// Runs the bot until it is told to stop.
pub async fn run(config: Config) -> kido::Result {
    let database = Database::open(&config.database_url)
        .await
        .map_err(|error| format!("Could not open the database. Check DATABASE_URL. {error}"))?;
    database.release_unfinished_tickets().await?;

    let bot = build(&config, database.clone()).start().await?;
    tracing::info!("SkyBot is online");
    let jobs = tokio::spawn(jobs::run(bot.client().clone()));
    let result = bot.run().await;

    // The jobs end with the bot. Waiting for them keeps a reminder from being sent without being marked.
    jobs.await?;
    database.pool().close().await;
    Ok(result?)
}

/// Puts the bot together.
pub fn build(config: &Config, database: Database) -> ClientBuilder<App> {
    let names = Caching::new(InMemory)
        .keep::<GuildName>(Policy::new())
        // Deleted roles stay, because the log wants their names.
        .keep::<RoleName>(Policy::new().limit(REMEMBERED_ROLES).keep_deleted());
    let pool = database.pool().clone();
    let bot = Client::builder(&*config.token)
        .state(App::new(database))
        .intents(Intents::MESSAGE_CONTENT)
        .cache(names)
        .on_error(error::report);
    let bot = match config.dev_guild {
        Some(guild) => bot.dev_guild(guild),
        None => bot,
    };
    features::console::install(features::install(bot), config, pool)
}
