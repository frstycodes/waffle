// The front half of the dog at a run, for the endless one that crosses the window: frames worked out ahead of time by
// tools/first_launch.mjs, whose header has the file's layout. It's cut off at CUT, where the body joins on.
use std::sync::LazyLock;

use super::ease::Spot;

pub const CUT: f32 = -26.;
// How far ahead of the frame's own zero its nose gets.
pub const REACH: f32 = 142.;
pub const EYE: f32 = 2.7;
// How far a stride carries it, in its units.
pub const STRIDE: f32 = 122.;
// The file's numbers are this many to a unit.
const SCALE: f32 = 180.;

pub struct Frame {
    // The back and the belly where it's cut.
    pub top: f32,
    pub foot: f32,
    pub eye: Spot,
    pub outlines: Vec<Vec<Spot>>,
}

pub struct Reel {
    frames: Vec<Frame>,
    // Halfway between back and belly, over the whole stride.
    pub middle: f32,
}

pub static REEL: LazyLock<Reel> = LazyLock::new(|| read(include_bytes!("../../assets/brand/first-launch.bin")));

impl Reel {
    // `stride` counts strides; the frame is how far through this one it is.
    pub fn at(&self, stride: f32) -> &Frame {
        let i = (stride.rem_euclid(1.) * self.frames.len() as f32) as usize;
        &self.frames[i.min(self.frames.len() - 1)]
    }
}

fn read(bytes: &[u8]) -> Reel {
    let mut bytes = bytes.iter().copied();
    let mut byte = || bytes.next().expect("the reel ends on a whole frame");
    let frames: Vec<Frame> = (0..byte())
        .map(|_| {
            let mut unit = || f32::from(i16::from_le_bytes([byte(), byte()])) / SCALE;
            let (top, foot, eye) = (unit(), unit(), (unit(), unit()));
            let outlines = (0..byte())
                .map(|_| {
                    let points = u16::from_le_bytes([byte(), byte()]);
                    (0..points).map(|_| [(); 2].map(|()| f32::from(i16::from_le_bytes([byte(), byte()])) / SCALE).into()).collect()
                })
                .collect();
            Frame { top, foot, eye, outlines }
        })
        .collect();
    let middle = frames.iter().map(|f| (f.top + f.foot) / 2.).sum::<f32>() / frames.len() as f32;
    Reel { frames, middle }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_reel_reads_to_its_end() {
        assert_eq!(REEL.frames.len(), 28);
        for frame in &REEL.frames {
            assert!(frame.top < frame.foot && !frame.outlines.is_empty());
            assert!(frame.outlines.iter().flatten().all(|p| (CUT - 6. ..REACH + 45.).contains(&p.0) && (-20. ..130.).contains(&p.1)));
        }
    }
}
