//! New members, AFK, reminders, posts and everything that only shows something.

#![allow(clippy::unwrap_used, clippy::indexing_slicing, reason = "a failure here is a failed test")]

mod support;

use std::collections::HashSet;
use std::time::Duration;

use kido::client::RouteInfo;
use kido::model::UserId;
use kido_test::Reply;
use serde_json::{Value, json};
use skybot::features::{categories, reminders};
use sqlx::PgPool;
use support::*;

fn joining(id: &str, pending: bool) -> Value {
    json!({ "guild_id": GUILD, "user": user(id), "roles": [], "pending": pending })
}

#[sqlx::test]
async fn new_members_are_welcomed_and_get_roles_after_screening(pool: PgPool) {
    let mut bot = start(pool).await;
    let guild = GUILD.parse().unwrap();
    for role in [70, 71] {
        bot.database.add_autorole(guild, role.into()).await.unwrap();
    }
    bot.database.save_welcome(guild, CHANNEL.parse().unwrap(), "Hi {user}, number {count}!").await.unwrap();

    bot.dispatch("GUILD_MEMBER_ADD", joining(MIA, true)).await;
    let welcome = bot.sent(CHANNEL).await;
    assert!(text_of(&welcome).contains("Hi <@9>, number 42!"));
    assert_eq!(welcome["allowed_mentions"]["users"], json!([MIA]));
    bot.quiet("PUT", "/members/9/roles/70").await;

    // One role that cannot be given does not keep the other one back.
    bot.discord.rest.once("PUT", "/guilds/50/members/9/roles/70", Reply::status(403).body(json!({ "code": 50013 })));
    bot.dispatch("GUILD_MEMBER_UPDATE", joining(MIA, false)).await;
    bot.request("PUT", "/guilds/50/members/9/roles/70").await;
    bot.request("PUT", "/guilds/50/members/9/roles/71").await;
    bot.dispatch("GUILD_MEMBER_UPDATE", joining(MIA, false)).await;
    bot.quiet("PUT", "/members/9/roles/71").await;
}

#[sqlx::test]
async fn autoroles_have_to_be_within_reach(pool: PgPool) {
    let mut bot = start(pool).await;
    for (role, position, answer) in
        [("83", 3, "will get <@&83>"), ("83", 3, "already an autorole"), ("82", 8, "not below mine")]
    {
        let resolved = json!({ "roles": { role: { "id": role, "name": "r", "position": position } } });
        let options = json!([{ "name": "role", "type": 8, "value": role }]);
        let id = bot.command(MOD, "autorole add", options, resolved).await;
        let text = bot.answer(&id).await;
        assert!(text.contains(answer), "{text}");
    }
}

#[sqlx::test]
async fn being_away_ends_with_the_next_message(pool: PgPool) {
    let mut bot = start(pool).await;
    let id = bot.command(MIA, "afk", json!([text("status", "lunch")]), Value::Null).await;
    bot.answer(&id).await;
    let mut mention = message("100", MOD, "<@9>?");
    mention["mentions"] = json!([user(MIA)]);
    bot.dispatch("MESSAGE_CREATE", mention).await;
    let reply = bot.sent(CHANNEL).await;
    assert!(text_of(&reply).contains("<@9> is AFK since") && text_of(&reply).contains("lunch"));
    assert_eq!(reply["message_reference"]["message_id"], "100");
    bot.dispatch("MESSAGE_CREATE", message("101", MIA, "back")).await;
    assert!(text_of(&bot.sent(CHANNEL).await).contains("Welcome back"));
    bot.dispatch("MESSAGE_CREATE", message("102", MIA, "hi")).await;
    bot.quiet("POST", "/channels/60/messages").await;
}

#[sqlx::test]
async fn reminders_arrive_once_wherever_they_can(pool: PgPool) {
    let mut bot = start(pool.clone()).await;
    let client = bot.running.client().clone();
    let id = bot.command(MIA, "remind create", json!([text("in", "1h"), text("text", "stretch")]), Value::Null).await;
    assert!(bot.answer(&id).await.contains("reminder 1"));
    reminders::deliver(&client).await.unwrap();
    bot.quiet("POST", "/channels/60/messages").await;

    let make_due = async || sqlx::query("update reminders set due_at = now()").execute(&pool).await.unwrap();
    make_due().await;
    // An outage keeps the reminder for later.
    bot.discord.rest.once("POST", "/channels/60/messages", Reply::status(400).body(json!({ "code": 40000 })));
    reminders::deliver(&client).await.unwrap();
    bot.sent(CHANNEL).await;
    reminders::deliver(&client).await.unwrap();
    bot.quiet("POST", "/channels/60/messages").await;

    make_due().await;
    reminders::deliver(&client).await.unwrap();
    reminders::deliver(&client).await.unwrap();
    let sent = bot.sent(CHANNEL).await;
    assert!(text_of(&sent).contains("stretch") && sent["allowed_mentions"]["users"] == json!([MIA]));
    bot.quiet("POST", "/channels/60/messages").await;

    let id = bot.click(MOD, CHANNEL, "remind:1:10").await;
    assert!(bot.answer(&id).await.contains("isn't your reminder"));
    let id = bot.click(MIA, CHANNEL, "remind:1:10").await;
    assert!(bot.answer(&id).await.contains("again <t:"));

    // If the channel is gone, it comes as a direct message.
    make_due().await;
    bot.discord.rest.once("POST", "/channels/60/messages", Reply::status(404).body(json!({ "code": 10003 })));
    bot.discord.rest.once("POST", "/users/@me/channels", Reply::json(json!({ "id": "77", "type": 1 })));
    reminders::deliver(&client).await.unwrap();
    assert!(text_of(&bot.sent("77").await).contains("stretch"));
}

