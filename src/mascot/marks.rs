// The dog's mark in the chat: carrying the count of new messages on the unread line.
use std::time::Duration;

use gpui_kit::{Animation, AnimationExt as _, App, FontWeight, IntoElement, RenderOnce, SharedString, Window, canvas, div, point, prelude::*, px};

use super::dog::{self, Pose};
use crate::{palette, ui};

// The dog on the unread line, stretched to hold its label.
const DOG_HEIGHT: f32 = 48.;
const DOG_UNIT: f32 = DOG_HEIGHT / 70.;
// The part of the logo's units its box shows: from here, and this much past the head.
const DOG_FROM: (f32, f32) = (4., 32.);
const DOG_PAST: f32 = 92.;
// Room either side of the label, together.
const LABEL_ROOM: f32 = 28.;
// How far the head has come down from the logo, and how much of its arc the back keeps: nearly level.
const LEVEL: Pose = Pose { y: 36., bend: 0.12, eye: 3.4, ..Pose::REST };
const WAG_AFTER: f32 = 0.26;
const WAG: f32 = 1.1;

#[derive(IntoElement)]
pub struct UnreadDog {
    label: SharedString,
}

impl UnreadDog {
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self { label: label.into() }
    }
}

impl RenderOnce for UnreadDog {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let mut style = window.text_style();
        style.font_weight = FontWeight::BOLD;
        let run = style.to_run(self.label.len());
        let label = f32::from(window.text_system().shape_line(self.label.clone(), ui::TEXT_XS, &[run], None).width);
        let stretch = (label + LABEL_ROOM) / DOG_UNIT - 48.;
        let dog = move |pose: Pose| {
            canvas(|_, _, _| {}, move |bounds, _, window, _| {
                dog::paint(window, bounds.origin - point(px(DOG_FROM.0 * DOG_UNIT), px(DOG_FROM.1 * DOG_UNIT)), DOG_UNIT, palette::alert(), Pose { x: stretch, ..pose });
            })
            .absolute()
            .inset_0()
        };
        let body = div().absolute().inset_0();
        let body = if cx.reduce_motion() {
            body.child(dog(LEVEL)).into_any_element()
        } else {
            // Once, when the line comes into view: it's pleased to see you.
            body.with_animation("unread-wag", Animation::new(Duration::from_secs_f32(WAG_AFTER + WAG)), move |body, t| body.child(dog(wag((t * (WAG_AFTER + WAG) - WAG_AFTER) / WAG)))).into_any_element()
        };
        div().relative().flex_none().w(px((stretch + DOG_PAST) * DOG_UNIT)).h(px(DOG_HEIGHT)).child(body).child(
            // The torso's middle.
            ui::row()
                .absolute()
                .top(px((LABEL_AT - LABEL_HEIGHT / 2.) * DOG_UNIT))
                .h(px(LABEL_HEIGHT * DOG_UNIT))
                .left(px((stretch / 2. + 43. - LABEL_WIDTH / 2.) * DOG_UNIT))
                .w(px(LABEL_WIDTH * DOG_UNIT))
                .justify_center()
                .text_size(ui::TEXT_XS)
                .font_weight(FontWeight::BOLD)
                .text_color(gpui_kit::white())
                .child(self.label),
        )
    }
}

// The label's middle down the dog's box, and the box its line is centred in, in the logo's units.
const LABEL_AT: f32 = 42.;
const LABEL_WIDTH: f32 = 100.;
const LABEL_HEIGHT: f32 = 24.;

fn wag(t: f32) -> Pose {
    if !(0. ..1.).contains(&t) {
        return LEVEL;
    }
    let much = (6. * t).min(1.) * (1. - t).powf(1.5);
    Pose { tail: 14. * much * (34. * t).sin(), ear: 9. * much * (17. * t).sin(), ..LEVEL }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wag_starts_and_ends_at_rest() {
        assert_eq!(wag(-0.2), LEVEL);
        assert_eq!(wag(1.), LEVEL);
        assert!((wag(0.001).tail).abs() < 0.1 && (wag(0.999).tail).abs() < 0.1);
        assert!((0..100).any(|i| wag(i as f32 / 100.).tail.abs() > 5.));
    }
}
