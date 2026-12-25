// What a link gives whoever joins with it: roles, and a way past join applications.
use gpui_kit::{AnyElement, ClickEvent, Context, IntoElement, ParentElement, StatefulInteractiveElement, Window};

use super::{Invite, LinkSettings};
use crate::{
    Waffle,
    discord::{Guild, Role, perm},
    menu::item,
    server_settings::access::{RoleLock, role_lock},
    ui,
};

const APPLICATION_BYPASS: u64 = 1 << 3;

// Its people apply to join, and a moderator lets them in.
pub(super) fn by_application(guild: &Guild) -> bool {
    guild.has_feature("MEMBER_VERIFICATION_MANUAL_APPROVAL") && guild.has_feature("MEMBER_VERIFICATION_GATE_ENABLED")
}

pub(super) fn body(settings: LinkSettings, roles: &[String]) -> serde_json::Value {
    let mut body = serde_json::json!({ "max_age": settings.max_age, "max_uses": settings.max_uses, "temporary": settings.temporary && roles.is_empty() });
    if settings.bypass {
        body["flags"] = APPLICATION_BYPASS.into();
    }
    if !roles.is_empty() {
        body["role_ids"] = roles.into();
    }
    body
}

impl Waffle {
    // The roles we may hand out: below our own, not a bot's or a linked one.
    fn invite_roles(&self, guild_id: &str) -> Vec<Role> {
        let Some(guild) = self.guilds.iter().find(|g| g.id == guild_id) else { return Vec::new() };
        self.with_access(guild_id, |me| {
            if !me.has(perm::MANAGE_ROLES) {
                return Vec::new();
            }
            let mut roles: Vec<Role> = guild.roles.iter().filter(|r| r.id != guild.id && !r.linked && role_lock(me, r.position, r.managed) == RoleLock::Open).cloned().collect();
            roles.sort_by_key(|r| std::cmp::Reverse(r.position));
            roles
        })
        .unwrap_or_default()
    }

    pub(super) fn invite_roles_field(&self, invite: &Invite, cx: &mut Context<Self>) -> Option<AnyElement> {
        let roles = self.invite_roles(&invite.guild_id);
        if roles.is_empty() {
            return None;
        }
        let picked: Vec<&str> = roles.iter().filter(|r| invite.roles.contains(&r.id)).map(|r| r.name.as_str()).collect();
        let label = if picked.is_empty() { "Select Roles".to_owned() } else { picked.join(", ") };
        let trigger = ui::Select::new("invite-roles", None, label, false, cx).on_click(cx.listener(|this, event: &ClickEvent, _, cx| {
            this.open_live_menu(event.position(), |this, _| {
                let Some(invite) = this.invite.as_ref() else { return Vec::new() };
                let row = |r: Role| {
                    let on = invite.roles.contains(&r.id);
                    item(r.name, move |this, _, cx| this.toggle_invite_role(&r.id, cx)).checked(on).entry()
                };
                this.invite_roles(&invite.guild_id).into_iter().map(row).collect()
            }, cx);
        }));
        Some(ui::Field::new("Roles (Optional)", cx).child(trigger).into_any_element())
    }

    fn toggle_invite_role(&mut self, id: &str, cx: &mut Context<Self>) {
        self.edit_invite_dialog(|i| {
            i.draft.get_or_insert(i.settings);
            match i.roles.iter().position(|r| r == id) {
                Some(at) => _ = i.roles.remove(at),
                None => i.roles.push(id.to_owned()),
            }
        }, cx);
    }

    // Switching it makes a new link at once, as Discord's does.
    pub(super) fn invite_bypass_row(&self, invite: &Invite, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        // lint-allow(render-scan): one lookup of the invite's server per redraw, only while its dialog is open
        let guild = self.guilds.iter().find(|g| g.id == invite.guild_id)?;
        if !by_application(guild) || !guild.can(self.my_id(), perm::KICK_MEMBERS) || invite.vanity.is_some() {
            return None;
        }
        let on = invite.settings.bypass;
        let row = ui::toggle_row("invite-bypass", "Bypass Join Applications", Some("New members joining through this link will join immediately without going through join applications.".into()), on, window, cx);
        Some(row.on_click(cx.listener(move |this, _, _, cx| {
            if let Some(settings) = this.invite.as_ref().filter(|i| !i.creating).map(|i| i.settings) {
                this.create_invite(LinkSettings { bypass: !on, ..settings }, cx);
            }
        }))
        .into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plain_link_sends_neither_flags_nor_roles() {
        let plain = body(LinkSettings::default(), &[]);
        assert!(plain.get("flags").is_none() && plain.get("role_ids").is_none());
    }

    #[test]
    fn roles_rule_out_temporary_membership() {
        let sent = body(LinkSettings { temporary: true, bypass: true, ..Default::default() }, &["7".into()]);
        assert_eq!((&sent["temporary"], &sent["flags"], &sent["role_ids"][0]), (&false.into(), &8.into(), &"7".into()));
    }
}