#[sqlx::test]
async fn posts_notify_nobody(pool: PgPool) {
    let mut bot = start(pool).await;
    let nobody = json!({ "parse": [], "replied_user": false });
    let permissions = json!({ "permissions": u64::MAX.to_string() });
    let bot_id = kido_test::APPLICATION_ID;
    let path = format!("/channels/60/permissions/member/{bot_id}");
    bot.discord.rest.always("GET", &path, Reply::json(permissions));

    let id = bot.command(MOD, "say", json!([text("message", "@everyone hi")]), Value::Null).await;
    bot.answer(&id).await;
    let said = bot.sent(CHANNEL).await;
    assert_eq!((&said["content"], &said["allowed_mentions"]), (&json!("@everyone hi"), &nobody));

    let options = [text("title", "News"), text("description", "a\\nb"), text("color", "#ff0000")];
    let id = bot.command(MOD, "embed", json!(options), Value::Null).await;
    let answer = bot.answer(&id).await;
    assert!(answer.contains("Posted in <#60>"), "{answer}");
    let card = bot.sent(CHANNEL).await;
    assert_eq!((&card["components"][0]["accent_color"], &card["allowed_mentions"]), (&json!(0xFF0000), &nobody));
    assert!(text_of(&card).contains("a\nb"));
    let mut classic = options.to_vec();
    classic.push(text("style", "Embed"));
    let id = bot.command(MOD, "embed", json!(classic), Value::Null).await;
    bot.answer(&id).await;
    assert_eq!(bot.sent(CHANNEL).await["embeds"][0]["title"], "News");

    let id = bot.command(MOD, "poll", json!([text("question", "?"), text("answers", "only one |")]), Value::Null).await;
    assert!(bot.answer(&id).await.contains("2 to 10"));
    let id = bot.command(MOD, "poll", json!([text("question", "?"), text("answers", "a | b")]), Value::Null).await;
    assert_eq!(bot.response(&id).await["data"]["poll"]["answers"].as_array().unwrap().len(), 2);
}

/// Every command that only shows something, to see that Discord's limits are kept.
#[sqlx::test]
async fn information_is_shown(pool: PgPool) {
    let mut bot = start(pool).await;
    bot.discord.rest.always("GET", "/guilds/50/channels", Reply::json(json!([{ "id": "60", "type": 0 }])));
    for (path, answer) in [
        ("ping", "Pong."),
        ("about", env!("CARGO_PKG_VERSION")),
        ("avatar", "user8"),
        ("userinfo", "<@&81>"),
        ("serverinfo", "about 42"),
        ("settings", "Not set up"),
        ("logs status", "Logging is off"),
        ("autorole list", "no roles"),
        ("remind list", "no reminders"),
        ("help", "Moderation"),
    ] {
        let id = bot.command(MOD, path, json!([]), Value::Null).await;
        let text = bot.answer(&id).await;
        assert!(text.contains(answer), "/{path}: {text}");
    }
    for category in categories() {
        let id = bot.select(MIA, "help", &[category.name]).await;
        assert!(bot.answer(&id).await.contains(category.name));
    }
}

#[sqlx::test]
async fn the_console_is_only_there_for_owners(pool: PgPool) {
    let commands = |bot: &Bot| {
        let routes = bot.running.client().routes().into_iter();
        routes.filter_map(|route| if let RouteInfo::Command { name, .. } = route { Some(name) } else { None })
    };
    let bot = start(pool.clone()).await;
    let known: HashSet<_> =
        categories().into_iter().flat_map(|category| category.commands).map(|command| command.name).collect();
    assert_eq!(commands(&bot).map(str::to_owned).collect::<HashSet<_>>(), known, "/help shows every command");

    let mut bot = start_with(pool, config(vec![UserId::new(8)])).await;
    assert!(commands(&bot).any(|name| name == "gyo"));
    // The owner of the application is not in OWNER_IDS.
    bot.dispatch("MESSAGE_CREATE", message("100", OWNER, "?gyo servers")).await;
    assert!(bot.sent(CHANNEL).await.to_string().to_lowercase().contains("owner"));

    bot.dispatch("MESSAGE_CREATE", message("101", MOD, "?gyo sql select 41 + 1 as answer")).await;
    let result = bot.sent(CHANNEL).await.to_string();
    assert!(result.contains("42"), "{result}");
    bot.dispatch("MESSAGE_CREATE", message("102", MOD, "?gyo sql select * from cases; drop table cases")).await;
    bot.sent(CHANNEL).await;
    bot.dispatch("MESSAGE_CREATE", message("103", MOD, "?gyo sql select nextval('tickets_id_seq')")).await;
    let refused = bot.sent(CHANNEL).await.to_string();
    assert!(refused.contains("read-only"), "{refused}");
    assert!(bot.database.case(GUILD.parse().unwrap(), 1).await.is_ok(), "the table is still there");

    // The guide has this for commands that show up twice.
    let clear = r#"?gyo rest.put("/applications/" + client.id + "/guilds/50/commands", [])"#;
    bot.dispatch("MESSAGE_CREATE", message("105", MOD, clear)).await;
    let path = format!("/applications/{}/guilds/50/commands", kido_test::APPLICATION_ID);
    assert_eq!(bot.request("PUT", &path).await.json(), json!([]));

    bot.dispatch("MESSAGE_CREATE", message("104", MOD, "?gyo shutdown")).await;
    tokio::time::timeout(Duration::from_secs(20), bot.running.client().stopping()).await.unwrap();
}
