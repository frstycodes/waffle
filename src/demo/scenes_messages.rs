// Links that hide or pose, what unlinked players wrote from a game, a newer page that failed, and the cards an emoji and
// a newcomer's leaf open.
use gpui_kit::{Context, Window};

use super::{channel, demo_at, user};
use crate::{
    Feed, Waffle,
    discord::{ChannelKind, Embed, Emoji, Media, MediaKind, Message, User, avatar_url},
};

const POST: &str = "67108864";
const SOCIAL_LAYER_APP: &str = "1384671873593512078";

fn post(id: u64, author: User, minutes: i64, content: &str) -> Message {
    let at = chrono::Utc::now() - chrono::Duration::minutes(minutes);
    Message { id: id.to_string(), channel_id: "general".into(), guild_id: Some("1".into()), author, timestamp: at.to_rfc3339(), content: content.into(), ..Default::default() }
}

fn links() -> Vec<Message> {
    let (wren, moss) = (user("8388608", "Wren"), user("12582912", "moss lantern"));
    let mut spoiled = post(801, wren.clone(), 40, "Don't open this before the finale: ||https://harbour-lights.example/finale|| and https://harbour-lights.example/cast");
    spoiled.embeds = vec![
        Embed { title: Some("Who lit the last lantern".into()), description: Some("The keeper did, and here is how the whole crew found out.".into()), url: Some("https://harbour-lights.example/finale".into()), provider: Some("Harbour Lights".into()), ..Default::default() },
        Embed { title: Some("The cast".into()), description: Some("Everyone in it, in order of appearance.".into()), url: Some("https://harbour-lights.example/cast".into()), ..Default::default() },
    ];
    let mut picture = post(802, moss.clone(), 35, "||https://harbour-lights.example/ending.png||");
    picture.media = vec![Media { url: avatar_url("33554432", None), width: 512., height: 512., kind: MediaKind::Image, spoiler: true, ..Default::default() }];
    let unlinked = |id: u64, name: &str| Message { application_id: Some(SOCIAL_LAYER_APP.into()), flags: 1 << 16, ..post(id, user(&id.to_string(), name), 10, "Sent a message to #general but has not yet linked their Discord account.") };
    vec![
        spoiled,
        picture,
        post(803, wren.clone(), 30, "A plain one: [the plan](https://harbour-lights.example/plan \"Every lantern, by pier\"). One that poses: [https://bank.example/login](https://harbour-lights.example/not-the-bank). One that goes nowhere: [run me](javascript:alert)"),
        post(804, moss, 25, "It's all in https://discord.com/channels/1/67108864/67108864 and <#67108864>, right-click either"),
        unlinked(805, "tin_kettle"),
        unlinked(806, "second_breakfast"),
        unlinked(807, "a_very_long_named_player_from_far_away"),
        post(808, wren, 5, "Who are they?"),
    ]
}

fn show(waffle: &mut Waffle, messages: Vec<Message>) {
    waffle.list.reset(messages.len());
    waffle.feeds.insert("general".into(), Feed { messages: std::sync::Arc::new(messages), loaded: true, ..Default::default() });
}

// A reply to someone Discord marks as a likely spammer: clicking the line above it asks or refuses.
fn answers_a_spammer() -> Vec<Message> {
    let mut asked = post(811, user("50331648", "Free Lanterns"), 40, "Claim your lantern today");
    asked.author.spammer = true;
    let mut answer = post(812, user("8388608", "Wren"), 20, "Please don't.");
    answer.kind = 19;
    (answer.reply_to, answer.reply) = (Some(asked.id.clone()), Some(Box::new(asked)));
    vec![answer]
}

pub(super) fn message_scenes(waffle: &mut Waffle, scene: &str, _: &mut Window, cx: &mut Context<Waffle>) {
    match scene {
        "message-links" => {
            if let Some(guild) = waffle.guilds.iter_mut().find(|g| g.id == "1") {
                guild.channels.push(channel("forum", "ideas", ChannelKind::Forum, Some("c0")));
                guild.threads.push(channel(POST, "Lanterns along the whole breakwater, every spring", ChannelKind::Thread, Some("forum")));
            }
            show(waffle, links());
        }
        "reply-spammer" => show(waffle, answers_a_spammer()),
        "newer-failed" => {
            if let Some(feed) = waffle.feeds.get_mut("general") {
                (feed.has_newer, feed.newer_failed) = (true, true);
            }
            waffle.list.scroll_to_end();
        }
        "emoji-popout" => waffle.open_emoji_popout(Emoji::unicode("🧇"), demo_at(520., 420.), cx),
        "emoji-popout-server" | "emoji-popout-more" => waffle.demo_emoji_popout(demo_at(520., 320.), scene.ends_with("more"), cx),
        "newcomer-card" => waffle.open_newcomer(user("8388608", "Wren"), demo_at(520., 320.), cx),
        _ => return,
    }
    waffle.redraw_main(cx);
}
