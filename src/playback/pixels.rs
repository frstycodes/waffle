// Decoded pictures into what the window draws: BGRA at the size and way round they're shown, in the colours they were
// graded for, with HDR brought down to an ordinary screen's range.
use std::sync::{Arc, Mutex, PoisonError};

use super::demux::{Color, UNSAID, Video};

// The longest side a picture is drawn at; larger ones are scaled down as they're converted.
const LONGEST: u32 = 1920;
// Pictures at least this large are converted by several threads.
const SHARED: usize = 640 * 360;
const THREADS: usize = 4;

const PQ: u8 = 16;
const HLG: u8 = 18;
const BT2020: [u8; 2] = [9, 10];

// What HDR calls paper white, in nits (BT.2408), and what a file that doesn't say was mastered to.
const WHITE: f32 = 203.;
const MASTERED: u32 = 1000;

// A decoded picture's planes, wherever they are. Samples past 8 bits take two bytes, least first.
#[derive(Clone, Copy)]
pub struct Planes<'a> {
    pub width: usize,
    pub height: usize,
    pub depth: u8,
    // How far samples sit above bit zero: P010 keeps its ten at the top of sixteen.
    pub shift: u8,
    // Chroma is halved across, and down.
    pub halved: (bool, bool),
    // Samples from one chroma value to the next: 2 where the two are interleaved.
    pub step: usize,
    pub luma: (&'a [u8], usize),
    // None for grey.
    pub chroma: Option<(&'a [u8], &'a [u8], usize)>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    // The size it's converted to, before turning.
    pub width: u32,
    pub height: u32,
    pub rotation: u16,
}

impl Shape {
    // How a picture of this many pixels is drawn: its pixels made square, and no longer than the longest side.
    pub fn of(video: &Video, width: u32, height: u32) -> Self {
        let (across, down) = (f64::from(video.pixel.0), f64::from(video.pixel.1));
        // Wide pixels stretch it and tall ones too, so nothing is thrown away.
        let (wide, tall) = if across > down {
            (f64::from(width) * across / down, f64::from(height))
        } else {
            (f64::from(width), f64::from(height) * down / across)
        };
        let scale = (f64::from(LONGEST) / wide.max(tall)).min(1.);
        let side = |length: f64| (length * scale).round().clamp(1., f64::from(LONGEST)) as u32;
        Self {
            width: side(wide),
            height: side(tall),
            rotation: video.rotation,
        }
    }

    pub fn shown(self) -> (u32, u32) {
        if self.rotation % 180 == 90 {
            (self.height, self.width)
        } else {
            (self.width, self.height)
        }
    }
}

pub fn is_hdr(color: &Color) -> bool {
    matches!(color.transfer, PQ | HLG)
}

// The matrix a picture is in: what it says, or what its size suggests, as every player guesses.
pub fn matrix(color: &Color, height: u32) -> u8 {
    match color.matrix {
        0 | UNSAID | 3 if BT2020.contains(&color.primaries) => 9,
        0 | UNSAID | 3 if height >= 720 || color.primaries == 1 => 1,
        0 | UNSAID | 3 => 6,
        said => said,
    }
}

struct Conversion {
    luma: f32,
    black: f32,
    middle: f32,
    // Red from Cr, green from Cb and Cr, blue from Cb.
    rv: f32,
    gu: f32,
    gv: f32,
    bu: f32,
    tone: Option<Arc<Tone>>,
}

impl Conversion {
    fn new(color: &Color, depth: u8, height: u32) -> Self {
        let (kr, kb) = match matrix(color, height) {
            1 => (0.2126, 0.0722),
            4 => (0.30, 0.11),
            7 => (0.212, 0.087),
            9 | 10 => (0.2627, 0.0593),
            _ => (0.299, 0.114),
        };
        let kg = 1. - kr - kb;
        let top = ((1u32 << depth) - 1) as f32;
        let unit = (1u32 << (depth - 8)) as f32;
        let (black, luma, chroma) = if color.full {
            (0., 255. / top, 255. / top)
        } else {
            (16. * unit, 255. / (219. * unit), 255. / (224. * unit))
        };
        Self {
            luma,
            black,
            middle: (1u32 << (depth - 1)) as f32,
            rv: chroma * 2. * (1. - kr),
            gu: -chroma * 2. * (1. - kb) * kb / kg,
            gv: -chroma * 2. * (1. - kr) * kr / kg,
            bu: chroma * 2. * (1. - kb),
            tone: is_hdr(color).then(|| Tone::of(color)),
        }
    }
}

