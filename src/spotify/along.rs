// What a friend's Spotify card lets you do: open the song, artist or album, play it in your own Spotify, and listen
// along, which keeps your player on whatever they play.
use std::{sync::LazyLock, time::Duration};

use gpui_kit::{Context, Task};
use serde_json::{Value, json};

use crate::{
    Waffle,
    discord::{Method, RichPresence},
    profile::activity_text::is_spotify,
};

// How often their track is compared with yours.
const FOLLOW_EVERY: Duration = Duration::from_secs(3);
const NOT_PREMIUM: &str = "Sorry pal, looks like you aren't a Spotify Premium member! Premium members are able to listen along with other Spotify listeners.";

pub(crate) struct Along {
    user_id: String,
    _follow: Task<()>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Part {
    Album,
    Artist(usize),
}

// Spotify's own app, where it can be told apart from none: a `spotify:` link without it opens nothing.
static HAS_APP: LazyLock<bool> = LazyLock::new(has_app);

#[cfg(target_os = "windows")]
fn has_app() -> bool {
    use windows::{
        Win32::UI::Shell::{ASSOCF_IS_PROTOCOL, ASSOCSTR_FRIENDLYAPPNAME, AssocQueryStringW},
        core::{PCWSTR, w},
    };
    let mut length = 0;
    // SAFETY: with no buffer it only answers how long the name of the app that opens these links is.
    unsafe { AssocQueryStringW(ASSOCF_IS_PROTOCOL, ASSOCSTR_FRIENDLYAPPNAME, w!("spotify"), PCWSTR::null(), None, &mut length) }.is_ok() && length > 1
}

#[cfg(not(target_os = "windows"))]
fn has_app() -> bool {
    let home = std::env::var_os("HOME").map(|home| std::path::Path::new(&home).join("Applications/Spotify.app"));
    cfg!(target_os = "macos") && [Some("/Applications/Spotify.app".into()), home].into_iter().flatten().any(|p: std::path::PathBuf| p.exists())
}

fn link(kind: &str, id: &str, app: bool) -> String {
    if app { format!("spotify:{kind}:{id}") } else { format!("https://open.spotify.com/{kind}/{id}") }
}

// Where a song is now, so joining lands on the same bar; the start for one that hasn't begun.
fn position(started: Option<i64>, now: i64) -> i64 {
    started.map_or(0, |s| (now - s).max(0))
}

impl Waffle {
    // A song in Spotify's app, or its page without the app.
    pub(crate) fn open_song(&self, track: &str, cx: &mut Context<Self>) {
        cx.open_url(&link("track", track, *HAS_APP));
    }

    // Whether no Spotify account is linked, as far as the last look says.
    pub(crate) fn spotify_unlinked(&self) -> bool {
        self.spotify.unlinked.load(std::sync::atomic::Ordering::Relaxed)
    }

    // Why you can't listen along, shown on the button that would: no Spotify linked, or not a Premium one.
    pub(crate) fn listen_along_blocked(&self) -> Option<&'static str> {
        match () {
            _ if self.spotify_unlinked() => Some("Connect your Spotify account with Discord."),
            _ if self.spotify.free.load(std::sync::atomic::Ordering::Relaxed) => Some(NOT_PREMIUM),
            _ => None,
        }
    }

    // Presence names an album and artists but not their ids; Discord gives those one by one.
    pub(crate) fn open_song_part(&mut self, user_id: &str, rich: &RichPresence, part: Part, cx: &mut Context<Self>) {
        let (Some(client), Some(session)) = (self.client.clone(), rich.session_id.clone()) else { return };
        let path = format!("/users/{user_id}/sessions/{session}/activities/{}/metadata", rich.app_id.as_deref().unwrap_or("0"));
        cx.spawn(async move |this, cx| {
            let body = client.call(Method::GET, path, None).await;
            this.update(cx, |this, cx| match body.map(|b| part_link(&b, part)) {
                Ok(Some(url)) => cx.open_url(&url),
                Ok(None) => this.show_failure("Spotify didn't share this link", cx),
                Err(error) => this.show_failure(error, cx),
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): ends itself once its request resolves, and holds only a weak handle
    }

    pub(crate) fn listening_along(&self, user_id: &str) -> bool {
        self.spotify.along.as_ref().is_some_and(|a| a.user_id == user_id)
    }

    pub(crate) fn toggle_listen_along(&mut self, user_id: String, cx: &mut Context<Self>) {
        if self.listening_along(&user_id) {
            self.spotify.along = None;
            return self.redraw_overlays(cx);
        }
        let Some(client) = self.client.clone() else { return };
        let friend = user_id.clone();
        let follow = cx.spawn(async move |this, cx| {
            let mut on: Option<String> = None;
            let ended = loop {
                let song = this.update(cx, |this, cx| this.presences.read(cx).get(&friend).and_then(|p| p.activities.iter().find(|a| is_spotify(a))).and_then(|a| Some((a.sync_id.clone()?, a.started))));
                let Ok(song) = song else { return };
                let Some((track, started)) = song else { break None };
                if on.as_ref() != Some(&track) {
                    let token = match client.spotify_token().await {
                        Ok(Some(token)) => token,
                        Ok(None) => break Some("Connect Spotify to Discord first".to_owned()),
                        Err(error) => break Some(error),
                    };
                    if on.is_none() {
                        match client.spotify(Method::GET, "/me", &token).await {
                            Ok(me) if me["product"] == "premium" => {}
                            Ok(_) => break Some(NOT_PREMIUM.to_owned()),
                            Err(error) => break Some(error),
                        }
                    }
                    let body = json!({ "uris": [link("track", &track, true)], "position_ms": position(started, chrono::Utc::now().timestamp_millis()) });
                    if let Err(error) = client.spotify_play(body, &token).await {
                        break Some(format!("Spotify couldn't play it: {error}. Open Spotify and try again."));
                    }
                    on = Some(track);
                }
                cx.background_executor().timer(FOLLOW_EVERY).await;
            };
            this.update(cx, |this, cx| {
                this.spotify.along = None;
                if let Some(error) = ended {
                    this.show_failure(error, cx);
                }
                this.redraw_overlays(cx);
            })
            .ok();
        });
        self.spotify.along = Some(Along { user_id, _follow: follow });
        self.redraw_overlays(cx);
    }
}

fn part_link(body: &Value, part: Part) -> Option<String> {
    let (kind, id) = match part {
        Part::Album => (if body["type"] == "episode" { "show" } else { "album" }, &body["album_id"]),
        Part::Artist(at) => ("artist", &body["artist_ids"][at]),
    };
    Some(link(kind, id.as_str().filter(|id| !id.is_empty())?, *HAS_APP))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_and_positions() {
        assert_eq!(link("track", "7", true), "spotify:track:7");
        assert_eq!(link("album", "7", false), "https://open.spotify.com/album/7");
        assert_eq!((position(Some(1_000), 4_500), position(Some(9_000), 4_500), position(None, 1)), (3_500, 0, 0));
        let body = json!({ "album_id": "a", "artist_ids": ["x", "y"], "type": "track" });
        assert!(part_link(&body, Part::Artist(1)).is_some_and(|l| l.ends_with('y')));
        assert_eq!(part_link(&body, Part::Artist(2)), None);
    }
}
