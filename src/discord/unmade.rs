//! Ids of things Waffle shows before Discord has them, such as a thread still being written. They look like no real
//! id, and nothing that names one leaves the app: `transport::Request` won't send it, nor `Client::gateway`.

const PREFIX: &str = "waffle-unmade-thread:";
// The same, as a query string carries it.
const PREFIX_ENCODED: &str = "waffle-unmade-thread%3A";

/// The stand-in id of what is being made from `from`, a real id.
pub fn unmade_id(from: &str) -> String {
    format!("{PREFIX}{from}")
}

pub fn is_unmade(id: &str) -> bool {
    id.starts_with(PREFIX)
}

pub(super) fn names_unmade(sent: &str) -> bool {
    sent.contains(PREFIX) || sent.contains(PREFIX_ENCODED)
}

pub(super) const REFUSED: &str = "This thread hasn't been created yet.";