// HDR to an ordinary screen: the signal to light, the brightest light eased under white, BT.2020's colours to
// BT.709's, and back to a signal.
struct Tone {
    transfer: u8,
    peak: u32,
    light: [f32; 1024],
    ease: [f32; 1024],
    signal: [u8; 4096],
}

impl Tone {
    // Kept from picture to picture, since every picture of a video wants the same one.
    fn of(color: &Color) -> Arc<Self> {
        static LAST: Mutex<Option<Arc<Tone>>> = Mutex::new(None);
        let peak = if color.peak > 0 {
            color.peak.max(400)
        } else {
            MASTERED
        };
        let mut last = LAST.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(tone) = last
            .as_ref()
            .filter(|tone| tone.transfer == color.transfer && tone.peak == peak)
        {
            return tone.clone();
        }
        let tone = Arc::new(Self::new(color.transfer, peak));
        *last = Some(tone.clone());
        tone
    }

    fn new(transfer: u8, peak: u32) -> Self {
        let light = std::array::from_fn(|i| {
            let signal = i as f32 / 1023.;
            (if transfer == PQ {
                pq(signal)
            } else {
                hlg(signal)
            }) / WHITE
        });
        let top = peak as f32 / WHITE;
        let ease = std::array::from_fn(|i: usize| {
            if light[i] > 0. {
                eased(light[i], top) / light[i]
            } else {
                1.
            }
        });
        // Indexed by the square root, which spends its steps on the darks as the eye does.
        let signal = std::array::from_fn(|i| {
            let x = (i as f32 / 4095.).powi(2);
            let y = if x <= 0.003_130_8 {
                12.92 * x
            } else {
                1.055 * x.powf(1. / 2.4) - 0.055
            };
            (y * 255. + 0.5) as u8
        });
        Self {
            transfer,
            peak,
            light,
            ease,
            signal,
        }
    }

    fn map(&self, rgb: [f32; 3]) -> [u8; 3] {
        let codes = rgb.map(|v| (v.clamp(0., 255.) * (1023. / 255.) + 0.5) as usize & 1023);
        let gain = self.ease[codes[0].max(codes[1]).max(codes[2])];
        let [r, g, b] = codes.map(|code| self.light[code] * gain);
        let out = [
            1.660_5 * r - 0.587_6 * g - 0.072_8 * b,
            -0.124_6 * r + 1.132_9 * g - 0.008_3 * b,
            -0.018_2 * r - 0.100_6 * g + 1.118_7 * b,
        ];
        out.map(|v| self.signal[(v.clamp(0., 1.).sqrt() * 4095.) as usize & 4095])
    }
}

// PQ's signal to nits (SMPTE ST 2084).
fn pq(signal: f32) -> f32 {
    let p = signal.max(0.).powf(1. / 78.843_75);
    10_000. * ((p - 0.835_937_5).max(0.) / (18.851_563 - 18.687_5 * p)).powf(1. / 0.159_301_76)
}

// HLG's signal to nits on the 1000-nit screen it is defined for (BT.2100).
fn hlg(signal: f32) -> f32 {
    let scene = if signal <= 0.5 {
        signal * signal / 3.
    } else {
        (((signal - 0.559_910_7) / 0.178_832_77).exp() + 0.284_668_92) / 12.
    };
    1000. * scene.powf(1.2)
}

// Leaves most of the range alone and bends the rest so `top` lands on white.
fn eased(light: f32, top: f32) -> f32 {
    const KNEE: f32 = 0.6;
    if light <= KNEE || top <= 1. {
        return light.min(1.);
    }
    let (over, most) = ((light - KNEE) / (1. - KNEE), (top - KNEE) / (1. - KNEE));
    (KNEE + (1. - KNEE) * over * (1. + over / (most * most)) / (1. + over)).min(1.)
}

// For each place along one side drawn, the two samples it falls between and how far.
fn steps(from: usize, to: usize) -> Vec<(usize, usize, f32)> {
    let scale = from as f64 / to as f64;
    (0..to)
        .map(|i| {
            let at = ((i as f64 + 0.5) * scale - 0.5).clamp(0., (from - 1) as f64);
            let low = at as usize;
            (low, (low + 1).min(from - 1), (at - low as f64) as f32)
        })
        .collect()
}

