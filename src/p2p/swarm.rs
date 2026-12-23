// One shared file on this computer: its encrypted pieces on disk, which ones are here, who else has which, and
// which to fetch next.
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    fs::File,
    path::Path,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicU64, Ordering},
    },
};

use sha2::{Digest, Sha256};
use tokio::sync::{Notify, broadcast};

use iroh::EndpointId;

use super::{
    crypt::{self, CHUNK, TAG, root_of},
    disk,
};

pub const SEALED: u64 = (CHUNK + TAG) as u64;
// How far past the playhead pieces are fetched in order, before rarest-first takes over: 4 MiB of video.
const STREAM_AHEAD: u32 = 64;

pub type PeerKey = u64;

pub struct Share {
    pub root: [u8; 32],
    pub key: [u8; 32],
    pub size: u64,
    pub count: u32,
    // The sender as the link names them: who they are on Discord and their endpoint's public key.
    pub sender: (String, EndpointId),
    file: File,
    state: Mutex<State>,
    pub changed: Notify,
    pub haves: broadcast::Sender<u32>,
    // Where the piece list is saved once known, so a restart can resume.
    hashes_path: Mutex<Option<std::path::PathBuf>>,
    // Set once this side stops sharing it: every session on it ends.
    stop: tokio::sync::watch::Sender<bool>,
    // Sealed bytes taken in and sent out since it opened, for the card's speeds.
    pub received: AtomicU64,
    pub sent: AtomicU64,
}

#[derive(Default)]
struct State {
    have: Vec<bool>,
    have_count: u32,
    hashes: Option<Arc<Vec<[u8; 32]>>>,
    inflight: HashSet<u32>,
    // How many connected peers have each piece.
    available: Vec<u32>,
    // (availability, index) of every piece still missing and not asked for: rarest first, so `pick` finds the
    // next piece without scanning the file.
    wanted: BTreeSet<(u32, u32)>,
    playhead: Option<u32>,
    peers: HashMap<PeerKey, Peer>,
    next_peer: PeerKey,
    // Why pieces can't be written here, in the card's words: nothing more is asked for until `resume`.
    trouble: Option<String>,
    // Everyone but the sender seen with the whole file, kept after they leave: the sender's "they have it".
    // lint-allow(unbounded-growth): one user id per person who finished this one file, a few dozen at most
    finished: BTreeSet<String>,
}

/// A piece asked of a peer. Unless it's been stored by the time this drops, it's wanted again: a connection can
/// end with its requests cut short at any await.
pub struct Asked<'a> {
    share: &'a Share,
    pub index: u32,
}

impl Drop for Asked<'_> {
    fn drop(&mut self) {
        self.share.abandon(self.index);
    }
}

/// Why `store` didn't take a piece.
#[derive(Debug, PartialEq)]
pub enum Refused {
    // Not what the piece list says: the peer is broken or lying.
    WrongPiece,
    // This side couldn't write it, which is no fault of the peer's.
    Disk,
}

pub struct Peer {
    pub id: EndpointId,
    pub user_id: String,
    // True only when the connection's key matches the one in the link; any other user id is the peer's own claim.
    pub is_sender: bool,
    pub have: Vec<bool>,
    pub pieces_from: u32,
    // Reached through a relay rather than directly: the details card's "Relayed".
    pub relayed: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PeerSummary {
    pub user_id: String,
    pub is_sender: bool,
    pub pieces_from: u32,
    // How many pieces they have, for the sender's "Wren is downloading · 41%".
    pub pieces: u32,
    pub relayed: bool,
}

impl Share {
    /// Ends every session on this file, now and later.
    pub fn stop(&self) {
        self.stop.send_replace(true);
    }

    /// Resolves once `stop` has been called.
    pub async fn stopped(&self) {
        let _ = self.stop.subscribe().wait_for(|s| *s).await;
    }

