// The app's side of Waffle P2P: a Transfer entity per file, which ticks its own card while it moves so progress
// never redraws the chat around it. Each file you share gets its own endpoint and key, so your links can't be tied
// together, and once you stop sharing one, its link no longer finds you. Downloads go through one endpoint made
// fresh each run.
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use futures::{FutureExt, future::Shared};
use gpui_kit::{App, AppContext, Context, Entity, Global, Task, WeakEntity};
use iroh::{EndpointId, SecretKey};
use sha2::{Digest, Sha256};

use super::{
    disk::{self, Record, Role},
    manifest::{Manifest, VideoShape},
    node::{self, Node, Reach},
    swarm::{PeerSummary, Share},
};
use crate::Waffle;

mod keep;
pub use keep::{Own, Place};

const TICK: Duration = Duration::from_millis(300);
// A finished file with no one on it rarely changes: its card checks in less often.
const IDLE_TICK: Duration = Duration::from_secs(2);

type NodeTask = Shared<Task<Result<Arc<Node>, String>>>;
// A share being opened over its cache file, or sealed into it, on the endpoint it'll go through.
type Opened = Result<(Arc<Node>, Arc<Share>), String>;

/// Which endpoint a file goes through.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NodeKey {
    // Every download, under a key made fresh each run.
    Receiving,
    // A file shared before shares had their own keys: the install's old key, so its link still works.
    Legacy,
    // A file this side shares, under its own key.
    Sending([u8; 32]),
}

#[derive(Default)]
pub struct P2p {
    // lint-allow(unbounded-growth): one per file this install is sharing, plus one for downloads; a stopped share's goes
    nodes: HashMap<NodeKey, NodeTask>,
    restored: bool,
    // Bytes the cache holds, measured off the main thread for the settings page; None once something changed.
    used: Option<u64>,
    measuring: bool,
    // Keyed by the whole link (`slot`), so a link that reuses a real file's id with another key or sender gets
    // its own card instead of taking over the real one.
    // lint-allow(unbounded-growth): one per Waffle P2P link drawn this session; each holds a few hundred bytes until a download starts
    transfers: HashMap<[u8; 32], Entity<Transfer>>,
}

impl Global for P2p {}

