<p align="center">
  <img src="assets/banner.svg" alt="SkyBot: moderation, logs, tickets and everyday tools for Discord" width="100%">
</p>

<p align="center">
  <a href="https://github.com/kirawth/skybot-rust/actions/workflows/ci.yml"><img src="https://github.com/kirawth/skybot-rust/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-4a7fa5" alt="MIT license"></a>
  <img src="https://img.shields.io/badge/rust-1.94%2B-4a7fa5" alt="Rust 1.94 or newer">
  <img src="https://img.shields.io/badge/PostgreSQL-14%2B-4a7fa5" alt="PostgreSQL 14 or newer">
</p>

<p align="center">
  <a href="#quick-start">Quick start</a> ·
  <a href="#commands">Commands</a> ·
  <a href="#configuration">Configuration</a> ·
  <a href="docs/guide.md">Guide</a> ·
  <a href="CONTRIBUTING.md">Contributing</a> ·
  <a href="CHANGELOG.md">Changelog</a>
</p>

SkyBot is a Discord bot that you host yourself: one program and one PostgreSQL database, without a dashboard or telemetry. It is the Rust edition of [SkyBot for Node.js](https://github.com/kirawth/skybot), does everything that one does, and is built with [Kido](https://github.com/kirawth/kido).

## Features

| | |
|---|---|
| **Moderation** | Bans, kicks, timeouts and warnings, each saved as a numbered case. Bans can end by themselves |
| **Logging** | Edited and deleted messages, members, roles, channels, cases and tickets in one channel. Pick the topics you want |
| **Tickets** | Private channels opened with a button and a form. Staff can claim them, and a transcript stays when they close |
| **Welcome** | A welcome message and up to five roles for new members, also with membership screening |
| **Everyday tools** | AFK status, reminders you can snooze, polls, cards and embeds |

Replies are built with Discord's [Components V2](https://docs.discord.com/developers/components/overview): cards with buttons, menus and pages.

## Quick start

### 1. Create the bot

1. Open the [Discord developer portal](https://discord.com/developers/applications) and create an application.
2. On the **Bot** page, turn on **Server Members Intent** and **Message Content Intent**. Then reset the token and copy it.
3. Invite the bot with this link. Replace `APPLICATION_ID` with the ID on the **General Information** page.

   ```text
   https://discord.com/oauth2/authorize?client_id=APPLICATION_ID&scope=bot+applications.commands&permissions=564324611517462
   ```

4. In your server's role settings, move the bot's role above the roles it should moderate or hand out.

### 2. Get the code

```sh
git clone https://github.com/kirawth/skybot-rust.git
cd skybot-rust
cp .env.example .env
```

Open `.env` and paste the token after `DISCORD_TOKEN=`.

### 3. Run it

**With Docker**, which brings its own database:

```sh
docker compose up -d --build
docker compose logs -f skybot
```

**With Rust and your own PostgreSQL.** Create a user and a database, put them into `DATABASE_URL` in `.env`, and start the bot:

```sh
createuser --pwprompt skybot
createdb --owner skybot skybot
cargo run --release
```

The log says `SkyBot is online` when it is ready. Try `/help` in your server, then follow the [guide](docs/guide.md) to set up logging, tickets and welcome messages. It also shows how to run SkyBot as a [systemd service](docs/guide.md#running-it-as-a-service).

## Commands

The last column is the permission a member needs. You can limit commands to certain roles or channels in **Server Settings > Integrations**.

### Moderation

| Command | What it does | Permission |
|---|---|---|
| `/ban` | Ban a user, even one who isn't in the server, for good or for a time | Ban Members |
| `/unban` | Lift a ban | Ban Members |
| `/kick` | Kick a member | Kick Members |
| `/timeout`, `/untimeout` | Stop a member from talking for up to 28 days, or let them talk again | Timeout Members |
| `/warn` | Warn a member | Timeout Members |
| `/warnings list`, `remove` | See or remove warnings | Timeout Members |
| `/case view`, `list`, `reason` | Look up cases, or change the reason of your own | Timeout Members |
| `/purge` | Delete up to 100 recent messages | Manage Messages |

### Server setup

| Command | What it does | Permission |
|---|---|---|
| `/settings` | See how everything is set up | Manage Server |
| `/logs set channel`, `topics`, `disable`, `status` | Choose where the log goes and what is in it | Manage Server |
| `/welcome set`, `disable`, `test` | Welcome new members | Manage Server |
| `/autorole add`, `remove`, `list` | Give roles to new members | Manage Roles |
| `/ticket setup`, `panel` | Set up tickets and post the button | Manage Server |
| `/ticket add`, `remove` | Let a member into a ticket, or take them out | Ticket staff role |
| `/ticket close` | Close a ticket | Its opener or the staff role |

### Everyday tools

| Command | What it does | Permission |
|---|---|---|
| `/afk` | Tell people who mention you that you are away | Everyone |
| `/remind create`, `list`, `delete` | Set reminders up to a year ahead | Everyone |
| `/poll` | Start a Discord poll | Create Polls |
| `/embed` | Post a card or a classic embed | Manage Messages |
| `/say` | Post a message as the bot | Manage Messages |

`/help`, `/ping`, `/about`, `/userinfo`, `/serverinfo` and `/avatar` are open to everyone. So is **Apps > User info** when you right-click a user.

### Developer console

> [!WARNING]
> The console can read the bot's files and database, and do anything on Discord that the bot can. Only put accounts you fully trust in `OWNER_IDS`.

It comes from [gyo](https://crates.io/crates/gyo) and isn't loaded at all while `OWNER_IDS` is empty. Use `/gyo`, the `?gyo` prefix, or mention the bot.

| Message | What it does |
|---|---|
| `?gyo help` | List everything gyo can do |
| `?gyo cmd sync` | Register the slash commands again |
| `?gyo sql select count(*) from cases` | Query the database. Nothing can be changed this way |
| `?gyo servers` | List the servers the bot is in |
| `?gyo shutdown` | Shut the bot down cleanly |

## Configuration

Settings come from the environment or from `.env`, and are read when the bot starts.

| Variable | Required | What it does |
|---|---|---|
| `DISCORD_TOKEN` | Yes | The bot token |
| `DATABASE_URL` | Yes | The PostgreSQL database, version 14 or newer. Docker Compose sets it |
| `OWNER_IDS` | No | User IDs, separated by commas, that may use the [developer console](#developer-console) |
| `DEV_GUILD_ID` | No | A server ID. Slash commands are then registered in that server only. For development |
| `RUST_LOG` | No | How much to log: `error`, `warn`, `info` (default) or `debug` |

SkyBot can't connect without the two privileged intents from step 1. It needs **Server Members** for welcome messages, autoroles and the log of joins and leaves, and **Message Content** for the log of edited and deleted messages, transcripts and the `?gyo` prefix.

## Privacy

The database holds settings, cases, tickets with their subject, reminders and AFK texts. The latest 20,000 messages are kept in memory, so that the log can show what was edited or deleted, and never reach the database or the bot's own output. If you turn on logging or transcripts, their text is posted in the Discord channels you choose.

## Project layout

```text
migrations          The database schema, applied when the bot starts
src/features        One file per feature, with its commands, buttons and events
src/db              All queries
src/permissions.rs  Who may do what to whom
src/jobs.rs         Reminders and bans that end
src/ui.rs           How replies look
tests               Whole flows against a stand-in for Discord and a real PostgreSQL
```

## Contributing

Bug reports and small improvements are welcome. Read [CONTRIBUTING.md](CONTRIBUTING.md) first, and report security problems as described in [SECURITY.md](SECURITY.md).

## Credits

Made by [Hasibur Rahman](https://h4sib.pro/). Built with [Kido](https://github.com/kirawth/kido), [gyo](https://crates.io/crates/gyo) and [SQLx](https://github.com/launchbadge/sqlx).

[MIT license](LICENSE)
