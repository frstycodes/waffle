use super::*;
use crate::p2p::{
    app::share_text,
    disk::Role,
    manifest::Manifest,
    swarm::PeerSummary,
    transfer::{Face, NodeKey, Own, Phase, Place, Transfer, stage},
};

// Waffle P2P cards in a DM with Wren ("p2p-dm") or a four-person group ("p2p-group"), one per state: offered,
// downloading, waiting, saved and failed on someone else's file; waiting, being downloaded and done on yours.
pub(super) fn demo_p2p_place(waffle: &mut Waffle, scene: &str, window: &mut Window, cx: &mut Context<Waffle>) {
    let me = me_user();
    let wren = user("8388608", "Wren");
    let others = [wren.clone(), user("16777216", "toma reed"), user("20971520", "ferris")];
    let (place, mut chat) = match scene {
        "p2p-group" => (Place::Group, channel("p2p-group", "Ranked squad", ChannelKind::Dm, None)),
        _ => (Place::Dm, channel("p2p-dm", "Wren", ChannelKind::Dm, None)),
    };
    chat.recipients = match place {
        Place::Group => others.to_vec(),
        Place::Dm | Place::Server => vec![wren.clone()],
    };
    chat.raw_type = if place == Place::Group { 3 } else { 1 };
    chat.recipient = (place == Place::Dm).then(|| wren.clone());
    let members: Vec<String> = chat.recipients.iter().map(|u| u.id.clone()).collect();
    let file = |n: u8, name: &str, size: u64, sender: &crate::discord::User| Manifest { name: name.into(), size, mime: "application/zip".into(), root: [n; 32], key: [n; 32], sender_id: sender.id.clone(), sender_node: [n; 32], video: None };
    let face = |u: &crate::discord::User, proven| Face { name: u.name.clone(), avatar: u.avatar.clone(), proven };
    let downloading = |u: &crate::discord::User, of: u32| PeerSummary { user_id: u.id.clone(), is_sender: false, pieces_from: 0, pieces: of * 41 / 100, relayed: false };
    let weak = cx.entity().downgrade();
    let mut posts = Vec::new();
    let states = [
        (file(41, "holiday-photos.zip", 1_200_000_000, &wren), Phase::Offered, 0),
        (file(42, "holiday-photos-raw.zip", 1_200_000_000, &wren), Phase::Fetching, 41),
        (file(43, "trip-video-4k.zip", 3_400_000_000, &wren), Phase::Fetching, 0),
        (file(44, "soundboard-pack.zip", 640_000_000, &wren), Phase::Saved(std::path::PathBuf::from("/tmp")), 0),
        (file(45, "game-clips.zip", 2_100_000_000, &wren), Phase::Failed("Couldn't save it: your disk is full".into()), 0),
        (file(46, "mixtape.zip", 380_000_000, &me), Phase::Sharing, 0),
        (file(47, "build-0.38.zip", 900_000_000, &me), Phase::Sharing, 1),
        (file(48, "wallpapers.zip", 220_000_000, &me), Phase::Stopped, 0),
    ];
    for (i, (manifest, phase, percent)) in states.into_iter().enumerate() {
        let author = if manifest.sender_id == me.id { me.clone() } else { wren.clone() };
        posts.push(Message { id: format!("p2p-place-{i}"), channel_id: chat.id.clone(), author: author.clone(), content: share_text(&manifest), timestamp: "2026-12-16T08:30:00Z".into(), ..Default::default() });
        let mine = author.id == me.id;
        let count = crate::p2p::crypt::piece_count(manifest.size) as u32;
        let (role, key) = if mine { (Role::Sending, NodeKey::Sending([i as u8; 32])) } else { (Role::Receiving, NodeKey::Receiving) };
        let mut t = Transfer::new(manifest, role, phase, key, weak.clone());
        (t.place, t.channel, t.sender_name) = (place, chat.id.clone(), author.name.clone());
        t.who = if place == Place::Dm { wren.name.clone() } else { String::new() };
        t.have = count * percent / 100;
        if percent > 1 {
            t.faces = vec![face(&wren, true), face(&others[1], false)];
        }
        if mine {
            t.own = Own::new(place, members.clone(), Some("/tmp".into()));
            // The second of yours is being downloaded; in a group two already have it.
            if percent == 1 {
                t.peers = vec![downloading(&wren, count)];
                t.faces = vec![face(&wren, false)];
                if place == Place::Group {
                    t.own.got_it.extend(members[1..].iter().cloned());
                }
            }
            if t.phase == Phase::Stopped {
                t.own.got_it.extend(members.iter().cloned());
            }
        }
        stage(t, cx);
    }
    waffle.dms.push(chat.clone());
    waffle.feeds.insert(chat.id.clone(), Feed { messages: std::sync::Arc::new(posts), loaded: true, ..Default::default() });
    waffle.restore = None;
    waffle.guild_id = None;
    waffle.open_channel(chat, window, cx);
}
