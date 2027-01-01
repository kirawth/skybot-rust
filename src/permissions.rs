//! Who may act on whom, and what the bot itself may do.

use std::cmp::Reverse;

use kido::command::OptionValue;
use kido::model::{CommandOptionType, Permissions, ResolvedData};
use kido::prelude::*;
use serde_json::Value;

use crate::app::App;
use crate::error::{code, has_code, refuse};
use crate::ui;

/// Where a role stands. Of two roles at the same position, the older one counts as higher, as on Discord.
pub type Rank = (i32, Reverse<RoleId>);

pub fn rank(role: &Role) -> Rank {
    (role.position, Reverse(role.id))
}

/// The rank of a member's highest role.
pub fn top_rank(guild: &Guild, member: &Member) -> Rank {
    let roles = guild.roles.iter().filter(|role| member.roles.contains(&role.id));
    // `@everyone` has the ID of the server.
    roles.map(rank).max().unwrap_or((0, Reverse(RoleId::new(guild.id.get()))))
}

/// A user picked in a command, who may or may not be in the server.
pub struct Target {
    pub user: User,
    pub member: Option<Member>,
}

impl OptionValue for Target {
    const KIND: CommandOptionType = CommandOptionType::User;

    fn read(value: &Value, resolved: &ResolvedData) -> Option<Self> {
        let id = value.as_str()?.parse().ok()?;
        Some(Self { user: resolved.users.get(&id)?.clone(), member: resolved.member(id) })
    }
}

impl Target {
    pub fn require_member(&self) -> kido::Result<&Member> {
        match &self.member {
            Some(member) => Ok(member),
            None => refuse("That user isn't in this server."),
        }
    }
}

/// The people in a moderation command, with the rank of their highest role.
pub struct Parties {
    pub owner: UserId,
    pub moderator: (UserId, Rank),
    pub bot: (UserId, Rank),
    /// The rank is missing if the target is not in the server.
    pub target: (UserId, Option<Rank>),
}

impl Parties {
    /// Why the moderator cannot act on the target.
    pub fn objection(&self) -> Option<&'static str> {
        let (target, target_rank) = self.target;
        if target == self.moderator.0 {
            return Some("You can't do that to yourself.");
        }
        if target == self.bot.0 {
            return Some("I can't do that to myself.");
        }
        if target == self.owner {
            return Some("The server owner can't be moderated.");
        }
        let target_rank = target_rank?;
        if self.moderator.0 != self.owner && self.moderator.1 <= target_rank {
            return Some("Pick someone whose top role is below yours.");
        }
        (self.bot.1 <= target_rank)
            .then_some("Their top role is not below mine. Move my role higher in the server settings and try again.")
    }
}

/// The server and the bot's membership in it.
pub async fn guild_and_bot<S>(ctx: &BaseContext<S>) -> kido::Result<(Guild, Member)> {
    let guild = guild_id(ctx)?;
    let http = ctx.http();
    let bot = ctx.client().user_id();
    let (guild, bot) = tokio::try_join!(http.get_guild(guild), http.get_guild_member(guild, bot))?;
    Ok((guild, bot))
}

/// The server a command was used in. Discord only offers the commands in servers.
pub fn guild_id<S>(ctx: &BaseContext<S>) -> kido::Result<GuildId> {
    match ctx.guild_id() {
        Some(guild) => Ok(guild),
        None => refuse("This only works in a server."),
    }
}

pub fn member<S>(ctx: &BaseContext<S>) -> kido::Result<&Member> {
    match ctx.member() {
        Some(member) => Ok(member),
        None => refuse("This only works in a server."),
    }
}

pub async fn require_moderatable(ctx: &BaseContext<App>, target: &Target) -> kido::Result {
    let (guild, bot) = guild_and_bot(ctx).await?;
    let parties = Parties {
        owner: guild.owner_id,
        moderator: (ctx.user().id, top_rank(&guild, member(ctx)?)),
        bot: (ctx.client().user_id(), top_rank(&guild, &bot)),
        target: (target.user.id, target.member.as_ref().map(|member| top_rank(&guild, member))),
    };
    parties.objection().map_or(Ok(()), refuse)
}

/// What everybody needs who takes part in a conversation.
pub const TALK: Permissions = Permissions::VIEW_CHANNEL.union(Permissions::SEND_MESSAGES);

