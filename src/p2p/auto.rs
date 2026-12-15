// Who gets their Waffle P2P files fetched before anyone asks. Not "safe": nothing scans these files; the list only
// says whose to fetch early.
use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

pub const DEFAULT_SKIP_OVER: u64 = 16 << 30;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum From {
    // People and group DMs on the list.
    #[default]
    Chosen,
    Everyone,
    NoOne,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AutoDownload {
    pub from: From,
    // lint-allow(unbounded-growth): people the user adds by hand, one at a time, and removes the same way
    pub people: BTreeSet<String>,
    // Group DM channel ids: anyone in the group.
    pub groups: BTreeSet<String>,
    pub skip_over: u64,
}

impl Default for AutoDownload {
    fn default() -> Self {
        Self { from: From::default(), people: BTreeSet::new(), groups: BTreeSet::new(), skip_over: DEFAULT_SKIP_OVER }
    }
}

impl AutoDownload {
    /// Whether a file of `size` from `sender` posted in `channel` starts downloading on its own. `metered` pauses it.
    pub fn wants(&self, sender: &str, channel: &str, size: u64, metered: bool) -> bool {
        if metered || size > self.skip_over {
            return false;
        }
        match self.from {
            From::Everyone => true,
            From::NoOne => false,
            From::Chosen => self.people.contains(sender) || self.groups.contains(channel),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chosen_people_anywhere_and_chosen_groups_from_anyone() {
        let mut auto = AutoDownload::default();
        auto.people.insert("kiwi".into());
        auto.groups.insert("ep4-crew".into());
        assert!(auto.wants("kiwi", "some-server-channel", 1 << 30, false));
        assert!(auto.wants("stranger", "ep4-crew", 1 << 30, false));
        assert!(!auto.wants("stranger", "general", 1 << 30, false));
    }

    #[test]
    fn size_and_metered_networks_hold_it_back() {
        let auto = AutoDownload { from: From::Everyone, ..Default::default() };
        assert!(auto.wants("anyone", "general", DEFAULT_SKIP_OVER, false));
        assert!(!auto.wants("anyone", "general", DEFAULT_SKIP_OVER + 1, false));
        assert!(!auto.wants("anyone", "general", 1, true));
        assert!(!AutoDownload { from: From::NoOne, ..Default::default() }.wants("anyone", "general", 1, false));
    }
}
