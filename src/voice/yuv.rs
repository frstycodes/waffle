// Decoded H.264 (limited-range BT.601 4:2:0) to BGRA. Chroma is interpolated between its samples, as GPU
// players do, instead of repeated over each 2x2 block, which stair-steps every coloured edge.
// H.264's default chroma siting: level with even columns, halfway between rows.

// BT.601 limited range in Q12: Y gain, then V to red, U and V to green, U to blue.
const Y_GAIN: i32 = 4768;
const RV: i32 = 6537;
const GU: i32 = 1605;
const GV: i32 = 3330;
const BU: i32 = 8261;

// Pictures past 1080p are split over this many threads.
const SPLIT_ABOVE: usize = 1920 * 1088;
const STRIPS: usize = 4;

// A decoded picture's planes, copied out of the decoder.
#[derive(Default)]
pub struct Planes {
    planes: [Vec<u8>; 3],
    strides: (usize, usize, usize),
    size: (usize, usize),
}

impl Planes {
    pub fn set(&mut self, planes: [&[u8]; 3], strides: (usize, usize, usize), size: (usize, usize)) {
        for (held, plane) in self.planes.iter_mut().zip(planes) {
            held.clear();
            held.extend_from_slice(plane);
        }
        (self.strides, self.size) = (strides, size);
    }

    pub fn to_frame(&self) -> super::video::VideoFrame {
        let [y, u, v] = &self.planes;
        super::video::VideoFrame { width: self.size.0 as u32, height: self.size.1 as u32, bgra: to_bgra([y, u, v], self.strides, self.size) }
    }
}

pub fn to_bgra(planes: [&[u8]; 3], strides: (usize, usize, usize), (width, height): (usize, usize)) -> Vec<u8> {
    let [y_plane, u_plane, v_plane] = planes;
    let chroma_width = width.div_ceil(2);
    let last_chroma_row = height.div_ceil(2) - 1;
    let mut bgra = vec![0u8; width * height * 4];
    // A strip of rows per thread: a 1440p or 4K picture takes one core longer than a 60 fps frame lasts.
    let threads = if width * height > SPLIT_ABOVE { STRIPS } else { 1 };
    let strip = height.div_ceil(threads);
    std::thread::scope(|scope| {
        let mut strips = bgra.chunks_mut(strip * width * 4).enumerate();
        let first = strips.next();
        let convert = |(index, out): (usize, &mut [u8])| {
            // Each chroma row blended for one output row, times 4, then spread over its columns, times 8.
            let (mut u_row, mut v_row) = (vec![0u16; chroma_width], vec![0u16; chroma_width]);
            let (mut u_wide, mut v_wide) = (vec![0i32; width], vec![0i32; width]);
            for (row, out) in out.chunks_exact_mut(width * 4).enumerate() {
                let row = index * strip + row;
                // A row sits a quarter sample from its own chroma row, toward the neighbour on its side.
                let near = row / 2;
                let far = if row % 2 == 0 { near.saturating_sub(1) } else { (near + 1).min(last_chroma_row) };
                for (plane, stride, blended, wide) in [(u_plane, strides.1, &mut u_row, &mut u_wide), (v_plane, strides.2, &mut v_row, &mut v_wide)] {
                    let (near, far) = (&plane[near * stride..][..chroma_width], &plane[far * stride..][..chroma_width]);
                    for ((b, &n), &f) in blended.iter_mut().zip(near).zip(far) {
                        *b = 3 * u16::from(n) + u16::from(f);
                    }
                    spread(blended, wide);
                }
                let luma = &y_plane[row * strides.0..][..width];
                for (((px, &y), &u), &v) in out.as_chunks_mut::<4>().0.iter_mut().zip(luma).zip(&u_wide).zip(&v_wide) {
                    let y = Y_GAIN * (i32::from(y) - 16) + 2048;
                    *px = [channel(y + ((BU * u) >> 3)), channel(y - ((GU * u + GV * v) >> 3)), channel(y + ((RV * v) >> 3)), 255];
                }
            }
        };
        for strip in strips {
            scope.spawn(move || convert(strip));
        }
        first.into_iter().for_each(convert);
    });
    bgra
}

