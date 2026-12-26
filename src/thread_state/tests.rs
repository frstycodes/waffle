use super::*;
use crate::discord::{ChannelSettings, parse_thread};

const HOUR: i64 = 3_600_000;

fn thread(meta: Value) -> Channel {
    parse_thread(&json!({ "id": snowflake_at(1_700_000_000_000).to_string(), "type": 11, "name": "t", "thread_metadata": meta, "member": {} }), "g").expect("a thread")
}

fn message(content: &str) -> Message {
    Message { content: content.into(), ..Default::default() }
}

fn error(status: u16, code: Option<u64>) -> ApiError {
    ApiError { status, code, text: String::new() }
}

#[test]
fn a_thread_leaves_the_list_once_it_has_been_quiet_long_enough() {
    let born = 1_700_000_000_000;
    let t = thread(json!({ "auto_archive_duration": 60 }));
    assert_eq!(relevant_until(&t, None), born + HOUR);
    assert_eq!(relevant_until(&t, Some(snowflake_at(born + HOUR))), born + 2 * HOUR, "a message we heard live counts");
    let reopened = thread(json!({ "auto_archive_duration": 60, "archive_timestamp": "2023-11-15T00:00:00+00:00" }));
    assert_eq!(relevant_until(&reopened, None), 1_700_006_400_000 + HOUR);
    assert_eq!(relevant_until(&thread(json!({})), None), i64::MAX, "no limit known, so it stays");

    let meta = ThreadMeta { joined: true, ..Default::default() };
    assert!(listed(&meta, 10, 9, false, 0));
    assert!(!listed(&meta, 10, 10, false, 0), "quiet");
    assert!(listed(&meta, 10, 10, true, 0), "unread keeps it");
    assert!(!listed(&ThreadMeta { muted: true, ..meta.clone() }, 10, 10, true, 0), "unless it's muted");
    assert!(listed(&ThreadMeta { muted: true, ..meta.clone() }, 10, 10, true, 1), "a mention always does");
    assert!(!listed(&ThreadMeta { joined: false, ..meta.clone() }, 10, 9, true, 1));
    assert!(!listed(&ThreadMeta { archived: true, ..meta }, 10, 9, true, 1));
}

#[test]
fn a_name_comes_from_the_message() {
    assert_eq!(name_from_message(&message("## **Movie** night, `bring` snacks\nsecond line")), "Movie night, bring snacks");
    assert_eq!(name_from_message(&message("- see [the plan](https://example.com/a) :) <:waffle:42>")), "see the plan :) :waffle:");
    assert_eq!(name_from_message(&message("snake_case stays, _this_ goes")), "snake_case stays, this goes");
    let long = name_from_message(&message("one two three four five six seven eight nine ten eleven"));
    assert_eq!(long, "one two three four five six seven eight");
    assert_eq!(name_from_message(&message("   \n ")), "New Thread");
    let titled = Message { embeds: vec![crate::discord::Embed { title: Some("A headline that goes on for rather longer than forty".into()), ..Default::default() }], ..message("https://x") };
    assert_eq!(name_from_message(&titled), "A headline that goes on for rather longe");
}

#[test]
fn a_new_thread_takes_its_channel_s_kind_and_length() {
    let channel = |kind: u8, archive: u32| parse_thread(&json!({ "id": "1", "type": kind, "default_auto_archive_duration": archive }), "g").expect("a channel");
    assert_eq!(new_thread_body("a", &channel(0, 60), false, false), json!({ "name": "a", "type": 11, "auto_archive_duration": 60 }));
    assert_eq!(new_thread_body("a", &channel(0, 0), true, false), json!({ "name": "a", "type": 12, "auto_archive_duration": 4320 }));
    assert_eq!(new_thread_body("a", &channel(5, 1440), false, false)["type"], 10);
    assert_eq!(new_thread_body("a", &channel(0, 1440), false, true), json!({ "name": "a", "auto_archive_duration": 1440 }));
}

