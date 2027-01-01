//! Tickets from the button to the transcript.

#![allow(clippy::unwrap_used, clippy::indexing_slicing, reason = "a failure here is a failed test")]

mod support;

use kido::model::{ChannelId, RoleId};
use kido_test::Reply;
use serde_json::{Value, json};
use skybot::db::TicketSettings;
use sqlx::PgPool;
use support::*;

const TICKET: &str = "65";
const TRANSCRIPTS: &str = "66";

async fn start_with_tickets(pool: PgPool) -> Bot {
    let bot = start(pool).await;
    let settings = TicketSettings {
        category: ChannelId::new(64),
        staff_role: RoleId::new(STAFF_ROLE.parse().unwrap()),
        transcripts: Some(TRANSCRIPTS.parse().unwrap()),
    };
    bot.database.save_ticket_settings(GUILD.parse().unwrap(), settings).await.unwrap();
    bot.discord.rest.always("POST", "/guilds/50/channels", Reply::json(json!({ "id": TICKET, "type": 0 })));
    bot
}

const FORM: [(&str, &str); 2] = [("subject", "Paid twice"), ("details", "It broke")];

async fn open(bot: &mut Bot) -> String {
    let id = bot.submit(MIA, CHANNEL, "ticket:new", &FORM).await;
    bot.answer(&id).await
}

#[sqlx::test]
async fn a_ticket_is_opened_claimed_and_closed(pool: PgPool) {
    let mut bot = start_with_tickets(pool).await;
    let id = bot.click(MIA, CHANNEL, "ticket:open").await;
    assert_eq!(bot.response(&id).await["type"], 9, "a form");
    assert!(open(&mut bot).await.contains("Your ticket is open: <#65>"));

    let channel = bot.request("POST", "/guilds/50/channels").await.json();
    assert_eq!((&channel["name"], &channel["parent_id"]), (&json!("ticket-user9"), &json!("64")));
    let overwrites = channel["permission_overwrites"].as_array().unwrap();
    let who: Vec<_> = overwrites.iter().map(|entry| (entry["id"].as_str().unwrap(), &entry["type"])).collect();
    let bot_id = kido_test::APPLICATION_ID.to_string();
    assert_eq!(who, [(GUILD, &json!(0)), (STAFF_ROLE, &json!(0)), (MIA, &json!(1)), (&bot_id, &json!(1))]);
    assert_eq!((&overwrites[0]["allow"], &overwrites[0]["deny"]), (&json!("0"), &json!("1024")));

    let welcome = bot.sent(TICKET).await;
    assert!(text_of(&welcome).contains("Ticket 1: Paid twice") && text_of(&welcome).contains("> It broke"));
    assert_eq!(
        welcome["allowed_mentions"],
        json!({ "parse": [], "users": [MIA], "roles": [STAFF_ROLE], "replied_user": false })
    );

    let id = bot.click(MIA, TICKET, "ticket:claim").await;
    assert!(bot.answer(&id).await.contains("Only the ticket staff"));
    let id = bot.click(MOD, TICKET, "ticket:claim").await;
    assert!(bot.answer(&id).await.contains("<@8> takes care"));
    let id = bot.click(MOD, TICKET, "ticket:claim").await;
    assert!(bot.answer(&id).await.contains("already claimed by <@8>"));

    let id = bot.click(MIA, TICKET, "ticket:close").await;
    assert_eq!(bot.response(&id).await["type"], 9, "a form");
    let history = json!([message("41", MOD, "Fixed"), message("40", MIA, "Hello")]);
    bot.discord.rest.once("GET", "/channels/65/messages", Reply::json(history));
    let id = bot.submit(MIA, TICKET, "ticket:close", &[("reason", "solved")]).await;
    assert!(bot.answer(&id).await.contains("Closing"));
    let transcript = bot.request("POST", "/channels/66/messages").await;
    let body = String::from_utf8_lossy(&transcript.body).into_owned();
    for part in ["user9: Hello\n[2027-01-01 00:00 UTC] user8: Fixed", "ticket-1.txt", "solved", "<@8>"] {
        assert!(body.contains(part), "{part} is not in {body}");
    }
    bot.request("DELETE", "/channels/65").await;
    let (guild, mia) = (GUILD.parse().unwrap(), MIA.parse().unwrap());
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    assert!(bot.database.open_ticket_of(guild, mia).await.unwrap().is_none());
}

