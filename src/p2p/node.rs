// This computer in the swarm: one iroh endpoint for every shared file, the handshake, and the loops that trade
// pieces once two peers trust each other.
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, Weak},
};

use iroh::{
    Endpoint, EndpointId, SecretKey,
    endpoint::{Connection, RecvStream, SendStream, presets},
};

#[cfg(test)]
use iroh::{EndpointAddr, RelayMode, address_lookup::MemoryLookup};

use super::{
    swarm::{PeerKey, Share},
    wire::{self, ALPN, Hello, Request, Side},
};

// Requests kept open per peer: enough to fill a fast link at 64 KiB a piece.
const PIPELINE: usize = 16;
// The piece list is 32 bytes a piece; this caps it at a 140 GB file.
const MAX_HASHES: usize = 64 << 20;

/// Where the endpoint looks for and is found by peers.
pub enum Reach {
    // n0's address lookup and relays: hole punching first, relayed when that fails.
    Internet,
    // Loopback only, peers found through a shared in-memory table.
    #[cfg(test)]
    Local(MemoryLookup),
}

pub struct Node {
    endpoint: Endpoint,
    user_id: String,
    shares: Mutex<HashMap<[u8; 32], Arc<Share>>>,
}

impl Node {
    pub async fn bind(secret: SecretKey, user_id: String, reach: Reach) -> anyhow::Result<Arc<Self>> {
        let builder = match &reach {
            Reach::Internet => Endpoint::builder(presets::N0),
            #[cfg(test)]
            Reach::Local(lookup) => {
                Endpoint::builder(presets::Minimal).relay_mode(RelayMode::Disabled).bind_addr("127.0.0.1:0")?.address_lookup(lookup.clone())
            }
        };
        let endpoint = builder.secret_key(secret).alpns(vec![ALPN.to_vec()]).bind().await?;
        #[cfg(test)]
        if let Reach::Local(lookup) = reach {
            let addr = endpoint.bound_sockets().into_iter().fold(EndpointAddr::new(endpoint.id()), EndpointAddr::with_ip_addr);
            lookup.add_endpoint_info(addr);
        }
        let node = Arc::new(Self { endpoint, user_id, shares: Mutex::default() });
        tokio::spawn(accept_loop(Arc::downgrade(&node), node.endpoint.clone()));
        Ok(node)
    }

    pub fn id(&self) -> EndpointId {
        self.endpoint.id()
    }

    pub fn add(&self, share: Arc<Share>) {
        self.shares.lock().unwrap_or_else(|p| p.into_inner()).insert(share.root, share);
    }

    /// Stops sharing `root`: no one new can ask for it, and every open session on it ends.
    pub fn remove(&self, root: &[u8; 32]) {
        if let Some(share) = self.shares.lock().unwrap_or_else(|p| p.into_inner()).remove(root) {
            share.stop();
        }
    }

    fn share(&self, root: &[u8; 32]) -> Option<Arc<Share>> {
        self.shares.lock().unwrap_or_else(|p| p.into_inner()).get(root).cloned()
    }

    #[cfg(test)]
    pub async fn close(&self) {
        self.endpoint.close().await;
    }

    /// Joins `share`'s swarm through `first` (the sender, from the link), then every peer it names.
    pub async fn join(self: &Arc<Self>, share: &Arc<Share>, first: EndpointId) -> anyhow::Result<()> {
        let named = self.connect(share, first).await?;
        for id in named {
            let (node, share) = (self.clone(), share.clone());
            tokio::spawn(async move { node.connect(&share, id).await });
        }
        Ok(())
    }

    /// Dials one peer for `share`; returns the peers it named that this side isn't connected to yet. Fails if the
    /// peer doesn't prove it holds the key.
    pub async fn connect(self: &Arc<Self>, share: &Arc<Share>, to: EndpointId) -> anyhow::Result<Vec<EndpointId>> {
        anyhow::ensure!(to != self.id() && !share.connected_to(to), "already connected");
        let conn = self.endpoint.connect(to, ALPN).await?;
        let (mut send, mut recv) = conn.open_bi().await?;
        let hello = Hello { root: share.root, proof: wire::proof(&conn, &share.key, Side::Dialer)?, user_id: self.user_id.clone(), have: share.have(), known: share.known() };
        hello.write(&mut send).await?;
        let theirs = Hello::read(&mut recv, Some(share.count)).await?;
        if theirs.root != share.root || !wire::proof_holds(&conn, &share.key, Side::Listener, &theirs.proof) {
            conn.close(1u32.into(), b"no key");
            anyhow::bail!("the peer couldn't prove it has this file's key");
        }
        let named = theirs.known.iter().copied().filter(|&id| id != self.id() && !share.connected_to(id)).collect();
        tokio::spawn(session(share.clone(), conn, send, recv, theirs));
        Ok(named)
    }

