//! Moderation and its log, from the command to what Discord is asked to do.

#![allow(clippy::unwrap_used, clippy::indexing_slicing, reason = "a failure here is a failed test")]

mod support;

use std::time::Duration;

use kido_test::Reply;
use serde_json::{Value, json};
use skybot::features::moderation::lift_expired_bans;
use sqlx::PgPool;
use support::*;

#[sqlx::test]
async fn a_ban_is_saved_logged_once_and_lifted_when_it_is_over(pool: PgPool) {
    let mut bot = start(pool.clone()).await;
    bot.log_to(LOG).await;
    let (target, resolved) = pick("user", MIA, Some(member(MIA)));
    let options = json!([target, text("reason", "spam & scams"), text("duration", "7d"), number("delete_days", 1)]);
    let id = bot.command(MOD, "ban", options, resolved).await;

    let ban = bot.request("PUT", "/guilds/50/bans/9").await;
    assert_eq!(ban.json(), json!({ "delete_message_seconds": 86_400 }));
    assert_eq!(ban.header("x-audit-log-reason"), Some("user8%3A%20spam%20%26%20scams"));
    let answer = bot.answer(&id).await;
    for part in ["Case 1: Ban", "<@9> (user9)", "<@8>", "spam & scams", "**Ends** <t:"] {
        assert!(answer.contains(part), "{answer}");
    }
    assert_eq!(text_of(&bot.sent(LOG).await), answer);

    // What Discord reports about the same ban is not logged again, even if the leave comes first.
    bot.dispatch("GUILD_MEMBER_REMOVE", json!({ "guild_id": GUILD, "user": user(MIA) })).await;
    bot.dispatch("GUILD_BAN_ADD", json!({ "guild_id": GUILD, "user": user(MIA) })).await;
    tokio::time::sleep(Duration::from_millis(1700)).await;
    bot.quiet("POST", "/channels/61/messages").await;

    let client = bot.running.client().clone();
    lift_expired_bans(&client).await.unwrap();
    bot.quiet("DELETE", "/guilds/50/bans/9").await;
    sqlx::query("update temporary_bans set expires_at = now()").execute(&pool).await.unwrap();
    lift_expired_bans(&client).await.unwrap();
    lift_expired_bans(&client).await.unwrap();
    assert_eq!(bot.discord.rest.received("DELETE", "/guilds/50/bans/9").len(), 1);
    assert!(text_of(&bot.sent(LOG).await).contains("The ban of case 1 is over"));
}

#[sqlx::test]
async fn an_unban_is_tried_again_unless_there_is_nothing_to_lift(pool: PgPool) {
    let mut bot = start(pool.clone()).await;
    let client = bot.running.client().clone();
    let (user, resolved) = pick("user", MIA, None);
    let id = bot.command(MOD, "ban", json!([user, text("duration", "1m")]), resolved).await;
    bot.answer(&id).await;

    let left = async || sqlx::query_scalar::<_, i64>("select count(*) from temporary_bans").fetch_one(&pool).await;
    for (code, still_there) in [(0, 1), (10026, 0)] {
        sqlx::query("update temporary_bans set expires_at = now()").execute(&pool).await.unwrap();
        let refusal = Reply::status(400).body(json!({ "code": code, "message": "no" }));
        bot.discord.rest.once("DELETE", "/guilds/50/bans/9", refusal);
        lift_expired_bans(&client).await.unwrap();
        assert_eq!(left().await.unwrap(), still_there, "{code}");
    }
}

