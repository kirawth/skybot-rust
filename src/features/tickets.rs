//! Private support channels: a button opens a form, the form opens a channel, and closing it leaves a
//! transcript behind.

use std::sync::Arc;

use kido::client::ClientBuilder;
use kido::model::body::{AllowedMentions, CreateGuildChannel, SetChannelPermissionOverwrite};
use kido::prelude::*;

use crate::app::App;
use crate::db::{LogTopic, Ticket, TicketSettings};
use crate::error::{code, has_code, refuse};
use crate::features::{logs, transcript};
use crate::permissions::{BotNeeds, TALK, guild_id, member, require_bot_access};
use crate::ui::{self, BLUE, GREEN};

/// What everybody in a ticket may do.
const PARTICIPATE: Permissions = TALK.union(Permissions::READ_MESSAGE_HISTORY).union(Permissions::ATTACH_FILES);

type CanSetUp = BotNeeds<{ PARTICIPATE.union(Permissions::MANAGE_CHANNELS).union(Permissions::MANAGE_ROLES).bits() }>;
type CanTalk = BotNeeds<{ TALK.bits() }>;
type CanManageRoles = BotNeeds<{ Permissions::MANAGE_ROLES.bits() }>;
/// Discord applies the permissions of a command to all of its subcommands, and members need `/ticket close`.
type ManagesGuild = RequirePermissions<{ Permissions::MANAGE_GUILD.bits() }>;

pub fn install(bot: ClientBuilder<App>) -> ClientBuilder<App> {
    bot.component::<OpenButton>()
        .modal::<OpenForm>()
        .component::<ClaimButton>()
        .component::<CloseButton>()
        .modal::<CloseForm>()
        .event(channel_deleted)
}

/// Private support channels
#[derive(Command)]
#[command(name = "ticket", contexts(Guild))]
pub enum TicketCommand {
    Setup(Setup),
    Panel(Panel),
    Add(Add),
    Remove(Remove),
    Close(Close),
}

/// Choose where tickets go and who answers them
#[derive(Command)]
#[command(name = "setup", middleware = (ManagesGuild, CanSetUp))]
pub struct Setup {
    /// The category for new ticket channels
    #[option(channel_types(GuildCategory))]
    category: ChannelId,
    /// The role that answers tickets
    staff: RoleId,
    /// Where to send a transcript when a ticket closes
    #[option(channel_types(GuildText))]
    transcripts: Option<ChannelId>,
}

impl Run<App> for Setup {
    async fn run(self, ctx: Context<App, (ManagesGuild, CanSetUp)>) -> kido::Result {
        let guild = guild_id(&ctx)?;
        // Everybody has this role, so choosing it would open every ticket to the whole server.
        if self.staff.get() == guild.get() {
            return refuse("Pick a staff role other than @everyone.");
        }
        if let Some(channel) = self.transcripts {
            require_bot_access(ctx.client(), channel, TALK | Permissions::ATTACH_FILES).await?;
        }
        let settings =
            TicketSettings { category: self.category, staff_role: self.staff, transcripts: self.transcripts };
        ctx.state().database.save_ticket_settings(guild, settings).await?;
        ctx.reply(ui::success("Tickets are set up. Post the button that opens them with `/ticket panel`.")).await?;
        Ok(())
    }
}

/// Post the button that opens tickets in this channel
#[derive(Command)]
#[command(name = "panel", middleware = (ManagesGuild, CanTalk))]
pub struct Panel {
    /// The title (default: Need help?)
    #[option(max_length = 100)]
    title: Option<String>,
    /// The text below the title
    #[option(max_length = 1000)]
    text: Option<String>,
}

impl Run<App> for Panel {
    async fn run(self, ctx: Context<App, (ManagesGuild, CanTalk)>) -> kido::Result {
        settings(&ctx).await?;
        let text = self.text.unwrap_or("Open a ticket to talk to the staff in a private channel.".to_owned());
        let panel = ui::card(BLUE, self.title.as_deref().unwrap_or("Need help?"))
            .child(text)
            .child(ActionRow::new([OpenButton.button("Open a ticket")]));
        ctx.http().create_message(ctx.channel_id(), ui::message(panel)).await?;
        ctx.reply(ui::success("The panel is up.")).await?;
        Ok(())
    }
}

