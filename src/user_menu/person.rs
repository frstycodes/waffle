// Parts of a person's menu that more than one of them shows: the friendship, inviting, keeping them away, apps'
// commands, and a new member's verification. And the ⋯ menu a profile has, in Discord's order.
use gpui_kit::App;
use serde_json::json;

use super::copy_id_entry;
use crate::{
    Waffle,
    command_picker::context::MenuTarget,
    discord::{Guild, Method, Relation, User, perm},
    icons::Glyph,
    menu::{Entry, item, submenu},
};

// Member flag BYPASSES_VERIFICATION, which "Verify Member" sets.
const BYPASSES_VERIFICATION: u64 = 1 << 2;

impl Waffle {
    // Add, accept or remove a friend, or where a request stands.
    pub(super) fn friend_entry(&self, user: &User) -> Option<Entry> {
        if user.bot || user.id == self.my_id() {
            return None;
        }
        let friend = user.clone();
        Some(match self.relation(&user.id) {
            Some(Relation::Friend) => item("Remove Friend", move |this, _, cx| this.ask_remove_friend(&friend, cx)).icon(Glyph::UserMinus),
            Some(Relation::Incoming) => item("Accept Friend Request", move |this, _, cx| this.befriend(friend.clone(), cx)).icon(Glyph::GroupPlus),
            Some(Relation::Outgoing) => item("Friend Request Sent", |_, _, _| {}).icon(Glyph::GroupPlus).disabled(),
            Some(Relation::Blocked) => item("Add Friend", |_, _, _| {}).icon(Glyph::GroupPlus).disabled(),
            None => item("Add Friend", move |this, _, cx| this.befriend(friend.clone(), cx)).icon(Glyph::GroupPlus),
        }
        .entry())
    }

    pub(super) fn invite_person_entry(&self, user: &User, guild_id: Option<&str>) -> Option<Entry> {
        let me = self.my_id();
        if user.bot || user.id == me || self.relation(&user.id) == Some(Relation::Blocked) || self.ignored.contains(&user.id) {
            return None;
        }
        let invites: Vec<Entry> = self
            .guilds
            .iter()
            .filter(|g| Some(g.id.as_str()) != guild_id && (g.vanity_url_code.is_some() || g.invite_channel(me).is_some()))
            .map(|g| {
                let (gid, uid) = (g.id.clone(), user.id.clone());
                let sent = self.invited_to.contains(&(gid.clone(), uid.clone()));
                let row = item(g.name.clone(), move |this, _, cx| this.invite_person(gid.clone(), uid.clone(), cx)).server(g.icon.clone(), g.name.clone()).checked(sent);
                if sent { row.hint("Invite Sent").disabled() } else { row }.entry()
            })
            .collect();
        (!invites.is_empty()).then(|| submenu("Invite to Server", invites).icon(Glyph::PaperPlane).entry())
    }

    // Ignore, Block and Report.
    pub(super) fn distance_entries(&self, user: &User, guild_id: Option<&str>) -> Vec<Entry> {
        if user.id == self.my_id() {
            return Vec::new();
        }
        let blocked = self.relation(&user.id) == Some(Relation::Blocked);
        let mut out = Vec::new();
        if !blocked {
            let who = user.clone();
            out.push(match self.ignored.contains(&user.id) {
                true => item("Unignore", move |this, _, cx| this.set_ignored(who.id.clone(), false, cx)),
                false => item("Ignore", move |this, _, cx| this.ask_ignore(who.clone(), cx)),
            }
            .icon(Glyph::EyeSlash)
            .entry());
        }
        let who = user.clone();
        out.push(match blocked {
            true => item("Unblock", move |this, _, cx| this.drop_relation(&who.id, cx)).icon(Glyph::Prohibit).entry(),
            false => item("Block", move |this, _, cx| this.ask_block(who.clone(), cx)).danger().icon(Glyph::Prohibit).entry(),
        });
        // Discord's sits behind an experiment (2023-09_iar_user_reporting), taken here as rolled out.
        if !user.bot {
            let (reported, guild_id) = (user.clone(), guild_id.map(str::to_owned));
            out.push(item("Report User Profile", move |this, _, cx| this.open_report(crate::report::ReportTarget::User { user: Box::new(reported.clone()), guild_id: guild_id.clone() }, cx)).danger().icon(Glyph::Flag).entry());
        }
        out
    }

    // What a profile's ⋯ holds past "View Full Profile": `switch` is the way to their other profile.
    pub(crate) fn profile_menu(&self, user: &User, guild_id: Option<&str>, switch: Option<Entry>) -> Vec<Entry> {
        let mut out: Vec<Entry> = self.friend_entry(user).into_iter().chain(self.game_friend_entries(user)).chain(switch).chain(self.invite_person_entry(user, None)).collect();
        out.push(Entry::Separator);
        out.extend(self.distance_entries(user, guild_id));
        out.push(Entry::Separator);
        if self.developer_mode {
            out.push(copy_id_entry(&user.id));
        }
        out
    }

    // Installed apps' commands for this person, run where you are.
    pub(super) fn person_apps_entry(&self, user: &User) -> Option<Entry> {
        let channel_id = self.channel.as_ref()?.id.clone();
        Some(self.apps_submenu(MenuTarget::User(&user.id), &channel_id))
    }

    // "Verify Member", in servers that ever had onboarding, once their flags are known.
    pub(super) fn verify_entry(&self, guild: &Guild, user: &User, cx: &App) -> Option<Entry> {
        if user.id == self.my_id() || !guild.has_feature("GUILD_ONBOARDING_EVER_ENABLED") {
            return None;
        }
        let can = |bit| self.can_manage(&guild.id, &user.id, bit, cx);
        let moderator = can(perm::MODERATE_MEMBERS) && can(perm::KICK_MEMBERS) && can(perm::BAN_MEMBERS);
        if !moderator && !can(perm::MANAGE_GUILD) && !can(perm::MANAGE_ROLES) {
            return None;
        }
        let flags = *self.members.read(cx).flags.get(&guild.id)?.get(&user.id)?;
        let label = if flags & BYPASSES_VERIFICATION != 0 { "Unverify Member" } else { "Verify Member" };
        let (gid, uid) = (guild.id.clone(), user.id.clone());
        Some(item(label, move |this, _, cx| this.set_member_flags(&gid, &uid, flags, flags ^ BYPASSES_VERIFICATION, cx)).icon(Glyph::CheckCircle).entry())
    }

    fn set_member_flags(&mut self, guild_id: &str, user_id: &str, before: u64, after: u64, cx: &mut gpui_kit::Context<Self>) {
        let put = |flags: u64| {
            let (gid, uid) = (guild_id.to_owned(), user_id.to_owned());
            move |this: &mut Waffle, cx: &mut gpui_kit::Context<Waffle>| crate::members::Members::write(&this.members, cx, |m| {
                m.flags.entry(gid.clone()).or_default().insert(uid.clone(), flags);
            })
        };
        self.rest_optimistic(Method::PATCH, format!("/guilds/{guild_id}/members/{user_id}"), Some(json!({ "flags": after })), put(after), put(before), cx);
    }
}
