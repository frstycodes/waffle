// The app's side of Waffle P2P: one node for the whole app, bound the first time it's needed, and a Transfer
// entity per file, which ticks its own card while it moves so progress never redraws the chat around it.
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use futures::{FutureExt, future::Shared};
use gpui_kit::{App, AppContext, Context, Entity, Global, Task, WeakEntity};

use super::{
    disk::{self, Record, Role},
    manifest::Manifest,
    node::{Node, Reach},
    swarm::{PeerSummary, Share},
};
use crate::Waffle;

const TICK: Duration = Duration::from_millis(300);

type NodeTask = Shared<Task<Result<Arc<Node>, String>>>;

#[derive(Default)]
pub struct P2p {
    node: Option<NodeTask>,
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
    // Contribute without Download: shared from the cache, never saved to Downloads.
    pub share_only: bool,
    share: Option<Arc<Share>>,
    node: Option<Arc<Node>>,
    pub(super) waffle: WeakEntity<Waffle>,
    ticker: Option<Task<()>>,
}

/// The node, binding it on first use. Binding announces this install through n0's address lookup, so it happens
/// only once someone has shared or downloaded something.
pub fn node(user_id: String, cx: &mut App) -> NodeTask {
    if let Some(task) = &cx.default_global::<P2p>().node {
        return task.clone();
    }
    let bound = crate::discord::runtime().spawn(async move {
        let key = disk::identity().map_err(|e| e.to_string())?;
        Node::bind(key, user_id, Reach::Internet).await.map_err(|e| e.to_string())
    });
    let task = cx.background_spawn(async move { bound.await.map_err(|e| e.to_string())? }).shared();
    cx.default_global::<P2p>().node = Some(task.clone());
    task
}

/// The card's entity for a link: the transfer already running for it, or a new one offering it.
pub fn transfer_for(manifest: &Manifest, channel: &str, waffle: WeakEntity<Waffle>, cx: &mut App) -> Entity<Transfer> {
    if let Some(transfer) = cx.default_global::<P2p>().transfers.get(&manifest.root) {
        return transfer.clone();
    }
    let sender_name = waffle.upgrade().map(|w| w.read(cx).user_name(&manifest.sender_id, cx)).unwrap_or_default();
    let transfer = cx.new(|_| Transfer { sender_name, channel: channel.into(), ..Transfer::new(manifest.clone(), Role::Receiving, Phase::Offered, waffle) });
    cx.default_global::<P2p>().transfers.insert(manifest.root, transfer.clone());
    transfer
}

/// Picks up every share an earlier run left in the cache: the sender's own files go back to being shared,
/// downloads resume. Binds the node only if there is something to pick up.
pub fn restore(user_id: String, waffle: WeakEntity<Waffle>, cx: &mut App) {
    // Once per run: a reconnect's second Ready finds the node already up.
    if cx.try_global::<P2p>().is_some_and(|p| p.node.is_some()) {
        return;
    }
    let records = disk::records();
    if records.is_empty() {
        return;
    }
    let node = node(user_id, cx);
    for record in records {
        let phase = match (&record.role, &record.saved_to) {
            (Role::Sending, _) => Phase::Sharing,
            (Role::Receiving, Some(path)) => Phase::Saved(path.clone()),
            (Role::Receiving, None) => Phase::Fetching,
        };
        let transfer = cx.new(|_| Transfer { share_only: record.share_only, ..Transfer::new(record.manifest.clone(), record.role, phase, waffle.clone()) });
        cx.default_global::<P2p>().transfers.insert(record.manifest.root, transfer.clone());
        transfer.update(cx, |t, cx| t.attach(node.clone(), cx));
    }
}

/// Starts sharing `path` from this computer; `posted` gets the link once the encrypted copy is ready.
pub fn send(path: PathBuf, me: String, waffle: WeakEntity<Waffle>, posted: impl FnOnce(Manifest, &mut App) + 'static, cx: &mut App) {
    let node = node(me.clone(), cx);
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file").to_owned();
    cx.spawn(async move |cx| {
        let made = async {
            let node = node.await?;
            let key: [u8; 32] = rand::random();
            let sender = (me.clone(), node.id());
            let seeded = cx.background_spawn(async move { seed(&path, key, sender) }).await.map_err(|e| e.to_string())?;
            Ok::<_, String>((node, seeded))
        };
        let result = made.await;
        cx.update(|cx| match result {
            Ok((node, (share, manifest))) => {
                node.add(share.clone());
                disk::save(&Record { manifest: manifest.clone(), role: Role::Sending, last_used: disk::now(), saved_to: None, share_only: false });
                let transfer = cx.new(|_| Transfer::new(manifest.clone(), Role::Sending, Phase::Sharing, waffle.clone()));
                transfer.update(cx, |t, cx| {
                    (t.share, t.node) = (Some(share), Some(node));
                    t.start_ticking(cx);
                });
                cx.default_global::<P2p>().transfers.insert(manifest.root, transfer);
                posted(manifest, cx);
            }
            Err(error) => {
                waffle.update(cx, |this, cx| this.show_toast(format!("Couldn't share {name}: {error}"), cx)).ok();
            }
        });
    })
    // lint-allow(detached-task): one encryption and one post, then it ends
    .detach();
}