    /// Encrypts `plain` into `store` piece by piece and shares it from there.
    pub fn seed(plain: &Path, store: &Path, key: [u8; 32], sender: (String, EndpointId)) -> anyhow::Result<Arc<Self>> {
        use std::io::Read;
        let size = std::fs::metadata(plain)?.len();
        let count = crypt::piece_count(size) as u32;
        let mut input = File::open(plain)?;
        let file = File::options().read(true).write(true).create(true).truncate(true).open(store)?;
        let mut hashes = Vec::with_capacity(count as usize);
        let mut buf = vec![0u8; CHUNK];
        for i in 0..count {
            let len = plain_len(size, i);
            input.read_exact(&mut buf[..len])?;
            let sealed = crypt::seal(&key, i as u64, i + 1 == count, &buf[..len]);
            write_at(&file, &sealed, i as u64 * SEALED)?;
            hashes.push(Sha256::digest(&sealed).into());
        }
        let root = root_of(&hashes);
        std::fs::write(hashes_path(store), hashes.concat())?;
        let mut state = State { hashes: Some(Arc::new(hashes)), ..State::new(count) };
        state.set_have(vec![true; count as usize]);
        Ok(Self::new(root, key, size, sender, file, state))
    }

    /// A file to fetch, from what its link says. Picks up where an earlier run left off: whatever pieces are
    /// already in `store` and match the saved piece list count as had. `was_complete` (the sender's own copy, a
    /// finished download) skips re-hashing a file of the full size, which would read gigabytes on every launch;
    /// peers still check every piece they're sent.
    pub fn join(root: [u8; 32], key: [u8; 32], size: u64, sender: (String, EndpointId), store: &Path, was_complete: bool) -> anyhow::Result<Arc<Self>> {
        let file = File::options().read(true).write(true).create(true).truncate(false).open(store)?;
        let count = crypt::piece_count(size) as u32;
        let full = file.metadata().is_ok_and(|m| m.len() == size + count as u64 * TAG as u64);
        let share = Self::new(root, key, size, sender, file, State::new(count));
        *share.hashes_path.lock().unwrap_or_else(|p| p.into_inner()) = Some(hashes_path(store));
        if let Ok(saved) = std::fs::read(hashes_path(store))
            && share.accept_hashes(&saved)
        {
            match was_complete && full {
                true => share.state().set_have(vec![true; count as usize]),
                false => share.recheck(),
            }
        }
        Ok(share)
    }

    // Marks every stored piece that still matches its hash as had. Reads the whole file once.
    fn recheck(&self) {
        let Some(hashes) = self.hashes() else { return };
        let have: Vec<bool> = (0..self.count)
            .map(|i| {
                let mut buf = vec![0u8; plain_len(self.size, i) + TAG];
                read_at(&self.file, &mut buf, i as u64 * SEALED).is_ok() && Sha256::digest(&buf)[..] == hashes[i as usize][..]
            })
            .collect();
        self.state().set_have(have);
    }

