//! Editing a sent message where it stands: the message's text turns into a box of its own, apart from the
//! composer, whose draft stays as it was.
use gpui_kit::{AppContext as _, Context, Entity, Focusable as _, KeyDownEvent, ScrollHandle, SharedString, Subscription, Window};

use crate::{
    ComposerState, InputEvent, Waffle,
    completion::wire_text,
    composer::{lines, shorthand, suggest::Autocomplete},
    discord::{self, Message},
    message_menu::{Facts, MessageAction},
    part::Column,
};

const MAX_ROWS: usize = 20;

pub(crate) struct EditBox {
    pub message: Message,
    pub input: Entity<ComposerState>,
    pub auto: Option<Autocomplete>,
    pub scroll: ScrollHandle,
    // What Discord said to the last try.
    pub error: Option<SharedString>,
    // The composer that had the keyboard before, to give it back.
    in_thread: bool,
    _changes: Subscription,
}

/// What the message's row draws of it.
#[derive(Clone)]
pub(crate) struct EditView {
    pub id: String,
    pub input: Entity<ComposerState>,
    pub auto: Option<Autocomplete>,
    pub scroll: ScrollHandle,
    pub error: Option<SharedString>,
}

/// What Enter does with the box.
#[derive(Debug, PartialEq)]
enum Outcome {
    Close,
    AskDelete,
    TooLong(usize),
    Save(String),
}

// `was` and `now` are the text as Discord takes it. Emptied, a message with nothing else in it goes.
fn outcome(was: &str, now: &str, has_more: bool, limit: usize) -> Outcome {
    let now = now.trim();
    let length = now.chars().count();
    match () {
        _ if now.is_empty() && !has_more => Outcome::AskDelete,
        _ if now == was.trim() => Outcome::Close,
        _ if length > limit => Outcome::TooLong(length),
        _ => Outcome::Save(now.to_owned()),
    }
}

/// Discord's words for an edit over the limit.
fn too_long(length: usize, limit: usize) -> String {
    format!("Please make your message of {length} characters shorter. We've set the limit at {limit} characters to be courteous to others.")
}

impl Waffle {
    pub(crate) fn start_edit(&mut self, message: Message, window: &mut Window, cx: &mut Context<Self>) {
        let content = self.editable(&message.content, cx);
        let end = content.text().len();
        let input = cx.new(|cx| {
            let mut state = ComposerState::new(window, cx).submit_on_enter(true);
            state.set_auto_grow(1, MAX_ROWS, cx);
            state.set_value(content, window, cx);
            state.set_selected_range(end..end, cx);
            state
        });
        let changes = cx.subscribe_in(&input, window, Self::on_edit_input);
        crate::chat::composer::live_preview::follow(&input, cx);
        self.remeasure_edited();
        self.focused_message = None;
        let in_thread = self.thread_in_pane().is_some_and(|t| t.id == message.channel_id);
        self.editing = Some(EditBox { message, input: input.clone(), auto: None, scroll: ScrollHandle::new(), error: None, in_thread, _changes: changes });
        self.edit_changed(cx);
        input.update(cx, |state, cx| state.focus(window, cx));
    }

    /// Up arrow in an empty composer edits your last message, like Discord.
    pub(crate) fn edit_last(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(channel) = self.compose_channel() else { return false };
        let channel_id = channel.id.clone();
        if let Some((_, draft)) = self.extras.last_command.clone().filter(|(of, _)| *of == channel_id) {
            self.drafts.set(&channel_id, draft);
            self.restore_draft(window, cx);
            self.redraw_main(cx);
            return true;
        }
        let Some(channel) = self.compose_channel() else { return false };
        let mine = Facts { mine: true, ..Default::default() };
        let last = self.feeds.get(&channel.id).and_then(|f| f.messages.iter().rev().find(|m| m.author.id == self.my_id() && MessageAction::Edit.allowed(m, &mine))).cloned();
        let Some(last) = last else { return false };
        self.start_edit(last, window, cx);
        true
    }