/// Let a member into this ticket
#[derive(Command)]
#[command(name = "add", middleware = CanManageRoles)]
pub struct Add {
    /// The member
    user: UserId,
}

impl Run<App> for Add {
    async fn run(self, ctx: Context<App, CanManageRoles>) -> kido::Result {
        require_staff(&ctx).await?;
        let body = SetChannelPermissionOverwrite::new().kind(OverwriteKind::Member).allow(PARTICIPATE);
        let request = ctx.http().set_channel_permission_overwrite(ctx.channel_id(), self.user.get().into(), body);
        request.reason(&format!("Added by {}", ctx.user().username)).await?;
        ctx.reply(ui::line(GREEN, format!("Added {} to this ticket.", self.user.mention()))).await?;
        Ok(())
    }
}

/// Take a member out of this ticket
#[derive(Command)]
#[command(name = "remove", middleware = CanManageRoles)]
pub struct Remove {
    /// The member
    user: UserId,
}

impl Run<App> for Remove {
    async fn run(self, ctx: Context<App, CanManageRoles>) -> kido::Result {
        let ticket = require_staff(&ctx).await?;
        if self.user == ticket.opener || self.user == ctx.client().user_id() {
            return refuse("You can't remove the person who opened the ticket, or me.");
        }
        let request = ctx.http().delete_channel_permission_overwrite(ctx.channel_id(), self.user.get().into());
        request.reason(&format!("Removed by {}", ctx.user().username)).await?;
        ctx.reply(ui::line(BLUE, format!("Removed {} from this ticket.", self.user.mention()))).await?;
        Ok(())
    }
}

/// Close this ticket
#[derive(Command)]
#[command(name = "close")]
pub struct Close {
    /// Why, for the transcript
    #[option(max_length = 300)]
    reason: Option<String>,
}

impl Run<App> for Close {
    async fn run(self, ctx: Context<App>) -> kido::Result {
        close(&ctx, self.reason.as_deref()).await
    }
}

async fn settings(ctx: &BaseContext<App>) -> kido::Result<TicketSettings> {
    match ctx.state().database.ticket_settings(guild_id(ctx)?).await? {
        Some(settings) => Ok(settings),
        None => refuse("Tickets are not set up. Ask an admin to run `/ticket setup`."),
    }
}

/// The ticket of this channel.
async fn ticket(ctx: &BaseContext<App>) -> kido::Result<Ticket> {
    match ctx.state().database.open_ticket_in(ctx.channel_id()).await? {
        Some(ticket) => Ok(ticket),
        None => refuse("Use this in an open ticket."),
    }
}

async fn require_staff(ctx: &BaseContext<App>) -> kido::Result<Ticket> {
    let ticket = ticket(ctx).await?;
    if !member(ctx)?.roles.contains(&settings(ctx).await?.staff_role) {
        return refuse("Only the ticket staff can do that.");
    }
    Ok(ticket)
}

/// The ticket of this channel and the settings, if the user may close it.
async fn require_closer(ctx: &BaseContext<App>) -> kido::Result<(Ticket, TicketSettings)> {
    let (ticket, settings) = (ticket(ctx).await?, settings(ctx).await?);
    if ctx.user().id != ticket.opener && !member(ctx)?.roles.contains(&settings.staff_role) {
        return refuse("Only the person who opened this ticket or the staff can close it.");
    }
    Ok((ticket, settings))
}

#[derive(Component)]
#[component("ticket:open")]
struct OpenButton;

impl Run<App> for OpenButton {
    async fn run(self, ctx: ComponentContext<App>) -> kido::Result {
        settings(&ctx).await?;
        // Asked again when the form arrives, but nobody should fill it in for nothing.
        require_no_open_ticket(&ctx).await?;
        ctx.open(OpenForm::form()).await
    }
}