#[derive(Clone, Debug, PartialEq)]
pub enum Phase {
    // Someone else's file, not asked for yet.
    Offered,
    Fetching,
    Saving,
    Saved(PathBuf),
    // This side's own file, ready for others.
    Sharing,
    // This side's own file, no longer shared.
    Stopped,
    Failed(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Face {
    pub name: String,
    pub avatar: String,
    pub proven: bool,
}

pub struct Transfer {
    pub manifest: Manifest,
    pub role: Role,
    pub phase: Phase,
    pub have: u32,
    pub peers: Vec<PeerSummary>,
    // Who's sharing it, as the card draws them: the sender's face is proven, the rest are what peers claim.
    pub faces: Vec<Face>,
    pub sender_name: String,
    // The channel it was posted in, for the card's "in this group" choice; empty for your own shares.
    pub channel: String,
    pub place: Place,
    // A DM's other person, by name: "Waiting for Wren".
    pub who: String,
    // Your own share's rules; unused when receiving.
    pub own: Own,
    // Contribute without Download: shared from the cache, never saved to Downloads.
    pub share_only: bool,
    node_key: NodeKey,
    share: Option<Arc<Share>>,
    node: Option<Arc<Node>>,
    pub(super) waffle: WeakEntity<Waffle>,
    ticker: Option<Task<()>>,
    // The decrypt into Downloads while Saving; dropping the card cancels it.
    saving: Option<Task<()>>,
    // The cache making room before a fetch.
    fetching: Option<Task<()>>,
    // The share being opened, and what takes it up once it is: dropping `attaching` cancels that.
    opening: Option<Shared<Task<Opened>>>,
    attaching: Option<Task<()>>,
    // The cached copy being deleted after a stop: starting again waits for it, or it'd delete the new one.
    clearing: Option<Shared<Task<()>>>,
    pub down: super::rate::Rate,
    pub up: super::rate::Rate,
    // How fast each person is sending to this side, by user id; only the people connected now.
    pub from: HashMap<String, super::rate::Rate>,
}

/// The transfers map's key for a link: every field that decides where it's fetched from and how it opens.
pub fn slot(manifest: &Manifest) -> [u8; 32] {
    let mut hash = Sha256::new();
    for part in [&manifest.root[..], &manifest.key, &manifest.sender_node, manifest.sender_id.as_bytes()] {
        hash.update((part.len() as u32).to_le_bytes());
        hash.update(part);
    }
    hash.finalize().into()
}

/// The endpoint for `key`, binding it on first use. Binding announces it through n0's address lookup, so it
/// happens only once there's something to share or download.
fn node(key: NodeKey, user_id: String, cx: &mut App) -> NodeTask {
    if let Some(task) = cx.default_global::<P2p>().nodes.get(&key) {
        return task.clone();
    }
    let bound = crate::discord::runtime().spawn(async move {
        let secret = match key {
            NodeKey::Receiving => SecretKey::generate(),
            NodeKey::Legacy => disk::identity().map_err(|e| e.to_string())?,
            NodeKey::Sending(bytes) => SecretKey::from_bytes(&bytes),
        };
        Node::bind(secret, user_id, Reach::Internet).await.map_err(|e| e.to_string())
    });
    let task = cx.background_spawn(async move { bound.await.map_err(|e| e.to_string())? }).shared();
    cx.default_global::<P2p>().nodes.insert(key, task.clone());
    task
}

/// The card's entity for a link: the transfer already running for it, or a new one offering it.
pub fn transfer_for(manifest: &Manifest, channel: &str, waffle: WeakEntity<Waffle>, cx: &mut App) -> Entity<Transfer> {
    let found = cx.default_global::<P2p>().transfers.get(&slot(manifest)).cloned();
    if let Some(transfer) = found {
        // Restored from a record that didn't keep its channel.
        if transfer.read(cx).channel.is_empty() {
            transfer.update(cx, |t, cx| t.post_in(channel, cx));
        }
        return transfer;
    }
    let Some(app) = waffle.upgrade() else { return cx.new(|_| Transfer::new(manifest.clone(), Role::Receiving, Phase::Offered, NodeKey::Receiving, waffle)) };
    let sender_name = app.read(cx).user_name(&manifest.sender_id, cx);
    // Your own share with no record left (stopped by an older Waffle): yours, and not shared.
    let mine = app.read(cx).me.as_ref().is_some_and(|m| m.id == manifest.sender_id);
    let (role, phase, key) = match mine {
        true => (Role::Sending, Phase::Stopped, NodeKey::Legacy),
        false => (Role::Receiving, Phase::Offered, NodeKey::Receiving),
    };
    let transfer = cx.new(|cx| {
        let mut t = Transfer { sender_name, ..Transfer::new(manifest.clone(), role, phase, key, waffle) };
        t.post_in(channel, cx);
        t
    });
    cx.default_global::<P2p>().transfers.insert(slot(manifest), transfer.clone());
    transfer
}

/// The transfer for `manifest` if one is running or drawn this session.
pub fn existing(manifest: &Manifest, cx: &App) -> Option<Entity<Transfer>> {
    cx.try_global::<P2p>()?.transfers.get(&slot(manifest)).cloned()
}

/// Picks up every share an earlier run left in the cache: the sender's own files go back to being shared,
/// downloads resume. Reads the cache off the main thread, and binds endpoints only if there is something to pick up.
pub fn restore(user_id: String, waffle: WeakEntity<Waffle>, cx: &mut App) {
    // Once per run: a reconnect's second Ready finds it done.
    if std::mem::replace(&mut cx.default_global::<P2p>().restored, true) {
        return;
    }
    let records = cx.background_spawn(async {
        if let Some(dir) = disk::dir() {
            disk::sweep_once(&dir);
        }
        disk::records_cached()
    });
    cx.spawn(async move |cx| {
        let records = records.await;
        cx.update(|cx| {
            let now = disk::now();
            for (record, cached) in records {
                let key = match (record.role, record.secret) {
                    (Role::Sending, Some(secret)) => NodeKey::Sending(secret),
                    (Role::Sending, None) => NodeKey::Legacy,
                    (Role::Receiving, _) => NodeKey::Receiving,
                };
                let ended = record.stopped || record.own.over(now);
                let phase = match (&record.role, &record.saved_to) {
                    (Role::Sending, _) if ended => Phase::Stopped,
                    (Role::Sending, _) => Phase::Sharing,
                    (Role::Receiving, Some(path)) => Phase::Saved(path.clone()),
                    (Role::Receiving, None) if record.share_only && record.complete => Phase::Sharing,
                    (Role::Receiving, None) => Phase::Fetching,
                };
                let was_complete = record.complete || record.role == Role::Sending;
                let idle = phase == Phase::Stopped || !cached;
                let transfer = cx.new(|cx| {
                    let mut t = Transfer { share_only: record.share_only, own: record.own.clone(), ..Transfer::new(record.manifest.clone(), record.role, phase, key, waffle.clone()) };
                    t.post_in(&record.channel, cx);
                    t
                });
                cx.default_global::<P2p>().transfers.insert(slot(&record.manifest), transfer.clone());
                // Stopped, or saved with its copy dropped: nothing to share, so no endpoint.
                if idle {
                    transfer.update(cx, |t, cx| if ended { t.record(cx) });
                    continue;
                }
                let node = node(key, user_id.clone(), cx);
                transfer.update(cx, |t, cx| t.attach(node, was_complete, cx));
            }
        });
    })
    // lint-allow(detached-task): one read of the cache folder, then it ends
    .detach();
}

/// Starts sharing `path` from this computer as `name`, under a key of its own; `posted` gets the link once the
/// encrypted copy is ready.
pub fn send(path: PathBuf, name: String, me: String, channel: String, waffle: WeakEntity<Waffle>, posted: impl FnOnce(Manifest, &mut App) + 'static, cx: &mut App) {
    let secret = SecretKey::generate().to_bytes();
    let key_of_node = NodeKey::Sending(secret);
    let node = node(key_of_node, me.clone(), cx);
    let (source, shown) = (path.clone(), name.clone());
    cx.spawn(async move |cx| {
        let made = async {
            let node = node.await?;
            let key: [u8; 32] = rand::random();
            let sender = (me.clone(), node.id());
            let seeded = cx.background_spawn(async move { seed(&path, name, key, sender, None) }).await.map_err(|e| disk::why(&e))?;
            Ok::<_, String>((node, seeded))
        };
        let result = made.await;
        cx.update(|cx| match result {
            Ok((node, (share, manifest))) => {
                node.add(share.clone());
                let transfer = cx.new(|_| Transfer::new(manifest.clone(), Role::Sending, Phase::Sharing, key_of_node, waffle.clone()));
                transfer.update(cx, |t, cx| {
                    t.post_in(&channel, cx);
                    t.own = Own::new(t.place, t.own.members.clone(), Some(source));
                    (t.share, t.node) = (Some(share), Some(node));
                    t.record(cx);
                    t.start_ticking(cx);
                });
                cx.default_global::<P2p>().transfers.insert(slot(&manifest), transfer);
                posted(manifest, cx);
            }
            Err(error) => {
                close_node(key_of_node, None, cx);
                waffle.update(cx, |this, cx| this.show_toast(format!("Couldn't share {shown}: {error}"), cx)).ok();
            }
        });
    })
    // lint-allow(detached-task): one encryption and one post, then it ends
    .detach();
}

// Unbinds a share's own endpoint, so its link stops reaching this computer. The download and legacy endpoints are
// shared by many files and stay.
fn close_node(key: NodeKey, node: Option<Arc<Node>>, cx: &mut App) {
    let NodeKey::Sending(_) = key else { return };
    let task = cx.default_global::<P2p>().nodes.remove(&key);
    crate::discord::runtime().spawn(async move {
        let node = match node {
            Some(node) => Some(node),
            None => match task {
                Some(task) => task.await.ok(),
                None => None,
            },
        };
        if let Some(node) = node {
            node.close().await;
        }
    });
}

// Seals `path` into the cache. `expected` is the root an earlier link names: a file that no longer seals to it is
// refused, since that link couldn't open it.
fn seed(path: &Path, name: String, key: [u8; 32], sender: (String, EndpointId), expected: Option<[u8; 32]>) -> anyhow::Result<(Arc<Share>, Manifest)> {
    let dir = disk::dir().ok_or_else(|| anyhow::anyhow!("no data folder"))?;
    std::fs::create_dir_all(&dir)?;
    // Sealed under a temporary name, then renamed to its id once the root is known.
    let temp = disk::Sealing::new(&dir);
    let share = Share::seed(path, &temp.0, key, sender.clone())?;
    anyhow::ensure!(expected.is_none_or(|root| root == share.root), "The original file changed. Share it again from a new message.");
    let store = disk::store(&share.root).ok_or_else(|| anyhow::anyhow!("no data folder"))?;
    std::fs::rename(temp.0.with_extension("hashes"), store.with_extension("hashes"))?;
    std::fs::rename(&temp.0, &store)?;
    let manifest = Manifest {
        mime: mime_of(&name).into(),
        name,
        size: share.size,
        root: share.root,
        key,
        sender_id: sender.0.clone(),
        sender_node: *sender.1.as_bytes(),
        video: video_shape(path),
    };
    // Reopened at its final path so the piece list saves beside it; just sealed, so it's whole.
    let share = Share::join(share.root, key, share.size, sender, &store, true)?;
    Ok((share, manifest))
}

// The video's length and size for the card, read from the file itself.
#[cfg(target_os = "macos")]
fn video_shape(path: &Path) -> Option<VideoShape> {
    if crate::attachments::FileKind::of(path) != crate::attachments::FileKind::Video {
        return None;
    }
    let probe = crate::attachments::transcode::probe(path).ok()?;
    Some(VideoShape { secs: probe.secs, width: probe.width, height: probe.height })
}

// GAP: Windows has no video probe yet (it's AVFoundation), so its videos post without a shape.
#[cfg(not(target_os = "macos"))]
fn video_shape(_: &Path) -> Option<VideoShape> {
    None
}

fn mime_of(name: &str) -> &'static str {
    let ext = Path::new(name).extension().and_then(|e| e.to_str()).map(str::to_lowercase);
    match ext.as_deref() {
        Some("mp4" | "m4v") => "video/mp4",
        Some("mov") => "video/quicktime",
        Some("webm") => "video/webm",
        Some("mkv") => "video/x-matroska",
        Some("avi") => "video/x-msvideo",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("heic") => "image/heic",
        Some("zip") => "application/zip",
        Some("pdf") => "application/pdf",
        _ => "application/octet-stream",
    }
}

// The cache's files to drop so `arriving` (a file's root and size) fits under `limit`, already deleted from disk; None when they
// can't fit. Files being downloaded, the ones in `keep` and your own shares stay.
fn evict(keep: Vec<[u8; 32]>, arriving: Option<([u8; 32], u64)>, limit: u64, cx: &mut App) -> Task<Option<Vec<String>>> {
    cx.background_spawn(async move {
        let held = disk::usage(&keep);
        let incoming = arriving.map_or(0, |(root, size)| super::cache::still_to_come(&held, &disk::id(&root), size));
        let evict = super::cache::make_room(&held, incoming, limit)?;
        let own: Vec<String> = disk::records().into_iter().filter(|r| r.role == Role::Sending).map(|r| disk::id(&r.manifest.root)).collect();
        for id in &evict {
            match own.contains(id) {
                true => disk::drop_copy(id),
                false => disk::remove(id),
            }
        }
        Some(evict)
    })
}

// Every running transfer whose cached file was evicted stops sharing it.
fn stop_evicted(ids: &[String], cx: &mut App) {
    let Some(p2p) = cx.try_global::<P2p>() else { return };
    // Your own stopped shares lose only their copy; Share Again seals it afresh.
    let gone: Vec<Entity<Transfer>> = p2p.transfers.values().filter(|t| !t.read(cx).is_sender() && ids.contains(&disk::id(&t.read(cx).manifest.root))).cloned().collect();
    for transfer in gone {
        transfer.update(cx, |t, cx| t.stop_contributing(cx));
    }
}

// The roots of every download in progress, which eviction must leave alone.
fn downloading(cx: &App) -> Vec<[u8; 32]> {
    cx.try_global::<P2p>().map(|p| p.transfers.values().map(|t| t.read(cx)).filter(|t| t.phase == Phase::Fetching).map(|t| t.manifest.root).collect()).unwrap_or_default()
}

/// Bytes the cache holds, measured off the main thread. None until the first measurement lands, which calls
/// `measured` so the page showing it can redraw.
pub fn cache_used(measured: impl FnOnce(&mut App) + 'static, cx: &mut App) -> Option<u64> {
    let p2p = cx.default_global::<P2p>();
    if p2p.used.is_some() || p2p.measuring {
        return p2p.used;
    }
    p2p.measuring = true;
    let measuring = cx.background_spawn(async { disk::usage(&[]).iter().map(|e| e.bytes).sum::<u64>() });
    cx.spawn(async move |cx| {
        let used = measuring.await;
        cx.update(|cx| {
            let p2p = cx.default_global::<P2p>();
            (p2p.used, p2p.measuring) = (Some(used), false);
            measured(cx);
        });
    })
    // lint-allow(detached-task): one pass over the cache folder, then it ends
    .detach();
    None
}

// The cache changed: the settings page measures it again when next drawn.
fn forget_usage(cx: &mut App) {
    cx.default_global::<P2p>().used = None;
}

/// Shrinks the cache to `limit` now, as when its size setting is lowered.
pub fn trim(limit: u64, cx: &mut App) {
    let task = evict(downloading(cx), None, limit, cx);
    cx.spawn(async move |cx| {
        if let Some(ids) = task.await {
            cx.update(|cx| {
                stop_evicted(&ids, cx);
                forget_usage(cx);
            });
        }
    })
    // lint-allow(detached-task): one pass over the cache folder, then it ends
    .detach();
}

impl Transfer {
    pub(crate) fn new(manifest: Manifest, role: Role, phase: Phase, node_key: NodeKey, waffle: WeakEntity<Waffle>) -> Self {
        Self {
            manifest,
            role,
            phase,
            have: 0,
            peers: Vec::new(),
            faces: Vec::new(),
            sender_name: String::new(),
            channel: String::new(),
            place: Place::Server,
            who: String::new(),
            own: Own::default(),
            share_only: false,
            node_key,
            share: None,
            node: None,
            waffle,
            ticker: None,
            saving: None,
            fetching: None,
            opening: None,
            attaching: None,
            clearing: None,
            down: Default::default(),
            up: Default::default(),
            from: HashMap::new(),
        }
    }

