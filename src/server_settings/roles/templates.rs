// The Permissions tab's opening rows: a warning when anyone can hold a role with dangerous powers, and four
// ready-made sets of permissions to start a role from.
use gpui_kit::{AnyElement, AppContext as _, Context, IntoElement, ParentElement, Render, StatefulInteractiveElement, Styled, WeakEntity, Window};

use crate::{
    Waffle, admin_dialog,
    discord::VIEW_CHANNEL,
    icons::Glyph,
    server_settings::{perms, safety::RISKY},
    ui::{self, Notice},
};

const fn bits(shifts: &[u32]) -> u64 {
    let (mut all, mut i) = (0, 0);
    while i < shifts.len() {
        all |= 1 << shifts[i];
        i += 1;
    }
    all
}

// Not verified: Discord's templates are named and described by its strings; the exact permissions in each are
// read from those words. None turns on Administrator.
const MEMBER: u64 = VIEW_CHANNEL | bits(&[0, 6, 9, 11, 14, 15, 16, 18, 20, 21, 25, 26, 31, 32, 35, 37, 38, 39, 42, 45, 46, 49, 50]);
const MODERATOR: u64 = MEMBER | bits(&[1, 2, 7, 13, 17, 22, 23, 24, 27, 34, 40, 51, 52]);
const MANAGER: u64 = MODERATOR | bits(&[4, 5, 28, 29, 30, 33, 43, 44, 48]);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Template {
    Cosmetic,
    Member,
    Moderator,
    Manager,
}

impl Template {
    const ALL: [Template; 4] = [Template::Cosmetic, Template::Member, Template::Moderator, Template::Manager];

    fn words(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Template::Cosmetic => ("Cosmetic", "Just for looks. Great for giving labels or color to members.", "Colors their name, shows up on their profile"),
            Template::Member => ("Member", "Basic permissions for a regular member to talk.", "Talk in channels, invite friends, change nickname"),
            Template::Moderator => ("Moderator", "People who can help you manage other members in this server.", "Everything members can do, and: delete any messages, mute people in voice chat, kick and ban members, timeout members"),
            Template::Manager => ("Manager", "Trusted leaders who can help you build the server.", "Everything moderators can do, and: create and delete channels, create and delete roles, add emoji and apps, pretty much anything"),
        }
    }

    fn permissions(self) -> u64 {
        match self {
            Template::Cosmetic => 0,
            Template::Member => MEMBER,
            Template::Moderator => MODERATOR,
            Template::Manager => MANAGER,
        }
    }
}

// `now` with the template's permissions, but for the ones whose switch is locked and any we have no switch for.
fn applied(now: u64, template: Template, locked: impl Fn(u64, bool) -> bool) -> u64 {
    perms::all().fold(now, |all, p| {
        let (on, wanted) = (now & p.bit != 0, template.permissions() & p.bit != 0);
        if on == wanted || locked(p.bit, on) { all } else { all ^ p.bit }
    })
}

struct Picker {
    waffle: WeakEntity<Waffle>,
    role_id: String,
    chosen: Template,
}

impl Render for Picker {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("RoleTemplates");
        let rows = Template::ALL.map(|template| {
            let (name, about, can) = template.words();
            let row = ui::Item::setting(name, template != Template::Cosmetic, cx).child(ui::RadioGroupItem::mark(self.chosen == template)).child(ui::settings_text(name, Some(format!("{about} {can}.")), cx));
            ui::settings_choice(row, cx).on_click(cx.listener(move |this, _, _, cx| {
                if this.chosen != template {
                    this.chosen = template;
                    cx.notify();
                }
            }))
        });
        let run = |this: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
            let (role_id, chosen) = (this.role_id.clone(), this.chosen);
            this.waffle.update(cx, |waffle, cx| waffle.pick_role_template(&role_id, chosen, cx)).ok();
        };
        let actions = admin_dialog::actions(&self.waffle, "Select", ui::ButtonVariant::Default, true, None, run, cx);
        ui::col().gap_4().child(admin_dialog::head("Start with a template", "", cx)).child(ui::Card::new(cx).children(rows)).child(actions)
    }
}

