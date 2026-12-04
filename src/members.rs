// What each server's members are: their user (nickname, avatar), their roles, and the member list Discord keeps
// for the sidebar, in an entity of its own. Member list updates arrive many times a second in a busy server; a
// view that reads members records the read (gpui-fast tracks entity reads), so an update redraws the member
// list and whatever shows names, not the whole app.
use std::collections::HashMap;

use crate::discord::{ListItem, User};

#[derive(Default)]
pub struct Members {
    // By server, then user id.
    // lint-allow(unbounded-growth): one per member Discord has sent this session, as when it lived on Waffle
    pub by_guild: HashMap<String, HashMap<String, User>>,
    // lint-allow(unbounded-growth): one per member Discord has sent this session, as when it lived on Waffle
    pub roles: HashMap<String, HashMap<String, Vec<String>>>,
    // The sidebar's member list, by server: Discord's lazy list, rows and group headers.
    // lint-allow(unbounded-growth): one list per server opened this session
    pub lists: HashMap<String, Vec<ListItem>>,
    // Each group's member count, by server.
    // lint-allow(unbounded-growth): one per server opened this session
    pub groups: HashMap<String, HashMap<String, u32>>,
}

impl Members {
    // Changes the store and redraws what read it: the one way members are written.
    pub fn write<R>(store: &gpui_kit::Entity<Self>, cx: &mut gpui_kit::App, change: impl FnOnce(&mut Self) -> R) -> R {
        store.update(cx, |members, cx| {
            let result = change(members);
            cx.notify();
            result
        })
    }
}
