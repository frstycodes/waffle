// The thread pane's composer is the channel's composer run in a second slot. The one in use holds Waffle's
// composer fields and the other waits here, so attachments, pickers, replies, commands and drafts work in both.
use std::{cell::Cell, mem::swap, rc::Rc};

use crate::*;
use gpui_kit::{AnyElement, IntoElement, div};

pub(crate) struct ComposeSlot {
    composer: Entity<ComposerState>,
    has_draft: bool,
    send_error: Option<SharedString>,
    replying: Option<Message>,
    reply_ping: bool,
    pending_files: Vec<attachments::PendingFile>,
    editing: Option<Message>,
    autocomplete: Option<Autocomplete>,
    hold_up: Option<send_options::HoldUp>,
}

impl Waffle {
    // The channel the composer in use sends to: the open thread's while its pane's composer is in use.
    pub(crate) fn compose_channel(&self) -> Option<&Channel> {
        self.compose_thread.as_ref().or(self.channel.as_ref())
    }

    // A thread opened in the pane gets a composer of its own, with that thread's draft, and takes the focus.
    pub(crate) fn open_thread_compose(&mut self, thread: &Channel, window: &mut Window, cx: &mut Context<Self>) {
        self.use_compose(false, cx);
        let composer = cx.new(|cx| {
            let mut state = ComposerState::new(window, cx).placeholder(format!("Message {}", thread.name)).submit_on_enter(true);
            state.set_auto_grow(1, 10, cx);
            state
        });
        // lint-allow(detached-task): the subscription ends with the composer it watches
        cx.subscribe_in(&composer, window, Self::on_composer).detach();
        // lint-allow(detached-task): the observer ends with the composer it watches
        cx.observe(&composer, |this, _, cx| this.on_composer_selection(cx)).detach();
        self.compose_slot = Some(ComposeSlot { composer, has_draft: false, send_error: None, replying: None, reply_ping: true, pending_files: Vec::new(), editing: None, autocomplete: None, hold_up: None });
        self.use_compose(true, cx);
        self.restore_draft(window, cx);
        self.composer.update(cx, |state, cx| state.focus(window, cx));
    }

    // Makes the channel's (false) or the thread's (true) composer the one in use; pickers opened from the other close.
    pub(crate) fn use_compose(&mut self, thread: bool, cx: &mut Context<Self>) {
        if self.compose_thread.is_some() == thread || (thread && self.thread_in_pane().is_none()) {
            return;
        }
        if self.compose_slot.is_none() {
            return;
        }
        self.swap_compose();
        self.gif_picker = None;
        if matches!(self.emoji_picker, Some(EmojiTarget::Composer)) {
            self.emoji_picker = None;
        }
        self.redraw_overlays(cx);
        self.redraw(part::Column::Main, cx);
        self.redraw(part::Column::Panel, cx);
    }

    // A reply or an edit goes to the composer of the message's own channel.
    pub(crate) fn compose_for(&mut self, channel_id: &str, cx: &mut Context<Self>) {
        let in_thread = self.thread_in_pane().is_some_and(|t| t.id == channel_id);
        self.use_compose(in_thread, cx);
    }

    // The thread pane closed or moved on: the channel's composer comes back and the thread's is dropped.
    pub(crate) fn settle_compose(&mut self) {
        if self.thread_in_pane().is_some() {
            return;
        }
        if self.compose_thread.is_some() {
            self.swap_compose();
        }
        self.compose_slot = None;
    }

    // Draws one composer: the other slot is swapped in for the drawing and back out after it.
    pub(crate) fn draw_composer(&mut self, thread: bool, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if !thread {
            self.settle_compose();
        }
        let height = match thread {
            true => self.thread_composer_height(),
            false => Some(self.composer_height.clone()),
        };
        let Some(height) = height else { return div().into_any_element() };
        let swapped = self.compose_thread.is_some() != thread && self.compose_slot.is_some();
        if swapped {
            self.swap_compose();
        }
        let composer = self.composer_view(thread, height, window, cx);
        if swapped {
            self.swap_compose();
        }
        composer
    }

    pub(crate) fn thread_composer_height(&self) -> Option<Rc<Cell<f32>>> {
        match &self.right_panel {
            RightPanel::Thread(pane) => Some(pane.composer_height.clone()),
            _ => None,
        }
    }

    fn thread_in_pane(&self) -> Option<&Channel> {
        match &self.right_panel {
            RightPanel::Thread(pane) => Some(&pane.thread),
            _ => None,
        }
    }

    fn swap_compose(&mut self) {
        let thread = match self.compose_thread.take() {
            Some(_) => None,
            None => self.thread_in_pane().cloned(),
        };
        let Some(slot) = self.compose_slot.as_mut() else { return };
        swap(&mut self.composer, &mut slot.composer);
        swap(&mut self.has_draft, &mut slot.has_draft);
        swap(&mut self.send_error, &mut slot.send_error);
        swap(&mut self.replying, &mut slot.replying);
        swap(&mut self.reply_ping, &mut slot.reply_ping);
        swap(&mut self.pending_files, &mut slot.pending_files);
        swap(&mut self.editing, &mut slot.editing);
        swap(&mut self.autocomplete, &mut slot.autocomplete);
        swap(&mut self.hold_up, &mut slot.hold_up);
        self.compose_thread = thread;
    }
}
