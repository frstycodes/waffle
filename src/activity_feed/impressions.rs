// What Discord's client keeps of the member list's feed between runs:
// whether you hid the cards, and its impression capping, where an entry first shown more than three days ago
// stops showing unless it's live. Discord keeps this per client, so Waffle keeps its own: the entries it has
// drawn and when it first drew them, a month at most and the newest 2048, saved under the account.
use std::{collections::HashSet, path::PathBuf};

use serde::{Deserialize, Serialize};

const CAP_MS: i64 = 3 * 24 * 3_600_000;
const KEEP_MS: i64 = 30 * 24 * 3_600_000;
const MAX: usize = 2048;
const FILE: &str = "feed-impressions.json";

#[derive(Default)]
pub(crate) struct Impressions {
    saved: Saved,
    path: Option<PathBuf>,
}

#[derive(Default, Serialize, Deserialize)]
struct Saved {
    // Entry id and when it was first drawn (Unix milliseconds), oldest first.
    seen: Vec<(String, i64)>,
    // "Hide Activity Cards".
    hidden: bool,
}

impl Impressions {
    // Reads the account's file; runs off the UI thread.
    pub(crate) fn load(account: &str) -> Self {
        let path = crate::store::account_dir(account).map(|dir| dir.join(FILE));
        let saved = path.as_ref().and_then(|p| std::fs::read(p).ok()).and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default();
        Self { saved, path }
    }

    pub(crate) fn hidden(&self) -> bool {
        self.saved.hidden
    }

    pub(crate) fn toggle_hidden(&mut self) {
        self.saved.hidden = !self.saved.hidden;
        self.save();
    }

    // The entries first drawn more than three days before `now`.
    pub(crate) fn capped(&self, now: i64) -> HashSet<&str> {
        self.saved.seen.iter().filter(|(_, at)| *at < now - CAP_MS).map(|(id, _)| id.as_str()).collect()
    }

    // Notes the entries drawn now that weren't before, and saves when any were.
    pub(crate) fn record<'a>(&mut self, ids: impl IntoIterator<Item = &'a str>, now: i64) {
        let known: HashSet<&str> = self.saved.seen.iter().map(|(id, _)| id.as_str()).collect();
        let fresh: Vec<(String, i64)> = ids.into_iter().filter(|id| !known.contains(id)).map(|id| (id.to_owned(), now)).collect();
        if fresh.is_empty() {
            return;
        }
        let seen = &mut self.saved.seen;
        seen.extend(fresh);
        seen.retain(|(_, at)| *at >= now - KEEP_MS);
        let over = seen.len().saturating_sub(MAX);
        seen.drain(..over);
        self.save();
    }

    fn save(&self) {
        let (Some(path), Ok(bytes)) = (self.path.clone(), serde_json::to_vec(&self.saved)) else { return };
        crate::store::io(move || {
            let _ = crate::store::write_atomic(&path, &bytes);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: i64 = 24 * 3_600_000;

    #[test]
    fn an_entry_is_capped_three_days_after_it_was_first_drawn() {
        let mut seen = Impressions::default();
        seen.record(["a"], 0);
        seen.record(["a", "b"], 2 * DAY);
        assert!(seen.capped(3 * DAY).is_empty());
        assert_eq!(seen.capped(3 * DAY + 1), HashSet::from(["a"]));
        assert_eq!(seen.capped(6 * DAY), HashSet::from(["a", "b"]));
    }

    #[test]
    fn a_month_old_impression_is_forgotten() {
        let mut seen = Impressions::default();
        seen.record(["a"], 0);
        seen.record(["b"], 31 * DAY);
        assert_eq!(seen.capped(40 * DAY), HashSet::from(["b"]));
    }
}
