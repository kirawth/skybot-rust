//! `/settings`, everything that is set up in a server at a glance.

use kido::prelude::*;

use crate::app::App;
use crate::features::{autoroles, logs};
use crate::permissions::guild_id;
use crate::ui::{self, BLUE};

/// Show how SkyBot is set up in this server
#[derive(Command)]
#[command(name = "settings", permissions = Permissions::MANAGE_GUILD, contexts(Guild))]
pub struct Settings;

impl Run<App> for Settings {
    async fn run(self, ctx: Context<App>) -> kido::Result {
        let (guild, database) = (guild_id(&ctx)?, &ctx.state().database);
        let (log, tickets, welcome, roles) = tokio::try_join!(
            database.log_settings(guild),
            database.ticket_settings(guild),
            database.welcome_settings(guild),
            database.autoroles(guild),
        )?;

        let tickets = match tickets {
            Some(settings) => {
                let transcripts = settings.transcripts.map_or("nowhere".to_owned(), ChannelId::mention);
                let (category, staff) = (settings.category.mention(), settings.staff_role.mention());
                format!("Opened in {category}, answered by {staff}. Transcripts go to {transcripts}.")
            }
            None => "Not set up. Start with `/ticket setup`.".to_owned(),
        };
        let welcome = match welcome {
            Some(settings) => format!("New members are welcomed in {}.", settings.channel.mention()),
            None => "Off. Turn them on with `/welcome set`.".to_owned(),
        };
        let card = ui::card(BLUE, "Settings")
            .child(format!("**Logging**\n{}", logs::describe(log.as_ref())))
            .child(format!("**Tickets**\n{tickets}"))
            .child(format!("**Welcome messages**\n{welcome}"))
            .child(format!("**Autoroles**\n{}", autoroles::describe(&roles)));
        ctx.reply(ui::message(card).ephemeral()).await?;
        Ok(())
    }
}