    async fn answer(self: Arc<Self>, conn: Connection) -> anyhow::Result<()> {
        let (mut send, mut recv) = conn.accept_bi().await?;
        let theirs = Hello::read(&mut recv, None).await?;
        let Some(share) = self.share(&theirs.root) else {
            conn.close(2u32.into(), b"unknown file");
            anyhow::bail!("asked for a file this side doesn't share");
        };
        if theirs.have.len() != share.count as usize || !wire::proof_holds(&conn, &share.key, Side::Dialer, &theirs.proof) {
            conn.close(1u32.into(), b"no key");
            anyhow::bail!("the peer couldn't prove it has this file's key");
        }
        let hello = Hello { root: share.root, proof: wire::proof(&conn, &share.key, Side::Listener)?, user_id: self.user_id.clone(), have: share.have(), known: share.known() };
        hello.write(&mut send).await?;
        session(share, conn, send, recv, theirs).await;
        Ok(())
    }
}

async fn accept_loop(node: Weak<Node>, endpoint: Endpoint) {
    while let Some(incoming) = endpoint.accept().await {
        let Some(node) = node.upgrade() else { return };
        tokio::spawn(async move {
            if let Ok(conn) = incoming.await {
                let _ = node.answer(conn).await;
            }
        });
    }
}

// Both sides run the same thing once trusted: tell the peer about new pieces, hear about theirs, answer their
// requests and send ours. Ends when the connection does.
async fn session(share: Arc<Share>, conn: Connection, send: SendStream, recv: RecvStream, theirs: Hello) {
    let peer = share.add_peer(conn.remote_id(), theirs.user_id, theirs.have);
    let haves = share.haves.subscribe();
    let need_hashes = share.hashes().is_none();
    let fetch = async {
        if need_hashes && !fetch_hashes(&share, &conn).await {
            return;
        }
        futures::future::join_all((0..PIPELINE).map(|_| fetch_pieces(&share, &conn, peer))).await;
    };
    tokio::select! {
        _ = tell_haves(send, haves) => {}
        _ = hear_haves(&share, peer, recv) => {}
        _ = serve(&share, &conn) => {}
        _ = share.stopped() => {}
        _ = async { fetch.await; std::future::pending::<()>().await } => {}
    }
    share.remove_peer(peer);
}

async fn tell_haves(mut send: SendStream, mut haves: tokio::sync::broadcast::Receiver<u32>) {
    loop {
        let index = match haves.recv().await {
            Ok(i) => i,
            // GAP: a peer that fell more than 256 pieces behind misses those announcements until it reconnects.
            Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
            Err(_) => return,
        };
        if send.write_all(&index.to_le_bytes()).await.is_err() {
            return;
        }
    }
}

async fn hear_haves(share: &Share, peer: PeerKey, mut recv: RecvStream) {
    while let Ok(index) = wire::read_u32(&mut recv).await {
        share.peer_has(peer, index);
    }
}

async fn serve(share: &Share, conn: &Connection) {
    while let Ok((mut send, mut recv)) = conn.accept_bi().await {
        let Ok(request) = Request::read(&mut recv).await else { continue };
        let answer = match request {
            Request::Hashes => share.hashes().map(|h| h.concat()),
            Request::Piece(i) => share.sealed(i),
        };
        if let Some(bytes) = answer {
            let _ = send.write_all(&bytes).await;
        }
        let _ = send.finish();
    }
}

async fn ask(conn: &Connection, request: Request, limit: usize) -> anyhow::Result<Vec<u8>> {
    let (mut send, mut recv) = conn.open_bi().await?;
    send.write_all(&request.bytes()).await?;
    send.finish()?;
    Ok(recv.read_to_end(limit).await?)
}

async fn fetch_hashes(share: &Share, conn: &Connection) -> bool {
    match ask(conn, Request::Hashes, MAX_HASHES).await {
        Ok(bytes) => share.hashes().is_some() || share.accept_hashes(&bytes),
        Err(_) => false,
    }
}

