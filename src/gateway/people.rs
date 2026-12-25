//! Your own account and a server's members changing under us.
use serde_json::Value;

use crate::{discord::MyAccount, *};

impl Waffle {
    /// USER_UPDATE: your name, picture, banner or verification changed, here or elsewhere.
    pub(super) fn me_updated(&mut self, user: &Value) {
        self.my_account = merged(&self.my_account, user);
        self.apply_two_factor();
        let me = discord::parse_user(user);
        if let Some(saved) = self.prefs.accounts.iter_mut().find(|a| a.id == me.id)
            && (saved.name != me.name || saved.avatar != me.avatar)
        {
            (saved.name, saved.avatar) = (me.name.clone(), me.avatar.clone());
            self.prefs.save();
        }
        self.me = Some(me);
    }

    /// Every server's copy of whether our account has two-factor authentication, which its permission checks read.
    pub(super) fn apply_two_factor(&mut self) {
        let missing = self.my_account.mfa_enabled == Some(false);
        for guild in &mut self.guilds {
            guild.no_two_factor = missing;
        }
    }

    pub(super) fn recipient_changed(&mut self, channel_id: &str, user: &User, added: bool) {
        // A group named after its members is renamed with them; one with a name of its own keeps it.
        let unnamed = |c: &Channel| c.name == relations::group_name(&self.relationships, &c.recipients);
        let rename: Vec<bool> = self.dms.iter().chain(&self.channel).map(unnamed).collect();
        let relationships = &self.relationships;
        for (dm, rename) in self.dms.iter_mut().chain(&mut self.channel).zip(rename).filter(|(d, _)| d.id == channel_id) {
            dm.recipients.retain(|r| r.id != user.id);
            if added {
                dm.recipients.push(user.clone());
            }
            if rename {
                dm.name = relations::group_name(relationships, &dm.recipients);
            }
        }
    }

    pub(super) fn member_joined(&mut self, guild_id: &str, user: User, roles: Vec<String>, cx: &mut Context<Self>) {
        self.count_members(guild_id, 1);
        crate::members::Members::write(&self.members, cx, |m| {
            m.roles.entry(guild_id.to_owned()).or_default().insert(user.id.clone(), roles);
            m.by_guild.entry(guild_id.to_owned()).or_default().insert(user.id.clone(), user);
        });
        if let Some(view) = self.server_settings.as_mut().filter(|s| s.guild_id == guild_id) {
            view.lists.members.joined();
        }
    }

    pub(super) fn member_left(&mut self, guild_id: &str, user_id: &str, cx: &mut Context<Self>) {
        // Leaving a server ourselves comes as its GUILD_DELETE.
        if user_id == self.my_id() {
            return;
        }
        self.count_members(guild_id, -1);
        crate::members::Members::write(&self.members, cx, |m| {
            m.roles.get_mut(guild_id).map(|known| known.remove(user_id));
            m.by_guild.get_mut(guild_id).map(|known| known.remove(user_id));
            m.set_timeout(guild_id, user_id, None);
        });
        if let Some(view) = self.server_settings.as_mut().filter(|s| s.guild_id == guild_id) {
            view.lists.members.left(user_id);
        }
    }

    fn count_members(&mut self, guild_id: &str, by: i32) {
        // 0 is not known, rather than nobody.
        if let Some(guild) = self.guilds.iter_mut().find(|g| g.id == guild_id && g.member_count > 0) {
            guild.member_count = guild.member_count.saturating_add_signed(by);
        }
    }

    // The event has no reason; ours came with the answer to the ban itself.
    pub(super) fn ban_changed(&mut self, guild_id: &str, user: User, added: bool, cx: &mut Context<Self>) {
        let Some(view) = self.server_settings.as_mut().filter(|s| s.guild_id == guild_id) else { return };
        view.lists.ban_changed(user, added);
        cx.notify(); // lint-allow(global-notify): the server settings window is built by the root render over the columns
    }
}

// USER_UPDATE leaves some fields out for some changes; what it doesn't say stands.
fn merged(old: &MyAccount, user: &Value) -> MyAccount {
    let new = MyAccount::parse(user);
    let has = |key: &str| user.get(key).is_some();
    MyAccount {
        premium: if has("premium_type") { new.premium } else { old.premium },
        premium_type: if has("premium_type") { new.premium_type } else { old.premium_type },
        nsfw_allowed: new.nsfw_allowed.or(old.nsfw_allowed),
        email_verified: new.email_verified.or(old.email_verified),
        phone: if has("phone") { new.phone } else { old.phone.clone() },
        has_phone: new.has_phone.or(old.has_phone),
        mfa_enabled: new.mfa_enabled.or(old.mfa_enabled),
        email: if has("email") { new.email } else { old.email.clone() },
        flags: if has("flags") { new.flags } else { old.flags },
        ..new
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_new_username_keeps_what_the_update_left_out() {
        let old = MyAccount { username: "bun".into(), premium: true, premium_type: 2, nsfw_allowed: Some(true), flags: 1 << 44, ..Default::default() };
        let new = merged(&old, &json!({ "id": "1", "username": "bao", "banner": "abc" }));
        assert_eq!((new.username.as_str(), new.premium_type, new.nsfw_allowed, new.flags), ("bao", 2, Some(true), 1 << 44));
        assert!(new.banner.is_some_and(|b| b.contains("abc")));
        assert_eq!(merged(&old, &json!({ "username": "bao", "premium_type": 0 })).premium_type, 0);
    }
}
