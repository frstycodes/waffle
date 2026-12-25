//! Opus packets as an Ogg file (RFC 3533 and 7845): one mono stream at 48 kHz.

/// The samples an Opus encoder at 48 kHz holds back at the start, which a player skips.
const PRE_SKIP: u16 = 312;
const SERIAL: u32 = 0x5761_6666;
// A page takes at most this many lacing values; these packets take one or two each.
const PAGE_PACKETS: usize = 50;

const FIRST: u8 = 2;
const LAST: u8 = 4;

// Ogg's CRC: polynomial 0x04c11db7, most significant bit first, starting from nothing.
fn crc(bytes: &[u8]) -> u32 {
    bytes.iter().fold(0u32, |crc, byte| {
        (0..8).fold(crc ^ (u32::from(*byte) << 24), |crc, _| match crc & 0x8000_0000 {
            0 => crc << 1,
            _ => (crc << 1) ^ 0x04c1_1db7,
        })
    })
}

fn page(kind: u8, granule: u64, number: u32, packets: &[&[u8]]) -> Vec<u8> {
    let lacing: Vec<u8> = packets.iter().flat_map(|p| std::iter::repeat_n(255, p.len() / 255).chain([(p.len() % 255) as u8])).collect();
    let mut out = [&b"OggS\0"[..], &[kind], &granule.to_le_bytes(), &SERIAL.to_le_bytes(), &number.to_le_bytes(), &[0; 4], &[lacing.len() as u8], &lacing, &packets.concat()].concat();
    let sum = crc(&out);
    out[22..26].copy_from_slice(&sum.to_le_bytes());
    out
}

/// `packets`, each `frame` samples long, as a whole file.
pub(crate) fn file(packets: &[Vec<u8>], frame: usize) -> Vec<u8> {
    let head = [&b"OpusHead\x01\x01"[..], &PRE_SKIP.to_le_bytes(), &48_000u32.to_le_bytes(), &[0, 0, 0]].concat();
    let vendor = b"Waffle";
    let tags = [&b"OpusTags"[..], &(vendor.len() as u32).to_le_bytes(), vendor, &0u32.to_le_bytes()].concat();
    let mut out = [page(FIRST, 0, 0, &[&head]), page(0, 0, 1, &[&tags])].concat();
    let pages = packets.chunks(PAGE_PACKETS);
    let last = pages.len().saturating_sub(1);
    let mut done = 0;
    for (i, chunk) in pages.enumerate() {
        done += chunk.len() * frame;
        let packets: Vec<&[u8]> = chunk.iter().map(Vec::as_slice).collect();
        out.extend(page(if i == last { LAST } else { 0 }, done as u64, i as u32 + 2, &packets));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_checksum_is_oggs() {
        // CRC-32 with this polynomial, no reflection and no final inversion ("CRC-32/MPEG-2" starting at 0).
        assert_eq!(crc(b""), 0);
        assert_eq!(crc(&[1]), 0x04c1_1db7);
        assert_eq!(crc(&[0, 1]), 0x04c1_1db7);
    }

    #[test]
    fn a_written_file_reads_back() {
        let mut encoder = opus::Encoder::new(48_000, opus::Channels::Mono, opus::Application::Voip).unwrap();
        let tone: Vec<f32> = (0..960).map(|i| (i as f32 * 0.05).sin() * 0.4).collect();
        let packets: Vec<Vec<u8>> = (0..120).map(|_| encoder.encode_vec_float(&tone, 4000).unwrap()).collect();
        let clip = crate::audio::decode(&file(&packets, 960)).unwrap();
        assert!((clip.duration().as_secs_f32() - 2.4).abs() < 0.03, "{:?}", clip.duration());
    }
}
