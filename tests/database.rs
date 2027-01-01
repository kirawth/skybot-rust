//! The queries, against a real PostgreSQL. Every test gets an empty database.

#![allow(clippy::unwrap_used, reason = "a failure here is a failed test")]

use std::time::Duration;

use kido::model::{ChannelId, GuildId, RoleId, UserId};
use skybot::db::{CaseKind, Database, LogTopic, NewCase, TicketSettings};
use sqlx::PgPool;

const GUILD: GuildId = GuildId::new(1);
const MIA: UserId = UserId::new(2);
const LEO: UserId = UserId::new(3);
const CHANNEL: ChannelId = ChannelId::new(4);
const HOUR: Duration = Duration::from_secs(3600);

fn case(kind: CaseKind) -> NewCase<'static> {
    NewCase { guild: GUILD, kind, target: MIA, moderator: LEO, reason: None, lasts: None }
}

#[sqlx::test]
async fn cases_are_numbered_without_gaps_in_each_server(pool: PgPool) {
    let database = Database::from(pool);
    let saving: Vec<_> = (0..20)
        .map(|_| {
            let database = database.clone();
            tokio::spawn(async move { database.create_case(case(CaseKind::Kick)).await.unwrap().number })
        })
        .collect();
    let mut numbers = Vec::new();
    for saving in saving {
        numbers.push(saving.await.unwrap());
    }
    numbers.sort_unstable();
    assert_eq!(numbers, (1..=20).collect::<Vec<_>>());

    let elsewhere = NewCase { guild: GuildId::new(9), ..case(CaseKind::Kick) };
    assert_eq!(database.create_case(elsewhere).await.unwrap().number, 1);
}

#[sqlx::test]
async fn removed_warnings_keep_their_number(pool: PgPool) {
    let database = Database::from(pool);
    for kind in [CaseKind::Warn, CaseKind::Warn, CaseKind::Ban] {
        database.create_case(case(kind)).await.unwrap();
    }
    assert!(database.remove_warning(GUILD, 2).await.unwrap());
    assert!(!database.remove_warning(GUILD, 2).await.unwrap(), "already removed");
    assert!(!database.remove_warning(GUILD, 3).await.unwrap(), "not a warning");

    let (warnings, total) = database.cases_of(GUILD, MIA, true, (10, 0)).await.unwrap();
    assert_eq!((warnings.len(), total, warnings.first().unwrap().number), (1, 1, 1));
    let (cases, total) = database.cases_of(GUILD, MIA, false, (2, 0)).await.unwrap();
    assert_eq!((cases.iter().map(|case| case.number).collect::<Vec<_>>(), total), (vec![3, 2], 3));
    assert!(database.case(GUILD, 2).await.unwrap().unwrap().removed_at.is_some());
    assert_eq!(database.create_case(case(CaseKind::Warn)).await.unwrap().number, 4);

    database.set_case_reason(GUILD, 1, "spam").await.unwrap();
    assert_eq!(database.case(GUILD, 1).await.unwrap().unwrap().reason.as_deref(), Some("spam"));
}

#[sqlx::test]
async fn only_the_latest_ban_decides_when_it_ends(pool: PgPool) {
    let database = Database::from(pool);
    let now = NewCase { lasts: Some(Duration::ZERO), ..case(CaseKind::Ban) };
    let temporary = database.create_case(now).await.unwrap();
    assert!(temporary.expires_at.is_some());
    let expired = database.expired_bans().await.unwrap();
    assert_eq!(expired.iter().map(|ban| (ban.user, ban.case)).collect::<Vec<_>>(), [(MIA, 1)]);

    database.postpone_unban(*expired.first().unwrap(), HOUR).await.unwrap();
    assert!(database.expired_bans().await.unwrap().is_empty());

    for cancels in [CaseKind::Ban, CaseKind::Unban] {
        database.create_case(now).await.unwrap();
        database.create_case(case(cancels)).await.unwrap();
        assert!(database.expired_bans().await.unwrap().is_empty(), "{cancels:?}");
    }
    // A timeout ends by itself.
    database.create_case(NewCase { kind: CaseKind::Timeout, ..now }).await.unwrap();
    assert!(database.expired_bans().await.unwrap().is_empty());
}

#[sqlx::test]
async fn a_member_has_one_open_ticket(pool: PgPool) {
    let database = Database::from(pool);
    let id = database.reserve_ticket(GUILD, MIA, "help").await.unwrap().unwrap();
    assert_eq!(database.reserve_ticket(GUILD, MIA, "help").await.unwrap(), None);
    assert!(database.reserve_ticket(GUILD, LEO, "help").await.unwrap().is_some());

    database.set_ticket_channel(id, CHANNEL).await.unwrap();
    database.release_unfinished_tickets().await.unwrap();
    assert!(database.open_ticket_of(GUILD, LEO).await.unwrap().is_none());
    assert_eq!(database.open_ticket_in(CHANNEL).await.unwrap().unwrap().opener, MIA);

    assert!(database.claim_ticket(id, LEO).await.unwrap());
    assert!(!database.claim_ticket(id, MIA).await.unwrap());
    assert_eq!(database.open_ticket_in(CHANNEL).await.unwrap().unwrap().claimed_by, Some(LEO));

    database.close_ticket_in(CHANNEL).await.unwrap();
    assert!(database.open_ticket_in(CHANNEL).await.unwrap().is_none());
    assert!(database.reserve_ticket(GUILD, MIA, "again").await.unwrap().is_some());
}

