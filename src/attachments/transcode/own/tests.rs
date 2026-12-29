use std::{cell::Cell, path::PathBuf};

use super::*;
use crate::attachments::watch::Tier;

#[derive(Default)]
struct Taken {
    pictures: Vec<(i64, usize)>,
    sounds: Vec<(i64, Vec<u8>)>,
    ended: bool,
}

impl Output for Taken {
    fn picture(&mut self, at: i64, nv12: &[u8]) -> Result<(), String> {
        self.pictures.push((at, nv12.len()));
        Ok(())
    }

    fn sound(&mut self, at: i64, packet: &[u8]) -> Result<(), String> {
        assert!(!self.ended, "sound after its end");
        self.sounds.push((at, packet.to_vec()));
        Ok(())
    }

    fn end_sound(&mut self) -> Result<(), String> {
        self.ended = true;
        Ok(())
    }
}

fn clip() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("testdata/video-aac.mp4")
}

fn plan(audio_bps: u32) -> Plan {
    Plan { width: 96, height: 54, video_bps: 200_000, audio_bps, tier: Tier::Soft }
}

#[test]
fn a_video_is_handed_on_whole_and_in_part() {
    let path = clip();
    let about = Whole::open(&path).unwrap().about();
    assert!((about.fps - 10.).abs() < 0.1, "{} a second", about.fps);
    let part = (about.secs * 0.25, about.secs * 0.75);
    for (range, audio) in [(None, 128_000), (Some(part), 128_000), (Some(part), 32_000)] {
        let secs = range.map_or(about.secs, |(from, to)| to - from);
        let done = Cell::new(0f32);
        let taken = reencode(&path, &plan(audio), range, |f| done.set(f), |format| {
            assert_eq!(format.sound.unwrap().channels, if audio < STEREO_FROM { 1 } else { 2 });
            Ok(Taken::default())
        })
        .unwrap();
        assert_eq!(taken.pictures[0].0, 0, "it starts with a picture up");
        assert!(taken.pictures.is_sorted_by(|a, b| a.0 < b.0));
        assert!(taken.pictures.iter().all(|(_, bytes)| *bytes == 96 * 54 * 3 / 2));
        let expected = secs * about.fps;
        assert!((taken.pictures.len() as f64 - expected).abs() <= 2., "{} pictures, {expected} expected", taken.pictures.len());
        let heard = taken.sounds.len() as f64 * aac::FRAMES as f64 / f64::from(SOUND_RATE);
        assert!((heard - secs).abs() < 0.1, "{heard} of {secs} seconds heard");
        assert!(taken.ended && done.get() > 0.8);
    }
}

// The same moment looks the same whichever reads it.
#[cfg(target_os = "macos")]
#[test]
fn it_reads_what_macos_reads() {
    let path = clip();
    let (ours, theirs) = (probe(&path).unwrap(), super::super::mac::probe(&path).unwrap());
    assert_eq!((ours.width, ours.height), (theirs.width, theirs.height));
    assert!((ours.secs - theirs.secs).abs() < 0.1, "{} and {}", ours.secs, theirs.secs);
    let (ours, theirs) = (frames(&path, 3, 54), super::super::mac::frames(&path, 3, 54));
    assert_eq!((ours.len(), theirs.len()), (3, 3));
    for (a, b) in ours.iter().zip(&theirs) {
        assert_eq!(a.dimensions(), b.dimensions());
        let apart: u64 = a.as_raw().iter().zip(b.as_raw()).map(|(a, b)| u64::from(a.abs_diff(*b))).sum();
        assert!(apart / (a.as_raw().len() as u64) < 12, "{} apart on average", apart / a.as_raw().len() as u64);
    }
}

// A real one: `WAFFLE_TEST_VIDEO=clip.mov cargo test reads_a_real_video -- --ignored`.
#[test]
#[ignore]
fn reads_a_real_video() {
    let path = PathBuf::from(std::env::var("WAFFLE_TEST_VIDEO").expect("WAFFLE_TEST_VIDEO names a video"));
    let about = Whole::open(&path).unwrap().about();
    let taken = reencode(&path, &plan(128_000), None, |_| {}, |_| Ok(Taken::default())).unwrap();
    eprintln!("{about:?}: {} pictures, {} packets", taken.pictures.len(), taken.sounds.len());
    if let Some(dir) = std::env::var_os("WAFFLE_KEEP_FRAMES") {
        for (n, mut frame) in frames(&path, 3, 360).into_iter().enumerate() {
            frame.pixels_mut().for_each(|p| p.0.swap(0, 2));
            frame.save(PathBuf::from(&dir).join(format!("{n}.png"))).unwrap();
        }
    }
}

#[test]
fn colours_become_limited_range() {
    let picture = |bgra: [u8; 4]| RgbaImage::from_pixel(2, 2, image::Rgba(bgra));
    let mut out = Vec::new();
    for (hd, bgra, expected) in [
        (false, [0, 0, 0, 255], [16, 128, 128]),
        (true, [0, 0, 0, 255], [16, 128, 128]),
        (false, [255, 255, 255, 255], [235, 128, 128]),
        (true, [255, 255, 255, 255], [235, 128, 128]),
        (false, [0, 0, 255, 255], [82, 90, 240]),
        (true, [0, 0, 255, 255], [63, 102, 240]),
    ] {
        to_nv12(&picture(bgra), hd, &mut out);
        assert_eq!(out.len(), 6);
        for (got, want) in [out[0], out[4], out[5]].into_iter().zip(expected) {
            assert!(got.abs_diff(want) <= 1, "hd {hd} {bgra:?}: {out:?}, not {expected:?}");
        }
    }
}