    pub(crate) fn edit_view(&self) -> Option<EditView> {
        self.editing.as_ref().map(|e| EditView { id: e.message.id.clone(), input: e.input.clone(), auto: e.auto.clone(), scroll: e.scroll.clone(), error: e.error.clone() })
    }

    /// Closes the box unsaved and gives the keyboard back to its composer.
    pub(crate) fn cancel_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.remeasure_edited();
        let Some(edit) = self.editing.take() else { return };
        self.after_edit(edit.in_thread, window, cx);
    }

    fn after_edit(&mut self, in_thread: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.use_compose(in_thread, cx);
        self.composer.read(cx).focus_handle(cx).focus(window, cx);
        self.redraw(Column::Main, cx);
        self.redraw(Column::Panel, cx);
    }

    fn on_edit_input(&mut self, input: &Entity<ComposerState>, event: &InputEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            InputEvent::Change if self.picture_typed_emoji(input, window, cx) => {}
            InputEvent::Change => {
                let auto = self.editing.as_ref().and_then(|e| self.suggest_in(&e.input, cx));
                if let Some(edit) = &mut self.editing {
                    (edit.auto, edit.error) = (auto, None);
                }
                self.edit_changed(cx);
            }
            InputEvent::PressEnter { shift: false, .. } if self.editing.as_ref().is_some_and(|e| e.auto.is_some()) => self.pick_edit_suggestion(None, window, cx),
            InputEvent::PressEnter { shift: true, .. } => lines::after_break(input, window, cx),
            InputEvent::PressEnter { shift: false, .. } if shorthand::wants_line(input, cx) => input.update(cx, |state, cx| state.insert("\n", window, cx)),
            InputEvent::PressEnter { shift: false, .. } => self.save_edit_box(window, cx),
            _ => {}
        }
    }

    // The row is as tall as the box, so its height is measured again.
    fn edit_changed(&mut self, cx: &mut Context<Self>) {
        self.remeasure_edited();
        self.redraw(Column::Main, cx);
        self.redraw(Column::Panel, cx);
    }

    fn remeasure_edited(&self) {
        let Some(edit) = &self.editing else { return };
        let Some(list) = self.list_showing(&edit.message.channel_id) else { return };
        let Some(ix) = self.feeds.get(&edit.message.channel_id).and_then(|f| f.messages.iter().position(|m| m.id == edit.message.id)) else { return };
        if ix < list.item_count() {
            list.remeasure_items(ix..ix + 1);
        }
    }

    /// Takes the row picked (or the highlighted one) into the box.
    pub(crate) fn pick_edit_suggestion(&mut self, row: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(edit) = &mut self.editing else { return };
        let Some(auto) = edit.auto.take() else { return };
        let input = edit.input.clone();
        self.take_completion(&input, &auto, row.unwrap_or(auto.selected), window, cx);
        self.edit_changed(cx);
    }

    /// Keys the box takes before its text does.
    pub(crate) fn on_edit_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(edit) = &mut self.editing else { return };
        let modifiers = event.keystroke.modifiers;
        let secondary = if cfg!(target_os = "macos") { modifiers.platform } else { modifiers.control };
        let key = event.keystroke.key.as_str();
        if let Some(mark) = crate::composer::format_mark(key, modifiers.shift).filter(|_| secondary && !modifiers.alt) {
            let input = edit.input.clone();
            crate::composer::toggle_format(&input, mark, window, cx);
            return cx.stop_propagation();
        }
        if crate::feed_keys::combo(&event.keystroke) == "alt+enter" {
            lines::break_line(&edit.input.clone(), window, cx);
            return cx.stop_propagation();
        }
        match (key, &mut edit.auto) {
            ("up" | "down", Some(auto)) => {
                auto.step(if key == "up" { -1 } else { 1 });
                edit.scroll.scroll_to_item(auto.scroll_row());
                self.edit_changed(cx);
            }
            ("escape", auto @ Some(_)) => {
                *auto = None;
                self.edit_changed(cx);
            }
            ("escape", None) => self.cancel_edit(window, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    /// An emoji from the picker goes in at the caret. The picker keeps the keyboard while it stays open.
    pub(crate) fn edit_emoji(&mut self, emoji: &crate::discord::Emoji, window: &mut Window, cx: &mut Context<Self>) {
        let picking = self.emoji_picker.is_some();
        let Some(input) = self.editing.as_ref().map(|edit| edit.input.clone()) else { return };
        input.update(cx, |state, cx| {
            let at = state.selected_range();
            crate::composer::suggest::insert_emoji(state, at, emoji, window, cx);
            if !picking {
                state.focus(window, cx);
            }
        });
        self.edit_changed(cx);
    }

    pub(crate) fn save_edit_box(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(edit) = &self.editing else { return };
        let limit = discord::message_limit(self.my_account.premium_type);
        let now = wire_text(&edit.input.read(cx).content());
        let has_more = !edit.message.files.is_empty() || !edit.message.media_files.is_empty() || !edit.message.stickers.is_empty();
        match outcome(&edit.message.content, &now, has_more, limit) {
            Outcome::Close => self.cancel_edit(window, cx),
            Outcome::TooLong(length) => self.notice("Your message is too long.", too_long(length, limit), "Okay", cx),
            Outcome::AskDelete => {
                let message = edit.message.clone();
                self.cancel_edit(window, cx);
                self.run_message_action(MessageAction::Delete, &message, false, window, cx);
            }
            Outcome::Save(content) => {
                self.remeasure_edited();
                let Some(edit) = self.editing.take() else { return };
                let (message, in_thread) = (edit.message.clone(), edit.in_thread);
                // Kept until Discord answers: a refusal opens the box again with what was typed.
                self.desk.saving_edit = Some(edit);
                self.after_edit(in_thread, window, cx);
                self.save_edit(message, content, cx);
            }
        }
    }

    /// Discord refused the edit: the message reads as before, and the box comes back with the text that failed.
    pub(crate) fn edit_failed(&mut self, original: &Message, why: impl Into<SharedString>, cx: &mut Context<Self>) {
        if let Some(m) = self.message_mut(&original.channel_id, &original.id) {
            // Only what the edit changed: reactions and embeds may have moved on since.
            (m.content, m.edited) = (original.content.clone(), original.edited);
        }
        let why = why.into();
        match self.desk.saving_edit.take().filter(|e| e.message.id == original.id && self.editing.is_none()) {
            Some(edit) => self.editing = Some(EditBox { error: Some(why), ..edit }),
            None => self.show_failure(why, cx),
        }
        self.edit_changed(cx);
    }

    /// Whether the box is open on a message still in a feed; one whose message was deleted closes itself.
    pub(crate) fn edit_open(&mut self) -> bool {
        let there = self.editing.as_ref().is_some_and(|e| self.feeds.get(&e.message.channel_id).is_some_and(|f| f.messages.iter().any(|m| m.id == e.message.id)));
        if !there {
            self.editing = None;
        }
        there
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_edit_saves_only_a_change_that_fits() {
        assert_eq!(outcome("hi", " hi ", false, 10), Outcome::Close);
        assert_eq!(outcome("hi", "hey", false, 10), Outcome::Save("hey".into()));
        assert_eq!(outcome("hi", "0123456789ab", false, 10), Outcome::TooLong(12));
    }

    #[test]
    fn emptying_a_message_deletes_it_unless_it_carries_files() {
        assert_eq!(outcome("hi", "  ", false, 10), Outcome::AskDelete);
        assert_eq!(outcome("hi", "", true, 10), Outcome::Save(String::new()));
        assert_eq!(outcome("", "", true, 10), Outcome::Close);
    }
}