    pub fn count(&self) -> u32 {
        super::crypt::piece_count(self.manifest.size) as u32
    }

    pub fn is_sender(&self) -> bool {
        self.role == Role::Sending
    }

    /// Saves it to Downloads: fetching it first, or straight away when it's already here to share on.
    pub fn download(&mut self, user_id: String, cache_limit: u64, cx: &mut Context<Self>) {
        // Try again: picks up what's open, or starts over.
        if matches!(self.phase, Phase::Failed(_)) {
            return match self.share.clone() {
                Some(share) => self.resume(&share, cx),
                None => self.fetch(user_id, cache_limit, self.share_only, cx),
            };
        }
        if self.share_only {
            self.share_only = false;
            self.record(cx);
            if self.complete() {
                return self.save(cx);
            }
            return cx.notify();
        }
        self.fetch(user_id, cache_limit, false, cx);
    }

    // Carries on after a failed write or a failed save, with every piece already here.
    fn resume(&mut self, share: &Share, cx: &mut Context<Self>) {
        share.resume();
        self.have = share.have_count();
        if self.complete() && !self.share_only {
            self.save(cx);
        } else {
            self.phase = Phase::Fetching;
            self.record(cx);
        }
        self.start_ticking(cx);
        cx.notify();
    }

    /// Fetches it into the cache to share on, without saving it anywhere.
    pub fn contribute(&mut self, user_id: String, cache_limit: u64, cx: &mut Context<Self>) {
        self.fetch(user_id, cache_limit, true, cx);
    }