#[sqlx::test]
async fn moderators_cannot_act_on_everybody(pool: PgPool) {
    let mut bot = start(pool).await;
    let equal = json!({ "roles": ["81"] });
    let above_bot = json!({ "roles": ["82"] });
    for (by, target, member, answer) in [
        (MOD, MOD, Some(equal.clone()), "yourself"),
        (MOD, OWNER, Some(json!({ "roles": [] })), "owner can't be moderated"),
        (MOD, MIA, Some(equal), "below yours"),
        (OWNER, MIA, Some(above_bot), "not below mine"),
        (MOD, MIA, None, "isn't in this server"),
    ] {
        let (user, resolved) = pick("user", target, member);
        let id = bot.command(by, "kick", json!([user]), resolved).await;
        let response = bot.response(&id).await;
        assert!(text_of(&response["data"]).contains(answer), "{response}");
        assert_eq!(response["data"]["flags"].as_u64().unwrap() & 64, 64, "only the moderator sees it");
    }
    assert!(bot.discord.rest.received("DELETE", "").is_empty());
}

#[sqlx::test]
async fn timeouts_have_limits_and_can_be_ended(pool: PgPool) {
    let mut bot = start(pool).await;
    let (user, resolved) = pick("user", MIA, Some(json!({ "roles": [] })));
    let id = bot.command(MOD, "timeout", json!([user, text("duration", "29d")]), resolved.clone()).await;
    assert!(bot.answer(&id).await.contains("between 1m and 28d"));
    let id = bot.command(MOD, "untimeout", json!([user]), resolved.clone()).await;
    assert!(bot.answer(&id).await.contains("isn't timed out"));

    let id = bot.command(MOD, "timeout", json!([user, text("duration", "2h")]), resolved).await;
    assert!(bot.answer(&id).await.contains("Case 1: Timeout"));
    let edit = bot.request("PATCH", "/guilds/50/members/9").await.json();
    assert!(edit["communication_disabled_until"].is_string());

    let (user, resolved) =
        pick("user", MIA, Some(json!({ "roles": [], "communication_disabled_until": "2099-01-01T00:00:00+00:00" })));
    let id = bot.command(MOD, "untimeout", json!([user]), resolved).await;
    assert!(bot.answer(&id).await.contains("Case 2: Timeout removed"));
    let edit = bot.request("PATCH", "/guilds/50/members/9").await.json();
    assert_eq!(edit, json!({ "communication_disabled_until": null }));
}

#[sqlx::test]
async fn warnings_have_pages_and_can_be_removed_by_others(pool: PgPool) {
    let mut bot = start(pool).await;
    let (user, resolved) = pick("user", MIA, Some(json!({ "roles": [] })));
    for number in 1..=11 {
        let reason = text("reason", &format!("reason {number}"));
        let id = bot.command(MOD, "warn", json!([user, reason]), resolved.clone()).await;
        bot.answer(&id).await;
    }
    let id = bot.command(MOD, "warnings list", json!([user]), resolved.clone()).await;
    let page = bot.response(&id).await;
    assert!(text_of(&page["data"]).contains("11 warnings") && text_of(&page["data"]).contains("Page 1 of 2"));
    assert!(page.to_string().contains("cases:true:9:1"));

    let id = bot.click(MOD, CHANNEL, "cases:true:9:1").await;
    let second = bot.answer(&id).await;
    assert!(second.contains("reason 1") && !second.contains("reason 2"), "{second}");
    let id = bot.click(MIA, CHANNEL, "cases:true:9:1").await;
    assert!(bot.response(&id).await["data"]["content"].as_str().unwrap().contains("You need these permissions"));

    let id = bot.command(MOD, "warnings remove", json!([number("case", 11)]), Value::Null).await;
    assert!(bot.answer(&id).await.contains("Removed warning 11 from <@9>"));
    for (number_of, by, answer) in
        [(11, MOD, "No warning has"), (99, MOD, "No warning has"), (1, MIA, "can't remove your own")]
    {
        let id = bot.command(by, "warnings remove", json!([number("case", number_of)]), Value::Null).await;
        assert!(bot.answer(&id).await.contains(answer), "{number_of}");
    }

    let options = json!([number("number", 1), text("reason", "changed")]);
    let id = bot.command(MIA, "case reason", options.clone(), Value::Null).await;
    assert!(bot.answer(&id).await.contains("Only the moderator of the case"));
    let id = bot.command(MOD, "case reason", options, Value::Null).await;
    bot.answer(&id).await;
    let id = bot.command(MOD, "case view", json!([number("number", 1)]), Value::Null).await;
    assert!(bot.answer(&id).await.contains("**Reason** changed"));
}

