// The glass's colour, following how macOS 27 shades its sidebar glass over an opaque window (as read from the
// running system: `target/glass-compare`). All in sRGB-encoded values, as macOS does it.
//
// Inside, the glass shows only the window's own background (a grey with a tenth of the wallpaper's colour mixed
// in) through a "face" colour matrix. Within a few hundred points of an edge it pulls in the desktop from up
// to `BLEED_REACH` outside, blurred very wide and made more saturated (the "bleed"), at a strength set by how
// dark the face is. Last, a tenth of the wallpaper's hue is laid over everything at the glass's own lightness.
//
// Every step is a straight blend of colours, so the result splits into a colour that depends only on the
// wallpaper (`edge`, drawn in screen space) and a fade that depends only on the window's shape (`alpha`).

pub(super) type Rgb = [f32; 3];

// How far outside an edge the bleed reads the desktop, in layout pixels, and how wide it blurs what it reads.
// QuartzCore's shader reads 280 pt out with a blur of σ 148 pt, but its captures don't look like that: on a flat
// wallpaper the colour at the edge is about half the full bleed, and the edge, corner and point-source
// measurements all fit a read about 20 pt out with σ about 185 pt (round 4's flat, corner and dot captures;
// error 51 against 741 for the shader's numbers). These follow the captures.
const BLEED_REACH: f32 = 20.;
pub(super) const BLEED_BLUR: f32 = 185.;

// A colour matrix in BT.709 luma and chroma: lightness scaled and lifted, colour scaled around it.
#[derive(Clone, Copy, PartialEq)]
struct Matrix {
    gain: f32,
    lift: f32,
    saturation: f32,
}

impl Matrix {
    fn apply(self, c: Rgb) -> Rgb {
        let y = luma(c);
        c.map(|v| self.gain * y + self.lift + self.saturation * (v - y))
    }

    // The same without the lift: what a difference between two colours becomes.
    fn apply_difference(self, c: Rgb) -> Rgb {
        let y = luma(c);
        c.map(|v| self.gain * y + self.saturation * (v - y))
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Look {
    face: Matrix,
    bleed: Matrix,
    // How strongly the bleed can show, and whether it shows more over a light face (else a dark one).
    bleed_opacity: f32,
    bleed_over_light: bool,
    // How much of the wallpaper's colour the window's background takes, and how much of its hue goes over
    // the glass.
    desktop_tint: f32,
    chameleon: f32,
}

// macOS's dark sidebar: the face keeps 0.4 of the lightness plus 0.1, and 0.6 of the colour; the bleed the same
// lightness with 1.5x the colour, over a dark face.
pub(super) const DARK: Look = Look {
    face: Matrix { gain: 0.4, lift: 0.1, saturation: 0.6 },
    bleed: Matrix { gain: 0.4, lift: 0.1, saturation: 1.5 },
    bleed_opacity: 0.8,
    bleed_over_light: false,
    desktop_tint: 0.1,
    chameleon: 0.1,
};

// macOS's light sidebar: lighter and more colourful in the face, a pale bleed at half strength over a light
// face, no tint in the window's background and half the hue over the glass. (Its face also caps lightness at
// 0.85, which the measured middle, 237/255, doesn't show, so that's left out.)
pub(super) const LIGHT: Look = Look {
    face: Matrix { gain: 0.63, lift: 0.4, saturation: 1.2 },
    bleed: Matrix { gain: 0.15, lift: 0.75, saturation: 1.5 },
    bleed_opacity: 0.5,
    bleed_over_light: true,
    desktop_tint: 0.,
    chameleon: 0.05,
};

// Everything the pictures need, worked out once per window background, wallpaper and theme.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Params {
    look: Look,
    mean: Rgb,
    pub background: Rgb,
    // The glass deep inside, before and after the wallpaper's hue goes over it.
    base: Rgb,
    pub inside: Rgb,
    // How much of the bleed shows where it's fully outside.
    strength: f32,
}

impl Params {
    pub fn new(grey: Rgb, mean: Rgb, look: Look) -> Self {
        let background: Rgb = std::array::from_fn(|i| grey[i] + (mean[i] - grey[i]) * look.desktop_tint);
        let face = look.face.apply(background);
        // The darker the face (the lighter, in light mode), the more the bleed shows: that share to the fourth.
        let light = (0.2125 * face[0] + 0.7154 * face[1] + 0.0721 * face[2]).clamp(0., 1.);
        let share = if look.bleed_over_light { light } else { 1. - light };
        let strength = share.powi(4) * look.bleed_opacity;
        let bleed = look.bleed.apply(background);
        let base = std::array::from_fn(|i| face[i] + (bleed[i] - face[i]) * strength);
        Self { look, mean, background, base, inside: chameleon(base, mean, look.chameleon), strength }
    }

    // The glass where the bleed reads only `wall` (the blurred desktop): what the edges blend towards.
    pub fn edge(&self, wall: Rgb) -> Rgb {
        let shift = self.look.bleed.apply_difference(std::array::from_fn(|i| wall[i] - self.background[i]));
        chameleon(std::array::from_fn(|i| self.base[i] + shift[i]), self.mean, self.look.chameleon)
    }

