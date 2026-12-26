// What toasts over the game besides messages: a stream starting in your channel, a friend starting your game, and
// the overlay's own welcome. Each has its switch in Settings.
use gpui_kit::{App, Context};

use super::{GameOverlay, OverlayPrefs, Toast};
use crate::{
    Waffle,
    discord::{ActivityKind, Presence, Relation, RichPresence},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Notice {
    WatchStream,
    NowPlaying,
    OtherGames,
    GoLive,
    GameActivity,
    Welcome,
}

impl Notice {
    pub fn of(self, prefs: &mut OverlayPrefs) -> &mut bool {
        match self {
            Notice::WatchStream => &mut prefs.stream_toasts,
            Notice::NowPlaying => &mut prefs.playing_toasts,
            Notice::OtherGames => &mut prefs.other_games_toasts,
            Notice::GoLive => &mut prefs.go_live_toasts,
            Notice::GameActivity => &mut prefs.activity_toasts,
            Notice::Welcome => &mut prefs.welcome,
        }
    }
}

fn plays(list: &[RichPresence], app: &str) -> bool {
    list.iter().any(|a| a.kind == ActivityKind::Playing && a.app_id.as_deref() == Some(app))
}

// The game both of you now play, when they weren't in it a moment ago.
fn joined_mine(mine: &str, before: &[RichPresence], now: &[RichPresence]) -> bool {
    !plays(before, mine) && plays(now, mine)
}

// "Wren, Moss and 3 more are playing this too", who's in it now first, then who was lately.
fn also_play(now: &[String], lately: &[String]) -> Option<String> {
    let (names, one, many) = match now.is_empty() {
        false => (now, "is playing this too", "are playing this too"),
        true => (lately, "played this recently", "played this recently"),
    };
    Some(match names {
        [] => return None,
        [a] => format!("{a} {one}"),
        [a, b] => format!("{a} and {b} {many}"),
        [a, b, rest @ ..] => format!("{a}, {b} and {} more {many}", rest.len()),
    })
}

impl Waffle {
    fn overlay_notice(&self, notice: Notice, cx: &mut App, toast: impl FnOnce(&App) -> Toast) {
        let mut prefs = self.prefs.game_overlay.clone();
        if !*notice.of(&mut prefs) || crate::streamer_mode::hides(crate::streamer_mode::Hide::Notifications) {
            return;
        }
        let Some(handle) = self.games.overlay else { return };
        let toast = toast(cx);
        cx.defer(move |cx| _ = handle.update(cx, |view, _, cx| view.push(toast, cx)));
    }

    pub(crate) fn overlay_stream_started(&self, streamer: &str, cx: &mut App) {
        self.overlay_notice(Notice::WatchStream, cx, |cx| Toast::Stream { id: streamer.to_owned(), name: self.user_name(streamer, cx).into() });
    }

    // Call before the new presence is stored: it's the change that's told.
    pub(crate) fn overlay_presence(&self, user_id: &str, now: &Presence, cx: &mut App) {
        let Some(game) = self.games.mine.as_ref().filter(|_| self.games.overlay.is_some()) else { return };
        let store = self.presences.read(cx);
        let before = store.get(user_id).map_or(&[][..], |p| &p.activities);
        if !self.relationships.iter().any(|r| r.kind == Relation::Friend && r.user.id == user_id) {
            return;
        }
        if joined_mine(&game.app_id, before, &now.activities) {
            return self.playing_toast(Notice::NowPlaying, user_id, &game.name, cx);
        }
        let known = |app: &str| self.prefs.games_seen.iter().any(|seen| seen.id == app);
        let other = now.activities.iter().find(|a| a.kind == ActivityKind::Playing && a.app_id.as_deref().is_some_and(|app| known(app) && joined_mine(app, before, &now.activities)));
        let together = self.call.as_ref().and_then(|c| self.guilds.iter().flat_map(|g| &g.voice_states).find(|v| v.user_id == user_id).map(|v| v.channel_id.as_deref() == Some(c.channel.id.as_str())));
        if let Some(other) = other.filter(|_| self.prefs.game_overlay.playing_toasts && together != Some(true)) {
            self.playing_toast(Notice::OtherGames, user_id, &other.name, cx);
        }
    }

    // What the overlay says as it opens over a game, besides that it's on.
    pub(super) fn overlay_opened(&self, cx: &mut App) {
        let Some(game) = &self.games.mine else { return };
        if let Some(line) = self.stream_nudge(&game.name) {
            self.overlay_notice(Notice::GoLive, cx, |_| Toast::GoLive(line.into()));
        }
        let friends = || self.relationships.iter().filter(|r| r.kind == Relation::Friend).map(|r| r.user.id.as_str());
        let presences = self.presences.read(cx);
        let now: Vec<String> = friends().filter(|id| presences.get(id).is_some_and(|p| plays(&p.activities, &game.app_id))).map(|id| self.user_name(id, cx)).collect();
        let entries = &self.activity_feed.entries;
        let lately: Vec<String> = friends().filter(|id| entries.iter().any(|e| e.author_id == *id && e.app_id.as_deref() == Some(game.app_id.as_str()))).map(|id| self.user_name(id, cx)).collect();
        if let Some(line) = also_play(&now, &lately) {
            self.overlay_notice(Notice::GameActivity, cx, |_| Toast::AlsoPlay(line.into()));
        }
    }

    fn stream_nudge(&self, game: &str) -> Option<String> {
        let Some(call) = &self.call else { return Some(format!("Stream {game} to your friends!")) };
        if call.sharing.is_some() || (call.guild_id.is_some() && !self.can_in(&call.channel.id, crate::discord::perm::STREAM)) {
            return None;
        }
        let server = call.guild_id.as_ref().and_then(|id| self.guilds.iter().find(|g| &g.id == id));
        Some(server.map_or_else(|| format!("Stream {game} to your friends!"), |g| format!("Want to stream {game} to your friends in {}?", g.name)))
    }

    fn playing_toast(&self, notice: Notice, user_id: &str, game: &str, cx: &mut App) {
        self.overlay_notice(notice, cx, |cx| Toast::Playing { id: user_id.to_owned(), name: self.user_name(user_id, cx).into(), game: game.to_owned().into() });
    }

    #[cfg(debug_assertions)]
    pub(crate) fn demo_playing_toast(&self, user_id: &str, cx: &mut App) {
        self.playing_toast(Notice::NowPlaying, user_id, "Hades II", cx);
    }
}

impl GameOverlay {
    pub(super) fn watch_from_toast(&mut self, streamer: String, cx: &mut Context<Self>) {
        self.toasts.retain(|(toast, _)| !matches!(toast, Toast::Stream { id, .. } if *id == streamer));
        (self.show_video, self.video) = (true, Some(format!("stream:{streamer}")));
        self.with_waffle(cx, |waffle, cx| waffle.watch_stream(streamer, cx));
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn playing(app: &str) -> RichPresence {
        RichPresence { kind: ActivityKind::Playing, app_id: Some(app.into()), ..Default::default() }
    }

    #[test]
    fn only_a_friend_starting_your_game_is_told() {
        assert!(joined_mine("hades", &[], &[playing("hades")]));
        assert!(joined_mine("hades", &[playing("portal")], &[playing("portal"), playing("hades")]));
        assert!(!joined_mine("hades", &[playing("hades")], &[playing("hades")]), "they were already in it");
        assert!(!joined_mine("hades", &[], &[playing("portal")]));
    }

    #[test]
    fn who_else_plays_is_named_two_at_most() {
        let names = |n: usize| ["Wren", "Moss", "Toma", "Nita"][..n].iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        assert_eq!(also_play(&[], &[]), None);
        assert_eq!(also_play(&names(1), &names(4)).as_deref(), Some("Wren is playing this too"));
        assert_eq!(also_play(&[], &names(2)).as_deref(), Some("Wren and Moss played this recently"));
        assert_eq!(also_play(&names(4), &[]).as_deref(), Some("Wren, Moss and 2 more are playing this too"));
    }

    #[test]
    fn older_prefs_have_every_notice_on() {
        let mut prefs: OverlayPrefs = serde_json::from_str("{}").unwrap();
        assert!([Notice::WatchStream, Notice::NowPlaying, Notice::OtherGames, Notice::GoLive, Notice::GameActivity, Notice::Welcome].into_iter().all(|n| *n.of(&mut prefs)));
    }
}
