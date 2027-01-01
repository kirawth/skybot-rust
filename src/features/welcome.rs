//! Greets new members.

use std::sync::Arc;

use kido::client::ClientBuilder;
use kido::model::body::AllowedMentions;
use kido::model::query::GetGuildQuery;
use kido::prelude::*;

use crate::app::App;
use crate::error::refuse;
use crate::permissions::{TALK, guild_id, require_bot_access};
use crate::ui::{self, GREEN};

const MAX_TEXT: usize = 3500;

pub fn install(bot: ClientBuilder<App>) -> ClientBuilder<App> {
    bot.event(member_joined)
}

async fn member_joined(client: Client<App>, member: Arc<GuildMemberAdd>) -> kido::Result {
    if let (Some(guild), Some(user)) = (member.guild_id, &member.user) {
        greet(&client, guild, user).await?;
    }
    Ok(())
}

/// Returns the channel of the greeting, or `None` if welcome messages are off.
async fn greet(client: &Client<App>, guild: GuildId, user: &User) -> kido::Result<Option<ChannelId>> {
    let Some(settings) = client.state().database.welcome_settings(guild).await? else { return Ok(None) };
    let guild = client.http().get_guild(guild).query(GetGuildQuery::new().with_counts(true)).await?;
    let text = render(&settings.message, user, &guild);
    let card = Container::new()
        .accent_color(GREEN)
        .child(Section::new(text, Thumbnail::new(user.avatar_url()).description("Avatar of the new member")));
    let message = ui::message(card).allowed_mentions(AllowedMentions::users([user.id]));
    client.http().create_message(settings.channel, message).await?;
    Ok(Some(settings.channel))
}

/// Fills in the placeholders in one pass, so that a member called "{server}" cannot bring in another one.
fn render(template: &str, user: &User, guild: &Guild) -> String {
    let mut text = String::with_capacity(template.len());
    let mut rest = template;
    while let Some((before, after)) = rest.split_once('{') {
        text += before;
        let value = after.split_once('}').and_then(|(name, after)| {
            let value = match name {
                "user" => user.mention(),
                "username" => ui::escape(&user.username),
                "server" => ui::escape(&guild.name),
                "count" => guild.approximate_member_count.unwrap_or_default().to_string(),
                _ => return None,
            };
            Some((value, after))
        });
        match value {
            Some((value, after)) => {
                text += &value;
                rest = after;
            }
            None => {
                text.push('{');
                rest = after;
            }
        }
    }
    text += rest;
    ui::truncate(&text, MAX_TEXT)
}

/// Welcome new members
#[derive(Command)]
#[command(name = "welcome", permissions = Permissions::MANAGE_GUILD, contexts(Guild))]
pub enum Welcome {
    Set(SetWelcome),
    Disable(Disable),
    Test(Test),
}

/// Choose the welcome channel and message
#[derive(Command)]
#[command(name = "set")]
pub struct SetWelcome {
    /// Where to welcome new members
    #[option(channel_types(GuildText, GuildAnnouncement))]
    channel: ChannelId,
    /// The text. You can use {user}, {username}, {server}, {count} and \n for a new line
    #[option(max_length = 1500)]
    message: String,
}

impl Run<App> for SetWelcome {
    async fn run(self, ctx: Context<App>) -> kido::Result {
        require_bot_access(ctx.client(), self.channel, TALK).await?;
        let message = self.message.replace("\\n", "\n");
        ctx.state().database.save_welcome(guild_id(&ctx)?, self.channel, &message).await?;
        let text = format!(
            "New members will be welcomed in {}. See how it looks with `/welcome test`.",
            self.channel.mention()
        );
        ctx.reply(ui::success(text)).await?;
        Ok(())
    }
}

/// Stop welcoming new members
#[derive(Command)]
#[command(name = "disable")]
pub struct Disable;

impl Run<App> for Disable {
    async fn run(self, ctx: Context<App>) -> kido::Result {
        if !ctx.state().database.clear_welcome(guild_id(&ctx)?).await? {
            return refuse("Welcome messages are already off.");
        }
        ctx.reply(ui::success("Welcome messages are off.")).await?;
        Ok(())
    }
}

/// Post the welcome message as if you had just joined
#[derive(Command)]
#[command(name = "test")]
pub struct Test;

impl Run<App> for Test {
    async fn run(self, ctx: Context<App>) -> kido::Result {
        let Some(channel) = greet(ctx.client(), guild_id(&ctx)?, ctx.user()).await? else {
            return refuse("Set a message first with `/welcome set`.");
        };
        ctx.reply(ui::success(format!("Posted a test message in {}.", channel.mention()))).await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placeholders_are_filled_in_once() {
        let (mut user, mut guild) = (User::default(), Guild::default());
        (user.id, user.username) = (5.into(), "{server}".to_owned());
        (guild.name, guild.approximate_member_count) = ("Karakura".to_owned(), Some(42));
        let render = |template| render(template, &user, &guild);
        assert_eq!(render("{user} is {count} in {server}"), "<@5> is 42 in Karakura");
        assert_eq!(render("Hi {username}"), "Hi {server}");
        assert_eq!(render("{ {nobody} {user"), "{ {nobody} {user");
        assert_eq!(render("{{user}}"), "{<@5>}");
    }
}
