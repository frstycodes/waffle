// A thread open in the side panel beside its channel, as Slack opens one: its messages and a field to reply in.
use std::{cell::Cell, rc::Rc};

use gpui_kit::{AnyElement, Context, Div, FocusHandle, FontWeight, ListAlignment, ListState, Window, prelude::*, px};

use crate::ui::Icon;
use crate::{
    RightPanel, Waffle,
    discord::Channel,
    icons::Glyph,
    palette,
    ui,
};

// How far past the pane's edges its list lays out rows, so a quick scroll doesn't show them arriving.
const OVERDRAW: f32 = 500.;
// What a message loses of the pane's width: the panel's 8px padding each side.
const PANE_CHROME: f32 = 16.;

pub(crate) struct ThreadPane {
    pub thread: Channel,
    pub list: ListState,
    // Keyboard focus on the pane's messages, apart from the channel feed's.
    pub focus: FocusHandle,
    // The pane's composer's height as it paints; the thread's messages stop above it.
    pub composer_height: Rc<Cell<f32>>,
    // Some while the thread is still being written: `thread` is then a stand-in Discord doesn't have.
    pub draft: Option<super::thread_new::NewThread>,
}

impl Waffle {
    // A thread's card, its row in the threads list or its name in a notice: the thread beside its channel.
    pub(crate) fn open_thread_panel(&mut self, thread: Channel, window: &mut Window, cx: &mut Context<Self>) {
        if !thread.is_request() && !self.threads_beside() {
            return self.open_channel(thread, window, cx);
        }
        self.open_thread_beside(thread, window, cx);
    }

    // "Open threads in split view".
    pub(super) fn threads_beside(&self) -> bool {
        self.account_settings.pick(crate::settings::proto::picks::Pick::ThreadsBeside) != 0
    }

    /// A click on a thread: beside its channel or in its place, as the setting says; Shift opens it the other way.
    pub(crate) fn follow_thread(&mut self, thread: Channel, window: &mut Window, cx: &mut Context<Self>) {
        match self.threads_beside() != window.modifiers().shift {
            true => self.open_thread_beside(thread, window, cx),
            false => self.open_channel(thread, window, cx),
        }
    }

    /// A click where a thread opens in full whatever the setting (the channel list, a forum's posts): Shift opens it beside.
    pub(crate) fn follow_thread_full(&mut self, thread: Channel, window: &mut Window, cx: &mut Context<Self>) {
        match window.modifiers().shift {
            true => self.open_thread_split(thread, window, cx),
            false => self.open_channel(thread, window, cx),
        }
    }

    /// The thread beside its channel, which opens first when it isn't the one open.
    pub(crate) fn open_thread_split(&mut self, thread: Channel, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(parent) = self.thread_home(&thread).filter(|p| self.channel.as_ref().is_none_or(|c| c.id != p.id)).cloned() {
            self.open_channel(parent, window, cx);
        }
        self.open_thread_beside(thread, window, cx);
    }

    pub(super) fn open_thread_beside(&mut self, thread: Channel, window: &mut Window, cx: &mut Context<Self>) {
        self.close_window(&thread.id);
        if !self.feeds.get(&thread.id).is_some_and(|f| f.loaded && f.gap_after.is_none()) {
            self.fetch_latest(&thread.id, cx);
        }
        self.show_thread_pane(&thread, cx);
        self.open_thread_compose(&thread, window, cx);
    }

    pub(super) fn show_thread_pane(&mut self, thread: &Channel, cx: &mut Context<Self>) {
        let list = ListState::new(0, ListAlignment::Bottom, px(OVERDRAW));
        let composer_height = Rc::new(Cell::new(0.));
        // The previous thread's composer goes back before this one's is made.
        self.use_compose(false, cx);
        self.show_panel(RightPanel::Thread(Box::new(ThreadPane { thread: thread.clone(), list, focus: cx.focus_handle(), composer_height, draft: None })), cx);
    }

