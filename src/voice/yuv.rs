// Decoded H.264 (limited-range BT.601 4:2:0) to BGRA. Chroma is interpolated between its samples, as GPU
// players do, instead of repeated over each 2x2 block, which stair-steps every coloured edge.
// H.264's default chroma siting: level with even columns, halfway between rows.

// BT.601 limited range in Q12: Y gain, then V to red, U and V to green, U to blue.
const Y_GAIN: i32 = 4768;
const RV: i32 = 6537;
const GU: i32 = 1605;
const GV: i32 = 3330;
const BU: i32 = 8261;

pub fn to_bgra(planes: [&[u8]; 3], strides: (usize, usize, usize), (width, height): (usize, usize)) -> Vec<u8> {
    let [y_plane, u_plane, v_plane] = planes;
    let chroma_width = width.div_ceil(2);
    let last_chroma_row = height.div_ceil(2) - 1;
    let mut bgra = vec![0u8; width * height * 4];
    // Each chroma row blended for one output row, times 4.
    let (mut u_row, mut v_row) = (vec![0u16; chroma_width], vec![0u16; chroma_width]);
    for (row, out) in bgra.chunks_exact_mut(width * 4).enumerate() {
        // A row sits a quarter sample from its own chroma row, toward the neighbour on its side.
        let near = row / 2;
        let far = if row % 2 == 0 { near.saturating_sub(1) } else { (near + 1).min(last_chroma_row) };
        for (plane, stride, blended) in [(u_plane, strides.1, &mut u_row), (v_plane, strides.2, &mut v_row)] {
            let (near, far) = (&plane[near * stride..][..chroma_width], &plane[far * stride..][..chroma_width]);
            for ((b, &n), &f) in blended.iter_mut().zip(near).zip(far) {
                *b = 3 * u16::from(n) + u16::from(f);
            }
        }
        let luma = &y_plane[row * strides.0..][..width];
        for (x, (px, &y)) in out.as_chunks_mut::<4>().0.iter_mut().zip(luma).enumerate() {
            let (c, next) = (x / 2, (x / 2 + 1).min(chroma_width - 1));
            // Times 8: even columns take their sample, odd ones the mean of the two beside them.
            let (u, v) = match x % 2 {
                0 => (2 * u_row[c], 2 * v_row[c]),
                _ => (u_row[c] + u_row[next], v_row[c] + v_row[next]),
            };
            let (u, v) = (i32::from(u) - 1024, i32::from(v) - 1024);
            let y = Y_GAIN * (i32::from(y) - 16) + 2048;
            *px = [channel(y + ((BU * u) >> 3)), channel(y - ((GU * u + GV * v) >> 3)), channel(y + ((RV * v) >> 3)), 255];
        }
    }
    bgra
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
    fn colour_blends_between_samples_instead_of_stepping() {
        // Two chroma samples across: blue-ish then red-ish. The odd column between them is their mean.
        let (y, u, v) = ([128u8; 8], [200u8, 60], [60u8, 200]);
        let out = to_bgra([&y, &u, &v], (4, 2, 2), (4, 2));
        let blue = |x: usize| out[x * 4];
        assert!(blue(0) > blue(1) && blue(1) > blue(2), "{:?}", [blue(0), blue(1), blue(2)]);
        assert_eq!(blue(2), blue(3), "the last column has no sample past it");
    }
}
