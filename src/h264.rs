// Discord's GIFs are H.264 in MP4: the video track is demuxed with `mp4` and decoded with OpenH264, and pictures come out in
// the order they're shown, each with its time. Videos have their own player (`playback`).
use std::{io::Cursor, ops::ControlFlow, time::Duration};

use image::{RgbaImage, imageops::FilterType};
use openh264::{
    OpenH264API,
    decoder::{DecodedYUV, Decoder, DecoderConfig, Flush},
    formats::YUVSource,
};

pub struct Track<B> {
    reader: mp4::Mp4Reader<Cursor<B>>,
    id: u32,
    timescale: u64,
    header: Vec<u8>,
    // When each picture is shown, in decode order: ticks from the first one.
    samples: Vec<u64>,
    end: u64,
}

impl<B: AsRef<[u8]>> Track<B> {
    pub fn open(bytes: B) -> Result<Self, String> {
        let err = |e: mp4::Error| e.to_string();
        let size = bytes.as_ref().len() as u64;
        let reader = mp4::Mp4Reader::read_header(Cursor::new(bytes), size).map_err(err)?;
        let Some(track) = reader.tracks().values().find(|t| matches!(t.media_type(), Ok(mp4::MediaType::H264))) else {
            return Err("not H.264".into());
        };
        if reader.is_fragmented() {
            return Err("fragmented".into());
        }
        // An `avc3` clip keeps its parameter sets in the stream, so the decoder finds them in the keyframes.
        let mut header = Vec::new();
        if let (Ok(sps), Ok(pps)) = (track.sequence_parameter_set(), track.picture_parameter_set()) {
            for set in [sps, pps] {
                header.extend_from_slice(&[0, 0, 0, 1]);
                header.extend_from_slice(set);
            }
        }
        let stbl = &track.trak.mdia.minf.stbl;
        let (samples, end) = sample_table(
            stbl.stts.entries.iter().map(|e| (e.sample_count, e.sample_delta)),
            stbl.ctts.iter().flat_map(|c| &c.entries).map(|e| (e.sample_count, e.sample_offset)),
            // No sample is smaller than a byte, so a table claiming more than the file holds is made up.
            (stbl.stsz.sample_count as usize).min(size as usize),
        );
        let (id, timescale) = (track.track_id(), u64::from(track.timescale().max(1)));
        Ok(Self { reader, id, timescale, header, samples, end })
    }

    pub fn duration(&self) -> Duration {
        self.time(self.end)
    }

    fn time(&self, ticks: u64) -> Duration {
        Duration::from_micros(ticks * 1_000_000 / self.timescale)
    }

    // Decodes from sample `from` (a keyframe) to the end, handing `show` each picture with its time;
    // `show` breaks to stop early.
    pub fn decode(&mut self, from: usize, mut show: impl FnMut(Duration, &DecodedYUV) -> ControlFlow<()>) -> Result<(), String> {
        // The default flushes after every packet, forcing pictures out before the B-frames that reference
        // them arrive; the decoder then errors on every packet after. Without it, it reorders them itself.
        let config = DecoderConfig::new().flush_after_decode(Flush::NoFlush);
        let mut decoder = Decoder::with_api_config(OpenH264API::from_source(), config).map_err(|e| e.to_string())?;
        // Pictures leave the decoder in display order, so each one takes the earliest time still waiting.
        let mut waiting: Vec<u64> = Vec::new();
        for index in from..self.samples.len() {
            let Some(sample) = self.reader.read_sample(self.id, index as u32 + 1).map_err(|e| e.to_string())? else { continue };
            let mut unit = if index == from { self.header.clone() } else { Vec::new() };
            unit.extend(annex_b(&sample.bytes));
            let pts = self.samples[index];
            waiting.push(pts);
            match decoder.decode(&unit) {
                Ok(Some(yuv)) => {
                    if let Some(at) = take_earliest(&mut waiting)
                        && show(self.time(at), &yuv).is_break()
                    {
                        return Ok(());
                    }
                }
                Ok(None) => {}
                Err(_) => waiting.retain(|p| *p != pts),
            }
        }
        for yuv in decoder.flush_remaining().unwrap_or_default() {
            if let Some(at) = take_earliest(&mut waiting)
                && show(self.time(at), &yuv).is_break()
            {
                break;
            }
        }
        Ok(())
    }
}

