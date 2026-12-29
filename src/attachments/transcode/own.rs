// A video read by the app's own player, so whatever plays here can be compressed here, iPhones' HEVC included, and handed
// on picture by picture with its sound already encoded. What writes the file is the system's (`Output`).
#![cfg_attr(not(target_os = "windows"), allow(dead_code))]
use std::{ops::ControlFlow, path::Path};

use image::RgbaImage;

use super::{Plan, Probe};
use crate::{
    playback::{SOUND_RATE, Whole},
    voice::clips::aac,
};

const SECOND: f64 = 1_000_000.;
// Below this many bits a second two channels sound worse than one.
const STEREO_FROM: u32 = 96_000;
// High definition's colours start at this height; players guess by it when a file doesn't say.
const HD: u32 = 720;

pub fn probe(path: &Path) -> Result<Probe, String> {
    let about = Whole::open(path)?.about();
    Ok(Probe { width: about.width, height: about.height, secs: about.secs, video_bps: about.bps })
}

/// `n` frames spread across the video, each `height` pixels tall and turned upright, as BGRA for gpui.
pub fn frames(path: &Path, n: usize, height: u32) -> Vec<RgbaImage> {
    let Ok(mut file) = Whole::open(path) else { return Vec::new() };
    let secs = file.about().secs;
    (0..n).filter_map(|i| picture(&mut file, secs * (i as f64 + 0.5) / n as f64, height)).collect()
}

/// The frame at `at` seconds, `height` pixels tall and upright: the clip dialog's preview of a handle.
pub fn still(path: &Path, at: f64, height: u32) -> Option<RgbaImage> {
    picture(&mut Whole::open(path).ok()?, at, height)
}

fn picture(file: &mut Whole, at: f64, height: u32) -> Option<RgbaImage> {
    let about = file.about();
    let width = (f64::from(about.width) * f64::from(height) / f64::from(about.height.max(1))).round().max(1.) as u32;
    file.picture(micros(at), (width, height))
}

fn micros(secs: f64) -> i64 {
    (secs.max(0.) * SECOND) as i64
}

pub struct Format {
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub video_bps: u32,
    pub hd_colour: bool,
    pub sound: Option<SoundFormat>,
}

#[derive(Clone, Copy)]
pub struct SoundFormat {
    pub rate: u32,
    pub channels: u16,
    pub bps: u32,
}

/// The file being written.
pub trait Output {
    // An NV12 picture, shown from `at` microseconds.
    fn picture(&mut self, at: i64, nv12: &[u8]) -> Result<(), String>;
    // A raw AAC packet.
    fn sound(&mut self, at: i64, packet: &[u8]) -> Result<(), String>;
    // No more sound is coming.
    fn end_sound(&mut self) -> Result<(), String>;
}

/// Puts `range` (start, end in seconds; the whole video when None) of `path` through the output `open` makes, as planned,
/// calling `progress` with 0..1 as it goes.
pub fn reencode<O: Output>(path: &Path, plan: &Plan, range: Option<(f64, f64)>, progress: impl Fn(f32), open: impl FnOnce(&Format) -> Result<O, String>) -> Result<O, String> {
    let mut file = Whole::open(path)?;
    let about = file.about();
    let (start, end) = range.unwrap_or((0., about.secs));
    let span = (micros(start), micros(end));
    let sound = SoundFormat { rate: SOUND_RATE, channels: if plan.audio_bps < STEREO_FROM { 1 } else { 2 }, bps: plan.audio_bps };
    // All of the sound first: it's small once encoded, and is then there whenever the picture catches up with it.
    let mut encoder = aac::Encoder::new(sound.rate, sound.channels, sound.bps);
    let mut packets = Vec::new();
    file.sound(span, &mut |stereo| {
        packets.extend(match sound.channels {
            1 => encoder.push(&stereo.as_chunks::<2>().0.iter().map(|[l, r]| (l + r) / 2.).collect::<Vec<_>>())?,
            _ => encoder.push(stereo)?,
        });
        Ok(())
    })?;
    packets.extend(encoder.finish());

    let format = Format {
        width: plan.width,
        height: plan.height,
        fps: about.fps,
        video_bps: plan.video_bps.min(about.bps),
        hd_colour: plan.height >= HD,
        sound: (!packets.is_empty()).then_some(sound),
    };
    let mut out = open(&format)?;
    let time_of = |n: usize| (n * aac::FRAMES) as i64 * SECOND as i64 / i64::from(sound.rate);
    let count = packets.len();
    let mut waiting = packets.into_iter().enumerate().peekable();
    // The sound goes in just ahead of the picture it's heard with, so that neither waits for the other.
    let mut sound_to = |out: &mut O, to: i64| {
        while let Some((n, packet)) = waiting.next_if(|(n, _)| time_of(*n) <= to) {
            out.sound(time_of(n), &packet)?;
            if n + 1 == count {
                out.end_sound()?;
            }
        }
        Ok::<_, String>(())
    };
    let length = (span.1 - span.0).max(1);
    let mut nv12 = Vec::new();
    file.pictures(span, (plan.width, plan.height), &mut |at, picture| {
        sound_to(&mut out, at)?;
        to_nv12(&picture, format.hd_colour, &mut nv12);
        out.picture(at, &nv12)?;
        progress((at as f32 / length as f32).clamp(0., 1.));
        Ok(ControlFlow::Continue(()))
    })?;
    sound_to(&mut out, i64::MAX)?;
    Ok(out)
}

// BGRA to NV12 in limited range, chroma the mean of each two by two. Sides are even, as a plan makes them.
fn to_nv12(picture: &RgbaImage, hd: bool, out: &mut Vec<u8>) {
    // Of 256: red, green and blue in luma, then in each chroma.
    let [y, u, v] = match hd {
        true => [[47, 157, 16], [-26, -86, 112], [112, -102, -10]],
        false => [[66, 129, 25], [-38, -74, 112], [112, -94, -18]],
    };
    let mix = |[r, g, b]: [i32; 3], [kr, kg, kb]: [i32; 3], base: i32| (((kr * r + kg * g + kb * b + 128) >> 8) + base) as u8;
    let (width, height) = (picture.width() as usize, picture.height() as usize);
    let pixels = picture.as_raw().as_chunks::<4>().0;
    let parts = |[b, g, r, _]: [u8; 4]| [i32::from(r), i32::from(g), i32::from(b)];
    out.clear();
    out.extend(pixels.iter().map(|pixel| mix(parts(*pixel), y, 16)));
    for rows in pixels.chunks_exact(width * 2).take(height / 2) {
        let (above, below) = rows.split_at(width);
        for (a, b) in above.as_chunks::<2>().0.iter().zip(below.as_chunks::<2>().0) {
            let four = [a[0], a[1], b[0], b[1]].map(parts);
            let mean = [0, 1, 2].map(|part| four.iter().map(|colour| colour[part]).sum::<i32>() / 4);
            out.extend([mix(mean, u, 128), mix(mean, v, 128)]);
        }
    }
}

#[cfg(test)]
mod tests;
