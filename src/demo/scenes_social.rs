// People you know and what you do about them: the note and nickname fields, block and ignore, moderation with a
// reason, the Friends page's lists, and the profiles that hold something back.
use super::*;
use crate::{
    discord::{Profile, Relation, Relationship, User},
    home::FriendsTab,
};
use gpui_kit::{Context, Window};

pub(super) const SOCIAL_SCENES: &[&str] = &[
    "people-nickname",
    "people-block",
    "people-ignore",
    "people-remove",
    "people-call",
    "people-timeout",
    "people-timeout-lift",
    "people-kick",
    "people-friends",
    "people-friends-search",
    "people-pending",
    "people-other-requests",
    "people-not-spam",
    "people-profile-gate",
    "people-profile-blocked",
    "people-profile-private",
    "people-profile-failed",
    "people-profile-loading",
];

const LONG: &str = "Featherstonehaugh Bartholomew the Third of Many Names";

pub(super) fn demo_social(waffle: &mut Waffle, scene: &str, window: &mut Window, cx: &mut Context<Waffle>) {
    let wren = user("8388608", "Wren");
    match scene {
        "people-timeout" => return waffle.ask_timeout("1".into(), wren.id, wren.name, window, cx),
        "people-timeout-lift" => {
            let until = chrono::Utc::now() + chrono::Duration::minutes(47);
            return waffle.ask_lift_timeout("1".into(), wren.id, wren.name, until, window, cx);
        }
        "people-kick" => return waffle.ask_kick("1".into(), wren.id, wren.name, window, cx),
        "people-not-spam" => {
            demo_requests(waffle, "requests-spam", window, cx);
            return waffle.mark_not_spam("request-41943040", cx);
        }
        _ if scene.starts_with("people-profile") => return held_back(waffle, scene, wren, cx),
        _ => {}
    }
    waffle.restore = None;
    waffle.guild_id = None;
    waffle.open_home(cx);
    waffle.relationships.retain(|r| r.user.id != wren.id);
    waffle.relationships.push(Relationship { user: wren.clone(), kind: Relation::Friend, nickname: Some("Birdie".into()), since: Some("2023-04-02T10:00:00+00:00".into()), ..Default::default() });
    match scene {
        "people-nickname" => waffle.edit_friend_nickname(&wren, window, cx),
        "people-block" => waffle.ask_block(wren, cx),
        "people-ignore" => waffle.ask_ignore(wren, cx),
        "people-remove" => waffle.ask_remove_friend(&wren, cx),
        "people-call" => waffle.ask_start_call(wren.id, false, window, cx),
        _ => friends_page(waffle, scene, window, cx),
    }
}

fn friends_page(waffle: &mut Waffle, scene: &str, window: &mut Window, cx: &mut Context<Waffle>) {
    let person = |n: usize, name: &str| User { username: format!("person.{n}"), ..user(&format!("{}", 50_331_648 + n), name) };
    let mut add = |n: usize, name: &str, kind, strange: bool| {
        waffle.relationships.push(Relationship { user: person(n, name), kind, stranger: strange, ..Default::default() });
    };
    for n in 0..60 {
        add(n, &format!("friend {n}"), Relation::Friend, false);
    }
    add(60, LONG, Relation::Friend, false);
    for (n, name) in ["lunar.moth", "Gabe", LONG, "Ines", "Otto", "Mira"].into_iter().enumerate() {
        add(100 + n, name, Relation::Incoming, false);
    }
    add(110, "Theo", Relation::Outgoing, false);
    add(120, "somebody new", Relation::Incoming, true);
    waffle.friends_tab = if matches!(scene, "people-pending" | "people-other-requests") { FriendsTab::Pending } else { FriendsTab::All };
    if scene == "people-friends-search" {
        waffle.friends.search.update(cx, |state, cx| state.set_value("feather", window, cx));
    }
    if scene == "people-other-requests" {
        waffle.open_other_requests(cx);
    }
}

// The question before a blocked person's profile, what it says once open, a profile kept to friends, and one
// that never came.
fn held_back(waffle: &mut Waffle, scene: &str, wren: User, cx: &mut Context<Waffle>) {
    if matches!(scene, "people-profile-gate" | "people-profile-blocked") {
        waffle.relationships.retain(|r| r.user.id != wren.id);
        waffle.relationships.push(Relationship { user: wren.clone(), kind: Relation::Blocked, ..Default::default() });
    }
    waffle.open_profile(wren, demo_at(520., 160.), cx);
    let Some(card) = waffle.profile_card.as_mut() else { return };
    match scene {
        "people-profile-failed" => card.failed = Some(crate::profile::LoadFailure::Retry),
        "people-profile-loading" => {}
        _ => card.profile = Some(Profile { username: "wren.lark".into(), private: scene == "people-profile-private", ..Default::default() }),
    }
    if scene == "people-profile-blocked" {
        card.gated = false;
    }
}
