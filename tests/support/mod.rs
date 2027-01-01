//! Runs the bot against a fake Discord and a database of its own.

#![allow(dead_code, reason = "each test file uses a part of this")]
#![allow(clippy::unwrap_used, clippy::indexing_slicing, reason = "a failure here is a failed test")]

use std::time::Duration;

use kido::client::Running;
use kido::model::UserId;
use kido_test::{APPLICATION_ID, Connection, FakeDiscord, Received, Reply};
use serde_json::{Value, json};
use skybot::app::App;
use skybot::config::Config;
use skybot::db::Database;
use sqlx::PgPool;

pub const GUILD: &str = "50";
pub const CHANNEL: &str = "60";
pub const LOG: &str = "61";
pub const OWNER: &str = "7";
/// A moderator and member of the ticket staff.
pub const MOD: &str = "8";
/// A member without roles.
pub const MIA: &str = "9";
const MOD_ROLE: &str = "81";
const BOT_ROLE: &str = "82";
pub const STAFF_ROLE: &str = "83";

pub struct Bot {
    pub discord: FakeDiscord,
    pub gateway: Connection,
    pub running: Running<App>,
    pub database: Database,
    next: u64,
}

pub fn config(owners: Vec<UserId>) -> Config {
    Config { token: "test.to.ken".into(), database_url: "postgres://secret".into(), owners, dev_guild: None }
}

pub async fn start(pool: PgPool) -> Bot {
    start_with(pool, config(Vec::new())).await
}

pub async fn start_with(pool: PgPool, config: Config) -> Bot {
    let discord = FakeDiscord::start().await;
    let role = |id: &str, position: i32| json!({ "id": id, "name": format!("role{id}"), "position": position });
    let guild = json!({
        "id": GUILD, "name": "Karakura", "owner_id": OWNER, "approximate_member_count": 42,
        "roles": [role(GUILD, 0), role(MOD_ROLE, 5), role(STAFF_ROLE, 3), role(BOT_ROLE, 8)],
    });
    discord.rest.always("GET", "/guilds/50", Reply::json(guild));
    let bot = json!({ "user": user(&APPLICATION_ID.to_string()), "roles": [BOT_ROLE] });
    discord.rest.always("GET", &format!("/guilds/50/members/{APPLICATION_ID}"), Reply::json(bot));

    let database = Database::from(pool);
    let bot = skybot::build(&config, database.clone()).api_url(discord.rest.url());
    let running = bot.start().await.unwrap();
    let gateway = discord.gateway.accept_ready().await;
    Bot { discord, gateway, running, database, next: 1000 }
}

pub fn user(id: &str) -> Value {
    json!({ "id": id, "username": format!("user{id}"), "discriminator": "0" })
}

pub fn member(id: &str) -> Value {
    let roles = if id == MOD { json!([MOD_ROLE, STAFF_ROLE]) } else { json!([]) };
    // Every permission, because Discord checks those of commands.
    let permissions = if id == MIA { "0".to_owned() } else { u64::MAX.to_string() };
    json!({ "user": user(id), "roles": roles, "permissions": permissions, "joined_at": "2026-01-01T00:00:00+00:00" })
}

/// A user as an option, in the server if `member` says so.
pub fn pick(name: &str, id: &str, member: Option<Value>) -> (Value, Value) {
    let members = member.map(|member| json!({ id: member })).unwrap_or_default();
    (json!({ "name": name, "type": 6, "value": id }), json!({ "users": { id: user(id) }, "members": members }))
}

pub fn text(name: &str, value: &str) -> Value {
    json!({ "name": name, "type": 3, "value": value })
}

pub fn number(name: &str, value: i64) -> Value {
    json!({ "name": name, "type": 4, "value": value })
}

pub fn message(id: &str, author: &str, content: &str) -> Value {
    json!({
        "id": id, "channel_id": CHANNEL, "guild_id": GUILD, "content": content, "author": user(author), "type": 0,
        "timestamp": "2027-01-01T00:00:00+00:00",
    })
}

