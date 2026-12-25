// What a message's own text can hold: mentions, times, spoilers and emoji, and the marks around an author's name.
use super::*;

pub(super) const TEXT_SCENES: [&str; 6] = ["message-kinds", "message-text", "message-text-emoji", "message-text-spoilers", "message-replying", "channel-topic"];

const NITA: &str = "33554432";
const HELPER: &str = "37748736";

fn post(id: u64, author: User, minutes: i64, content: &str) -> Message {
    let at = chrono::Utc::now() - chrono::Duration::minutes(minutes);
    Message { id: id.to_string(), channel_id: "general".into(), guild_id: Some("1".into()), author, timestamp: at.to_rfc3339(), content: content.into(), ..Default::default() }
}

pub(super) fn text_messages() -> Vec<Message> {
    let now = chrono::Utc::now().timestamp();
    let (wren, nita) = (user("8388608", "Wren"), user(NITA, "Nita Oakes"));
    let helper = User { bot: true, verified_bot: true, ..user(HELPER, "Tidekeeper") };
    let news = User { bot: true, official: true, ..user("41943040", "Service notices") };
    let mentions = format!(
        "Morning <@4194304>, <@&r2> meet in <#lounge> (notes in <#media>, not <#99999>). Run </raid status:77> or see <id:customize> and <id:browse>.\nDoors open <t:{}:R>, that's <t:{}:F>; the old times were <t:{}:t> and <t:{}:D>.",
        now + 5400,
        now + 5400,
        now - 86_400,
        now - 86_400
    );
    let mut edited = post(503, nita.clone(), 40, "Fixed the address, **sorry** about that.");
    (edited.edited, edited.edited_at) = (true, Some((chrono::Utc::now() - chrono::Duration::minutes(12)).to_rfc3339()));
    let mut answer = post(505, wren.clone(), 20, "Yes, I'll bring the lanterns.");
    let asked = post(504, nita.clone(), 30, "Can someone bring the lanterns?");
    answer.reply_to = Some(asked.id.clone());
    answer.reply = Some(Box::new(asked.clone()));
    vec![
        post(501, news, 90, "Planned maintenance tonight. Nothing for you to do."),
        post(502, wren.clone(), 60, &mentions),
        edited,
        asked,
        answer,
        post(506, helper, 15, "The gate is ||closed|| and the key is ||under the *third* pot||. Each one opens on its own.\n- first\n  - nested ||here||"),
        post(507, wren, 10, "🧇 inline, then a line of them:"),
        post(508, nita, 5, "🧇 🍯 ☕"),
    ]
}

// What only some messages are: one sent as the server itself, a soundboard sound in the text, and a request to stream,
// as the one who asked and as the one asked.
pub(super) fn kinds_of_message() -> Vec<Message> {
    let wren = user("8388608", "Wren");
    let mut official = post(520, wren.clone(), 60, "The lantern walk moves to Saturday. **Bring a coat.**");
    official.flags = crate::discord::message_flag::IS_GUILD_OFFICIAL;
    let mut heard = post(521, wren.clone(), 30, "every time <sound:1:s1> and then <sound:0:404>");
    let emoji = Some(Emoji::unicode("🦆"));
    heard.sounds = vec![crate::discord::SoundboardSound { id: "s1".into(), name: "quack".into(), guild_id: "1".into(), volume: 0.6, emoji, available: true }];
    let game = crate::discord::GameInvite { kind: crate::discord::InviteKind::Stream, app_id: Some(GAME.into()), app_name: Some("Lantern Drift".into()), app_icon: None };
    let ask = |author: User, to: &str, minutes: i64| {
        let at = chrono::Utc::now() - chrono::Duration::minutes(minutes);
        let id = crate::system_message::snowflake_at(at.timestamp_millis());
        Message { game_invite: Some(game.clone()), ..post(id, author, minutes, &format!("<@{to}>")) }
    };
    vec![official, heard, ask(user("4194304", "kiwi"), "8388608", 3), ask(wren, "4194304", 1)]
}

const GAME: &str = "71303168";
const THREAD: &str = "75497472";

// A role's emoji beside the name, a message sent from a game, a link to a file, a thread with its last reply, and the
// longest names.
pub(super) fn marked_messages() -> Vec<Message> {
    let nita = user(NITA, "Nita Oakes");
    let long = user("46137344", "Bartholomew Featherstonehaugh-Cholmondeley the Extraordinarily Long-Winded of Upper Tidewater");
    let mut keeper = post(511, nita.clone(), 60, "The role's emoji sits beside the name.");
    keeper.roles = Some(vec!["r2".into()]);
    let mut played = post(512, user("8388608", "Wren"), 50, "Sent while waiting for the ferry.");
    (played.flags, played.application_id) = (1 << 16, Some(GAME.into()));
    let mut thread = super::fixtures::channel(THREAD, "Lantern plans", ChannelKind::Thread, Some("general"));
    thread.thread = Some(crate::discord::ThreadMeta { message_count: 128, ..Default::default() });
    let mut started = post(514, nita.clone(), 30, "Where do the lanterns go?");
    started.thread = Some(thread);
    let mut wide = post(515, long.clone(), 20, "A name as long as this gives way to the time beside it.");
    wide.reactions = ["🧇", "🍯", "☕"].iter().zip([1u32, 128, 12_840]).map(|(e, count)| crate::discord::Reaction { emoji: Emoji::unicode(e), count, me: count == 128, burst_count: 0 }).collect();
    let mut answer = post(516, nita.clone(), 10, "And as the one replied to.");
    (answer.reply_to, answer.reply) = (Some(wide.id.clone()), Some(Box::new(wide.clone())));
    vec![
        keeper,
        played,
        post(513, nita, 40, "The plan is in https://cdn.discordapp.com/attachments/1/2/lantern_plan.pdf and the map in https://cdn.discordapp.com/attachments/1/3/a_very_long_file_name_for_the_harbour_map_final_2.png 🧇"),
        started,
        wide,
        answer,
    ]
}

