// The quick switcher (⌘K): finds people, channels, servers and settings as you type, `@ # ! * $` in front narrow it,
// and with nothing typed it offers where you've been, your drafts and what's unread.
use std::{cell::Cell, rc::Rc};

use gpui_kit::{Bounds, Context, Entity, KeyDownEvent, Pixels, Point, ScrollStrategy, SharedString, UniformListScrollHandle, Window, component::input::InputEvent};

use crate::{
    SearchState, Waffle,
    discord::{Channel, ChannelKind, User},
    settings::Page,
    user_menu::Surface,
};

mod find;
mod games;
mod places;
mod view;

pub(crate) use places::Places;

// What a row opens.
#[derive(Clone, Debug)]
pub(crate) enum Target {
    User(Box<User>),
    // Its server, or None for a group DM.
    Channel(Option<String>, Box<Channel>),
    Server(String),
    Friends,
    Settings(Page),
    // A game's profile, by its application's id.
    Game(String),
    // A pasted link to somewhere in Discord that isn't one of your own places.
    Link(String),
}

#[derive(Clone, Debug)]
pub(crate) struct Row {
    pub target: Target,
    pub label: SharedString,
    // A server's icon.
    pub icon: Option<String>,
    // Muted after the name: a channel's category or a thread's channel, a person's username.
    pub detail: Option<SharedString>,
    // At the end: the server it's in.
    pub place: Option<SharedString>,
    pub unread: bool,
    pub mentions: u32,
}

#[derive(Clone, Debug)]
// A short list, dropped with its menu.
#[allow(clippy::large_enum_variant)]
pub(crate) enum Line {
    Head(SharedString),
    Row(Row),
}

// What picking a row does: goes there, or adds it to Favorites under a category (0: none).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) enum Purpose {
    #[default]
    Go,
    Favorite(u64),
}

// The open switcher: its lines, worked out when it opens and as you type, and the one the keyboard is on.
pub(crate) struct Switcher {
    lines: Vec<Line>,
    picked: usize,
    purpose: Purpose,
    scroll: UniformListScrollHandle,
    // The highlighted row where it was last drawn, for its menu to open on.
    at: Rc<Cell<Bounds<Pixels>>>,
    games: games::Search,
}

impl Switcher {
    fn new(lines: Vec<Line>, purpose: Purpose, games: games::Search) -> Self {
        let picked = lines.iter().position(|l| matches!(l, Line::Row(_))).unwrap_or(0);
        Self { lines, picked, purpose, scroll: UniformListScrollHandle::new(), at: Rc::default(), games }
    }

    fn row(&self) -> Option<&Row> {
        match self.lines.get(self.picked)? {
            Line::Row(row) => Some(row),
            Line::Head(_) => None,
        }
    }

    // The next row up or down, past the headings and round the ends.
    fn step(&mut self, down: bool) {
        let count = self.lines.len();
        let step = if down { 1 } else { count.saturating_sub(1) };
        let next = (1..=count).map(|n| (self.picked + n * step) % count).find(|&i| matches!(self.lines[i], Line::Row(_)));
        let Some(next) = next else { return };
        self.picked = next;
        // The first row brings its heading into view with it.
        let shown = if next == 1 { 0 } else { next };
        self.scroll.scroll_to_item(shown, ScrollStrategy::Nearest);
    }
}

// What narrows a search from in front of it.
const MARKS: [char; 5] = ['@', '#', '!', '*', '$'];

