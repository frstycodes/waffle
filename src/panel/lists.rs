// The side panel's pinned messages and threads, which the header's Pins and Threads buttons open in place of the
// members.
use gpui_kit::{AnyElement, App, Context, Div, FontWeight, prelude::*};

use crate::ui::Icon;
use crate::{
    RightPanel, Waffle,
    discord::{Channel, ChannelKind},
    icons::Glyph,
    illustration::Illustration,
    palette,
    ui,
};

impl Waffle {
    // The header's Pins button and Ctrl+P: the channel's pins in the panel, or back to the members.
    pub(crate) fn toggle_pins_panel(&mut self, cx: &mut Context<Self>) {
        if self.panel_showing(|p| matches!(p, RightPanel::Pins)) {
            return self.close_panel(cx);
        }
        self.open_pins_panel(cx);
    }

    // "See all pinned messages": the pins in the panel, opened even when they already show.
    pub(crate) fn open_pins_panel(&mut self, cx: &mut Context<Self>) {
        self.forget_side_thread();
        self.right_panel = RightPanel::Pins;
        self.panel_open = true;
        self.open_pins(cx);
    }

    // The header's Threads button and "See all threads": the open channel's threads in the panel, or back to the members.
    pub(crate) fn toggle_threads_panel(&mut self, cx: &mut Context<Self>) {
        if self.panel_showing(|p| matches!(p, RightPanel::Threads(_))) {
            return self.close_panel(cx);
        }
        self.open_threads_panel(cx);
    }

    pub(crate) fn open_threads_panel(&mut self, cx: &mut Context<Self>) {
        self.open_threads_browser(cx);
    }

    // The open thread, when the member list is its own people rather than the channel's: a closed thread's aren't sent,
    // and an announcement's readers are its channel's.
    pub(super) fn thread_listing_members(&self) -> Option<&Channel> {
        self.channel.as_ref().filter(|c| c.raw_type != crate::thread_state::ANNOUNCEMENT_THREAD && c.thread.as_ref().is_some_and(|m| !m.archived))
    }

    pub(super) fn no_thread_members(&self, thread: &Channel, cx: &App) -> AnyElement {
        let title = if self.is_post(thread) { "There's no one in this post." } else { "There's no one in this thread." };
        ui::Empty::new("thread-members-empty", Illustration::ForumEmpty, title, "You can invite people by @mentioning them in a message.", cx).into_any_element()
    }

    // What the panel showed no longer fits the open channel: it shows the members instead, open or shut as they were left.
    fn back_to_members(&mut self, cx: &mut Context<Self>) {
        self.right_panel = RightPanel::Members;
        self.panel_open = self.left_open();
        cx.notify(); // lint-allow(global-notify): the panel's width and the header's lit button follow what it shows
    }

    // Another channel opened: the pins follow it, and threads stay only where a channel can have them.
    pub(crate) fn follow_side_list(&mut self, cx: &mut Context<Self>) {
        match self.right_panel {
            RightPanel::Pins => self.open_pins(cx),
            // The server's threads stay while you go through its channels.
            RightPanel::Threads(ref browser) if browser.server().is_some() => {
                if browser.server() != self.guild_id.as_deref() {
                    self.back_to_members(cx);
                }
            }
            RightPanel::Threads(ref browser) if self.channel.as_ref().is_some_and(|c| has_threads(c) && browser.follows_other(&c.id)) => self.open_threads_browser(cx),
            RightPanel::Threads(_) if !self.channel.as_ref().is_some_and(has_threads) => self.back_to_members(cx),
            // A thread stays beside its own channel; opening the thread itself, or anywhere else, closes it.
            RightPanel::Thread(ref pane) if self.channel.as_ref().is_none_or(|c| pane.thread.parent_id.as_ref() != Some(&c.id)) => self.back_to_members(cx),
            RightPanel::Members => self.panel_open = self.left_open(),
            _ => {}
        }
    }

    pub(crate) fn side_list_head(&self, cx: &mut Context<Self>) -> Option<Div> {
        let (glyph, title) = match self.right_panel {
            RightPanel::Pins => (Glyph::Pin, "Pinned Messages"),
            _ => return None,
        };
        let close = ui::Button::new("close-side-list").variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::IconSm).child(super::thread::pane_glyph(Glyph::X)).tooltip_text("Close").occlude().on_click(cx.listener(|this, _, _, cx| this.close_panel(cx)));
        Some(
            self.panel_frame(cx)
                .child(Icon::new(glyph).size(ui::ICON_LG).flex_none().text_color(palette::muted(cx)))
                .child(ui::line(title).flex_1().text_size(ui::TEXT_MD).font_weight(FontWeight::SEMIBOLD))
                .child(close),
        )
    }
}

// Text channels (announcement ones included) hold threads; the header shows its Threads button on them.
pub(crate) fn has_threads(channel: &Channel) -> bool {
    channel.kind == ChannelKind::Text
}
