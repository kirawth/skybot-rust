//! Bans, kicks, timeouts, warnings and deleting messages.

use std::time::Duration;

use kido::model::body::{BulkDeleteMessages, CreateGuildBan, DeleteGuildBan, UpdateGuildMember};
use kido::model::query::ListMessagesQuery;
use kido::prelude::*;

use crate::app::{App, Removal};
use crate::db::{Case, CaseKind, LogTopic, NewCase};
use crate::duration::{days, parse_up_to};
use crate::error::{code, has_code, refuse};
use crate::features::logs;
use crate::permissions::{BotNeeds, Target, guild_id, require_moderatable};
use crate::ui::{self, AMBER, GREEN, RED};

const MAX_BAN: Duration = days(365);
const MAX_TIMEOUT: Duration = days(28);
/// Discord's bulk delete rejects messages older than 14 days. The minute covers the request itself.
const MAX_MESSAGE_AGE: Duration = Duration::from_secs(14 * 24 * 60 * 60 - 60);

type CanBan = BotNeeds<{ Permissions::BAN_MEMBERS.bits() }>;
type CanKick = BotNeeds<{ Permissions::KICK_MEMBERS.bits() }>;
type CanTimeOut = BotNeeds<{ Permissions::MODERATE_MEMBERS.bits() }>;
type CanPurge = BotNeeds<
    { Permissions::VIEW_CHANNEL.union(Permissions::MANAGE_MESSAGES).union(Permissions::READ_MESSAGE_HISTORY).bits() },
>;

pub fn color(kind: CaseKind) -> u32 {
    match kind {
        CaseKind::Ban | CaseKind::Kick => RED,
        CaseKind::Timeout | CaseKind::Warn => AMBER,
        CaseKind::Unban | CaseKind::Untimeout => GREEN,
    }
}

pub fn title(kind: CaseKind) -> &'static str {
    match kind {
        CaseKind::Ban => "Ban",
        CaseKind::Unban => "Unban",
        CaseKind::Kick => "Kick",
        CaseKind::Timeout => "Timeout",
        CaseKind::Untimeout => "Timeout removed",
        CaseKind::Warn => "Warning",
    }
}

/// What Discord's audit log shows next to the bot's name.
fn audit_reason(ctx: &BaseContext<App>, reason: Option<&str>) -> String {
    format!("{}: {}", ctx.user().username, reason.unwrap_or("no reason given"))
}

/// Saves a case for the moderator who used the command, answers them and writes the log entry.
async fn finish(
    ctx: &BaseContext<App>,
    kind: CaseKind,
    target: &User,
    reason: Option<&str>,
    lasts: Option<Duration>,
) -> kido::Result {
    let guild = guild_id(ctx)?;
    let new = NewCase { guild, kind, target: target.id, moderator: ctx.user().id, reason, lasts };
    let case = ctx.state().database.create_case(new).await?;
    ctx.reply(ui::message(case_card(&case, Some(target)))).await?;
    logs::write(ctx.client(), guild, LogTopic::Moderation, case_card(&case, Some(target))).await;
    Ok(())
}

/// Everything there is to know about a case.
pub fn case_card(case: &Case, target: Option<&User>) -> Container {
    let name = target.map(|user| format!(" ({})", ui::escape(&user.username))).unwrap_or_default();
    let mut lines = vec![
        format!("**Member** {}{name}", case.target.mention()),
        format!("**Moderator** {}", case.moderator.mention()),
        format!("**Reason** {}", case.reason.as_deref().unwrap_or("none given")),
    ];
    if let Some(ends) = case.expires_at {
        lines.push(format!("**Ends** {} ({})", ui::date(ends), ui::relative(ends)));
    }
    if let Some(removed) = case.removed_at {
        lines.push(format!("**Removed** {}", ui::relative(removed)));
    }
    ui::card(color(case.kind), &format!("Case {}: {}", case.number, title(case.kind)))
        .child(lines.join("\n"))
        .child(format!("-# {}", ui::date(case.created_at)))
}

/// Ban a user from the server
#[derive(Command)]
#[command(name = "ban", permissions = Permissions::BAN_MEMBERS, contexts(Guild), middleware = CanBan)]
pub struct Ban {
    /// Who to ban, even if they are not in the server
    user: Target,
    /// Why you are doing this
    #[option(max_length = 400)]
    reason: Option<String>,
    /// How long, such as 12h, 7d or 4w (default: forever)
    #[option(max_length = 30)]
    duration: Option<String>,
    /// Days of their messages to delete
    #[option(min = 0, max = 7)]
    delete_days: Option<u32>,
}