#[sqlx::test]
async fn purge_leaves_out_what_discord_refuses(pool: PgPool) {
    let mut bot = start(pool).await;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64;
    let id_at = |millis: u64| ((millis - 1_420_070_400_000) << 22).to_string();
    let day = 24 * 60 * 60 * 1000;
    let (new, newer, old) = (id_at(now - day), id_at(now), id_at(now - 15 * day));
    let list = json!([message(&newer, MIA, "a"), message(&new, MIA, "b"), message(&old, MIA, "c")]);
    bot.discord.rest.once("GET", "/channels/60/messages", Reply::json(list));
    let id = bot.command(MOD, "purge", json!([number("amount", 3)]), Value::Null).await;
    assert!(bot.answer(&id).await.contains("Deleted 2 messages. Skipped 1"));
    let body = bot.request("POST", "/channels/60/messages/bulk-delete").await.json();
    assert_eq!(body, json!({ "messages": [newer, new] }));

    bot.discord.rest.once("GET", "/channels/60/messages", Reply::json(json!([message(&new, MIA, "b")])));
    let id = bot.command(MOD, "purge", json!([number("amount", 1)]), Value::Null).await;
    assert!(bot.answer(&id).await.contains("Deleted 1 message."));
    bot.request("DELETE", &format!("/channels/60/messages/{new}")).await;
}

#[sqlx::test]
async fn edits_and_deletes_show_the_old_text(pool: PgPool) {
    let mut bot = start(pool).await;
    bot.log_to(LOG).await;
    bot.dispatch("MESSAGE_CREATE", message("100", MIA, "first")).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    // A link preview changes nothing that anybody wrote.
    bot.dispatch("MESSAGE_UPDATE", message("100", MIA, "first")).await;
    bot.quiet("POST", "/channels/61/messages").await;

    bot.dispatch("MESSAGE_UPDATE", message("100", MIA, "second\n@everyone")).await;
    let entry = bot.sent(LOG).await;
    assert!(text_of(&entry).contains("> first") && text_of(&entry).contains("> second\n> @everyone"));
    assert_eq!(entry["allowed_mentions"], json!({ "parse": [], "replied_user": false }));

    bot.dispatch("MESSAGE_DELETE", json!({ "id": "100", "channel_id": CHANNEL, "guild_id": GUILD })).await;
    let entry = text_of(&bot.sent(LOG).await);
    assert!(entry.contains("Message deleted") && entry.contains("<@9>") && entry.contains("> second"), "{entry}");
    bot.dispatch("MESSAGE_DELETE", json!({ "id": "101", "channel_id": CHANNEL, "guild_id": GUILD })).await;
    assert!(text_of(&bot.sent(LOG).await).contains("too old"));

    // The log does not log itself, nor what nobody asked for.
    bot.dispatch("MESSAGE_DELETE", json!({ "id": "102", "channel_id": LOG, "guild_id": GUILD })).await;
    bot.quiet("POST", "/channels/61/messages").await;
    let id = bot.select(MOD, "logs:topics", &["Server"]).await;
    assert_eq!(bot.response(&id).await["type"], 7);
    bot.dispatch("MESSAGE_DELETE", json!({ "id": "100", "channel_id": CHANNEL, "guild_id": GUILD })).await;
    bot.quiet("POST", "/channels/61/messages").await;
    let role = json!({ "id": "84", "name": "helper" });
    bot.dispatch("GUILD_ROLE_CREATE", json!({ "guild_id": GUILD, "role": role })).await;
    assert!(text_of(&bot.sent(LOG).await).contains("Role created"));
    bot.dispatch("GUILD_ROLE_DELETE", json!({ "guild_id": GUILD, "role_id": "84" })).await;
    assert!(text_of(&bot.sent(LOG).await).contains("helper (84)"));
}