    fn new(root: [u8; 32], key: [u8; 32], size: u64, sender: (String, EndpointId), file: File, state: State) -> Arc<Self> {
        let count = state.have.len() as u32;
        let (haves, _) = broadcast::channel(256);
        Arc::new(Self { root, key, size, count, sender, file, state: Mutex::new(state), changed: Notify::new(), haves, hashes_path: Mutex::default(), stop: tokio::sync::watch::Sender::new(false), received: AtomicU64::new(0), sent: AtomicU64::new(0) })
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn have(&self) -> Vec<bool> {
        self.state().have.clone()
    }

    pub fn complete(&self) -> bool {
        self.state().have_count == self.count
    }

    pub fn have_count(&self) -> u32 {
        self.state().have_count
    }

    pub fn peer_count(&self) -> usize {
        self.state().peers.len()
    }

    pub fn hashes(&self) -> Option<Arc<Vec<[u8; 32]>>> {
        self.state().hashes.clone()
    }

    /// Takes the piece list a peer sent if it matches the link's root.
    pub fn accept_hashes(&self, bytes: &[u8]) -> bool {
        if bytes.len() != self.count as usize * 32 {
            return false;
        }
        let hashes: Vec<[u8; 32]> = bytes.chunks(32).map(|h| h.try_into().expect("32-byte chunks")).collect();
        if root_of(&hashes) != self.root {
            return false;
        }
        if let Some(path) = &*self.hashes_path.lock().unwrap_or_else(|p| p.into_inner()) {
            let _ = std::fs::write(path, bytes);
        }
        self.state().hashes = Some(Arc::new(hashes));
        self.changed.notify_waiters();
        true
    }

    /// Resolves once the piece list is known, whoever it came from.
    pub async fn hashes_known(&self) {
        loop {
            let changed = self.changed.notified();
            tokio::pin!(changed);
            changed.as_mut().enable();
            if self.hashes().is_some() {
                return;
            }
            changed.await;
        }
    }

    /// Why fetching paused, if it has.
    pub fn trouble(&self) -> Option<String> {
        self.state().trouble.clone()
    }

    /// Fetches again after `trouble`.
    pub fn resume(&self) {
        self.state().trouble = None;
        self.changed.notify_waiters();
    }

    pub fn add_peer(&self, id: EndpointId, user_id: String, have: Vec<bool>) -> PeerKey {
        let is_sender = user_id == self.sender.0 && id == self.sender.1;
        let mut state = self.state();
        for (i, _) in have.iter().enumerate().filter(|(_, h)| **h) {
            let now = state.available[i] + 1;
            state.set_available(i, now);
        }
        if !is_sender && have.iter().all(|h| *h) {
            state.finished.insert(user_id.clone());
        }
        let key = state.next_peer;
        state.next_peer += 1;
        state.peers.insert(key, Peer { id, user_id, is_sender, have, pieces_from: 0, relayed: false });
        key
    }

    pub fn remove_peer(&self, peer: PeerKey) {
        let mut state = self.state();
        if let Some(gone) = state.peers.remove(&peer) {
            for (i, _) in gone.have.iter().enumerate().filter(|(_, h)| **h) {
                let now = state.available[i].saturating_sub(1);
                state.set_available(i, now);
            }
        }
        drop(state);
        self.changed.notify_waiters();
    }

    pub fn set_relayed(&self, peer: PeerKey, relayed: bool) {
        if let Some(p) = self.state().peers.get_mut(&peer) {
            p.relayed = relayed;
        }
    }

    pub fn peer_has(&self, peer: PeerKey, index: u32) {
        let mut state = self.state();
        let Some(had) = state.peers.get_mut(&peer).and_then(|p| p.have.get_mut(index as usize)) else { return };
        if *had {
            return;
        }
        *had = true;
        let now = state.available[index as usize] + 1;
        state.set_available(index as usize, now);
        if let Some(done) = state.peers.get(&peer).filter(|p| !p.is_sender && p.have.iter().all(|h| *h)).map(|p| p.user_id.clone()) {
            state.finished.insert(done);
        }
        drop(state);
        self.changed.notify_waiters();
    }

    pub fn connected_to(&self, id: EndpointId) -> bool {
        self.state().peers.values().any(|p| p.id == id)
    }

    /// Everyone but the sender who has had the whole file since it was opened.
    pub fn finished(&self) -> BTreeSet<String> {
        self.state().finished.clone()
    }

    /// Peers to name to a newcomer.
    pub fn known(&self) -> Vec<EndpointId> {
        self.state().peers.values().map(|p| p.id).collect()
    }

    pub fn peers(&self) -> Vec<PeerSummary> {
        self.state().peers.values().map(|p| PeerSummary { user_id: p.user_id.clone(), is_sender: p.is_sender, pieces_from: p.pieces_from, pieces: p.have.iter().filter(|h| **h).count() as u32, relayed: p.relayed }).collect()
    }

    /// The next piece to ask `peer` for, in flight until the answer drops. None when it has nothing this side
    /// still needs, or this side can't write it down.
    pub fn ask(&self, peer: PeerKey) -> Option<Asked<'_>> {
        let index = self.pick(peer)?;
        Some(Asked { share: self, index })
    }

