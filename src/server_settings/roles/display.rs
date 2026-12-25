// A role's Display tab: its name, colour (solid, gradient or holographic), icon and how the member list
// treats it. Everything rests for a role at or above our own.
use gpui_kit::{AnyElement, Context, Focusable, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window, component::input::Input, div, prelude::FluentBuilder as _, px};

use super::{RoleRow, access};
use crate::{Waffle, admin_dialog::RESTING, palette, server_settings::api::RoleDraft, ui};

// Discord's role colour swatches.
pub const COLORS: [u32; 20] = [
    0x1ABC9C, 0x2ECC71, 0x3498DB, 0x9B59B6, 0xE91E63, 0xF1C40F, 0xE67E22, 0xE74C3C, 0x95A5A6, 0x607D8B, 0x11806A, 0x1F8B4C, 0x206694, 0x71368A, 0xAD1457, 0xC27C0E, 0xA84300, 0x992D22, 0x979C9F, 0x546E7A,
];
// The one set of three colours Discord accepts as holographic.
const HOLOGRAPHIC: [u32; 3] = [0xA9C9FF, 0xFFBBEC, 0xFFC3A0];
const ROLE_ICONS: &str = "ROLE_ICONS";
// Ten swatches to a row, as Discord lays them out.
const SWATCH_ROW_WIDTH: f32 = 400.;
const PICKER_WIDTH: f32 = 280.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Style {
    Solid,
    Gradient,
    Holographic,
}

impl Style {
    const ALL: [Style; 3] = [Style::Solid, Style::Gradient, Style::Holographic];

    fn of(draft: &RoleDraft) -> Self {
        match (draft.secondary_color, draft.tertiary_color) {
            (_, Some(_)) => Style::Holographic,
            (Some(_), None) => Style::Gradient,
            (None, None) => Style::Solid,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Style::Solid => "Solid",
            Style::Gradient => "Gradient",
            Style::Holographic => "Holographic",
        }
    }

    fn apply(self, draft: &mut RoleDraft) {
        if Style::of(draft) == self {
            return;
        }
        let main = if draft.tertiary_color.is_some() { COLORS[0] } else { draft.color };
        (draft.color, draft.secondary_color, draft.tertiary_color) = match self {
            Style::Solid => (main, None, None),
            Style::Gradient => (if main == 0 { COLORS[0] } else { main }, Some(COLORS[2]), None),
            Style::Holographic => (HOLOGRAPHIC[0], Some(HOLOGRAPHIC[1]), Some(HOLOGRAPHIC[2])),
        };
    }
}

impl Waffle {
    pub(super) fn ss_role_display(&mut self, row: &RoleRow, editable: bool, managed: bool, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(view) = self.server_settings.as_ref() else { return Vec::new() };
        let Some(edit) = view.roles.open.as_ref() else { return Vec::new() };
        let draft = edit.draft.clone();
        let (styles, icons) = self.with_access(&view.guild_id, |me| (me.feature(access::ENHANCED_ROLE_COLORS.0), me.feature(ROLE_ICONS))).unwrap_or_default();
        let focus = view.roles.name.read(cx).focus_handle(cx);
        let name = ui::Field::new("Role name", cx).child(ui::Input::new("ss-role-name", Input::new(&view.roles.name).appearance(false).disabled(!editable), &focus).disabled(!editable));
        let hoist = role_switch("ss-role-hoist", "Show members separately", "They get their own group in the member list", draft.hoist, editable, false, |d| d.hoist = !d.hoist, window, cx);
        let mention = role_switch("ss-role-mention", "Let anyone @mention this role", "Members with Mention @everyone can always mention it", draft.mentionable, editable, true, |d| d.mentionable = !d.mentionable, window, cx);
        let mut out = vec![ui::Card::new(cx).p_4().child(name).into_any_element(), ui::settings_group("Style", cx).child(self.role_colours(&draft, styles, editable, window, cx)).into_any_element()];
        if icons || draft.icon.is_some() || draft.unicode_emoji.is_some() {
            out.push(self.ss_role_icon(row, draft.icon.as_deref(), draft.unicode_emoji.as_deref(), editable, cx));
        }
        out.push(ui::settings_group("Member list", cx).child(ui::Card::new(cx).child(hoist).child(mention)).into_any_element());
        if editable && !managed {
            let (id, name) = (row.id.clone(), row.role.name.clone());
            let delete = ui::Button::new("ss-role-delete-ask").variant(ui::ButtonVariant::Destructive).child("Delete role").on_click(cx.listener(move |this, _, _, cx| this.ask_delete_role(id.clone(), name.clone(), cx)));
            out.push(ui::Card::new(cx).child(ui::Item::setting("ss-role-delete", false, cx).child(ui::settings_text("Delete role", Some("Everyone who has it loses it"), cx)).child(delete)).into_any_element());
        }
        out
    }

