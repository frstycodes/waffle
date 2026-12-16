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

/// The ids to evict, oldest first, so `incoming` bytes fit under `limit`; None when they can't.
pub fn make_room(entries: &[Entry], incoming: u64, limit: u64) -> Option<Vec<String>> {
    if incoming > limit {
        return None;
    }
    let mut used: u64 = entries.iter().map(|e| e.bytes).sum();
    let mut evictable: Vec<&Entry> = entries.iter().filter(|e| !e.kept).collect();
    evictable.sort_by_key(|e| e.last_used);
    let mut out = Vec::new();
    for entry in evictable {
        if used + incoming <= limit {
            break;
        }
        used -= entry.bytes;
        out.push(entry.id.clone());
    }
    (used + incoming <= limit).then_some(out)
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
    fn a_file_bigger_than_the_cache_is_never_cached() {
        assert_eq!(make_room(&[], 21 << 30, 20 << 30), None);
    }
}
