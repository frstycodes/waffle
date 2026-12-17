use aes_gcm::{Aes256Gcm, aead::{Aead, KeyInit, Payload}};
use chacha20poly1305::XChaCha20Poly1305;

pub const HEADER_LEN: usize = 12;
pub const OPUS_PAYLOAD_TYPE: u8 = 120;
pub const H264_PAYLOAD_TYPE: u8 = 101;
pub const H264_RTX_PAYLOAD_TYPE: u8 = 102;
// urn:3gpp:video-orientation (CVO): a phone's camera turned sideways is sent unrotated with this.
// Discord's UDP protocol never negotiates extmap ids; a phone's stream carries 2 toffset, 3 abs-send-time,
// 4 CVO (one byte, on each frame's last packet), 5 transport-cc. `WAFFLE_VOICE_DEBUG` logs the ids it sees.
pub const VIDEO_ORIENTATION_ID: u8 = 4;
// transport-wide-cc: the server's sequence number across every packet it sends us, audio included.
pub const TRANSPORT_CC_ID: u8 = 5;
const NONCE_SUFFIX_LEN: usize = 4;
const DISCOVERY_LEN: usize = 74;

// Preference order; Discord requires clients to support xchacha, aes-gcm is preferred when offered.
pub const MODES: [&str; 2] = ["aead_aes256_gcm_rtpsize", "aead_xchacha20_poly1305_rtpsize"];

pub fn discovery_request(ssrc: u32) -> [u8; DISCOVERY_LEN] {
    let mut packet = [0u8; DISCOVERY_LEN];
    packet[0..2].copy_from_slice(&1u16.to_be_bytes());
    packet[2..4].copy_from_slice(&70u16.to_be_bytes());
    packet[4..8].copy_from_slice(&ssrc.to_be_bytes());
    packet
}

pub fn discovery_response(packet: &[u8]) -> Option<(String, u16)> {
    if packet.len() < DISCOVERY_LEN || packet[0..2] != 2u16.to_be_bytes() {
        return None;
    }
    let address = &packet[8..72];
    let end = address.iter().position(|&b| b == 0).unwrap_or(address.len());
    let ip = std::str::from_utf8(&address[..end]).ok()?.to_owned();
    Some((ip, u16::from_be_bytes([packet[72], packet[73]])))
}

pub fn header(payload_type: u8, marker: bool, sequence: u16, timestamp: u32, ssrc: u32) -> [u8; HEADER_LEN] {
    let mut h = [0u8; HEADER_LEN];
    h[0] = 0x80;
    h[1] = payload_type | if marker { 0x80 } else { 0 };
    h[2..4].copy_from_slice(&sequence.to_be_bytes());
    h[4..8].copy_from_slice(&timestamp.to_be_bytes());
    h[8..12].copy_from_slice(&ssrc.to_be_bytes());
    h
}

// rtpsize RTCP: these 8 header bytes are the AAD, left in the clear (Discord's `HeaderLength`,
// read in discord_voice.node 0.0.422).
pub const RTCP_HEADER_LEN: usize = 8;

pub fn is_rtcp(packet: &[u8]) -> bool {
    // RFC 5761: RTCP packet types occupy 192–223 in the byte where RTP keeps marker + payload type.
    packet.len() > 1 && (192..=223).contains(&packet[1])
}

pub enum Cipher {
    Aes(Box<Aes256Gcm>),
    XChaCha(Box<XChaCha20Poly1305>),
}

impl Cipher {
    pub fn new(mode: &str, key: &[u8]) -> Option<Self> {
        match mode {
            "aead_aes256_gcm_rtpsize" => Aes256Gcm::new_from_slice(key).ok().map(|c| Self::Aes(Box::new(c))),
            "aead_xchacha20_poly1305_rtpsize" => XChaCha20Poly1305::new_from_slice(key).ok().map(|c| Self::XChaCha(Box::new(c))),
            _ => None,
        }
    }

