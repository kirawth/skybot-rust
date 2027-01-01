//! Tells people who mention somebody that they are away.

use std::sync::Arc;

use kido::client::ClientBuilder;
use kido::prelude::*;

use crate::app::App;
use crate::permissions::guild_id;
use crate::ui::{self, BLUE};

const MAX_SHOWN: usize = 5;

pub fn install(bot: ClientBuilder<App>) -> ClientBuilder<App> {
    bot.event(message_sent)
}

/// Tell people you are away until your next message
#[derive(Command)]
#[command(name = "afk", contexts(Guild))]
pub struct SetAfk {
    /// What people see when they mention you
    #[option(max_length = 200)]
    status: Option<String>,
}

impl Run<App> for SetAfk {
    async fn run(self, ctx: Context<App>) -> kido::Result {
        let status = self.status.as_deref().unwrap_or("Away");
        ctx.state().database.set_afk(guild_id(&ctx)?, ctx.user().id, status).await?;
        ctx.reply(ui::success("You are AFK. Your next message here clears it.")).await?;
        Ok(())
    }
}

async fn message_sent(client: Client<App>, message: Arc<MessageCreate>) -> kido::Result {
    let Some(guild) = message.guild_id.filter(|_| !message.author.bot) else { return Ok(()) };
    let database = &client.state().database;

    let mut lines = Vec::new();
    if database.clear_afk(guild, message.author.id).await? {
        lines.push("Welcome back. Your AFK status is cleared.".to_owned());
    }
    if !message.mentions.is_empty() {
        let mentioned: Vec<_> = message.mentions.iter().map(|user| user.id).collect();
        for afk in database.afk_among(guild, &mentioned).await? {
            lines.push(format!("{} is AFK since {}: {}", afk.user.mention(), ui::relative(afk.since), afk.status));
        }
    }
    if !lines.is_empty() {
        lines.truncate(MAX_SHOWN);
        let reply = ui::line(BLUE, lines.join("\n")).reply_to(message.id);
        client.http().create_message(message.channel_id, reply).await?;
    }
    Ok(())
}
