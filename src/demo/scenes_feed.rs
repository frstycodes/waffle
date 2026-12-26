// Around the feed: leaving for another site, older messages, a channel's first lines, linked roles and coloured code.
use gpui_kit::{Context, Window};
use serde_json::json;

use super::{channel, demo_at, user};
use crate::{
    Feed, Waffle,
    discord::{ChannelKind, Message, Overwrite, User, VIEW_CHANNEL},
    system_message::snowflake_at,
};

const NITA: &str = "33554432";
const THREAD: &str = "75497472";
const HELD: &str = "r2";

fn post(id: u64, author: User, minutes: i64, content: &str) -> Message {
    let at = chrono::Utc::now() - chrono::Duration::minutes(minutes);
    Message { id: id.to_string(), channel_id: "general".into(), guild_id: Some("1".into()), author, timestamp: at.to_rfc3339(), content: content.into(), ..Default::default() }
}

// Coloured code, replies to a join, a lost and a deleted message, and a thread nobody has written in lately.
fn lines() -> Vec<Message> {
    let nita = user(NITA, "Nita Oakes");
    let mut greeted = post(702, nita.clone(), 40, "Welcome aboard!");
    greeted.kind = 19;
    let joined = Message { kind: 7, ..post(1, user("8388608", "Wren"), 50, "") };
    (greeted.reply_to, greeted.reply) = (Some(joined.id.clone()), Some(Box::new(joined)));
    let lost = Message { kind: 19, reply_to: Some("2".into()), ..post(703, nita.clone(), 30, "This one answers a message that didn't load.") };
    let deleted = Message { kind: 19, reply_to: Some("3".into()), reply_deleted: true, ..post(704, nita.clone(), 25, "And this one a message that is gone.") };
    let mut thread = channel(THREAD, "Lantern plans", ChannelKind::Thread, Some("general"));
    thread.thread = Some(crate::discord::ThreadMeta { message_count: 12, ..Default::default() });
    let mut started = post(705, nita.clone(), 20, "Where do the lanterns go?");
    started.thread = Some(thread);
    let inks: String = (30..38).map(|c| format!("\u{1b}[{c}m{c} ink \u{1b}[1mbold\u{1b}[0m \u{1b}[{}mbright\u{1b}[0m \u{1b}[{}mground\u{1b}[0m\n", c + 60, c + 10)).collect();
    vec![
        greeted,
        lost,
        deleted,
        started,
        post(706, nita.clone(), 10, &format!("The build, in colour:\n```ansi\n{inks}\u{1b}[4munderlined\u{1b}[0m and plain\n```\nand after it")),
        post(707, nita, 5, "Call <+442079460958> or join steam://connect/198.51.100.7:27015"),
    ]
}

fn show(waffle: &mut Waffle, messages: Vec<Message>) {
    waffle.list.reset(messages.len());
    waffle.feeds.insert("general".into(), Feed { messages: std::sync::Arc::new(messages), loaded: true, ..Default::default() });
}

// #general with nothing said in it, as `change` leaves it.
fn start(waffle: &mut Waffle, change: impl FnOnce(&mut crate::discord::Channel)) {
    if let Some(open) = waffle.channel.as_mut() {
        change(open);
        let open = open.clone();
        if let Some(kept) = waffle.guilds.iter_mut().find(|g| g.id == "1").and_then(|g| g.channels.iter_mut().find(|c| c.id == open.id)) {
            *kept = open;
        }
    }
    show(waffle, Vec::new());
}

pub(super) fn feed_scenes(waffle: &mut Waffle, scene: &str, window: &mut Window, cx: &mut Context<Waffle>) {
    match scene {
        "feed-lines" => {
            show(waffle, lines());
            waffle.thread_lines.set_quiet(THREAD);
        }
        "leaving-site" => waffle.leave_for("https://harbour-lights.example/plans/spring/lanterns?from=pier&to=the-far-end-of-the-breakwater&with=a-very-long-address".into(), cx),
        "leaving-abusive" => waffle.warn_abusive(cx),
        "trusted-links" => {
            waffle.prefs.trusted_link_domains = vec!["harbour-lights.example".into(), "a-much-longer-site-name-that-has-to-fit.example".into()];
            waffle.open_settings(crate::settings::Page::ContentSocial, window, cx);
        }
        "older-messages" => {
            if let Some(feed) = waffle.feeds.get_mut("general") {
                feed.has_newer = true;
            }
            waffle.list.scroll_to(gpui_kit::ListOffset::default());
        }
        "thread-discard" => {
            if let Some(channel) = waffle.channel.clone() {
                waffle.open_create_thread(channel, window, cx);
                waffle.confirm_discard(|_, _, _| {}, cx);
            }
        }
        "channel-start" => start(waffle, |c| c.topic = Some("Where the **lanterns** go, and who hangs them. See https://harbour-lights.example".into())),
        "channel-start-private" => start(waffle, |c| c.private = true),
        "server-start" => {
            let made = crate::thread_state::now_ms();
            let (server, first) = (snowflake_at(made).to_string(), snowflake_at(made + 1).to_string());
            if let Some(guild) = waffle.guilds.iter_mut().find(|g| g.id == "1") {
                guild.icon = None;
                guild.channels.retain(|c| c.id == "general");
                guild.channels.iter_mut().for_each(|c| c.id = first.clone());
                guild.id = server.clone();
            }
            waffle.guild_id = Some(server);
            if let Some(open) = waffle.channel.as_mut() {
                open.id = first.clone();
            }
            waffle.list.reset(0);
            waffle.feeds.insert(first, Feed { loaded: true, ..Default::default() });
        }
        "linked-role-chip" | "linked-role-card" => linked(waffle, scene.ends_with("card"), cx),
        _ => return,
    }
    waffle.redraw_main(cx);
}

fn linked(waffle: &mut Waffle, open: bool, cx: &mut Context<Waffle>) {
    let nita = user(NITA, "Nita Oakes");
    let mut message = post(701, nita.clone(), 5, "My role comes from the accounts I linked.");
    message.roles = Some(vec![HELD.into()]);
    show(waffle, vec![message]);
    let Some(guild) = waffle.guilds.iter_mut().find(|g| g.id == "1") else { return };
    let over = Overwrite { id: HELD.into(), allow: VIEW_CHANNEL, ..Default::default() };
    guild.channels.iter_mut().filter(|c| c.id == "general").for_each(|c| c.overwrites.push(over.clone()));
    let Some(role) = guild.roles.iter_mut().find(|r| r.id == HELD) else { return };
    role.linked = true;
    let role = role.clone();
    if let Some(channel) = waffle.channel.as_mut() {
        channel.overwrites.push(over);
    }
    if open {
        let ask = |kind: &str, field: serde_json::Value| json!({ "connection_type": kind, "connection_metadata_field": field, "operator": if field.is_null() { serde_json::Value::Null } else { json!(4) }, "value": "99", "result": true });
        let asked = json!([[ask("steam", serde_json::Value::Null), ask("steam", json!("game_count")), ask("reddit", json!("total_karma"))]]);
        waffle.demo_linked_role(role, nita, demo_at(560., 200.), &asked, cx);
    }
}
