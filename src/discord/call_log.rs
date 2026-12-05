// `WAFFLE_CALL_LOG=1` appends every DM-call and voice-state gateway event, as Discord sent it, to
// `call-events.log` in the data directory: one JSON line each, with the time it arrived.
// GAP: a diagnostic for DM calls where the caller never sees the callee join; remove once that's found.
use std::{io::Write, sync::OnceLock, time::{SystemTime, UNIX_EPOCH}};

use serde_json::{Value, json};

const KINDS: [&str; 4] = ["VOICE_STATE_UPDATE", "CALL_CREATE", "CALL_UPDATE", "CALL_DELETE"];

pub(super) fn note(kind: &str, d: &Value) {
    if !KINDS.contains(&kind) || !enabled() {
        return;
    }
    let Some(path) = crate::store::data_dir().map(|dir| dir.join("call-events.log")) else { return };
    let at = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |t| t.as_millis());
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(file, "{}", json!({ "at": at, "kind": kind, "d": d }));
    }
}

fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("WAFFLE_CALL_LOG").is_some())
}
