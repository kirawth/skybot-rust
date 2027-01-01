//! What the handlers share.

use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::Hash;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use kido::cache::Projection;
use kido::model::{ChannelId, Guild, GuildId, MessageId, Role, Timestamp, UserId};
use kido::prelude::Message;
use serde::{Deserialize, Serialize};

use crate::db::Database;

const REMEMBERED_MESSAGES: usize = 20_000;

/// The bot's state.
pub struct App {
    pub database: Database,
    pub started_at: Timestamp,
    pub history: History,
    pub expected: Expected,
    pub closing: Busy<ChannelId>,
}

impl App {
    pub fn new(database: Database) -> Self {
        Self {
            database,
            started_at: Timestamp::now(),
            history: History::new(REMEMBERED_MESSAGES),
            expected: Expected::default(),
            closing: Busy::default(),
        }
    }
}

/// Everything behind these locks stays valid if a handler panics.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The latest messages, so that the log can show what was edited or deleted. They are never written to disk.
pub struct History {
    messages: Mutex<(HashMap<MessageId, Remembered>, VecDeque<MessageId>)>,
    limit: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Remembered {
    pub author: UserId,
    pub name: Box<str>,
    pub by_bot: bool,
    pub content: Box<str>,
}

impl History {
    pub fn new(limit: usize) -> Self {
        Self { messages: Mutex::default(), limit }
    }

    pub fn remember(&self, message: &Message) {
        let author = &message.author;
        let remembered = Remembered {
            author: author.id,
            name: author.username.as_str().into(),
            by_bot: author.bot,
            content: message.content.as_str().into(),
        };
        let (messages, order) = &mut *lock(&self.messages);
        if messages.insert(message.id, remembered).is_none() {
            order.push_back(message.id);
        }
        if order.len() > self.limit
            && let Some(oldest) = order.pop_front()
        {
            messages.remove(&oldest);
        }
    }

    /// Replaces the text of a message and returns the old one.
    pub fn edit(&self, message: MessageId, content: &str) -> Option<Box<str>> {
        let (messages, _) = &mut *lock(&self.messages);
        Some(std::mem::replace(&mut messages.get_mut(&message)?.content, content.into()))
    }

    pub fn get(&self, message: MessageId) -> Option<Remembered> {
        lock(&self.messages).0.get(&message).cloned()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Removal {
    Ban,
    Unban,
    Leave,
}

/// Gateway events that another log entry already covers, such as the leave that follows a ban.
#[derive(Default)]
pub struct Expected(Mutex<HashMap<(GuildId, UserId, Removal), Instant>>);

impl Expected {
    const EXPIRY: Duration = Duration::from_secs(30);

    pub fn expect(&self, guild: GuildId, user: UserId, removals: &[Removal]) {
        let mut expected = lock(&self.0);
        expected.retain(|_, since| since.elapsed() < Self::EXPIRY);
        expected.extend(removals.iter().map(|&removal| ((guild, user, removal), Instant::now())));
    }

    /// Takes back [`expect`](Self::expect), because the action failed and the events will never come.
    pub fn forget(&self, guild: GuildId, user: UserId, removals: &[Removal]) {
        let mut expected = lock(&self.0);
        for &removal in removals {
            expected.remove(&(guild, user, removal));
        }
    }

    /// Whether the event was expected. Each counts once.
    pub fn take(&self, guild: GuildId, user: UserId, removal: Removal) -> bool {
        lock(&self.0).remove(&(guild, user, removal)).is_some_and(|since| since.elapsed() < Self::EXPIRY)
    }
}

/// Things that are being worked on and must not be started twice.
pub struct Busy<T>(Mutex<HashSet<T>>);

impl<T> Default for Busy<T> {
    fn default() -> Self {
        Self(Mutex::default())
    }
}

impl<T: Copy + Eq + Hash> Busy<T> {
    /// Returns `None` if somebody else is at it. Otherwise it stays busy until the result is dropped.
    pub fn start(&self, item: T) -> Option<Working<'_, T>> {
        // Not `then_some`: dropping a `Working` that was never needed would end the work of the other one.
        lock(&self.0).insert(item).then(|| Working { busy: self, item })
    }
}

pub struct Working<'a, T: Copy + Eq + Hash> {
    busy: &'a Busy<T>,
    item: T,
}

impl<T: Copy + Eq + Hash> Drop for Working<'_, T> {
    fn drop(&mut self) {
        lock(&self.busy.0).remove(&self.item);
    }
}

/// The only thing the bot keeps about servers.
#[derive(Clone, Serialize, Deserialize)]
pub struct GuildName(pub Box<str>);

impl Projection for GuildName {
    type Of = Guild;

    fn project(guild: &Guild) -> Self {
        Self(guild.name.as_str().into())
    }
}

/// The only thing the bot keeps about roles.
#[derive(Clone, Serialize, Deserialize)]
pub struct RoleName(pub Box<str>);

impl Projection for RoleName {
    type Of = Role;

    fn project(role: &Role) -> Self {
        Self(role.name.as_str().into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(id: u64, content: &str) -> Message {
        let mut message = Message::default();
        (message.id, message.content) = (id.into(), content.to_owned());
        message
    }

    #[test]
    fn history_drops_the_oldest_messages() {
        let history = History::new(2);
        for id in 1..=3 {
            history.remember(&message(id, "hi"));
        }
        assert!(history.get(1.into()).is_none() && history.get(2.into()).is_some());
        assert_eq!(history.edit(3.into(), "hello").as_deref(), Some("hi"));
        assert_eq!(&*history.get(3.into()).unwrap().content, "hello");
        assert_eq!(history.edit(1.into(), "late"), None);
    }

    #[test]
    fn expected_events_count_once() {
        let expected = Expected::default();
        let (guild, user) = (1.into(), 2.into());
        expected.expect(guild, user, &[Removal::Ban, Removal::Leave]);
        assert!(expected.take(guild, user, Removal::Ban) && !expected.take(guild, user, Removal::Ban));
        expected.forget(guild, user, &[Removal::Leave]);
        assert!(!expected.take(guild, user, Removal::Leave));
    }

    #[test]
    fn busy_ends_when_the_work_is_dropped() {
        let busy = Busy::default();
        let working = busy.start(1);
        assert!(working.is_some() && busy.start(1).is_none() && busy.start(2).is_some());
        drop(working);
        assert!(busy.start(1).is_some());
    }
}