    /// Whether this side is sharing it (or about to): what the card's Contribute shows.
    pub fn contributing(&self) -> bool {
        self.share.is_some() || self.phase == Phase::Fetching
    }

    /// Stops sharing it and drops the cached copy; a file saved to Downloads stays there. A download in progress
    /// is cancelled, and your own file's link stops reaching this computer.
    pub fn stop_contributing(&mut self, cx: &mut Context<Self>) {
        if let (Some(node), Some(share)) = (&self.node, &self.share) {
            node.remove(&share.root);
        }
        if self.is_sender() {
            close_node(self.node_key, self.node.clone(), cx);
        }
        (self.share, self.node, self.ticker, self.saving, self.fetching, self.share_only) = (None, None, None, None, None, false);
        self.attaching = None;
        let id = disk::id(&self.manifest.root);
        let (opening, before) = (self.opening.take(), self.clearing.take());
        let clearing = cx
            .background_spawn(async move {
                // Opening creates the file, so what's still being opened is deleted only after.
                if let Some(opening) = opening {
                    drop(opening.await);
                }
                if let Some(before) = before {
                    before.await;
                }
                disk::remove(&id);
            })
            .shared();
        self.clearing = Some(clearing.clone());
        // lint-allow(detached-task): deletes three files, then it ends
        cx.background_spawn(clearing).detach();
        forget_usage(cx);
        (self.have, self.peers, self.faces) = (0, Vec::new(), Vec::new());
        self.phase = match &self.phase {
            Phase::Saved(path) => Phase::Saved(path.clone()),
            _ if self.is_sender() => Phase::Stopped,
            _ => Phase::Offered,
        };
        cx.notify();
    }

