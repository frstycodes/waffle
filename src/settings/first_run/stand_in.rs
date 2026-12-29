// The Waffle in the setup's preview: the app itself, on made-up servers and never connected, so every part of it is the
// real one. Only you are you. It follows the settings, the step and your mic from the Waffle it stands in for.
use std::sync::Arc;

use gpui_kit::{Context, Entity, SharedString, Task, Window, prelude::*, px};

use super::Step;
use crate::{
    Call, Feed, SILENCE_DB, Status, Waffle,
    discord::{self, Channel, ChannelKind, Emoji, Folder, Guild, Media, MediaKind, Message, Reaction, ReadState, Role, User, VoiceState},
    part::Column,
    voice,
};

const HOME: &str = "1";
const HERE: &str = "general";
const VAN: &str = "van";
const NEWEST: u64 = 210;
const SUNSET_UNDER: f32 = 74.;
// Louder than a quiet room.
const TALKING_DB: f32 = -50.;

// The made-up people's faces, their servers' icons and the lake (drawn in site/public/pics).
pub const PICTURES: [(&str, &[u8]); 9] = [
    ("demo/website/jun.png", include_bytes!("../../../assets/demo/website/jun.png")),
    ("demo/website/ode.png", include_bytes!("../../../assets/demo/website/ode.png")),
    ("demo/website/pilar.png", include_bytes!("../../../assets/demo/website/pilar.png")),
    ("demo/website/hills.png", include_bytes!("../../../assets/demo/website/hills.png")),
    ("demo/website/berries.png", include_bytes!("../../../assets/demo/website/berries.png")),
    ("demo/website/radio.png", include_bytes!("../../../assets/demo/website/radio.png")),
    ("demo/website/books.png", include_bytes!("../../../assets/demo/website/books.png")),
    ("demo/website/camera.png", include_bytes!("../../../assets/demo/website/camera.png")),
    ("demo/website/lake.png", include_bytes!("../../../assets/demo/website/lake.png")),
];

fn picture(name: &str) -> String {
    format!("demo/website/{name}.png")
}

// Each with a role of their own name, for its colour.
const PEOPLE: [(&str, &str, u32); 3] = [("jun", "Jun", 0x3F7FBF), ("pilar", "Pilar", 0xC2577B), ("ode", "Ode", 0x3E8E5A)];
const YOURS: (&str, u32) = ("driver", 0xC27B32);

// Who, when and what; nobody is you.
const CHAT: [(Option<&str>, (u32, u32), &str); 8] = [
    (Some("jun"), (17, 48), "is the lake warm enough to swim in"),
    (Some("pilar"), (17, 51), "it's a lake in October, Jun"),
    (Some("ode"), (18, 2), "the cabin has a sauna"),
    (Some("ode"), (18, 2), "and exactly one working plug"),
    (Some("pilar"), (18, 4), "so we're bringing the long extension lead"),
    (Some("pilar"), (18, 4), "who has it?"),
    (None, (18, 9), "me, it's been holding my desk up since May"),
    (Some("ode"), (18, 11), "leaving at 9 tomorrow, coffee's on Pilar"),
];

fn person(id: &str) -> User {
    let name = PEOPLE.iter().find(|(who, ..)| *who == id).map_or(id, |(_, name, _)| name);
    User { id: id.into(), name: name.into(), avatar: picture(id), ..Default::default() }
}

fn channel(id: &str, name: &str, kind: ChannelKind, parent: Option<&str>, position: i64) -> Channel {
    let raw_type = match kind {
        ChannelKind::Category => 4,
        ChannelKind::Voice => 2,
        ChannelKind::Text | ChannelKind::Dm | ChannelKind::Thread | ChannelKind::Forum | ChannelKind::Other => 0,
    };
    Channel {
        id: id.into(),
        name: name.into(),
        kind,
        parent_id: parent.map(Into::into),
        position,
        topic: None,
        last_message_id: None,
        private: false,
        recipient: None,
        recipients: Vec::new(),
        icon: None,
        thread: None,
        raw_type,
        overwrites: Vec::new(),
        props: Default::default(),
    }
}

fn guild(id: &str, name: &str, icon: &str, owner: &str, channels: Vec<Channel>) -> Guild {
    let role = |id: &str, color, position| Role { id: id.into(), name: id.into(), color, position, permissions: 0, ..Default::default() };
    let colours = PEOPLE.iter().map(|(id, _, color)| (*id, *color)).chain([YOURS]);
    let roles = std::iter::once(role(id, 0, 0)).chain(colours.zip(1..).map(|((id, color), position)| role(id, color, position))).collect();
    Guild { id: id.into(), name: name.into(), icon: Some(picture(icon)), channels, roles, owner_id: Some(owner.into()), ..Default::default() }
}

