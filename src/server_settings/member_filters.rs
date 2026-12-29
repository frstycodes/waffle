// The members table's Roles and Join method filters: two lists of ticks beside Signals. Members who may not
// manage the server see neither how people joined nor these, as in Discord.
use gpui_kit::{
    AnyElement, App, AppContext, Context, Entity, Focusable, IntoElement, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, WeakEntity, Window,
    component::input::{Input, InputEvent, InputState},
    div,
};

use super::{members::Pop, perms};
use crate::{
    Waffle, admin_dialog,
    icons::Glyph,
    ui::{self, OnPress as _, Icon},
};

// Discord's join source types that a filter can ask for.
const METHODS: [(u8, &str); 8] = [(1, "Bot invite"), (2, "Integration"), (3, "Server discovery"), (4, "Student hub"), (5, "Invite"), (6, "Vanity URL"), (7, "Manual verification"), (8, "Linked channel")];

const BY_CODE: &str = "code";
// The height of the chip a list hangs under.
const CHIP: f32 = 30.;

fn flip<T: PartialEq>(list: &mut Vec<T>, item: T) {
    match list.iter().position(|i| *i == item) {
        Some(at) => drop(list.remove(at)),
        None => list.push(item),
    }
}

impl Waffle {
    fn member_filters_open(&self) -> Option<bool> {
        let view = self.server_settings.as_ref()?;
        self.with_access(&view.guild_id, |me| me.has(perms::MANAGE_GUILD))
    }

    pub(super) fn member_role_filter(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.member_filters_open().filter(|open| *open)?;
        let view = self.server_settings.as_ref()?;
        // lint-allow(render-scan): one lookup of the open server per redraw, only while its settings page is open
        let (m, guild) = (&view.lists.members, self.guilds.iter().find(|g| g.id == view.guild_id)?);
        let open = m.pop == Some(Pop::Roles);
        let chip = self.member_filter_chip("ss-member-roles", "Roles", Glyph::Shield, Pop::Roles, !m.filter.roles.is_empty(), cx);
        let menu = open.then(|| {
            let finder = &view.lists.finder;
            let query = finder.search.read(cx).value().to_string();
            let rows = crate::user_menu::role_choices(guild)
                .into_iter()
                .filter(|r| super::finder::named(&r.name, &query))
                .map(|r| {
                    let id = r.id.clone();
                    ui::DropdownMenuItem::new(SharedString::from(format!("ss-member-role-{id}")), cx)
                        .child(ui::Checkbox::mark(if m.filter.roles.contains(&id) { ui::Check::On } else { ui::Check::Off }))
                        .child(ui::line(r.name.clone()).flex_1())
                        .on_click(cx.listener(move |this, _, _, cx| this.refilter_members(|f| flip(&mut f.roles, id.clone()), cx)))
                        .into_any_element()
                })
                .collect();
            ui::Combobox::list("ss-member-roles-menu", &finder.search, rows, "No roles found", CHIP, self.member_dismiss(cx))
        });
        Some(div().relative().flex_none().child(chip).children(menu).into_any_element())
    }

    pub(super) fn member_join_filter(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.member_filters_open().filter(|open| *open)?;
        let m = &self.server_settings.as_ref()?.lists.members;
        let open = m.pop == Some(Pop::JoinMethod);
        let on = !m.filter.join.is_empty() || m.filter.invite.is_some();
        let chip = self.member_filter_chip("ss-member-join", "Join method", Glyph::DoorOpen, Pop::JoinMethod, on, cx);
        let menu = open.then(|| {
            let mut options: Vec<(String, String, bool)> = METHODS.iter().map(|(kind, label)| (kind.to_string(), (*label).to_owned(), m.filter.join.contains(kind))).collect();
            let code = m.filter.invite.as_deref().map(|code| format!("Invite code: {}", crate::streamer_mode::invite_code(code)));
            options.push((BY_CODE.into(), code.unwrap_or_else(|| "Enter invite code...".into()), m.filter.invite.is_some()));
            let this = cx.entity();
            let toggle = move |id: String, window: &mut Window, cx: &mut App| this.update(cx, |this, cx| this.toggle_join_method(&id, window, cx));
            ui::Select::check_options("ss-member-join-menu", &options, CHIP, toggle, self.member_dismiss(cx), cx)
        });
        Some(div().relative().flex_none().child(chip).children(menu).into_any_element())
    }