    fn pick(&self, peer: PeerKey) -> Option<u32> {
        let mut state = self.state();
        if state.trouble.is_some() {
            return None;
        }
        let pick = {
            let state = &*state;
            let theirs = &state.peers.get(&peer)?.have;
            let ahead = state.playhead.map(|p| p..(p + STREAM_AHEAD).min(self.count)).into_iter().flatten();
            let streaming = ahead.map(|i| i as usize).find(|&i| !state.have[i] && theirs[i] && !state.inflight.contains(&(i as u32)));
            // Rarest first among what this peer has; pieces no one has sort first and are skipped by the range.
            streaming.or_else(|| state.wanted.range((1, 0)..).find(|&&(_, i)| theirs[i as usize]).map(|&(_, i)| i as usize))?
        };
        state.ask(pick);
        Some(pick as u32)
    }

    fn abandon(&self, index: u32) {
        let mut state = self.state();
        if !state.inflight.remove(&index) || state.have[index as usize] {
            return;
        }
        let at = state.available[index as usize];
        state.wanted.insert((at, index));
        drop(state);
        self.changed.notify_waiters();
    }

    /// Stores a piece from `peer` if it hashes to what the piece list says.
    pub fn store(&self, peer: PeerKey, index: u32, sealed: &[u8]) -> Result<(), Refused> {
        let hashes = self.hashes().ok_or(Refused::WrongPiece)?;
        let fits = hashes.get(index as usize).is_some_and(|h| h[..] == Sha256::digest(sealed)[..]);
        if !fits {
            return Err(Refused::WrongPiece);
        }
        if let Err(e) = write_at(&self.file, sealed, index as u64 * SEALED) {
            self.state().trouble = Some(if disk::is_full(&e) { "Your disk is full".into() } else { format!("Couldn't write to your disk: {e}") });
            return Err(Refused::Disk);
        }
        let mut state = self.state();
        state.inflight.remove(&index);
        let at = state.available[index as usize];
        state.wanted.remove(&(at, index));
        if !std::mem::replace(&mut state.have[index as usize], true) {
            state.have_count += 1;
        }
        if let Some(p) = state.peers.get_mut(&peer) {
            p.pieces_from += 1;
        }
        drop(state);
        self.received.fetch_add(sealed.len() as u64, Ordering::Relaxed);
        let _ = self.haves.send(index);
        self.changed.notify_waiters();
        Ok(())
    }

    /// A sealed piece this side has, for a peer that asked.
    pub fn sealed(&self, index: u32) -> Option<Vec<u8>> {
        if !*self.state().have.get(index as usize)? {
            return None;
        }
        let mut buf = vec![0u8; plain_len(self.size, index) + TAG];
        read_at(&self.file, &mut buf, index as u64 * SEALED).ok()?;
        Some(buf)
    }

    /// The plain bytes of piece `index`, fetched first if they aren't here yet: how a player reads ahead of the
    /// download. GAP: the video player doesn't read through this yet, so a Waffle P2P video plays once saved.
    #[cfg(test)]
    pub async fn read_plain(&self, index: u32) -> anyhow::Result<Vec<u8>> {
        anyhow::ensure!(index < self.count, "no piece {index}");
        self.state().playhead = Some(index);
        self.changed.notify_waiters();
        let sealed = loop {
            let changed = self.changed.notified();
            tokio::pin!(changed);
            changed.as_mut().enable();
            if let Some(sealed) = self.sealed(index) {
                break sealed;
            }
            changed.await;
        };
        crypt::open(&self.key, index as u64, index + 1 == self.count, &sealed).ok_or_else(|| anyhow::anyhow!("piece {index} doesn't open"))
    }

