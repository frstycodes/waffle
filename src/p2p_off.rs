// Waffle P2P's place in the app when it isn't built in (the `p2p` feature, off by default): its messages read as the
// text and link they carry, and nothing is shared or fetched. The feature itself is src/p2p.rs.

pub mod app {
    use gpui_kit::{AnyElement, App, Context, WeakEntity};

    use crate::{Waffle, discord::Message};

    // Kept as found, so a build with P2P in it still has the settings.
    pub type P2pPrefs = serde_json::Map<String, serde_json::Value>;

    pub fn is_share_message(_: &Message) -> bool {
        false
    }

    pub fn summary(_: &Message) -> Option<String> {
        None
    }

    pub fn share_link(_: &Message) -> Option<String> {
        None
    }

    pub fn is_share_url(_: &str) -> bool {
        false
    }

    pub fn cards(_: &Message, _: WeakEntity<Waffle>, _: &mut App) -> Vec<AnyElement> {
        Vec::new()
    }

    impl Waffle {
        pub(crate) fn message_deleted(&mut self, channel_id: &str, id: &str, cx: &mut Context<Self>) {
            self.search_hit_deleted(id, cx);
            self.remove_message(channel_id, id);
        }
    }
}
