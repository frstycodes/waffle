//! What settings.json keeps of an account's storages: which are linked, how they're doing, and what went to them.
use serde::{Deserialize, Serialize};

use super::{Linked, Provider, rclone::{Failed, Why}};

// The newest files the list keeps. One that falls off it stays in the storage.
const SENT_KEPT: usize = 500;
// How long a storage that was busy or out of reach is left alone before it's as good as the others again.
const TROUBLE_FOR: i64 = 10 * 60;

/// One Discord account's storages.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Cloud {
    pub storages: Vec<Kept>,
    // The one every file goes to, by id; None lets Waffle pick one with room.
    pub always: Option<String>,
    pub delete_with_message: bool,
    // Newest last.
    pub sent: Vec<Sent>,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Kept {
    pub id: String,
    pub linked: Linked,
    // Whose account it is, as the service says.
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub space: Option<Space>,
    #[serde(default)]
    pub trouble: Option<Trouble>,
}

/// Bytes a storage holds in all, and has left.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Space {
    pub total: u64,
    pub free: u64,
}

/// The last thing that went wrong, and when (Unix seconds).
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Trouble {
    pub why: Why,
    pub said: String,
    pub at: i64,
}

/// A file Waffle put in a storage.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Sent {
    pub storage: String,
    pub path: String,
    pub name: String,
    pub size: u64,
    pub url: String,
    // When the link stops working, and when the file was sent (Unix seconds).
    pub until: Option<i64>,
    pub at: i64,
    pub channel_id: String,
    // Where that is, in words: "#general, Night Shift".
    pub place: String,
    // None until it's posted, and again once the message is deleted.
    pub message_id: Option<String>,
    // The storage it was meant for, by name, and why it didn't go there.
    pub instead_of: Option<(String, Why)>,
    // Asked to go, and tried again until the storage has done it.
    #[serde(default)]
    pub deleting: bool,
}

impl Sent {
    pub fn ended(&self, now: i64) -> bool {
        self.until.is_some_and(|until| until <= now)
    }
}

/// Bytes as people count their space: "8.8 GB", "120 GB", "2 TB".
pub fn room(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["bytes", "KB", "MB", "GB", "TB"];
    let (mut value, mut unit) = (bytes as f64, 0);
    while value >= 1000. && unit + 1 < UNITS.len() {
        (value, unit) = (value / 1024., unit + 1);
    }
    let rounded = if value >= 100. || unit == 0 { value.round() } else { (value * 10.).round() / 10. };
    format!("{rounded} {}", UNITS[unit])
}

/// Whether names of accounts stay off the screen.
pub(super) fn hidden() -> bool {
    crate::streamer_mode::hides(crate::streamer_mode::Hide::Personal)
}

pub fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

impl Kept {
    pub fn new(linked: Linked, name: Option<String>, space: Option<Space>) -> Self {
        Self { id: crate::nonce(), linked, name, space, trouble: None }
    }

    pub fn provider(&self) -> Provider {
        self.linked.provider()
    }

    /// Its account or bucket; the service's name where that didn't say whose it is.
    pub fn title(&self) -> &str {
        match &self.linked {
            Linked::S3(bucket) => &bucket.name,
            _ => self.name.as_deref().unwrap_or(self.provider().label()),
        }
    }

    /// What's wrong with it now, if anything still is.
    pub fn trouble(&self, now: i64) -> Option<&Trouble> {
        self.trouble.as_ref().filter(|t| matches!(t.why, Why::SignedOut) || now - t.at < TROUBLE_FOR)
    }

    // The same account or bucket, linked again.
    fn same_as(&self, other: &Kept) -> bool {
        match (&self.linked, &other.linked) {
            (Linked::S3(a), Linked::S3(b)) => (&a.endpoint, &a.region, &a.name) == (&b.endpoint, &b.region, &b.name),
            _ => self.provider() == other.provider() && self.name.is_some() && self.name == other.name,
        }
    }
}

impl Cloud {
    pub fn get(&self, id: &str) -> Option<&Kept> {
        self.storages.iter().find(|s| s.id == id)
    }

    pub fn get_mut(&mut self, id: &str) -> Option<&mut Kept> {
        self.storages.iter_mut().find(|s| s.id == id)
    }