#[derive(Modal)]
#[modal("ticket:new", title = "Open a ticket", defer = "ephemeral")]
struct OpenForm {
    /// What is it about?
    #[input(max = 80)]
    subject: String,
    /// What happened?
    #[input(paragraph, max = 1500, placeholder = "The more you tell us now, the sooner we can help.")]
    details: String,
}

impl Run<App> for OpenForm {
    async fn run(self, ctx: ModalContext<App>) -> kido::Result {
        let channel = open(&ctx, &self).await?;
        ctx.reply(ui::success(format!("Your ticket is open: {}", channel.mention()))).await?;
        Ok(())
    }
}

async fn require_no_open_ticket(ctx: &BaseContext<App>) -> kido::Result {
    let database = &ctx.state().database;
    let Some(ticket) = database.open_ticket_of(guild_id(ctx)?, ctx.user().id).await? else { return Ok(()) };
    let Some(channel) = ticket.channel else { return refuse("Your ticket is already being opened.") };
    match ctx.http().get_channel(channel).await {
        Ok(_) => refuse(format!("You already have an open ticket: {}.", channel.mention())),
        // It was deleted while the bot was offline, so the event never arrived.
        Err(error) if has_code(&error, &[code::UNKNOWN_CHANNEL]) => Ok(database.close_ticket_in(channel).await?),
        Err(error) => Err(error.into()),
    }
}

async fn open(ctx: &BaseContext<App>, form: &OpenForm) -> kido::Result<ChannelId> {
    let (guild, opener, database) = (guild_id(ctx)?, ctx.user(), &ctx.state().database);
    let settings = settings(ctx).await?;
    require_no_open_ticket(ctx).await?;
    let Some(id) = database.reserve_ticket(guild, opener.id, &form.subject).await? else {
        return refuse("Your ticket is already being opened.");
    };

    let channel = match create_channel(ctx, guild, &settings).await {
        Ok(channel) => channel.id,
        Err(error) => {
            database.release_ticket(id).await?;
            if has_code(&error, &[code::INVALID_FORM_BODY, code::UNKNOWN_CHANNEL]) {
                return refuse(
                    "The ticket category is full, or the category or staff role was deleted. Ask an admin to run \
                     `/ticket setup`.",
                );
            }
            return Err(error.into());
        }
    };
    database.set_ticket_channel(id, channel).await?;

    let staff = settings.staff_role;
    let welcome = ui::card(BLUE, &format!("Ticket {id}: {}", ui::escape(&form.subject)))
        .child(format!("{}, {} will reply here.", opener.mention(), staff.mention()))
        .child(ui::quote("Details", &form.details, 1500))
        .child(ActionRow::new([
            ClaimButton.button("Claim").style(ButtonStyle::Success),
            CloseButton.button("Close").style(ButtonStyle::Secondary),
        ]));
    let mut notify = AllowedMentions::users([opener.id]);
    notify.roles.push(staff);
    ctx.http().create_message(channel, ui::message(welcome).allowed_mentions(notify)).await?;

    let about = format!("**Member** {}\n**Channel** {}", opener.mention(), channel.mention());
    logs::write(ctx.client(), guild, LogTopic::Tickets, ui::card(GREEN, &format!("Ticket {id} opened")).child(about))
        .await;
    Ok(channel)
}

async fn create_channel(
    ctx: &BaseContext<App>,
    guild: GuildId,
    settings: &TicketSettings,
) -> Result<Channel, kido::http::HttpError> {
    let overwrite = |id: u64, kind, allow, deny| {
        let mut overwrite = PermissionOverwrite::default();
        (overwrite.id, overwrite.kind, overwrite.allow, overwrite.deny) = (id.into(), kind, allow, deny);
        overwrite
    };
    let none = Permissions::empty();
    let participant = |id, kind| overwrite(id, kind, PARTICIPATE, none);
    let opener = ctx.user();
    let body = CreateGuildChannel::new(format!("ticket-{}", opener.username))
        .kind(u32::from(ChannelType::GuildText))
        .parent_id(settings.category)
        .permission_overwrites([
            overwrite(guild.get(), OverwriteKind::Role, none, Permissions::VIEW_CHANNEL),
            participant(settings.staff_role.get(), OverwriteKind::Role),
            participant(opener.id.get(), OverwriteKind::Member),
            participant(ctx.client().user_id().get(), OverwriteKind::Member),
        ]);
    ctx.http().create_guild_channel(guild, body).reason(&format!("Ticket opened by {}", opener.username)).await
}

