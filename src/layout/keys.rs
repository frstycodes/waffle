// Keys at the app's root: Esc closes whatever is in front, one surface a press, then works on the chat; the app-wide
// shortcuts; and typing with nothing focused, which goes to the composer.
use gpui_kit::{Context, KeyDownEvent, Keystroke, Window};

use crate::{Waffle, discord::ChannelKind, part::Column, ui};

impl Waffle {
    // Before anything in the dialog hears it: its own Esc handler would close it and let the key go on to close the
    // surface behind too.
    pub(super) fn on_root_key_first(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if plain(&event.keystroke, "escape") && ui::Dialog::has_keyboard(window, cx) && self.close_front(window, cx) {
            cx.stop_propagation();
        }
    }

    pub(super) fn on_root_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        if self.record_keystroke(keystroke, cx) {
            return cx.stop_propagation();
        }
        if self.confirm_in_front() && self.dialog_key().is_some_and(|key| crate::feed_keys::combo(keystroke) == key) {
            self.confirm_dialog(window, cx);
            return cx.stop_propagation();
        }
        if plain(keystroke, "escape") {
            // A dialog still drawn has just closed itself, on this same key.
            if self.close_front(window, cx) || ui::Dialog::has_keyboard(window, cx) || self.escape_chat(window, cx) {
                cx.stop_propagation();
            }
            return;
        }
        // Not a key held down since the menu row that opened the dialog. A destructive confirm's Enter is only its focused
        // button's, Cancel to begin with.
        if plain(keystroke, "enter") && !event.is_held && self.confirm_in_front() && self.dialog.as_ref().is_some_and(|d| !d.danger) && ui::Dialog::at_rest(window, cx) {
            self.confirm_dialog(window, cx);
            return cx.stop_propagation();
        }
        // What the rest act on is behind a dialog or a settings window.
        if self.dialog_open() || self.settings_open() || ui::Dialog::has_keyboard(window, cx) {
            return;
        }
        if keystroke.key == "k" && (keystroke.modifiers.platform || keystroke.modifiers.control) {
            self.open_switcher(window, cx);
            return cx.stop_propagation();
        }
        if let Some(forward) = super::history_step(keystroke) {
            self.navigate(forward, window, cx);
            return cx.stop_propagation();
        }
        if keystroke.modifiers.alt && (keystroke.key == "up" || keystroke.key == "down") {
            self.step_channel(if keystroke.key == "up" { -1 } else { 1 }, window, cx);
            return cx.stop_propagation();
        }
        if self.on_viewer_key(keystroke, cx) {
            return cx.stop_propagation();
        }
        if keystroke.key == "pagedown" && keystroke.modifiers.shift && self.leave_feed_behind(cx) {
            return cx.stop_propagation();
        }
        if self.focus.is_focused(window) && self.type_into_composer(keystroke, window, cx) {
            cx.stop_propagation();
        }
    }

    // Closes the front surface, in the order they are drawn (`render_root`), and only that one.
    fn close_front(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        // Opened from a field in a settings window or a dialog, and drawn over both.
        if self.emoji_picker.as_ref().is_some_and(crate::EmojiTarget::over_settings) {
            self.emoji_picker = None;
            cx.notify(); // lint-allow(global-notify): the picker over a settings window is drawn by the root
            return true;
        }
        let on_stage = self.call_fullscreen && self.call_view && self.stage_ui.popout.is_none();
        // The member picker is a dialog the server settings draw.
        if self.close_root_dialog(cx) || self.close_member_picker(cx) || self.close_top_menu(cx) {
            return true;
        }
        // The stage covers the settings and the viewer, which aren't drawn over it.
        if on_stage {
            if !self.close_top_overlay(cx) {
                self.set_call_fullscreen(false, window, cx);
            }
            return true;
        }
        let covering = self.settings_open() || self.viewer.is_some();
        // A dialog a settings page draws and closes itself, not the window behind it.
        if covering && ui::Dialog::has_keyboard(window, cx) {
            return false;
        }
        if self.server_settings.is_some() {
            self.close_server_settings(false, cx);
        } else if self.channel_settings.is_some() {
            self.close_channel_settings(false, cx);
        } else if self.settings.is_some() {
            self.close_settings(cx);
        } else if self.viewer.is_some() {
            self.close_viewer(cx);
        } else {
            return self.close_top_overlay(cx);
        }
        true
    }

    fn close_top_menu(&mut self, cx: &mut Context<Self>) -> bool {
        let closed = self.menu.take().is_some();
        if closed {
            cx.notify(); // lint-allow(global-notify): the menu is drawn by the root, over the columns
        }
        closed
    }

    // Esc with nothing over the chat: out of a search, a reply or an edit, then the feed's own rules.
    fn escape_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        // A forum's new post form, in the posts' place.
        if self.chat_in_front() && self.close_new_post(cx) {
            return true;
        }
        if self.panel_open && self.mod_view_escape(cx) {
            return true;
        }
        // On a DM call's stage, back to the chat.
        if self.call_view && self.call.as_ref().is_some_and(|c| c.guild_id.is_none()) {
            self.back_to_chat(window, cx);
            return true;
        }
        if self.panel_showing(|p| matches!(p, crate::RightPanel::Search(_))) {
            self.close_panel(cx);
            return true;
        }
        if self.chat_in_front() && self.edit_open() {
            self.cancel_edit(window, cx);
            return true;
        }
        if self.chat_in_front() && self.replying.is_some() {
            self.cancel_reply(cx);
            return true;
        }
        self.leave_feed_behind(cx)
    }

    // Discord's rules for Esc and Shift+Page Down in the feed: to the present and read first; when it was both already,
    // the thread or the call's chat beside it closes; else the feed goes to its end.
    fn leave_feed_behind(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.chat_in_front() {
            return false;
        }
        let Some(id) = self.channel.as_ref().map(|c| c.id.clone()) else { return false };
        if self.channel.as_ref().is_some_and(|c| c.kind == crate::discord::ChannelKind::Forum) {
            let post = self.panel_showing(|p| matches!(p, crate::RightPanel::Thread(_)));
            if post {
                self.close_thread_pane(cx);
            }
            return post;
        }
        let moved = self.return_to_present(cx);
        let unread = self.unread(&id) || self.mention_count(&id) > 0 || self.unread_marker.is_some();
        if unread {
            self.mark_channel_read(&id, cx);
            self.unread_marker = None;
        }
        if moved || unread {
            self.redraw(Column::Main, cx);
        } else if self.panel_showing(|p| matches!(p, crate::RightPanel::Thread(_))) {
            self.close_thread_pane(cx);
        } else if self.call_view && !self.scrolled_up {
            self.call_chat = false;
            self.stage_ui.chat_left_by_key = true;
            self.redraw(Column::Main, cx);
        } else {
            self.glide(crate::glide::Glide::End, cx);
        }
        true
    }

    // The open channel's messages are on screen: no page, stage or viewer is drawn in their place.
    fn chat_in_front(&self) -> bool {
        let covered = self.settings_open() || self.viewer.is_some() || self.inbox_page || self.guild_page.is_some();
        self.channel.is_some() && !covered && (!self.call_view || self.call_chat_shown())
    }

    // Typing with nothing focused writes to the composer, as does Tab without a character.
    fn type_into_composer(&mut self, keystroke: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let text = crate::feed_keys::typed(keystroke);
        let writable = self.channel.as_ref().is_some_and(|c| c.kind != ChannelKind::Forum && self.can_write_in(c));
        if !(text.is_some() || plain(keystroke, "tab")) || !self.chat_in_front() || !writable {
            return false;
        }
        self.composer.update(cx, |state, cx| {
            state.focus(window, cx);
            if let Some(text) = text {
                state.insert(text, window, cx);
            }
        });
        true
    }
}

fn plain(keystroke: &Keystroke, key: &str) -> bool {
    keystroke.key == key && !keystroke.modifiers.modified()
}
