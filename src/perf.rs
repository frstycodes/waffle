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
