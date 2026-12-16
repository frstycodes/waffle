// The Waffle P2P page: whose files download before you open them, and the cache those files live in.
use gpui_kit::{Context, ParentElement, StatefulInteractiveElement as _, Styled};

use super::Section;
use crate::{
    Waffle,
    chat::format_size,
    p2p::{app::CACHE_SIZES_GB, auto::From, transfer},
    ui::prelude::*,
};

const FROM: [(From, &str); 3] = [(From::Chosen, "People you choose"), (From::Everyone, "Everyone"), (From::NoOne, "No one")];
const CACHE_LABELS: [&str; 5] = ["5 GB", "10 GB", "20 GB", "50 GB", "100 GB"];

impl Waffle {
    pub(super) fn p2p_page(&self, cx: &mut Context<Self>) -> Vec<Section> {
        vec![Section::keyed("Auto-download", self.p2p_auto_group(cx)), Section::keyed("Cache", self.p2p_cache_group(cx))]
    }

    fn p2p_auto_group(&self, cx: &mut Context<Self>) -> gpui_kit::Div {
        let auto = &self.prefs.p2p.auto;
        let at = FROM.iter().position(|(f, _)| *f == auto.from).unwrap_or(0);
        let this = cx.entity().downgrade();
        let from = ui::Tabs::new("p2p-auto-from").labels(&FROM.map(|(_, l)| l)).value(at).on_value_change(move |i, _, cx| {
            this.update(cx, |this, cx| this.update_prefs(cx, |p| p.p2p.auto.from = FROM[i.min(2)].0)).ok();
        });
        let mut card = ui::Card::new(cx).child(ui::Item::setting("p2p-auto", false, cx).child(ui::settings_text("Auto-download from", None::<&str>, cx)).child(from.flex_none()));
        if auto.from == From::Chosen {
            let people = &auto.people;
            if people.is_empty() && auto.groups.is_empty() {
                card = card.child(ui::Item::setting("p2p-people-empty", true, cx).child(ui::settings_text("No one yet", Some("A Waffle P2P file's menu turns it on for whoever posted it, or for the whole group."), cx)));
            }
            for (i, id) in auto.groups.iter().enumerate() {
                let id = id.clone();
                // lint-allow(render-scan): the groups someone chose by hand, looked up only while this page is open
                let name = self.dms.iter().find(|c| c.id == id).map_or("A group you left".to_owned(), |c| if c.name.is_empty() { "Group DM".to_owned() } else { c.name.clone() });
                let remove = ui::Button::new(("p2p-forget-group", i)).variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::Sm).child("Remove").on_click(cx.listener(move |this, _, _, cx| this.update_prefs(cx, |p| _ = p.p2p.auto.groups.remove(&id))));
                card = card.child(ui::Item::setting(format!("p2p-group-{i}"), true, cx).child(ui::settings_text(name, Some("Anyone in this group"), cx)).child(remove));
            }
            for (i, id) in people.iter().enumerate() {
                let id = id.clone();
                let remove = ui::Button::new(("p2p-forget", i)).variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::Sm).child("Remove").on_click(cx.listener({
                    let id = id.clone();
                    move |this, _, _, cx| this.update_prefs(cx, |p| _ = p.p2p.auto.people.remove(&id))
                }));
                card = card.child(ui::Item::setting(format!("p2p-person-{i}"), true, cx).child(ui::settings_text(self.user_name(&id, cx), None::<&str>, cx)).child(remove));
            }
        }
        let caption = "Files download before you open them, so videos play at once. Nothing scans these files: choose people you trust. Auto-download skips files over 16 GB.";
        ui::settings_group("Auto-download", cx).child(card).child(ui::settings_caption(caption, cx))
    }

    fn p2p_cache_group(&self, cx: &mut Context<Self>) -> gpui_kit::Div {
        let limit = self.prefs.p2p.cache_gb;
        let at = CACHE_SIZES_GB.iter().position(|&gb| gb == limit).unwrap_or(2);
        let this = cx.entity().downgrade();
        let size = ui::Tabs::new("p2p-cache-size").labels(&CACHE_LABELS).value(at).on_value_change(move |i, _, cx| {
            this.update(cx, |this, cx| {
                this.update_prefs(cx, |p| p.p2p.cache_gb = CACHE_SIZES_GB[i.min(4)]);
                transfer::trim(this.prefs.p2p.cache_limit(), cx);
            })
            .ok();
        });
        let waffle = cx.entity().downgrade();
        let redraw = move |cx: &mut gpui_kit::App| {
            // lint-allow(global-notify): the settings page is drawn in Waffle's own render_root, not a column, and this lands once per measurement
            waffle.update(cx, |_, cx| cx.notify()).ok();
        };
        let used = transfer::cache_used(redraw, cx).map_or_else(|| "Measuring…".to_owned(), |used| format!("{} of {} used", format_size(used), CACHE_LABELS[at]));
        let clear = ui::Button::new("p2p-clear").variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::Sm).child("Clear Cache").on_click(cx.listener(|this, _, _, cx| this.confirm_clear_p2p(cx)));
        let card = ui::Card::new(cx)
            .child(ui::Item::setting("p2p-cache", false, cx).child(ui::settings_text("Cache size", Some(used), cx)).child(size.flex_none()))
            .child(ui::Item::setting("p2p-clear", true, cx).child(ui::settings_text("Clear Cache", Some("Stops sharing everything in it. Files you saved to Downloads stay."), cx)).child(clear));
        let caption = "Waffle P2P files wait here, encrypted, until you save them, and are shared from here. When it's full, the files used longest ago make room.";
        ui::settings_group("Cache", cx).child(card).child(ui::settings_caption(caption, cx))
    }

    // Clearing stops every share at once, your own included, so it asks first.
    fn confirm_clear_p2p(&mut self, cx: &mut Context<Self>) {
        let body = "Everything you're sharing stops, including your own files, and their links stop working. Files you saved to Downloads stay.";
        self.confirm(
            "Clear the Waffle P2P cache?",
            body,
            "Clear Cache",
            |this, _, cx| {
                transfer::clear(cx);
                this.show_toast("Cleared the Waffle P2P cache.", cx);
                this.update_prefs(cx, |_| {});
            },
            cx,
        );
    }
}