// NV12, as graphics cards decode it: chroma in one plane, U and V side by side, at the luma's pitch.
#[cfg(any(target_os = "windows", test))]
pub fn nv12_to_bgra(luma: &[u8], chroma: &[u8], pitch: usize, (width, height): (usize, usize)) -> Vec<u8> {
    let (across, down) = (width.div_ceil(2), height.div_ceil(2));
    let (mut u, mut v) = (Vec::with_capacity(across * down), Vec::with_capacity(across * down));
    for row in chroma.chunks(pitch).take(down) {
        let pairs = &row.as_chunks::<2>().0[..across];
        u.extend(pairs.iter().map(|[u, _]| u));
        v.extend(pairs.iter().map(|[_, v]| v));
    }
    to_bgra([luma, &u, &v], (pitch, across, across), (width, height))
}

// Even columns take their sample, odd ones the mean of the two beside them; centred on zero.
fn spread(blended: &[u16], wide: &mut [i32]) {
    let last = blended.last().copied().unwrap_or_default();
    let nexts = blended.iter().skip(1).copied().chain([last]);
    for ((pair, &here), next) in wide.chunks_mut(2).zip(blended).zip(nexts) {
        pair[0] = 2 * i32::from(here) - 1024;
        if let Some(odd) = pair.get_mut(1) {
            *odd = i32::from(here) + i32::from(next) - 1024;
        }
    }
}

fn channel(q12: i32) -> u8 {
    (q12 >> 12).clamp(0, 255) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limited_range_reaches_black_white_and_pure_colour() {
        let pixel = |y: u8, u: u8, v: u8| to_bgra([&[y; 4], &[u], &[v]], (2, 1, 1), (2, 2))[..4].to_vec();
        assert_eq!(pixel(16, 128, 128), [0, 0, 0, 255]);
        assert_eq!(pixel(235, 128, 128), [255, 255, 255, 255]);
        // BT.601 red: Y 81, U 90, V 240.
        let red = pixel(81, 90, 240);
        assert!(red[2] >= 254 && red[1] <= 1 && red[0] <= 1, "{red:?}");
    }

    #[test]
    fn nv12_gives_what_the_separate_planes_give() {
        // 6x4, in rows of 8 whose last two bytes are padding.
        let (y, u, v): (Vec<u8>, Vec<u8>, Vec<u8>) = ((0..24).map(|i| 20 + i * 9).collect(), (0..6).map(|i| 40 + i * 30).collect(), (0..6).map(|i| 220 - i * 25).collect());
        let luma: Vec<u8> = y.chunks(6).flat_map(|row| row.iter().copied().chain([0, 0])).collect();
        let chroma: Vec<u8> = u.chunks(3).zip(v.chunks(3)).flat_map(|(u, v)| u.iter().zip(v).flat_map(|(u, v)| [*u, *v]).chain([0, 0])).collect();
        assert_eq!(nv12_to_bgra(&luma, &chroma, 8, (6, 4)), to_bgra([&y, &u, &v], (6, 3, 3), (6, 4)));
    }

    #[test]
    fn colour_blends_between_samples_instead_of_stepping() {
        // Two chroma samples across: blue-ish then red-ish. The odd column between them is their mean.
        let (y, u, v) = ([128u8; 8], [200u8, 60], [60u8, 200]);
        let out = to_bgra([&y, &u, &v], (4, 2, 2), (4, 2));
        let blue = |x: usize| out[x * 4];
        assert!(blue(0) > blue(1) && blue(1) > blue(2), "{:?}", [blue(0), blue(1), blue(2)]);
        assert_eq!(blue(2), blue(3), "the last column has no sample past it");
    }
}