    // rtpsize: the unencrypted header is the AAD, the 32-bit counter sits at the front of a
    // zero-padded nonce and is appended to the packet in the clear.
    pub fn seal(&self, header: &[u8], payload: &[u8], counter: u32) -> Option<Vec<u8>> {
        let sealed = self.apply(header, payload, counter, true)?;
        let mut packet = Vec::with_capacity(header.len() + sealed.len() + NONCE_SUFFIX_LEN);
        packet.extend_from_slice(header);
        packet.extend_from_slice(&sealed);
        packet.extend_from_slice(&counter.to_be_bytes());
        Some(packet)
    }

    // The RTP extension header (4 bytes) is part of the AAD; its body is encrypted and stripped here,
    // so the rtp crate's header parser (which reads the body) can't take this header as it arrives.
    pub fn open(&self, packet: &[u8]) -> Option<::rtp::packet::Packet> {
        if packet.len() < HEADER_LEN + NONCE_SUFFIX_LEN || packet[0] >> 6 != 2 {
            return None;
        }
        let csrc_count = (packet[0] & 0x0f) as usize;
        let has_extension = packet[0] & 0x10 != 0;
        let mut aad_len = HEADER_LEN + csrc_count * 4;
        if has_extension {
            aad_len += 4;
        }
        let body_end = packet.len() - NONCE_SUFFIX_LEN;
        if aad_len > body_end {
            return None;
        }
        let counter = u32::from_be_bytes(packet[body_end..].try_into().ok()?);
        let mut plain = self.apply(&packet[..aad_len], &packet[aad_len..body_end], counter, false)?;
        // Padding sits inside the encrypted payload; its last byte is the padding length.
        if packet[0] & 0x20 != 0 {
            let padding = *plain.last()? as usize;
            plain.truncate(plain.len().checked_sub(padding)?);
        }
        let mut extensions = Vec::new();
        if has_extension {
            let words = u16::from_be_bytes([packet[aad_len - 2], packet[aad_len - 1]]) as usize;
            if words * 4 > plain.len() {
                return None;
            }
            // RFC 8285: libwebrtc moves the whole block to the two-byte form (0x100X) as soon as one element
            // needs it (an id over 14 or a payload over 16 bytes), so CVO can arrive in either.
            extensions = match [packet[aad_len - 4], packet[aad_len - 3] & 0xf0] {
                [0xbe, 0xd0] if packet[aad_len - 3] == 0xde => one_byte_extensions(&plain[..words * 4]),
                [0x10, 0x00] => two_byte_extensions(&plain[..words * 4]),
                _ => Vec::new(),
            };
            plain.drain(..words * 4);
        }
        let header = ::rtp::header::Header {
            version: 2,
            extension: !extensions.is_empty(),
            extension_profile: ::rtp::header::EXTENSION_PROFILE_ONE_BYTE,
            extensions,
            marker: packet[1] & 0x80 != 0,
            payload_type: packet[1] & 0x7f,
            sequence_number: u16::from_be_bytes([packet[2], packet[3]]),
            timestamp: u32::from_be_bytes(packet[4..8].try_into().ok()?),
            ssrc: u32::from_be_bytes(packet[8..12].try_into().ok()?),
            ..Default::default()
        };
        Some(::rtp::packet::Packet { header, payload: plain.into() })
    }

    // RTCP under rtpsize: the 8-byte RTCP header is the AAD. Returns header + decrypted body.
    pub fn open_rtcp(&self, packet: &[u8]) -> Option<Vec<u8>> {
        let body_end = packet.len().checked_sub(NONCE_SUFFIX_LEN)?;
        if body_end < RTCP_HEADER_LEN {
            return None;
        }
        let counter = u32::from_be_bytes(packet[body_end..].try_into().ok()?);
        let mut rtcp = packet[..RTCP_HEADER_LEN].to_vec();
        rtcp.extend(self.apply(&packet[..RTCP_HEADER_LEN], &packet[RTCP_HEADER_LEN..body_end], counter, false)?);
        Some(rtcp)
    }