#[test]
fn announcement_channels_hold_no_private_threads() {
    let channel = |kind: u8| parse_thread(&json!({ "id": "1", "type": kind }), "g").expect("a channel");
    let all = perm::CREATE_PUBLIC_THREADS | perm::CREATE_PRIVATE_THREADS | perm::READ_MESSAGE_HISTORY;
    assert_eq!(thread_kinds(&channel(0), all), (true, true));
    assert_eq!(thread_kinds(&channel(5), all), (true, false));
    assert_eq!(thread_kinds(&channel(0), all & !perm::READ_MESSAGE_HISTORY), (false, true));
    assert_eq!(thread_kinds(&channel(2), all), (false, false));
}

#[test]
fn a_closed_thread_opens_before_it_changes() {
    let closed = ThreadMeta { archived: true, ..Default::default() };
    assert_eq!(steps(&closed, json!({ "locked": true })), [json!({ "archived": false }), json!({ "locked": true, "archived": true })]);
    assert_eq!(steps(&closed, json!({ "name": "b" })), [json!({ "archived": false }), json!({ "name": "b" })]);
    assert_eq!(steps(&closed, json!({ "archived": false })), [json!({ "archived": false })]);
    assert_eq!(steps(&ThreadMeta::default(), json!({ "locked": true })), [json!({ "locked": true })]);
}

#[test]
fn refusals_read_as_discord_words_them() {
    assert_eq!(refusal(Asked::Reopen, false, &error(400, Some(160006))).0, "Cannot reopen thread");
    assert_eq!(refusal(Asked::Reopen, true, &error(400, Some(160006))), ("Cannot reopen post", "This server has reached the maximum number of active posts. Free up space by archiving a post."));
    assert_eq!(refusal(Asked::Reopen, false, &error(403, Some(50013))).1, "This thread is archived.");
    assert_eq!(refusal(Asked::Reopen, false, &error(429, None)).1, "You are being rate limited.");
    assert_eq!(refusal(Asked::Join, false, &error(400, Some(30033))).0, "Cannot join thread");
    assert_eq!(refusal(Asked::Change, false, &error(429, None)).1, "Too fast! Wait a bit and try again.");
    assert_eq!(refusal(Asked::Change, false, &error(500, None)).0, "Error");
}

#[test]
fn a_locked_thread_says_so_and_offers_moderators_the_way_back() {
    let locked = ThreadMeta { locked: true, ..Default::default() };
    assert_eq!(notice(&ThreadMeta { archived: true, ..Default::default() }, false, true), None);
    assert_eq!(notice(&locked, false, true).and_then(|n| n.action), Some(NoticeAction::Unlock));
    let closed = notice(&ThreadMeta { archived: true, ..locked }, true, false).expect("a notice");
    assert_eq!((closed.text, closed.action), ("This post has been closed and locked. Only moderators can reopen it.", None));
}

#[test]
fn unread_marks_follow_the_nearest_choice() {
    let forum = parse_thread(&json!({ "id": "f", "type": 15, "parent_id": "cat" }), "g").expect("a forum");
    let settings = |guild: u64, level: u8, channel: u64, category: u64| {
        let flags = |flags: u64| ChannelSettings { flags, notifications: 3, ..Default::default() };
        GuildSettings { flags: guild, notifications: level, channels: [("f".to_owned(), flags(channel)), ("cat".to_owned(), flags(category))].into(), ..Default::default() }
    };
    assert!(marks_all_unreads(&settings(0, 0, 0, 0), &forum));
    assert!(!marks_all_unreads(&settings(0, 1, 0, 0), &forum), "only mentions notify, so only mentions mark");
    assert!(marks_all_unreads(&settings(unread_flag::SERVER_ALL, 1, 0, 0), &forum));
    assert!(!marks_all_unreads(&settings(unread_flag::SERVER_ALL, 0, 0, unread_flag::CHANNEL_MENTIONS), &forum));
    assert!(marks_all_unreads(&settings(0, 1, unread_flag::CHANNEL_ALL, unread_flag::CHANNEL_MENTIONS), &forum));
}