    fn role_colours(&self, draft: &RoleDraft, styles: bool, editable: bool, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let style = Style::of(draft);
        let mut card = ui::Card::new(cx).p_4().gap_3().child(ui::settings_text("Colour", Some("Members show the colour of their highest coloured role"), cx));
        if styles {
            let this = cx.entity();
            let picked = Style::ALL.iter().position(|s| *s == style).unwrap_or(0);
            let tabs = ui::ToggleGroup::new("ss-role-style").items(&Style::ALL.map(|s| ui::Tab::new(s.label()))).value(picked).on_value_change(move |i, _, cx| {
                if editable && let Some(style) = Style::ALL.get(i) {
                    this.update(cx, |this, cx| this.edit_role_draft(cx, |d| style.apply(d)));
                }
            });
            card = card.child(tabs);
        }
        if style != Style::Holographic {
            card = card.child(swatches(0, Some(draft.color), editable, cx)).child(custom_colour(0, draft.color, editable, window, cx));
        }
        if style == Style::Gradient {
            card = card.child(ui::settings_text("Second colour", Some("The name fades from one to the other"), cx)).child(swatches(1, draft.secondary_color, editable, cx)).child(custom_colour(1, draft.secondary_color.unwrap_or(0), editable, window, cx));
        }
        if !styles {
            card = card.child(ui::settings_caption("Gradient and holographic styles unlock at boost level 2.", cx));
        }
        card.when(!editable, |c| c.opacity(RESTING)).into_any_element()
    }
}

#[allow(clippy::too_many_arguments)]
fn role_switch(id: &'static str, title: &'static str, detail: &'static str, on: bool, editable: bool, line: bool, flip: fn(&mut RoleDraft), window: &mut Window, cx: &mut Context<Waffle>) -> AnyElement {
    let row = ui::settings_switch(id, title, detail, on, line, window, cx);
    if editable { row.on_click(cx.listener(move |this, _, _, cx| this.edit_role_draft(cx, flip))).into_any_element() } else { row.opacity(RESTING).cursor_default().into_any_element() }
}

fn swatches(slot: u8, current: Option<u32>, editable: bool, cx: &mut Context<Waffle>) -> AnyElement {
    let ring = palette::surface(palette::Level::Group, cx);
    let swatch = |id: String, color, on: bool, value: Option<u32>, cx: &mut Context<Waffle>| {
        let swatch = ui::swatch(SharedString::from(id), color, on, ring);
        if editable { swatch.on_click(cx.listener(move |this, _, _, cx| this.edit_role_draft(cx, |d| set_color(d, slot, value)))) } else { swatch }.into_any_element()
    };
    let none = (slot == 0).then(|| swatch(format!("ss-swatch-{slot}-none"), palette::faint(cx), current.is_none_or(|c| c == 0), None, cx));
    let rest = COLORS.map(|c| swatch(format!("ss-swatch-{slot}-{c:06x}"), palette::data_color(c), current == Some(c), Some(c), cx));
    ui::row().items_stretch().max_w(px(SWATCH_ROW_WIDTH)).flex_wrap().gap_2().children(none).children(rest).into_any_element()
}

// Any colour at all: a button that unfolds the picker under the swatches.
fn custom_colour(slot: u8, current: u32, editable: bool, window: &mut Window, cx: &mut Context<Waffle>) -> AnyElement {
    let open = window.use_keyed_state(("ss-role-custom", usize::from(slot)), cx, |_, _| false);
    let shown = editable && *open.read(cx);
    let button = ui::Button::new(("ss-role-custom-open", usize::from(slot))).variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::Sm).disabled(!editable).child(if shown { "Hide custom colour" } else { "Custom colour" }).on_click(move |_, _, cx| {
        open.update(cx, |open, cx| {
            *open = !*open;
            cx.notify(); // lint-allow(waffle-notify): the entity is this button's own open flag, not Waffle
        });
    });
    let this = cx.weak_entity();
    let picker = shown.then(|| {
        let picker = ui::ColorPicker::new(("ss-role-picker", usize::from(slot))).value(current).on_value_change(move |color, _, cx| {
            this.update(cx, |this, cx| this.edit_role_draft(cx, |d| set_color(d, slot, Some(color)))).ok();
        });
        div().w(px(PICKER_WIDTH)).max_w_full().child(picker)
    });
    ui::col().gap_3().child(ui::row().child(button)).children(picker).into_any_element()
}

// Slot 0 is the main colour; slot 1 the gradient's second. Clearing the main colour clears the gradient too.
fn set_color(draft: &mut RoleDraft, slot: u8, color: Option<u32>) {
    match slot {
        0 => {
            draft.color = color.unwrap_or(0);
            if color.is_none() {
                (draft.secondary_color, draft.tertiary_color) = (None, None);
            }
        }
        _ => draft.secondary_color = color,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clearing_colour_clears_gradient() {
        let mut d = RoleDraft { color: 5, secondary_color: Some(6), ..Default::default() };
        set_color(&mut d, 1, Some(7));
        assert_eq!(d.secondary_color, Some(7));
        set_color(&mut d, 0, None);
        assert_eq!((d.color, d.secondary_color), (0, None));
    }

    #[test]
    fn a_style_is_read_back_from_its_colours() {
        for style in [Style::Gradient, Style::Holographic, Style::Solid] {
            let mut d = RoleDraft { color: 5, ..Default::default() };
            style.apply(&mut d);
            assert_eq!(Style::of(&d), style);
        }
        let mut holographic = RoleDraft::default();
        Style::Holographic.apply(&mut holographic);
        Style::Solid.apply(&mut holographic);
        assert_eq!((holographic.color, holographic.secondary_color), (COLORS[0], None), "a holographic blue isn't kept as a solid one");
    }
}
