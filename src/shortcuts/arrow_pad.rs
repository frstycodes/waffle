// The four arrows in the Keyboard combos dialog, to play with the arrow keys or the pointer: each lights and
// sounds its note.
use std::time::{Duration, Instant};

use gpui_kit::{App, Context, Div, Entity, KeyDownEvent, KeyUpEvent, Task, Window, prelude::*};

use crate::{
    icons::Glyph,
    sounds::{self, Cue},
    ui,
};

// A held key repeats faster than a note is worth hearing again.
const NOTE_EVERY: Duration = Duration::from_millis(100);
const CLICK_LIT: Duration = Duration::from_millis(500);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Arrow {
    Left,
    Down,
    Up,
    Right,
}

impl Arrow {
    const ALL: [Arrow; 4] = [Arrow::Left, Arrow::Down, Arrow::Up, Arrow::Right];

    fn of(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.look().0 == key)
    }

    // Its key, glyph, name and note.
    fn look(self) -> (&'static str, Glyph, &'static str, Cue) {
        match self {
            Arrow::Left => ("left", Glyph::ArrowLeft, "Left", Cue::ArrowLeft),
            Arrow::Down => ("down", Glyph::ArrowDown, "Down", Cue::ArrowDown),
            Arrow::Up => ("up", Glyph::ArrowUp, "Up", Cue::ArrowUp),
            Arrow::Right => ("right", Glyph::ArrowRight, "Right", Cue::ArrowRight),
        }
    }
}

#[derive(Default)]
struct Pad {
    held: [bool; 4],
    played: [Option<Instant>; 4],
    // A click's light goes out by itself; the next click on the same arrow replaces the wait.
    lit: [Option<Task<()>>; 4],
}

impl Pad {
    // Whether its note is due, taking it if so.
    fn note_due(&mut self, arrow: Arrow, now: Instant) -> bool {
        let last = &mut self.played[arrow as usize];
        let due = last.is_none_or(|at| now.duration_since(at) >= NOTE_EVERY);
        if due {
            *last = Some(now);
        }
        due
    }

    fn press(&mut self, arrow: Arrow, cx: &mut Context<Self>) {
        if self.note_due(arrow, Instant::now()) {
            sounds::play(arrow.look().3);
        }
        self.hold(arrow, true, cx);
    }

    fn hold(&mut self, arrow: Arrow, on: bool, cx: &mut Context<Self>) {
        if self.held[arrow as usize] != on {
            self.held[arrow as usize] = on;
            cx.notify();
        }
    }

    fn tap(&mut self, arrow: Arrow, cx: &mut Context<Self>) {
        self.press(arrow, cx);
        self.lit[arrow as usize] = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(CLICK_LIT).await;
            this.update(cx, |this, cx| this.hold(arrow, false, cx)).ok();
        }));
    }
}

/// The dialog's body with the arrows under what it holds already, and its arrow keys playing them.
pub(super) fn with_arrows(body: Div, window: &mut Window, cx: &mut App) -> Div {
    let pad: Entity<Pad> = window.use_keyed_state("combos-arrows", cx, |_, _| Pad::default());
    let held = pad.read(cx).held;
    let arrows = Arrow::ALL.map(|arrow| {
        let (_, glyph, name, _) = arrow.look();
        let pad = pad.clone();
        ui::Button::new(("combos-arrow", arrow as usize))
            .variant(ui::ButtonVariant::Secondary)
            .size(ui::ButtonSize::IconLg)
            .icon(glyph)
            .tooltip_text(name)
            .toggled(held[arrow as usize])
            .on_click(move |_, _, cx| pad.update(cx, |pad, cx| pad.tap(arrow, cx)))
    });
    let (down, up) = (pad.clone(), pad);
    body.capture_key_down(move |event: &KeyDownEvent, _, cx| {
        let Some(arrow) = Arrow::of(&event.keystroke.key).filter(|_| !event.keystroke.modifiers.modified()) else { return };
        cx.stop_propagation();
        down.update(cx, |pad, cx| pad.press(arrow, cx));
    })
    .capture_key_up(move |event: &KeyUpEvent, _, cx| {
        if let Some(arrow) = Arrow::of(&event.keystroke.key) {
            up.update(cx, |pad, cx| pad.hold(arrow, false, cx));
        }
    })
    .child(ui::row().justify_center().gap_2().children(arrows))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_held_arrow_sounds_at_most_ten_times_a_second() {
        let (mut pad, start) = (Pad::default(), Instant::now());
        let at = |ms| start + Duration::from_millis(ms);
        assert!(pad.note_due(Arrow::Up, at(0)));
        assert!(!pad.note_due(Arrow::Up, at(40)));
        assert!(pad.note_due(Arrow::Left, at(40)), "each arrow keeps its own time");
        assert!(pad.note_due(Arrow::Up, at(120)));
    }

    #[test]
    fn arrows_go_by_their_keys() {
        assert_eq!(Arrow::ALL.map(|a| Arrow::of(a.look().0)), Arrow::ALL.map(Some));
        assert_eq!(Arrow::of("enter"), None);
    }
}
