//! Writes what happens in a server into a channel, and `/logs` to set that up.

use std::sync::Arc;
use std::time::Duration;

use kido::client::ClientBuilder;
use kido::prelude::*;

use crate::app::{App, Removal, RoleName};
use crate::db::{LogSettings, LogTopic};
use crate::error::refuse;
use crate::permissions::{TALK, guild_id, require_bot_access};
use crate::ui::{self, AMBER, BLUE, GREEN, RED};

const MAX_QUOTE: usize = 1500;
/// Discord sends a ban and the leave that comes with it in no fixed order, so the ban gets time to arrive.
const BAN_GRACE: Duration = Duration::from_millis(1500);
/// How fresh an edit has to be to count as one if the old text is unknown.
const RECENT: Duration = Duration::from_secs(60);

pub fn install(bot: ClientBuilder<App>) -> ClientBuilder<App> {
    bot.component::<PickTopics>()
        .event(message_sent)
        .event(message_edited)
        .event(message_deleted)
        .event(messages_deleted)
        .event(member_joined)
        .event(member_left)
        .event(member_banned)
        .event(member_unbanned)
        .event(channel_created)
        .event(channel_deleted)
        .event(role_created)
        .event(role_deleted)
}

/// Writes an entry if the server wants to know about the topic.
///
/// What is logged has already happened, so a broken log channel is only worth a warning.
pub async fn write(client: &Client<App>, guild: GuildId, topic: LogTopic, entry: Container) {
    let settings = match client.state().database.log_settings(guild).await {
        Ok(Some(settings)) if settings.topics.contains(&topic) => settings,
        Ok(_) => return,
        Err(error) => return tracing::error!(%guild, %error, "could not read the log settings"),
    };
    if let Err(error) = client.http().create_message(settings.channel, ui::message(entry)).await {
        tracing::warn!(%guild, channel = %settings.channel, %error, "could not write to the log channel");
    }
}

/// Whether to log something about messages in a channel. The log itself is left out, or it would never end.
async fn wants_messages_of(client: &Client<App>, guild: GuildId, channel: ChannelId) -> kido::Result<bool> {
    let settings = client.state().database.log_settings(guild).await?;
    Ok(settings.is_some_and(|log| log.channel != channel && log.topics.contains(&LogTopic::Messages)))
}

fn person(user: &User) -> String {
    format!("{} ({})", user.mention(), ui::escape(&user.username))
}

fn quote_or_note(label: &str, content: Option<&str>) -> String {
    match content {
        None => format!("**{label}**\n-# Unknown, the message was too old."),
        Some("") => format!("**{label}**\n-# No text."),
        Some(content) => ui::quote(label, content, MAX_QUOTE),
    }
}

async fn message_sent(client: Client<App>, message: Arc<MessageCreate>) -> kido::Result {
    if message.guild_id.is_some() {
        client.state().history.remember(&message);
    }
    Ok(())
}

async fn message_edited(client: Client<App>, message: Arc<MessageUpdate>) -> kido::Result {
    let Some(guild) = message.guild_id else { return Ok(()) };
    let old = client.state().history.edit(message.id, &message.content);
    // Discord also sends this for link previews and pins, which leave the text as it is. Without the old
    // text, only the time of the edit tells them apart.
    let changed = match &old {
        Some(old) => **old != *message.content,
        None => message.edited_timestamp.is_some_and(|edited| edited + RECENT > Timestamp::now()),
    };
    if !changed || message.author.bot || !wants_messages_of(&client, guild, message.channel_id).await? {
        return Ok(());
    }
    let link = format!("https://discord.com/channels/{guild}/{}/{}", message.channel_id, message.id);
    let entry = ui::card(AMBER, "Message edited")
        .child(format!("**Author** {}\n**Channel** {}", person(&message.author), message.channel_id.mention()))
        .child(quote_or_note("Before", old.as_deref()))
        .child(quote_or_note("After", Some(&message.content)))
        .child(ActionRow::new([Button::link(link, "Go to message")]));
    write(&client, guild, LogTopic::Messages, entry).await;
    Ok(())
}

async fn message_deleted(client: Client<App>, message: Arc<MessageDelete>) -> kido::Result {
    let Some(guild) = message.guild_id else { return Ok(()) };
    let old = client.state().history.get(message.id);
    if old.as_ref().is_some_and(|old| old.by_bot) || !wants_messages_of(&client, guild, message.channel_id).await? {
        return Ok(());
    }
    let mut about = format!("**Channel** {}", message.channel_id.mention());
    if let Some(old) = &old {
        about = format!("**Author** {} ({})\n{about}", old.author.mention(), ui::escape(&old.name));
    }
    let content = old.as_ref().map(|old| &*old.content);
    let entry = ui::card(RED, "Message deleted").child(about).child(quote_or_note("Content", content));
    write(&client, guild, LogTopic::Messages, entry).await;
    Ok(())
}