    pub(crate) fn thread_pane_head(&self, pane: &ThreadPane, cx: &mut Context<Self>) -> Div {
        if pane.thread.is_request() {
            return self.request_pane_head(pane, cx);
        }
        if pane.draft.is_some() {
            return self.new_thread_head(cx);
        }
        let thread = self.thread_now(&pane.thread.id).unwrap_or_else(|| pane.thread.clone());
        let guild_id = self.guild_id.clone().unwrap_or_default();
        let (name, post) = (thread.name.clone(), self.is_post(&thread));
        let bell = (!post).then(|| {
            let silent = self.thread_silent(&thread);
            let id = thread.id.clone();
            ui::Button::new("thread-pane-bell").variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::IconSm).child(pane_glyph(if silent { Glyph::BellSlash } else { Glyph::Bell })).tooltip_text("Notification Settings").occlude()
                .on_mouse_down(gpui_kit::MouseButton::Left, cx.listener(move |this, e: &gpui_kit::MouseDownEvent, _, cx| this.open_thread_notify_menu(id.clone(), e.position, cx)))
        });
        let (menu, menu_guild, named) = (thread.clone(), guild_id.clone(), thread.clone());
        let more = ui::Button::new("thread-pane-more").variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::IconSm).child(pane_glyph(Glyph::More)).tooltip_text("More").occlude()
            .on_mouse_down(gpui_kit::MouseButton::Left, cx.listener(move |this, e: &gpui_kit::MouseDownEvent, _, cx| this.open_thread_pane_menu(thread.clone(), guild_id.clone(), e.position, cx)));
        let full = pane.thread.clone();
        let expand = ui::Button::new("thread-pane-full").variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::IconSm).child(pane_glyph(Glyph::Fullscreen)).tooltip_text("Open in Full View").occlude()
            .on_click(cx.listener(move |this, _, window, cx| this.open_channel(full.clone(), window, cx)));
        let close = ui::Button::new("thread-pane-close").variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::IconSm).child(pane_glyph(Glyph::X)).tooltip_text("Close").occlude()
            .on_click(cx.listener(|this, _, _, cx| this.close_panel(cx)));
        self.panel_frame(cx)
            .child(Icon::new(Glyph::Thread).size(ui::ICON_LG).flex_none().text_color(palette::muted(cx)))
            .child(
                ui::row().flex_1().min_w_0().child(
                    ui::line(name).id("thread-pane-name").text_size(ui::TEXT_MD).font_weight(FontWeight::SEMIBOLD).cursor_pointer().occlude()
                        .on_click(cx.listener(move |this, _, window, cx| this.open_channel(named.clone(), window, cx)))
                        .on_mouse_down(gpui_kit::MouseButton::Right, cx.listener(move |this, e: &gpui_kit::MouseDownEvent, _, cx| this.open_thread_menu(menu.clone(), menu_guild.clone(), e.position, cx))),
                ),
            )
            .children(bell)
            .child(more)
            .child(expand)
            .child(close)
    }

    pub(crate) fn thread_pane_feed(&self, pane: &ThreadPane, cx: &mut Context<Self>) -> AnyElement {
        self.side_feed(&pane.thread, &pane.list, self.side_widths.thread - PANE_CHROME, pane.composer_height.get(), cx)
    }

    pub(crate) fn thread_pane_body(&self, pane: &ThreadPane, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if pane.thread.is_request() {
            return self.request_pane_body(pane, cx);
        }
        if let Some(draft) = &pane.draft {
            return self.new_thread_body(pane, draft, window, cx);
        }
        if let Some(gate) = self.age_gate_for(&pane.thread) {
            return self.render_age_gate(gate, &pane.thread, cx);
        }
        let feed = self.thread_pane_feed(pane, cx);
        gpui_kit::div().id("thread-feed").relative().size_full().track_focus(&pane.focus).on_key_down(cx.listener(Self::on_feed_key)).child(feed).children(self.drop_zone(&pane.thread, cx)).into_any_element()
    }
}

// The pane's tools keep the 32px hit area but draw their outlined glyphs at 16px, quieter than the header's 20.
pub(crate) fn pane_glyph(glyph: Glyph) -> Icon {
    Icon::new(glyph).size(ui::ICON_MD)
}

impl Waffle {
    pub(crate) fn thread_pane(&self) -> Option<&ThreadPane> {
        match &self.right_panel {
            RightPanel::Thread(pane) => Some(pane),
            _ => None,
        }
    }
}