#[sqlx::test]
async fn a_double_click_opens_one_channel(pool: PgPool) {
    let mut bot = start_with_tickets(pool).await;
    let first = bot.submit(MIA, CHANNEL, "ticket:new", &FORM).await;
    let second = bot.submit(MIA, CHANNEL, "ticket:new", &FORM).await;
    let mut answers = [String::new(), String::new()];
    for answer in &mut answers {
        *answer = text_of(&bot.request("PATCH", "/messages/@original").await.json());
    }
    answers.sort();
    assert!(answers.iter().any(|answer| answer.contains("Your ticket is open")), "{answers:?}");
    assert!(answers.iter().any(|answer| answer.contains("already")), "{answers:?}");
    assert_eq!(bot.discord.rest.received("POST", "/guilds/50/channels").len(), 1);
    assert_ne!(first, second);
}

#[sqlx::test]
async fn a_channel_deleted_by_hand_does_not_block_the_next_ticket(pool: PgPool) {
    let mut bot = start_with_tickets(pool).await;
    open(&mut bot).await;
    assert!(open(&mut bot).await.contains("already have an open ticket: <#65>"));
    // Deleted while the bot was offline: there was no event, but Discord no longer knows the channel.
    let unknown = Reply::status(404).body(json!({ "code": 10003, "message": "Unknown Channel" }));
    bot.discord.rest.once("GET", "/channels/65", unknown);
    bot.discord.rest.always("POST", "/guilds/50/channels", Reply::json(json!({ "id": "67", "type": 0 })));
    assert!(open(&mut bot).await.contains("<#67>"));
    bot.dispatch("CHANNEL_DELETE", json!({ "id": "67", "type": 0, "guild_id": GUILD, "name": "ticket" })).await;
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    bot.discord.rest.always("POST", "/guilds/50/channels", Reply::json(json!({ "id": "68", "type": 0 })));
    assert!(open(&mut bot).await.contains("<#68>"));
}

#[sqlx::test]
async fn a_failed_channel_can_be_tried_again(pool: PgPool) {
    let mut bot = start_with_tickets(pool).await;
    let full = Reply::status(400).body(json!({ "code": 50035, "message": "Invalid Form Body" }));
    bot.discord.rest.once("POST", "/guilds/50/channels", full);
    assert!(open(&mut bot).await.contains("/ticket setup"));
    assert!(open(&mut bot).await.contains("<#65>"));
}

#[sqlx::test]
async fn the_channel_stays_if_the_transcript_fails(pool: PgPool) {
    let mut bot = start_with_tickets(pool).await;
    open(&mut bot).await;
    bot.discord.rest.always("GET", "/channels/65/messages", Reply::json(json!([])));
    let refused = Reply::status(403).body(json!({ "code": 50013, "message": "Missing Permissions" }));
    bot.discord.rest.once("POST", "/channels/66/messages", refused);
    let id = bot.command_in(TICKET, MIA, "ticket close", json!([]), Value::Null).await;
    assert!(bot.answer(&id).await.contains("couldn't send the transcript to <#66>"));
    bot.quiet("DELETE", "/channels/65").await;

    let id = bot.command_in(TICKET, MOD, "ticket close", json!([]), Value::Null).await;
    assert!(bot.answer(&id).await.contains("Closing"));
    bot.request("DELETE", "/channels/65").await;
}

#[sqlx::test]
async fn only_managers_set_tickets_up(pool: PgPool) {
    let mut bot = start(pool).await;
    let options = json!([
        { "name": "category", "type": 7, "value": "64" },
        { "name": "staff", "type": 8, "value": STAFF_ROLE },
    ]);
    let id = bot.command(MIA, "ticket setup", options.clone(), Value::Null).await;
    assert!(bot.response(&id).await["data"]["content"].as_str().unwrap().contains("You need these permissions"));
    let everyone = json!([options[0], { "name": "staff", "type": 8, "value": GUILD }]);
    let id = bot.command(MOD, "ticket setup", everyone, Value::Null).await;
    assert!(bot.answer(&id).await.contains("other than @everyone"));
    let id = bot.command(MOD, "ticket panel", json!([]), Value::Null).await;
    assert!(bot.answer(&id).await.contains("not set up"));
    let id = bot.command(MOD, "ticket setup", options, Value::Null).await;
    assert!(bot.answer(&id).await.contains("Tickets are set up"));
    let id = bot.command(MOD, "ticket panel", json!([]), Value::Null).await;
    assert!(bot.answer(&id).await.contains("The panel is up"));
    assert!(bot.sent(CHANNEL).await.to_string().contains("ticket:open"));
}
