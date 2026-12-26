// `catch-up` and `catch-up-quiet`: #general opened with 300 unread messages since 1004. The busy one mentions
// and replies to you, has three that took off, a thread, pictures and a link among the chatter; the quiet one is
// chatter alone, so the bar shrinks to one line.
use super::*;

const READ: u64 = 1004;
const ME: &str = "4194304";

pub(super) fn catch_up_messages(quiet: bool) -> Vec<Message> {
    let people = [
        user("8388608", "Wren"),
        user("12582912", "moss lantern"),
        user("16777216", "Ana"),
        user("20971520", "ThisDisplayNameIsAsLongAsAllowed"),
        user("25165824", "Benji"),
        user("29360128", "雑談好き"),
        user("33554432", "Theo"),
        user("37748736", "Chidi"),
        user("41943040", "Eun-ji"),
    ];
    let chatter = ["lmao", "wait what", "ok but hear me out", "brb", "same", "who's on tonight", "gg", "no way", "that's so real", "I'm eating waffles rn", "ranked or chill?", "send the clip"];
    let now = chrono::Utc::now();
    let at = |id: u64| (now - chrono::Duration::minutes(400 - (id.saturating_sub(1000) as i64))).to_rfc3339();
    let say = |id: u64, who: &User, text: &str| Message {
        id: id.to_string(),
        channel_id: "general".into(),
        guild_id: Some("1".into()),
        author: who.clone(),
        content: text.into(),
        timestamp: at(id),
        ..Default::default()
    };
    let mut feed: Vec<Message> = (1000..=READ).map(|id| say(id, &people[(id % 3) as usize], "heading out, back later")).collect();
    feed.extend((READ + 1..=READ + 300).map(|id| say(id, &people[(id * 7 % 9) as usize], chatter[(id % 12) as usize])));
    if quiet {
        return feed;
    }
    let me = user(ME, "kiwi");
    let ix = |id: u64| (id - 1000) as usize;
    let react = |name: &str, count: u32| Reaction { emoji: Emoji { id: None, name: name.into(), animated: false }, count, me: false, burst_count: 0 };
    feed[ix(1040)] = say(1040, &people[4], "I have been banned from the waffle iron. long story. no further questions");
    feed[ix(1040)].reactions = vec![react("😂", 24), react("🧇", 11)];
    feed[ix(1071)] = say(1071, &people[0], &format!("<@{ME}> are you still hosting friday? need a headcount before I buy snacks"));
    feed[ix(1071)].mentions = vec![me.clone()];
    feed[ix(1120)] = say(1120, &people[2], "Tournament bracket is up! Check-in closes at 9, don't be late or you're a sub");
    feed[ix(1120)].reactions = vec![react("🔥", 18)];
    feed[ix(1120)].thread = Some(channel("bracket", "Bracket questions", ChannelKind::Thread, Some("general")));
    feed[ix(1150)] = say(1150, &people[7], "my setup is finally done after 3 months");
    feed[ix(1150)].media = vec![Media { url: avatar_url("setup", None), width: 1200., height: 800., kind: MediaKind::Image, ..Default::default() }];
    feed[ix(1151)] = say(1151, &people[7], "");
    feed[ix(1151)].media = vec![Media { url: avatar_url("desk", None), width: 800., height: 800., kind: MediaKind::Image, ..Default::default() }];
    feed[ix(1188)] = say(1188, &people[6], "https://store.steampowered.com/app/2379780");
    feed[ix(1188)].embeds = vec![Embed { url: Some("https://store.steampowered.com/app/2379780".into()), provider: Some("Steam".into()), title: Some("Balatro, 40% off this week".into()), ..Default::default() }];
    feed[ix(1215)] = say(1215, &people[3], "https://example.com/a/really/long/link/that/does/not/break/anywhere/because/it/has/no/spaces");
    feed[ix(1215)].reactions = vec![react("💀", 99), react("😭", 87), react("🧇", 64), react("🔥", 41), react("👀", 33)];
    feed[ix(1262)] = say(1262, &people[6], "yes the 4090 one, link's in #clips. it was 40% off for like an hour");
    feed[ix(1262)].reply_to = Some("1003".into());
    feed[ix(1262)].reply = Some(Box::new(say(1003, &me, "which gpu did you end up getting?")));
    feed
}

// Opens #general on its first unread, with the read position at `READ`. `catch-up-jump` then steps the For you chip
// twice, jumps to the present, then steps it again (back up to the first), a few seconds apart, so the glides can be
// watched both ways.
pub(super) fn catch_up_scene(waffle: &mut Waffle, scene: &str, cx: &mut Context<Waffle>) {
    waffle.unread_marker = Some(READ);
    waffle.last_message.insert("general".into(), READ + 300);
    waffle.read_states.insert("general".into(), ReadState { last_read: READ, mentions: 1 });
    waffle.unread_scroll_pending = true;
    waffle.scroll_to_first_unread();
    if scene != "catch-up-jump" {
        return;
    }
    cx.spawn(async move |this, cx| {
        for step in 0..4 {
            cx.background_executor().timer(std::time::Duration::from_millis(2500)).await;
            let alive = this.update(cx, |this, cx| match step {
                2 => this.glide(crate::glide::Glide::End, cx),
                _ => this.step_catch_up(crate::catch_up::Reason::ForYou, cx),
            });
            if alive.is_err() {
                return;
            }
        }
    })
    .detach(); // lint-allow(detached-task): a demo script of three timed steps, then it ends
}