#[derive(Component)]
#[component("ticket:claim")]
struct ClaimButton;

impl Run<App> for ClaimButton {
    async fn run(self, ctx: ComponentContext<App>) -> kido::Result {
        let ticket = require_staff(&ctx).await?;
        if !ctx.state().database.claim_ticket(ticket.id, ctx.user().id).await? {
            let claimed_by = ticket.claimed_by.map_or("somebody else".to_owned(), UserId::mention);
            return refuse(format!("This ticket is already claimed by {claimed_by}."));
        }
        ctx.reply(ui::line(GREEN, format!("{} takes care of this ticket.", ctx.user().mention()))).await?;
        Ok(())
    }
}

#[derive(Component)]
#[component("ticket:close")]
struct CloseButton;

impl Run<App> for CloseButton {
    async fn run(self, ctx: ComponentContext<App>) -> kido::Result {
        require_closer(&ctx).await?;
        // The form doubles as the question whether the click was meant.
        ctx.open(CloseForm::form()).await
    }
}

#[derive(Modal)]
#[modal("ticket:close", title = "Close this ticket?")]
struct CloseForm {
    /// Reason
    #[input(max = 300, placeholder = "Shown with the transcript. You can leave this empty.")]
    reason: Option<String>,
}

impl Run<App> for CloseForm {
    async fn run(self, ctx: ModalContext<App>) -> kido::Result {
        close(&ctx, self.reason.as_deref().filter(|reason| !reason.is_empty())).await
    }
}

/// Sends the transcript, then deletes the channel. The channel stays if the transcript fails.
async fn close(ctx: &BaseContext<App>, reason: Option<&str>) -> kido::Result {
    let (ticket, settings) = require_closer(ctx).await?;
    let channel = ctx.channel_id();
    let Some(_closing) = ctx.state().closing.start(channel) else {
        return refuse("This ticket is already closing.");
    };
    ctx.defer_ephemeral().await?;

    let summary = format!(
        "**Subject** {}\n**Opened by** {}\n**Claimed by** {}\n**Closed by** {}\n**Reason** {}",
        ui::escape(&ticket.subject),
        ticket.opener.mention(),
        ticket.claimed_by.map_or("nobody".to_owned(), UserId::mention),
        ctx.user().mention(),
        reason.unwrap_or("none given"),
    );
    let card = || ui::card(BLUE, &format!("Ticket {} closed", ticket.id)).child(summary.as_str());
    if let Some(transcripts) = settings.transcripts
        && let Err(error) = transcript::send(ctx.http(), &ticket, channel, transcripts, card()).await
    {
        tracing::warn!(ticket = ticket.id, %error, "could not send a transcript");
        return refuse(format!(
            "I couldn't send the transcript to {}, so the ticket stays open. Check that channel and try again.",
            transcripts.mention(),
        ));
    }

    ctx.reply(ui::note("Closing this ticket.")).await?;
    let request = ctx.http().delete_channel(channel);
    request.reason(&format!("Ticket closed by {}", ctx.user().username)).await?;
    ctx.state().database.close_ticket_in(channel).await?;
    logs::write(ctx.client(), guild_id(ctx)?, LogTopic::Tickets, card()).await;
    Ok(())
}

async fn channel_deleted(client: Client<App>, channel: Arc<ChannelDelete>) -> kido::Result {
    Ok(client.state().database.close_ticket_in(channel.id).await?)
}
