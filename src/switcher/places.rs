// Where you've been: the last places for the empty switcher, and how often and how lately each was opened, which
// ranks its results. Kept on this device, per account.
use std::collections::{BTreeMap, VecDeque};

use serde::{Deserialize, Serialize};

use crate::store;

// The place open now and the eight before it.
const RECENT: usize = 9;
// Past this many the least used are forgotten.
const KNOWN: usize = 300;
const DAY_MS: u64 = 86_400_000;

#[derive(Default)]
pub(crate) struct Places {
    // None keeps them in memory only (demo scenes, signed out).
    account: Option<String>,
    saved: Saved,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    // Channel ids, newest first.
    recent: VecDeque<String>,
    // lint-allow(unbounded-growth): `visit` keeps it to KNOWN places
    uses: BTreeMap<String, Use>,
}

#[derive(Clone, Copy, Default, Serialize, Deserialize)]
struct Use {
    times: u32,
    last_ms: u64,
}

impl Places {
    // lint-allow(main-thread-io): one small file read once per sign-in, before the first switcher can open
    pub(crate) fn load(account: &str) -> Self {
        let saved = file(account).and_then(|path| std::fs::read(path).ok()).and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default();
        Self { account: Some(account.to_owned()), saved }
    }

    // `guild` counts too: a server you're often in ranks up as its channels do.
    pub(crate) fn visit(&mut self, channel: &str, guild: Option<&str>) {
        if self.saved.recent.front().is_some_and(|front| front == channel) {
            return;
        }
        self.saved.visit(channel, guild, store::now_ms());
        let Some(path) = self.account.as_deref().and_then(file) else { return };
        let Ok(bytes) = serde_json::to_vec(&self.saved) else { return };
        store::io(move || drop(store::write_atomic(&path, &bytes)));
    }

    pub(super) fn recent(&self) -> impl Iterator<Item = &str> {
        self.saved.recent.iter().map(String::as_str)
    }

    // Whether you've opened it here before.
    pub(crate) fn knows(&self, id: &str) -> bool {
        self.saved.uses.contains_key(id)
    }

    // How much more a place counts for being one of yours: 1 for one never opened, 2 for the busiest.
    pub(super) fn boost(&self, id: &str) -> f32 {
        self.saved.uses.get(id).map_or(1., |u| u.boost(store::now_ms()))
    }
}

impl Saved {
    fn visit(&mut self, channel: &str, guild: Option<&str>, now: u64) {
        self.recent.retain(|id| id != channel);
        self.recent.push_front(channel.to_owned());
        self.recent.truncate(RECENT);
        for id in std::iter::once(channel).chain(guild) {
            let known = self.uses.entry(id.to_owned()).or_default();
            (known.times, known.last_ms) = (known.times.saturating_add(1), now);
        }
        while self.uses.len() > KNOWN {
            let Some(least) = self.uses.iter().min_by(|a, b| a.1.boost(now).total_cmp(&b.1.boost(now)).then(a.1.last_ms.cmp(&b.1.last_ms))).map(|(id, _)| id.clone()) else { return };
            self.uses.remove(&least);
        }
    }
}

impl Use {
    fn boost(self, now: u64) -> f32 {
        let recency = match now.saturating_sub(self.last_ms) / DAY_MS {
            0..=3 => 1.,
            4..=13 => 0.7,
            14..=30 => 0.5,
            31..=89 => 0.3,
            _ => 0.1,
        };
        1. + recency * (self.times.min(20) as f32 / 20.)
    }
}

fn file(account: &str) -> Option<std::path::PathBuf> {
    store::valid_id(account).then_some(())?;
    Some(crate::data_dir()?.join(format!("places-{account}.json")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recent_places_are_newest_first_once_each() {
        let mut saved = Saved::default();
        for id in 0..12 {
            saved.visit(&id.to_string(), Some("guild"), 1);
        }
        saved.visit("5", None, 2);
        assert_eq!(saved.recent.iter().take(3).map(String::as_str).collect::<Vec<_>>(), ["5", "11", "10"]);
        assert_eq!(saved.recent.len(), RECENT);
        assert_eq!((saved.uses["5"].times, saved.uses["guild"].times), (2, 12));
    }

    #[test]
    fn often_and_lately_used_places_count_for_more() {
        let now = 100 * DAY_MS;
        let used = |times, days| Use { times, last_ms: now - days * DAY_MS }.boost(now);
        assert!(used(20, 0) > used(3, 0) && used(3, 0) > used(3, 40) && used(1, 99) > 1.);
        assert_eq!(used(500, 0), 2.);
    }

    #[test]
    fn the_least_used_places_are_forgotten() {
        let mut saved = Saved::default();
        saved.visit("often", None, 5);
        saved.visit("often", None, 6);
        for id in 0..KNOWN {
            saved.visit(&id.to_string(), None, 7);
        }
        assert_eq!(saved.uses.len(), KNOWN);
        assert!(saved.uses.contains_key("often"));
    }
}
