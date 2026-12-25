// Our camera on the voice connection.

use super::*;

// Follows `Shared::camera`: starts and stops the camera, its encoder and the op 12 announcement.
pub(super) fn camera_loop(link: &Arc<Link>, feedback: &Arc<Feedback>, stop: &Arc<AtomicBool>) {
    let mut on = false;
    let mut seen = None;
    while !stop.load(Ordering::Relaxed) {
        let want = link.shared.camera_want();
        // The first look counts as a change, so a camera turned off between connections closes even then.
        if seen != Some(want.turn) {
            seen = Some(want.turn);
            let was_on = on;
            on = match &want.id {
                None => {
                    link.shared.release_camera();
                    false
                }
                Some(id) => match start_camera(link, feedback, id, stop) {
                    Ok(()) => true,
                    Err(e) => {
                        if e != super::super::camera::NOT_WANTED {
                            link.shared.camera_failed(id, &e);
                        }
                        false
                    }
                },
            };
            if on || was_on {
                let ssrcs = Ssrcs { audio: link.ssrc, video: link.video_ssrc, rtx: link.rtx_ssrc };
                let op = super::super::announce_video(&ssrcs, VideoKind::Camera, on);
                let _ = link.ws.unbounded_send(WsMessage::Text(op.to_string()));
            }
        }
        thread::sleep(CAMERA_POLL);
    }
}

// Frames go to the encoder (dropped if it lags) and back to the UI as our self-preview.
fn start_camera(link: &Arc<Link>, feedback: &Arc<Feedback>, id: &str, stop: &Arc<AtomicBool>) -> Result<(), String> {
    let (tx, frames) = std_mpsc::sync_channel::<Arc<VideoFrame>>(1);
    super::super::held_camera::attach(&link.shared, id, CAMERA_SIZE, tx)?;
    link.keyframe.store(true, Ordering::Relaxed);
    let (l, f, s) = (link.clone(), feedback.clone(), stop.clone());
    let bitrate = video_bitrate(CAMERA_SIZE.0, CAMERA_SIZE.1, CAMERA_FPS);
    // The loop ends with the connection, or when the held camera's sender moves on (another camera, or off).
    let feed = Feed { frames, covered: Arc::default(), fps: CAMERA_FPS, bitrate, shares_app: false, _device: Box::new(()) };
    spawn("waffle-camera-send", move || video_send_loop(&l, &f, feed, &std_mpsc::channel().1, &s))?;
    Ok(())
}
