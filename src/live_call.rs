// The call we're in, the Go Lives we watch in it, and what is offered back once it's gone.
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::{Duration, Instant},
};

use gpui_kit::{RenderImage, Task};

use crate::{call, discord::Channel, go_live, voice};

// A voice channel we're in. Dropping it leaves the channel.
pub(crate) struct Call {
    pub(crate) session: voice::VoiceSession,
    pub(crate) guild_id: Option<String>,
    pub(crate) channel: Channel,
    pub(crate) connected: bool,
    pub(crate) stage: voice::Stage,
    pub(crate) stats: Option<voice::Stats>,
    // Our processed mic level and whether the voice gate is open.
    pub(crate) level: (f32, bool),
    pub(crate) speaking: HashSet<String>,
    // When each person last stopped talking, for Discord's tile order.
    // lint-allow(unbounded-growth): one entry per person who spoke in a call, a few dozen at most; replaced on each speak
    pub(crate) last_spoke: HashMap<String, Instant>,
    // Latest camera frame per user, ours included.
    pub(crate) cameras: HashMap<String, Arc<RenderImage>>,
    pub(crate) camera_on: bool,
    // Go Lives we're watching, in the order we started them.
    pub(crate) watching: Vec<Watching>,
    // The stream shown large in Focus layout; the first watched when unset.
    pub(crate) focus: Option<String>,
    // Watched streams that ended, by streamer: each keeps a card until closed, and rejoins if they go live again.
    pub(crate) ended: Vec<String>,
    // Our own Go Live; dropping it ends the stream.
    pub(crate) sharing: Option<voice::GoLive>,
    // What we're sharing, as the Go Live panel names it ("Screen 1", an app, a window), with the app's icon.
    pub(crate) share_face: Option<go_live::ShareFace>,
    // The source behind `sharing`, kept so a quality change can keep it.
    pub(crate) share_source: Option<voice::ShareSource>,
    pub(crate) live_since: Option<Instant>,
    // When we joined, for the call header's timer.
    pub(crate) joined: Instant,
    // Our own Go Live from its local frames, for the panel thumbnail and the self-view.
    pub(crate) self_view: Option<(Arc<RenderImage>, Instant)>,
    // Discord's AV error conditions now holding, by user and code: the voice engine's, and the
    // ready timeouts the app keeps (a camera's under "camera:{id}").
    pub(crate) issues: HashSet<(String, u16)>,
    pub(crate) _events: Task<()>,
    pub(crate) _clock: Task<()>,
}

impl Call {
    pub(crate) fn watched(&self, streamer_id: &str) -> Option<&Watching> {
        self.watching.iter().find(|w| w.streamer_id == streamer_id)
    }

    // The stream shown large: the focused one, else the first watched.
    pub(crate) fn focused(&self) -> Option<&Watching> {
        self.focus.as_deref().and_then(|id| self.watched(id)).or(self.watching.first())
    }

    pub(crate) fn unwatch(&mut self, streamer_id: &str) -> Option<Watching> {
        let at = self.watching.iter().position(|w| w.streamer_id == streamer_id)?;
        self.issues.remove(&(format!("stream:{streamer_id}"), voice::issues::RECEIVER_READY_TIMEOUT));
        if self.focus.as_deref() == Some(streamer_id) {
            self.focus = None;
        }
        Some(self.watching.remove(at))
    }
}

// A call to offer back: where it was, and when it ended.
#[derive(Clone)]
pub(crate) struct VoiceNotice {
    pub(crate) guild_id: Option<String>,
    pub(crate) channel: Channel,
    pub(crate) at: Instant,
    pub(crate) why: NoticeWhy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NoticeWhy {
    // Another client of ours joined voice and took the call.
    Elsewhere,
    // Waffle restarted mid-call; the call is offered back rather than rejoined unasked.
    Restarted,
}

// How long after a call ends another client's voice state still explains why.
pub(crate) const TAKEN_ELSEWHERE_WINDOW: Duration = Duration::from_secs(10);

// Someone's Go Live we're watching. Dropping it stops the stream.
pub(crate) struct Watching {
    pub(crate) streamer_id: String,
    pub(crate) frame: Option<Arc<RenderImage>>,
    // When recent frames arrived, for the header's health dot.
    pub(crate) arrivals: std::collections::VecDeque<Instant>,
    // None for our own Go Live, shown from its local frames: watching it through Discord would
    // end it on stop, since leaving a stream and ending one are the same gateway op.
    pub(crate) watch: Option<voice::StreamWatch>,
    pub(crate) state: WatchState,
    // Zoom and pan in its tile.
    pub(crate) zoom: call::Zoom,
    // Reconnects in a row without a frame in between, which stretch the wait before the next.
    pub(crate) rejoins: u8,
}

// Discord's active-stream states (its web client, 2026-11-21), less ENDED, which is `Call::ended`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum WatchState {
    // Since when: Discord fails a watch with no STREAM_CREATE in 5 s (12 s on a Stage); None once it came.
    Connecting(Option<Instant>),
    Active,
    Reconnecting,
    // With Discord's error code, shown on the tile.
    Failed(u16),
}

// Discord's AV error codes for watching (its web client's error table, 2026-11-21).
pub(crate) const STREAM_FAILED_TO_START: u16 = 2001;
pub(crate) const STREAM_VIEW_LOW_FPS: u16 = 2002;
pub(crate) const STREAM_RECONNECTING: u16 = 2007;

pub(crate) const WATCH_TIMEOUT: Duration = Duration::from_secs(5);
pub(crate) const STAGE_WATCH_TIMEOUT: Duration = Duration::from_secs(12);
pub(crate) const STAGE_CHANNEL: u8 = 13;
// A dropped stream is rejoined after this long, more each time in a row.
pub(crate) const REJOIN_AFTER: Duration = Duration::from_secs(2);
// The streamer's voice state stops saying they're live while we still watch: Discord closes the
// stream this long after, unless they're live again.
pub(crate) const LIVE_LAPSE: Duration = Duration::from_secs(180);

impl Watching {
    pub(crate) fn new(streamer_id: String, frame: Option<Arc<RenderImage>>, watch: Option<voice::StreamWatch>) -> Self {
        let state = if watch.is_some() { WatchState::Connecting(Some(Instant::now())) } else { WatchState::Active };
        Self { streamer_id, frame, arrivals: Default::default(), watch, state, rejoins: 0, zoom: Default::default() }
    }

    pub(crate) fn ended(&self) -> bool {
        self.watch.as_ref().is_some_and(voice::StreamWatch::ended)
    }
}