    fn toggle_join_method(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Ok(kind) = id.parse::<u8>() {
            return self.refilter_members(|f| flip(&mut f.join, kind), cx);
        }
        let Some(m) = self.server_settings.as_ref().map(|v| &v.lists.members) else { return };
        if m.filter.invite.is_some() {
            return self.refilter_members(|f| f.invite = None, cx);
        }
        self.member_pop(None, cx);
        let waffle = cx.weak_entity();
        let code = cx.new(|cx| InputState::new(window, cx).placeholder("Enter invite code..."));
        code.update(cx, |s, cx| s.focus(window, cx));
        let view = cx.new(|cx| {
            cx.subscribe(&code, |this: &mut ByCode, _, event: &InputEvent, cx| match event {
                InputEvent::PressEnter { .. } => this.apply(cx),
                InputEvent::Change => cx.notify(), // lint-allow(global-notify): notifies the dialog's own entity, not Waffle
                _ => {}
            })
            .detach(); // lint-allow(detached-task): the subscription ends with the dialog that owns the field
            ByCode { waffle, code }
        });
        self.open_admin_dialog(view, ui::DIALOG_SM, cx);
    }

    fn member_filter_chip(&self, id: &'static str, label: &'static str, glyph: Glyph, pop: Pop, on: bool, cx: &mut Context<Self>) -> AnyElement {
        ui::Toggle::new(id)
            .pressed(on)
            .icon(glyph)
            .child(label)
            .child(Icon::new(Glyph::ChevronDown).size(ui::ICON_XS))
            .on_press(cx.listener(move |this, _, window, cx| {
                this.ready_finder("Search Roles", window, cx);
                this.member_pop(Some(pop.clone()), cx);
            }))
            .into_any_element()
    }
}

// Which invite people came by: a code, or the whole link it's in.
struct ByCode {
    waffle: WeakEntity<Waffle>,
    code: Entity<InputState>,
}

fn code_in(text: &str) -> Option<String> {
    let code = text.trim().trim_end_matches('/').rsplit('/').next().unwrap_or_default();
    (!code.is_empty() && code.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')).then(|| code.to_owned())
}

impl ByCode {
    fn apply(&mut self, cx: &mut Context<Self>) {
        let Some(code) = code_in(&self.code.read(cx).value()) else { return };
        self.waffle
            .update(cx, |this, cx| {
                this.close_admin_dialog(cx);
                this.refilter_members(|f| f.invite = Some(code), cx);
            })
            .ok();
    }
}

impl Render for ByCode {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("ByCode");
        let focus = self.code.read(cx).focus_handle(cx);
        let ready = code_in(&self.code.read(cx).value()).is_some();
        ui::col()
            .gap_4()
            .child(admin_dialog::head("Filter by invite code", "Shows the members who joined with that invite.", cx))
            .child(ui::Input::new("ss-member-code", Input::new(&self.code).appearance(false), &focus))
            .child(admin_dialog::actions(&self.waffle, "Apply", ui::ButtonVariant::Default, ready, None, |v: &mut Self, _, cx| v.apply(cx), cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_tick_takes_it_off() {
        let mut picked = vec![1];
        flip(&mut picked, 5);
        assert_eq!(picked, [1, 5]);
        flip(&mut picked, 1);
        assert_eq!(picked, [5]);
    }

    #[test]
    fn a_code_is_read_out_of_its_link() {
        assert_eq!(code_in(" https://discord.gg/night-owls/ ").as_deref(), Some("night-owls"));
        assert_eq!(code_in("x7Kq2").as_deref(), Some("x7Kq2"));
        assert_eq!(code_in("no spaces"), None);
        assert_eq!(code_in(" "), None);
    }
}
