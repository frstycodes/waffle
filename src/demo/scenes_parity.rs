// The Board and game pages, linked accounts, editing your profile where it's shown, friend suggestions, request
// previews, a group's links and picture, and the Inbox's reminders.
use super::*;
use crate::{
    discord::{BoardGame, BoardKind, GameInfo, LinkedApp, LinkedFact, Widget},
    profile::FullTab,
};

pub(super) const PARITY_SCENES: &[&str] = &[
    "profile-board",
    "profile-board-own",
    "profile-connections",
    "profile-edit",
    "profile-select-image",
    "profile-select-gif",
    "profile-edit-server",
    "profile-clear-history",
    "profile-gated",
    "profile-streamer",
    "profile-webhook",
    "game-invites",
    "game-profile",
    "people-suggestions",
    "requests-preview",
    "group-invites",
    "group-edit-crop",
    "inbox-reminders",
    "people-game-friends",
    "people-ignored-link",
];

const LONG: &str = "Featherstonehaugh Bartholomew the Third of Many Names";

fn game(id: &str, name: &str, art: &str) -> GameInfo {
    GameInfo { id: id.into(), name: name.into(), icon: Some(format!("brand/icons/{art}.png")), released: Some("2024-05-06".into()), genres: vec!["Action RPG", "Roguelike"], ..Default::default() }
}

fn shelf() -> Vec<GameInfo> {
    vec![game("g1", "Hades II", "peek"), game("g2", "Factorio", "blueprint"), game("g3", "The Incredibly Long-Winded Adventures of a Very Small Fox", "riso"), game("g4", "Celeste", "paper"), game("g5", "Outer Wilds", "sticker")]
}

fn board() -> Vec<Widget> {
    let on = |id: &str, comment: Option<&str>, tags: &[&str]| BoardGame { id: id.into(), comment: comment.map(str::to_owned), tags: tags.iter().map(|t| (*t).to_owned()).collect() };
    vec![
        Widget::games(BoardKind::Favorite, vec![on("g1", Some("Two hundred runs in and Hecate still gets me every single time, which is exactly why I keep going back."), &[])]),
        Widget::games(BoardKind::Rotation, vec![on("g2", Some("the factory must grow"), &["obsessed", "love_it", "looking_for_group", "open_to_teach"]), on("g3", None, &["casual"])]),
        Widget::games(BoardKind::Wanted, vec![on("g4", None, &[]), on("g5", None, &[])]),
    ]
}

