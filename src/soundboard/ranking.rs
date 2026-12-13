// How Discord's picker ranks sounds: Frequently Used by frecency of the sounds we played, Top Sounds by the
// server's own ranking (`GET /guilds/{id}/top-soundboard-sounds`).
use std::{collections::HashSet, time::Duration};

use serde_json::Value;

use crate::settings::Prefs;

// The most plays kept per sound, and what Frequently Used shows.
pub(super) const RECENT_SAMPLES: usize = 10;
pub(super) const FREQUENT_COUNT: usize = 3;
pub(super) const TOP_COUNT: usize = 3;
// Its frecency list holds this many sounds before favorites are taken out.
const FREQUENCY_POOL: usize = 32;
// A server's top sounds are asked for again after a day.
pub(super) const TOP_TTL: Duration = Duration::from_secs(24 * 60 * 60);
const DAY_MS: u64 = 24 * 60 * 60 * 1000;
// Discord's weight ignores plays before 2026-06-29 UTC.
const COUNTED_SINCE_MS: u64 = 1_782_691_200_000;

// A sound's plays: how many in all, and when the latest ones were (unix ms, oldest first).
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Plays {
    pub(super) total: u32,
    pub(super) recent: Vec<u64>,
}

// Discord's frecency: each recent play weighs by its age in whole days, and the sum, averaged over the plays
// kept, scales the total. None when nothing recent counts, which drops the sound from the list.
pub(super) fn frecency(plays: &Plays, now_ms: u64) -> Option<u64> {
    let counted_days = now_ms.saturating_sub(COUNTED_SINCE_MS) / DAY_MS;
    let score: u64 = plays.recent.iter().take(RECENT_SAMPLES).map(|&at| weight(now_ms.saturating_sub(at) / DAY_MS, counted_days)).sum();
    (score > 0).then(|| (u64::from(plays.total) * score).div_ceil(plays.recent.len().max(1) as u64))
}

fn weight(age_days: u64, counted_days: u64) -> u64 {
    match age_days {
        d if d > counted_days => 0,
        0..=3 => 100,
        4..=15 => 70,
        16..=30 => 50,
        31..=45 => 30,
        46..=80 => 10,
        _ => 1,
    }
}

// The ids Frequently Used shows: the best-scoring sounds, favorites out, the first few left.
pub(super) fn frequently_used<'a>(plays: impl Iterator<Item = (&'a str, &'a Plays)>, favorites: &[String], now_ms: u64) -> Vec<String> {
    let mut scored: Vec<(&str, u64)> = plays.filter_map(|(id, p)| Some((id, frecency(p, now_ms)?))).collect();
    scored.sort_by_key(|&(_, score)| std::cmp::Reverse(score));
    let favorites: HashSet<&str> = favorites.iter().map(String::as_str).collect();
    scored.into_iter().take(FREQUENCY_POOL).map(|(id, _)| id).filter(|id| !favorites.contains(id)).take(FREQUENT_COUNT).map(str::to_owned).collect()
}

// A play recorded: one more in the total, the time kept with the latest few.
pub(super) fn record(plays: &mut Plays, at_ms: u64) {
    plays.total += 1;
    plays.recent.push(at_ms);
    plays.recent.sort_unstable();
    let extra = plays.recent.len().saturating_sub(RECENT_SAMPLES);
    plays.recent.drain(..extra);
}

// Every sound we've played, in the order we first played them.
pub(super) fn plays_of(prefs: &Prefs) -> Vec<(&str, Plays)> {
    let recent = |id: &str| prefs.soundboard_recent.iter().find(|(s, _)| s == id).map(|(_, at)| at.clone()).unwrap_or_default();
    prefs.soundboard_uses.iter().map(|(id, total)| (id.as_str(), Plays { total: *total, recent: recent(id) })).collect()
}

pub(super) fn record_play(prefs: &mut Prefs, id: &str, at_ms: u64) {
    let total_at = prefs.soundboard_uses.iter().position(|(s, _)| s == id);
    let mut plays = Plays {
        total: total_at.map_or(0, |i| prefs.soundboard_uses[i].1),
        recent: prefs.soundboard_recent.iter().find(|(s, _)| s == id).map(|(_, at)| at.clone()).unwrap_or_default(),
    };
    record(&mut plays, at_ms);
    match total_at {
        Some(i) => prefs.soundboard_uses[i].1 = plays.total,
        None => prefs.soundboard_uses.push((id.to_owned(), plays.total)),
    }
    match prefs.soundboard_recent.iter_mut().find(|(s, _)| s == id) {
        Some((_, at)) => *at = plays.recent,
        None => prefs.soundboard_recent.push((id.to_owned(), plays.recent)),
    }
}