impl Bot {
    async fn interaction(&mut self, kind: u8, by: &str, channel: &str, data: Value) -> String {
        self.next += 1;
        let id = self.next.to_string();
        let mut interaction = json!({
            "id": id, "application_id": APPLICATION_ID.to_string(), "type": kind, "token": format!("token{id}"),
            "version": 1, "guild_id": GUILD, "channel_id": channel, "data": data, "member": member(by),
            "app_permissions": u64::MAX.to_string(),
        });
        if kind == 3 {
            interaction["message"] = message("70", &APPLICATION_ID.to_string(), "");
        }
        self.gateway.dispatch("INTERACTION_CREATE", interaction).await;
        id
    }

    /// Uses a command such as `warnings list`.
    pub async fn command(&mut self, by: &str, path: &str, options: Value, resolved: Value) -> String {
        self.command_in(CHANNEL, by, path, options, resolved).await
    }

    pub async fn command_in(
        &mut self,
        channel: &str,
        by: &str,
        path: &str,
        mut options: Value,
        resolved: Value,
    ) -> String {
        let mut names: Vec<_> = path.split(' ').collect();
        let name = names.remove(0);
        for (depth, sub) in names.iter().rev().enumerate() {
            options = json!([{ "name": sub, "type": depth + 1, "options": options }]);
        }
        let resolved = if resolved.is_null() { json!({}) } else { resolved };
        let data = json!({ "id": "1", "name": name, "type": 1, "options": options, "resolved": resolved });
        self.interaction(2, by, channel, data).await
    }

    pub async fn click(&mut self, by: &str, channel: &str, custom_id: &str) -> String {
        self.interaction(3, by, channel, json!({ "custom_id": custom_id, "component_type": 2 })).await
    }

    pub async fn select(&mut self, by: &str, custom_id: &str, values: &[&str]) -> String {
        let data = json!({ "custom_id": custom_id, "component_type": 3, "values": values });
        self.interaction(3, by, CHANNEL, data).await
    }

    pub async fn submit(&mut self, by: &str, channel: &str, custom_id: &str, fields: &[(&str, &str)]) -> String {
        let fields: Vec<_> = fields
            .iter()
            .map(|(name, value)| json!({ "type": 18, "component": { "type": 4, "custom_id": name, "value": value } }))
            .collect();
        self.interaction(5, by, channel, json!({ "custom_id": custom_id, "components": fields })).await
    }

    /// The first response to an interaction.
    pub async fn response(&self, id: &str) -> Value {
        self.discord.rest.take("POST", &format!("/interactions/{id}/token{id}/callback")).await.json()
    }

    /// The text of an answer, whether it came at once or after "thinking".
    pub async fn answer(&self, id: &str) -> String {
        let response = self.response(id).await;
        match response["type"].as_u64() {
            Some(4 | 7) => text_of(&response["data"]),
            Some(5) => text_of(&self.request("PATCH", "/messages/@original").await.json()),
            kind => panic!("{kind:?} is not an answer: {response}"),
        }
    }

    pub async fn request(&self, method: &str, suffix: &str) -> Received {
        self.discord.rest.take(method, suffix).await
    }

    /// The next message that the bot sent to a channel.
    pub async fn sent(&self, channel: &str) -> Value {
        self.request("POST", &format!("/channels/{channel}/messages")).await.json()
    }

    pub async fn log_to(&self, channel: &str) {
        let (guild, channel) = (GUILD.parse().unwrap(), channel.parse().unwrap());
        self.database.set_log_channel(guild, channel).await.unwrap();
    }

    pub async fn dispatch(&mut self, event: &str, data: Value) {
        self.gateway.dispatch(event, data).await;
    }

    /// Checks that no such request arrives for a while.
    pub async fn quiet(&self, method: &str, suffix: &str) {
        tokio::time::sleep(Duration::from_millis(200)).await;
        let requests = self.discord.rest.received(method, suffix);
        assert!(requests.is_empty(), "{requests:?}");
    }
}

/// All text in a message made of components.
pub fn text_of(message: &Value) -> String {
    fn collect(component: &Value, lines: &mut Vec<String>) {
        lines.extend(component["content"].as_str().map(str::to_owned));
        for inside in component["components"].as_array().into_iter().flatten() {
            collect(inside, lines);
        }
    }
    let mut lines = Vec::new();
    collect(message, &mut lines);
    lines.join("\n")
}