pub(super) fn demo_parity(waffle: &mut Waffle, scene: &str, window: &mut Window, cx: &mut Context<Waffle>) {
    match scene {
        "profile-board" => {
            demo_profile(waffle, cx);
            waffle.learn_games(shelf());
            if let Some(card) = waffle.profile_card.as_mut() {
                card.full = Some(FullTab::Board);
                if let Some(profile) = card.profile.as_mut() {
                    profile.widgets = board();
                }
            }
        }
        "profile-board-own" => {
            waffle.open_full_profile(me_user(), FullTab::Board, cx);
            if let Some(card) = waffle.profile_card.as_mut() {
                card.profile = Some(crate::discord::Profile { username: "kiwi".into(), banner: Some("demo/banner.gif".into()), ..Default::default() });
            }
            waffle.demo_board(shelf(), &board(), cx);
        }
        "profile-connections" => {
            demo_profile(waffle, cx);
            let Some(card) = waffle.profile_card.as_mut() else { return };
            card.full = Some(FullTab::Activity);
            card.names = vec![crate::discord::AppIdentity { app_id: "900002".into(), username: "WrenLark#EUW".into(), app_name: "Rift of Legends".into(), icon: Some("brand/icons/riso.png".into()) }];
            if let Some(profile) = card.profile.as_mut() {
                let about = [("followers_count", "1284"), ("created_at", "2016-03-02")].map(|(k, v)| (k.to_owned(), v.to_owned()));
                profile.connections.push(Connection { kind: "reddit".into(), id: "66".into(), name: "wren_lark".into(), verified: true, twitter_verified: false, about: about.to_vec() });
                profile.linked_apps = vec![LinkedApp { app_id: "900003".into(), app_name: "Waffle Quest".into(), icon: None, platform: Some("Waffle Quest".into()), username: Some(LONG.into()), facts: vec![LinkedFact::Is("Founder".into()), LinkedFact::Count("Waffles eaten".into(), 48_210), LinkedFact::Since("Member since".into(), "2021-08-14T00:00:00+00:00".into())] }];
            }
        }
        "profile-edit" => {
            waffle.open_full_profile(me_user(), FullTab::Board, cx);
            waffle.demo_in_place(window, cx);
        }
        "profile-select-image" => {
            waffle.open_full_profile(me_user(), FullTab::Board, cx);
            waffle.demo_in_place(window, cx);
            waffle.demo_select_image(false, window, cx);
        }
        "profile-select-gif" => {
            waffle.open_full_profile(me_user(), FullTab::Board, cx);
            waffle.demo_in_place(window, cx);
            waffle.demo_select_image(true, window, cx);
        }
        "profile-clear-history" => {
            demo_profile(waffle, cx);
            waffle.demo_clear_history(cx);
        }
        "profile-gated" => {
            waffle.ignored.insert("4194304".into());
            waffle.open_full_profile(user("4194304", LONG), FullTab::Activity, cx);
        }
        "profile-streamer" => {
            demo_profile(waffle, cx);
            let Some(card) = waffle.profile_card.as_mut() else { return };
            card.full = Some(FullTab::Activity);
            (waffle.prefs.streamer_mode.enabled, waffle.prefs.streamer_mode.personal) = (true, true);
            crate::streamer_mode::set(&waffle.prefs.streamer_mode);
        }
        "profile-webhook" => {
            let hook = crate::discord::User { webhook: true, bot: true, ..user("8800", "Deploy Bot") };
            waffle.open_full_profile(hook, FullTab::Activity, cx);
        }
        "game-invites" => {
            let invite = |id: &str, author: crate::discord::User, kind: crate::discord::InviteKind, name: &str| crate::discord::Message {
                id: id.into(),
                channel_id: "general".into(),
                author,
                timestamp: "2026-11-22T21:41:00Z".into(),
                game_invite: Some(crate::discord::GameInvite { kind, app_id: Some("g1".into()), app_name: Some(name.into()), app_icon: Some("brand/icons/peek.png".into()) }),
                ..Default::default()
            };
            use crate::discord::InviteKind;
            let messages = vec![
                invite("901", user("8388608", LONG), InviteKind::Join, "The Incredibly Long-Winded Adventures of a Very Small Fox"),
                invite("902", me_user(), InviteKind::Join, "Hades II"),
                invite("903", user("12582912", "moss lantern"), InviteKind::Request, "Factorio"),
                invite("904", user("12582912", "moss lantern"), InviteKind::Listen, "Spotify"),
            ];
            if let Some(feed) = waffle.feeds.get_mut("general") {
                feed.messages = std::sync::Arc::new(messages);
                waffle.list.reset(feed.messages.len());
            }
        }
        "profile-edit-server" => {
            waffle.open_full_profile(me_user(), FullTab::Activity, cx);
            waffle.demo_in_place_server(window, cx);
        }
        "game-profile" => {
            demo_profile(waffle, cx);
            waffle.close_profile_card();
            let page = GameInfo {
                about: "Battle beyond the Underworld using dark sorcery to take on the Titan of Time in this bewitching sequel to the award-winning rogue-like dungeon crawler.".into(),
                name: "PUBG: BATTLEGROUNDS".into(),
                developers: vec!["Supergiant Games".into()],
                publishers: vec!["Supergiant Games".into(), LONG.into()],
                platforms: vec!["Desktop", "Xbox", "PlayStation"],
                links: vec![("Official Website", "https://example.com".into()), ("Steam", "https://example.com/steam".into())],
                ..game("g0", "", "peek")
            };
            waffle.demo_game_page(page, shelf(), cx);
        }
        "people-suggestions" => {
            waffle.restore = None;
            waffle.guild_id = None;
            waffle.open_home(cx);
            waffle.demo_suggestions(&[(user("29360128", "lunar.moth"), Some("Luna from the pottery class"), 3), (user("33554432", LONG), None, 1), (user("37748736", "Otto"), None, 0)]);
            waffle.friends_tab = crate::home::FriendsTab::Suggestions;
        }
        "requests-preview" => {
            demo_requests(waffle, "requests", window, cx);
            waffle.demo_request_previews("hey! saw your post in #art, do you take commissions? I have a very small fox that needs a very large portrait");
        }
        "group-invites" => {
            demo_group(waffle, "group-dm", window, cx);
            waffle.demo_group_invites("road-trip".into(), cx);
        }
        "group-edit-crop" => {
            demo_group(waffle, "group-edit", window, cx);
            waffle.crop_picture("assets/demo/banner.png".into(), crate::ui::CropMask::Circle, (1024, 1024), |_, _, _| {}, cx);
        }
        "inbox-reminders" => {
            waffle.reminders.demo(self::messages().into_iter().rev().take(3).collect());
            waffle.inbox_tab = crate::inbox::InboxTab::Reminders;
            waffle.inbox_open = true;
        }
        "people-game-friends" => {
            use crate::{discord::Relation, user_menu::game_friends::GameFriend};
            let friend = |app: &str, kind| GameFriend { user_id: "29360128".into(), app_id: app.into(), kind };
            waffle.demo_game_friends(vec![friend("1", Relation::Incoming), friend("2", Relation::Friend), friend("3", Relation::Friend)], &[("1", "Rift of Legends"), ("2", "Waffle Quest"), ("3", LONG)]);
            waffle.open_user_menu(user("29360128", "lunar.moth"), Some("1".into()), crate::user_menu::Surface::ServerChat, demo_at(300., 60.), cx);
        }
        "people-ignored-link" => {
            waffle.restore = None;
            waffle.guild_id = None;
            waffle.open_home(cx);
            waffle.ignored.insert("29360128".into());
            waffle.friends_tab = crate::home::FriendsTab::Blocked;
        }
        _ => {}
    }
}