// How a row of samples is stretched or squeezed to the width drawn. The two that nearly every picture needs, none at
// all and exactly double, are written to be done many samples at a time.
enum Across {
    Same,
    Double,
    Steps(Vec<(usize, usize, f32)>),
}

impl Across {
    fn of(from: usize, to: usize) -> Self {
        match to {
            _ if from == to => Self::Same,
            _ if to.div_ceil(2) == from && from > 1 => Self::Double,
            _ => Self::Steps(steps(from, to)),
        }
    }

    fn apply<'a>(&self, row: &'a [f32], into: &'a mut [f32]) -> &'a [f32] {
        match self {
            Self::Same => return row,
            Self::Double => {
                let last = row.len() - 1;
                into[0] = row[0];
                for (pair, near) in into[1..]
                    .as_chunks_mut::<2>()
                    .0
                    .iter_mut()
                    .zip(row.windows(2))
                {
                    *pair = [
                        near[0] * 0.75 + near[1] * 0.25,
                        near[0] * 0.25 + near[1] * 0.75,
                    ];
                }
                if into.len().is_multiple_of(2) {
                    into[last * 2 + 1] = row[last];
                }
            }
            Self::Steps(steps) => {
                for (value, &(left, right, part)) in into.iter_mut().zip(steps) {
                    *value = row[left] + (row[right] - row[left]) * part;
                }
            }
        }
        into
    }
}

// None when the planes don't hold what their size says.
pub fn paint(planes: &Planes, color: &Color, shape: Shape) -> Option<Vec<u8>> {
    let wide = planes.depth > 8;
    let bytes = if wide { 2 } else { 1 };
    let chroma = (
        if planes.halved.0 {
            planes.width.div_ceil(2)
        } else {
            planes.width
        },
        if planes.halved.1 {
            planes.height.div_ceil(2)
        } else {
            planes.height
        },
    );
    let holds = |(data, stride): (&[u8], usize), width: usize, height: usize| {
        width > 0 && height > 0 && stride >= width && data.len() >= stride * (height - 1) + width
    };
    let fits = holds(planes.luma, planes.width * bytes, planes.height)
        && planes.chroma.is_none_or(|(u, v, stride)| {
            [u, v].iter().all(|data| {
                holds(
                    (data, stride),
                    ((chroma.0 - 1) * planes.step + 1) * bytes,
                    chroma.1,
                )
            })
        });
    if !fits || !(8..=16).contains(&planes.depth) || shape.width == 0 || shape.height == 0 {
        return None;
    }
    let conversion = Conversion::new(color, planes.depth, planes.height as u32);
    let (width, height) = (shape.width as usize, shape.height as usize);
    let across = Across::of(planes.width, width);
    let across_chroma = Across::of(chroma.0, width);
    let down = steps(planes.height, height);
    let down_chroma = steps(chroma.1, height);
    let mut out = vec![0; width * height * 4];
    let rows = if width * height >= SHARED {
        height.div_ceil(THREADS)
    } else {
        height
    };
    let band = |first: usize, out: &mut [u8]| {
        let (mut y, mut u, mut v) = (
            vec![0.; planes.width],
            vec![0.; chroma.0],
            vec![0.; chroma.0],
        );
        let [mut wide_y, mut wide_u, mut wide_v] = [(); 3].map(|()| vec![conversion.middle; width]);
        for (n, row) in out.chunks_exact_mut(width * 4).enumerate() {
            let read = |plane: (&[u8], usize),
                        at: (usize, usize, f32),
                        step: usize,
                        into: &mut [f32]| match (wide, step) {
                (true, 1) => read_row(plane, at, into, |b: &[u8; 2]| {
                    f32::from(u16::from_le_bytes(*b) >> planes.shift)
                }),
                (true, _) => read_row(plane, at, into, |b: &[u8; 4]| {
                    f32::from(u16::from_le_bytes([b[0], b[1]]) >> planes.shift)
                }),
                (false, 1) => read_row(plane, at, into, |b: &[u8; 1]| f32::from(b[0])),
                (false, _) => read_row(plane, at, into, |b: &[u8; 2]| f32::from(b[0])),
            };
            read(planes.luma, down[first + n], 1, &mut y);
            let luma = across.apply(&y, &mut wide_y);
            let (cb, cr) = match planes.chroma {
                Some((cb, cr, stride)) => {
                    read((cb, stride), down_chroma[first + n], planes.step, &mut u);
                    read((cr, stride), down_chroma[first + n], planes.step, &mut v);
                    (
                        across_chroma.apply(&u, &mut wide_u),
                        across_chroma.apply(&v, &mut wide_v),
                    )
                }
                None => (&wide_u[..], &wide_v[..]),
            };
            colour(&conversion, luma, cb, cr, row);
        }
    };
    if rows == height {
        band(0, &mut out);
    } else {
        std::thread::scope(|scope| {
            for (n, part) in out.chunks_mut(rows * width * 4).enumerate() {
                let band = &band;
                scope.spawn(move || band(n * rows, part));
            }
        });
    }
    Some(turned(out, shape))
}