    fn complete(&self) -> bool {
        self.have == self.count()
    }

    // Saves what this file is to the cache folder, off the main thread.
    fn record(&self, cx: &mut Context<Self>) {
        let saved_to = match &self.phase {
            Phase::Saved(path) => Some(path.clone()),
            _ => None,
        };
        let secret = match self.node_key {
            NodeKey::Sending(secret) => Some(secret),
            NodeKey::Receiving | NodeKey::Legacy => None,
        };
        let complete = self.complete() || self.is_sender();
        let (channel, place, own, stopped) = (self.channel.clone(), self.place, self.own.clone(), self.phase == Phase::Stopped);
        let record = Record { manifest: self.manifest.clone(), role: self.role, last_used: disk::now(), saved_to, share_only: self.share_only, complete, secret, channel, place, own, stopped };
        // lint-allow(detached-task): one small file write, then it ends
        cx.background_spawn(async move { disk::save(&record) }).detach();
        forget_usage(cx);
    }

    // Starts fetching once the cache has made room, off the main thread.
    fn fetch(&mut self, user_id: String, cache_limit: u64, share_only: bool, cx: &mut Context<Self>) {
        if !matches!(self.phase, Phase::Offered | Phase::Failed(_)) && !matches!(self.phase, Phase::Saved(_) if self.share.is_none()) {
            return;
        }
        self.share_only = share_only;
        // A file already saved fetches again only to share on; its card stays Saved.
        if !matches!(self.phase, Phase::Saved(_)) {
            self.phase = Phase::Fetching;
        }
        cx.notify();
        let root = self.manifest.root;
        let size = self.manifest.size;
        let clearing = self.clearing.clone();
        self.fetching = Some(cx.spawn(async move |this, cx| {
            if let Some(clearing) = clearing {
                clearing.await;
            }
            let room = cx.update(|cx| {
                let mut keep = downloading(cx);
                keep.push(root);
                evict(keep, Some((root, size)), cache_limit, cx)
            });
            let room = room.await;
            if let Some(ids) = &room {
                cx.update(|cx| stop_evicted(ids, cx));
            }
            this.update(cx, |this, cx| {
                this.fetching = None;
                if room.is_none() {
                    this.phase = Phase::Failed("It's bigger than your Waffle P2P cache.".into());
                    return cx.notify();
                }
                this.record(cx);
                let node = node(NodeKey::Receiving, user_id, cx);
                this.attach(node, false, cx);
                cx.notify();
            })
            .ok();
        }));
    }