    /// What a line in the chat calls it: its account, or the service when another service has the same account; both when
    /// that service has more accounts too.
    pub fn called(&self, kept: &Kept) -> String {
        // An email has no place on a stream.
        if hidden() {
            return kept.provider().label().to_owned();
        }
        let shared = self.storages.iter().any(|s| s.provider() != kept.provider() && s.title() == kept.title());
        let alone = self.storages.iter().filter(|s| s.provider() == kept.provider()).count() == 1;
        match (shared, alone) {
            (false, _) => kept.title().to_owned(),
            (true, true) => kept.provider().label().to_owned(),
            (true, false) => format!("{} on {}", kept.title(), kept.provider().label()),
        }
    }

    /// The storage `new` takes the place of: the one being signed in to again, or the same account linked before.
    pub fn replaces(&self, new: &Kept, again: Option<&str>) -> Option<&Kept> {
        let same = self.storages.iter().find(|s| s.same_as(new));
        same.or_else(|| again.and_then(|id| self.get(id)).filter(|s| s.provider() == new.provider() && (new.name.is_none() || matches!(new.linked, Linked::S3(_)))))
    }

    /// Adds a storage, or puts it in the place of the one with its id.
    pub fn keep(&mut self, kept: Kept) {
        match self.get_mut(&kept.id) {
            Some(before) => *before = kept,
            None => self.storages.push(kept),
        }
    }

    /// Forgets a storage and what went there.
    pub fn drop(&mut self, id: &str) -> Option<Kept> {
        let at = self.storages.iter().position(|s| s.id == id)?;
        self.sent.retain(|file| file.storage != id);
        if self.always.as_deref() == Some(id) {
            self.always = None;
        }
        Some(self.storages.remove(at))
    }

    pub fn failed(&mut self, id: &str, failed: &Failed, now: i64) {
        if let Some(kept) = self.get_mut(id) {
            kept.trouble = Some(Trouble { why: failed.why, said: failed.said.clone(), at: now });
        }
    }

    /// Notes a file that arrived, and takes its room off what's left until the storage is asked again.
    pub fn record(&mut self, sent: Sent) {
        if let Some(kept) = self.get_mut(&sent.storage) {
            kept.trouble = None;
            if let Some(space) = &mut kept.space {
                space.free = space.free.saturating_sub(sent.size);
            }
        }
        self.sent.push(sent);
        // One still to delete stays until it's gone.
        let mut over = self.sent.len().saturating_sub(SENT_KEPT);
        self.sent.retain(|file| {
            let goes = over > 0 && !file.deleting;
            over -= usize::from(goes);
            !goes
        });
    }

    /// Takes a deleted file off the list, and gives its room back.
    pub fn deleted(&mut self, path: &str) {
        let Some(at) = self.sent.iter().position(|file| file.path == path) else { return };
        let file = self.sent.remove(at);
        if let Some(space) = self.get_mut(&file.storage).and_then(|kept| kept.space.as_mut()) {
            space.free = (space.free + file.size).min(space.total);
        }
    }

    /// The files still to delete from storages that would do it.
    pub fn to_delete(&self) -> Vec<Sent> {
        let signed_in = |id: &str| self.get(id).is_some_and(|kept| !kept.trouble.as_ref().is_some_and(|t| t.why == Why::SignedOut));
        self.sent.iter().filter(|file| file.deleting && signed_in(&file.storage)).cloned().collect()
    }

    pub fn delete_later(&mut self, path: &str) {
        if let Some(file) = self.sent.iter_mut().find(|file| file.path == path) {
            file.deleting = true;
        }
    }

    /// Notes how deleting a file went; whether to try it again after a while. Nothing gives up: the file is
    /// already gone for the user, so whatever stops it is waited out.
    pub fn delete_tried(&mut self, file: &Sent, result: Result<(), Failed>, now: i64) -> bool {
        match result {
            Ok(()) => self.deleted(&file.path),
            // It goes once the storage is signed in to again.
            Err(failed) if failed.why == Why::SignedOut => self.failed(&file.storage, &failed, now),
            Err(_) => return true,
        }
        false
    }