    /// Writes the whole file, decrypted, to `to`. Blocking: the file can be gigabytes.
    pub fn decrypt_to(&self, to: &Path) -> anyhow::Result<()> {
        use std::io::Write;
        let mut out = std::io::BufWriter::new(File::create(to)?);
        for i in 0..self.count {
            let sealed = self.sealed(i).ok_or_else(|| anyhow::anyhow!("piece {i} is missing"))?;
            let plain = crypt::open(&self.key, i as u64, i + 1 == self.count, &sealed).ok_or_else(|| anyhow::anyhow!("piece {i} doesn't open"))?;
            out.write_all(&plain)?;
        }
        out.flush()?;
        Ok(())
    }

    #[cfg(test)]
    pub async fn wait_complete(&self) {
        loop {
            let changed = self.changed.notified();
            tokio::pin!(changed);
            changed.as_mut().enable();
            if self.complete() {
                return;
            }
            changed.await;
        }
    }
}

impl State {
    fn new(count: u32) -> Self {
        let mut state = Self { available: vec![0; count as usize], ..Default::default() };
        state.set_have(vec![false; count as usize]);
        state
    }

    // Replaces what's had wholesale (a fresh share, a recheck) and rebuilds what's wanted from it.
    fn set_have(&mut self, have: Vec<bool>) {
        self.have_count = have.iter().filter(|h| **h).count() as u32;
        self.wanted = have.iter().enumerate().filter(|&(i, h)| !h && !self.inflight.contains(&(i as u32))).map(|(i, _)| (self.available[i], i as u32)).collect();
        self.have = have;
    }

    // Moves piece `i` to its new place in the rarity order, if it's still wanted.
    fn set_available(&mut self, i: usize, to: u32) {
        if self.wanted.remove(&(self.available[i], i as u32)) {
            self.wanted.insert((to, i as u32));
        }
        self.available[i] = to;
    }

    fn ask(&mut self, i: usize) {
        self.wanted.remove(&(self.available[i], i as u32));
        self.inflight.insert(i as u32);
    }
}

fn hashes_path(store: &Path) -> std::path::PathBuf {
    store.with_extension("hashes")
}

fn plain_len(size: u64, index: u32) -> usize {
    (size - index as u64 * CHUNK as u64).min(CHUNK as u64) as usize
}

#[cfg(unix)]
fn write_at(file: &File, buf: &[u8], at: u64) -> std::io::Result<()> {
    std::os::unix::fs::FileExt::write_all_at(file, buf, at)
}

#[cfg(unix)]
fn read_at(file: &File, buf: &mut [u8], at: u64) -> std::io::Result<()> {
    std::os::unix::fs::FileExt::read_exact_at(file, buf, at)
}

#[cfg(windows)]
fn write_at(file: &File, mut buf: &[u8], mut at: u64) -> std::io::Result<()> {
    while !buf.is_empty() {
        let n = std::os::windows::fs::FileExt::seek_write(file, buf, at)?;
        (buf, at) = (&buf[n..], at + n as u64);
    }
    Ok(())
}

#[cfg(windows)]
fn read_at(file: &File, mut buf: &mut [u8], mut at: u64) -> std::io::Result<()> {
    while !buf.is_empty() {
        let n = std::os::windows::fs::FileExt::seek_read(file, buf, at)?;
        anyhow_eof(n)?;
        (buf, at) = (&mut buf[n..], at + n as u64);
    }
    Ok(())
}

#[cfg(windows)]
fn anyhow_eof(n: usize) -> std::io::Result<()> {
    if n == 0 { Err(std::io::ErrorKind::UnexpectedEof.into()) } else { Ok(()) }
}

#[cfg(test)]
mod tests {
    use iroh::SecretKey;

    use super::*;

