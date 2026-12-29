// Cloud storage in every state, with no storage behind it: the offer, each step of linking one, a file on its way,
// the settings page and what messages say.
use std::sync::{Arc, atomic::AtomicU64};

use super::*;
use crate::{
    SendState, UploadJob,
    attachments::Fit,
    cloud::{
        Bucket, Cloud, Kept, Linked, Provider,
        choice::Pick,
        kept::{Sent, Space, Trouble, now},
        note::Way,
        pick::For,
        rclone::Why,
        setup::{CloudSetup, Step},
        share::CloudFile,
    },
    discord::Upload,
    sending::refusals::Refusal,
    settings::Page,
};

const LONG_NAME: &str = "ep4-crew-raw-footage-all-angles-and-the-extra-takes-2026-11-14.mov";
const GB: f64 = 1024. * 1024. * 1024.;
const WREN: &str = "wren.hollis@example.com";
const FAMILY: &str = "hollis.family@example.com";
const MOSS: &str = "moss.lantern@example.com";

fn gb(n: f64) -> u64 {
    (n * GB) as u64
}

fn kept(id: &str, linked: Linked, name: &str, space: Option<(f64, f64)>) -> Kept {
    Kept { id: id.into(), linked, name: Some(name.into()), space: space.map(|(total, free)| Space { total: gb(total), free: gb(free) }), trouble: None }
}

fn bucket() -> Bucket {
    Bucket { endpoint: "https://s3.us-west-004.backblazeb2.com".into(), region: "us-west-004".into(), name: "moss-lantern-clips".into(), access_key: "demo".into(), public: None }
}

fn storages() -> Vec<Kept> {
    vec![
        kept("g1", Linked::GoogleDrive { config: "g1".into() }, WREN, Some((15., 8.8))),
        kept("g2", Linked::GoogleDrive { config: "g2".into() }, FAMILY, Some((15., 1.4))),
        kept("o1", Linked::OneDrive { config: "o1".into() }, MOSS, Some((5., 4.1))),
        kept("p1", Linked::PCloud { config: "p1".into() }, WREN, Some((10., 6.3))),
        kept("s1", Linked::S3(bucket()), "", None),
    ]
}

fn sent(storage: &str, name: &str, size: f64, place: &str, hours: i64) -> Sent {
    let at = now() - hours * 3600;
    Sent { storage: storage.into(), path: format!("Waffle/{name}"), name: name.into(), size: gb(size), url: "https://1drv.ms/v/c/1/ep4".into(), until: None, at, channel_id: "general".into(), place: place.into(), message_id: Some(format!("demo-{name}")), instead_of: None, deleting: false }
}

fn sent_files() -> Vec<Sent> {
    let mut files = vec![
        sent("g2", "winter-meetup-photos.zip", 2.2, "Juniper", 900),
        sent("o1", "map-textures-v3.zip", 0.9, "#art, Night Shift", 400),
        Sent { until: Some(now() - 3600), ..sent("s1", "set-recording-2026-11-02.flac", 2.8, "#music, Night Shift", 190) },
        sent("g1", "scrim-vod-full-match.mkv", 1.3, "#clips, Night Shift", 60),
        Sent { message_id: None, deleting: true, ..sent("g1", "old-cut.mov", 0.4, "#clips, Night Shift", 30) },
        sent("g1", "poster-print-300dpi.png", 0.6, "#general, Night Shift", 26),
        sent("g1", LONG_NAME, 0.2, "#general, Night Shift", 2),
    ];
    files.sort_by_key(|file| file.at);
    files
}

// A message of the user's in #general that has files going to a storage.
fn post(waffle: &mut Waffle, nonce: Option<&str>, state: SendState, content: &str, cx: &mut Context<Waffle>) {
    let id = nonce.map_or("demo-sent".to_owned(), |nonce| format!("pending-{nonce}"));
    let post = Message { id, channel_id: "general".into(), guild_id: Some("1".into()), author: me_user(), content: content.into(), timestamp: "2026-11-14T08:24:00Z".into(), nonce: nonce.map(Into::into), state, ..Default::default() };
    waffle.push_local(post, cx);
}

