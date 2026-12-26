// What our Go Live shows and how. A change (another window, quality or sound) is picked up by the live
// connection (`media::go_live`), which swaps its capture: the stream, and everyone watching it, stays.

use super::{GoLiveOptions, ShareSource, Shared, VoiceEvent, VoiceSession};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Share {
    pub(super) source: ShareSource,
    pub(super) options: GoLiveOptions,
}

// Which of the displays there are now `id` is; None asks for the primary one (0). One that's gone is an error,
// never another display: a stream that comes back on its own must not show a screen nobody picked.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(super) fn pick_screen(id: u32, screens: &[Option<usize>]) -> Result<Option<usize>, String> {
    if id == 0 {
        return Ok(None);
    }
    screens.iter().position(|screen| *screen == Some(id as usize)).map(Some).ok_or_else(|| "That screen is no longer connected".to_owned())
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
    fn a_screen_that_is_gone_is_never_swapped_for_another() {
        let screens = [Some(1), None, Some(3)];
        assert_eq!(pick_screen(3, &screens), Ok(Some(2)));
        assert_eq!(pick_screen(0, &screens), Ok(None), "the primary one");
        assert!(pick_screen(2, &screens).is_err());
        assert!(pick_screen(1, &[]).is_err());
    }

    #[test]
    fn a_source_that_cannot_be_captured_ends_the_stream() {
        use crate::voice::{media::StartError, transport::Ended};
        assert!(matches!(Ended::from(StartError::Capture("gone".into())), Ended::Dispatch(reason) if reason == "gone"), "no second identify");
        assert!(matches!(Ended::from(StartError::Media("socket".into())), Ended::Lost(_)));
    }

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
