// Appearance's materials: what the window itself is made of (a choice of backdrop on Windows 11, a see-through window or not from macOS 27) and, on macOS, Liquid Glass for what floats in it. Neither needs the other.
use gpui_kit::{AnyElement, Context, IntoElement, ParentElement, Styled, Window};

use super::{Section, SwitchRow};
use crate::{Waffle, material::Backdrop, ui};

impl Waffle {
    pub(super) fn material_sections(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<Section> {
        let mut sections = Vec::new();
        if crate::material::supported() {
            sections.push(self.window_section(window, cx));
        }
        let caption = match cfg!(target_os = "macos") {
            true => "It stays solid while your Mac reduces transparency or increases contrast.",
            false => "It stays solid while high contrast is on.",
        };
        sections.push(Section::keyed("Liquid Glass", ui::settings_group("Liquid Glass", cx).child(self.glass_switch(window, cx)).child(ui::settings_caption(caption, cx))));
        sections
    }

    fn window_section(&self, window: &mut Window, cx: &mut Context<Self>) -> Section {
        let (row, caption) = match cfg!(target_os = "windows") {
            true => (self.backdrop_row(cx), "Lets your wallpaper's colour through the window. Mica Alt tints more strongly. In full screen it stays solid."),
            false => (
                self.switch_row(SwitchRow { id: "set-native-sidebar", title: "See-through window", detail: None, on: self.prefs.native_sidebar, enabled: true, field: |p| &mut p.native_sidebar }, false, window, cx).into_any_element(),
                "Lets your wallpaper's colour through the window. In full screen it stays solid.",
            ),
        };
        Section::keyed("Window", ui::settings_group("Window", cx).child(ui::Card::new(cx).child(row)).child(ui::settings_caption(caption, cx)))
    }

    pub(super) fn glass_switch(&self, window: &mut Window, cx: &mut Context<Self>) -> gpui_kit::Div {
        let row = SwitchRow { id: "set-glass", title: "Liquid Glass", detail: Some("Buttons, menus and bars that float let what's behind them through"), on: self.prefs.glazed(), enabled: true, field: |p| p.glass.get_or_insert(true) };
        ui::Card::new(cx).child(self.switch_row(row, false, window, cx))
    }

    // The row's name, then Mica, Mica Alt and None as a segmented choice.
    fn backdrop_row(&self, cx: &mut Context<Self>) -> AnyElement {
        let chosen = Backdrop::ALL.iter().position(|b| *b == self.prefs.backdrop).unwrap_or_default();
        let this = cx.weak_entity();
        let choice = ui::Tabs::new("set-backdrop").labels(&Backdrop::ALL.map(Backdrop::label)).value(chosen).on_value_change(move |i, _, cx| {
            let Some(&backdrop) = Backdrop::ALL.get(i) else { return };
            _ = this.update(cx, |this, cx| {
                if this.prefs.backdrop != backdrop {
                    this.update_prefs(cx, |p| p.backdrop = backdrop);
                }
            });
        });
        ui::Item::setting("set-backdrop-row", false, cx).child(ui::settings_text("Backdrop", None::<&str>, cx)).child(gpui_kit::div().flex_none().child(choice)).into_any_element()
    }
}
