// Appearance's window material: on Windows 11 a choice of backdrop behind the chrome, on macOS 27 the Liquid
// Glass sidebar switched on or off. Hidden where the system has neither.
use gpui_kit::{AnyElement, Context, IntoElement, ParentElement, Styled, Window};

use super::{Section, SwitchRow};
use crate::{Waffle, material::Backdrop, ui};

impl Waffle {
    pub(super) fn material_section(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<Section> {
        let name = crate::material::setting_name()?;
        let (row, caption) = match cfg!(target_os = "windows") {
            true => (self.backdrop_row(name, cx), "Lets your wallpaper's colour through the sidebar, headers and side panel. Mica Alt tints more strongly. In full screen they stay solid."),
            false => (
                self.switch_row(SwitchRow { id: "set-native-sidebar", title: name, detail: None, on: self.prefs.native_sidebar, enabled: true, field: |p| &mut p.native_sidebar }, false, window, cx).into_any_element(),
                "Lets your wallpaper's colour through the sidebar. In full screen the sidebar stays solid.",
            ),
        };
        Some(Section::keyed("Sidebar", ui::settings_group("Sidebar", cx).child(ui::Card::new(cx).child(row)).child(ui::settings_caption(caption, cx))))
    }

    // The backdrop's name, then Mica, Mica Alt and None as a segmented choice.
    fn backdrop_row(&self, name: &'static str, cx: &mut Context<Self>) -> AnyElement {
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
        ui::Item::setting("set-backdrop-row", false, cx).child(ui::settings_text(name, None::<&str>, cx)).child(gpui_kit::div().flex_none().child(choice)).into_any_element()
    }
}
