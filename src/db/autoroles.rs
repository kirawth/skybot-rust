use kido::model::{GuildId, RoleId, UserId};

use super::{Database, ToSql};

impl Database {
    pub async fn autoroles(&self, guild: GuildId) -> sqlx::Result<Vec<RoleId>> {
        let roles: Vec<i64> = sqlx::query_scalar("select role_id from autoroles where guild_id = $1 order by role_id")
            .bind(guild.sql())
            .fetch_all(&self.0)
            .await?;
        Ok(roles.into_iter().map(|role| role.cast_unsigned().into()).collect())
    }

    /// Returns whether the role was not an autorole yet.
    pub async fn add_autorole(&self, guild: GuildId, role: RoleId) -> sqlx::Result<bool> {
        let added = sqlx::query("insert into autoroles (guild_id, role_id) values ($1, $2) on conflict do nothing")
            .bind(guild.sql())
            .bind(role.sql())
            .execute(&self.0)
            .await?;
        Ok(added.rows_affected() > 0)
    }

    /// Returns whether the role was an autorole.
    pub async fn remove_autorole(&self, guild: GuildId, role: RoleId) -> sqlx::Result<bool> {
        let removed = sqlx::query("delete from autoroles where guild_id = $1 and role_id = $2")
            .bind(guild.sql())
            .bind(role.sql())
            .execute(&self.0)
            .await?;
        Ok(removed.rows_affected() > 0)
    }

    /// Remembers a member who still has to pass membership screening.
    pub async fn add_pending_member(&self, guild: GuildId, user: UserId) -> sqlx::Result<()> {
        sqlx::query("insert into pending_members (guild_id, user_id) values ($1, $2) on conflict do nothing")
            .bind(guild.sql())
            .bind(user.sql())
            .execute(&self.0)
            .await?;
        Ok(())
    }

    /// Returns whether the member was waiting for membership screening.
    pub async fn remove_pending_member(&self, guild: GuildId, user: UserId) -> sqlx::Result<bool> {
        let removed = sqlx::query("delete from pending_members where guild_id = $1 and user_id = $2")
            .bind(guild.sql())
            .bind(user.sql())
            .execute(&self.0)
            .await?;
        Ok(removed.rows_affected() > 0)
    }
}
