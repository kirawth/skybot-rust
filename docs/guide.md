# Guide

How to set up each feature in your server, and how to look after a running bot. To install SkyBot, start with the [README](../README.md#quick-start).

- [Before you start](#before-you-start)
- [Logging](#logging)
- [Tickets](#tickets)
- [Welcome messages and autoroles](#welcome-messages-and-autoroles)
- [Moderation](#moderation)
- [Reminders](#reminders)
- [Running it as a service](#running-it-as-a-service)
- [Updating](#updating)
- [Backups](#backups)
- [Troubleshooting](#troubleshooting)

## Before you start

Discord doesn't let a bot act on anyone whose top role is level with or above its own. In **Server Settings > Roles**, drag the bot's role above the roles it should moderate or give out.

Durations are written like `10m`, `2h`, `3d` or `1w`, and can be combined: `1h 30m`.

`/settings` shows how everything is set up.

## Logging

```text
/logs set channel channel:#mod-log
```

SkyBot needs View Channel and Send Messages there, and tells you if one is missing. Make the channel private, since deleted messages show up in it.

`/logs topics` opens a menu where you pick what is logged:

| Topic | What is in it |
|---|---|
| Messages | Edited and deleted messages |
| Members | Joins, leaves, and bans made without SkyBot |
| Server | Roles and channels that are created or deleted |
| Moderation | The cases made with SkyBot |
| Tickets | Opened and closed tickets |

Messages from bots and from the log channel itself are not logged. If a message was sent before the bot started, or long ago, its old text is shown as unavailable.

## Tickets

1. Create a category for tickets and a role for the people who answer them.
2. Tell SkyBot about them. `transcripts` is optional:

   ```text
   /ticket setup category:Tickets staff:@Support transcripts:#ticket-archive
   ```

3. Go to the channel where members should open tickets and run `/ticket panel`. You can give it your own `title` and `text`.

The button opens a form that asks for a subject and the details. Each ticket is a private channel for the member, the staff role and the bot, and a member can have one open ticket at a time. Server administrators can see every channel, including tickets.

Staff can press **Claim** to show who takes care of a ticket, and let others in with `/ticket add`. The member who opened the ticket and anyone with the staff role can close it and give a reason. SkyBot posts the transcript first and then deletes the channel. If the transcript can't be posted, the channel stays.

## Welcome messages and autoroles

```text
/welcome set channel:#welcome message:Welcome to {server}, {user}! You are member {count}.
/welcome test
```

| Placeholder | Becomes |
|---|---|
| `{user}` | A mention of the new member |
| `{username}` | Their username |
| `{server}` | The server name |
| `{count}` | The number of members |

Write `\n` for a new line.

`/autorole add` takes one role at a time, up to five. The role has to be below both the bot's top role and yours. If the server uses membership screening, members get the roles once they have finished it.

## Moderation

Every ban, unban, kick, timeout and warning gets a case number that counts up per server. The reason is saved with the case, and Discord's audit log shows it next to the moderator's name.

You can't moderate yourself, the bot, the server owner, or anyone whose top role is level with or above yours.

`/ban duration:7d` lifts the ban after a week. If the bot is offline at that moment, it does so when it is back. A new ban or `/unban` replaces the old end.

`/case reason` changes the reason of a case in SkyBot. Only the moderator who made the case and people with Manage Server can do that. Discord's audit log keeps the first reason.

`/purge` skips messages older than 14 days, because Discord doesn't let bots delete those in bulk.

## Reminders

A reminder arrives in the channel where it was made, or as a direct message if SkyBot can't post there any more. Its buttons bring it back in 10 minutes, in an hour or tomorrow. They work for a day.

Reminders that were due while the bot was offline arrive when it is back.

## Running it as a service

With Docker, the bot already runs in the background and starts again after a crash or a reboot of Docker, but not after `?gyo shutdown`.

Without Docker, on a Linux server with systemd:

```sh
cargo build --release
sudo install -D target/release/skybot /opt/skybot/skybot
sudo install -m 600 .env /opt/skybot/.env
sudo cp deploy/skybot.service /etc/systemd/system/
sudo systemctl daemon-reload
sudo systemctl enable --now skybot
```

`journalctl -u skybot -f` shows the output.

Run only one SkyBot per database. Two would both send every reminder.

## Updating

Get the new version with `git pull`, then:

| You run it with | Commands |
|---|---|
| Docker | `docker compose up -d --build` |
| systemd | `cargo build --release`, `sudo install target/release/skybot /opt/skybot/skybot`, `sudo systemctl restart skybot` |
| Cargo | `cargo run --release` |

The database is updated when the bot starts. Make a backup first.

## Backups

Everything is in the PostgreSQL database. The bot can keep running while you back it up.

```sh
# Docker
docker compose exec -T database pg_dump --username skybot --format custom skybot > skybot.dump
# Your own PostgreSQL
pg_dump --format custom --file skybot.dump "postgres://skybot:PASSWORD@localhost/skybot"
```

To restore it, stop the bot first:

```sh
# Docker
docker compose stop skybot
docker compose exec -T database pg_restore --username skybot --clean --if-exists --dbname skybot < skybot.dump
docker compose start skybot
# Your own PostgreSQL
pg_restore --clean --if-exists --dbname "postgres://skybot:PASSWORD@localhost/skybot" skybot.dump
```

## Troubleshooting

**The bot says `DISCORD_TOKEN is missing`.** Check that `.env` is in the folder where you start the bot and that the token comes right after `DISCORD_TOKEN=`.

**The bot says it could not open the database.** Check `DATABASE_URL`, and that PostgreSQL runs and accepts the password. Characters such as `@`, `/` or `#` in a password have to be written [percent-encoded](https://developer.mozilla.org/en-US/docs/Glossary/Percent-encoding).

**Discord refused the connection.** Turn on both privileged intents on the Bot page of the developer portal, then start the bot again.

**The slash commands don't show up.** Reload Discord. If they are still missing, invite the bot again with the link in the README, which includes the `applications.commands` scope.

**Every command shows up twice.** You used `DEV_GUILD_ID` after registering the commands everywhere, or the other way round. Commands in one server and commands everywhere are separate lists. To clear the list of one server, put its ID in this console command:

```text
?gyo rest.put("/applications/" + client.id + "/guilds/SERVER_ID/commands", [])
```

**SkyBot says a role is not below its own.** Move the bot's role higher in **Server Settings > Roles**.

**The bot stays off after `?gyo shutdown`.** That is intended. Start it again with `docker compose start skybot` or `sudo systemctl start skybot`.

**Something else went wrong.** Set `RUST_LOG=debug` in `.env` and start the bot again. The log has neither tokens nor messages in it.