    fn apply(&self, aad: &[u8], msg: &[u8], counter: u32, encrypt: bool) -> Option<Vec<u8>> {
        let payload = Payload { msg, aad };
        match self {
            Self::Aes(c) => {
                let mut nonce = [0u8; 12];
                nonce[..4].copy_from_slice(&counter.to_be_bytes());
                if encrypt { c.encrypt(&nonce.into(), payload) } else { c.decrypt(&nonce.into(), payload) }.ok()
            }
            Self::XChaCha(c) => {
                let mut nonce = [0u8; 24];
                nonce[..4].copy_from_slice(&counter.to_be_bytes());
                if encrypt { c.encrypt(&nonce.into(), payload) } else { c.decrypt(&nonce.into(), payload) }.ok()
            }
        }
    }
}

// RFC 8285 two-byte header elements: an id byte, a length byte, then that many bytes; a zero id is padding.
fn two_byte_extensions(block: &[u8]) -> Vec<::rtp::header::Extension> {
    let mut extensions = Vec::new();
    let mut at = 0;
    while let Some(&id) = block.get(at) {
        at += 1;
        if id == 0 {
            continue;
        }
        let Some(&len) = block.get(at) else { break };
        at += 1;
        let Some(payload) = block.get(at..at + len as usize) else { break };
        extensions.push(::rtp::header::Extension { id, payload: bytes::Bytes::copy_from_slice(payload) });
        at += len as usize;
    }
    extensions
}

