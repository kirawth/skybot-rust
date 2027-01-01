//! How the bot's messages look. All of them are made of Discord's newer components, except polls and
//! classic embeds, which Discord does not let bots combine with those.

use kido::model::body::AllowedMentions;
use kido::model::{Timestamp, TimestampStyle};
use kido::prelude::*;

pub const BLUE: u32 = 0x4A7FA5;
pub const GREEN: u32 = 0x3F9C6B;
pub const AMBER: u32 = 0xD9A032;
pub const RED: u32 = 0xC8504B;

/// A box with a title. Add more with [`Container::child`].
pub fn card(color: u32, title: &str) -> Container {
    Container::new().accent_color(color).child(format!("### {title}")).child(Separator::new())
}

/// A message that notifies nobody, whatever it mentions.
pub fn message(container: Container) -> CreateMessage {
    CreateMessage::from(container).allowed_mentions(AllowedMentions::none())
}

/// A short text that everybody sees.
pub fn line(color: u32, text: impl Into<String>) -> CreateMessage {
    message(Container::new().accent_color(color).child(text.into()))
}

/// Tells only the user that something worked.
pub fn success(text: impl Into<String>) -> CreateMessage {
    line(GREEN, text).ephemeral()
}

/// Tells only the user how things are.
pub fn note(text: impl Into<String>) -> CreateMessage {
    line(BLUE, text).ephemeral()
}

/// Tells only the user why something did not work.
pub fn failure(text: impl Into<String>) -> CreateMessage {
    line(RED, text).ephemeral()
}

/// Shortens a text to a number of characters.
pub fn truncate(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        None => text.to_owned(),
        Some(_) => text.chars().take(max.saturating_sub(1)).chain(['…']).collect(),
    }
}

/// Takes away the meaning that characters in names have for Discord's formatting.
pub fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for char in text.chars() {
        if r"\*_~`|[]<>#".contains(char) {
            escaped.push('\\');
        }
        escaped.push(char);
    }
    escaped
}

/// Quotes what somebody wrote, so that it cannot pass for part of the bot's own text.
pub fn quote(label: &str, text: &str, max: usize) -> String {
    let text = truncate(text, max);
    // One `>` per line. `>>>` would also take in whatever follows.
    let lines: Vec<_> = text.lines().map(|line| format!("> {line}")).collect();
    format!("**{label}**\n{}", lines.join("\n"))
}

/// How long ago or how soon, such as "in 2 hours".
pub fn relative(moment: Timestamp) -> String {
    moment.format(TimestampStyle::Relative)
}

/// The date and time.
pub fn date(moment: Timestamp) -> String {
    moment.format(TimestampStyle::ShortDateTime)
}

/// `1 message`, `2 messages`.
pub fn count(number: usize, noun: &str) -> String {
    format!("{number} {noun}{}", if number == 1 { "" } else { "s" })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncating_counts_characters() {
        assert_eq!(truncate("héllo", 5), "héllo");
        assert_eq!(truncate("héllo", 4), "hél…");
        assert_eq!(truncate("", 0), "");
    }

    #[test]
    fn quotes_cover_every_line() {
        assert_eq!(quote("Before", "a\n### Case 1", 100), "**Before**\n> a\n> ### Case 1");
    }

    #[test]
    fn names_lose_their_formatting() {
        assert_eq!(escape("__mia__ [x](y)"), r"\_\_mia\_\_ \[x\](y)");
    }

    #[test]
    fn nobody_is_notified_by_default() {
        let message = line(BLUE, "@everyone");
        assert_eq!(message.allowed_mentions, Some(AllowedMentions::none()));
    }
}