fn servers(you: &str) -> Vec<Guild> {
    let mut general = channel(HERE, "general", ChannelKind::Text, Some("text"), 1);
    general.topic = Some("Cabin, lake, one working plug".into());
    let mut cabin = guild(
        HOME,
        "Cabin trip",
        "hills",
        you,
        vec![
            channel("text", "Text", ChannelKind::Category, None, 0),
            general,
            channel("packing", "packing-list", ChannelKind::Text, Some("text"), 2),
            channel("photos", "photos", ChannelKind::Text, Some("text"), 3),
            channel("playlists", "playlists", ChannelKind::Text, Some("text"), 4),
            channel("voice", "Voice", ChannelKind::Category, None, 5),
            channel(VAN, "The van", ChannelKind::Voice, Some("voice"), 6),
        ],
    );
    cabin.voice_states = vec![riding(person("pilar")), riding(person("jun"))];
    let other = |id: &str, name: &str, icon: &str| guild(id, name, icon, you, vec![channel(&format!("{id}-general"), "general", ChannelKind::Text, None, 0)]);
    vec![cabin, other("2", "Night Shift", "berries"), other("3", "Synth Repair", "radio"), other("4", "Book Nook", "books"), other("5", "Film Dev", "camera")]
}

fn riding(user: User) -> VoiceState {
    VoiceState { guild_id: Some(HOME.into()), channel_id: Some(VAN.into()), user_id: user.id.clone(), user: Some(user), ..Default::default() }
}

fn messages(you: &User) -> Vec<Message> {
    // Said yesterday, so no time of day is still to come.
    let day = chrono::Local::now().date_naive().pred_opt().unwrap_or_default();
    let mut said: Vec<Message> = CHAT
        .iter()
        .enumerate()
        .map(|(i, (who, (hour, minute), says))| {
            let at = day.and_hms_opt(*hour, *minute, 0).and_then(|at| at.and_local_timezone(chrono::Local).earliest()).unwrap_or_else(chrono::Local::now);
            Message {
                id: (NEWEST - (CHAT.len() - 1 - i) as u64).to_string(),
                channel_id: HERE.into(),
                guild_id: Some(HOME.into()),
                author: who.map_or_else(|| you.clone(), person),
                roles: Some(vec![who.unwrap_or(YOURS.0).into()]),
                timestamp: at.to_rfc3339(),
                content: (*says).into(),
                ..Default::default()
            }
        })
        .collect();
    said[0].media = vec![lake()];
    said[3].reactions = vec![Reaction { emoji: Emoji::unicode("\u{1F50C}"), count: 3, me: true, burst_count: 0 }];
    said
}

// Ode's picture of the evening, a minute after `last`.
fn sunset(last: Option<&Message>) -> Option<Message> {
    let last = last?;
    Some(Message { id: (NEWEST + 1).to_string(), content: "look at it tonight".into(), media: vec![lake()], reactions: Vec::new(), ..last.clone() })
}

fn lake() -> Media {
    Media { url: picture("lake"), width: 840., height: 420., kind: MediaKind::Image, ..Default::default() }
}

// What the preview takes from the Waffle it stands in for.
struct Shown {
    prefs: super::super::Prefs,
    me: Option<User>,
    status: discord::Status,
    riding: bool,
    talking: bool,
    // The step about glass: one more picture has come in, and the feed is pulled up so it's behind the message bar.
    glass: bool,
}

// As far as the preview draws you.
fn same(a: &Option<User>, b: &Option<User>) -> bool {
    let drawn = |me: &User| (me.id.clone(), me.name.clone(), me.username.clone(), me.avatar.clone(), me.decoration.clone());
    a.as_ref().map(drawn) == b.as_ref().map(drawn)
}