// A row of a plane, or what lies between two of them. The last sample of a row may stop short of a whole step, where
// chroma is interleaved, so it's read on its own.
fn read_row<const N: usize>(
    (data, stride): (&[u8], usize),
    (top, bottom, part): (usize, usize, f32),
    into: &mut [f32],
    sample: impl Fn(&[u8; N]) -> f32,
) {
    let last = into.len() - 1;
    let end = |row: &[u8]| {
        let mut bytes = [0; N];
        let rest = &row[last * N..];
        let n = rest.len().min(N);
        bytes[..n].copy_from_slice(&rest[..n]);
        sample(&bytes)
    };
    let (above, below) = (&data[top * stride..], &data[bottom * stride..]);
    if part == 0. {
        into.iter_mut()
            .zip(above.as_chunks::<N>().0)
            .for_each(|(value, b)| *value = sample(b));
        into[last] = end(above);
        return;
    }
    for ((value, a), b) in into
        .iter_mut()
        .zip(above.as_chunks::<N>().0)
        .zip(below.as_chunks::<N>().0)
    {
        let a = sample(a);
        *value = a + (sample(b) - a) * part;
    }
    into[last] = end(above) + (end(below) - end(above)) * part;
}

fn colour(conversion: &Conversion, y: &[f32], u: &[f32], v: &[f32], row: &mut [u8]) {
    let c = conversion;
    for (((pixel, y), u), v) in row.as_chunks_mut::<4>().0.iter_mut().zip(y).zip(u).zip(v) {
        let (y, u, v) = ((y - c.black) * c.luma, u - c.middle, v - c.middle);
        let rgb = [y + c.rv * v, y + c.gu * u + c.gv * v, y + c.bu * u];
        let [r, g, b] = match &c.tone {
            None => rgb.map(|v| (v + 0.5) as u8),
            Some(tone) => tone.map(rgb),
        };
        *pixel = [b, g, r, 255];
    }
}

