//! Posting as the bot: `/say`, `/embed` and `/poll`.

use kido::model::body::{AllowedMentions, CreatePoll};
use kido::prelude::*;

use crate::app::App;
use crate::error::refuse;
use crate::permissions::{BotNeeds, TALK, require_bot_access};
use crate::ui::{self, BLUE};

const MAX_ANSWERS: usize = 10;
const MAX_ANSWER_LENGTH: usize = 55;

type CanTalk = BotNeeds<{ TALK.bits() }>;
type CanPoll = BotNeeds<{ Permissions::SEND_POLLS.bits() }>;

/// Say something as the bot in this channel
#[derive(Command)]
#[command(name = "say", permissions = Permissions::MANAGE_MESSAGES, contexts(Guild), middleware = CanTalk)]
pub struct Say {
    /// What to say
    #[option(max_length = 2000)]
    message: String,
}

impl Run<App> for Say {
    async fn run(self, ctx: Context<App, CanTalk>) -> kido::Result {
        let message = CreateMessage::new().content(self.message).allowed_mentions(AllowedMentions::none());
        ctx.http().create_message(ctx.channel_id(), message).await?;
        ctx.reply(ui::success("Sent.")).await?;
        Ok(())
    }
}

#[derive(Choice)]
enum Style {
    Card,
    #[choice(name = "Classic embed")]
    Embed,
}

/// Post a card or a classic embed
#[derive(Command)]
#[command(name = "embed", permissions = Permissions::MANAGE_MESSAGES, contexts(Guild))]
pub struct PostEmbed {
    /// The title
    #[option(max_length = 256)]
    title: String,
    /// The text. Write \n for a new line
    #[option(max_length = 3500)]
    description: String,
    /// A hex color, such as #4a7fa5
    #[option(min_length = 6, max_length = 7)]
    color: Option<String>,
    /// Where to post it (default: here)
    #[option(channel_types(GuildText, GuildAnnouncement))]
    channel: Option<Channel>,
    /// How it looks (default: card)
    style: Option<Style>,
}

impl Run<App> for PostEmbed {
    async fn run(self, ctx: Context<App>) -> kido::Result {
        let color = match self.color.as_deref().map(parse_color) {
            Some(None) => return refuse("Write the color as six hex digits, such as #4a7fa5."),
            color => color.flatten().unwrap_or(BLUE),
        };
        let needed = TALK | Permissions::EMBED_LINKS;
        // Discord works these out for the member, with everything that is set on the channel.
        let (channel, allowed) = match &self.channel {
            Some(channel) => (channel.id, channel.permissions.unwrap_or_default()),
            None => (ctx.channel_id(), ctx.permissions().await?),
        };
        if !allowed.contains(needed) && !allowed.contains(Permissions::ADMINISTRATOR) {
            return refuse("You can't post embeds in that channel. Pick one where you can.");
        }
        require_bot_access(ctx.client(), channel, needed).await?;

        let text = self.description.replace("\\n", "\n");
        let message = match self.style {
            None | Some(Style::Card) => ui::message(ui::card(color, &self.title).child(text)),
            Some(Style::Embed) => {
                let embed = Embed::new().title(self.title).description(text).color(color);
                CreateMessage::from(embed).allowed_mentions(AllowedMentions::none())
            }
        };
        ctx.http().create_message(channel, message).await?;
        ctx.reply(ui::success(format!("Posted in {}.", channel.mention()))).await?;
        Ok(())
    }
}

fn parse_color(text: &str) -> Option<u32> {
    let digits = text.strip_prefix('#').unwrap_or(text);
    let valid = digits.len() == 6 && digits.bytes().all(|byte| byte.is_ascii_hexdigit());
    valid.then(|| u32::from_str_radix(digits, 16).ok())?
}

/// Start a poll
#[derive(Command)]
#[command(name = "poll", permissions = Permissions::SEND_POLLS, contexts(Guild), middleware = CanPoll)]
pub struct StartPoll {
    /// What to ask
    #[option(max_length = 300)]
    question: String,
    /// The answers, separated by | (2 to 10)
    #[option(max_length = 600)]
    answers: String,
    /// How long it stays open (default: 24)
    #[option(min = 1, max = 768)]
    hours: Option<u32>,
    /// Let people pick more than one answer
    multiple: Option<bool>,
}

impl Run<App> for StartPoll {
    async fn run(self, ctx: Context<App, CanPoll>) -> kido::Result {
        let answers: Vec<_> = self.answers.split('|').map(str::trim).filter(|answer| !answer.is_empty()).collect();
        if !(2..=MAX_ANSWERS).contains(&answers.len()) {
            return refuse(format!("Give 2 to {MAX_ANSWERS} answers, separated by |."));
        }
        if answers.iter().any(|answer| answer.chars().count() > MAX_ANSWER_LENGTH) {
            return refuse(format!("Keep each answer to {MAX_ANSWER_LENGTH} characters or fewer."));
        }
        let poll = CreatePoll::new(self.question).hours(self.hours.unwrap_or(24));
        let poll = answers.into_iter().fold(poll, CreatePoll::answer);
        ctx.reply(if self.multiple == Some(true) { poll.multiselect() } else { poll }).await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_are_six_hex_digits() {
        assert_eq!(parse_color("#4a7fa5"), Some(0x4A7FA5));
        assert_eq!(parse_color("4A7FA5"), Some(0x4A7FA5));
        for text in ["4a7fa", "#4a7fa", "blue!!", "+4a7fa", "4a7fa5f"] {
            assert_eq!(parse_color(text), None, "{text}");
        }
    }
}