    // Opens the share over the cache file and joins the swarm through the sender, then keeps looking while
    // it's incomplete.
    fn attach(&mut self, node: NodeTask, was_complete: bool, cx: &mut Context<Self>) {
        let manifest = self.manifest.clone();
        let Some(store) = disk::store(&manifest.root) else { return };
        let opening = cx.background_spawn(async move {
            let node = node.await?;
            let sender_node = EndpointId::from_bytes(&manifest.sender_node).map_err(|e| e.to_string())?;
            let share = Share::join(manifest.root, manifest.key, manifest.size, (manifest.sender_id.clone(), sender_node), &store, was_complete).map_err(|e| disk::why(&e))?;
            Ok((node, share))
        });
        self.take_up(opening, false, cx);
    }

    // Shares what `opening` opens once it has, unless this side stops first. `record` saves the outcome.
    fn take_up(&mut self, opening: Task<Opened>, record: bool, cx: &mut Context<Self>) {
        let opening = opening.shared();
        self.opening = Some(opening.clone());
        self.attaching = Some(cx.spawn(async move |this, cx| {
            let result = opening.await;
            this.update(cx, |this, cx| {
                (this.opening, this.attaching) = (None, None);
                match result {
                    Ok((node, share)) => {
                        node.add(share.clone());
                        if !share.complete() {
                            // A sender who's away isn't fatal: it keeps trying, and peers who know this side can still come.
                            crate::discord::runtime().spawn(node::seek(node.clone(), share.clone(), node::REDIAL));
                        }
                        (this.share, this.node) = (Some(share), Some(node));
                        this.start_ticking(cx);
                    }
                    Err(error) => this.phase = Phase::Failed(error),
                }
                if record {
                    this.record(cx);
                }
                cx.notify();
            })
            .ok();
        }));
    }

