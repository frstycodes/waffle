// The camera device, held by the voice session rather than one connection, so a reconnect keeps it open
// (no light blinking off, no frozen self-view) and only hands its frames to the new connection. Turning the
// camera off closes the device from here too, so it goes off with no connection up to do it.

use std::{
    sync::{Arc, Mutex, mpsc::SyncSender},
    thread,
};

use super::{Shared, VideoSource, VoiceSession, camera, issues, video::VideoFrame};

type Sink = Arc<Mutex<Option<SyncSender<Arc<VideoFrame>>>>>;

pub(super) struct HeldCamera {
    id: String,
    _capture: camera::CameraCapture,
    // Where frames go to be sent: the current connection's send loop, replaced on reconnect.
    sink: Sink,
}

impl Drop for HeldCamera {
    // The device closes a moment later, on its own thread; nothing it still delivers is sent.
    fn drop(&mut self) {
        if let Ok(mut sink) = self.sink.lock() {
            *sink = None;
        }
    }
}

// The camera the user wants on (None = off). `turn` counts the changes, so turning it off and on again between
// two looks is still seen.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct CameraWant {
    pub(super) id: Option<String>,
    pub(super) turn: u64,
}

// Sends `id`'s frames to `to` from now on, opening the device only if it isn't the one already held. The
// send loop that fed on the camera before ends as its sender is replaced.
pub(super) fn attach(shared: &Arc<Shared>, id: &str, size: (u32, u32), to: SyncSender<Arc<VideoFrame>>) -> Result<(), String> {
    let mut held = shared.camera_feed.lock().map_err(|_| "Camera poisoned".to_owned())?;
    if let Some(camera) = held.as_ref().filter(|camera| camera.id == id) {
        *camera.sink.lock().map_err(|_| "Camera poisoned".to_owned())? = Some(to);
        return Ok(());
    }
    // The old device closes before the new one opens.
    *held = None;
    let sink: Sink = Arc::new(Mutex::new(Some(to)));
    let (feed, me, weak) = (sink.clone(), shared.user_id.clone(), Arc::downgrade(shared));
    let on_frame = move |frame: VideoFrame| {
        let frame = Arc::new(frame);
        if let Some(to) = feed.lock().ok().as_ref().and_then(|to| to.as_ref()) {
            let _ = to.try_send(frame.clone());
        }
        if let Some(shared) = weak.upgrade() {
            shared.publish_frame(&me, VideoSource::Camera, frame);
        }
    };
    let (weak, mine, ended_id) = (Arc::downgrade(shared), Arc::downgrade(&sink), id.to_owned());
    let on_end = move |error: String| {
        if let (Some(shared), Some(mine)) = (weak.upgrade(), mine.upgrade()) {
            shared.camera_ended(&ended_id, &mine, &error);
        }
    };
    let wanted = || shared.camera_wanted().as_deref() == Some(id);
    let capture = camera::start(id, size, &wanted, on_frame, on_end)?;
    // Turned off, or the call left, while it opened: dropped here, it closes again.
    if !wanted() {
        return Err(camera::NOT_WANTED.into());
    }
    *held = Some(HeldCamera { id: id.to_owned(), _capture: capture, sink });
    Ok(())
}

impl Shared {
    pub(super) fn camera_want(&self) -> CameraWant {
        self.camera.lock().map(|want| want.clone()).unwrap_or_default()
    }

    pub(super) fn camera_wanted(&self) -> Option<String> {
        self.camera_want().id
    }

    fn want_camera(&self, id: Option<String>) {
        if let Ok(mut want) = self.camera.lock() {
            *want = CameraWant { id, turn: want.turn + 1 };
        }
    }

    // Closes the device unless a camera is wanted again by now. Waits for one that is still opening.
    pub(super) fn release_camera(&self) {
        if let Ok(mut held) = self.camera_feed.lock()
            && self.camera_wanted().is_none()
        {
            *held = None;
        }
    }

    // Off at once, with or without a connection. The device closes on a thread of its own: opening one can hold
    // the feed for as long as the permission prompt is up.
    pub(super) fn turn_camera_off(self: &Arc<Self>) {
        self.want_camera(None);
        self.drop_camera_frame();
        let shared = self.clone();
        let _ = thread::Builder::new().name("waffle-camera-release".into()).spawn(move || shared.release_camera());
    }

    // Our own picture still waiting for the UI, which would bring the tile back.
    fn drop_camera_frame(&self) {
        if let Ok(mut frames) = self.frames.lock() {
            frames.remove(&(self.user_id.clone(), VideoSource::Camera));
        }
    }

    // Camera `id` couldn't be opened, or stopped by itself: it turns off, for Discord too, unless another one was
    // picked since.
    pub(super) fn camera_failed(&self, id: &str, error: &str) {
        eprintln!("voice: camera: {error}");
        match self.camera.lock() {
            Ok(mut want) if want.id.as_deref() == Some(id) => *want = CameraWant { id: None, turn: want.turn + 1 },
            _ => return,
        }
        self.drop_camera_frame();
        self.release_camera();
        if let Ok(mut failure) = self.camera_failure.lock() {
            *failure = Some(camera::plain(error));
        }
        self.issue(&self.camera_issue_key(), issues::CAMERA_FAILED, true);
        self.send_voice_state();
    }

    // The device behind `sink` stopped by itself (unplugged, taken over).
    fn camera_ended(&self, id: &str, sink: &Sink, error: &str) {
        let Ok(mut held) = self.camera_feed.lock() else { return };
        if !held.as_ref().is_some_and(|camera| Arc::ptr_eq(&camera.sink, sink)) {
            return;
        }
        *held = None;
        drop(held);
        self.camera_failed(id, error);
    }

