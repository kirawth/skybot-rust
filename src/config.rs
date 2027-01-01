//! Settings from environment variables.

use kido::model::{GuildId, UserId};

/// Has no `Debug`, so that the token cannot end up in the log.
pub struct Config {
    pub token: String,
    pub database_url: String,
    pub owners: Vec<UserId>,
    pub dev_guild: Option<GuildId>,
}

impl Config {
    /// Reads and checks the settings. The error lists every problem, one per line.
    pub fn read(variable: impl Fn(&str) -> Option<String>) -> Result<Self, String> {
        let read = |name| variable(name).map(|value| value.trim().to_owned()).filter(|value| !value.is_empty());
        let mut problems = Vec::new();

        let token = read("DISCORD_TOKEN").unwrap_or_default();
        if token.is_empty() {
            problems.push("DISCORD_TOKEN is missing.");
        } else if token.split('.').count() != 3 {
            problems.push("DISCORD_TOKEN does not look like a bot token.");
        }

        let database_url = read("DATABASE_URL").unwrap_or_default();
        if !database_url.starts_with("postgres://") && !database_url.starts_with("postgresql://") {
            problems.push("DATABASE_URL must be set and start with postgres://.");
        }

        let owners = read("OWNER_IDS").unwrap_or_default();
        let owners =
            owners.split(',').map(str::trim).filter(|id| !id.is_empty()).map(snowflake).collect::<Option<Vec<_>>>();
        if owners.is_none() {
            problems.push("OWNER_IDS must be user IDs separated by commas.");
        }

        let dev_guild = read("DEV_GUILD_ID").map(|id| snowflake(&id));
        if dev_guild == Some(None) {
            problems.push("DEV_GUILD_ID must be a server ID.");
        }

        if !problems.is_empty() {
            return Err(problems.join("\n"));
        }
        Ok(Self { token, database_url, owners: owners.unwrap_or_default(), dev_guild: dev_guild.flatten() })
    }
}

fn snowflake<T: From<u64>>(text: &str) -> Option<T> {
    (17..=20).contains(&text.len()).then(|| text.parse().ok().map(T::from))?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(variables: &[(&str, &str)]) -> Result<Config, String> {
        Config::read(|name| variables.iter().find(|(key, _)| *key == name).map(|(_, value)| value.to_string()))
    }

    const NEEDED: [(&str, &str); 2] = [("DISCORD_TOKEN", "a.b.c"), ("DATABASE_URL", "postgres://localhost/skybot")];

    #[test]
    fn owners_and_dev_guild_are_optional() {
        let config = read(&NEEDED).ok().unwrap();
        assert!(config.owners.is_empty() && config.dev_guild.is_none());

        let ids = [("OWNER_IDS", "123456789012345678, 234567890123456789,"), ("DEV_GUILD_ID", " 345678901234567890 ")];
        let config = read(&[NEEDED.as_slice(), &ids].concat()).ok().unwrap();
        assert_eq!(config.owners, [UserId::new(123456789012345678), UserId::new(234567890123456789)]);
        assert_eq!(config.dev_guild, Some(GuildId::new(345678901234567890)));
    }

    #[test]
    fn every_problem_is_listed_at_once() {
        let problems = read(&[("DISCORD_TOKEN", " "), ("OWNER_IDS", "mia"), ("DEV_GUILD_ID", "1")]).err().unwrap();
        for name in ["DISCORD_TOKEN is missing", "DATABASE_URL", "OWNER_IDS", "DEV_GUILD_ID"] {
            assert!(problems.contains(name), "{problems}");
        }
        // What was entered may be a secret in the wrong place.
        assert!(!read(&[("DISCORD_TOKEN", "hunter2")]).err().unwrap().contains("hunter2"));
    }
}