// The picture turned clockwise the way it's to be shown.
pub fn turned(bgra: Vec<u8>, shape: Shape) -> Vec<u8> {
    let (width, height) = (shape.width as usize, shape.height as usize);
    if shape.rotation == 0 {
        return bgra;
    }
    let pixels = bgra.as_chunks::<4>().0;
    let (across, down) = shape.shown();
    let mut out = Vec::with_capacity(bgra.len());
    for y in 0..down as usize {
        for x in 0..across as usize {
            let (sx, sy) = match shape.rotation {
                90 => (y, height - 1 - x),
                180 => (width - 1 - x, height - 1 - y),
                _ => (width - 1 - y, x),
            };
            out.extend_from_slice(&pixels[sy * width + sx]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::playback::demux::VideoCodec;

    fn video(width: u32, height: u32) -> Video {
        Video {
            codec: VideoCodec::H264,
            width,
            height,
            pixel: (1, 1),
            rotation: 0,
            color: Color::default(),
            setup: Vec::new(),
            stored_order: false,
        }
    }

    fn flat(y: u16, u: u16, v: u16, depth: u8, color: Color) -> [u8; 4] {
        let plane = |value: u16, n: usize| {
            if depth > 8 {
                value.to_le_bytes().repeat(n)
            } else {
                vec![value as u8; n]
            }
        };
        let (y, u, v) = (plane(y, 16), plane(u, 4), plane(v, 4));
        let bytes = if depth > 8 { 2 } else { 1 };
        let planes = Planes {
            width: 4,
            height: 4,
            depth,
            shift: 0,
            halved: (true, true),
            step: 1,
            luma: (&y, 4 * bytes),
            chroma: Some((&u, &v, 2 * bytes)),
        };
        let out = paint(
            &planes,
            &color,
            Shape {
                width: 4,
                height: 4,
                rotation: 0,
            },
        )
        .expect("paints");
        out[..4].try_into().expect("a pixel")
    }

    #[test]
    fn black_white_and_red_come_out_right() {
        let bt601 = Color {
            matrix: 6,
            ..Color::default()
        };
        let bt709 = Color {
            matrix: 1,
            ..Color::default()
        };
        assert_eq!(flat(16, 128, 128, 8, bt601), [0, 0, 0, 255]);
        assert_eq!(flat(235, 128, 128, 8, bt601), [255, 255, 255, 255]);
        assert_eq!(
            flat(
                255,
                128,
                128,
                8,
                Color {
                    full: true,
                    ..bt601
                }
            ),
            [255, 255, 255, 255]
        );
        let near = |a: [u8; 4], b: [u8; 4]| a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 2);
        assert!(near(flat(81, 90, 240, 8, bt601), [0, 0, 255, 255]));
        assert!(near(flat(63, 102, 240, 8, bt709), [0, 0, 255, 255]));
        assert!(
            near(flat(63 * 4, 102 * 4, 240 * 4, 10, bt709), [0, 0, 255, 255]),
            "the same in ten bits"
        );
    }

    #[test]
    fn hdr_white_stays_near_white_and_never_wraps() {
        let pq = Color {
            primaries: 9,
            transfer: PQ,
            matrix: 9,
            full: false,
            peak: 1000,
        };
        // 203 nits is 58% of PQ's signal; 1000 nits is 75%.
        let code = |signal: f32| (64. + signal * 876.) as u16;
        let (paper, bright, over) = (
            flat(code(0.58), 512, 512, 10, pq),
            flat(code(0.752), 512, 512, 10, pq),
            flat(code(1.), 512, 512, 10, pq),
        );
        assert!((200..250).contains(&paper[0]), "{paper:?}");
        assert!(bright[0] >= 250 && over[0] == 255, "{bright:?} {over:?}");
        assert_eq!(flat(64, 512, 512, 10, pq), [0, 0, 0, 255]);
        let hlg = flat(
            code(0.75),
            512,
            512,
            10,
            Color {
                transfer: HLG,
                ..pq
            },
        );
        assert!((200..250).contains(&hlg[0]), "{hlg:?}");
    }

    #[test]
    fn easing_only_ever_rises() {
        let mut last = 0.;
        for i in 0..=1000 {
            let out = eased(i as f32 / 100., 10.);
            assert!(out >= last && out <= 1., "{i}");
            last = out;
        }
        assert!(last > 0.999);
    }

    #[test]
    fn shapes_square_the_pixels_turn_and_fit() {
        assert_eq!(
            Shape::of(&video(3840, 2160), 3840, 2160),
            Shape {
                width: 1920,
                height: 1080,
                rotation: 0
            }
        );
        let anamorphic = Video {
            pixel: (64, 45),
            ..video(720, 576)
        };
        assert_eq!(Shape::of(&anamorphic, 720, 576).shown(), (1024, 576));
        let turned = Video {
            rotation: 90,
            ..video(1920, 1080)
        };
        assert_eq!(Shape::of(&turned, 1920, 1080).shown(), (1080, 1920));
    }

    #[test]
    fn turning_goes_clockwise() {
        let bgra: Vec<u8> = (1..=6u8).flat_map(|n| [n; 4]).collect();
        let turn = |rotation| {
            turned(
                bgra.clone(),
                Shape {
                    width: 3,
                    height: 2,
                    rotation,
                },
            )
            .chunks(4)
            .map(|p| p[0])
            .collect::<Vec<_>>()
        };
        assert_eq!(turn(90), [4, 1, 5, 2, 6, 3]);
        assert_eq!(turn(180), [6, 5, 4, 3, 2, 1]);
        assert_eq!(turn(270), [3, 6, 2, 5, 1, 4]);
    }

    #[test]
    fn planes_too_short_for_their_size_are_refused() {
        let y = [0; 15];
        let planes = Planes {
            width: 4,
            height: 4,
            depth: 8,
            shift: 0,
            halved: (true, true),
            step: 1,
            luma: (&y, 4),
            chroma: None,
        };
        assert_eq!(
            paint(
                &planes,
                &Color::default(),
                Shape {
                    width: 4,
                    height: 4,
                    rotation: 0
                }
            ),
            None
        );
    }
}
