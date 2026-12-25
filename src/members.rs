// What each server's members are: their user (nickname, avatar), their roles, and the member list Discord keeps
// for the sidebar, in an entity of its own. Member list updates arrive many times a second in a busy server; a
// view that reads members records the read (gpui-fast tracks entity reads), so an update redraws the member
// list and whatever shows names, not the whole app.
use std::collections::HashMap;

use crate::discord::{ListItem, User};

// How long Discord marks someone as new to a server.
pub const NEWCOMER_FOR: chrono::TimeDelta = chrono::TimeDelta::days(7);

#[derive(Default)]
pub struct Members {
    // By server, then user id.
    // lint-allow(unbounded-growth): one per member Discord has sent this session, as when it lived on Waffle
    pub by_guild: HashMap<String, HashMap<String, User>>,
    // lint-allow(unbounded-growth): one per member Discord has sent this session, as when it lived on Waffle
    pub roles: HashMap<String, HashMap<String, Vec<String>>>,
    // When each timed-out member's timeout ends, by server.
    // lint-allow(unbounded-growth): only members in a timeout, a few per server
    pub timeouts: HashMap<String, HashMap<String, chrono::DateTime<chrono::Utc>>>,
    // When members who joined in the last week did, by server; who came back after leaving isn't new.
    // lint-allow(unbounded-growth): only a week's newcomers among the members Discord has sent
    pub newcomers: HashMap<String, HashMap<String, chrono::DateTime<chrono::Utc>>>,
    // Discord's member flags, by server, for the members whose own record has come.
    // lint-allow(unbounded-growth): one number per member asked for by name this session
    pub flags: HashMap<String, HashMap<String, u64>>,
    // The sidebar's member list, by server: Discord's lazy list, rows and group headers.
    // lint-allow(unbounded-growth): one list per server opened this session
    pub lists: HashMap<String, Vec<ListItem>>,
    // Each group's member count, by server.
    // lint-allow(unbounded-growth): one per server opened this session
    pub groups: HashMap<String, HashMap<String, u32>>,
    // Names of people mentioned who are in nothing else we hold; None while asked for, and for good if nobody answers.
    // lint-allow(unbounded-growth): one per unknown person mentioned in what you read, a few dozen at most
    pub strangers: HashMap<String, Option<String>>,
    pub by_view: crate::gateway::MemberLists,
}

impl Members {
    pub fn set_timeout(&mut self, guild_id: &str, user_id: &str, until: Option<chrono::DateTime<chrono::Utc>>) {
        let timeouts = self.timeouts.entry(guild_id.to_owned()).or_default();
        match until {
            Some(until) => timeouts.insert(user_id.to_owned(), until),
            None => timeouts.remove(user_id),
        };
    }

    pub fn set_newcomer(&mut self, guild_id: &str, facts: &crate::discord::MemberFacts) {
        // Member flag DID_REJOIN.
        const REJOINED: u64 = 1;
        self.flags.entry(guild_id.to_owned()).or_default().insert(facts.user_id.clone(), facts.flags);
        let joined = facts.joined_at.filter(|at| facts.flags & REJOINED == 0 && chrono::Utc::now() - at <= NEWCOMER_FOR);
        if let Some(at) = joined {
            self.newcomers.entry(guild_id.to_owned()).or_default().insert(facts.user_id.clone(), at);
        }
    }

    // Changes the store and redraws what read it: the one way members are written.
    pub fn write<R>(store: &gpui_kit::Entity<Self>, cx: &mut gpui_kit::App, change: impl FnOnce(&mut Self) -> R) -> R {
        store.update(cx, |members, cx| {
            let result = change(members);
            cx.notify();
            result
        })
    }
}