    // How opaque the inside colour is over the edge colour, where the bleed's read is `desktop` desktop.
    pub fn alpha(&self, desktop: f32) -> f32 {
        1. - self.strength * desktop.clamp(0., 1.)
    }
}

// How far past the glass's nearest edge the bleed reads, for a point `depth` inside it: the whole reach at the
// edge, easing to nothing `BLEED_REACH` in, along a quarter circle.
pub(super) fn push(depth: f32) -> f32 {
    let t = (depth.max(0.) / BLEED_REACH).clamp(0., 1.);
    BLEED_REACH * (1. - ((2. - t) * t).sqrt().clamp(0., 1.))
}

// How deep `(x, y)` lies in a window of `size`, and the way out, as macOS's glass works them out: the depth is
// the distance to the nearest edge, and the way out is half that edge's normal and half the direction out
// from the window's middle (its "gradient ovalization" of 0.5), so it turns round the corners instead of
// flipping at their diagonals.
pub(super) fn nearest_edge((x, y): (f32, f32), (w, h): (f32, f32)) -> (f32, (f32, f32)) {
    let (hx, hy) = ((w / 2.).max(1.), (h / 2.).max(1.));
    let (cx, cy) = (x - hx, y - hy);
    let (inx, iny) = (hx - cx.abs(), hy - cy.abs());
    let depth = inx.min(iny);
    let edge = if inx < iny { (cx.signum(), 0.) } else { (0., cy.signum()) };
    let unit = |(a, b): (f32, f32)| {
        let length = (a * a + b * b).sqrt();
        if length > 1e-6 { (a / length, b / length) } else { (0., 0.) }
    };
    let radial = unit((cx, cy * hx / hy));
    (depth, unit(((edge.0 + radial.0) / 2., (edge.1 + radial.1) / 2.)))
}

// How much of the bleed's read, blurred by `BLEED_BLUR` around `at`, lands on the desktop rather than on the
// window (its own background) of `size`. `open` says which sides past the window (left, top, right, bottom)
// show desktop. Past the screen's edge macOS repeats the screen's outermost pixels: a side flush with the
// screen repeats the window itself and stays grey, while any strip of desktop between the window and the
// screen's edge (a menu bar's, a taskbar's) repeats outward and brings the colour in full.
pub(super) fn desktop((x, y): (f32, f32), (w, h): (f32, f32), [left, top, right, bottom]: [bool; 4]) -> f32 {
    // The read's share before, inside and after the window, along one axis.
    let split = |at: f32, end: f32| {
        let (start, stop) = (normal_cdf(-at / BLEED_BLUR), normal_cdf((end - at) / BLEED_BLUR));
        (start, stop - start, 1. - stop)
    };
    let ((l, ix, r), (t, iy, b)) = (split(x, w), split(y, h));
    let open = |side: bool| if side { 1. } else { 0. };
    (ix + open(left) * l + open(right) * r) * (iy + open(top) * t + open(bottom) * b) - ix * iy
}

fn luma([r, g, b]: Rgb) -> f32 {
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

// The W3C "color" blend: `tint`'s hue and colour at the lightness of `c`, `amount` of the way.
fn chameleon(c: Rgb, tint: Rgb, amount: f32) -> Rgb {
    let lum = |[r, g, b]: Rgb| 0.30 * r + 0.59 * g + 0.11 * b;
    let shift = lum(c) - lum(tint);
    let moved: Rgb = tint.map(|v| v + shift);
    // Keep it in range without changing its lightness.
    let l = lum(moved);
    let (lo, hi) = (moved.iter().copied().fold(f32::MAX, f32::min), moved.iter().copied().fold(f32::MIN, f32::max));
    let clipped = moved.map(|v| match () {
        _ if lo < 0. && l - lo > 1e-6 => l + (v - l) * l / (l - lo),
        _ if hi > 1. && hi - l > 1e-6 => l + (v - l) * (1. - l) / (hi - l),
        _ => v,
    });
    std::array::from_fn(|i| c[i] + (clipped[i] - c[i]) * amount)
}

// Φ, through Abramowitz and Stegun's erf (7.1.26), good to about 1e-7.
fn normal_cdf(x: f32) -> f32 {
    let z = x / std::f32::consts::SQRT_2;
    let t = 1. / (1. + 0.3275911 * z.abs());
    let poly = t * (0.254_829_6 + t * (-0.284_496_74 + t * (1.421_413_8 + t * (-1.453_152_1 + t * 1.061_405_4))));
    let erf = 1. - poly * (-z * z).exp();
    0.5 * (1. + erf.copysign(z))
}

#[cfg(test)]
mod tests {
    use super::*;

    const GREY: Rgb = [30. / 255.; 3];
    const BLUE: Rgb = [0.24, 0.43, 0.78];

    #[test]
    fn deep_inside_matches_macos_grey() {
        // macOS measured rgb(42, 41, 45) deep inside its opaque window over this kind of wallpaper.
        let params = Params::new(GREY, [0.47, 0.41, 0.54], DARK);
        let byte = params.inside.map(|v| (v * 255.).round());
        assert!(byte.iter().all(|&v| (36. ..=48.).contains(&v)), "{byte:?}");
    }

    #[test]
    fn the_bleed_shows_at_the_edge_and_fades_inside() {
        let params = Params::new(GREY, BLUE, DARK);
        // A point `depth` in from the left of a big window, read pushed out to the left.
        let at = |depth: f32| params.alpha(desktop((depth - push(depth), 2000.), (4000., 4000.), [true; 4]));
        assert!(at(0.) < 0.85, "edge {}", at(0.));
        assert!(at(400.) > 0.97, "deep {}", at(400.));
        assert!(at(100.) > at(0.), "fades in");
    }

    #[test]
    fn an_edge_flush_with_the_screen_stays_grey() {
        let params = Params::new(GREY, BLUE, DARK);
        let read = |open: bool| params.alpha(desktop((-BLEED_REACH, 2000.), (4000., 4000.), [open, true, true, true]));
        assert!(read(false) > 0.999, "flush: {}", read(false));
        assert!(read(true) < 0.85, "desktop beyond: {}", read(true));
    }

    #[test]
    fn light_mode_is_light() {
        let params = Params::new([0.93; 3], BLUE, LIGHT);
        assert!(params.inside.iter().all(|&v| v > 0.85), "{:?}", params.inside);
    }

    #[test]
    fn the_edge_colour_is_more_colourful_than_the_inside() {
        let params = Params::new(GREY, BLUE, DARK);
        let edge = params.edge(BLUE);
        let spread = |c: Rgb| c.iter().copied().fold(f32::MIN, f32::max) - c.iter().copied().fold(f32::MAX, f32::min);
        assert!(spread(edge) > 3. * spread(params.inside), "{edge:?} vs {:?}", params.inside);
        assert!(edge[2] > edge[0], "stays blue");
    }

    #[test]
    fn the_way_out_turns_halfway_round_a_corner() {
        let size = (2000., 1000.);
        // Either side of a square window's corner diagonal, the way out turns 45°, not 90°.
        let (_, a) = nearest_edge((100., 101.), (1000., 1000.));
        let (_, b) = nearest_edge((101., 100.), (1000., 1000.));
        let turn = (a.0 * b.0 + a.1 * b.1).acos().to_degrees();
        assert!((turn - 45.).abs() < 1., "{turn}° between {a:?} and {b:?}");
        // Away from corners, it's straight out through the nearest edge.
        assert_eq!(nearest_edge((50., 500.), size), (50., (-1., 0.)));
    }

    // Prints the model's colour where macOS's round-4 captures were measured on a flat (200, 120, 60) wallpaper
    // (189, 124, 72 in the captures' P3), to compare by eye: `cargo test -- --ignored --nocapture flat_wallpaper`.
    #[test]
    #[ignore = "a report, not a check"]
    fn flat_wallpaper_against_macos() {
        let wall: Rgb = [189. / 255., 124. / 255., 72. / 255.];
        let params = Params::new(GREY, wall, DARK);
        let colour = |(x, y): (f32, f32), size: (f32, f32), open: [bool; 4]| {
            let (depth, out) = nearest_edge((x, y), size);
            let push = push(depth);
            let a = params.alpha(desktop((x + out.0 * push, y + out.1 * push), size, open));
            let edge = params.edge(wall);
            std::array::from_fn::<f32, 3, _>(|i| ((params.inside[i] * a + edge[i] * (1. - a)) * 255.).round())
        };
        let window = (1200., 800.);
        println!("window centre {:?}  (mac 50, 40, 31)", colour((600., 400.), window, [true; 4]));
        for (d, mac) in [(0_f32, "87,66,51"), (8., "68,45,26"), (32., "68,44,25"), (100., "63,42,27"), (200., "55,41,30"), (300., "52,40,31")] {
            println!("left edge d={d:>3}  {:?}  (mac {mac})", colour((d.max(0.5), 400.), window, [true; 4]));
        }
        for (d, mac) in [(8., 84.), (100., 71.), (200., 58.)] {
            println!("corner d={d:>3}  R {}  (mac {mac})", colour((d, d), window, [true; 4])[0]);
        }
        let max = (2560., 1350.);
        println!("max centre {:?}  (mac 50, 39, 32)", colour((1280., 675.), max, [false, true, false, true]));
        println!("max left edge {:?}  (mac = centre)", colour((4., 675.), max, [false, true, false, true]));
        for (d, mac) in [(8., "59,42,30"), (32., "61,41,27"), (100., "67,42,23"), (200., "58,41,28"), (300., "51,40,31")] {
            println!("max top d={d:>3}  {:?}  (mac {mac})", colour((1280., d), max, [false, true, false, true]));
        }
    }

    #[test]
    fn normal_cdf_is_right() {
        assert!((normal_cdf(0.) - 0.5).abs() < 1e-6);
        assert!((normal_cdf(1.) - 0.841_344_7).abs() < 1e-4);
        assert!((normal_cdf(-2.) - 0.022_750_1).abs() < 1e-4);
    }
}
