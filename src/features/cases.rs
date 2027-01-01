//! Looking up what moderators did: `/case` and `/warnings`.

use kido::client::ClientBuilder;
use kido::prelude::*;

use crate::app::App;
use crate::db::Case;
use crate::error::refuse;
use crate::features::moderation::{case_card, title};
use crate::permissions::guild_id;
use crate::ui::{self, BLUE};

const PAGE: u32 = 10;
const MAX_REASON: usize = 150;

type CanModerate = RequirePermissions<{ Permissions::MODERATE_MEMBERS.bits() }>;

pub fn install(bot: ClientBuilder<App>) -> ClientBuilder<App> {
    bot.component::<TurnPage>()
}

/// See and remove warnings
#[derive(Command)]
#[command(name = "warnings", permissions = Permissions::MODERATE_MEMBERS, contexts(Guild))]
pub enum Warnings {
    List(ListWarnings),
    Remove(RemoveWarning),
}

/// Show a member's warnings
#[derive(Command)]
#[command(name = "list")]
pub struct ListWarnings {
    /// Whose warnings to show
    user: UserId,
}

impl Run<App> for ListWarnings {
    async fn run(self, ctx: Context<App>) -> kido::Result {
        let page = TurnPage { warnings: true, user: self.user, page: 0 };
        ctx.reply(page.message(&ctx).await?).await?;
        Ok(())
    }
}

/// Remove a warning
#[derive(Command)]
#[command(name = "remove")]
pub struct RemoveWarning {
    /// The case number of the warning
    #[option(min = 1)]
    case: i32,
}

impl Run<App> for RemoveWarning {
    async fn run(self, ctx: Context<App>) -> kido::Result {
        let (database, guild) = (&ctx.state().database, guild_id(&ctx)?);
        let Some(case) = database.case(guild, self.case).await? else {
            return refuse("No warning has that case number. Check `/warnings list`.");
        };
        if case.target == ctx.user().id {
            return refuse("You can't remove your own warning. Ask another moderator.");
        }
        if !database.remove_warning(guild, self.case).await? {
            return refuse("No warning has that case number. Check `/warnings list`.");
        }
        let text = format!("Removed warning {} from {}.", self.case, case.target.mention());
        ctx.reply(ui::line(ui::GREEN, text)).await?;
        Ok(())
    }
}

/// Look up what moderators did
#[derive(Command)]
#[command(name = "case", permissions = Permissions::MODERATE_MEMBERS, contexts(Guild))]
pub enum Cases {
    View(ViewCase),
    List(ListCases),
    Reason(SetReason),
}

/// Show a case
#[derive(Command)]
#[command(name = "view")]
pub struct ViewCase {
    /// The number of the case
    #[option(min = 1)]
    number: i32,
}

impl Run<App> for ViewCase {
    async fn run(self, ctx: Context<App>) -> kido::Result {
        ctx.reply(ui::message(case_card(&find(&ctx, self.number).await?, None))).await?;
        Ok(())
    }
}

async fn find(ctx: &BaseContext<App>, number: i32) -> kido::Result<Case> {
    match ctx.state().database.case(guild_id(ctx)?, number).await? {
        Some(case) => Ok(case),
        None => refuse("There is no case with that number."),
    }
}

/// Show everything that was done to a user
#[derive(Command)]
#[command(name = "list")]
pub struct ListCases {
    /// Whose cases to show
    user: UserId,
}

impl Run<App> for ListCases {
    async fn run(self, ctx: Context<App>) -> kido::Result {
        let page = TurnPage { warnings: false, user: self.user, page: 0 };
        ctx.reply(page.message(&ctx).await?).await?;
        Ok(())
    }
}

/// Change the reason of a case
#[derive(Command)]
#[command(name = "reason")]
pub struct SetReason {
    /// The number of the case
    #[option(min = 1)]
    number: i32,
    /// The new reason
    #[option(max_length = 400)]
    reason: String,
}

impl Run<App> for SetReason {
    async fn run(self, ctx: Context<App>) -> kido::Result {
        let mut case = find(&ctx, self.number).await?;
        if case.moderator != ctx.user().id && !ctx.permissions().await?.contains(Permissions::MANAGE_GUILD) {
            return refuse("Only the moderator of the case or someone who can manage the server can change it.");
        }
        ctx.state().database.set_case_reason(guild_id(&ctx)?, self.number, &self.reason).await?;
        case.reason = Some(self.reason);
        ctx.reply(ui::message(case_card(&case, None))).await?;
        Ok(())
    }
}

/// One page of a user's cases, and the button that leads to it.
#[derive(Component)]
#[component("cases:{warnings}:{user}:{page}", middleware = CanModerate)]
struct TurnPage {
    /// Whether to show only warnings that were not removed.
    warnings: bool,
    user: UserId,
    page: u32,
}

impl Run<App> for TurnPage {
    async fn run(self, ctx: ComponentContext<App, CanModerate>) -> kido::Result {
        ctx.update(self.message(&ctx).await?).await
    }
}

impl TurnPage {
    async fn message(&self, ctx: &BaseContext<App>) -> kido::Result<CreateMessage> {
        let Self { warnings, user, page } = *self;
        let range = (i64::from(PAGE), i64::from(page) * i64::from(PAGE));
        let (cases, total) = ctx.state().database.cases_of(guild_id(ctx)?, user, warnings, range).await?;
        let noun = if warnings { "warning" } else { "case" };
        if total == 0 {
            return Ok(ui::note(format!("{} has no {noun}s.", user.mention())));
        }

        let lines: Vec<_> = cases.iter().map(|case| describe(case, warnings)).collect();
        let pages = total.unsigned_abs().div_ceil(u64::from(PAGE));
        let total = format!("{total} {noun}{}", if total == 1 { "" } else { "s" });
        let mut card = ui::card(BLUE, if warnings { "Warnings" } else { "Cases" })
            .child(format!("{} has {total}.", user.mention()))
            // A page can be empty if warnings were removed since.
            .child(if lines.is_empty() { "Nothing on this page.".to_owned() } else { lines.join("\n") });
        if pages > 1 {
            let turn = |page: Option<u32>, label: &str| {
                // A disabled button still needs an ID of its own.
                let target = Self { page: page.unwrap_or(u32::MAX), ..*self };
                target.button(label).style(ButtonStyle::Secondary).disabled(page.is_none())
            };
            let next = page.checked_add(1).filter(|&next| u64::from(next) < pages);
            card = card
                .child(ActionRow::new([turn(page.checked_sub(1), "Newer"), turn(next, "Older")]))
                .child(format!("-# Page {} of {pages}", u64::from(page) + 1));
        }
        Ok(ui::message(card))
    }
}

fn describe(case: &Case, warnings: bool) -> String {
    let kind = if warnings { String::new() } else { format!(" {}", title(case.kind)) };
    let removed = if case.removed_at.is_some() { " (removed)" } else { "" };
    let reason = ui::truncate(case.reason.as_deref().unwrap_or("no reason given"), MAX_REASON);
    format!(
        "**{}**{kind}{removed} · {} by {}\n-# {}",
        case.number,
        ui::relative(case.created_at),
        case.moderator.mention(),
        reason.replace('\n', " "),
    )
}
