// AAC without the system's encoder, for the files Waffle writes on Windows: Media Foundation's takes no less than
// 96 kbps, more than a long video squeezed under the upload limit has to spare.
use rusty_aac::{AacEncoder, AacEncoderConfig};

/// Samples of each channel in a packet.
pub const FRAMES: usize = 1024;

pub struct Encoder {
    encoder: AacEncoder,
    rate: u32,
    channels: u16,
    // Waiting for the packet of lead-in to pass: silence put before the first sample.
    leading: bool,
}

impl Encoder {
    pub fn new(rate: u32, channels: u16, bitrate: u32) -> Self {
        let mut encoder = AacEncoder::new(AacEncoderConfig { bitrate_bps: bitrate, ..AacEncoderConfig::default() });
        encoder.set_streaming(true);
        Self { encoder, rate, channels, leading: true }
    }

    /// Takes interleaved samples in -1..1 and gives back the packets they complete.
    pub fn push(&mut self, samples: &[f32]) -> Result<Vec<Vec<u8>>, String> {
        self.encoder.push_pcm(samples, self.channels, self.rate).map_err(|e| e.to_string())?;
        Ok(self.ready())
    }

    pub fn finish(mut self) -> Vec<Vec<u8>> {
        self.encoder.finish();
        self.ready()
    }

    fn ready(&mut self) -> Vec<Vec<u8>> {
        let mut packets: Vec<Vec<u8>> = std::iter::from_fn(|| self.encoder.next_packet().ok()).map(|packet| packet.data).collect();
        if self.leading && !packets.is_empty() {
            packets.remove(0);
            self.leading = false;
        }
        packets
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sound_comes_back_where_it_was() {
        const RATE: u32 = 48_000;
        for (channels, bitrate) in [(2, 192_000), (1, 32_000)] {
            // Quiet for half a second, then a tone.
            let tone: Vec<f32> = (0..RATE).flat_map(|n| vec![if n < RATE / 2 { 0. } else { (n as f32 * 0.0576).sin() * 0.5 }; usize::from(channels)]).collect();
            let mut encoder = Encoder::new(RATE, channels, bitrate);
            let mut packets = Vec::new();
            for part in tone.chunks(960 * usize::from(channels)) {
                packets.extend(encoder.push(part).unwrap());
            }
            packets.extend(encoder.finish());
            let bytes: usize = packets.iter().map(Vec::len).sum();
            assert!((bytes * 8) as u32 <= bitrate * 11 / 10, "{bitrate} asked, {} given", bytes * 8);
            let mut decoder = rusty_aac::AacDecoder::with_config_bytes(&rusty_aac::audio_specific_config_bytes(RATE, channels)).unwrap();
            let heard: Vec<f32> = packets.iter().flat_map(|packet| decoder.decode(packet, None).unwrap().samples).collect();
            let begins = heard.iter().position(|s| s.abs() > 0.2).unwrap() / usize::from(channels);
            assert!(begins.abs_diff(RATE as usize / 2) < 200, "{begins}");
            assert!((heard.len() / usize::from(channels)).abs_diff(RATE as usize) <= FRAMES, "{}", heard.len());
        }
    }
}