async fn fetch_pieces(share: &Share, conn: &Connection, peer: PeerKey) {
    loop {
        let index = loop {
            let changed = share.changed.notified();
            tokio::pin!(changed);
            changed.as_mut().enable();
            if share.complete() {
                return;
            }
            if let Some(i) = share.pick(peer) {
                break i;
            }
            changed.await;
        };
        let got = ask(conn, Request::Piece(index), super::crypt::CHUNK + super::crypt::TAG).await;
        match got {
            Ok(sealed) if !sealed.is_empty() => {
                if share.store(peer, index, &sealed).is_err() {
                    // A wrong piece from this peer: stop asking it.
                    return;
                }
            }
            Ok(_) => share.abandon(index),
            Err(_) => {
                share.abandon(index);
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{path::PathBuf, time::Duration};

    use rand::RngCore;

    use super::*;

    const KEY: [u8; 32] = [5; 32];

    struct Scratch(PathBuf);
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn scratch(mb: usize) -> (Scratch, Vec<u8>) {
        let dir = std::env::temp_dir().join(format!("waffle-p2p-test-{:x}", rand::random::<u64>()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut plain = vec![0u8; (mb << 20) + 1234];
        rand::thread_rng().fill_bytes(&mut plain);
        std::fs::write(dir.join("plain"), &plain).unwrap();
        (Scratch(dir), plain)
    }

    async fn within<T>(f: impl std::future::Future<Output = T>) -> T {
        tokio::time::timeout(Duration::from_secs(30), f).await.expect("timed out")
    }

    async fn node(name: &str, lookup: &MemoryLookup) -> Arc<Node> {
        Node::bind(SecretKey::generate(), name.into(), Reach::Local(lookup.clone())).await.unwrap()
    }

    // kiwi on loopback, sharing a fresh file of `mb` MiB.
    async fn sender(mb: usize) -> (Scratch, Vec<u8>, MemoryLookup, Arc<Node>, Arc<Share>) {
        let (dir, plain) = scratch(mb);
        let lookup = MemoryLookup::new();
        let kiwi = node("kiwi", &lookup).await;
        let seed = Share::seed(&dir.0.join("plain"), &dir.0.join("kiwi.bin"), KEY, ("kiwi".into(), kiwi.id())).unwrap();
        kiwi.add(seed.clone());
        (dir, plain, lookup, kiwi, seed)
    }

    fn fetcher(node: &Node, seed: &Share, key: [u8; 32], dir: &Scratch, name: &str) -> Arc<Share> {
        let share = Share::join(seed.root, key, seed.size, seed.sender.clone(), &dir.0.join(format!("{name}.bin"))).unwrap();
        node.add(share.clone());
        share
    }

    fn read_all(share: &Share) -> Vec<u8> {
        (0..share.count).flat_map(|i| super::super::crypt::open(&share.key, i as u64, i + 1 == share.count, &share.sealed(i).unwrap()).unwrap()).collect()
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_file_crosses_and_the_sender_is_known() {
        let (dir, plain, lookup, kiwi, seed) = sender(4).await;
        let wren = node("wren", &lookup).await;
        let get = fetcher(&wren, &seed, KEY, &dir, "wren");
        within(wren.join(&get, kiwi.id())).await.unwrap();

        // A piece near the end, asked for first, the way a player seeks.
        let last = get.count - 2;
        let piece = within(get.read_plain(last)).await.unwrap();
        assert_eq!(piece, plain[last as usize * 65536..(last as usize + 1) * 65536]);

        within(get.wait_complete()).await;
        assert!(read_all(&get) == plain);
        let peers = get.peers();
        assert_eq!(peers.len(), 1);
        assert!(peers[0].is_sender && peers[0].user_id == "kiwi");
        // The sender sees wren, who claimed a name but isn't the sender.
        assert!(seed.peers().iter().any(|p| p.user_id == "wren" && !p.is_sender));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn no_key_no_connection() {
        let (dir, _, lookup, kiwi, seed) = sender(1).await;
        let stranger = node("stranger", &lookup).await;
        let guess = fetcher(&stranger, &seed, [6; 32], &dir, "stranger");
        assert!(within(stranger.join(&guess, kiwi.id())).await.is_err());
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(seed.peers().is_empty());
        assert!(guess.have().iter().all(|h| !h));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn someone_claiming_to_be_the_sender_is_not_believed() {
        let (dir, _, lookup, kiwi, seed) = sender(1).await;
        // Fetches the file, then shares it on under kiwi's name.
        let fake = node("kiwi", &lookup).await;
        let copy = fetcher(&fake, &seed, KEY, &dir, "fake");
        within(fake.join(&copy, kiwi.id())).await.unwrap();
        within(copy.wait_complete()).await;
        kiwi.close().await;

        let wren = node("wren", &lookup).await;
        let get = fetcher(&wren, &seed, KEY, &dir, "wren");
        within(wren.join(&get, fake.id())).await.unwrap();
        within(get.wait_complete()).await;
        let peers = get.peers();
        assert!(peers.iter().all(|p| p.user_id == "kiwi" && !p.is_sender), "{peers:?}");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_downloader_shares_on_after_the_sender_leaves() {
        let (dir, plain, lookup, kiwi, seed) = sender(2).await;
        let wren = node("wren", &lookup).await;
        let first = fetcher(&wren, &seed, KEY, &dir, "wren");
        within(wren.join(&first, kiwi.id())).await.unwrap();
        within(first.wait_complete()).await;
        kiwi.close().await;

        let moss = node("moss", &lookup).await;
        let second = fetcher(&moss, &seed, KEY, &dir, "moss");
        within(moss.join(&second, wren.id())).await.unwrap();
        within(second.wait_complete()).await;
        assert!(read_all(&second) == plain);
        assert_eq!(second.peers()[0].pieces_from, second.count);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_downloader_who_stops_sharing_drops_out() {
        let (dir, _plain, lookup, kiwi, seed) = sender(2).await;
        let wren = node("wren", &lookup).await;
        let first = fetcher(&wren, &seed, KEY, &dir, "wren");
        within(wren.join(&first, kiwi.id())).await.unwrap();
        within(first.wait_complete()).await;
        wren.remove(&first.root);
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert!(first.peers().is_empty(), "wren's sessions ended");

        let moss = node("moss", &lookup).await;
        let second = fetcher(&moss, &seed, KEY, &dir, "moss");
        assert!(within(moss.join(&second, wren.id())).await.is_err(), "wren no longer answers for it");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn newcomers_find_each_other_through_the_sender() {
        let (dir, plain, lookup, kiwi, seed) = sender(8).await;
        let mut joined = Vec::new();
        for name in ["wren", "moss", "toma"] {
            let node = node(name, &lookup).await;
            let share = fetcher(&node, &seed, KEY, &dir, name);
            // Each only knows the sender; the sender names whoever came before.
            within(node.join(&share, kiwi.id())).await.unwrap();
            joined.push((node, share));
        }
        let started = std::time::Instant::now();
        for (_, share) in &joined {
            within(share.wait_complete()).await;
            assert!(read_all(share) == plain);
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
        for (_, share) in &joined {
            assert_eq!(share.peers().len(), 3, "everyone ends up connected to everyone");
        }
        let traded: u32 = joined.iter().flat_map(|(_, s)| s.peers()).filter(|p| !p.is_sender).map(|p| p.pieces_from).sum();
        eprintln!("3 × 8 MiB in {:?}; {traded} pieces came from other downloaders", started.elapsed());
    }

    // Through n0's address lookup and relays: wren knows nothing but kiwi's public key.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "uses the network"]
    async fn over_the_internet() {
        let (dir, plain) = scratch(2);
        let kiwi = Node::bind(SecretKey::generate(), "kiwi".into(), Reach::Internet).await.unwrap();
        kiwi.endpoint.online().await;
        let seed = Share::seed(&dir.0.join("plain"), &dir.0.join("kiwi.bin"), KEY, ("kiwi".into(), kiwi.id())).unwrap();
        kiwi.add(seed.clone());

        let wren = Node::bind(SecretKey::generate(), "wren".into(), Reach::Internet).await.unwrap();
        let get = fetcher(&wren, &seed, KEY, &dir, "wren");
        let started = std::time::Instant::now();
        within(wren.join(&get, kiwi.id())).await.unwrap();
        within(get.wait_complete()).await;
        assert!(read_all(&get) == plain);
        eprintln!("2 MiB over the internet path in {:?}", started.elapsed());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_download_resumes_where_it_stopped() {
        let (dir, plain, lookup, kiwi, seed) = sender(2).await;
        let wren = node("wren", &lookup).await;
        let get = fetcher(&wren, &seed, KEY, &dir, "wren");
        within(wren.join(&get, kiwi.id())).await.unwrap();
        within(get.read_plain(3)).await.unwrap();
        wren.close().await;
        let had = get.have().iter().filter(|h| **h).count();
        assert!(had > 0);

        // The app restarts: a new share over the same file.
        let again = Share::join(seed.root, KEY, seed.size, seed.sender.clone(), &dir.0.join("wren.bin")).unwrap();
        assert_eq!(again.have().iter().filter(|h| **h).count(), had);
        assert!(again.hashes().is_some());
        let wren = node("wren", &lookup).await;
        wren.add(again.clone());
        within(wren.join(&again, kiwi.id())).await.unwrap();
        within(again.wait_complete()).await;
        assert!(read_all(&again) == plain);
    }
}
