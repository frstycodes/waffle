// What our Go Live shows and how. A change (another window, quality or sound) is picked up by the live
// connection (`media::go_live`), which swaps its capture: the stream, and everyone watching it, stays.

use super::{GoLiveOptions, ShareSource, Shared, VoiceEvent, VoiceSession};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Share {
    pub(super) source: ShareSource,
    pub(super) options: GoLiveOptions,
}

impl Shared {
    pub(super) fn share(&self) -> Option<Share> {
        *self.share.lock().ok()?
    }

    pub(super) fn set_share(&self, share: Share) {
        if let Ok(mut current) = self.share.lock() {
            *current = Some(share);
        }
    }

    // `failed` couldn't be captured, so the stream goes on with `live`; not if something else was asked for since.
    pub(super) fn keep_share(&self, failed: Share, live: Share, error: String) {
        let Ok(mut current) = self.share.lock() else { return };
        if *current == Some(failed) {
            *current = Some(live);
            self.emit(VoiceEvent::ShareKept { source: live.source, error });
        }
    }
}

impl VoiceSession {
    // Our running Go Live shows `source` with `options` from now on. `ShareKept` reports a source that
    // couldn't be captured; the stream then stays as it was.
    pub fn change_share(&self, source: ShareSource, options: GoLiveOptions) {
        self.shared.set_share(Share { source, options });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_change_keeps_what_was_live_unless_replaced_since() {
        let (shared, mut rx) = crate::voice::tests::shared();
        let share = |id| Share { source: ShareSource::Window(id), options: GoLiveOptions::default() };
        shared.set_share(share(2));
        shared.keep_share(share(2), share(1), "gone".into());
        assert_eq!(shared.share(), Some(share(1)));
        assert!(matches!(rx.try_recv(), Ok(VoiceEvent::ShareKept { source: ShareSource::Window(1), .. })));
        shared.set_share(share(3));
        shared.keep_share(share(2), share(1), "gone".into());
        assert_eq!(shared.share(), Some(share(3)));
        assert!(rx.try_recv().is_err(), "a newer choice is still to be tried");
    }
}
