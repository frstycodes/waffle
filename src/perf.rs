// Opt-in render counters, for the occasional check that the rules hold at runtime: run with WAFFLE_PERF=1 (`make
// perf SCENE=…`). Each view's render counts itself; about once a second the counts print to stderr, and any view
// redrawing more than STORM times in that second is called out. An idle window prints nothing, since nothing
// renders. Off (the default), a probe is one read of a cached flag.
use std::{
    collections::HashMap,
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};

// More redraws a second than a 60Hz animation needs half of: something notifies without a change.
const STORM: u32 = 30;

static ON: OnceLock<bool> = OnceLock::new();
static COUNTS: Mutex<Option<(Instant, HashMap<&'static str, u32>)>> = Mutex::new(None);
static TIMES: Mutex<Option<HashMap<&'static str, (u32, Duration)>>> = Mutex::new(None);
static EVENTS: Mutex<Option<HashMap<String, u32>>> = Mutex::new(None);

fn on() -> bool {
    *ON.get_or_init(|| std::env::var_os("WAFFLE_PERF").is_some())
}

// Counts one render of `view`; every `impl Render` starts with it (tools/ui_lint.py, render-probe).
pub fn probe(view: &'static str) {
    if !on() {
        return;
    }
    let Ok(mut counts) = COUNTS.lock() else { return };
    let (since, views) = counts.get_or_insert_with(|| (Instant::now(), HashMap::new()));
    *views.entry(view).or_default() += 1;
    if since.elapsed().as_secs_f32() < 1. {
        return;
    }
    let mut busiest: Vec<(&str, u32)> = views.drain().collect();
    busiest.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    let line: Vec<String> = busiest.iter().map(|(view, n)| format!("{view} {n}")).collect();
    eprintln!("[perf] renders in the last second: {}", line.join(", "));
    // An endless animation's own view (ui::Looping) is meant to draw every frame.
    for (view, n) in busiest.iter().filter(|(view, n)| *n > STORM && *view != "Looping") {
        eprintln!("[perf] redraw storm: {view} rendered {n} times; look for a notify that fires without a change");
    }
    *since = Instant::now();
    if let Ok(mut events) = EVENTS.lock()
        && let Some(events) = events.as_mut().filter(|e| !e.is_empty())
    {
        let mut busiest: Vec<(String, u32)> = events.drain().collect();
        busiest.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
        let line: Vec<String> = busiest.iter().map(|(kind, n)| format!("{kind} {n}")).collect();
        eprintln!("[perf] gateway events in the last second: {}", line.join(", "));
    }
    let Ok(mut times) = TIMES.lock() else { return };
    let Some(times) = times.as_mut().filter(|t| !t.is_empty()) else { return };
    let line: Vec<String> = times.drain().map(|(work, (n, total))| format!("{work} {n}× {:.1}ms", total.as_secs_f64() * 1e3)).collect();
    eprintln!("[perf] time in the last second: {}", line.join(", "));
}

// Runs `work`, adding its time to `label`'s total for the second, printed with the render counts.
pub fn timed<R>(label: &'static str, work: impl FnOnce() -> R) -> R {
    if !on() {
        return work();
    }
    let start = Instant::now();
    let result = work();
    let Ok(mut times) = TIMES.lock() else { return result };
    let entry = times.get_or_insert_with(HashMap::new).entry(label).or_default();
    entry.0 += 1;
    entry.1 += start.elapsed();
    result
}

// Counts one gateway dispatch of `kind`, printed with the render counts.
pub fn event(kind: &str) {
    if !on() {
        return;
    }
    let Ok(mut events) = EVENTS.lock() else { return };
    *events.get_or_insert_with(HashMap::new).entry(kind.to_owned()).or_default() += 1;
}

// Scroll responsiveness, with the counters on: for each trackpad (pixel) wheel event, the time from its dispatch to the
// start of the frame that draws it, and the gaps between frames while the wheel turns. Printed once a second of
// scrolling; a gap well past the display's refresh period is a dropped frame.
static WHEEL: Mutex<Option<WheelLog>> = Mutex::new(None);

#[derive(Default)]
struct WheelLog {
    since: Option<Instant>,
    pending: Vec<Instant>,
    latencies: Vec<Duration>,
    frames: Vec<Instant>,
    last_event: Option<Instant>,
}

// Frames are logged this long after the last wheel event, so a frame the display skipped shows as a gap.
const FOLLOW: Duration = Duration::from_millis(100);

pub fn wheel_probe() -> Option<impl gpui_kit::IntoElement> {
    use gpui_kit::Styled;
    on().then(|| {
        gpui_kit::canvas(
            |_, _, _| {},
            |_, _, window, _| {
                window.on_mouse_event(|event: &gpui_kit::ScrollEvent, phase, window, _| {
                    if phase != gpui_kit::DispatchPhase::Capture {
                        return;
                    }
                    let Ok(mut log) = WHEEL.lock() else { return };
                    let log = log.get_or_insert_with(WheelLog::default);
                    if event.delta.precise() {
                        log.pending.push(Instant::now());
                    }
                    let follow = log.last_event.is_none_or(|at| at.elapsed() > FOLLOW);
                    log.last_event = Some(Instant::now());
                    if follow {
                        window.on_next_frame(|window, _| wheel_frame(window));
                    }
                });
            },
        )
        .absolute()
        .size_0()
    })
}

fn wheel_frame(window: &mut gpui_kit::Window) {
    let now = Instant::now();
    let Ok(mut log) = WHEEL.lock() else { return };
    let Some(log) = log.as_mut() else { return };
    if log.last_event.is_some_and(|at| now - at < FOLLOW) {
        window.on_next_frame(|window, _| wheel_frame(window));
    } else {
        log.last_event = None;
    }
    let pending = std::mem::take(&mut log.pending);
    log.latencies.extend(pending.into_iter().map(|at| now - at));
    log.frames.push(now);
    let since = *log.since.get_or_insert(now);
    if now - since < Duration::from_secs(1) {
        return;
    }
    let mut gaps: Vec<Duration> = log.frames.windows(2).map(|w| w[1] - w[0]).filter(|g| *g < Duration::from_millis(100)).collect();
    let ms = |d: Duration| d.as_secs_f64() * 1e3;
    let pct = |v: &mut Vec<Duration>, p: f64| {
        v.sort();
        v.get(((v.len() as f64 - 1.) * p).round() as usize).map_or(0., |d| ms(*d))
    };
    let lat = &mut log.latencies;
    eprintln!(
        "[perf] wheel: {} frames, gap p50 {:.1}ms p95 {:.1}ms max {:.1}ms; trackpad event→frame ({}) p50 {:.1}ms p95 {:.1}ms max {:.1}ms",
        gaps.len(), pct(&mut gaps, 0.5), pct(&mut gaps, 0.95), pct(&mut gaps, 1.), lat.len(), pct(lat, 0.5), pct(lat, 0.95), pct(lat, 1.)
    );
    *log = WheelLog { last_event: log.last_event, ..WheelLog::default() };
}
