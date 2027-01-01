//! What the bot can do, one file per feature. A feature keeps its commands, buttons and events together.

pub mod afk;
pub mod autoroles;
pub mod cases;
pub mod console;
pub mod help;
pub mod info;
pub mod logs;
pub mod moderation;
pub mod posts;
pub mod reminders;
pub mod settings;
pub mod tickets;
pub mod transcript;
pub mod welcome;

use kido::client::ClientBuilder;
use kido::model::ApplicationCommand;
use kido::prelude::*;

use crate::app::App;

/// Commands that `/help` shows together.
pub struct Category {
    pub name: &'static str,
    pub about: &'static str,
    pub commands: Vec<ApplicationCommand>,
}

/// Registers the commands and describes them to `/help`, so that neither can miss one.
macro_rules! commands {
    ($($name:literal, $about:literal: $($command:ty),+;)+) => {
        fn add_commands(bot: ClientBuilder<App>) -> ClientBuilder<App> {
            bot$($(.command::<$command>())+)+
        }

        /// Every command, in the order `/help` shows them.
        pub fn categories() -> Vec<Category> {
            vec![$(Category { name: $name, about: $about, commands: vec![$(<$command>::definition()),+] }),+]
        }
    };
}

commands! {
    "Moderation", "Keep order, with a numbered case for everything you do":
        moderation::Ban, moderation::Unban, moderation::Kick, moderation::TimeOut, moderation::EndTimeOut,
        moderation::Warn, cases::Warnings, cases::Cases, moderation::Purge;
    "Tickets", "Private channels between members and staff":
        tickets::TicketCommand;
    "Server setup", "Logging, welcome messages and roles for new members":
        settings::Settings, logs::Logs, welcome::Welcome, autoroles::Autorole;
    "Utility", "Reminders, polls and posts":
        reminders::Remind, afk::SetAfk, posts::StartPoll, posts::PostEmbed, posts::Say;
    "Info", "About people, this server and the bot":
        help::Help, info::Ping, info::About, info::UserInfo, info::UserInfoMenu, info::ServerInfo, info::Avatar;
}

/// Adds every feature but the developer console.
pub fn install(bot: ClientBuilder<App>) -> ClientBuilder<App> {
    let features = [
        afk::install,
        autoroles::install,
        cases::install,
        help::install,
        logs::install,
        reminders::install,
        tickets::install,
        welcome::install,
    ];
    features.into_iter().fold(add_commands(bot), |bot, install| install(bot))
}
