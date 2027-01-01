//! Work that the clock starts: reminders and the end of temporary bans.

use std::time::Duration;

use kido::client::Client;
use tokio::time::MissedTickBehavior;

use crate::app::App;
use crate::features::{moderation, reminders};

const CHECK_EVERY: Duration = Duration::from_secs(5);

/// Runs until the bot stops. One round ends before the next one starts, so nothing is sent twice.
pub async fn run(client: Client<App>) {
    let mut clock = tokio::time::interval(CHECK_EVERY);
    clock.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            _ = clock.tick() => {}
            () = client.stopping() => return,
        }
        if let Err(error) = reminders::deliver(&client).await {
            tracing::warn!(%error, "could not check the reminders");
        }
        if let Err(error) = moderation::lift_expired_bans(&client).await {
            tracing::warn!(%error, "could not check the temporary bans");
        }
    }
}
