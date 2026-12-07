use std::time::{Duration, Instant};

use gpui_kit::{AnyElement, App, Div, ElementId, IntoElement, ParentElement, RenderOnce, Styled, Window, div, px, relative};

// iOS's numeric roll: each changed digit slides through its own clipped slot, the old one out and the new
// one in, smeared along the motion while it moves fast and sharp as it settles.
const ROLL: Duration = Duration::from_millis(320);
// A count changing again this soon after its last change snaps instead of rolling: a busy count that rolls
// on every tick reads as churn.
const ROLL_GAP: Duration = Duration::from_millis(400);
// How far the smear's ghost copies trail a digit at full speed, and how strong they show.
const SMEAR: f32 = 3.;
const GHOST: f32 = 0.35;

// A count whose changed digits roll into place like iOS's, blurred toward the motion's fast ends; a count that
// changes again within 0.4s snaps, and reduced motion always snaps.
// Keywords: rolling number, counter, odometer, number flow, animated count, ticker, reaction count, ios
#[derive(IntoElement)]
pub struct RollingNumber {
    id: ElementId,
    value: i64,
}

impl RollingNumber {
    pub fn new(id: impl Into<ElementId>, value: i64) -> Self {
        Self { id: id.into(), value }
    }
}

struct Roll {
    from: i64,
    to: i64,
    started: Option<Instant>,
    changed: Option<Instant>,
}

impl RenderOnce for RollingNumber {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let value = self.value;
        let reduced = cx.reduce_motion();
        let roll = window.use_keyed_state(self.id.clone(), cx, |_, _| Roll { from: value, to: value, started: None, changed: None });
        let (from, to, t) = roll.update(cx, |roll, _| {
            if roll.to != value {
                let now = Instant::now();
                let rolls = !reduced && roll.changed.is_none_or(|at| now - at >= ROLL_GAP);
                (roll.from, roll.to, roll.changed) = (roll.to, value, Some(now));
                roll.started = rolls.then_some(now);
            }
            let t = roll.started.map_or(1., |at| (at.elapsed().as_secs_f32() / ROLL.as_secs_f32()).min(1.));
            (roll.from, roll.to, t)
        });
        if t >= 1. {
            return div().child(value.to_string());
        }
        window.request_animation_frame();
        digits(from, to, t)
    }
}

// The places line up from the right; an unchanged place stands still.
fn digits(from: i64, to: i64, t: f32) -> Div {
    let up = to > from;
    // An ease-out cubic: fastest at the start, which is where the smear is strongest.
    let eased = 1. - (1. - t).powi(3);
    let speed = (1. - t).powi(2);
    div().flex().children(places(from, to).into_iter().map(|pair| match pair {
        (o, n) if o == n => div().children(n.map(String::from)).into_any_element(),
        (o, n) => place(o, n, up, eased, speed),
    }))
}

// Each place's old and new character, aligned from the right; a place only one side has is None on the other.
fn places(from: i64, to: i64) -> Vec<(Option<char>, Option<char>)> {
    let (old, new): (Vec<char>, Vec<char>) = (from.to_string().chars().collect(), to.to_string().chars().collect());
    let width = old.len().max(new.len());
    let at = |s: &[char], i: usize| (i + s.len()).checked_sub(width).map(|j| s[j]);
    (0..width).map(|i| (at(&old, i), at(&new, i))).collect()
}

fn place(old: Option<char>, new: Option<char>, up: bool, eased: f32, speed: f32) -> AnyElement {
    let dir = if up { 1. } else { -1. };
    let sizer = new.or(old).map(String::from);
    div()
        .relative()
        .overflow_hidden()
        .child(div().invisible().children(sizer))
        .children(old.map(|c| smeared(c, -dir * eased, 1. - eased, speed)))
        .children(new.map(|c| smeared(c, dir * (1. - eased), eased, speed)))
        .into_any_element()
}

// One digit at `offset` slot heights from home, with ghost copies trailing it by its speed.
fn smeared(digit: char, offset: f32, opacity: f32, speed: f32) -> Div {
    let copy = |dy: f32, alpha: f32| {
        // lint-allow(raw-px): the smear's trail, computed from the digit's speed
        div().absolute().left_0().top(px(dy)).opacity(alpha).child(String::from(digit))
    };
    let trail = SMEAR * speed;
    div()
        .absolute()
        .left_0()
        .top(relative(offset))
        .size_full()
        .child(copy(0., opacity * (1. - 0.4 * speed)))
        .child(copy(-trail, opacity * GHOST * speed))
        .child(copy(trail, opacity * GHOST * speed))
}

#[cfg(test)]
mod tests {
    use super::places;

    #[test]
    fn places_line_up_from_the_right() {
        assert_eq!(places(9, 10), [(None, Some('1')), (Some('9'), Some('0'))]);
        assert_eq!(places(129, 130), [(Some('1'), Some('1')), (Some('2'), Some('3')), (Some('9'), Some('0'))]);
        assert_eq!(places(100, 99), [(Some('1'), None), (Some('0'), Some('9')), (Some('0'), Some('9'))]);
    }
}