impl Waffle {
    // `open` is whether anyone can hold the role: @everyone, or one members pick for themselves.
    pub(super) fn ss_role_openers(&self, editable: bool, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some((view, edit)) = self.server_settings.as_ref().and_then(|v| Some((v, v.roles.open.as_ref()?))) else { return Vec::new() };
        let open = edit.id == view.guild_id || edit.in_prompt;
        let risky = perms::names(edit.draft.permissions & RISKY);
        let warning = (open && !risky.is_empty()).then(|| ui::Alert::new(Notice::Warning, Glyph::Warning, "Dangerous permissions", format!("This role has potentially dangerous permissions: {}.", risky.join(", ")), cx).into_any_element());
        let help = (editable && edit.id != view.guild_id).then(|| {
            let start = ui::Button::new("ss-role-template").variant(ui::ButtonVariant::Secondary).child("Choose template").on_click(cx.listener(|this, _, _, cx| this.open_role_templates(cx)));
            ui::Card::new(cx).child(ui::Item::setting("ss-role-template-row", false, cx).child(ui::settings_text("Need help?", Some("Start with one of our templates"), cx)).child(start)).into_any_element()
        });
        warning.into_iter().chain(help).collect()
    }

    pub(crate) fn open_role_templates(&mut self, cx: &mut Context<Self>) {
        let Some(role_id) = self.server_settings.as_ref().and_then(|v| v.roles.open.as_ref()).map(|e| e.id.clone()) else { return };
        let waffle = cx.weak_entity();
        let form = cx.new(|_| Picker { waffle, role_id, chosen: Template::Cosmetic });
        self.open_admin_dialog(form, ui::DIALOG_MD, cx);
    }

    // Permissions already changed by hand are only replaced once that's said to be fine.
    fn pick_role_template(&mut self, role_id: &str, template: Template, cx: &mut Context<Self>) {
        self.close_admin_dialog(cx);
        let Some(edit) = self.server_settings.as_ref().and_then(|v| v.roles.open.as_ref()).filter(|e| e.id == role_id) else { return };
        if edit.draft.permissions == edit.saved.permissions {
            return self.apply_role_template(role_id, template, cx);
        }
        let role_id = role_id.to_owned();
        self.confirm("Wait!", "Looks like you already made some changes to your permissions. Do you want to override them with this template?", "Override", move |this, _, cx| this.apply_role_template(&role_id, template, cx), cx);
        self.set_dialog_plain();
    }

    fn apply_role_template(&mut self, role_id: &str, template: Template, cx: &mut Context<Self>) {
        let Some((guild_id, now, held)) = self.server_settings.as_ref().and_then(|v| v.roles.open.as_ref().filter(|e| e.id == role_id).map(|e| (v.guild_id.clone(), e.draft.permissions, e.saved.permissions))) else { return };
        let next = applied(now, template, |bit, on| self.permission_lock(&guild_id, role_id, bit, on, held).is_some());
        self.edit_role_draft(cx, |d| d.permissions = next);
        self.show_toast("Template applied", cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::discord::perm;

    #[test]
    fn each_template_holds_the_one_before_and_never_administrator() {
        let sets = Template::ALL.map(Template::permissions);
        assert!(sets.windows(2).all(|w| w[0] & w[1] == w[0] && w[0] != w[1]));
        assert!(sets.iter().all(|s| s & perm::ADMINISTRATOR == 0));
        assert_eq!(MEMBER & RISKY, 0, "a member's set is safe for anyone to hold");
        assert_ne!(MODERATOR & perm::BAN_MEMBERS, 0);
    }

    #[test]
    fn a_locked_switch_stays_where_it_was() {
        let unknown = 1 << 60;
        let now = perm::KICK_MEMBERS | perm::BAN_MEMBERS | unknown;
        let next = applied(now, Template::Cosmetic, |bit, _| bit == perm::BAN_MEMBERS);
        assert_eq!(next, perm::BAN_MEMBERS | unknown);
        assert_eq!(applied(0, Template::Member, |bit, on| bit == VIEW_CHANNEL && !on), MEMBER & !VIEW_CHANNEL);
    }
}