async fn messages_deleted(client: Client<App>, deleted: Arc<MessageDeleteBulk>) -> kido::Result {
    let Some(guild) = deleted.guild_id else { return Ok(()) };
    if wants_messages_of(&client, guild, deleted.channel_id).await? {
        let about = format!("**Channel** {}\n**Messages** {}", deleted.channel_id.mention(), deleted.ids.len());
        write(&client, guild, LogTopic::Messages, ui::card(RED, "Messages deleted in bulk").child(about)).await;
    }
    Ok(())
}

async fn member_joined(client: Client<App>, member: Arc<GuildMemberAdd>) -> kido::Result {
    let (Some(guild), Some(user)) = (member.guild_id, &member.user) else { return Ok(()) };
    let about = format!("{}\n**Account created** {}", person(user), ui::relative(user.id.created_at()));
    let entry = ui::card(GREEN, "Member joined").child(Section::new(about, Thumbnail::new(user.avatar_url())));
    write(&client, guild, LogTopic::Members, entry).await;
    Ok(())
}

async fn member_left(client: Client<App>, left: Arc<GuildMemberRemove>) -> kido::Result {
    tokio::time::sleep(BAN_GRACE).await;
    if !client.state().expected.take(left.guild_id, left.user.id, Removal::Leave) {
        let entry = ui::card(BLUE, "Member left").child(person(&left.user));
        write(&client, left.guild_id, LogTopic::Members, entry).await;
    }
    Ok(())
}

async fn member_banned(client: Client<App>, ban: Arc<GuildBanAdd>) -> kido::Result {
    let expected = &client.state().expected;
    // The bot's own bans are logged as cases.
    if !expected.take(ban.guild_id, ban.user.id, Removal::Ban) {
        expected.expect(ban.guild_id, ban.user.id, &[Removal::Leave]);
        let entry = ui::card(RED, "Member banned").child(person(&ban.user));
        write(&client, ban.guild_id, LogTopic::Members, entry).await;
    }
    Ok(())
}

async fn member_unbanned(client: Client<App>, unban: Arc<GuildBanRemove>) -> kido::Result {
    if !client.state().expected.take(unban.guild_id, unban.user.id, Removal::Unban) {
        client.state().database.forget_temporary_ban(unban.guild_id, unban.user.id).await?;
        let entry = ui::card(GREEN, "Member unbanned").child(person(&unban.user));
        write(&client, unban.guild_id, LogTopic::Members, entry).await;
    }
    Ok(())
}

async fn channel_created(client: Client<App>, channel: Arc<ChannelCreate>) -> kido::Result {
    if let Some(guild) = channel.guild_id {
        let entry = ui::card(GREEN, "Channel created").child(format!("{} ({})", channel.id.mention(), name(&channel)));
        write(&client, guild, LogTopic::Server, entry).await;
    }
    Ok(())
}

async fn channel_deleted(client: Client<App>, channel: Arc<ChannelDelete>) -> kido::Result {
    if let Some(guild) = channel.guild_id {
        let entry = ui::card(RED, "Channel deleted").child(format!("{} ({})", name(&channel), channel.id));
        write(&client, guild, LogTopic::Server, entry).await;
    }
    Ok(())
}

fn name(channel: &Channel) -> String {
    ui::escape(channel.name.as_deref().unwrap_or("no name"))
}

async fn role_created(client: Client<App>, created: Arc<GuildRoleCreate>) -> kido::Result {
    let role = &created.role;
    let about = format!("{} ({})", role.id.mention(), ui::escape(&role.name));
    write(&client, created.guild_id, LogTopic::Server, ui::card(GREEN, "Role created").child(about)).await;
    Ok(())
}

async fn role_deleted(client: Client<App>, deleted: Arc<GuildRoleDelete>) -> kido::Result {
    let (guild, role) = (deleted.guild_id, deleted.role_id);
    client.state().database.remove_autorole(guild, role).await?;
    let name = client.cache().get::<RoleName>((guild, role)).await;
    let name = name.map_or("Unknown".to_owned(), |name| ui::escape(&name.0));
    let entry = ui::card(RED, "Role deleted").child(format!("{name} ({role})"));
    write(&client, guild, LogTopic::Server, entry).await;
    Ok(())
}