    fn start_ticking(&mut self, cx: &mut Context<Self>) {
        self.ticker = Some(cx.spawn(async move |this, cx| {
            let mut wait = TICK;
            loop {
                cx.background_executor().timer(wait).await;
                let Ok(idle) = this.update(cx, |this, cx| this.tick(cx)) else { return };
                wait = if idle { IDLE_TICK } else { TICK };
            }
        }));
    }

    // Catches the card up with the share; true when nothing is moving.
    fn tick(&mut self, cx: &mut Context<Self>) -> bool {
        if self.check_keep(cx) {
            return true;
        }
        let Some(share) = &self.share else { return true };
        if let Some(why) = share.trouble() {
            match &self.phase {
                Phase::Fetching => {
                    self.phase = Phase::Failed(why);
                    cx.notify();
                    return true;
                }
                // Already in Downloads: the copy being fetched only to share on isn't worth a full disk.
                Phase::Saved(_) => {
                    self.stop_contributing(cx);
                    return true;
                }
                _ => {}
            }
        }
        let have = share.have_count();
        let peers = share.peers();
        let idle = have == self.count() && peers.is_empty();
        let now = std::time::Instant::now();
        let down = self.down.sample(share.received.load(std::sync::atomic::Ordering::Relaxed), now);
        let up = self.up.sample(share.sent.load(std::sync::atomic::Ordering::Relaxed), now);
        self.from.retain(|id, _| peers.iter().any(|p| &p.user_id == id));
        // Every rate samples, so not `any`, which stops at the first change.
        let from = peers.iter().filter(|p| self.from.entry(p.user_id.clone()).or_default().sample(p.pieces_from as u64 * super::swarm::SEALED, now)).count() > 0;
        let (down, up) = (down || from, up);
        let finished = self.phase == Phase::Fetching && have == self.count();
        if have == self.have && peers == self.peers && !finished {
            if down || up {
                cx.notify();
            }
            return idle && self.up.label().is_none();
        }
        self.faces = self.waffle.upgrade().map_or_else(Vec::new, |waffle| {
            let waffle = waffle.read(cx);
            peers.iter().map(|p| Face { name: waffle.user_name(&p.user_id, cx), avatar: waffle.user_avatar(&p.user_id, cx), proven: p.is_sender }).collect()
        });
        (self.have, self.peers) = (have, peers);
        if finished {
            match self.share_only {
                true => {
                    self.phase = Phase::Sharing;
                    self.record(cx);
                }
                false => self.save(cx),
            }
        }
        cx.notify();
        idle
    }

