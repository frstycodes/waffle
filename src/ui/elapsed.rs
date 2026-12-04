// A clock counting up from a start, redrawing only itself.
use std::time::Duration;

use gpui_kit::{AnyView, App, Context, ElementId, IntoElement, ParentElement, Render, Task, Window, div};

// How long something has run, as Discord's live activity timers show it: "4:07", or "1:02:09" past an hour.
// Its own view, ticking once a second, so the list around it never redraws for the clock.
// Keywords: elapsed, timer, clock, count up, duration, live time, playing for, stopwatch
pub struct Elapsed {
    start: i64,
    _tick: Task<()>,
}

impl Elapsed {
    pub fn new(start: i64, cx: &mut Context<Self>) -> Self {
        let tick = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                // lint-allow(hot-notify): the label is whole seconds, so it changes on every tick; the view is just this text.
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        });
        Self { start, _tick: tick }
    }

    // A clock kept for `key` while it's drawn, so it keeps its task between frames.
    pub fn keyed(key: impl Into<ElementId>, start: i64, window: &mut Window, cx: &mut App) -> AnyView {
        window.use_keyed_state(key, cx, |_, cx| Elapsed::new(start, cx)).into()
    }
}

impl Render for Elapsed {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("Elapsed");
        div().child(clock((chrono::Utc::now().timestamp_millis() - self.start).max(0) / 1000))
    }
}

pub(crate) fn clock(secs: i64) -> String {
    match secs / 3600 {
        0 => format!("{}:{:02}", secs / 60, secs % 60),
        h => format!("{h}:{:02}:{:02}", secs / 60 % 60, secs % 60),
    }
}

#[cfg(test)]
mod tests {
    use super::clock;

    #[test]
    fn clock_drops_hours_until_there_are_some() {
        assert_eq!(clock(0), "0:00");
        assert_eq!(clock(247), "4:07");
        assert_eq!(clock(3729), "1:02:09");
    }
}
