// A clock counting down to an end, redrawing only itself.
use std::time::Duration;

use gpui_kit::{AnyView, App, Context, ElementId, IntoElement, ParentElement, Render, Task, Window, div};

// How long is left until something ends, ticking each second: "06:59:12", or "3:06:59:12" with days, then "Expired".
// Its own view, so the table around it never redraws for the clock.
// Keywords: countdown, expires, time left, remaining, timer, invite expiry
pub struct Countdown {
    end: i64,
    _tick: Task<()>,
}

impl Countdown {
    // `end` is Unix milliseconds.
    pub fn new(end: i64, cx: &mut Context<Self>) -> Self {
        let tick = cx.spawn(async move |this, cx| {
            while left(end) > 0 {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                // lint-allow(hot-notify): the label is whole seconds, so it changes on every tick until the end; the view is just this text.
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        });
        Self { end, _tick: tick }
    }

    // A clock kept for `key` while it's drawn, so it keeps its task between frames.
    pub fn keyed(key: impl Into<ElementId>, end: i64, window: &mut Window, cx: &mut App) -> AnyView {
        window.use_keyed_state(key, cx, |_, cx| Countdown::new(end, cx)).into()
    }
}

fn left(end: i64) -> i64 {
    (end - chrono::Utc::now().timestamp_millis()).max(0) / 1000
}

impl Render for Countdown {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("Countdown");
        div().child(remaining(left(self.end)))
    }
}

fn remaining(secs: i64) -> String {
    let clock = format!("{:02}:{:02}:{:02}", secs / 3600 % 24, secs / 60 % 60, secs % 60);
    match secs / 86_400 {
        _ if secs <= 0 => "Expired".into(),
        0 => clock,
        days => format!("{days}:{clock}"),
    }
}

#[cfg(test)]
mod tests {
    use super::remaining;

    #[test]
    fn days_lead_only_when_there_are_some() {
        assert_eq!(remaining(0), "Expired");
        assert_eq!(remaining(59), "00:00:59");
        assert_eq!(remaining(3 * 86_400 + 6 * 3600 + 59 * 60 + 12), "3:06:59:12");
    }
}