impl Waffle {
    // Made once, on the setup's first frame, and gone with it.
    pub(super) fn stand_in(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<Entity<Waffle>> {
        if let Some(stand_in) = &self.first_run.as_ref()?.stand_in {
            return Some(stand_in.clone());
        }
        let (shown, real) = (self.shown(), cx.entity());
        let stand_in = cx.new(|cx| {
            let mut waffle = Waffle::build(window, None, cx);
            waffle.drafts = Default::default();
            waffle.command_picker = Default::default();
            waffle.status = Status::Online;
            waffle.panel_open = false;
            waffle.guild_id = Some(HOME.into());
            waffle.folders = (1..=5).map(|id| Folder { id: String::new(), name: None, color: None, guild_ids: vec![id.to_string()] }).collect();
            waffle.composer.update(cx, |composer, cx| composer.set_placeholder(SharedString::from(format!("Message #{HERE}")), window, cx));
            waffle.stand_for(shown);
            cx.observe(&real, |this: &mut Waffle, real, cx| {
                let shown = real.read(cx).shown();
                if this.shown_before(&shown) {
                    return;
                }
                this.stand_for(shown);
                // lint-allow(global-notify): the preview is this Waffle's two columns, and a setting changes both
                cx.notify();
            })
            // lint-allow(detached-task): the observer ends with the preview it keeps up to date
            .detach();
            waffle
        });
        // Building it read the settings file and put that look on; this session's own goes back.
        self.apply_prefs();
        self.first_run.as_mut()?.stand_in = Some(stand_in.clone());
        Some(stand_in)
    }

    fn shown(&self) -> Shown {
        let riding = self.first_run.as_ref().is_some_and(|run| run.step == Step::Sound);
        let talking = riding && self.mic_test.is_some() && self.mic_level > TALKING_DB && self.mic_level > SILENCE_DB;
        let glass = self.first_run.as_ref().is_some_and(|run| run.step == Step::Glass);
        Shown { prefs: self.prefs.clone(), me: self.me.clone(), status: self.my_status, riding, talking, glass }
    }

    fn shown_before(&self, shown: &Shown) -> bool {
        let call = self.call.as_ref();
        self.prefs == shown.prefs && same(&self.me, &shown.me) && self.my_status == shown.status && call.is_some() == shown.riding && call.is_some_and(|call| call.level.1) == shown.talking && self.has_sunset() == shown.glass
    }

    fn has_sunset(&self) -> bool {
        self.feeds.get(HERE).is_some_and(|feed| feed.messages.len() > CHAT.len())
    }

    fn show_sunset(&mut self, on: bool) {
        let Some(feed) = self.feeds.get_mut(HERE) else { return };
        let messages = Arc::make_mut(&mut feed.messages);
        messages.truncate(CHAT.len());
        if on {
            messages.extend(sunset(messages.last()));
        }
        self.list.reset(messages.len());
    }

    // How far the feed is pulled up for the picture to be behind the message bar.
    pub(super) fn pull_up_sunset(&mut self, cx: &mut Context<Self>) {
        if !self.has_sunset() || self.list.logical_scroll_top().item_ix < self.list.item_count() {
            return;
        }
        // From the end, a distance counts from the last row's foot at the top of the view.
        self.list.scroll_by(-self.list.viewport_bounds().size.height - px(SUNSET_UNDER));
        self.redraw(Column::Main, cx);
    }

    fn stand_for(&mut self, Shown { prefs, me, status, riding: with_you, talking, glass }: Shown) {
        if self.prefs != prefs {
            self.prefs = prefs;
            // The text size and spacing change every row's height.
            self.list.remeasure();
        }
        self.my_status = status;
        if !same(&self.me, &me) || self.guilds.is_empty() {
            let you = me.clone().unwrap_or_default();
            self.guilds = servers(&you.id);
            self.channel = self.guilds[0].channels.iter().find(|c| c.id == HERE).cloned();
            self.read_states = [(HERE.to_owned(), ReadState { last_read: NEWEST, mentions: 0 })].into();
            let messages = messages(&you);
            self.list.reset(messages.len());
            self.feeds.insert(HERE.into(), Feed { messages: Arc::new(messages), loaded: true, ..Default::default() });
            (self.me, self.call) = (me, None);
        }
        if self.has_sunset() != glass {
            self.show_sunset(glass);
        }
        let Some(me) = self.me.clone().filter(|_| with_you) else {
            self.call = None;
            self.guilds[0].voice_states.truncate(2);
            return;
        };
        let speaking = talking.then(|| me.id.clone()).into_iter().collect();
        if let Some(call) = &mut self.call {
            (call.level.1, call.speaking) = (talking, speaking);
            return;
        }
        let Some(van) = self.guilds[0].channels.iter().find(|c| c.id == VAN).cloned() else { return };
        self.guilds[0].voice_states.push(riding(me.clone()));
        self.call = Some(Call {
            session: voice::pretend(me.id, Some(HOME.into()), VAN.into()),
            guild_id: Some(HOME.into()),
            channel: van,
            connected: true,
            stage: voice::Stage::Connected,
            stats: Some(voice::Stats { ping_ms: 24, median_ping_ms: 24, average_ping_ms: 24, ..Default::default() }),
            level: (SILENCE_DB, talking),
            speaking,
            last_spoke: Default::default(),
            cameras: Default::default(),
            camera_on: false,
            watching: Vec::new(),
            focus: None,
            ended: Vec::new(),
            sharing: None,
            share_face: None,
            share_source: None,
            live_since: None,
            joined: std::time::Instant::now(),
            self_view: None,
            issues: Default::default(),
            _events: Task::ready(()),
            _clock: Task::ready(()),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_it_draws_comes_with_the_app() {
        let you = User { id: "9".into(), name: "You".into(), avatar: "https://example.com/you.png".into(), ..Default::default() };
        let servers = servers(&you.id);
        let messages = messages(&you);
        let icons = servers.iter().filter_map(|guild| guild.icon.clone());
        let faces = messages.iter().map(|m| m.author.avatar.clone()).filter(|face| *face != you.avatar);
        let media = messages.iter().flat_map(|m| m.media.iter().map(|m| m.url.clone()));
        for path in icons.chain(faces).chain(media) {
            assert!(PICTURES.iter().any(|(name, _)| *name == path), "{path} isn't embedded");
        }
    }

    #[test]
    fn everyone_said_it_in_order_and_you_said_one_of_them() {
        let messages = messages(&User { id: "9".into(), ..Default::default() });
        assert!(messages.windows(2).all(|pair| crate::order(&pair[0].id) < crate::order(&pair[1].id) && pair[0].timestamp <= pair[1].timestamp));
        assert_eq!(messages.iter().filter(|m| m.author.id == "9").count(), 1);
    }
}
