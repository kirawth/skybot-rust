# Changelog

Notable changes to SkyBot for Rust. Versions follow [Semantic Versioning](https://semver.org).

## 1.0.0

The first release. It has every feature of [SkyBot 1.0.0 for Node.js](https://github.com/kirawth/skybot) and keeps its data in PostgreSQL instead of SQLite. Data is not carried over.

New compared with that version:

- Replies, logs, tickets and reminders as Components V2 cards
- Bans that end by themselves, with `/ban duration`
- `/case view`, `list` and `reason`, and pages for long lists of cases and warnings
- `/logs topics` to pick what is logged, with tickets as a new topic
- A form for new tickets, a claim button, a reason when closing, and your own title and text for the panel
- Buttons that snooze a reminder
- `/settings`, a `/help` with a menu, and **User info** when you right-click a user
- `/embed` posts cards, or classic embeds with `style`
- The developer console is [gyo](https://crates.io/crates/gyo) instead of byaku, with read-only SQL
