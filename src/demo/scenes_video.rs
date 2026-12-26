// Videos Discord doesn't play, posted as it sends them: an .mkv it calls `application/octet-stream`, with two sounds and two
// subtitles (testdata/tracks.mkv), and one in a codec nothing here reads (testdata/ffv1.mkv).
use std::time::Duration;

use serde_json::json;

use super::*;

pub(super) const VIDEO_SCENES: [&str; 4] = [
    "video-mkv",
    "video-mkv-playing",
    "video-mkv-tracks",
    "video-mkv-cant-play",
];

pub(super) fn video_scenes(
    waffle: &mut Waffle,
    scene: &str,
    window: &mut Window,
    cx: &mut Context<Waffle>,
) {
    if !VIDEO_SCENES.contains(&scene) {
        return;
    }
    let _ = crate::discord::DEMO_MEDIA.set(video_file);
    let file = if scene == "video-mkv-cant-play" {
        "ffv1.mkv"
    } else {
        "tracks.mkv"
    };
    let sent = json!({
        "id": "971", "channel_id": "general", "author": { "id": "8388608", "username": "wren", "global_name": "Wren" },
        "timestamp": chrono::Utc::now().to_rfc3339(), "content": "found the old waffle tape",
        "attachments": [{ "id": "972", "filename": file, "size": 37_668, "url": format!("https://cdn.discordapp.com/attachments/demo/{file}"), "content_type": "application/octet-stream" }],
    });
    let (Some(message), Some(feed)) = (
        crate::discord::parse_message(&sent),
        waffle.feeds.get_mut("general"),
    ) else {
        return;
    };
    std::sync::Arc::make_mut(&mut feed.messages).push(message);
    waffle.list.reset(feed.messages.len());
    if scene == "video-mkv" {
        return;
    }
    let menu = scene == "video-mkv-tracks";
    // Its player is there once the message has been drawn.
    cx.spawn_in(window, async move |_, cx| {
        cx.background_executor()
            .timer(Duration::from_millis(800))
            .await;
        cx.update(|_, cx| crate::video::toggle("971-0", cx)).ok();
        if menu {
            cx.background_executor()
                .timer(Duration::from_millis(1500))
                .await;
            cx.update(|_, cx| crate::video::open_tracks("971-0", cx))
                .ok();
        }
    })
    .detach(); // lint-allow(detached-task): one-shot fixture step; ends after its timers, or when the view is gone
}

fn video_file(url: &str) -> Option<bytes::Bytes> {
    let name = url
        .strip_prefix("https://cdn.discordapp.com/attachments/demo/")
        .filter(|name| matches!(*name, "tracks.mkv" | "ffv1.mkv"));
    let Some(name) = name else {
        return demo_media(url);
    };
    std::fs::read(format!("{}/testdata/{name}", env!("CARGO_MANIFEST_DIR")))
        .ok()
        .map(Into::into)
}
