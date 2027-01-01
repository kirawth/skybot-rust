//! Gives roles to new members, after membership screening if the server uses it.

use std::sync::Arc;

use kido::client::ClientBuilder;
use kido::prelude::*;

use crate::app::App;
use crate::error::refuse;
use crate::permissions::{BotNeeds, Rank, guild_and_bot, guild_id, member, rank, top_rank};
use crate::ui;

const MAX_AUTOROLES: usize = 5;

type CanManageRoles = BotNeeds<{ Permissions::MANAGE_ROLES.bits() }>;

pub fn install(bot: ClientBuilder<App>) -> ClientBuilder<App> {
    bot.event(member_joined).event(member_updated).event(member_left)
}

async fn member_joined(client: Client<App>, member: Arc<GuildMemberAdd>) -> kido::Result {
    let (Some(guild), Some(user)) = (member.guild_id, &member.user) else { return Ok(()) };
    if member.pending {
        return Ok(client.state().database.add_pending_member(guild, user.id).await?);
    }
    give_roles(&client, guild, user.id).await
}

async fn member_updated(client: Client<App>, member: Arc<GuildMemberUpdate>) -> kido::Result {
    let (Some(guild), Some(user)) = (member.guild_id, &member.user) else { return Ok(()) };
    if !member.pending && client.state().database.remove_pending_member(guild, user.id).await? {
        give_roles(&client, guild, user.id).await?;
    }
    Ok(())
}

async fn member_left(client: Client<App>, left: Arc<GuildMemberRemove>) -> kido::Result {
    client.state().database.remove_pending_member(left.guild_id, left.user.id).await?;
    Ok(())
}

async fn give_roles(client: &Client<App>, guild: GuildId, user: UserId) -> kido::Result {
    for role in client.state().database.autoroles(guild).await? {
        // One role that was deleted or is out of reach should not keep the member from getting the others.
        if let Err(error) = client.http().add_guild_member_role(guild, user, role).reason("Autorole").await {
            tracing::warn!(%guild, %role, %error, "could not give an autorole");
        }
    }
    Ok(())
}

/// Give roles to new members
#[derive(Command)]
#[command(name = "autorole", permissions = Permissions::MANAGE_ROLES, contexts(Guild))]
pub enum Autorole {
    Add(Add),
    Remove(Remove),
    List(List),
}

/// Give a role to everyone who joins
#[derive(Command)]
#[command(name = "add", middleware = CanManageRoles)]
pub struct Add {
    /// The role
    role: Role,
}

impl Run<App> for Add {
    async fn run(self, ctx: Context<App, CanManageRoles>) -> kido::Result {
        let (guild, bot) = guild_and_bot(&ctx).await?;
        let adder = (ctx.user().id != guild.owner_id).then_some(top_rank(&guild, member(&ctx)?));
        if let Some(objection) = objection(&self.role, guild.id, top_rank(&guild, &bot), adder) {
            return refuse(objection);
        }
        let database = &ctx.state().database;
        let current = database.autoroles(guild.id).await?;
        if current.len() >= MAX_AUTOROLES && !current.contains(&self.role.id) {
            return refuse(format!("You can have {MAX_AUTOROLES} autoroles. Remove one first."));
        }
        if !database.add_autorole(guild.id, self.role.id).await? {
            return refuse("That role is already an autorole.");
        }
        ctx.reply(ui::success(format!("New members will get {}.", self.role.id.mention()))).await?;
        Ok(())
    }
}

/// Why a role cannot be an autorole. `adder` is missing for the owner of the server, who may hand out any.
fn objection(role: &Role, guild: GuildId, bot: Rank, adder: Option<Rank>) -> Option<&'static str> {
    if role.id.get() == guild.get() {
        return Some("Everyone already has that role. Pick another one.");
    }
    if role.managed {
        return Some("That role belongs to an integration, so nobody can hand it out.");
    }
    if bot <= rank(role) {
        return Some("That role is not below mine. Move my role higher first.");
    }
    adder.is_some_and(|adder| adder <= rank(role)).then_some("Pick a role below your own top role.")
}

/// Stop giving a role to new members
#[derive(Command)]
#[command(name = "remove")]
pub struct Remove {
    /// The role
    role: RoleId,
}

impl Run<App> for Remove {
    async fn run(self, ctx: Context<App>) -> kido::Result {
        if !ctx.state().database.remove_autorole(guild_id(&ctx)?, self.role).await? {
            return refuse("That role isn't an autorole.");
        }
        ctx.reply(ui::success(format!("New members will no longer get {}.", self.role.mention()))).await?;
        Ok(())
    }
}

/// Show the roles new members get
#[derive(Command)]
#[command(name = "list")]
pub struct List;

impl Run<App> for List {
    async fn run(self, ctx: Context<App>) -> kido::Result {
        let roles = ctx.state().database.autoroles(guild_id(&ctx)?).await?;
        ctx.reply(ui::note(describe(&roles))).await?;
        Ok(())
    }
}

pub fn describe(roles: &[RoleId]) -> String {
    if roles.is_empty() {
        return "New members get no roles. Add one with `/autorole add`.".to_owned();
    }
    let roles: Vec<_> = roles.iter().map(|role| role.mention()).collect();
    format!("New members get {}.", roles.join(", "))
}

#[cfg(test)]
mod tests {
    use std::cmp::Reverse;

    use super::*;

    #[test]
    fn only_roles_within_reach_can_be_handed_out() {
        let guild = GuildId::new(1);
        let role = |position: i32, managed: bool| {
            let mut role = Role::default();
            (role.id, role.position, role.managed) = (RoleId::new(50), position, managed);
            role
        };
        let at = |position: i32| (position, Reverse(RoleId::new(60)));
        let check = |role: &Role, adder| objection(role, guild, at(8), adder);

        assert_eq!(check(&role(3, false), Some(at(5))), None);
        assert!(check(&role(3, true), Some(at(5))).unwrap().contains("integration"));
        assert!(check(&role(8, false), None).unwrap().contains("below mine"));
        assert!(check(&role(6, false), Some(at(5))).unwrap().contains("your own"));
        assert_eq!(check(&role(6, false), None), None);
        let mut everyone = role(0, false);
        everyone.id = RoleId::new(guild.get());
        assert!(check(&everyone, None).unwrap().contains("Everyone"));
    }
}