    // Decrypts the finished file into Downloads beside a `.part`, so a failed save never leaves a broken file under
    // the real name; the cache keeps the encrypted copy to share on.
    fn save(&mut self, cx: &mut Context<Self>) {
        let Some(share) = self.share.clone() else { return };
        self.phase = Phase::Saving;
        let name = self.manifest.name.clone();
        let written = cx.background_spawn(async move {
            let to = disk::reserve_download(&name)?;
            let part = disk::part_path(&to);
            let done = share.decrypt_to(&part).and_then(|()| Ok(std::fs::rename(&part, &to)?));
            if let Err(e) = done {
                let _ = std::fs::remove_file(&part);
                let _ = std::fs::remove_file(&to);
                return Err(e);
            }
            disk::mark_downloaded(&to);
            Ok(to)
        });
        self.saving = Some(cx.spawn(async move |this, cx| {
            let result = written.await;
            this.update(cx, |this, cx| {
                this.saving = None;
                this.phase = match result {
                    Ok(to) => Phase::Saved(to),
                    Err(e) => Phase::Failed(format!("Couldn't save it: {}", disk::why(&e))),
                };
                this.record(cx);
                // In a DM nobody else needs it from you.
                if this.place == Place::Dm && matches!(this.phase, Phase::Saved(_)) {
                    this.let_go(cx);
                }
                cx.notify();
            })
            .ok();
        }));
    }
}

/// A transfer held in one state, with no network: the demo scene that shows every card.
pub fn stage(transfer: Transfer, cx: &mut App) -> Entity<Transfer> {
    let slot = slot(&transfer.manifest);
    let entity = cx.new(|_| transfer);
    cx.default_global::<P2p>().transfers.insert(slot, entity.clone());
    entity
}

/// Drops every transfer that isn't this side's own, for Clear Cache. A sender's shares need their encrypted
/// copy, so clearing stops those too.
pub fn clear(cx: &mut App) {
    let transfers: Vec<_> = cx.default_global::<P2p>().transfers.drain().map(|(_, t)| t).collect();
    for transfer in transfers {
        transfer.update(cx, |t, cx| t.stop_contributing(cx));
    }
    // lint-allow(detached-task): empties one folder, then it ends
    cx.background_spawn(async { disk::clear() }).detach();
    forget_usage(cx);
}

#[cfg(test)]
mod tests {
    use super::*;

    // Auto-download starts a fetch inside the transfer's own update; v0.37.0's fetch read every transfer there,
    // itself included, and gpui panicked on the double lease.
    #[gpui_kit::test]
    fn a_fetch_started_inside_its_transfer_doesnt_read_itself(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            let manifest = Manifest { name: "clip.mp4".into(), size: 1 << 20, mime: "video/mp4".into(), root: [1; 32], key: [2; 32], sender_id: "1".into(), sender_node: [3; 32], video: None };
            let transfer = transfer_for(&manifest, "channel", WeakEntity::new_invalid(), cx);
            transfer.update(cx, |t, cx| t.fetch("2".into(), u64::MAX, false, cx));
            assert!(transfer.read(cx).phase == Phase::Fetching);
            // Cancelled: the rest of the fetch binds a node and writes to the cache.
            transfer.update(cx, |t, _| t.fetching = None);
        });
    }

    #[gpui_kit::test]
    fn a_download_cancelled_while_it_opens_never_joins(cx: &mut gpui_kit::TestAppContext) {
        let dir = std::env::temp_dir().join(format!("waffle-p2p-cancel-{:x}", rand::random::<u64>()));
        std::fs::create_dir_all(&dir).unwrap();
        let bound = Node::bind(SecretKey::generate(), "2".into(), Reach::Local(iroh::address_lookup::MemoryLookup::new()));
        let node = crate::discord::runtime().block_on(bound).unwrap();
        let share = Share::join([1; 32], [2; 32], 1 << 20, ("1".into(), node.id()), &dir.join("f.bin"), false).unwrap();
        let transfer = cx.update(|cx| {
            let manifest = Manifest { name: "clip.mp4".into(), size: 1 << 20, mime: "video/mp4".into(), root: [1; 32], key: [2; 32], sender_id: "1".into(), sender_node: [3; 32], video: None };
            let transfer = transfer_for(&manifest, "channel", WeakEntity::new_invalid(), cx);
            transfer.update(cx, |t, cx| {
                let opening = cx.background_spawn(futures::future::ready(Ok((node.clone(), share))));
                t.take_up(opening, false, cx);
                // What Cancel does to it; the rest of stopping deletes from the real cache folder.
                t.attaching = None;
            });
            transfer
        });
        cx.run_until_parked();
        assert!(!node.shares(&[1; 32]));
        transfer.read_with(cx, |t, _| assert!(!t.contributing() && t.phase == Phase::Offered));
        let _ = std::fs::remove_dir_all(dir);
    }
}
