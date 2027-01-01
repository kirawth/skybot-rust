# Contributing

Bug fixes and small improvements are welcome. For a new feature, open an issue first so we can agree on it before you write the code.

## Getting started

Follow the [quick start](README.md#quick-start) with a test bot, and set `DEV_GUILD_ID` to a test server, so that command changes show up there at once.

The tests need no Discord, but a PostgreSQL. Each one makes a database of its own there and removes it again:

```sh
docker run --detach --name skybot-tests --publish 5433:5432 --env POSTGRES_HOST_AUTH_METHOD=trust postgres:18-alpine
DATABASE_URL=postgres://postgres@localhost:5433/postgres cargo test
```

## Before you open a pull request

```sh
cargo fmt
cargo clippy --all-targets -- -D warnings
cargo test
```

- A feature is one file in `src/features`. Its `install` function adds what it brings, and the list in `src/features/mod.rs` has the commands, for Discord and for `/help`.
- Put SQL in `src/db` and test it in `tests/database.rs`. Change the schema with a new file in `migrations`, never in one that was released.
- Values in custom IDs come from the user. Check in the handler that they may do what they ask for.
- Messages notify nobody unless they say so with `allowed_mentions`. Keep it that way, and never log message content.
- Add a test when you change permissions, case numbers, tickets, reminders or mentions.
- Write commit messages like `fix: keep the ticket when the transcript fails`, following [Conventional Commits](https://www.conventionalcommits.org).
- Add a line to `CHANGELOG.md` if users will notice the change.