    /// The files to show, newest last: one asked to go is gone as far as the user is concerned.
    pub fn listed(&self) -> impl DoubleEndedIterator<Item = &Sent> {
        self.sent.iter().filter(|file| !file.deleting)
    }

    /// How many files Waffle put in a storage, and their size.
    pub fn waffle_files(&self, id: &str) -> (usize, u64) {
        self.listed().filter(|f| f.storage == id).fold((0, 0), |(n, size), f| (n + 1, size + f.size))
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::cloud::Bucket;

    pub fn drive(id: &str, name: &str, free_gb: u64) -> Kept {
        Kept { id: id.into(), linked: Linked::GoogleDrive { config: format!("{id}.conf") }, name: Some(name.into()), space: Some(Space { total: 15 << 30, free: free_gb << 30 }), trouble: None }
    }

    pub fn bucket(id: &str, name: &str) -> Kept {
        Kept { id: id.into(), linked: Linked::S3(Bucket { name: name.into(), ..Default::default() }), name: None, space: None, trouble: None }
    }

    pub fn sent(storage: &str, path: &str, size: u64) -> Sent {
        Sent { storage: storage.into(), path: path.into(), name: path.into(), size, url: format!("https://f.example/{path}"), until: None, at: 0, channel_id: "c".into(), place: "#general".into(), message_id: None, instead_of: None, deleting: false }
    }

    #[test]
    fn the_same_account_linked_again_takes_its_own_place() {
        let mut cloud = Cloud { storages: vec![drive("1", "a@example.com", 8), drive("2", "b@example.com", 3), bucket("3", "clips")], ..Default::default() };
        assert_eq!(cloud.replaces(&drive("9", "b@example.com", 3), None).map(|k| k.id.as_str()), Some("2"));
        assert_eq!(cloud.replaces(&drive("9", "new@example.com", 3), Some("1")), None, "signing in to another account adds it");
        let nameless = Kept { name: None, ..drive("9", "", 3) };
        assert_eq!(cloud.replaces(&nameless, Some("1")).map(|k| k.id.as_str()), Some("1"));
        assert_eq!(cloud.replaces(&nameless, None), None);
        assert_eq!(cloud.replaces(&bucket("9", "clips"), None).map(|k| k.id.as_str()), Some("3"));
        cloud.keep(drive("2", "b@example.com", 12));
        assert_eq!((cloud.storages.len(), cloud.storages[1].space.unwrap().free), (3, 12 << 30));
    }

    #[test]
    fn a_shared_email_is_told_apart_by_its_service() {
        let pcloud = Kept { linked: Linked::PCloud { config: "p".into() }, ..drive("2", "a@example.com", 1) };
        let cloud = Cloud { storages: vec![drive("1", "a@example.com", 8), pcloud, drive("3", "b@example.com", 1)], ..Default::default() };
        assert_eq!(cloud.storages.iter().map(|k| cloud.called(k)).collect::<Vec<_>>(), ["a@example.com on Google Drive", "pCloud", "b@example.com"]);
    }

    #[test]
    fn a_delete_waits_for_a_storage_that_is_signed_in() {
        let mut cloud = Cloud { storages: vec![drive("1", "a", 8), drive("2", "b", 8)], sent: vec![sent("1", "x", 1), sent("2", "y", 2), sent("1", "z", 1)], ..Default::default() };
        for path in ["x", "y"] {
            cloud.delete_later(path);
        }
        cloud.failed("2", &Failed { why: Why::SignedOut, said: String::new() }, 0);
        cloud.failed("1", &Failed { why: Why::Busy, said: String::new() }, 0);
        let left = |cloud: &Cloud| cloud.to_delete().into_iter().map(|file| file.path).collect::<Vec<_>>();
        assert_eq!(left(&cloud), ["x"]);
        cloud.storages[1].trouble = None;
        assert_eq!(left(&cloud), ["x", "y"]);
        assert_eq!(cloud.listed().map(|file| file.path.as_str()).collect::<Vec<_>>(), ["z"], "gone from sight at once");
        let kept: Cloud = serde_json::from_value(serde_json::json!({ "sent": [{ "storage": "1", "path": "x", "name": "x", "size": 1, "url": "u", "until": null, "at": 0, "channel_id": "c", "place": "p", "message_id": null, "instead_of": null }] })).unwrap();
        assert!(!kept.sent[0].deleting, "what an earlier build kept still reads");
    }

    #[test]
    fn a_delete_is_tried_until_it_is_done() {
        let mut cloud = Cloud { storages: vec![drive("1", "a", 8)], sent: vec![sent("1", "x", 1)], ..Default::default() };
        cloud.delete_later("x");
        let file = cloud.sent[0].clone();
        let failed = |why| Err(Failed { why, said: "no".into() });
        for why in [Why::Busy, Why::Unreachable, Why::Refused, Why::Full, Why::Missing, Why::Other] {
            assert!(cloud.delete_tried(&file, failed(why), 0), "{why:?} is tried again");
            assert!(cloud.storages[0].trouble.is_none(), "and says nothing");
        }
        // Closing Waffle in between loses nothing.
        let mut cloud: Cloud = serde_json::from_value(serde_json::to_value(&cloud).unwrap()).unwrap();
        assert_eq!(cloud.to_delete().len(), 1);
        assert!(!cloud.delete_tried(&file, failed(Why::SignedOut), 0));
        assert!(cloud.to_delete().is_empty() && cloud.sent.len() == 1, "it waits for the sign-in");
        cloud.storages[0].trouble = None;
        assert_eq!(cloud.to_delete().len(), 1);
        assert!(!cloud.delete_tried(&file, Ok(()), 0));
        assert!(cloud.sent.is_empty());
    }

    #[test]
    fn unlinking_forgets_its_files_and_the_choice() {
        let mut cloud = Cloud { storages: vec![drive("1", "a", 8), drive("2", "b", 8)], always: Some("1".into()), sent: vec![sent("1", "x", 1), sent("2", "y", 2)], ..Default::default() };
        cloud.drop("1");
        assert_eq!((cloud.always.as_deref(), cloud.sent.len(), cloud.waffle_files("2")), (None, 1, (1, 2)));
    }

    #[test]
    fn a_file_that_arrives_ends_the_trouble_and_takes_its_room() {
        let mut cloud = Cloud { storages: vec![drive("1", "a", 8)], ..Default::default() };
        cloud.failed("1", &Failed { why: Why::Busy, said: "busy".into() }, 100);
        assert!(cloud.storages[0].trouble(200).is_some() && cloud.storages[0].trouble(100 + TROUBLE_FOR).is_none());
        cloud.failed("1", &Failed { why: Why::SignedOut, said: "out".into() }, 100);
        assert!(cloud.storages[0].trouble(1 << 40).is_some(), "only signing in again ends it");
        for n in 0..SENT_KEPT + 5 {
            cloud.record(sent("1", &n.to_string(), if n == 0 { 3 << 30 } else { 0 }));
        }
        assert_eq!(cloud.storages[0].space.unwrap().free, 5 << 30);
        assert!(cloud.storages[0].trouble.is_none());
        assert_eq!((cloud.sent.len(), cloud.sent[0].path.as_str()), (SENT_KEPT, "5"));
        cloud.record(sent("1", "big", 2 << 30));
        cloud.deleted("big");
        assert_eq!((cloud.storages[0].space.unwrap().free, cloud.sent.len()), (5 << 30, SENT_KEPT - 1));
    }

    #[test]
    fn room_is_said_shortly() {
        assert_eq!([15 << 30, (88 << 30) / 10, 120 << 30, 2 << 40, 0, 300 << 20].map(room), ["15 GB", "8.8 GB", "120 GB", "2 TB", "0 bytes", "300 MB"]);
    }

    #[test]
    fn it_survives_the_settings_file() {
        let cloud = Cloud { storages: vec![drive("1", "a", 8), bucket("2", "clips")], always: Some("2".into()), delete_with_message: true, sent: vec![Sent { instead_of: Some(("a".into(), Why::Busy)), ..sent("2", "x", 1) }] };
        assert_eq!(serde_json::from_str::<Cloud>(&serde_json::to_string(&cloud).unwrap()).unwrap(), cloud);
        assert_eq!(serde_json::from_str::<Cloud>("{}").unwrap(), Cloud::default());
    }
}