// RFC 8285 one-byte header elements. The rtp crate's own parser panics on an element that runs past
// the packet, so untrusted bytes go through this bounds-checked one.
fn one_byte_extensions(block: &[u8]) -> Vec<::rtp::header::Extension> {
    let mut extensions = Vec::new();
    let mut at = 0;
    while let Some(&b) = block.get(at) {
        at += 1;
        if b == 0 {
            continue;
        }
        let (id, len) = (b >> 4, (b & 0x0f) as usize + 1);
        let Some(payload) = block.get(at..at + len).filter(|_| id != 15) else { break };
        extensions.push(::rtp::header::Extension { id, payload: bytes::Bytes::copy_from_slice(payload) });
        at += len;
    }
    extensions
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovery_round_trip() {
        let req = discovery_request(0xdead_beef);
        assert_eq!(&req[..8], &[0, 1, 0, 70, 0xde, 0xad, 0xbe, 0xef]);

        let mut res = req;
        res[1] = 2;
        res[8..8 + 11].copy_from_slice(b"203.0.113.9");
        res[72..74].copy_from_slice(&50_004u16.to_be_bytes());
        assert_eq!(discovery_response(&res), Some(("203.0.113.9".into(), 50_004)));
        assert_eq!(discovery_response(&req), None);
    }

    #[test]
    fn rtp_header_layout() {
        let h = header(OPUS_PAYLOAD_TYPE, false, 0x0102, 0x0304_0506, 0x0708_090a);
        assert_eq!(header(H264_PAYLOAD_TYPE, true, 0, 0, 0)[1], 0x80 | 101);
        assert_eq!(h, [0x80, 0x78, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10]);
        assert!(!is_rtcp(&h));
        assert!(is_rtcp(&[0x81, 201, 0, 0]));
    }

    #[test]
    fn rtcp_seals_with_its_header_in_the_clear() {
        use webrtc_util::Marshal;
        let pli = rtcp::payload_feedbacks::picture_loss_indication::PictureLossIndication { sender_ssrc: 1, media_ssrc: 2 }.marshal().unwrap();
        assert!(is_rtcp(&pli));
        let cipher = Cipher::new(MODES[0], &[3u8; 32]).unwrap();
        let (header, body) = pli.split_at(RTCP_HEADER_LEN);
        let sealed = cipher.seal(header, body, 7).unwrap();
        assert_eq!(&sealed[..RTCP_HEADER_LEN], header, "the header travels unencrypted");
        assert_eq!(cipher.open_rtcp(&sealed).unwrap(), pli);
    }

    #[test]
    fn seal_open_round_trip_both_modes() {
        for mode in MODES {
            let cipher = Cipher::new(mode, &[7u8; 32]).unwrap();
            let packet = cipher.seal(&header(OPUS_PAYLOAD_TYPE, false, 9, 960, 42), b"opus", 5).unwrap();
            let got = cipher.open(&packet).unwrap();
            assert_eq!((got.header.ssrc, got.header.payload_type, got.header.marker, got.header.sequence_number), (42, OPUS_PAYLOAD_TYPE, false, 9));
            assert_eq!(&got.payload[..], b"opus");

            let mut tampered = packet.clone();
            tampered[3] ^= 1;
            assert!(cipher.open(&tampered).is_none(), "{mode}: header is authenticated");
        }
    }

    #[test]
    fn open_strips_padding() {
        let cipher = Cipher::new(MODES[0], &[2u8; 32]).unwrap();
        let mut aad = header(OPUS_PAYLOAD_TYPE, false, 1, 2, 3).to_vec();
        aad[0] |= 0x20;
        let packet = cipher.seal(&aad, &[b'h', b'i', 0, 0, 3], 0).unwrap();
        assert_eq!(&cipher.open(&packet).unwrap().payload[..], b"hi");
    }

    #[test]
    fn open_strips_encrypted_extension_body() {
        let cipher = Cipher::new(MODES[0], &[1u8; 32]).unwrap();
        let mut aad = header(OPUS_PAYLOAD_TYPE, false, 1, 2, 3).to_vec();
        aad[0] |= 0x10;
        aad.extend_from_slice(&[0xbe, 0xde, 0, 1]);
        let packet = cipher.seal(&aad, &[0xaa, 0xbb, 0xcc, 0xdd, b'h', b'i'], 0).unwrap();
        assert_eq!(&cipher.open(&packet).unwrap().payload[..], b"hi");
    }

    #[test]
    fn open_reads_video_orientation() {
        let cipher = Cipher::new(MODES[0], &[1u8; 32]).unwrap();
        let mut aad = header(H264_PAYLOAD_TYPE, true, 1, 2, 3).to_vec();
        aad[0] |= 0x10;
        aad.extend_from_slice(&[0xbe, 0xde, 0, 2]);
        // abs-send-time (id 3, 3 bytes), padding, then CVO (id 4, 1 byte) saying 90°, padding.
        let body = [0x32, 9, 9, 9, 0, VIDEO_ORIENTATION_ID << 4, 0b01, 0, b'h', b'i'];
        let opened = cipher.open(&cipher.seal(&aad, &body, 0).unwrap()).unwrap();
        assert_eq!(&opened.payload[..], b"hi");
        assert_eq!(opened.header.get_extension(VIDEO_ORIENTATION_ID).as_deref(), Some(&[0b01][..]));
        assert_eq!(opened.header.get_extension(3).as_deref(), Some(&[9, 9, 9][..]));
        assert!(one_byte_extensions(&[0x35, 1]).is_empty(), "an element past the block is dropped, not read");
    }

    #[test]
    fn open_reads_video_orientation_from_a_two_byte_block() {
        let cipher = Cipher::new(MODES[0], &[1u8; 32]).unwrap();
        let mut aad = header(H264_PAYLOAD_TYPE, true, 1, 2, 3).to_vec();
        aad[0] |= 0x10;
        aad.extend_from_slice(&[0x10, 0x00, 0, 6]);
        // A 17-byte element (id 22) forces the two-byte form; padding; then CVO saying 270°; padding to a word.
        let mut body = vec![22, 17];
        body.extend_from_slice(&[7; 17]);
        body.extend_from_slice(&[0, VIDEO_ORIENTATION_ID, 1, 0b11, 0]);
        assert_eq!(body.len(), 24);
        body.extend_from_slice(b"hi");
        let opened = cipher.open(&cipher.seal(&aad, &body, 0).unwrap()).unwrap();
        assert_eq!(&opened.payload[..], b"hi");
        assert_eq!(opened.header.get_extension(VIDEO_ORIENTATION_ID).as_deref(), Some(&[0b11][..]));
        assert_eq!(opened.header.get_extension(22).map(|p| p.len()), Some(17));
        assert!(two_byte_extensions(&[13, 4, 1]).is_empty(), "an element past the block is dropped, not read");
    }
}