/// Fails if the bot cannot do something in a channel, so that a bad setting is noticed when it is made.
pub async fn require_bot_access(client: &Client<App>, channel: ChannelId, needed: Permissions) -> kido::Result {
    let result = client.http().get_channel_member_permissions(channel, client.user_id()).await;
    let missing = match result {
        Ok(result) if result.permissions.contains(Permissions::ADMINISTRATOR) => return Ok(()),
        Ok(result) => needed - result.permissions,
        Err(error) if has_code(&error, &[code::MISSING_ACCESS]) => needed,
        Err(error) => return Err(error.into()),
    };
    if missing.is_empty() {
        return Ok(());
    }
    refuse(format!("Give me these permissions in {} first: {}.", channel.mention(), names(missing)))
}

/// `Ban Members, Manage Roles`
pub fn names(permissions: Permissions) -> String {
    let title = |name: &str| {
        let words = name.split('_').map(|word| {
            let (first, rest) = word.split_at_checked(1).unwrap_or((word, ""));
            format!("{first}{}", rest.to_lowercase())
        });
        words.collect::<Vec<_>>().join(" ")
    };
    permissions.iter_names().map(|(name, _)| title(name)).collect::<Vec<_>>().join(", ")
}

/// Runs a handler only if the bot has these permissions in the channel. Discord sends them along.
pub struct BotNeeds<const BITS: u64>;

impl<S: State, const BITS: u64> Middleware<S> for BotNeeds<BITS> {
    type Output = ();

    async fn call(ctx: &BaseContext<S>) -> kido::Result<Flow> {
        let has = ctx.interaction().map(|interaction| interaction.app_permissions).unwrap_or_default();
        let missing = Permissions::from_bits_retain(BITS) - has;
        if missing.is_empty() || has.contains(Permissions::ADMINISTRATOR) {
            return Ok(Flow::Continue(()));
        }
        ctx.reply(ui::failure(format!("Give me these permissions first: {}.", names(missing)))).await?;
        Ok(Flow::Stop)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(position: i32) -> Rank {
        (position, Reverse(RoleId::new(position as u64)))
    }

    const OWNER: UserId = UserId::new(1);
    const MODERATOR: UserId = UserId::new(2);
    const BOT: UserId = UserId::new(3);
    const TARGET: UserId = UserId::new(4);

    fn objection(change: impl FnOnce(&mut Parties)) -> Option<&'static str> {
        let mut parties =
            Parties { owner: OWNER, moderator: (MODERATOR, at(5)), bot: (BOT, at(8)), target: (TARGET, Some(at(1))) };
        change(&mut parties);
        parties.objection()
    }

    #[test]
    fn the_target_has_to_be_below_the_moderator_and_the_bot() {
        assert_eq!(objection(|_| {}), None);
        for position in [5, 6] {
            assert!(objection(|parties| parties.target.1 = Some(at(position))).unwrap().contains("below yours"));
        }
        for user in [OWNER, MODERATOR, BOT] {
            assert!(objection(|parties| parties.target.0 = user).is_some());
        }
    }

    #[test]
    fn the_owner_is_above_everyone_but_the_bot_is_not() {
        let owner = |parties: &mut Parties| parties.moderator = (OWNER, at(0));
        assert_eq!(objection(owner), None);
        let refusal = objection(|parties| {
            owner(parties);
            parties.target.1 = Some(at(8));
        });
        assert!(refusal.unwrap().contains("mine"));
    }

    #[test]
    fn of_roles_at_the_same_position_the_older_one_is_higher() {
        let same = |id| (5, Reverse(RoleId::new(id)));
        let with = |moderator, target| {
            objection(|parties| (parties.moderator.1, parties.target.1) = (same(moderator), Some(same(target))))
        };
        assert_eq!(with(10, 20), None);
        assert!(with(30, 20).is_some());
    }

    #[test]
    fn users_outside_the_server_can_be_banned() {
        assert_eq!(objection(|parties| parties.target.1 = None), None);
    }

    #[test]
    fn permissions_read_like_in_discord() {
        assert_eq!(names(Permissions::BAN_MEMBERS | Permissions::KICK_MEMBERS), "Kick Members, Ban Members");
    }
}
