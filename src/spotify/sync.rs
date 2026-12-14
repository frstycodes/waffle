// A setting changed from Waffle (shuffle, repeat) shows at once and reaches Spotify one request at a time, as
// reactions do: a burst of clicks settles on the last one, Spotify's reports of an older value don't flicker it
// back meanwhile, and a refusal returns it to what Spotify last confirmed. A request lands as soon as the player
// queues it, before Spotify reports the change, so the click holds until a report carries it (or SETTLE_MS pass).

// How long a landed click waits for Spotify to report it before the reports win again.
const SETTLE_MS: i64 = 3000;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Syncing<T> {
    // What the last click asked for, what Spotify last confirmed, and what's on its way there.
    pub want: T,
    confirmed: T,
    sending: Option<T>,
    // When the last request landed, in ms.
    landed_at: Option<i64>,
}

// Records a click: `shown` is what Spotify had before this burst began.
pub fn want<T: Copy>(slot: &mut Option<Syncing<T>>, shown: T, want: T) {
    match slot {
        Some(sync) => sync.want = want,
        None => *slot = Some(Syncing { want, confirmed: shown, sending: None, landed_at: None }),
    }
}

// The value to send now, if one should go: none while a request is out or once Spotify has what was last asked for.
pub fn next<T: Copy + PartialEq>(slot: &mut Option<Syncing<T>>) -> Option<T> {
    let sync = slot.as_mut()?;
    if sync.sending.is_some() || sync.want == sync.confirmed {
        return None;
    }
    sync.sending = Some(sync.want);
    Some(sync.want)
}

// A request came back. Landed: what it carried is confirmed, and `next` says whether another must go.
// Refused: the slot clears and the confirmed value comes back to be shown.
pub fn landed<T: Copy>(slot: &mut Option<Syncing<T>>, ok: bool, now: i64) -> Option<T> {
    let sync = slot.as_mut()?;
    if ok {
        if let Some(sent) = sync.sending.take() {
            (sync.confirmed, sync.landed_at) = (sent, Some(now));
        }
        return None;
    }
    slot.take().map(|sync| sync.confirmed)
}

// Spotify reported `reported`: the click is done once everything asked for has landed and the report carries it,
// or it has waited SETTLE_MS for one.
pub fn seen<T: Copy + PartialEq>(slot: &mut Option<Syncing<T>>, reported: T, now: i64) {
    let Some(sync) = slot.as_ref() else { return };
    let settled = sync.sending.is_none() && sync.want == sync.confirmed;
    if settled && (reported == sync.want || sync.landed_at.is_some_and(|at| now - at > SETTLE_MS)) {
        *slot = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_burst_settles_on_the_last_click_and_a_refusal_goes_back() {
        let mut slot = None;
        want(&mut slot, false, true);
        assert_eq!(next(&mut slot), Some(true));
        // Clicks while it's out only move what's wanted.
        for click in [false, true, false] {
            want(&mut slot, true, click);
        }
        assert_eq!(next(&mut slot), None, "one request at a time");
        assert_eq!(landed(&mut slot, true, 0), None);
        assert_eq!(next(&mut slot), Some(false), "the landed on leaves the last click's off to send");
        assert_eq!(landed(&mut slot, true, 10), None);
        assert_eq!(next(&mut slot), None);
        seen(&mut slot, true, 20);
        assert!(slot.is_some(), "a stale report doesn't end the click");
        seen(&mut slot, false, 30);
        assert!(slot.is_none(), "settled once Spotify reports it");

        want(&mut slot, false, true);
        assert_eq!(next(&mut slot), Some(true));
        assert_eq!(landed(&mut slot, true, 0), None);
        seen(&mut slot, false, SETTLE_MS + 1);
        assert!(slot.is_none(), "a report that never comes stops holding the click");

        want(&mut slot, false, true);
        assert_eq!(next(&mut slot), Some(true));
        assert_eq!(landed(&mut slot, false, 0), Some(false), "refused: back to what Spotify has");
        assert!(slot.is_none());
    }
}
