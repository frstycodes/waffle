// What the P2P cache drops to make room: least recently used first, never a kept file, and nothing at all
// when the newcomer is bigger than the whole cache. Pure: the store tracks bytes and last use, so this never walks
// the disk.

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub id: String,
    pub bytes: u64,
    // Any increasing clock: seconds since the epoch in the store.
    pub last_used: u64,
    // Mid-download or your own share: never evicted.
    pub kept: bool,
}

/// How much more room the file `id` needs: its size less what an earlier try already put in the cache.
pub fn still_to_come(entries: &[Entry], id: &str, size: u64) -> u64 {
    size.saturating_sub(entries.iter().find(|e| e.id == id).map_or(0, |e| e.bytes))
}

/// The ids to evict, oldest first, so `incoming` bytes fit under `limit`; None when they can't.
pub fn make_room(entries: &[Entry], incoming: u64, limit: u64) -> Option<Vec<String>> {
    if incoming > limit {
        return None;
    }
    let evicted = trim(entries, limit - incoming);
    let left: u64 = entries.iter().filter(|e| !evicted.contains(&e.id)).map(|e| e.bytes).sum();
    (left + incoming <= limit).then_some(evicted)
}

/// The ids to evict, oldest first, to come down to `limit`, or as near it as what's kept allows.
pub fn trim(entries: &[Entry], limit: u64) -> Vec<String> {
    let mut used: u64 = entries.iter().map(|e| e.bytes).sum();
    let mut evictable: Vec<&Entry> = entries.iter().filter(|e| !e.kept && e.bytes > 0).collect();
    evictable.sort_by_key(|e| e.last_used);
    let mut out = Vec::new();
    for entry in evictable {
        if used <= limit {
            break;
        }
        used -= entry.bytes;
        out.push(entry.id.clone());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &str, gb: u64, last_used: u64, kept: bool) -> Entry {
        Entry { id: id.into(), bytes: gb << 30, last_used, kept }
    }

    #[test]
    fn newer_replaces_older() {
        let cache = [entry("a", 8, 10, false), entry("b", 8, 30, false), entry("c", 3, 20, false)];
        assert_eq!(make_room(&cache, 4 << 30, 20 << 30), Some(vec!["a".into()]));
        assert_eq!(make_room(&cache, 12 << 30, 20 << 30), Some(vec!["a".into(), "c".into()]));
        assert_eq!(make_room(&cache, 1 << 30, 20 << 30), Some(vec![]));
    }

    #[test]
    fn a_download_in_progress_stays() {
        let cache = [entry("a", 10, 1, true), entry("b", 8, 5, false)];
        assert_eq!(make_room(&cache, 4 << 30, 20 << 30), Some(vec!["b".into()]));
        assert_eq!(make_room(&cache, 12 << 30, 20 << 30), None);
    }

    #[test]
    fn a_file_partly_here_only_needs_room_for_the_rest() {
        let cache = [entry("a", 15, 1, true)];
        let more = still_to_come(&cache, "a", 16 << 30);
        assert_eq!(more, 1 << 30);
        assert_eq!(make_room(&cache, more, 20 << 30), Some(vec![]));
        assert_eq!(still_to_come(&cache, "b", 16 << 30), 16 << 30);
    }

    #[test]
    fn trimming_frees_what_it_can_past_your_own_shares() {
        let cache = [entry("mine", 15, 1, true), entry("a", 3, 2, false), entry("b", 3, 3, false)];
        assert_eq!(trim(&cache, 10 << 30), ["a", "b"]);
        assert_eq!(make_room(&cache, 0, 10 << 30), None);
    }

    #[test]
    fn a_file_bigger_than_the_cache_is_never_cached() {
        assert_eq!(make_room(&[], 21 << 30, 20 << 30), None);
    }
}
