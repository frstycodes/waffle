//! Which storage a file goes to: the one you chose, or one with room.
use super::{Cloud, Kept, Provider, rclone::Why};

/// Where someone wants one file to go.
#[derive(Clone, PartialEq, Debug, Default)]
pub enum Pick {
    // As Settings says.
    #[default]
    Usual,
    // Whichever has room, whatever Settings says.
    Any,
    Only(String),
}

/// What was tried for a file and didn't take it.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Tried {
    // lint-allow(unbounded-growth): one per linked storage, for as long as one file is on its way
    pub ids: Vec<String>,
    // Every account of a service goes through one app of Waffle's or rclone's there, so one that's busy has the others wait too.
    pub busy: Vec<Provider>,
}

impl Tried {
    pub fn add(&mut self, kept: &Kept, why: Why) {
        self.ids.push(kept.id.clone());
        if why == Why::Busy {
            self.busy.push(kept.provider());
        }
    }
}

impl Cloud {
    /// The storage a pick names, if it names one that's still linked.
    pub fn chosen(&self, pick: &Pick) -> Option<&Kept> {
        match pick {
            Pick::Usual => self.always.as_deref(),
            Pick::Any => None,
            Pick::Only(id) => Some(id.as_str()),
        }
        .and_then(|id| self.get(id))
    }

    /// Where a file of `size` goes next. A chosen storage is the only one tried. Otherwise the most free space comes
    /// first and a bucket, whose room nobody can see, last; one in trouble only gets a turn when no other is left.
    pub fn next(&self, pick: &Pick, size: u64, tried: &Tried, now: i64) -> Option<&Kept> {
        let untried = |kept: &&Kept| !tried.ids.contains(&kept.id);
        if let Some(chosen) = self.chosen(pick) {
            return Some(chosen).filter(untried);
        }
        let trouble = |kept: &Kept| kept.trouble(now).map(|t| t.why);
        self.storages
            .iter()
            .filter(untried)
            .filter(|kept| kept.has_room(size) && trouble(kept) != Some(Why::SignedOut))
            .min_by_key(|kept| (trouble(kept).is_some(), tried.busy.contains(&kept.provider()), kept.space.is_none(), std::cmp::Reverse(kept.space.map_or(0, |s| s.free))))
    }
}

impl Kept {
    pub fn has_room(&self, size: u64) -> bool {
        self.space.is_none_or(|space| space.free >= size)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cloud::{
        Linked,
        kept::tests::{bucket, drive},
        rclone::Failed,
    };

    const GB: u64 = 1 << 30;

    fn onedrive(id: &str, free: u64) -> Kept {
        Kept { linked: Linked::OneDrive { config: id.into() }, ..drive(id, id, free) }
    }

    // The order files of `size` are offered in, each storage failing with `why`.
    fn order(cloud: &Cloud, pick: Pick, size: u64, why: Why) -> Vec<String> {
        let mut tried = Tried::default();
        while let Some(kept) = cloud.next(&pick, size, &tried, 0) {
            tried.add(kept, why);
        }
        tried.ids
    }

    fn all() -> Cloud {
        Cloud { storages: vec![bucket("s", "clips"), drive("g1", "a", 9), drive("g2", "b", 6), onedrive("o", 4)], ..Default::default() }
    }

    #[test]
    fn the_most_room_goes_first_and_a_bucket_last() {
        assert_eq!(order(&all(), Pick::Usual, GB, Why::Full), ["g1", "g2", "o", "s"]);
        assert_eq!(order(&all(), Pick::Usual, 5 * GB, Why::Full), ["g1", "g2", "s"], "one without room is never tried");
    }

    #[test]
    fn a_busy_service_lets_the_others_go_first() {
        assert_eq!(order(&all(), Pick::Usual, GB, Why::Busy), ["g1", "o", "s", "g2"]);
    }

    #[test]
    fn a_chosen_storage_is_the_only_one() {
        let mut cloud = all();
        assert_eq!(order(&cloud, Pick::Only("o".into()), 50 * GB, Why::Full), ["o"]);
        cloud.always = Some("s".into());
        assert_eq!(order(&cloud, Pick::Usual, GB, Why::Full), ["s"]);
        assert_eq!(order(&cloud, Pick::Any, GB, Why::Full), ["g1", "g2", "o", "s"]);
        assert_eq!(order(&cloud, Pick::Only("gone".into()), GB, Why::Full).len(), 4, "one unlinked since picks by itself");
    }

    #[test]
    fn one_in_trouble_waits_and_a_signed_out_one_sits_out() {
        let mut cloud = all();
        cloud.failed("g1", &Failed { why: Why::Unreachable, said: String::new() }, 0);
        cloud.failed("o", &Failed { why: Why::SignedOut, said: String::new() }, 0);
        assert_eq!(order(&cloud, Pick::Usual, GB, Why::Full), ["g2", "s", "g1"]);
    }
}
