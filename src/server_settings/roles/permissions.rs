// A role's Permissions tab: every permission in Discord's groups, searchable, each switch locked where turning
// it would hand out what we don't have or take away what we have.
use gpui_kit::{AnyElement, Context, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, div};

use super::access;
use crate::{
    Waffle,
    admin_dialog::RESTING,
    discord::{Guild, perm},
    icons::Glyph,
    server_settings::perms,
    ui::{self, Notice},
};

const NOT_HELD: &str = "You cannot modify this permission because none of your roles have it.";
const OWN_LOSS: &str = "You cannot remove this permission because removing it would remove it from you.";

// Whether the role is what gives us the permission: none of our other roles, @everyone included, has it.
fn only_from(guild: &Guild, role_id: &str, bit: u64) -> bool {
    let ours = |id: &str| id == guild.id || guild.my_roles.iter().any(|r| r == id);
    ours(role_id) && !guild.roles.iter().any(|r| r.id != role_id && ours(&r.id) && r.permissions & (bit | perm::ADMINISTRATOR) != 0)
}

impl Waffle {
    pub(super) fn ss_role_permissions(&mut self, editable: bool, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(view) = self.server_settings.as_ref() else { return Vec::new() };
        let Some(edit) = view.roles.open.as_ref() else { return Vec::new() };
        let (bits, guild_id, role_id) = (edit.draft.permissions, view.guild_id.clone(), edit.id.clone());
        let held = edit.saved.permissions;
        let query = view.roles.perm_search.read(cx).value().to_string();
        let search = ui::InputGroup::search("ss-perm-search", &view.roles.perm_search, cx);
        // Clears what may be cleared, so it can't be used to lock ourselves out.
        let clearable = perms::all().filter(|p| bits & p.bit != 0 && self.permission_lock(&guild_id, &role_id, p.bit, true, held).is_none()).fold(0, |all, p| all | p.bit);
        let clear = ui::Button::new("ss-perm-clear").variant(ui::ButtonVariant::Ghost).disabled(!editable || clearable == 0).child("Clear permissions").on_click(cx.listener(move |this, _, _, cx| this.edit_role_draft(cx, |d| d.permissions &= !clearable)));
        let mut out = vec![ui::row().gap_3().child(div().flex_1().min_w_0().child(search)).child(clear).into_any_element()];
        let groups = perms::search(&query);
        if groups.is_empty() {
            out.push(ui::settings_caption("No permissions match.", cx).into_any_element());
        }
        for (title, items) in groups {
            let rows: Vec<AnyElement> = items
                .iter()
                .enumerate()
                .map(|(i, p)| {
                    let (bit, on) = (p.bit, bits & p.bit != 0);
                    let lock = if editable { self.permission_lock(&guild_id, &role_id, bit, on, held) } else { None };
                    let allowed = editable && lock.is_none();
                    let detail = lock.map_or_else(|| p.detail.to_owned(), |why| format!("{} {why}", p.detail));
                    let row = ui::Item::setting(SharedString::from(format!("ss-perm-{bit}")), i > 0, cx).child(ui::settings_text(p.name, Some(detail), cx)).child(ui::Switch::new(SharedString::from(format!("ss-perm-switch-{bit}"))).checked(on).opacity(if allowed { 1. } else { RESTING }));
                    if allowed {
                        ui::settings_choice(row, cx).on_click(cx.listener(move |this, _, _, cx| this.edit_role_draft(cx, |d| d.permissions ^= bit))).into_any_element()
                    } else {
                        row.into_any_element()
                    }
                })
                .collect();
            out.push(ui::settings_group(title, cx).child(ui::Card::new(cx).children(rows)).into_any_element());
        }
        if bits & perm::ADMINISTRATOR != 0 {
            out.insert(1, ui::Alert::new(Notice::Warning, Glyph::Warning, "Administrator is on", "This role has every permission and ignores channel overrides.", cx).into_any_element());
        }
        out.splice(0..0, self.ss_role_openers(editable, cx));
        out
    }

    // Why this permission's switch can't be turned, if it can't. One turned on since the last save can always
    // be turned back off.
    pub(super) fn permission_lock(&self, guild_id: &str, role_id: &str, bit: u64, on: bool, held: u64) -> Option<&'static str> {
        let (can, owner) = self.with_access(guild_id, |me| (access::can_toggle_permission(me, bit), me.owner))?;
        if !can {
            return Some(NOT_HELD);
        }
        let guild = self.guilds.iter().find(|g| g.id == guild_id)?;
        (!owner && on && held & bit != 0 && only_from(guild, role_id, bit)).then_some(OWN_LOSS)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::discord::Role;

    #[test]
    fn a_permission_only_one_of_our_roles_gives_is_ours_to_lose() {
        let role = |id: &str, permissions| Role { id: id.into(), permissions, ..Default::default() };
        let mut guild = Guild { id: "g".into(), roles: vec![role("g", 0), role("mods", perm::KICK_MEMBERS), role("others", perm::KICK_MEMBERS)], my_roles: vec!["mods".into()], ..Default::default() };
        assert!(only_from(&guild, "mods", perm::KICK_MEMBERS));
        assert!(!only_from(&guild, "others", perm::KICK_MEMBERS), "a role we don't have takes nothing from us");
        guild.my_roles.push("others".into());
        assert!(!only_from(&guild, "mods", perm::KICK_MEMBERS), "the other role still gives it");
    }
}
