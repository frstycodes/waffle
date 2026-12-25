//! WAFFLE_READ_ONLY=1 (debug builds): Waffle signs in and reads, but nothing that would change the account leaves the
//! app: only GET requests are sent, and presence and voice stay unsent. Each one held back is named in the log.

use super::transport::Method;

const PRESENCE_UPDATE: u64 = 3;
const VOICE_STATE_UPDATE: u64 = 4;

pub(super) const REFUSED: &str = "This run only reads (WAFFLE_READ_ONLY).";

pub(super) fn on() -> bool {
    cfg!(debug_assertions) && std::env::var_os("WAFFLE_READ_ONLY").is_some()
}

pub(super) fn holds_request(method: &Method, path: &str) -> bool {
    let held = on() && writes(method);
    if held {
        eprintln!("read-only: held {method} {path}");
    }
    held
}

pub(super) fn holds_command(op: Option<u64>) -> bool {
    let held = on() && changes_account(op);
    if held {
        eprintln!("read-only: held gateway op {op:?}");
    }
    held
}

fn writes(method: &Method) -> bool {
    *method != Method::GET
}

fn changes_account(op: Option<u64>) -> bool {
    matches!(op, Some(PRESENCE_UPDATE | VOICE_STATE_UPDATE))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_reads_pass() {
        assert!(!writes(&Method::GET));
        assert!([Method::POST, Method::PUT, Method::PATCH, Method::DELETE].iter().all(writes));
        assert!(changes_account(Some(3)) && changes_account(Some(4)));
        assert!(!changes_account(Some(37)) && !changes_account(None));
    }
}
