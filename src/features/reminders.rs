//! Reminders that survive a restart.

use std::time::Duration;

use kido::client::ClientBuilder;
use kido::http::HttpError;
use kido::model::body::{AllowedMentions, CreateDm};
use kido::prelude::*;

use crate::app::App;
use crate::db::Reminder;
use crate::duration::{days, parse_up_to};
use crate::error::{code, has_code, refuse};
use crate::permissions::{BotNeeds, TALK};
use crate::ui::{self, BLUE};

const MAX_WAIT: Duration = days(365);
const MAX_REMINDERS: i64 = 20;
const TRY_AGAIN: Duration = Duration::from_secs(60);

type CanTalk = BotNeeds<{ TALK.bits() }>;

pub fn install(bot: ClientBuilder<App>) -> ClientBuilder<App> {
    bot.component::<Snooze>()
}

/// Reminders
#[derive(Command)]
#[command(name = "remind", contexts(Guild))]
pub enum Remind {
    Create(Create),
    List(List),
    Delete(Delete),
}

/// Set a reminder
#[derive(Command)]
#[command(name = "create", middleware = CanTalk)]
pub struct Create {
    /// How long from now, such as 30m, 2h or 3d
    #[option(name = "in", max_length = 30)]
    wait: String,
    /// What to remind you about
    #[option(max_length = 1000)]
    text: String,
}

impl Run<App> for Create {
    async fn run(self, ctx: Context<App, CanTalk>) -> kido::Result {
        let Some(wait) = parse_up_to(&self.wait, MAX_WAIT) else {
            return refuse("Use a time between 1m and 365d, such as 30m, 2h or 3d.");
        };
        let (user, channel, database) = (ctx.user().id, ctx.channel_id(), &ctx.state().database);
        let Some(reminder) = database.create_reminder(user, channel, &self.text, wait, MAX_REMINDERS).await? else {
            return refuse(format!("You have {MAX_REMINDERS} reminders. Delete one first."));
        };
        let text = format!("I'll remind you here {} (reminder {}).", ui::relative(reminder.due_at), reminder.id);
        ctx.reply(ui::success(text)).await?;
        Ok(())
    }
}

/// Show your reminders
#[derive(Command)]
#[command(name = "list")]
pub struct List;

impl Run<App> for List {
    async fn run(self, ctx: Context<App>) -> kido::Result {
        let reminders = ctx.state().database.reminders(ctx.user().id).await?;
        if reminders.is_empty() {
            ctx.reply(ui::note("You have no reminders.")).await?;
            return Ok(());
        }
        let lines: Vec<_> = reminders
            .iter()
            .map(|reminder| {
                let text = ui::truncate(&reminder.text, 100).replace('\n', " ");
                format!("**{}** {}\n-# {text}", reminder.id, ui::relative(reminder.due_at))
            })
            .collect();
        ctx.reply(ui::message(ui::card(BLUE, "Your reminders").child(lines.join("\n"))).ephemeral()).await?;
        Ok(())
    }
}

/// Delete a reminder
#[derive(Command)]
#[command(name = "delete")]
pub struct Delete {
    /// The number shown in /remind list
    #[option(min = 1)]
    id: i64,
}

impl Run<App> for Delete {
    async fn run(self, ctx: Context<App>) -> kido::Result {
        if !ctx.state().database.delete_reminder(self.id, ctx.user().id).await? {
            return refuse("You have no reminder with that number. Check `/remind list`.");
        }
        ctx.reply(ui::success(format!("Deleted reminder {}.", self.id))).await?;
        Ok(())
    }
}

#[derive(Component)]
#[component("remind:{id}:{minutes}")]
struct Snooze {
    id: i64,
    minutes: u32,
}

impl Run<App> for Snooze {
    async fn run(self, ctx: ComponentContext<App>) -> kido::Result {
        let wait = Duration::from_secs(u64::from(self.minutes) * 60).min(MAX_WAIT);
        // Finds nothing if the reminder belongs to somebody else.
        let Some(reminder) = ctx.state().database.snooze_reminder(self.id, ctx.user().id, wait).await? else {
            return refuse("This isn't your reminder, or it is too old or already set again.");
        };
        let text = format!("I'll remind {} again {}.", reminder.user.mention(), ui::relative(reminder.due_at));
        ctx.update(ui::line(BLUE, text)).await
    }
}

/// Sends everything that is due, including what came due while the bot was offline.
pub async fn deliver(client: &Client<App>) -> kido::Result {
    let database = &client.state().database;
    for reminder in database.due_reminders().await? {
        let result = send(client, &reminder).await;
        if let Err(error) = &result {
            tracing::warn!(reminder = reminder.id, %error, "could not deliver a reminder");
            // Anything else may pass, so the reminder is tried again.
            if !has_code(error, &[code::CANNOT_MESSAGE_USER, code::UNKNOWN_USER]) {
                database.postpone_reminder(reminder.id, TRY_AGAIN).await?;
                continue;
            }
        }
        database.mark_delivered(reminder.id).await?;
    }
    Ok(database.delete_old_reminders().await?)
}

async fn send(client: &Client<App>, reminder: &Reminder) -> Result<(), HttpError> {
    let snooze = |minutes, label: &str| Snooze { id: reminder.id, minutes }.button(label).style(ButtonStyle::Secondary);
    let user = reminder.user;
    let card = ui::card(BLUE, "Reminder")
        .child(format!("{}, {} you asked me to remind you:", user.mention(), ui::relative(reminder.created_at)))
        .child(reminder.text.as_str())
        .child(ActionRow::new([snooze(10, "In 10 minutes"), snooze(60, "In an hour"), snooze(24 * 60, "Tomorrow")]));
    let message = ui::message(card).allowed_mentions(AllowedMentions::users([user]));

    let gone = [code::UNKNOWN_CHANNEL, code::MISSING_ACCESS, code::MISSING_PERMISSIONS];
    match client.http().create_message(reminder.channel, message.clone()).await {
        Err(error) if has_code(&error, &gone) => {
            let direct = client.http().create_dm(CreateDm::new().recipient_id(user)).await?;
            client.http().create_message(direct.id, message).await?;
            Ok(())
        }
        result => result.map(drop),
    }
}
