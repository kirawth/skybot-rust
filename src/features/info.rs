//! About people, the server and the bot itself.

use kido::model::query::GetGuildQuery;
use kido::prelude::*;

use crate::app::{App, GuildName};
use crate::permissions::{Target, guild_id};
use crate::ui::{self, BLUE};

const MAX_ROLES: usize = 20;
const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");

/// Check the bot's connection to Discord
#[derive(Command)]
#[command(name = "ping", contexts(Guild))]
pub struct Ping;

impl Run<App> for Ping {
    async fn run(self, ctx: Context<App>) -> kido::Result {
        let shards = ctx.client().shards();
        let shard = ctx.guild_id().and_then(|guild| shards.get(shards.of_guild(guild)));
        // There is nothing to report until Discord has answered the first heartbeat.
        let text = match shard.and_then(|shard| shard.latency) {
            Some(latency) => format!("Pong. {} ms to Discord.", latency.as_millis()),
            None => "Pong.".to_owned(),
        };
        ctx.reply(ui::line(BLUE, text)).await?;
        Ok(())
    }
}

/// About SkyBot
#[derive(Command)]
#[command(name = "about", contexts(Guild))]
pub struct About;

impl Run<App> for About {
    async fn run(self, ctx: Context<App>) -> kido::Result {
        let servers = ctx.cache().count::<GuildName>().await;
        let about = format!(
            "**Version** {}\n**Started** {}\n**Servers** {servers}",
            env!("CARGO_PKG_VERSION"),
            ui::relative(ctx.state().started_at),
        );
        let card = ui::card(BLUE, "SkyBot")
            .child(
                "Moderation, logging, tickets and everyday server tasks. Open source, and hosted by whoever runs it.",
            )
            .child(about)
            .child(ActionRow::new([
                Button::link(REPOSITORY, "Source"),
                Button::link("https://kido.h4sib.pro", "Built with Kido"),
                Button::link("https://h4sib.pro", "Author"),
            ]));
        ctx.reply(ui::message(card)).await?;
        Ok(())
    }
}

/// Show someone's avatar
#[derive(Command)]
#[command(name = "avatar", contexts(Guild))]
pub struct Avatar {
    /// Whose avatar (default: yours)
    user: Option<User>,
}

impl Run<App> for Avatar {
    async fn run(self, ctx: Context<App>) -> kido::Result {
        let user = self.user.as_ref().unwrap_or(ctx.user());
        let url = format!("{}?size=1024", user.avatar_url());
        let picture = GalleryItem::new(url.as_str()).description(format!("Avatar of {}", user.username));
        let card = ui::card(BLUE, &ui::escape(user.display_name()))
            .child(MediaGallery::new([picture]))
            .child(ActionRow::new([Button::link(url, "Open")]));
        ctx.reply(ui::message(card)).await?;
        Ok(())
    }
}

/// Show details about a user
#[derive(Command)]
#[command(name = "userinfo", contexts(Guild))]
pub struct UserInfo {
    /// Who to look up (default: you)
    user: Option<Target>,
}

impl Run<App> for UserInfo {
    async fn run(self, ctx: Context<App>) -> kido::Result {
        let card = match &self.user {
            Some(target) => describe(&target.user, target.member.as_ref()),
            None => describe(ctx.user(), ctx.member()),
        };
        ctx.reply(ui::message(card)).await?;
        Ok(())
    }
}

/// The same with a right click on a user.
#[derive(Command)]
#[command(name = "User info", contexts(Guild))]
pub struct UserInfoMenu(User);

impl Run<App> for UserInfoMenu {
    async fn run(self, ctx: Context<App>) -> kido::Result {
        let member = ctx.interaction().and_then(|interaction| match &interaction.data {
            InteractionData::Command(data) => data.resolved.member(self.0.id),
            _ => None,
        });
        ctx.reply(ui::message(describe(&self.0, member.as_ref())).ephemeral()).await?;
        Ok(())
    }
}

fn describe(user: &User, member: Option<&Member>) -> Container {
    let mut lines = vec![
        format!("**User** {} ({})", user.mention(), ui::escape(&user.username)),
        format!("**ID** {}", user.id),
        format!("**Account created** {}", ui::relative(user.id.created_at())),
    ];
    if let Some(member) = member {
        if let Some(joined) = member.joined_at {
            lines.push(format!("**Joined** {}", ui::relative(joined)));
        }
        let mut roles: Vec<_> = member.roles.iter().take(MAX_ROLES).map(|role| role.mention()).collect();
        if member.roles.len() > MAX_ROLES {
            roles.push(format!("and {} more", member.roles.len() - MAX_ROLES));
        }
        let roles = if roles.is_empty() { "none".to_owned() } else { roles.join(", ") };
        lines.push(format!("**Roles** {roles}"));
    }
    if user.bot {
        lines.push("This is a bot.".to_owned());
    }
    let avatar = Thumbnail::new(user.avatar_url()).description(format!("Avatar of {}", user.username));
    ui::card(BLUE, &ui::escape(user.display_name())).child(Section::new(lines.join("\n"), avatar))
}

/// Show details about this server
#[derive(Command)]
#[command(name = "serverinfo", contexts(Guild))]
pub struct ServerInfo;

impl Run<App> for ServerInfo {
    async fn run(self, ctx: Context<App>) -> kido::Result {
        let (id, http) = (guild_id(&ctx)?, ctx.http());
        let guild = http.get_guild(id).query(GetGuildQuery::new().with_counts(true));
        let (guild, channels) = tokio::try_join!(guild, http.list_guild_channels(id))?;
        let about = format!(
            "**Owner** {}\n**Created** {}\n**Members** about {}\n**Channels** {}\n**Roles** {}\n**ID** {id}",
            guild.owner_id.mention(),
            ui::relative(id.created_at()),
            guild.approximate_member_count.unwrap_or_default(),
            channels.len(),
            guild.roles.len(),
        );
        let card = ui::card(BLUE, &ui::escape(&guild.name));
        let card = match guild.icon_url() {
            Some(icon) => card.child(Section::new(about, Thumbnail::new(icon).description("Icon of the server"))),
            None => card.child(about),
        };
        ctx.reply(ui::message(card)).await?;
        Ok(())
    }
}
