//! Turns the messages of a ticket into a text file.

use kido::http::{Http, HttpError};
use kido::model::query::ListMessagesQuery;
use kido::prelude::*;

use crate::db::Ticket;
use crate::ui;

/// The most messages Discord returns at once.
const PAGE: usize = 100;

/// Posts a card with the transcript attached.
pub async fn send(
    http: &Http,
    ticket: &Ticket,
    from: ChannelId,
    to: ChannelId,
    card: Container,
) -> Result<(), HttpError> {
    let messages = history(http, from).await?;
    let text = messages.iter().map(format_message).collect::<Vec<_>>().join("\n");
    let name = format!("ticket-{}.txt", ticket.id);
    let card = card.child(FileDisplay::new(format!("attachment://{name}")));
    http.create_message(to, ui::message(card).file(File::new(name, text))).await?;
    Ok(())
}

/// Every message of a channel, oldest first.
async fn history(http: &Http, channel: ChannelId) -> Result<Vec<Message>, HttpError> {
    let mut messages: Vec<Message> = Vec::new();
    loop {
        let mut query = ListMessagesQuery::new().limit(PAGE as u32);
        if let Some(oldest) = messages.last() {
            query = query.before(oldest.id);
        }
        let page = http.list_messages(channel).query(query).await?;
        let is_last = page.len() < PAGE;
        messages.extend(page);
        if is_last {
            messages.reverse();
            return Ok(messages);
        }
    }
}

fn format_message(message: &Message) -> String {
    let time = message.timestamp.to_string();
    // `2027-01-02T03:04:05.000000+00:00` up to the minutes.
    let time = time.get(..16).unwrap_or(&time).replace('T', " ");
    let mut lines = vec![message.content.clone()];
    message.components.iter().for_each(|component| collect_text(component, &mut lines));
    let text = lines.into_iter().filter(|line| !line.is_empty()).collect::<Vec<_>>().join("\n  ");
    let mut text = format!("[{time} UTC] {}: {text}", message.author.username);
    for attachment in &message.attachments {
        text += &format!("\n  Attachment: {}", attachment.url);
    }
    text
}

/// Messages made of components have no content, their text is inside.
fn collect_text(component: &AnyComponent, lines: &mut Vec<String>) {
    let inside = match component {
        AnyComponent::TextDisplay(text) => return lines.push(text.content.clone()),
        AnyComponent::Container(container) => &container.components,
        AnyComponent::Section(section) => &section.components,
        _ => return,
    };
    inside.iter().for_each(|component| collect_text(component, lines));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_keep_their_text_wherever_it_is() {
        let message = |value: serde_json::Value| serde_json::from_value::<Message>(value).unwrap();
        let mut json = serde_json::json!({
            "id": "1", "channel_id": "2", "timestamp": "2027-01-02T03:04:05.000Z", "content": "It broke",
            "author": { "id": "3", "username": "mia" },
            "attachments": [{ "id": "4", "filename": "a.png", "url": "https://cdn.example/a.png" }],
        });
        assert_eq!(
            format_message(&message(json.clone())),
            "[2027-01-02 03:04 UTC] mia: It broke\n  Attachment: https://cdn.example/a.png"
        );
        json["content"] = "".into();
        json["attachments"] = serde_json::json!([]);
        json["components"] = serde_json::json!([{ "type": 17, "components": [
            { "type": 10, "content": "### Ticket 1" }, { "type": 14 }, { "type": 10, "content": "Details" },
        ] }]);
        assert_eq!(format_message(&message(json)), "[2027-01-02 03:04 UTC] mia: ### Ticket 1\n  Details");
    }
}