    #[test]
    fn the_rarest_piece_a_peer_has_comes_first() {
        let dir = std::env::temp_dir().join(format!("waffle-p2p-pick-{:x}", rand::random::<u64>()));
        std::fs::create_dir_all(&dir).unwrap();
        let sender = SecretKey::generate().public();
        let share = Share::join([0; 32], [1; 32], 3 * CHUNK as u64, ("kiwi".into(), sender), &dir.join("f.bin"), false).unwrap();
        let all = share.add_peer(SecretKey::generate().public(), "wren".into(), vec![true, true, true]);
        let first = share.add_peer(SecretKey::generate().public(), "moss".into(), vec![true, false, false]);
        // Piece 0 is on two peers, 1 and 2 on one each: the full peer is asked for a rare one.
        let rare = share.pick(all).unwrap();
        assert_ne!(rare, 0);
        assert_eq!(share.pick(first), Some(0));
        assert_eq!(share.pick(first), None, "piece 0 is already asked for");
        share.abandon(0);
        assert_eq!(share.pick(first), Some(0), "an abandoned piece is wanted again");
        share.remove_peer(all);
        assert_eq!(share.peer_count(), 1);
        assert!(!share.complete() && share.have_count() == 0);
        let _ = std::fs::remove_dir_all(dir);
    }

    // A share of two sealed pieces with none of them here yet, and those pieces.
    fn two_pieces(dir: &Path) -> (Arc<Share>, Vec<Vec<u8>>) {
        std::fs::create_dir_all(dir).unwrap();
        let sender = SecretKey::generate().public();
        let plain = vec![7u8; CHUNK + 10];
        let pieces = crypt::seal_all(&[1; 32], &plain);
        let share = Share::join(crypt::root(&pieces), [1; 32], plain.len() as u64, ("kiwi".into(), sender), &dir.join("f.bin"), false).unwrap();
        let list: Vec<u8> = pieces.iter().flat_map(|p| Sha256::digest(p).to_vec()).collect();
        assert!(share.accept_hashes(&list));
        (share, pieces)
    }

    #[test]
    fn a_request_cut_short_is_wanted_again_and_a_stored_one_isnt() {
        let dir = std::env::temp_dir().join(format!("waffle-p2p-asked-{:x}", rand::random::<u64>()));
        let (share, pieces) = two_pieces(&dir);
        let peer = share.add_peer(SecretKey::generate().public(), "wren".into(), vec![true, true]);
        let first = share.ask(peer).unwrap();
        let second = share.ask(peer).unwrap();
        assert!(share.ask(peer).is_none(), "both are in flight");
        assert_eq!(share.store(peer, first.index, &pieces[first.index as usize]), Ok(()));
        assert_eq!(share.store(peer, second.index, b"junk"), Err(Refused::WrongPiece));
        let left = second.index;
        drop((first, second));
        assert_eq!(share.ask(peer).map(|a| a.index), Some(left));
        assert_eq!(share.have_count(), 1);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_failed_write_pauses_fetching_and_blames_no_one() {
        let dir = std::env::temp_dir().join(format!("waffle-p2p-disk-{:x}", rand::random::<u64>()));
        let (mut share, pieces) = two_pieces(&dir);
        // Opened for reading only, so every write is refused.
        Arc::get_mut(&mut share).unwrap().file = File::open(dir.join("f.bin")).unwrap();
        let peer = share.add_peer(SecretKey::generate().public(), "wren".into(), vec![true, true]);
        let asked = share.ask(peer).unwrap();
        assert_eq!(share.store(peer, asked.index, &pieces[asked.index as usize]), Err(Refused::Disk));
        drop(asked);
        assert!(share.trouble().is_some() && share.ask(peer).is_none() && share.have_count() == 0);
        Arc::get_mut(&mut share).unwrap().file = File::options().write(true).read(true).open(dir.join("f.bin")).unwrap();
        share.resume();
        for _ in 0..2 {
            let asked = share.ask(peer).unwrap();
            assert_eq!(share.store(peer, asked.index, &pieces[asked.index as usize]), Ok(()));
        }
        assert!(share.complete() && share.trouble().is_none());
        let _ = std::fs::remove_dir_all(dir);
    }
}