impl Waffle {
    pub(crate) fn on_switcher_input(&mut self, _: &Entity<SearchState>, event: &InputEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            InputEvent::PressEnter { shift, .. } => self.accept_switcher(*shift, window, cx),
            InputEvent::Change => self.refresh_switcher(cx),
            _ => {}
        }
    }

    // Its shortcut again closes it.
    pub(crate) fn open_switcher(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.switcher.take().is_some() {
            return self.close_switcher(window, cx);
        }
        self.show_switcher(Purpose::Go, "Where would you like to go?", window, cx);
    }

    /// Picks a channel, thread or conversation to add to Favorites, under the category `parent` (0: none).
    pub(crate) fn open_favorite_picker(&mut self, parent: u64, window: &mut Window, cx: &mut Context<Self>) {
        self.show_switcher(Purpose::Favorite(parent), "Add to Favorites", window, cx);
    }

    fn show_switcher(&mut self, purpose: Purpose, placeholder: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        self.switcher_input.update(cx, |state, cx| {
            state.set_placeholder(placeholder, window, cx);
            state.set_value("", window, cx);
            state.focus(window, cx);
        });
        self.switcher = Some(Switcher::new(self.switcher_lines(purpose, cx), purpose, games::Search::default()));
        self.redraw_overlays(cx);
    }

    // The lines for what's typed now.
    pub(crate) fn refresh_switcher(&mut self, cx: &mut Context<Self>) {
        let lines = match self.switcher.as_ref().map(|s| s.purpose) {
            Some(purpose) => self.switcher_lines(purpose, cx),
            None => return,
        };
        let Some(old) = self.switcher.take() else { return };
        self.switcher = Some(Switcher::new(lines, old.purpose, old.games));
        self.search_switcher_games(cx);
        self.redraw_overlays(cx);
    }

    // The pointer moved onto a row: the keyboard goes on from there.
    fn point_switcher(&mut self, at: usize, cx: &mut Context<Self>) {
        if let Some(switcher) = self.switcher.as_mut().filter(|s| s.picked != at) {
            switcher.picked = at;
            self.redraw_overlays(cx);
        }
    }

    fn close_switcher(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.switcher = None;
        self.composer.update(cx, |state, cx| state.focus(window, cx));
        self.redraw_overlays(cx);
    }

    fn accept_switcher(&mut self, chat: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(target) = self.switcher.as_ref().and_then(|s| s.row()).map(|row| row.target.clone()) else { return };
        self.go_to(target, chat, window, cx);
    }

    // `chat` opens a voice channel's messages instead of joining it.
    fn go_to(&mut self, target: Target, chat: bool, window: &mut Window, cx: &mut Context<Self>) {
        let purpose = self.switcher.as_ref().map(|s| s.purpose).unwrap_or_default();
        self.close_switcher(window, cx);
        if let Purpose::Favorite(parent) = purpose {
            if let Target::Channel(_, channel) = target
                && let Ok(id) = channel.id.parse()
            {
                self.add_favorite(id, u64::from(channel.raw_type), parent, cx);
            }
            return;
        }
        if !self.prefs.switcher_learned {
            self.update_prefs(cx, |p| p.switcher_learned = true);
        }
        match target {
            Target::User(user) => self.message_user(user.id, window, cx),
            Target::Channel(guild, channel) if channel.kind == ChannelKind::Voice && !chat => self.join_voice_in(guild, *channel, cx),
            Target::Channel(guild, channel) => {
                self.guild_id = guild;
                self.open_channel(*channel, window, cx);
            }
            Target::Server(id) => self.open_guild(Some(id), window, cx),
            Target::Friends => self.open_home(cx),
            Target::Settings(page) => self.open_settings(page, window, cx),
            Target::Game(id) => {
                let name = self.game(&id).map(|g| g.name.clone()).unwrap_or_default();
                self.open_game_profile(id, name, cx);
            }
            Target::Link(url) => self.open_link(&url, window, cx),
        }
    }

    // The menu its row has everywhere else.
    fn open_switcher_menu(&mut self, target: Target, at: Point<Pixels>, cx: &mut Context<Self>) {
        match target {
            Target::User(user) => match self.dms.iter().find(|d| d.recipient.as_ref().is_some_and(|r| r.id == user.id)).cloned() {
                Some(dm) => self.open_dm_menu(dm, at, cx),
                None => self.open_user_menu(*user, None, Surface::Generic, at, cx),
            },
            Target::Channel(None, group) => self.open_dm_menu(*group, at, cx),
            Target::Channel(Some(guild), channel) if channel.kind == ChannelKind::Thread => self.open_thread_menu(*channel, guild, at, cx),
            Target::Channel(Some(guild), channel) => self.open_channel_menu(*channel, guild, at, cx),
            Target::Server(id) => self.open_server_menu(id, at, false, cx),
            Target::Friends | Target::Settings(_) | Target::Game(_) | Target::Link(_) => {}
        }
    }

    pub(crate) fn on_switcher_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(switcher) = &mut self.switcher else { return };
        let control = event.keystroke.modifiers.control;
        match event.keystroke.key.as_str() {
            "down" => switcher.step(true),
            "up" => switcher.step(false),
            "n" if control => switcher.step(true),
            "p" if control => switcher.step(false),
            "tab" => switcher.step(!event.keystroke.modifiers.shift),
            "escape" => {
                self.close_switcher(window, cx);
                return cx.stop_propagation();
            }
            "enter" if event.keystroke.modifiers.alt => {
                let at = switcher.at.get().center();
                if let Some(target) = switcher.row().map(|row| row.target.clone()) {
                    self.open_switcher_menu(target, at, cx);
                }
                return cx.stop_propagation();
            }
            "enter" => {
                self.accept_switcher(event.keystroke.modifiers.shift, window, cx);
                return cx.stop_propagation();
            }
            _ => return,
        }
        cx.stop_propagation();
        self.redraw_overlays(cx);
    }

    // A footer symbol: narrows what's typed to its kind.
    fn narrow_switcher(&mut self, prefix: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        self.switcher_input.update(cx, |state, cx| {
            let typed = state.value();
            let rest = typed.trim_start_matches(MARKS);
            state.set_value(format!("{prefix}{rest}"), window, cx);
            state.focus(window, cx);
        });
        self.refresh_switcher(cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrows_skip_headings_and_wrap() {
        let row = || Line::Row(Row { target: Target::Friends, label: "Friends".into(), icon: None, detail: None, place: None, unread: false, mentions: 0 });
        let mut switcher = Switcher::new(vec![Line::Head("Drafts".into()), row(), Line::Head("Mentions".into()), row()], Purpose::Go, Default::default());
        assert_eq!(switcher.picked, 1);
        switcher.step(true);
        assert_eq!(switcher.picked, 3);
        switcher.step(true);
        assert_eq!(switcher.picked, 1);
        switcher.step(false);
        assert_eq!(switcher.picked, 3);
        let mut empty = Switcher::new(Vec::new(), Purpose::Go, Default::default());
        empty.step(true);
        assert!(empty.row().is_none());
    }
}
