// The text box's right-click menu, as Discord's desktop app has it, drawn as Waffle's menu instead of the OS one.
use super::*;
use crate::{
    menu::{Entry, item, submenu},
    settings::proto::picks::Pick,
};

// Cut and Copy with a selection, then Paste.
fn edit_entries(selected: bool, plain: bool) -> Vec<Entry> {
    use gpui_kit::component::input::{Copy, Cut, Paste};
    let mut out = Vec::new();
    if selected {
        out.push(item("Cut", |this, window, cx| this.composer_action(&Cut, window, cx)).shortcut("secondary+x").entry());
        out.push(item("Copy", |this, window, cx| this.composer_action(&Copy, window, cx)).shortcut("secondary+c").entry());
    }
    out.push(item("Paste", |this, window, cx| this.composer_action(&Paste, window, cx)).shortcut("secondary+v").entry());
    if plain {
        out.push(item("Paste as Plain Text", |this, window, cx| this.paste_plain(window, cx)).entry());
    }
    out
}

impl Waffle {
    pub(crate) fn open_text_box_menu(&mut self, at: gpui_kit::Point<Pixels>, cx: &mut Context<Self>) {
        let selected = !self.composer.read(cx).selected_range().is_empty();
        let commands = self.account_settings.pick(Pick::CommandSuggestions) != 0;
        let send_button = self.prefs.send_button;
        let slash = item("Slash Commands", move |this, _, cx| this.save_pick(Pick::CommandSuggestions, (!commands).into(), cx)).checked(commands);
        let send = item("Send Message Button", move |this, _, cx| {
            this.update_prefs(cx, |p| p.send_button = !send_button);
            this.redraw_main(cx);
        });
        let mut entries = vec![submenu("Suggestions", vec![slash.entry()]).entry(), send.checked(send_button).entry(), Entry::Separator];
        entries.extend(self.spelling_entries(at, cx));
        if spell::HAS_SPELLER {
            entries.extend(self.spellcheck_entries());
            entries.push(Entry::Separator);
        }
        entries.extend(edit_entries(selected, self.plain_paste_differs(cx) && self.can_attach_here()));
        self.open_menu(at, entries, cx);
    }

    fn composer_action(&mut self, action: &dyn gpui_kit::Action, window: &mut Window, cx: &mut Context<Self>) {
        let focus = self.composer.read(cx).focus_handle(cx);
        focus.focus(window, cx);
        // Deferred: a menu row runs inside Waffle's update, and the composer's own capture listeners
        // (Paste's) update Waffle again, which gpui panics on.
        let action = action.boxed_clone();
        window.defer(cx, move |window, cx| focus.dispatch_action(action.as_ref(), window, cx));
    }
}
