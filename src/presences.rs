// Everyone's presence (status, custom status, activities), by user id, in an entity of its own. A view that reads
// a presence records the read (gpui-fast tracks entity reads), so a presence update redraws the views that show
// presences instead of the whole app.
use std::collections::HashMap;

use gpui_kit::Context;

use crate::discord::Presence;

#[derive(Default)]
pub struct Presences {
    // lint-allow(unbounded-growth): one per user Discord has told us about this session, as when it lived on Waffle
    by_user: HashMap<String, Presence>,
}

impl Presences {
    pub fn get(&self, user_id: &str) -> Option<&Presence> {
        self.by_user.get(user_id)
    }

    pub fn all(&self) -> &HashMap<String, Presence> {
        &self.by_user
    }

    // An update that changes only fields we don't parse leaves the presence as it was: nothing to redraw.
    pub fn set(&mut self, user_id: String, presence: Presence, cx: &mut Context<Self>) {
        if self.by_user.get(&user_id) == Some(&presence) {
            return;
        }
        self.by_user.insert(user_id, presence);
        cx.notify();
    }

    // Many at once (READY, a member list page): one redraw for all of them.
    pub fn extend(&mut self, presences: impl IntoIterator<Item = (String, Presence)>, cx: &mut Context<Self>) {
        let mut changed = false;
        for (user_id, presence) in presences {
            if self.by_user.get(&user_id) != Some(&presence) {
                self.by_user.insert(user_id, presence);
                changed = true;
            }
        }
        if changed {
            cx.notify();
        }
    }

    pub fn reset(&mut self, presences: impl IntoIterator<Item = (String, Presence)>, cx: &mut Context<Self>) {
        self.by_user = presences.into_iter().collect();
        cx.notify();
    }

    // Demo scenes shape someone's presence in place.
    pub fn edit(&mut self, user_id: &str, cx: &mut Context<Self>) -> &mut Presence {
        cx.notify();
        self.by_user.entry(user_id.to_string()).or_default()
    }
}
