// The messages two peers trade over an iroh connection. iroh does the connecting: QUIC, hole punching through home
// routers, a relay when that fails, and finding a peer's addresses from its public key alone.
//
// Two things carry the trust. The key proof shows a peer has the file's key, bound to this connection so it can't be
// replayed or relayed. The connection's own public key, matched against the one the sender put in the link, shows
// that this peer is the sender; every other peer's user id is a claim.
use hmac::{Hmac, Mac};
use iroh::{
    EndpointId,
    endpoint::{Connection, RecvStream, SendStream},
};
use sha2::Sha256;

pub const ALPN: &[u8] = b"waffle-p2p/1";
const PROOF_LABEL: &[u8] = b"waffle-p2p key proof";
// Longest user id a peer may claim; Discord ids are about 19 digits.
const MAX_USER_ID: usize = 32;
// Peers named in one hello, so a newcomer can reach the rest of the swarm.
pub const MAX_KNOWN: usize = 32;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Dialer,
    Listener,
}

/// HMAC(file key, secret only this connection's two ends share, side). Proves the key without revealing it, and
/// is worthless on any other connection.
pub fn proof(conn: &Connection, key: &[u8; 32], side: Side) -> anyhow::Result<[u8; 32]> {
    Ok(bound_mac(conn, key, side)?.finalize().into_bytes().into())
}

pub fn proof_holds(conn: &Connection, key: &[u8; 32], side: Side, claimed: &[u8; 32]) -> bool {
    // verify_slice compares in constant time.
    bound_mac(conn, key, side).is_ok_and(|mac| mac.verify_slice(claimed).is_ok())
}

fn bound_mac(conn: &Connection, key: &[u8; 32], side: Side) -> anyhow::Result<Hmac<Sha256>> {
    let mut bound = [0u8; 32];
    conn.export_keying_material(&mut bound, PROOF_LABEL, &[]).map_err(|_| anyhow::anyhow!("no keying material"))?;
    let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(key).expect("HMAC takes any key length");
    mac.update(&bound);
    mac.update(&[side as u8]);
    Ok(mac)
}

/// What each side says first: which file, the proof, who it claims to be, which pieces it has, and other peers
/// sharing the file that the newcomer can try.
pub struct Hello {
    pub root: [u8; 32],
    pub proof: [u8; 32],
    pub user_id: String,
    pub have: Vec<bool>,
    pub known: Vec<EndpointId>, // lint-allow(unbounded-growth): one hello's list, cut to MAX_KNOWN when written
}

impl Hello {
    pub async fn write(&self, out: &mut SendStream) -> anyhow::Result<()> {
        anyhow::ensure!(self.user_id.len() <= MAX_USER_ID, "user id too long");
        let mut buf = Vec::with_capacity(70 + self.have.len() / 8);
        buf.extend_from_slice(&self.root);
        buf.extend_from_slice(&self.proof);
        buf.push(self.user_id.len() as u8);
        buf.extend_from_slice(self.user_id.as_bytes());
        buf.extend_from_slice(&(self.have.len() as u32).to_le_bytes());
        buf.extend(self.have.chunks(8).map(|byte| byte.iter().enumerate().fold(0u8, |b, (i, &h)| b | ((h as u8) << i))));
        let known = &self.known[..self.known.len().min(MAX_KNOWN)];
        buf.push(known.len() as u8);
        for id in known {
            buf.extend_from_slice(id.as_bytes());
        }
        out.write_all(&buf).await?;
        Ok(())
    }

    /// `count_of` gives the piece count of the file `root` names on this side, or None when it isn't shared here.
    /// The peer's bitfield is read only once its length is known to match, so a stranger can't make this side
    /// allocate for a file it made up.
    pub async fn read(input: &mut RecvStream, count_of: impl FnOnce(&[u8; 32]) -> Option<u32>) -> anyhow::Result<Self> {
        let mut root = [0u8; 32];
        input.read_exact(&mut root).await?;
        let count = count_of(&root).ok_or_else(|| anyhow::anyhow!("asked for a file this side doesn't share"))?;
        let mut proof = [0u8; 32];
        input.read_exact(&mut proof).await?;
        let mut len = [0u8; 1];
        input.read_exact(&mut len).await?;
        anyhow::ensure!(len[0] as usize <= MAX_USER_ID, "user id too long");
        let mut user_id = vec![0u8; len[0] as usize];
        input.read_exact(&mut user_id).await?;
        let pieces = read_u32(input).await?;
        anyhow::ensure!(pieces == count, "piece count differs");
        let mut bits = vec![0u8; (pieces as usize).div_ceil(8)];
        input.read_exact(&mut bits).await?;
        let have = (0..pieces as usize).map(|i| bits[i / 8] >> (i % 8) & 1 == 1).collect();
        input.read_exact(&mut len).await?;
        anyhow::ensure!(len[0] as usize <= MAX_KNOWN, "too many peers named");
        let mut known = Vec::with_capacity(len[0] as usize);
        for _ in 0..len[0] {
            let mut id = [0u8; 32];
            input.read_exact(&mut id).await?;
            // A key that isn't a valid point is skipped, not fatal: it's someone else's word.
            known.extend(EndpointId::from_bytes(&id).ok());
        }
        Ok(Self { root, proof, user_id: String::from_utf8(user_id)?, have, known })
    }
}

/// A request, on a stream of its own; the answer is the rest of that stream.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Request {
    Hashes,
    Piece(u32),
}

impl Request {
    pub fn bytes(self) -> [u8; 5] {
        let (tag, index) = match self {
            Request::Hashes => (0, 0),
            Request::Piece(i) => (1, i),
        };
        let mut out = [tag, 0, 0, 0, 0];
        out[1..].copy_from_slice(&index.to_le_bytes());
        out
    }

    pub async fn read(input: &mut RecvStream) -> anyhow::Result<Self> {
        let mut buf = [0u8; 5];
        input.read_exact(&mut buf).await?;
        let index = u32::from_le_bytes(buf[1..].try_into().expect("four bytes"));
        match buf[0] {
            0 => Ok(Request::Hashes),
            1 => Ok(Request::Piece(index)),
            tag => anyhow::bail!("unknown request {tag}"),
        }
    }
}

pub async fn read_u32(input: &mut RecvStream) -> anyhow::Result<u32> {
    let mut buf = [0u8; 4];
    input.read_exact(&mut buf).await?;
    Ok(u32::from_le_bytes(buf))
}
