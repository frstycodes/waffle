// Appearance's window backdrop: on Windows 11, a choice of Mica behind the chrome. Hidden where the system has none.
use gpui_kit::{AnyElement, Context, IntoElement, ParentElement, Styled};

use super::Section;
use crate::{Waffle, material::Backdrop, ui};

impl Waffle {
    pub(super) fn backdrop_section(&self, cx: &mut Context<Self>) -> Option<Section> {
        if !crate::material::supported() {
            return None;
        }
        let caption = "Lets your wallpaper's colour through the sidebar, headers and side panel. Mica Alt tints more strongly. In full screen they stay solid.";
        Some(Section::keyed("Sidebar", ui::settings_group("Sidebar", cx).child(ui::Card::new(cx).child(self.backdrop_row(cx))).child(ui::settings_caption(caption, cx))))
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
