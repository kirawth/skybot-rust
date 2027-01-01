//! `/help`, made from the commands themselves.

use kido::client::ClientBuilder;
use kido::model::{ApplicationCommand, CommandOption, CommandOptionType, CommandType};
use kido::prelude::*;

use crate::app::App;
use crate::features::{Category, categories};
use crate::ui::{self, BLUE};

pub fn install(bot: ClientBuilder<App>) -> ClientBuilder<App> {
    bot.component::<PickCategory>()
}

/// List the commands
#[derive(Command)]
#[command(name = "help", contexts(Guild))]
pub struct Help;

impl Run<App> for Help {
    async fn run(self, ctx: Context<App>) -> kido::Result {
        ctx.reply(page(None)).await?;
        Ok(())
    }
}

#[derive(Component)]
#[component("help")]
struct PickCategory;

impl Run<App> for PickCategory {
    async fn run(self, ctx: ComponentContext<App>) -> kido::Result {
        ctx.update(page(ctx.values::<String>().first().map(String::as_str))).await
    }
}

/// An overview, or the commands of one category.
fn page(chosen: Option<&str>) -> CreateMessage {
    let categories = categories();
    let shown = categories.iter().find(|category| Some(category.name) == chosen);
    let card = match shown {
        Some(category) => ui::card(BLUE, category.name).child(lines(category).join("\n")),
        None => {
            let overview: Vec<_> =
                categories.iter().map(|category| format!("**{}**\n{}", category.name, category.about)).collect();
            ui::card(BLUE, "SkyBot").child(overview.join("\n"))
        }
    };
    let options = categories.iter().map(|category| {
        let is_shown = shown.is_some_and(|shown| shown.name == category.name);
        SelectOption::new(category.name, category.name).description(category.about).selected(is_shown)
    });
    let menu = PickCategory.string_select(options).placeholder("Pick a category");
    ui::message(card.child(ActionRow::new([menu]))).ephemeral()
}

fn lines(category: &Category) -> Vec<String> {
    category.commands.iter().flat_map(describe).collect()
}

/// One line per command. Of a command with subcommands, one line for each of those.
fn describe(command: &ApplicationCommand) -> Vec<String> {
    fn walk(path: &str, description: &str, options: &[CommandOption], lines: &mut Vec<String>) {
        use CommandOptionType::{SubCommand, SubCommandGroup};
        let mut subcommands =
            options.iter().filter(|option| matches!(option.kind, SubCommand | SubCommandGroup)).peekable();
        if subcommands.peek().is_none() {
            lines.push(format!("`/{path}` {description}"));
        }
        for option in subcommands {
            walk(&format!("{path} {}", option.name), &option.description, &option.options, lines);
        }
    }
    if command.kind != CommandType::Chat {
        return vec![format!("**{}** Right-click a user, then Apps", command.name)];
    }
    let mut lines = Vec::new();
    walk(&command.name, &command.description, &command.options, &mut lines);
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subcommands_have_their_full_name() {
        let text = categories().iter().flat_map(lines).collect::<Vec<_>>().join("\n");
        for line in ["`/ban` Ban a user", "`/logs set channel` Choose", "`/ticket close` Close", "**User info**"] {
            assert!(text.contains(line), "{line} is not in\n{text}");
        }
        assert!(!text.contains("`/logs set` "), "{text}");
    }

    #[test]
    fn every_page_fits_into_a_message() {
        for category in categories() {
            assert!(lines(&category).join("\n").chars().count() < 3500, "{}", category.name);
        }
    }
}
