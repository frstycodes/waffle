// Waffle patch: Spirc drives any player through this trait instead of librespot's own `Player`, so an app can
// play through the platform's DRM where librespot's audio keys are refused. Upstream has no such seam; drop
// this patch if librespot gains one.
use crate::{
    core::SpotifyUri,
    playback::player::{Player, PlayerEventChannel},
};

/// What Spirc asks of a player. Events go out through `get_player_event_channel`, as `Player` sends them.
#[allow(missing_docs)]
pub trait Playback: Send + Sync {
    fn load(&self, track_id: SpotifyUri, start_playing: bool, position_ms: u32);
    fn preload(&self, _track_id: SpotifyUri) {}
    fn play(&self);
    fn pause(&self);
    fn stop(&self);
    fn seek(&self, position_ms: u32);
    fn get_player_event_channel(&self) -> PlayerEventChannel;
    fn emit_volume_changed_event(&self, _volume: u16) {}
    fn emit_filter_explicit_content_changed_event(&self, _filter: bool) {}
    fn emit_session_connected_event(&self, _connection_id: String, _user_name: String) {}
    fn emit_session_disconnected_event(&self, _connection_id: String, _user_name: String) {}
    fn emit_session_client_changed_event(&self, _client_id: String, _client_name: String, _client_brand_name: String, _client_model_name: String) {}
    fn emit_shuffle_changed_event(&self, _shuffle: bool) {}
    fn emit_repeat_changed_event(&self, _context: bool, _track: bool) {}
    fn emit_auto_play_changed_event(&self, _auto_play: bool) {}
    /// Waffle patch: the cluster Spotify answers each state report with, so the app sees its own device's changes
    /// without waiting for a push.
    fn connect_state_changed(&self, _cluster: &crate::protocol::connect::Cluster) {}
}

impl Playback for Player {
    fn load(&self, track_id: SpotifyUri, start_playing: bool, position_ms: u32) {
        Player::load(self, track_id, start_playing, position_ms)
    }
    fn preload(&self, track_id: SpotifyUri) {
        Player::preload(self, track_id)
    }
    fn play(&self) {
        Player::play(self)
    }
    fn pause(&self) {
        Player::pause(self)
    }
    fn stop(&self) {
        Player::stop(self)
    }
    fn seek(&self, position_ms: u32) {
        Player::seek(self, position_ms)
    }
    fn get_player_event_channel(&self) -> PlayerEventChannel {
        Player::get_player_event_channel(self)
    }
    fn emit_volume_changed_event(&self, volume: u16) {
        Player::emit_volume_changed_event(self, volume)
    }
    fn emit_filter_explicit_content_changed_event(&self, filter: bool) {
        Player::emit_filter_explicit_content_changed_event(self, filter)
    }
    fn emit_session_connected_event(&self, connection_id: String, user_name: String) {
        Player::emit_session_connected_event(self, connection_id, user_name)
    }
    fn emit_session_disconnected_event(&self, connection_id: String, user_name: String) {
        Player::emit_session_disconnected_event(self, connection_id, user_name)
    }
    fn emit_session_client_changed_event(&self, client_id: String, client_name: String, client_brand_name: String, client_model_name: String) {
        Player::emit_session_client_changed_event(self, client_id, client_name, client_brand_name, client_model_name)
    }
    fn emit_shuffle_changed_event(&self, shuffle: bool) {
        Player::emit_shuffle_changed_event(self, shuffle)
    }
    fn emit_repeat_changed_event(&self, context: bool, track: bool) {
        Player::emit_repeat_changed_event(self, context, track)
    }
    fn emit_auto_play_changed_event(&self, auto_play: bool) {
        Player::emit_auto_play_changed_event(self, auto_play)
    }
}