fn seed(path: &Path, key: [u8; 32], sender: (String, iroh::EndpointId)) -> anyhow::Result<(Arc<Share>, Manifest)> {
    let dir = disk::dir().ok_or_else(|| anyhow::anyhow!("no data folder"))?;
    std::fs::create_dir_all(&dir)?;
    // Sealed under a temporary name, then renamed to its id once the root is known.
    let temp = dir.join(format!("sealing-{:x}.bin", rand::random::<u64>()));
    let share = Share::seed(path, &temp, key, sender.clone())?;
    let store = disk::store(&share.root).ok_or_else(|| anyhow::anyhow!("no data folder"))?;
    std::fs::rename(&temp, &store)?;
    std::fs::rename(temp.with_extension("hashes"), store.with_extension("hashes"))?;
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file").to_owned();
    let manifest = Manifest {
        mime: mime_of(&name).into(),
        name,
        size: share.size,
        root: share.root,
        key,
        sender_id: sender.0.clone(),
        sender_node: *sender.1.as_bytes(),
        video: None,
    };
    // Reopened at its final path so the piece list saves beside it.
    let share = Share::join(share.root, key, share.size, sender, &store)?;
    Ok((share, manifest))
}

fn mime_of(name: &str) -> &'static str {
    match crate::attachments::FileKind::of(Path::new(name)) {
        crate::attachments::FileKind::Video => "video/mp4",
        crate::attachments::FileKind::Image => "image/*",
        _ => "application/octet-stream",
    }
}

impl Transfer {
    pub(crate) fn new(manifest: Manifest, role: Role, phase: Phase, waffle: WeakEntity<Waffle>) -> Self {
        Self { manifest, role, phase, have: 0, peers: Vec::new(), faces: Vec::new(), sender_name: String::new(), channel: String::new(), share_only: false, share: None, node: None, waffle, ticker: None }
    }

    pub fn count(&self) -> u32 {
        super::crypt::piece_count(self.manifest.size) as u32
    }

    pub fn is_sender(&self) -> bool {
        self.role == Role::Sending
    }

    /// Saves it to Downloads: fetching it first, or straight away when it's already here to share on.
    pub fn download(&mut self, user_id: String, cache_limit: u64, cx: &mut Context<Self>) {
        if self.share_only {
            self.share_only = false;
            self.record();
            if self.complete() {
                return self.save(cx);
            }
            return cx.notify();
        }
        self.fetch(user_id, cache_limit, false, cx);
    }

    /// Fetches it into the cache to share on, without saving it anywhere.
    pub fn contribute(&mut self, user_id: String, cache_limit: u64, cx: &mut Context<Self>) {
        self.fetch(user_id, cache_limit, true, cx);
    }

    /// Whether this side is sharing it (or about to): what the card's Contribute shows.
    pub fn contributing(&self) -> bool {
        self.share.is_some() || self.phase == Phase::Fetching
    }

    /// Stops sharing it and drops the cached copy; a file saved to Downloads stays there.
    pub fn stop_contributing(&mut self, cx: &mut Context<Self>) {
        if let (Some(node), Some(share)) = (&self.node, &self.share) {
            node.remove(&share.root);
        }
        (self.share, self.node, self.ticker, self.share_only) = (None, None, None, false);
        disk::remove(&disk::id(&self.manifest.root));
        (self.have, self.peers, self.faces) = (0, Vec::new(), Vec::new());
        if !matches!(self.phase, Phase::Saved(_)) {
            self.phase = Phase::Offered;
        }
        cx.notify();
    }

    fn complete(&self) -> bool {
        self.have == self.count()
    }

    fn record(&self) {
        let saved_to = match &self.phase {
            Phase::Saved(path) => Some(path.clone()),
            _ => None,
        };
        disk::save(&Record { manifest: self.manifest.clone(), role: self.role, last_used: disk::now(), saved_to, share_only: self.share_only });
    }

