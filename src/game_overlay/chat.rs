// The overlay's chat widget: the call's messages from the newest up, older ones loading as you scroll to them, and
// the field that sends to it.
use gpui_kit::{
    AnyElement, App, Context, Focusable, IntoElement, ListAlignment, ListOffset, ListState, ParentElement, Styled, WeakEntity, Window,
    component::input::Input,
    div, list, px,
};

use super::{GameOverlay, Line, Widget, widgets::header_text};
use crate::ui::prelude::*;

// How far past the widget's edges messages are laid out.
const OVERDRAW: f32 = 300.;
// Older messages load once this few are left above the first one in sight.
const LOAD_WITHIN: usize = 5;

pub(super) fn new_list(overlay: WeakEntity<GameOverlay>) -> ListState {
    let state = ListState::new(0, ListAlignment::Bottom, px(OVERDRAW));
    state.set_scroll_handler(move |event, _, cx| {
        if event.visible_range.start < LOAD_WITHIN {
            _ = overlay.update(cx, |this, cx| {
                let Some(channel) = this.snap.voice.as_ref().map(|v| v.channel_id.clone()) else { return };
                this.with_waffle(cx, |w, cx| w.load_older_in(channel, cx));
            });
        }
    });
    state
}

// Tells the list what changed between two readings of the chat, so whoever scrolled up stays where they were.
pub(super) fn follow(state: &ListState, old: &[Line], new: &[Line]) {
    let (head, tail) = kept(old, new);
    let top = state.logical_scroll_top();
    let added = new.len() - head - tail;
    if old.len() != new.len() || head + tail != old.len() {
        state.splice(head..old.len() - tail, added);
    }
    // Reading the oldest message as older ones came: still on that message.
    if head == 0 && tail > 0 && added > 0 && top.item_ix == 0 {
        state.scroll_to(ListOffset { item_ix: added, offset_in_item: top.offset_in_item });
    }
    let (from_old, from_new) = (old.len() - tail, new.len() - tail);
    let edited = (0..head).filter(|&i| old[i] != new[i]).chain((0..tail).filter(|&i| old[from_old + i] != new[from_new + i]).map(|i| from_new + i));
    for ix in edited {
        state.remeasure_items(ix..ix + 1);
    }
}

// How many messages at the start, then at the end, are the same ones in both.
fn kept(old: &[Line], new: &[Line]) -> (usize, usize) {
    let head = old.iter().zip(new).take_while(|(a, b)| a.id == b.id).count();
    let tail = old[head..].iter().rev().zip(new[head..].iter().rev()).take_while(|(a, b)| a.id == b.id).count();
    (head, tail)
}

impl GameOverlay {
    pub(super) fn chat_widget(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(voice) = self.snap.voice.as_ref() else {
            let header = header_text("Text chat", None, cx);
            let body = ui::col().p_4().text_color(palette::muted(cx)).child("Join a voice channel to chat in it.").into_any_element();
            return self.widget(Widget::Chat, header.into_any_element(), body, None, window, cx);
        };
        let header = header_text(format!("#{}", voice.channel), voice.place.clone(), cx);
        let header = ui::row().flex_1().min_w_0().gap_1().child(header).child(self.pin(Widget::Chat, self.snap.prefs.pin_chat, cx)).into_any_element();
        let body = match self.snap.chat.is_empty() {
            true => ui::col().p_4().text_color(palette::muted(cx)).child("Messages in this call's chat show up here.").into_any_element(),
            false => {
                let lines = self.snap.chat.clone();
                let rows = list(self.chat_list.clone(), move |ix, _, cx| lines.get(ix).map_or_else(|| div().into_any_element(), |line| chat_line(line, cx))).size_full().px_1p5();
                ui::ScrollArea::list(rows, &self.chat_list).size_full().into_any_element()
            }
        };
        let focus = self.input.read(cx).focus_handle(cx);
        let field = ui::Input::new("overlay-chat-field", Input::new(&self.input).appearance(false), &focus);
        let footer = div().w_full().child(field).into_any_element();
        self.widget(Widget::Chat, header, body, Some(footer), window, cx)
    }
}

fn chat_line(line: &Line, cx: &App) -> AnyElement {
    ui::row()
        .w_full()
        .items_start()
        .gap_2()
        .px_2()
        .py_1()
        .child(ui::Avatar::new(line.avatar.clone(), ui::AVATAR_MD).flex_none())
        .child(ui::col().flex_1().min_w_0().child(ui::line(line.author.clone()).font_weight(gpui_kit::FontWeight::SEMIBOLD).text_color(palette::strong(cx))).child(div().text_color(palette::text(cx)).child(line.text.clone())))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(ids: &[&str]) -> Vec<Line> {
        ids.iter().map(|id| Line { id: (*id).into(), author: "a".into(), avatar: "".into(), text: "t".into() }).collect()
    }

    #[test]
    fn only_what_changed_is_spliced() {
        assert_eq!(kept(&lines(&["3", "4"]), &lines(&["1", "2", "3", "4"])), (0, 2), "older ones came");
        assert_eq!(kept(&lines(&["1", "2"]), &lines(&["1", "2", "3"])), (2, 0), "a new one came");
        assert_eq!(kept(&lines(&["1", "2", "3"]), &lines(&["1", "3"])), (1, 1), "one was deleted");
    }

    #[test]
    fn reading_the_oldest_message_stays_on_it_as_older_ones_load() {
        let state = ListState::new(2, ListAlignment::Bottom, px(OVERDRAW));
        state.scroll_to(ListOffset { item_ix: 0, offset_in_item: gpui_kit::Pixels::ZERO });
        follow(&state, &lines(&["3", "4"]), &lines(&["1", "2", "3", "4"]));
        assert_eq!((state.item_count(), state.logical_scroll_top().item_ix), (4, 2));
    }
}