// The clip behind the link of the scene that plays one.
fn streamed(url: &str) -> Option<bytes::Bytes> {
    match url {
        "https://drive.google.com/open?id=ep4" => std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/testdata/tracks.mkv")).ok().map(Into::into),
        _ => demo_media(url),
    }
}

fn job(done: u64, now: Option<(Provider, String)>, instead_of: Option<(String, Why)>, error: Option<String>) -> UploadJob {
    let upload = Upload { path: "/nowhere/ep4.mov".into(), name: LONG_NAME.into(), size: gb(3.2), description: None, spoiler: false, sent: Arc::new(AtomicU64::new(done)) };
    let file = CloudFile { now, instead_of, ..CloudFile::new(upload, Pick::Usual) };
    UploadJob { channel_id: "general".into(), files: Vec::new(), cloud: vec![file], content: String::new(), reply_to: None, ping: true, options: Default::default(), error }
}

pub(super) fn cloud_scenes(waffle: &mut Waffle, scene: &str, window: &mut Window, cx: &mut Context<Waffle>) {
    if !scene.starts_with("cloud-") && !scene.starts_with("settings-cloud") {
        return;
    }
    waffle.greeting.notes = None;
    let mut cloud = Cloud { storages: storages(), sent: sent_files(), ..Default::default() };
    match scene {
        "settings-cloud" | "cloud-offer" | "cloud-choose" | "cloud-choose-refused" | "cloud-keys" | "cloud-keys-refused" | "cloud-downloading" | "cloud-browser" => cloud = Cloud::default(),
        "settings-cloud-one" | "cloud-verifying" | "cloud-linked" | "cloud-refused" => {
            cloud.storages.truncate(1);
            cloud.sent.retain(|file| file.storage == "g1");
        }
        "settings-cloud-trouble" => {
            let down = |why, said: &str| Some(Trouble { why, said: said.into(), at: now() });
            cloud.storages[0].trouble = down(Why::Busy, "Google Drive is too busy right now. Wait a few minutes and try again.");
            cloud.storages[2].trouble = down(Why::SignedOut, "OneDrive signed Waffle out.");
        }
        "settings-cloud-chosen" => cloud.always = Some("g2".into()),
        "cloud-went" => {
            cloud.sent.push(Sent { message_id: Some("demo-sent".into()), instead_of: Some((WREN.into(), Why::Busy)), ..sent("o1", "ep4.mov", 3.2, "#general, Night Shift", 0) });
        }
        _ => {}
    }
    waffle.prefs.cloud.insert(me_user().id, cloud);
    let pose = |waffle: &mut Waffle, provider, step, error, window: &mut Window, cx: &mut Context<Waffle>| {
        waffle.open_cloud_setup(Vec::new(), window, cx);
        if let Some(form) = waffle.admin_form::<CloudSetup>() {
            form.update(cx, |form, cx| form.pose(provider, step, error, cx));
        }
    };
    let refuse = |waffle: &mut Waffle, text: &str, way: Way, cx: &mut Context<Waffle>| {
        waffle.uploads.insert("demo-cloud".into(), job(0, None, None, Some(text.into())));
        waffle.desk.refusals.insert("demo-cloud".into(), Refusal { text: text.into(), reasons: false, cloud: Some(way) });
        post(waffle, Some("demo-cloud"), SendState::Failed, "the raw footage", cx);
    };
    match scene {
        "cloud-offer" => waffle.offer_cloud(LONG_NAME, 10 << 20, Vec::new(), cx),
        "cloud-choose" => waffle.open_cloud_setup(Vec::new(), window, cx),
        "cloud-choose-refused" => {
            let refused = "Google Drive said no to Waffle. Sign in again and allow access, or pick another storage.";
            pose(waffle, Provider::GoogleDrive, Step::Choose, Some(refused), window, cx)
        }
        "cloud-keys" => pose(waffle, Provider::S3, Step::Keys, None, window, cx),
        "cloud-keys-refused" => pose(waffle, Provider::S3, Step::Keys, Some("The secret access key doesn't match the access key ID."), window, cx),
        "cloud-downloading" => pose(waffle, Provider::S3, Step::Downloading { done: 14 << 20, total: 31 << 20 }, None, window, cx),
        "cloud-browser" => pose(waffle, Provider::GoogleDrive, Step::Browser, None, window, cx),
        "cloud-checking" => pose(waffle, Provider::S3, Step::Checking, None, window, cx),
        "cloud-verifying" => waffle.show_working("Verifying Google Drive…", cx),
        "cloud-linked" => waffle.show_done("Google Drive is ready.", cx),
        "cloud-refused" => waffle.show_failure("Google Drive is linked, but it's busy right now. Give it a few minutes.", cx),
        "cloud-tray" | "cloud-choice" => {
            demo_attachments_fit(waffle, window, cx);
            if let Some(mut big) = waffle.pending_files.first().cloned() {
                (big.name, big.source, big.size, big.fit) = (LONG_NAME.into(), "/nowhere/ep4.mov".into(), gb(3.2), Fit::Cloud);
                big.path = big.source.clone();
                let source = big.source.clone();
                waffle.pending_files.push(big);
                if scene == "cloud-choice" {
                    waffle.open_cloud_choice(gpui_kit::point(gpui_kit::px(CHOICE_AT.0), gpui_kit::px(CHOICE_AT.1)), For::File(source), cx);
                }
            }
        }
        "cloud-sending" | "cloud-moving" => {
            let moved = scene == "cloud-moving";
            let going = if moved { job(gb(0.4), Some((Provider::OneDrive, MOSS.into())), Some((WREN.into(), Why::Busy)), None) } else { job(gb(1.2), Some((Provider::GoogleDrive, WREN.into())), None, None) };
            waffle.uploads.insert("demo-cloud".into(), going);
            post(waffle, Some("demo-cloud"), SendState::Sending, "the raw footage", cx);
        }
        "cloud-went" => post(waffle, None, SendState::Sent, "the raw footage\n**ep4.mov** (3.20 GB) [Download](https://1drv.ms/v/c/1/ep4)", cx),
        "cloud-cards" => {
            let files = [
                format!("**{LONG_NAME}** (3.20 GB) [Download](https://drive.google.com/open?id=ep4)"),
                "**scrim-vod-full-match.mkv** (3.20 GB) [Download](https://u.pcloud.link/publink/show?code=XZ4)".into(),
                "**poster-print-300dpi.png** (3.20 GB) [Download](https://1drv.ms/u/c/1/poster)".into(),
                "**map-textures-v3.zip** (3.20 GB) [Download](https://drive.google.com/open?id=map)".into(),
                format!("**set-recording.flac** (2.80 GB) [Download](https://clips.s3.us-west-004.backblazeb2.com/set.flac) until <t:{}:D>", now() - 86400),
            ];
            let content = format!("everything from tonight\n{}", files.join("\n"));
            crate::cloud::card::pose(&content, &cx.weak_entity(), cx);
            post(waffle, None, SendState::Sent, &content, cx);
        }
        "cloud-video" | "cloud-video-left" => {
            let left = scene == "cloud-video-left";
            _ = crate::discord::DEMO_MEDIA.set(streamed);
            let content = format!("**{LONG_NAME}** (3.20 GB) [Download](https://drive.google.com/open?id=ep4)");
            post(waffle, None, SendState::Sent, &content, cx);
            let (_, files) = crate::cloud::shared::split(&content);
            if let (Some(message), Some(file)) = (waffle.feeds.get("general").and_then(|feed| feed.messages.last()).cloned(), files.first().cloned()) {
                // Once its card is on screen, as a click comes.
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(std::time::Duration::from_millis(500)).await;
                    cx.update(|cx| crate::cloud::card::play(&message, &file, &this, cx));
                    if left {
                        cx.background_executor().timer(std::time::Duration::from_millis(600)).await;
                        cx.update(crate::video::put_away);
                    }
                })
                .detach(); // lint-allow(detached-task): one-shot fixture step; ends after its timer
            }
        }
        "cloud-stuck" => refuse(waffle, &format!("Not sent. {FAMILY} is full, and you chose only that one."), Way::Another, cx),
        "cloud-stuck-all" => refuse(waffle, "Not sent. None of your storages could take this file.", Way::Link, cx),
        _ if scene.starts_with("settings-cloud") => waffle.open_settings(Page::CloudStorage, window, cx),
        _ => {}
    }
}

const CHOICE_AT: (f32, f32) = (420., 320.);
