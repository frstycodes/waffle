// What we fetch over REST, cached the way Discord's stores behave: the last value shows at once (from
// memory, else from disk once the background read lands, so it survives a restart), a background fetch
// refreshes it when it's stale or known to have changed, and the fresh value replaces it in place. Once
// something has been seen, it never shows a loading state again. The tiers are `tiered::Tiered`'s.
use std::{
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};

use serde::{Serialize, de::DeserializeOwned};

use crate::tiered::{Caps, Codec, Tiered};

// Values are small JSON (profiles, previews, icon URLs).
const MEMORY: usize = 2 << 20;
const DISK: u64 = 16 << 20;
// After a failed fetch, as Discord's profile store does after a 404 or 429: no retry for a minute.
const FAILED_FOR: Duration = Duration::from_secs(60);

pub struct Query<V> {
    tiers: Tiered<V>,
    // Known to have changed (a gateway update): kept on screen, but fetched again on next use.
    changed: HashSet<String>,
    // Whether each was asked for because it had changed, so a failed fetch leaves it changed.
    in_flight: HashMap<String, bool>,
    // lint-allow(unbounded-growth): a key leaves once its cooldown is over and it's asked for again, or once it's stored
    failed_at: HashMap<String, Instant>,
}

impl<V: Clone + Serialize + DeserializeOwned + Send + 'static> Query<V> {
    // `name` is its folder under the account's cache directory.
    pub fn new(name: &'static str, fresh_for: Duration) -> Self {
        Self::from_tiers(Tiered::new(name, Caps { memory: MEMORY, disk: DISK, fresh_for }, Codec::json()))
    }

    pub(crate) fn from_tiers(tiers: Tiered<V>) -> Self {
        Self { tiers, changed: HashSet::new(), in_flight: HashMap::new(), failed_at: HashMap::new() }
    }

    #[cfg(test)]
    pub(crate) fn memory_only(fresh_for: Duration) -> Self {
        Self::from_tiers(Tiered::at("query-test", Caps { memory: MEMORY, disk: 0, fresh_for }, Codec::json(), None))
    }

    // The last value we have for `key`, however old. A first miss reads disk in the background.
    pub fn cached(&mut self, key: &str) -> Option<V> {
        self.tiers.get(key)
    }

    // Demo fixtures: held in memory as fresh, never written to disk.
    pub fn seed(&mut self, key: &str, value: V) {
        self.tiers.seed(key, value);
    }

    // What is already in memory, for callers that can't borrow mutably.
    pub fn peek(&self, key: &str) -> Option<V> {
        self.tiers.peek(key)
    }

    // Disk reads that have landed, into memory; true when any did.
    pub fn drain(&mut self) -> bool {
        self.tiers.drain()
    }

    // Whether to fetch `key` now: never fetched, stale, or changed, and no fetch already running. A yes
    // counts as the fetch starting; finish it with `store` or `failed`.
    pub fn should_fetch(&mut self, key: &str) -> bool {
        if self.in_flight.contains_key(key) || self.failed_at.get(key).is_some_and(|at| at.elapsed() < FAILED_FOR) {
            return false;
        }
        self.failed_at.remove(key);
        self.tiers.drain();
        // Cleared as the fetch starts: a change while it runs outlasts its answer.
        let changed = self.changed.remove(key);
        if !changed && self.tiers.fresh(key) {
            return false;
        }
        self.in_flight.insert(key.to_owned(), changed);
        true
    }

    pub fn store(&mut self, key: &str, value: V) {
        self.in_flight.remove(key);
        self.failed_at.remove(key);
        self.tiers.put(key, value);
    }

    // The fetch failed; whatever was cached stays, and a use after `FAILED_FOR` tries again.
    pub fn failed(&mut self, key: &str) {
        if self.in_flight.remove(key) == Some(true) {
            self.changed.insert(key.to_owned());
        }
        self.failed_at.insert(key.to_owned(), Instant::now());
    }

    // Changes what's held under every key `matches` picks, keeping when it was fetched as now.
    pub fn edit(&mut self, matches: impl Fn(&str) -> bool, change: impl Fn(&mut V)) {
        let keys: Vec<String> = self.tiers.keys().filter(|k| matches(k)).cloned().collect();
        for key in keys {
            if let Some(mut value) = self.tiers.peek(&key) {
                change(&mut value);
                self.tiers.seed(&key, value);
            }
        }
    }

    // Lets a failed key be fetched again now, for a Retry button.
    pub fn retry(&mut self, key: &str) {
        self.failed_at.remove(key);
    }

    // Marks every key `matches` picks as changed, keeping their values until the refetch lands.
    pub fn changed(&mut self, matches: impl Fn(&str) -> bool) {
        // Only values held or on their way matter: anything else is fetched on next use anyway.
        let keys: Vec<String> = self.tiers.keys().chain(self.in_flight.keys()).filter(|k| matches(k)).cloned().collect();
        self.changed.extend(keys);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_fetch_waits_before_retrying() {
        let mut q: Query<String> = Query::memory_only(Duration::from_secs(300));
        assert!(q.should_fetch("1"));
        q.failed("1");
        assert!(!q.should_fetch("1"), "no retry straight after a failure");
        q.failed_at.insert("1".into(), Instant::now() - FAILED_FOR);
        assert!(q.should_fetch("1"), "retried once the cooldown is over");
    }

    #[test]
    fn fetches_once_then_serves_the_cache() {
        let mut q: Query<String> = Query::memory_only(Duration::from_secs(300));
        assert_eq!(q.cached("1"), None);
        assert!(q.should_fetch("1"));
        assert!(!q.should_fetch("1"), "a running fetch isn't started twice");
        q.store("1", "a".into());
        assert_eq!(q.cached("1").as_deref(), Some("a"));
        assert!(!q.should_fetch("1"), "fresh values aren't refetched");
    }

    #[test]
    fn a_change_during_a_fetch_outlasts_its_answer() {
        let mut q: Query<String> = Query::memory_only(Duration::from_secs(300));
        assert!(q.should_fetch("1"));
        q.changed(|k| k == "1");
        q.store("1", "before the change".into());
        assert!(q.should_fetch("1"), "asked for again");
        q.store("1", "after".into());
        assert!(!q.should_fetch("1"));
        q.changed(|k| k == "1");
        assert!(q.should_fetch("1"));
        q.failed("1");
        q.retry("1");
        assert!(q.should_fetch("1"), "a failed refetch leaves it changed");
    }

    #[test]
    fn stale_and_changed_values_show_while_they_refetch() {
        let mut q: Query<String> = Query::memory_only(Duration::ZERO);
        q.store("1", "old".into());
        assert!(q.should_fetch("1"), "stale");
        q.failed("1");
        assert_eq!(q.cached("1").as_deref(), Some("old"), "a failed fetch keeps the old value");

        let mut q: Query<String> = Query::memory_only(Duration::from_secs(300));
        q.store("1-2", "old".into());
        q.changed(|k| k.starts_with("1-"));
        assert_eq!(q.cached("1-2").as_deref(), Some("old"));
        assert!(q.should_fetch("1-2"), "changed");
    }
}
