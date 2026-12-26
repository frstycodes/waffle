// The codes two people read to each other to know nobody sits between them: the call's, a watched stream's, and
// one person's. They come from the end-to-end encryption group (MLS) of the connection they belong to.
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use davey::DaveSession;

use super::{Shared, VoiceSession, transport::Target};

// Each live connection's encryption session: the voice channel's under an empty key, a watched Go Live's under
// its streamer's id.
// lint-allow(unbounded-growth): one per connection of the call, a few at most; a reconnect replaces its own
pub(super) type Sessions = Mutex<HashMap<String, Arc<Mutex<DaveSession>>>>;

impl Shared {
    pub(super) fn remember_codes(&self, target: &Target, session: Arc<Mutex<DaveSession>>) {
        if let Ok(mut sessions) = self.dave_sessions.lock() {
            sessions.insert(target.streamer.clone(), session);
        }
    }

    fn dave_session(&self, streamer: &str) -> Option<Arc<Mutex<DaveSession>>> {
        self.dave_sessions.lock().ok()?.get(streamer).cloned()
    }
}

impl VoiceSession {
    // Discord's Voice Privacy Code (30 digits), or a watched stream's; None while it isn't end-to-end encrypted.
    pub fn privacy_code(&self, streamer: Option<&str>) -> Option<String> {
        let session = self.shared.dave_session(streamer.unwrap_or_default())?;
        let code = session.lock().ok()?.voice_privacy_code().map(str::to_owned);
        code.filter(|code| !code.is_empty())
    }

    // Your key and theirs in the call's encryption, which the code below is made from: cheap to read, where the code
    // is slow on purpose.
    pub fn person_keys(&self, user_id: &str) -> Option<[Vec<u8>; 2]> {
        self.keys_in("", user_id.parse().ok()?)
    }

    // Someone whose key in a stream you both watch isn't the one they have in the call: two people under one name.
    pub fn keys_disagree(&self, user_id: &str) -> bool {
        let Ok(id) = user_id.parse() else { return false };
        let Some([_, here]) = self.keys_in("", id) else { return false };
        let streams: Vec<String> = self.shared.dave_sessions.lock().map(|s| s.keys().filter(|k| !k.is_empty()).cloned().collect()).unwrap_or_default();
        streams.iter().filter_map(|s| self.keys_in(s, id)).any(|[_, there]| there != here)
    }

    fn keys_in(&self, streamer: &str, user_id: u64) -> Option<[Vec<u8>; 2]> {
        self.shared.dave_session(streamer)?.lock().ok()?.get_key_fingerprint_pair(0, user_id).ok()
    }

    // The 45 digits you and one person in the call both see.
    pub fn verification_code(&self, user_id: &str) -> Option<String> {
        let session = self.shared.dave_session("")?;
        session.lock().ok()?.get_verification_code(user_id.parse().ok()?).ok()
    }
}