pub(super) fn now_ms() -> u64 {
    chrono::Utc::now().timestamp_millis().max(0) as u64
}

// The sound ids of a top-sounds reply, best rank first.
pub(super) fn top_sound_ids(reply: &Value) -> Vec<String> {
    let mut items: Vec<(u64, String)> = reply["items"].as_array().into_iter().flatten().filter_map(|i| Some((i["sound_rank"].as_u64()?, i["sound_id"].as_str()?.to_owned()))).collect();
    items.sort_by_key(|(rank, _)| *rank);
    items.into_iter().map(|(_, id)| id).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = COUNTED_SINCE_MS + 200 * DAY_MS;

    fn days_ago(days: u64) -> u64 {
        NOW - days * DAY_MS
    }

    fn plays(total: u32, ago: &[u64]) -> Plays {
        Plays { total, recent: ago.iter().rev().map(|d| days_ago(*d)).collect() }
    }

    #[test]
    fn a_play_weighs_by_its_age_in_days() {
        for (age, weight) in [(0, 100), (3, 100), (4, 70), (15, 70), (16, 50), (30, 50), (31, 30), (45, 30), (46, 10), (80, 10), (81, 1)] {
            assert_eq!(frecency(&plays(1, &[age]), NOW), Some(weight), "{age} days");
        }
    }

    #[test]
    fn frecency_scales_the_average_weight_by_total_plays() {
        // 4 plays in all, two kept: weights 100 and 50 average 75, times 4.
        assert_eq!(frecency(&plays(4, &[2, 20]), NOW), Some(300));
        // Rounded up: (100 + 70 + 50) / 3 = 73.3.
        assert_eq!(frecency(&plays(1, &[1, 10, 20]), NOW), Some(74));
        assert_eq!(frecency(&plays(1, &[0, 0, 0]), NOW), Some(100));
        assert_eq!(frecency(&Plays { total: 5, recent: Vec::new() }, NOW), None, "no recent plays, no score");
    }

    #[test]
    fn plays_before_discords_cutoff_count_for_nothing() {
        let old = Plays { total: 9, recent: vec![COUNTED_SINCE_MS - DAY_MS] };
        assert_eq!(frecency(&old, NOW), None);
    }

    #[test]
    fn frequently_used_ranks_by_frecency_without_favorites_and_stops_at_three() {
        let (a, b, c, d, e) = (plays(1, &[0]), plays(20, &[40]), plays(3, &[1, 2]), plays(2, &[5]), plays(9, &[0, 0, 0]));
        let all = [("a", &a), ("b", &b), ("c", &c), ("d", &d), ("e", &e)];
        // Scores: a 100, b 600, c 300, d 140, e 900.
        assert_eq!(frequently_used(all.iter().map(|(id, p)| (*id, *p)), &[], NOW), ["e", "b", "c"]);
        assert_eq!(frequently_used(all.iter().map(|(id, p)| (*id, *p)), &["e".into(), "b".into()], NOW), ["c", "d", "a"], "favorites make room for the next");
    }

    #[test]
    fn a_play_is_kept_with_only_the_latest_ten() {
        let mut plays = Plays::default();
        for at in (1..=12).rev() {
            record(&mut plays, at);
        }
        assert_eq!(plays.total, 12);
        assert_eq!(plays.recent, (3..=12).collect::<Vec<u64>>());
    }

    #[test]
    fn playing_a_sound_updates_its_total_and_recent_plays() {
        let mut prefs = Prefs { soundboard_uses: vec![("7".into(), 4)], ..Prefs::default() };
        record_play(&mut prefs, "7", 50);
        record_play(&mut prefs, "8", 60);
        assert_eq!(prefs.soundboard_uses, [("7".to_owned(), 5), ("8".to_owned(), 1)]);
        let plays = plays_of(&prefs);
        assert_eq!(plays[0], ("7", Plays { total: 5, recent: vec![50] }));
        assert_eq!(plays[1], ("8", Plays { total: 1, recent: vec![60] }));
    }

    #[test]
    fn a_top_sounds_reply_is_ordered_by_rank() {
        let reply = serde_json::json!({ "items": [{ "sound_id": "30", "sound_rank": 3 }, { "sound_id": "10", "sound_rank": 1 }, { "sound_id": "20", "sound_rank": 2 }, { "sound_rank": 4 }] });
        assert_eq!(top_sound_ids(&reply), ["10", "20", "30"]);
        assert!(top_sound_ids(&serde_json::json!({})).is_empty());
    }
}
