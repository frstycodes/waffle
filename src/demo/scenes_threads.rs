// Threads in every state: under their channel, in the lists that hold them, and being made.
use gpui_kit::{Context, Window};

use super::{channel, demo_at, user};
use crate::{
    Waffle,
    discord::{Channel, ChannelKind, ListItem, Member, Presence, ThreadMeta},
    system_message::snowflake_at,
    thread_state::now_ms,
};

const PARENT: &str = "general";
const MINUTE: i64 = 60_000;

// A thread last written in `minutes` ago.
fn thread(name: &str, minutes: i64, parent: &str, meta: ThreadMeta) -> Channel {
    let id = snowflake_at(now_ms() - minutes * MINUTE).to_string();
    let mut made = channel(&id, name, ChannelKind::Thread, Some(parent));
    (made.raw_type, made.last_message_id) = (11, Some(id));
    made.thread = Some(ThreadMeta { archive_after: 4320, message_count: 6, ..meta });
    made
}

fn fill(waffle: &mut Waffle) {
    let joined = |ago: i64| ThreadMeta { joined: true, joined_at: Some(now_ms() - ago * MINUTE), ..Default::default() };
    let started = |by: &str| ThreadMeta { owner_id: Some(by.into()), member_ids: vec![by.into(), "33554432".into()], ..Default::default() };
    let Some(guild) = waffle.guilds.iter_mut().find(|g| g.id == "1") else { return };
    let mut private = thread("release checklist", 300, PARENT, joined(90));
    private.raw_type = 12;
    let muted = thread("a muted one with quite a long name that has to be cut", 200, PARENT, ThreadMeta { muted: true, ..joined(60) });
    let pinged = thread("dinner plans", 4, PARENT, joined(30));
    waffle.read_states.insert(pinged.id.clone(), crate::discord::ReadState { last_read: 1, mentions: 2 });
    guild.threads.extend([private, muted, pinged]);
    for (i, name) in ["which font", "gpui 0.3 notes", "pictures of cats", "weekend ride"].into_iter().enumerate() {
        guild.threads.push(thread(name, 10 + 70 * i as i64, PARENT, started(if i % 2 == 0 { "8388608" } else { "33554432" })));
    }
    if let Some(forum) = guild.channels.iter().find(|c| c.kind == ChannelKind::Forum).map(|c| c.id.clone()) {
        waffle.read_states.insert(forum.clone(), crate::discord::ReadState { last_read: snowflake_at(now_ms() - 600 * MINUTE), mentions: 0 });
        guild.threads.extend([thread("How do I theme it?", 15, &forum, started("8388608")), thread("Crash on launch", 45, &forum, started("33554432"))]);
    }
}

// #general closed to everyone but the server's owner, so most of a thread's people can't see it.
fn shut(waffle: &mut Waffle) {
    let Some(general) = waffle.guilds.iter_mut().find(|g| g.id == "1").and_then(|g| g.channels.iter_mut().find(|c| c.id == PARENT)) else { return };
    general.overwrites = vec![crate::discord::Overwrite { id: "1".into(), deny: crate::discord::VIEW_CHANNEL, ..Default::default() }];
}

pub(super) fn thread_scenes(waffle: &mut Waffle, scene: &str, window: &mut Window, cx: &mut Context<Waffle>) {
    let newest = |waffle: &Waffle| waffle.guild().and_then(|g| g.threads.iter().find(|t| t.name == "dinner plans")).cloned();
    match scene {
        // Under #general: one that mentions you, a muted one and a private one, last joined first; the forum counts new posts.
        "threads-sidebar" => fill(waffle),
        // The channel's own list, newest message first, with faces.
        "threads-browser-full" => {
            fill(waffle);
            waffle.open_threads_panel(cx);
        }
        "threads-server" => {
            fill(waffle);
            waffle.open_server_threads("1".into(), window, cx);
        }
        // A thread made from a message, which names it, and the same pane with everything missing.
        "thread-create-message" => {
            let message = waffle.channel.as_ref().and_then(|c| waffle.feeds.get(&c.id)).and_then(|f| f.messages.iter().rev().find(|m| !m.content.is_empty())).cloned();
            if let Some(message) = message {
                waffle.create_thread(message, window, cx);
            }
        }
        "thread-menu" | "thread-pane-menu" | "thread-notify-menu" => {
            fill(waffle);
            let Some(thread) = newest(waffle) else { return };
            waffle.open_thread_panel(thread.clone(), window, cx);
            match scene {
                "thread-menu" => waffle.open_thread_menu(thread, "1".into(), demo_at(200., 170.), cx),
                "thread-pane-menu" => waffle.open_thread_pane_menu(thread, "1".into(), demo_at(900., 60.), cx),
                _ => waffle.open_thread_notify_menu(thread.id, demo_at(900., 60.), cx),
            }
        }
        // A thread in full view lists its own people, or says there are none.
        "thread-members" | "thread-members-empty" | "thread-members-private" => {
            fill(waffle);
            let Some(mut thread) = newest(waffle) else { return };
            if scene.ends_with("private") {
                thread.raw_type = crate::thread_state::PRIVATE_THREAD;
                shut(waffle);
            }
            let people = [("8388608", "Wren"), ("33554432", "Mira")].map(|(id, name)| ListItem::Member(Member { user: user(id, name), roles: Vec::new(), presence: Presence::default(), boosting_since: None }));
            let list = if scene.ends_with("empty") { Vec::new() } else { std::iter::once(ListItem::Group { id: "online".into(), count: 2 }).chain(people).collect() };
            waffle.members.update(cx, |m, _| _ = m.lists.insert(thread.id.clone(), list));
            waffle.open_channel(thread, window, cx);
            waffle.right_panel = crate::RightPanel::Members;
            waffle.panel_open = true;
        }
        "channel-list-menu" => waffle.open_list_menu("1".into(), demo_at(120., 560.), cx),
        _ => {}
    }
}
