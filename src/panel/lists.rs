// The side panel's pinned messages and threads, which the header's Pins and Threads buttons open in place of the
// members.
use gpui_kit::{AnyElement, App, Context, Div, FontWeight, SharedString, component::Icon, div, prelude::*};

use crate::{
    RightPanel, Waffle,
    discord::{Channel, ChannelKind},
    icons::Glyph,
    illustration::Illustration,
    palette,
    ui::{self, RowHeight},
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
        self.right_panel = RightPanel::Pins;
        self.panel_open = true;
        self.open_pins(cx);
    }

    // The header's Threads button and "See all threads": the open channel's threads in the panel, or back to the members.
    pub(crate) fn toggle_threads_panel(&mut self, cx: &mut Context<Self>) {
        if self.panel_showing(|p| matches!(p, RightPanel::Threads)) {
            return self.close_panel(cx);
        }
        self.open_threads_panel(cx);
    }

    pub(crate) fn open_threads_panel(&mut self, cx: &mut Context<Self>) {
        self.show_panel(RightPanel::Threads, cx);
    }

    // What the panel showed no longer fits the open channel: it shows the members instead, open or closed as it was.
    fn back_to_members(&mut self, cx: &mut Context<Self>) {
        self.right_panel = RightPanel::Members;
        cx.notify(); // lint-allow(global-notify): the panel's width and the header's lit button follow what it shows
    }

    // Another channel opened: the pins follow it, and threads stay only where a channel can have them.
    pub(crate) fn follow_side_list(&mut self, cx: &mut Context<Self>) {
        match self.right_panel {
            RightPanel::Pins => self.open_pins(cx),
            RightPanel::Threads if !self.channel.as_ref().is_some_and(has_threads) => self.back_to_members(cx),
            // A thread stays beside its own channel; opening the thread itself, or anywhere else, closes it.
            RightPanel::Thread(ref pane) if self.channel.as_ref().is_none_or(|c| pane.thread.parent_id.as_ref() != Some(&c.id)) => self.back_to_members(cx),
            _ => {}
        }
    }

    pub(crate) fn side_list_head(&self, cx: &mut Context<Self>) -> Option<Div> {
        let (glyph, title) = match self.right_panel {
            RightPanel::Pins => (Glyph::Pin, "Pinned Messages"),
            RightPanel::Threads => (Glyph::Thread, "Threads"),
            _ => return None,
        };
        let close = ui::Button::new("close-side-list").variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::IconSm).child(super::thread::pane_glyph(Glyph::X)).tooltip_text("Close").occlude().on_click(cx.listener(|this, _, _, cx| this.close_panel(cx)));
        Some(
            self.panel_frame(cx)
                .child(Icon::new(glyph).size(ui::ICON_LG).flex_none().text_color(palette::muted(cx)))
                .child(ui::line(title).flex_1().text_size(ui::TEXT_MD).font_weight(FontWeight::SEMIBOLD))
                .child(close),
        )
    }

    // Discord's threads list: the ones we joined, then the channel's other active ones, each opening on click.
    pub(crate) fn threads_body(&self, cx: &mut Context<Self>) -> AnyElement {
        let (Some(channel), Some(guild)) = (self.channel.as_ref(), self.guild()) else { return threads_empty(cx) };
        let active = guild.threads.iter().filter(|t| t.parent_id.as_ref() == Some(&channel.id) && !t.thread.as_ref().is_some_and(|m| m.archived));
        let (joined, other): (Vec<&Channel>, Vec<&Channel>) = active.partition(|t| t.thread.as_ref().is_some_and(|m| m.joined));
        if joined.is_empty() && other.is_empty() {
            return threads_empty(cx);
        }
        let now = chrono::Utc::now().timestamp_millis();
        let mut out = ui::col().gap_0p5();
        // lint-allow(unvirtualized-list): one channel's active threads, which Discord caps at a thousand a server and few channels near.
        for (label, threads) in [(format!("{} joined threads", joined.len()), joined), (format!("{} other active threads", other.len()), other)] {
            if threads.is_empty() {
                continue;
            }
            out = out.child(crate::panel::group_label(label, cx)).children(threads.into_iter().map(|t| self.thread_row(t, now, cx)));
        }
        out.into_any_element()
    }

    // A thread's name over its latest message, when this app has it, or how long ago it was last active.
    fn thread_row(&self, thread: &Channel, now: i64, cx: &mut Context<Self>) -> AnyElement {
        let last = self.feeds.get(&thread.id).and_then(|f| f.messages.last());
        let since = |id: &str| crate::panel::ago(now - crate::system_message::snowflake_ms(id) as i64);
        let line = match last {
            Some(message) => ui::row()
                .gap_1()
                .child(ui::Avatar::new(message.author.avatar.clone(), ui::AVATAR_XS).flex_none())
                .child(div().flex_none().font_weight(FontWeight::MEDIUM).child(format!("{}:", self.user_name(&message.author.id, cx))))
                .child(ui::line(message.content.clone()).flex_1())
                .child(div().flex_none().child(format!("• {}", since(&message.id)))),
            None => ui::row().child(ui::line(format!("No recent messages • {}", since(thread.last_message_id.as_deref().unwrap_or(&thread.id))))),
        };
        let open = thread.clone();
        let (menu, guild_id) = (thread.clone(), self.guild_id.clone().unwrap_or_default());
        ui::Item::new(SharedString::from(format!("thread-row-{}", thread.id)), thread.name.clone(), cx)
            .lead(Icon::new(Glyph::Thread).size(ui::ICON_LG).text_color(palette::muted(cx)))
            .subtitle(line.text_color(palette::muted(cx)))
            .height(RowHeight::Tall)
            .on_click(cx.listener(move |this, _, window, cx| this.open_thread_panel(open.clone(), window, cx)))
            .on_mouse_down(gpui_kit::MouseButton::Right, cx.listener(move |this, e: &gpui_kit::MouseDownEvent, _, cx| this.open_thread_menu(menu.clone(), guild_id.clone(), e.position, cx)))
            .into_any_element()
    }
}

// Text channels (announcement ones included) hold threads; the header shows its Threads button on them.
pub(crate) fn has_threads(channel: &Channel) -> bool {
    channel.kind == ChannelKind::Text
}

fn threads_empty(cx: &App) -> AnyElement {
    ui::Empty::new("threads-empty", Illustration::ForumEmpty, "There are no threads.", "Stay focused on a conversation with a thread - a temporary text channel.", cx).into_any_element()
}