/// Log what happens in the server
#[derive(Command)]
#[command(name = "logs", permissions = Permissions::MANAGE_GUILD, contexts(Guild))]
pub enum Logs {
    Set(Set),
    Topics(Topics),
    Disable(Disable),
    Status(Status),
}

/// Change the log settings
#[derive(Command)]
#[command(name = "set")]
pub enum Set {
    Channel(SetChannel),
}

/// Choose the log channel
#[derive(Command)]
#[command(name = "channel")]
pub struct SetChannel {
    /// Where to post log entries
    #[option(channel_types(GuildText))]
    channel: ChannelId,
}

impl Run<App> for SetChannel {
    async fn run(self, ctx: Context<App>) -> kido::Result {
        require_bot_access(ctx.client(), self.channel, TALK).await?;
        ctx.state().database.set_log_channel(guild_id(&ctx)?, self.channel).await?;
        let text = format!("Logging to {}. Choose what to log with `/logs topics`.", self.channel.mention());
        ctx.reply(ui::success(text)).await?;
        Ok(())
    }
}

/// Choose what to log
#[derive(Command)]
#[command(name = "topics")]
pub struct Topics;

impl Run<App> for Topics {
    async fn run(self, ctx: Context<App>) -> kido::Result {
        match ctx.state().database.log_settings(guild_id(&ctx)?).await? {
            Some(settings) => ctx.reply(topic_menu(&settings.topics)).await?,
            None => return refuse("Logging is off. Turn it on with `/logs set channel`."),
        };
        Ok(())
    }
}

fn topic_menu(chosen: &[LogTopic]) -> CreateMessage {
    let options = LogTopic::ALL.map(|topic| {
        SelectOption::new(topic.value(), topic.value()).description(about(topic)).selected(chosen.contains(&topic))
    });
    let menu = PickTopics.string_select(options).min_values(0).max_values(LogTopic::ALL.len() as u32);
    let card = ui::card(BLUE, "What to log")
        .child("Pick everything that should show up in the log channel.")
        .child(ActionRow::new([menu]));
    ui::message(card).ephemeral()
}

fn about(topic: LogTopic) -> &'static str {
    match topic {
        LogTopic::Messages => "Edited and deleted messages",
        LogTopic::Members => "Joins, leaves, and bans made without the bot",
        LogTopic::Server => "New and deleted channels and roles",
        LogTopic::Moderation => "Cases, such as bans and warnings",
        LogTopic::Tickets => "Opened and closed tickets",
    }
}

#[derive(Component)]
#[component("logs:topics", middleware = RequirePermissions<{ Permissions::MANAGE_GUILD.bits() }>)]
struct PickTopics;

impl Run<App> for PickTopics {
    async fn run(
        self,
        ctx: ComponentContext<App, RequirePermissions<{ Permissions::MANAGE_GUILD.bits() }>>,
    ) -> kido::Result {
        let topics = ctx.values::<LogTopic>();
        if !ctx.state().database.set_log_topics(guild_id(&ctx)?, &topics).await? {
            return refuse("Logging is off. Turn it on with `/logs set channel`.");
        }
        ctx.update(topic_menu(&topics)).await
    }
}

/// Turn logging off
#[derive(Command)]
#[command(name = "disable")]
pub struct Disable;

impl Run<App> for Disable {
    async fn run(self, ctx: Context<App>) -> kido::Result {
        if !ctx.state().database.clear_log_settings(guild_id(&ctx)?).await? {
            return refuse("Logging is already off.");
        }
        ctx.reply(ui::success("Logging is off.")).await?;
        Ok(())
    }
}

/// Show the log settings
#[derive(Command)]
#[command(name = "status")]
pub struct Status;

impl Run<App> for Status {
    async fn run(self, ctx: Context<App>) -> kido::Result {
        let settings = ctx.state().database.log_settings(guild_id(&ctx)?).await?;
        ctx.reply(ui::note(describe(settings.as_ref()))).await?;
        Ok(())
    }
}

pub fn describe(settings: Option<&LogSettings>) -> String {
    let Some(LogSettings { channel, topics }) = settings else {
        return "Logging is off. Turn it on with `/logs set channel`.".to_owned();
    };
    let topics = topics.iter().map(|topic| topic.value().to_lowercase()).collect::<Vec<_>>().join(", ");
    let topics = if topics.is_empty() { "nothing".to_owned() } else { topics };
    format!("Logging {topics} to {}.", channel.mention())
}