fn mark_scene(waffle: &mut Waffle, scene: &str, cx: &mut Context<Waffle>) {
    if let Some(role) = waffle.guilds.iter_mut().find(|g| g.id == "1").and_then(|g| g.roles.iter_mut().find(|r| r.id == "r2")) {
        role.unicode_emoji = Some("🏮".into());
    }
    waffle.activities.apps.insert(GAME.into(), crate::discord::ShelfApp::bare(GAME.into(), "Harbour Lights".into(), String::new(), None));
    let last = Message { channel_id: THREAD.into(), ..post(520, user("8388608", "Wren"), 4, "Along the pier, then two by the **gate** so nobody walks past it in the dark again") };
    waffle.thread_lines.set(THREAD, last);
    waffle.redraw_main(cx);
    if scene == "message-marks-emoji-menu"
        && let Some(message) = waffle.feed_message("general", "513")
    {
        let custom = Emoji { id: Some("79691776".into()), name: "lantern".into(), animated: false };
        waffle.point_at(crate::message_menu::Pointed::Emoji(custom), cx);
        waffle.open_message_menu(message, demo_at(520., 160.), cx);
    }
}

pub(super) fn text_scenes(waffle: &mut Waffle, scene: &str, window: &mut Window, cx: &mut Context<Waffle>) {
    match scene {
        // An emoji's card, as a click on it leaves it.
        "message-text-emoji" => waffle.open_emoji_popout(Emoji::unicode("🧇"), demo_at(520., 420.), cx),
        // A sticker's card, from a server anyone can join.
        "sticker-popout" => {
            super::scenes_media::demo_stickers(waffle);
            waffle.demo_sticker_popout(demo_at(520., 420.), cx);
        }
        // The first spoiler open, the others shut.
        "message-text-spoilers" => {
            waffle.revealed.borrow_mut().insert("md-506~0".into());
        }
        // The message being replied to stays marked while the bar is up.
        "message-replying" => {
            if let Some(message) = waffle.feed_message("general", "504") {
                waffle.start_reply(message, window, cx);
            }
        }
        "message-marks" | "message-marks-emoji-menu" => mark_scene(waffle, scene, cx),
        "dm-nickname" => nickname_scene(waffle, window, cx),
        "channel-topic" => {
            if let Some(channel) = waffle.channel.clone() {
                waffle.open_channel_topic(&channel, cx);
            }
        }
        _ => {}
    }
}

// Wren under your nickname for them, "Birdie": the header, their messages, a mention and the reply line.
fn nickname_scene(waffle: &mut Waffle, window: &mut Window, cx: &mut Context<Waffle>) {
    let wren = user("8388608", "Wren");
    let was = waffle.relationships.clone();
    waffle.relationships.retain(|r| r.user.id != wren.id);
    waffle.relationships.push(Relationship { user: wren.clone(), kind: Relation::Friend, nickname: Some("Birdie".into()), ..Default::default() });
    waffle.name_dms(&was);
    let asked = post(601, wren.clone(), 30, "Did the lanterns arrive?");
    let mut answer = post(602, me_user(), 20, "They did, <@8388608>.");
    (answer.reply_to, answer.reply) = (Some(asked.id.clone()), Some(Box::new(asked.clone())));
    let mut messages = vec![asked, answer, post(603, wren, 5, "Then I'll see you at six.")];
    for message in &mut messages {
        (message.channel_id, message.guild_id) = ("dm".into(), None);
    }
    waffle.feeds.insert("dm".into(), Feed { messages: std::sync::Arc::new(messages), loaded: true, ..Default::default() });
    waffle.guild_id = None;
    if let Some(dm) = waffle.dms.iter().find(|c| c.id == "dm").cloned() {
        waffle.open_channel(dm, window, cx);
    }
}

// A server none of whose channels you can open, a feed whose older page failed, and a channel whose history is closed to you.
pub(super) fn edge_scenes(waffle: &mut Waffle, scene: &str, window: &mut Window, cx: &mut Context<Waffle>) {
    match scene {
        "no-text-channels" => {
            waffle.channel = None;
            if let Some(guild) = waffle.guilds.iter_mut().find(|g| g.id == "1") {
                guild.channels.retain(|c| c.kind != ChannelKind::Text);
            }
        }
        // A thread beside its channel whose messages didn't load.
        "thread-failed" => {
            let thread = super::scenes_people::demo_thread();
            waffle.feeds.insert(thread.id.clone(), Feed { error: Some("Discord didn't answer in time. Check your connection and try again.".into()), ..Default::default() });
            waffle.open_thread_panel(thread, window, cx);
        }
        "history-failed" => {
            if let Some(feed) = waffle.feeds.get_mut("general") {
                (feed.has_more, feed.older_failed) = (true, true);
            }
            waffle.list.scroll_to(gpui_kit::ListOffset::default());
        }
        "history-locked" => {
            if let Some(guild) = waffle.guilds.iter_mut().find(|g| g.id == "1") {
                guild.owner_id = None;
                for role in &mut guild.roles {
                    role.permissions = crate::discord::VIEW_CHANNEL;
                }
            }
            if let Some(feed) = waffle.feeds.get_mut("general") {
                feed.messages = Default::default();
            }
            waffle.list.reset(0);
        }
        _ => return,
    }
    waffle.redraw_main(cx);
}