    fn camera_issue_key(&self) -> String {
        format!("camera:{}", self.user_id)
    }
}

impl VoiceSession {
    // Camera id from `cameras()`; None turns the camera off. One that is gone gives way to the first there is.
    // Our own frames come back as `StreamFrame { source: Camera }` with our user id. A camera that then can't be
    // opened, or stops, turns itself off: see `take_camera_failure`.
    pub fn set_camera(&self, id: Option<String>) -> Result<(), String> {
        let shared = &self.shared;
        match id {
            None => shared.turn_camera_off(),
            Some(id) => {
                let id = camera::present(Some(&id), &camera::cameras()).ok_or(camera::NO_CAMERA)?;
                if let Ok(mut failure) = shared.camera_failure.lock() {
                    *failure = None;
                }
                shared.issue(&shared.camera_issue_key(), issues::CAMERA_FAILED, false);
                shared.want_camera(Some(id));
            }
        }
        shared.send_voice_state();
        Ok(())
    }

    // Why our camera turned itself off, once, as a sentence to show. `VoiceEvent::Issue` with
    // `issues::CAMERA_FAILED` says when to look.
    pub fn take_camera_failure(&self) -> Option<String> {
        self.shared.camera_failure.lock().ok()?.take()
    }
}

#[cfg(test)]
mod tests {
    use std::{sync::mpsc::sync_channel, time::{Duration, Instant}};

    use super::*;
    use crate::voice::{VoiceEvent, tests::shared_and_gateway};

    fn holding(shared: &Shared, id: &str) -> Sink {
        let sink: Sink = Arc::new(Mutex::new(Some(sync_channel(1).0)));
        *shared.camera_feed.lock().unwrap() = Some(HeldCamera { id: id.into(), _capture: camera::CameraCapture::fake(), sink: sink.clone() });
        shared.want_camera(Some(id.into()));
        sink
    }

    fn frame() -> Arc<VideoFrame> {
        Arc::new(VideoFrame { width: 2, height: 2, bgra: vec![0; 16] })
    }

    #[test]
    fn turning_the_camera_off_closes_the_device_with_no_connection_up() {
        let (shared, _rx, _out) = shared_and_gateway();
        let shared = Arc::new(shared);
        let sink = holding(&shared, "a");
        shared.turn_camera_off();
        let deadline = Instant::now() + Duration::from_secs(5);
        while shared.camera_feed.lock().unwrap().is_some() {
            assert!(Instant::now() < deadline, "the device stays open");
            thread::sleep(Duration::from_millis(5));
        }
        assert!(sink.lock().unwrap().is_none(), "frames still coming go nowhere");
    }

    #[test]
    fn a_camera_turned_back_on_is_not_closed_by_the_late_release() {
        let (shared, _rx, _out) = shared_and_gateway();
        holding(&shared, "a");
        shared.release_camera();
        assert!(shared.camera_feed.lock().unwrap().is_some());
        let before = shared.camera_want();
        shared.want_camera(None);
        shared.want_camera(Some("a".into()));
        assert_ne!(shared.camera_want(), before, "off and on again is seen as a change");
    }

    #[test]
    fn our_late_frames_do_not_bring_the_tile_back() {
        let (shared, mut rx, _out) = shared_and_gateway();
        let shared = Arc::new(shared);
        shared.want_camera(Some("a".into()));
        shared.publish_frame("me", VideoSource::Camera, frame());
        assert!(rx.try_recv().is_ok());
        shared.turn_camera_off();
        shared.publish_frame("me", VideoSource::Camera, frame());
        assert!(rx.try_recv().is_err());
        assert!(shared.frames.lock().unwrap().is_empty());
    }

    #[test]
    fn a_failed_camera_turns_off_and_says_why_unless_another_was_picked() {
        let (shared, mut rx, mut out) = shared_and_gateway();
        shared.want_camera(Some("b".into()));
        shared.camera_failed("a", "in use");
        assert_eq!(shared.camera_wanted().as_deref(), Some("b"), "the newer choice is still to be tried");
        assert!(rx.try_recv().is_err());
        shared.camera_failed("b", camera::NO_PERMISSION);
        assert_eq!(shared.camera_wanted(), None);
        assert!(matches!(rx.try_recv(), Ok(VoiceEvent::Issue { code: issues::CAMERA_FAILED, active: true, .. })));
        assert_eq!(shared.camera_failure.lock().unwrap().as_deref(), Some(camera::plain(camera::NO_PERMISSION).as_str()));
        let sent: serde_json::Value = serde_json::from_str(&out.try_recv().unwrap()).unwrap();
        assert_eq!(sent["d"]["self_video"], false);
    }

    #[test]
    fn an_unplugged_camera_goes_off_but_a_replaced_one_changes_nothing() {
        let (shared, mut rx, _out) = shared_and_gateway();
        let old = holding(&shared, "a");
        let now = holding(&shared, "a");
        shared.camera_ended("a", &old, "gone");
        assert!(shared.camera_feed.lock().unwrap().is_some(), "that was the capture before this one");
        shared.camera_ended("a", &now, "gone");
        assert!(shared.camera_feed.lock().unwrap().is_none());
        assert_eq!(shared.camera_wanted(), None);
        assert!(matches!(rx.try_recv(), Ok(VoiceEvent::Issue { code: issues::CAMERA_FAILED, .. })));
    }
}