#[sqlx::test]
async fn reminders_are_limited_delivered_once_and_can_be_snoozed(pool: PgPool) {
    let database = Database::from(pool);
    let create = |wait| database.create_reminder(MIA, CHANNEL, "stretch", wait, 2);
    let due = create(Duration::ZERO).await.unwrap().unwrap();
    create(HOUR).await.unwrap().unwrap();
    assert!(create(HOUR).await.unwrap().is_none(), "over the limit");

    assert_eq!(database.due_reminders().await.unwrap().len(), 1);
    assert!(database.snooze_reminder(due.id, MIA, HOUR).await.unwrap().is_none(), "not delivered yet");
    database.mark_delivered(due.id).await.unwrap();
    assert!(database.due_reminders().await.unwrap().is_empty());
    assert_eq!(database.reminders(MIA).await.unwrap().len(), 1);

    database.delete_old_reminders().await.unwrap();
    assert!(database.snooze_reminder(due.id, LEO, HOUR).await.unwrap().is_none(), "somebody else's");
    assert!(database.snooze_reminder(due.id, MIA, HOUR).await.unwrap().is_some());
    assert!(!database.delete_reminder(due.id, LEO).await.unwrap());
    assert!(database.delete_reminder(due.id, MIA).await.unwrap());
}

#[sqlx::test]
async fn settings_are_replaced_and_cleared(pool: PgPool) {
    let database = Database::from(pool);
    assert!(!database.set_log_topics(GUILD, &[]).await.unwrap(), "logging is off");
    database.set_log_channel(GUILD, CHANNEL).await.unwrap();
    assert_eq!(database.log_settings(GUILD).await.unwrap().unwrap().topics, LogTopic::ALL);
    assert!(database.set_log_topics(GUILD, &[LogTopic::Tickets]).await.unwrap());
    database.set_log_channel(GUILD, ChannelId::new(5)).await.unwrap();
    let settings = database.log_settings(GUILD).await.unwrap().unwrap();
    assert_eq!((settings.channel, settings.topics), (ChannelId::new(5), vec![LogTopic::Tickets]));
    assert!(database.clear_log_settings(GUILD).await.unwrap() && !database.clear_log_settings(GUILD).await.unwrap());

    for transcripts in [Some(CHANNEL), None] {
        let settings = TicketSettings { category: CHANNEL, staff_role: RoleId::new(6), transcripts };
        database.save_ticket_settings(GUILD, settings).await.unwrap();
        assert_eq!(database.ticket_settings(GUILD).await.unwrap().unwrap().transcripts, transcripts);
    }

    for text in ["hi", "hello"] {
        database.save_welcome(GUILD, CHANNEL, text).await.unwrap();
        assert_eq!(database.welcome_settings(GUILD).await.unwrap().unwrap().message, text);
    }
    assert!(database.clear_welcome(GUILD).await.unwrap() && !database.clear_welcome(GUILD).await.unwrap());
}

#[sqlx::test]
async fn members_are_remembered_until_they_are_done(pool: PgPool) {
    let database = Database::from(pool);
    // The largest ID that fits, to see that none is cut off.
    let role = RoleId::new(i64::MAX.unsigned_abs());
    assert!(database.add_autorole(GUILD, role).await.unwrap() && !database.add_autorole(GUILD, role).await.unwrap());
    assert_eq!(database.autoroles(GUILD).await.unwrap(), [role]);
    assert!(database.remove_autorole(GUILD, role).await.unwrap());

    database.add_pending_member(GUILD, MIA).await.unwrap();
    database.add_pending_member(GUILD, MIA).await.unwrap();
    assert!(database.remove_pending_member(GUILD, MIA).await.unwrap());
    assert!(!database.remove_pending_member(GUILD, MIA).await.unwrap());

    database.set_afk(GUILD, MIA, "lunch").await.unwrap();
    database.set_afk(GUILD, MIA, "nap").await.unwrap();
    let afk = database.afk_among(GUILD, &[LEO, MIA]).await.unwrap();
    assert_eq!(afk.iter().map(|afk| (afk.user, afk.status.as_str())).collect::<Vec<_>>(), [(MIA, "nap")]);
    assert!(database.clear_afk(GUILD, MIA).await.unwrap() && !database.clear_afk(GUILD, MIA).await.unwrap());
}