    // Starts fetching, making room in the cache first.
    fn fetch(&mut self, user_id: String, cache_limit: u64, share_only: bool, cx: &mut Context<Self>) {
        if !matches!(self.phase, Phase::Offered | Phase::Failed(_)) && !matches!(self.phase, Phase::Saved(_) if self.share.is_none()) {
            return;
        }
        self.share_only = share_only;
        let downloading: Vec<[u8; 32]> = cx.try_global::<P2p>().map(|p| p.transfers.iter().filter(|(_, t)| t.read(cx).phase == Phase::Fetching).map(|(root, _)| *root).collect()).unwrap_or_default();
        let Some(evict) = super::cache::make_room(&disk::usage(&downloading), self.manifest.size, cache_limit) else {
            self.phase = Phase::Failed("It's bigger than your Waffle P2P cache.".into());
            return cx.notify();
        };
        for id in evict {
            disk::remove(&id);
        }
        self.record();
        // A file already saved fetches again only to share on; its card stays Saved.
        if !matches!(self.phase, Phase::Saved(_)) {
            self.phase = Phase::Fetching;
        }
        let node = node(user_id, cx);
        self.attach(node, cx);
        cx.notify();
    }

    // Opens the share over the cache file and joins the swarm through the sender.
    fn attach(&mut self, node: NodeTask, cx: &mut Context<Self>) {
        let manifest = self.manifest.clone();
        let Some(store) = disk::store(&manifest.root) else { return };
        let joined = cx.background_spawn(async move {
            let node = node.await?;
            let sender_node = iroh::EndpointId::from_bytes(&manifest.sender_node).map_err(|e| e.to_string())?;
            let share = Share::join(manifest.root, manifest.key, manifest.size, (manifest.sender_id.clone(), sender_node), &store).map_err(|e| e.to_string())?;
            node.add(share.clone());
            if !share.complete() {
                let (node, share) = (node.clone(), share.clone());
                // A sender who's away isn't fatal: their peers may still come, and the card says who's here.
                let _ = crate::discord::runtime().spawn(async move { node.join(&share, sender_node).await }).await;
            }
            Ok::<_, String>((node, share))
        });
        cx.spawn(async move |this, cx| {
            let result = joined.await;
            this.update(cx, |this, cx| {
                match result {
                    Ok((node, share)) => {
                        (this.share, this.node) = (Some(share), Some(node));
                        this.start_ticking(cx);
                    }
                    Err(error) => this.phase = Phase::Failed(error),
                }
                cx.notify();
            })
            .ok();
        })
        // lint-allow(detached-task): one join, then it ends; the entity it updates may be gone
        .detach();
    }

    fn start_ticking(&mut self, cx: &mut Context<Self>) {
        self.ticker = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                if this.update(cx, |this, cx| this.tick(cx)).is_err() {
                    return;
                }
            }
        }));
    }

    fn tick(&mut self, cx: &mut Context<Self>) {
        let Some(share) = &self.share else { return };
        let have = share.have().iter().filter(|h| **h).count() as u32;
        let peers = share.peers();
        if have == self.have && peers == self.peers {
            return;
        }
        self.faces = self.waffle.upgrade().map_or_else(Vec::new, |waffle| {
            let waffle = waffle.read(cx);
            peers.iter().map(|p| Face { name: waffle.user_name(&p.user_id, cx), avatar: waffle.user_avatar(&p.user_id, cx), proven: p.is_sender }).collect()
        });
        (self.have, self.peers) = (have, peers);
        if self.phase == Phase::Fetching && have == self.count() {
            match self.share_only {
                true => self.phase = Phase::Sharing,
                false => self.save(cx),
            }
        }
        cx.notify();
    }

    // Decrypts the finished file into Downloads; the cache keeps the encrypted copy to share on.
    fn save(&mut self, cx: &mut Context<Self>) {
        let Some(share) = self.share.clone() else { return };
        self.phase = Phase::Saving;
        let to = disk::downloads_path(&self.manifest.name);
        let written = cx.background_spawn({
            let to = to.clone();
            async move { share.decrypt_to(&to) }
        });
        cx.spawn(async move |this, cx| {
            let result = written.await;
            this.update(cx, |this, cx| {
                this.phase = match result {
                    Ok(()) => Phase::Saved(to),
                    Err(e) => Phase::Failed(format!("Couldn't save it: {e}")),
                };
                this.record();
                cx.notify();
            })
            .ok();
        })
        // lint-allow(detached-task): one decrypt, then it ends
        .detach();
    }
}

/// A transfer held in one state, with no network: the demo scene that shows every card.
pub fn stage(transfer: Transfer, cx: &mut App) -> Entity<Transfer> {
    let root = transfer.manifest.root;
    let entity = cx.new(|_| transfer);
    cx.default_global::<P2p>().transfers.insert(root, entity.clone());
    entity
}

/// Drops every transfer that isn't this side's own, for Clear Cache. A sender's shares need their encrypted
/// copy, so clearing stops those too.
pub fn clear(cx: &mut App) {
    let transfers: Vec<_> = cx.default_global::<P2p>().transfers.drain().map(|(_, t)| t).collect();
    for transfer in transfers {
        transfer.update(cx, |t, cx| t.stop_contributing(cx));
    }
    disk::clear();
}
