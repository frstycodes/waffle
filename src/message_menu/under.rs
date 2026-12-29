// What the pointer was on when a message menu opened: selected text, or a link in the message's own text.
use gpui_kit::{App, Entity, Context, MouseButton, MouseDownEvent, MouseUpEvent, Pixels, PlatformInput, Point, Window, base::TextSelection, component::input::InputState};

use crate::{
    Waffle,
    icons::Glyph,
    menu::{Entry, item},
};

#[derive(Default)]
pub(crate) struct Under {
    pub text: String,
    // The server's AutoMod rules the text could join.
    pub rules: super::filter::Rules,
    link: Option<String>,
    // Pressed just now, and what the open menu is for.
    pub pointed: Option<super::Pointed>,
    pub on: Option<super::Pointed>,
    // The field atop the menu's More, made once with the window.
    pub(super) find: Option<Entity<InputState>>,
    // True only while the release below is played, so a real one is never taken for it.
    reading: bool,
}

impl Under {
    // The text view's word that this link was right-clicked. It says so for every release of the right button.
    pub fn found(&mut self, url: String) {
        if self.reading && !url.starts_with("waffle://") {
            self.link = Some(url);
        }
    }

    pub(super) fn link(&self) -> Option<&String> {
        self.link.as_ref()
    }
}

impl Waffle {
    // Asked of the window once this event is over, still before the menu is drawn. The text view tells its link
    // handler which link was hit only as a button comes up, so the release is played at the point now: the
    // menu's backdrop covers the text by the time the real one arrives.
    pub(super) fn read_under_menu(&mut self, channel_id: String, at: Point<Pixels>, cx: &mut Context<Self>) {
        let on = self.menu_under.pointed.take();
        let link = on.as_ref().and_then(|p| if let super::Pointed::Link(url) = p { Some(url.clone()) } else { None });
        let is_on = on.is_some();
        self.menu_under = Under { on, link, find: self.menu_under.find.take(), ..Default::default() };
        let (Some(window), this) = (cx.active_window(), cx.weak_entity()) else { return };
        cx.defer(move |cx| {
            window
                .update(cx, |_, window, cx| {
                    let text = TextSelection::selected_text(window, cx).trim().to_owned();
                    if !text.is_empty() {
                        this.update(cx, |this, cx| {
                            this.menu_under.text = text;
                            this.load_filter_rules(&channel_id, cx);
                        })
                        .ok();
                        return;
                    }
                    // A menu opened by key has no pointer on it, and playing a release would move the pointer there.
                    if is_on || window.mouse_position() != at {
                        return;
                    }
                    let release = MouseUpEvent { button: MouseButton::Right, position: at.map(|v| v * window.zoom()), modifiers: window.modifiers(), click_count: 1 };
                    this.update(cx, |this, _| this.menu_under.reading = true).ok();
                    window.dispatch_event(PlatformInput::MouseUp(release), cx);
                    this.update(cx, |this, _| this.menu_under.reading = false).ok();
                })
                .ok();
        });
    }

    pub(super) fn selection_entries(&self) -> Vec<Entry> {
        text_entries(self.menu_under.text.clone())
    }
}

fn text_entries(text: String) -> Vec<Entry> {
    if text.is_empty() {
        return Vec::new();
    }
    let search = google(&text);
    vec![
        item("Copy", move |this, _, cx| this.copy_text(text.clone(), cx)).icon(Glyph::Copy).shortcut("secondary+c").entry(),
        item("Search with Google", move |_, _, cx| crate::link_preview::open_web(&search, cx)).icon(Glyph::Search).entry(),
        Entry::Separator,
    ]
}

/// A right-click on text outside a message (a bio, a file's preview): the menu for what's selected in it, if anything is.
pub(crate) fn open_selection_menu(event: &MouseDownEvent, window: &mut Window, cx: &mut App) {
    let text = TextSelection::selected_text(window, cx).trim().to_owned();
    let Some(app) = cx.try_global::<crate::link_preview::Opener>().and_then(|opener| opener.0.upgrade()).filter(|_| !text.is_empty()) else { return };
    cx.stop_propagation();
    app.update(cx, |this, cx| this.open_menu(event.position, text_entries(text), cx));
}

fn google(text: &str) -> String {
    reqwest::Url::parse_with_params("https://www.google.com/search", [("q", text)]).map(String::from).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_link_counts_only_while_it_is_read() {
        let mut under = super::Under::default();
        under.found("https://a.example".into());
        assert_eq!(under.link(), None, "a real release changes nothing");
        under.reading = true;
        under.found("waffle://user/1".into());
        assert_eq!(under.link(), None, "a mention is no link to copy");
        under.found("https://a.example".into());
        assert_eq!(under.link().map(String::as_str), Some("https://a.example"));
    }

    #[test]
    fn only_selected_text_has_a_menu() {
        assert!(super::text_entries(String::new()).is_empty());
        assert_eq!(super::text_entries("waffle".into()).len(), 3);
    }

    #[test]
    fn a_search_escapes_the_selection() {
        assert_eq!(super::google("a & b?"), "https://www.google.com/search?q=a+%26+b%3F");
    }
}
