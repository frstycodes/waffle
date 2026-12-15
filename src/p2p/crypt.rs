// The file as it travels: ChaCha20-Poly1305 over 64 KiB chunks, each chunk one piece, so any piece decrypts and
// verifies on its own (random access for streaming video). The nonce is the piece's index plus a last-piece flag,
// so pieces can't be reordered, dropped from the end or swapped in from another file under the same key.
use chacha20poly1305::{ChaCha20Poly1305, KeyInit, Nonce, aead::Aead};
use sha2::{Digest, Sha256};

pub const CHUNK: usize = 64 * 1024;
pub const TAG: usize = 16;

pub fn seal(key: &[u8; 32], index: u64, last: bool, plain: &[u8]) -> Vec<u8> {
    ChaCha20Poly1305::new(key.into()).encrypt(&nonce(index, last), plain).expect("encrypting into a Vec can't fail")
}

/// None when the piece isn't this file's piece `index` (tampered, out of place, or the wrong key).
pub fn open(key: &[u8; 32], index: u64, last: bool, sealed: &[u8]) -> Option<Vec<u8>> {
    ChaCha20Poly1305::new(key.into()).decrypt(&nonce(index, last), sealed).ok()
}

/// Every sealed piece of `plain`, in order.
#[cfg(test)]
pub fn seal_all(key: &[u8; 32], plain: &[u8]) -> Vec<Vec<u8>> {
    let count = plain.len().div_ceil(CHUNK).max(1);
    (0..count).map(|i| seal(key, i as u64, i + 1 == count, &plain[i * CHUNK..((i + 1) * CHUNK).min(plain.len())])).collect()
}

/// The swarm's name and what each piece is checked against: SHA-256 over the pieces' own SHA-256s.
#[cfg(test)]
pub fn root(pieces: &[Vec<u8>]) -> [u8; 32] {
    root_of(&pieces.iter().map(|p| Sha256::digest(p).into()).collect::<Vec<_>>())
}

/// The same root from the pieces' hashes alone, as a downloader checks the piece list a peer sends.
pub fn root_of(hashes: &[[u8; 32]]) -> [u8; 32] {
    let mut all = Sha256::new();
    for h in hashes {
        all.update(h);
    }
    all.finalize().into()
}

/// How many pieces a file of `size` bytes travels as.
pub fn piece_count(size: u64) -> u64 {
    size.div_ceil(CHUNK as u64).max(1)
}

fn nonce(index: u64, last: bool) -> Nonce {
    let mut n = [0u8; 12];
    n[..8].copy_from_slice(&index.to_le_bytes());
    n[8] = last as u8;
    n.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: [u8; 32] = [3; 32];

    fn file(len: usize) -> Vec<u8> {
        (0..len).map(|i| (i * 31 % 251) as u8).collect()
    }

    #[test]
    fn pieces_open_one_by_one_in_any_order() {
        let plain = file(CHUNK * 2 + 100);
        let pieces = seal_all(&KEY, &plain);
        assert_eq!(pieces.len() as u64, piece_count(plain.len() as u64));
        let last = open(&KEY, 2, true, &pieces[2]).unwrap();
        let first = open(&KEY, 0, false, &pieces[0]).unwrap();
        assert_eq!(first, plain[..CHUNK]);
        assert_eq!(last, plain[CHUNK * 2..]);
    }

    #[test]
    fn a_piece_out_of_place_or_tampered_or_keyed_wrong_is_refused() {
        let pieces = seal_all(&KEY, &file(CHUNK * 3));
        assert!(open(&KEY, 1, false, &pieces[0]).is_none());
        assert!(open(&KEY, 2, false, &pieces[2]).is_none(), "the last piece passed off as a middle one");
        let mut bent = pieces[1].clone();
        bent[5] ^= 1;
        assert!(open(&KEY, 1, false, &bent).is_none());
        assert!(open(&[4; 32], 1, false, &pieces[1]).is_none());
    }

    #[test]
    fn the_root_names_exactly_these_pieces() {
        let pieces = seal_all(&KEY, &file(CHUNK + 1));
        let mut other = pieces.clone();
        other.swap(0, 1);
        assert_ne!(root(&pieces), root(&other));
        assert_eq!(root(&pieces), root(&seal_all(&KEY, &file(CHUNK + 1))));
    }

    #[test]
    fn an_empty_file_is_one_piece() {
        let pieces = seal_all(&KEY, &[]);
        assert_eq!(pieces.len(), 1);
        assert_eq!(open(&KEY, 0, true, &pieces[0]).unwrap(), Vec::<u8>::new());
    }
}