impl Run<App> for Ban {
    async fn run(self, ctx: Context<App, CanBan>) -> kido::Result {
        let lasts = match self.duration.as_deref().map(|text| parse_up_to(text, MAX_BAN)) {
            Some(None) => return refuse("Use a duration between 1m and 365d, such as 12h, 7d or 4w."),
            lasts => lasts.flatten(),
        };
        require_moderatable(&ctx, &self.user).await?;

        let (guild, user, reason) = (guild_id(&ctx)?, &self.user.user, self.reason.as_deref());
        let body = CreateGuildBan::new().delete_message_seconds(self.delete_days.unwrap_or(0) * 24 * 60 * 60);
        // The case is the log entry for these.
        let events = [Removal::Ban, Removal::Leave];
        ctx.state().expected.expect(guild, user.id, &events);
        let request = ctx.http().create_guild_ban(guild, user.id, body).reason(&audit_reason(&ctx, reason));
        if let Err(error) = request.await {
            ctx.state().expected.forget(guild, user.id, &events);
            return Err(error.into());
        }
        finish(&ctx, CaseKind::Ban, user, reason, lasts).await
    }
}

/// Lift a ban
#[derive(Command)]
#[command(name = "unban", permissions = Permissions::BAN_MEMBERS, contexts(Guild), middleware = CanBan)]
pub struct Unban {
    /// Who to unban (paste their user ID)
    user: User,
    /// Why you are doing this
    #[option(max_length = 400)]
    reason: Option<String>,
}

impl Run<App> for Unban {
    async fn run(self, ctx: Context<App, CanBan>) -> kido::Result {
        let (guild, reason) = (guild_id(&ctx)?, self.reason.as_deref());
        ctx.state().expected.expect(guild, self.user.id, &[Removal::Unban]);
        let request = ctx.http().delete_guild_ban(guild, self.user.id, DeleteGuildBan::new());
        if let Err(error) = request.reason(&audit_reason(&ctx, reason)).await {
            ctx.state().expected.forget(guild, self.user.id, &[Removal::Unban]);
            return match has_code(&error, &[code::UNKNOWN_BAN]) {
                true => refuse("That user isn't banned."),
                false => Err(error.into()),
            };
        }
        finish(&ctx, CaseKind::Unban, &self.user, reason, None).await
    }
}

/// Kick a member from the server
#[derive(Command)]
#[command(name = "kick", permissions = Permissions::KICK_MEMBERS, contexts(Guild), middleware = CanKick)]
pub struct Kick {
    /// Who to kick
    user: Target,
    /// Why you are doing this
    #[option(max_length = 400)]
    reason: Option<String>,
}

impl Run<App> for Kick {
    async fn run(self, ctx: Context<App, CanKick>) -> kido::Result {
        self.user.require_member()?;
        require_moderatable(&ctx, &self.user).await?;

        let (guild, user, reason) = (guild_id(&ctx)?, &self.user.user, self.reason.as_deref());
        ctx.state().expected.expect(guild, user.id, &[Removal::Leave]);
        let request = ctx.http().delete_guild_member(guild, user.id).reason(&audit_reason(&ctx, reason));
        if let Err(error) = request.await {
            ctx.state().expected.forget(guild, user.id, &[Removal::Leave]);
            return Err(error.into());
        }
        finish(&ctx, CaseKind::Kick, user, reason, None).await
    }
}

/// Stop a member from talking for a while
#[derive(Command)]
#[command(name = "timeout", permissions = Permissions::MODERATE_MEMBERS, contexts(Guild), middleware = CanTimeOut)]
pub struct TimeOut {
    /// Who to time out
    user: Target,
    /// How long, such as 10m, 2h or 1d (up to 28d)
    #[option(max_length = 30)]
    duration: String,
    /// Why you are doing this
    #[option(max_length = 400)]
    reason: Option<String>,
}

impl Run<App> for TimeOut {
    async fn run(self, ctx: Context<App, CanTimeOut>) -> kido::Result {
        let Some(lasts) = parse_up_to(&self.duration, MAX_TIMEOUT) else {
            return refuse("Use a duration between 1m and 28d, such as 10m, 2h or 1d.");
        };
        self.user.require_member()?;
        require_moderatable(&ctx, &self.user).await?;

        let (user, reason) = (&self.user.user, self.reason.as_deref());
        let body = UpdateGuildMember::new().communication_disabled_until(Timestamp::now() + lasts);
        let request = ctx.http().update_guild_member(guild_id(&ctx)?, user.id, body);
        request.reason(&audit_reason(&ctx, reason)).await?;
        finish(&ctx, CaseKind::Timeout, user, reason, Some(lasts)).await
    }
}

/// End a member's timeout early
#[derive(Command)]
#[command(name = "untimeout", permissions = Permissions::MODERATE_MEMBERS, contexts(Guild), middleware = CanTimeOut)]
pub struct EndTimeOut {
    /// Whose timeout to remove
    user: Target,
    /// Why you are doing this
    #[option(max_length = 400)]
    reason: Option<String>,
}

