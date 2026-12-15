# Waffle P2P: feasibility

Mock: `design/explore-waffle-p2p.html`. Built and tested in `src/p2p/`: the link (`manifest.rs`), per-piece encryption and the root hash (`crypt.rs`), cache eviction (`cache.rs`) and the auto-download rule (`auto.rs`). Also built: the transfer protocol (`wire.rs`, `swarm.rs`, `node.rs`). Then the app: transfers (`transfer.rs`, `disk.rs`), the card (`card.rs`), the send flow and settings (`app.rs`, `src/settings/p2p.rs`); see Protocol below for what is left. The UI never says "torrent". This note does, because it's for whoever builds it.

## What it is

A file over the upload limit is shared from the sender's computer instead of being uploaded. The Discord message carries a link with the file's details and decryption key. Waffle swaps that link for a normal file card marked Waffle P2P. Every Waffle user who downloads it also shares the pieces they have. Anyone can Help Share without keeping the file.

## The three things the design rests on

1. **Discord's own app sees what's underneath.** "Hidden" holds only between Waffle users. The posted text must stand on its own: "**name** (size), shared with Waffle P2P: https://waffle.frsty.dev/p2p#v1.…". The manifest sits after `#`, which browsers never send to a server, so the site's link preview knows nothing about the file. Waffle recognises the link, hides the text and preview, and draws the card. This needs a small static page at `/p2p` that explains it and links to Waffle.
2. **IP addresses are exposed.** Every peer sees every other peer's IP. Discord's own voice hides them behind relays. In a 2-person DM that's a friend; in a 5,000-member server it's strangers. So:
   - there's a one-time explainer before the first share;
   - Help Share is opt-in per file (there's a setting for "always", off by default);
   - "Only share with people in my DMs and servers" is on by default. The handshake proof below enforces it for the key; it can't stop someone who can read the channel.
3. **A swarm found through the public DHT is public.** Anyone crawling the DHT can join it. So the payload is encrypted with a per-file key that lives only in the message. A stranger can fetch pieces, but they're noise. And they can't even get that far without the key proof below.

## Pipeline (sender)

1. Encrypt `file` into `cache/p2p/<id>.bin` with ChaCha20-Poly1305 in 64 KiB chunks. Use a STREAM-style construction so pieces verify independently. `chacha20poly1305` 0.10 is already in `Cargo.toml`; Not verified: whether its `stream` module feature needs enabling. Cost: a second copy of the file on disk while sharing.
2. Hash the ciphertext into a BitTorrent v2 Merkle tree (SHA-256; `sha2` is already a dependency). The v2 infohash is the swarm's name.
3. Post the message: text plus a link whose fragment holds the manifest, base64url of `{v, name, size, mime, infohash, key, piece_len, sender_id}`. That's about 220 characters, well under the 2000-character message limit.
4. Announce on the mainline DHT and listen on TCP plus uTP.

## Pipeline (receiver and helper)

- Waffle parses the manifest from any message link matching `waffle.frsty.dev/p2p#v1.` and renders the card. Peer count comes from DHT `get_peers` plus live connections, without downloading anything.
- **Key-proof handshake.** In the BitTorrent extension handshake (BEP 10), each side sends HMAC(key, own peer id ‖ remote peer id). Peers that can't produce it are dropped before any piece moves. Waffle users add their Discord user id for the avatars. That id is self-claimed, so the avatars are a hint, never a security check.
- **Download:** pieces land in the cache as ciphertext, are verified against the Merkle tree, and are decrypted to Downloads only at the end. The receiver keeps sharing until its own keep-sharing default runs out.
- **Help Share:** the same, minus the decrypt. It fetches the rarest pieces first, so it's useful straight away. The cache is cleared when sharing stops.
- **Keep sharing:** "until no one's downloading" means 30 minutes with no interested peers. Timers live in the transfers store and survive a restart; sharing resumes at next launch until the deadline.

## Streaming video

- Sender side, while preparing an H.264/AAC MP4:
  - Waffle rewrites it "faststart" (moov box first), so playback never needs the end of the file.
  - It adds the duration, dimensions and a ThumbHash poster (about 30 bytes) to the manifest, so the card has its shape and a blurred picture before any piece arrives.
- Encryption is per 64 KiB chunk, so any byte range can be decrypted on its own. That makes random-access playback possible.
- Receiver side:
  - The engine runs in streaming mode: a sliding window of high-priority pieces just past the playhead, rarest-first for everything else.
  - A seek moves the window and asks for that piece first.
  - `playback.rs` opens an `Arc<[u8]>` of the whole file today. It needs a reader over the partial file that blocks (off the UI thread) on missing ranges, then the existing `mp4` + `h264` decode path works unchanged.
  - Not verified: whether the `mp4` crate's reader tolerates a `Read + Seek` that waits.
- HEVC, VP9 and others don't stream, because Waffle's player decodes H.264 only. They get a file card with Download instead.

## Auto-download

Downloading before anyone asks makes Download instant and videos play at once. Done for everyone, it would pull every big file posted in every server and show your IP address to swarms you never chose. So it runs from a list:

- **From people and groups you choose (default).** A list of user ids and group DM ids, in settings. Entries are added there, from a profile or group menu ("Auto-download Waffle P2P Files"), or from the one-time link on a card after you download someone's file. A chosen person's files auto-download anywhere they post: DMs, groups, servers. A chosen group's files auto-download whoever in it sends them.
- **From everyone (opt-in):** at once in DMs, and in servers once the message has been on screen. **From no one:** only on Download or play.
- The word is "Auto-download", never "safe": nothing scans these files, and the list only says whose files to fetch early.
- **Videos download in full,** with the start first (streaming priority), so they play at once even mid-download.
- **Only after consent:** nothing joins a swarm until you've seen the IP explainer once.
- **Metered networks pause it.** macOS: `NWPathMonitor` `isExpensive` / `isConstrained`. Windows: `NetworkInformation` connection cost. From memory; Not verified in code.

## Cache

- Everything not yet in Downloads lives in one cache folder, all of it ciphertext:
  - the sender's encrypted copy;
  - auto-downloads;
  - Help Share;
  - in-progress downloads.
- **Limit:** a setting (5 / 10 / 20 / 50 / 100 GB, default 20). When a new file needs room, the least recently used files are evicted until it fits, so newer replaces older.
  - A file mid-download is never evicted.
  - Evicting one you're sharing stops sharing it.
  - A file bigger than the whole limit isn't auto-downloaded.
- **Skip files over** (default 16 GB) keeps one huge file from flushing the cache.
- **Clear Cache** in settings empties it at once, with no confirm: everything in it can be fetched again from peers. It stops sharing and helping with those files; finished downloads in Downloads are untouched. A sender's own shares need their encrypted copy, so clearing stops those too, and the card offers Share Again.
- Usage is tracked in the transfers store (bytes per file and last use), so the settings bar never walks the disk.

## Library

Our own protocol (`src/p2p/wire.rs`, `swarm.rs`, `node.rs`), after a librqbit spike found it BitTorrent v1 only with its per-peer code private, so the key check and a provable sender couldn't be added without a fork.

- **Transport:** iroh (QUIC). Each install has one persisted ed25519 key; the link names the sender's, so the sender is proven, and every other peer's Discord ID is only a claim. Connections punch through routers directly and fall back to n0's public relays (`*.relay.n0.iroh.link`), which see only encrypted QUIC and both ends' IPs; the relay server is open source and can be self-hosted later. Addresses are found through n0's DNS, which publishes relay addresses, not IPs.
- **Key proof:** each side sends HMAC(file key, keying material exported from this QUIC session, side). It's bound to the connection, so it can't be replayed or relayed. A peer without the key is dropped before any piece moves (tested).
- **Who's sharing:** the link carries the sender's certificate fingerprint (`sender_cert`). A peer presenting that certificate under the sender's user id is the sender, because Discord vouches for who posted the link. Everyone else's user id is their own claim; someone re-sharing under the sender's name is shown as a claim (tested).
- **Pieces:** the root in the link checks a piece list fetched from any peer, and each piece is checked against that list before it's stored. The read position's next 64 pieces (4 MiB) are fetched in order, the rest rarest first. Every downloader serves what it has, so a file keeps moving after the sender leaves (tested).
- **Tested on loopback, debug build:** three downloaders fetched 8 MiB each from one sender and each other in 1.4 s, trading 5–22 pieces among themselves.
- **Built:** peer exchange (each hello names up to 32 known peers, so newcomers find each other through the sender), resuming after a restart, the persisted key, the message card, the composer's Waffle P2P line, the consent dialog, and the settings page (auto-download, cache).
- **Not built:** finding peers when the sender and everyone they told are offline (a DHT or rendezvous), metered-network detection, a quit warning while sharing, playing a video before it's saved, Windows video. **Not tested:** two machines on real home networks; the one internet test ran both ends on one Mac through n0.

## Risks to decide on before building

- **Moderation.** Files sent this way skip Discord's scanning (malware, CSAM). The file's fingerprint is pinned in the message, so a report identifies it exactly. Still, Waffle is taking on something Discord's own uploads have checks for. This needs an owner decision, not a code fix.
- **Discord's terms.** Posting a link is ordinary. Nothing here touches Discord's API beyond sending a message. Not verified: any Discord policy on peer-to-peer file sharing.
- **Disk.** The sender keeps an encrypted copy (×2 disk) while sharing. A 2.4 GB file is fine; a 60 GB one needs a free-space check before Preparing starts.
- **Abuse of Help Share.** A helper only ever stores ciphertext and never decrypts it, but they don't know what they're helping share. That's why it's opt-in.

## Size of the build

- `src/p2p/`:
  - `manifest.rs`: encode and decode the link, with tests;
  - `crypt.rs`: encrypt into the cache and decrypt out of it;
  - `engine.rs`: wraps the library, adds the key-proof extension, exposes transfers as an entity with its own notify (progress ticks never redraw `Waffle`);
  - `keep.rs`: the keep-sharing timers;
  - `cache.rs`: least-recently-used eviction under the limit, and Clear Cache;
  - `auto.rs`: the auto-download list (user and group ids, in prefs) and the decision of when to start.
- The card is a domain wrapper around the existing file attachment. The mark is a new glyph. The offer row and the transfers chip are app files.
- A `waffle.frsty.dev/p2p` page.