fn take_earliest(waiting: &mut Vec<u64>) -> Option<u64> {
    let (i, _) = waiting.iter().enumerate().min_by_key(|(_, t)| **t)?;
    Some(waiting.swap_remove(i))
}

// Builds each sample's display time from the track's time-to-sample (stts) and
// composition offset (ctts) tables, plus where the clip ends. Times start at the
// first shown picture, as the edit list encoders write for B-frame offsets would have them.
fn sample_table(deltas: impl Iterator<Item = (u32, u32)>, offsets: impl Iterator<Item = (u32, i32)>, most: usize) -> (Vec<u64>, u64) {
    let mut times: Vec<(i64, u32)> = Vec::new();
    let mut dts = 0i64;
    for (count, delta) in deltas {
        for _ in 0..(count as usize).min(most - times.len()) {
            times.push((dts, delta));
            dts += i64::from(delta);
        }
    }
    let mut index = 0;
    for (count, offset) in offsets {
        for (t, _) in times.iter_mut().skip(index).take(count as usize) {
            *t += i64::from(offset);
        }
        index = index.saturating_add(count as usize);
    }
    let first = times.iter().map(|(t, _)| *t).min().unwrap_or(0);
    let end = times.iter().map(|(t, d)| t - first + i64::from(*d)).max().unwrap_or(0) as u64;
    let samples = times.iter().map(|(t, _)| (t - first) as u64).collect();
    (samples, end)
}

// A picture as gpui draws it (BGRA), no wider than `max_width`.
pub fn bgra(yuv: &DecodedYUV, max_width: u32) -> Option<RgbaImage> {
    let (w, h) = yuv.dimensions();
    let mut pixels = vec![0u8; yuv.rgba8_len()];
    yuv.write_rgba8(&mut pixels);
    let mut picture = RgbaImage::from_raw(w as u32, h as u32, pixels)?;
    if picture.width() > max_width {
        let height = picture.height() * max_width / picture.width();
        picture = image::imageops::resize(&picture, max_width, height.max(1), FilterType::Triangle);
    }
    picture.pixels_mut().for_each(|p| p.0.swap(0, 2));
    Some(picture)
}

// MP4 stores NAL units behind 4-byte big-endian lengths; the decoder wants start codes.
fn annex_b(mut avcc: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(avcc.len() + 16);
    while avcc.len() >= 4 {
        let len = u32::from_be_bytes([avcc[0], avcc[1], avcc[2], avcc[3]]) as usize;
        let Some(unit) = avcc.get(4..4 + len) else { break };
        out.extend_from_slice(&[0, 0, 0, 1]);
        out.extend_from_slice(unit);
        avcc = &avcc[4 + len..];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(bytes: &[u8]) -> Vec<Duration> {
        let mut track = Track::open(bytes).expect("opens");
        let mut times = Vec::new();
        track
            .decode(0, |at, _| {
                times.push(at);
                ControlFlow::Continue(())
            })
            .expect("decodes");
        times
    }

    // High profile with two B-frames between references: every picture decodes, in display order.
    #[test]
    fn b_frames_decode_in_display_order() {
        let times = shown(include_bytes!("../testdata/video-aac.mp4"));
        assert_eq!(times.len(), 20);
        assert!(times.windows(2).all(|w| w[0] < w[1]), "{times:?}");
        assert_eq!(times[0], Duration::ZERO);
        assert_eq!(times[19], Duration::from_millis(1900));
        let gif = shown(include_bytes!("../testdata/gifv-bframes.mp4"));
        assert_eq!(gif.len(), 15);
    }

    #[test]
    fn sample_table_applies_offsets() {
        // I P B B as stored (decode order), shown I B B P: offsets push the P past both Bs.
        let (samples, end) = sample_table([(4, 10)].into_iter(), [(1, 10), (1, 30), (2, 0)].into_iter(), 4);
        assert_eq!((samples.as_slice(), end), ([0, 30, 10, 20].as_slice(), 40));
        assert_eq!(sample_table([(u32::MAX, 5)].into_iter(), [(u32::MAX, 0)].into_iter(), 3).0.len(), 3);
    }

    #[test]
    fn avcc_to_annex_b() {
        assert_eq!(annex_b(&[0, 0, 0, 2, 9, 9, 0, 0, 0, 1, 7]), [0, 0, 0, 1, 9, 9, 0, 0, 0, 1, 7]);
        assert_eq!(annex_b(&[0, 0, 0, 9, 1]), Vec::<u8>::new());
    }
}