impl Run<App> for EndTimeOut {
    async fn run(self, ctx: Context<App, CanTimeOut>) -> kido::Result {
        let member = self.user.require_member()?;
        require_moderatable(&ctx, &self.user).await?;
        if member.communication_disabled_until.is_none_or(|until| until <= Timestamp::now()) {
            return refuse("That member isn't timed out.");
        }

        let (user, reason) = (&self.user.user, self.reason.as_deref());
        let body = UpdateGuildMember::new().communication_disabled_until(None::<Timestamp>);
        let request = ctx.http().update_guild_member(guild_id(&ctx)?, user.id, body);
        request.reason(&audit_reason(&ctx, reason)).await?;
        finish(&ctx, CaseKind::Untimeout, user, reason, None).await
    }
}

/// Warn a member
#[derive(Command)]
#[command(name = "warn", permissions = Permissions::MODERATE_MEMBERS, contexts(Guild))]
pub struct Warn {
    /// Who to warn
    user: Target,
    /// Why you are doing this
    #[option(max_length = 400)]
    reason: Option<String>,
}

impl Run<App> for Warn {
    async fn run(self, ctx: Context<App>) -> kido::Result {
        self.user.require_member()?;
        require_moderatable(&ctx, &self.user).await?;
        finish(&ctx, CaseKind::Warn, &self.user.user, self.reason.as_deref(), None).await
    }
}

/// Delete the latest messages in this channel
#[derive(Command)]
#[command(
    name = "purge",
    permissions = Permissions::MANAGE_MESSAGES,
    contexts(Guild),
    defer = "ephemeral",
    middleware = CanPurge
)]
pub struct Purge {
    /// How many messages to delete
    #[option(min = 1, max = 100)]
    amount: u32,
}

impl Run<App> for Purge {
    async fn run(self, ctx: Context<App, CanPurge>) -> kido::Result {
        let channel = ctx.channel_id();
        let query = ListMessagesQuery::new().limit(self.amount);
        let messages = ctx.http().list_messages(channel).query(query).await?;
        let now = Timestamp::now();
        let ids: Vec<_> = messages
            .iter()
            .filter(|message| message.id.created_at() + MAX_MESSAGE_AGE > now)
            .map(|message| message.id)
            .collect();

        let reason = audit_reason(&ctx, Some("purge"));
        match ids.as_slice() {
            [] => {}
            // Bulk delete needs at least two.
            [only] => ctx.http().delete_message(channel, *only).reason(&reason).await?,
            _ => {
                let body = BulkDeleteMessages::new(ids.clone());
                ctx.http().bulk_delete_messages(channel, body).reason(&reason).await?;
            }
        }

        let mut text = format!("Deleted {}.", ui::count(ids.len(), "message"));
        let skipped = messages.len() - ids.len();
        if skipped > 0 {
            text += &format!(" Skipped {skipped} older than 14 days, which Discord doesn't let bots delete in bulk.");
        }
        ctx.reply(ui::success(text)).await?;
        Ok(())
    }
}

/// Lifts the temporary bans that are over.
pub async fn lift_expired_bans(client: &Client<App>) -> kido::Result {
    const TRY_AGAIN: Duration = Duration::from_secs(60);
    let App { database, expected, .. } = client.state();
    for ban in database.expired_bans().await? {
        let (guild, user) = (ban.guild, ban.user);
        let reason = format!("The ban of case {} is over", ban.case);
        expected.expect(guild, user, &[Removal::Unban]);
        let request = client.http().delete_guild_ban(guild, user, DeleteGuildBan::new()).reason(&reason);
        let Err(error) = request.await else {
            let moderator = client.user_id();
            let new =
                NewCase { guild, kind: CaseKind::Unban, target: user, moderator, reason: Some(&reason), lasts: None };
            let case = database.create_case(new).await?;
            logs::write(client, guild, LogTopic::Moderation, case_card(&case, None)).await;
            continue;
        };
        expected.forget(guild, user, &[Removal::Unban]);
        if has_code(&error, &[code::UNKNOWN_BAN, code::UNKNOWN_GUILD]) {
            database.forget_temporary_ban(guild, user).await?;
        } else if has_code(&error, &[code::MISSING_PERMISSIONS, code::MISSING_ACCESS]) {
            database.forget_temporary_ban(guild, user).await?;
            let text = format!("{}'s ban is over, but Discord didn't let me lift it. Use `/unban`.", user.mention());
            logs::write(client, guild, LogTopic::Moderation, ui::card(RED, "Ban not lifted").child(text)).await;
        } else {
            tracing::warn!(%guild, %error, "could not lift a temporary ban, trying again in a minute");
            database.postpone_unban(ban, TRY_AGAIN).await?;
        }
    }
    Ok(())
}
