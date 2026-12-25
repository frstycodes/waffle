// Falling paper for something made or finished.
use super::*;
use crate::{motion, palette};

// How many bits fall, how long the fall lasts, and a bit's two sides.
const BITS: usize = 64;
const FALL_MS: u64 = 2200;
const BIT_WIDTH: f32 = 6.;
const BIT_HEIGHT: f32 = 10.;
const BIT_RADIUS: f32 = 1.;

// A fixed spread in 0..1 for bit `i`, different for each `salt`, so every fall looks the same and nothing is stored.
fn spread(i: usize, salt: usize) -> f32 {
    ((i * 73 + salt * 151) % 101) as f32 / 101.
}

// A handful of confetti falling once over the window, for something made or finished. Draws nothing with reduced
// motion, and never takes the pointer.
// Keywords: confetti, celebrate, party, success, burst, falling paper
pub struct Confetti;

impl Confetti {
    // One fall; it plays again under a new `id`.
    pub fn once(id: impl Into<ElementId>, cx: &App) -> Option<AnyElement> {
        if cx.reduce_motion() {
            return None;
        }
        let inks = [palette::accent(), palette::success(), palette::danger(), palette::stage::strong()];
        let fall = Animation::new(std::time::Duration::from_millis(FALL_MS));
        let bits = move |t: f32| {
            let out = motion::ease_out().sample(t);
            (0..BITS).map(move |i| {
                let (across, reach, lean) = (spread(i, 1), 0.35 + 0.65 * spread(i, 2), spread(i, 3) - 0.5);
                div()
                    .absolute()
                    .left(relative(across + lean * 0.12 * out))
                    .top(relative(reach * out - 0.05))
                    // A bit turning edge on as it falls: its height swings, which reads as tumbling.
                    .w(px(BIT_WIDTH))
                    .h(px(BIT_HEIGHT * (0.3 + 0.7 * (t * 14. + spread(i, 4) * 6.).sin().abs())))
                    .rounded(px(BIT_RADIUS))
                    .bg(inks[i % inks.len()])
                    .opacity(1. - ((t - 0.6) / 0.4).clamp(0., 1.))
            })
        };
        Some(div().absolute().inset_0().overflow_hidden().with_animation(id, fall, move |d, t| d.children(bits(t))).into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::{BITS, spread};

    #[test]
    fn bits_spread_across_the_whole_width() {
        let across: Vec<f32> = (0..BITS).map(|i| spread(i, 1)).collect();
        assert!(across.iter().all(|x| (0. ..1.).contains(x)));
        assert!(across.iter().any(|x| *x < 0.1) && across.iter().any(|x| *x > 0.9));
    }
}
