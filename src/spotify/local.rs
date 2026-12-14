// Waffle's own playback as it stands, ahead of Spotify's cluster: a press on Waffle and its player's events change it
// at once, so the player shows a change when it happens rather than a report's round trip later.
use std::sync::Arc;

use librespot_connect::Playback;
use librespot_playback::player::PlayerEvent;
use tokio::sync::watch;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Local {
    // Whether Spirc has handed the player a track, which it does only as the active device.
    pub active: bool,
    pub track: Option<String>,
    // What was asked for, and whether sound has started: the clock runs only while it plays.
    pub playing: bool,
    pub sounding: bool,
    pub position_ms: i64,
    // Unix ms when `position_ms` held.
    pub at: i64,
    // The load the player's events must name; events of the one before are stale.
    request: u64,
}

impl Local {
    pub fn position(&self, now: i64) -> i64 {
        self.position_ms + if self.playing && self.sounding { (now - self.at).max(0) } else { 0 }
    }

    // A press: what it plays and where, from now. Sound follows once the player says so.
    pub fn press(&mut self, playing: bool, position_ms: Option<i64>, now: i64) {
        self.position_ms = position_ms.unwrap_or_else(|| self.position(now));
        self.at = now;
        self.sounding &= playing && position_ms.is_none();
        self.playing = playing;
    }

    fn sound(&mut self, sounding: bool, position_ms: u32, now: i64) {
        self.press(sounding, Some(position_ms.into()), now);
        self.sounding = sounding;
    }

    pub fn start(&mut self, track: String, now: i64) {
        self.track = Some(track);
        self.press(true, Some(0), now);
    }

    fn heard(&mut self, event: PlayerEvent, now: i64) {
        match event {
            PlayerEvent::PlayRequestIdChanged { play_request_id } => self.request = play_request_id,
            PlayerEvent::Loading { play_request_id, track_id, position_ms } if play_request_id == self.request => {
                self.active = true;
                self.track = track_id.to_uri().ok();
                self.press(self.playing, Some(position_ms.into()), now);
            }
            PlayerEvent::Playing { play_request_id, position_ms, .. } if play_request_id == self.request => self.sound(true, position_ms, now),
            PlayerEvent::Paused { play_request_id, position_ms, .. } if play_request_id == self.request => self.sound(false, position_ms, now),
            PlayerEvent::Seeked { play_request_id, position_ms, .. } if play_request_id == self.request => self.press(self.playing, Some(position_ms.into()), now),
            PlayerEvent::Unavailable { play_request_id, .. } if play_request_id == self.request => self.press(false, None, now),
            PlayerEvent::Stopped { .. } => *self = Local { request: self.request, ..Local::default() },
            _ => {}
        }
    }
}

pub type Shared = Arc<watch::Sender<Local>>;

// Follows the player Spirc drives; ends when the player drops its event channel, with the session.
pub fn watch(player: &Arc<dyn Playback>) -> Shared {
    let mut events = player.get_player_event_channel();
    let local = Arc::new(watch::Sender::new(Local::default()));
    let heard = local.clone();
    tokio::spawn(async move {
        while let Some(event) = events.recv().await {
            let now = chrono::Utc::now().timestamp_millis();
            heard.send_if_modified(|local| {
                let was = local.clone();
                local.heard(event, now);
                *local != was
            });
        }
    });
    local
}

#[cfg(test)]
mod tests {
    use librespot_core::SpotifyUri;

    use super::*;

    fn track(id: &str) -> SpotifyUri {
        SpotifyUri::from_uri(&format!("spotify:track:{id}")).expect("a track uri")
    }

    #[test]
    fn a_stale_load_says_nothing_and_a_stop_ends_it() {
        let mut local = Local::default();
        local.heard(PlayerEvent::PlayRequestIdChanged { play_request_id: 1 }, 0);
        local.heard(PlayerEvent::Loading { play_request_id: 1, track_id: track("4uLU6hMCjMI75M1A2tKUQC"), position_ms: 0 }, 0);
        local.heard(PlayerEvent::Playing { play_request_id: 1, track_id: track("4uLU6hMCjMI75M1A2tKUQC"), position_ms: 0 }, 0);
        local.heard(PlayerEvent::PlayRequestIdChanged { play_request_id: 2 }, 1000);
        // The track before pauses as the next one loads; that mustn't show as a pause.
        local.heard(PlayerEvent::Paused { play_request_id: 1, track_id: track("4uLU6hMCjMI75M1A2tKUQC"), position_ms: 1000 }, 1000);
        assert!(local.playing && local.active);
        assert_eq!(local.position(1500), 1500);
        local.heard(PlayerEvent::Stopped { play_request_id: 2, track_id: track("4uLU6hMCjMI75M1A2tKUQC") }, 2000);
        assert!(!local.active && !local.playing);
    }
}
