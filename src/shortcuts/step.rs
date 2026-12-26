// Moving through servers and unread channels by key, in the rail's order.
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use gpui_kit::{Context, Window};

use super::{JumpToServer, next_match, wrap};
use crate::{
    Waffle,
    discord::{Channel, ChannelKind, Guild, GuildSettings},
    favorites,
};

// Holding the keys down steps no faster than this.
const STEP_GAP: Duration = Duration::from_millis(50);
const SHAKE_FOR: Duration = Duration::from_millis(200);
const SHAKE_PIXELS: f32 = 2.;
const SHAKE_TICK: Duration = Duration::from_millis(16);
// `motion::shake` swings this far either way.
const SHAKE_UNIT: f32 = 5.;

static LAST_STEP: Mutex<Option<Instant>> = Mutex::new(None);
static SHAKING: Mutex<Option<Instant>> = Mutex::new(None);

// Where a channel sits in the walk: which place it opens in, and the channel.
type Stop = (Option<String>, Channel);

// How far the window is off its spot, while there was nothing left to step to.
pub(super) fn shake_offset() -> f32 {
    let Some(at) = *SHAKING.lock().unwrap_or_else(PoisonError::into_inner) else { return 0. };
    let t = at.elapsed().as_secs_f32() / SHAKE_FOR.as_secs_f32();
    if t >= 1. { 0. } else { crate::motion::shake(t) * SHAKE_PIXELS / SHAKE_UNIT }
}

fn take_step(last: &mut Option<Instant>, now: Instant) -> bool {
    if last.is_some_and(|at| now.duration_since(at) < STEP_GAP) {
        return false;
    }
    *last = Some(now);
    true
}

// Whether a step stops at `channel`: any mention, or for an unread step unread messages the channel list shows as such.
fn stops_at(channel: &Channel, settings: Option<&GuildSettings>, unread: bool, mentions: u32, here: bool, only_mentions: bool) -> bool {
    if mentions > 0 {
        return true;
    }
    if only_mentions || !unread {
        return false;
    }
    let muted = channel.thread.as_ref().is_some_and(|t| t.muted) || settings.is_some_and(|s| s.channel_muted(&channel.id) || channel.parent_id.as_ref().is_some_and(|p| s.channel_muted(p)));
    !muted && (channel.kind != ChannelKind::Voice || here)
}

// Servers in rail order from the open one round to the one before it.
fn from_open(mut places: Vec<String>, open: Option<&str>) -> Vec<String> {
    if let Some(at) = open.and_then(|open| places.iter().position(|p| p == open)) {
        places.rotate_left(at);
    }
    places
}

impl Waffle {
    // Servers in the rail's order, the DMs' home first and then Favorites while it shows.
    fn rail_places(&self) -> Vec<Option<String>> {
        let guilds = self.rail_entries().into_iter().flat_map(|entry| match entry {
            crate::RailEntry::Guild(i) => vec![i],
            crate::RailEntry::Folder(_, indices) => indices,
        });
        let favorites = self.favorites.shown().then(|| Some(favorites::GUILD_ID.to_owned()));
        std::iter::once(None).chain(favorites).chain(guilds.map(|i| Some(self.guilds[i].id.clone()))).collect()
    }

    fn open_rail_place(&mut self, place: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        match place.as_deref() {
            Some(favorites::GUILD_ID) => self.open_favorites(window, cx),
            _ => self.open_guild(place, window, cx),
        }
    }

    fn rail_place_open(&self) -> Option<String> {
        if self.in_favorites() { Some(favorites::GUILD_ID.to_owned()) } else { self.guild_id.clone() }
    }

    pub(super) fn step_server(&mut self, delta: isize, window: &mut Window, cx: &mut Context<Self>) {
        if self.covered() {
            return;
        }
        let places = self.rail_places();
        let open = self.rail_place_open();
        let current = places.iter().position(|p| *p == open).unwrap_or(0);
        self.open_rail_place(places[wrap(current, delta, places.len())].clone(), window, cx);
    }

    pub(super) fn jump_to_server(&mut self, action: &JumpToServer, window: &mut Window, cx: &mut Context<Self>) {
        if self.covered() {
            return;
        }
        let Some(place) = self.rail_places().into_iter().nth(action.0) else { return };
        self.open_rail_place(place, window, cx);
    }

    // Favorites, DMs, then servers from the open one on, wrapping round; with nothing left the window shakes.
    pub(super) fn step_unread(&mut self, delta: isize, mentions: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.covered() || !take_step(&mut LAST_STEP.lock().unwrap_or_else(PoisonError::into_inner), Instant::now()) {
            return;
        }
        let mut order = self.favorite_stops();
        order.extend(self.dm_order().into_iter().map(|c| (None, c)));
        let servers = self.rail_places().into_iter().flatten().filter(|p| p != favorites::GUILD_ID).collect();
        for guild in from_open(servers, self.guild_id.as_deref()).iter().filter_map(|id| self.guilds.iter().find(|g| &g.id == id)) {
            let muted = self.guild_id.as_ref() != Some(&guild.id) && self.guild_settings.get(&guild.id).is_some_and(|s| s.is_muted());
            if !muted || mentions {
                order.extend(self.guild_stops(guild).into_iter().map(|c| (Some(guild.id.clone()), c)));
            }
        }
        let wanted = |(place, channel): &Stop| {
            let settings = self.guild_settings.get(place.as_deref().unwrap_or("@me"));
            let here = self.call.as_ref().is_some_and(|c| c.channel.id == channel.id);
            stops_at(channel, settings, self.unread(&channel.id), self.mention_count(&channel.id), here, mentions)
        };
        let open = self.rail_place_open();
        let current = self.channel.as_ref().and_then(|c| order.iter().position(|(place, o)| o.id == c.id && *place == open));
        let Some(next) = next_match(current, delta, order.len(), |i| wanted(&order[i])) else { return shake(cx) };
        let (place, channel) = order.swap_remove(next);
        if place.as_deref() == Some(favorites::GUILD_ID) {
            return self.open_favorite_channel(&channel.id, window, cx);
        }
        self.favorites_open = None;
        self.guild_id = place;
        self.open_channel(channel, window, cx);
    }

    fn favorite_stops(&self) -> Vec<Stop> {
        if !self.favorites.shown() {
            return Vec::new();
        }
        self.favorite_channels().into_iter().map(|c| (Some(favorites::GUILD_ID.to_owned()), c)).collect()
    }

    // The channel list's own order, each channel's joined threads after it.
    fn guild_stops(&self, guild: &Guild) -> Vec<Channel> {
        let joined = |parent: &str| guild.threads.iter().filter(|t| t.parent_id.as_deref() == Some(parent) && t.thread.as_ref().is_some_and(|m| m.joined && !m.archived)).cloned().collect::<Vec<_>>();
        let channels = crate::sidebar::channel_groups(guild, self.my_id()).into_iter().flat_map(|(_, c)| c);
        channels.filter(|c| matches!(c.kind, ChannelKind::Text | ChannelKind::Voice | ChannelKind::Forum)).flat_map(|c| { let threads = joined(&c.id); std::iter::once(c).chain(threads) }).collect()
    }
}

fn shake(cx: &mut Context<Waffle>) {
    if cx.reduce_motion() {
        return;
    }
    let began = Instant::now();
    *SHAKING.lock().unwrap_or_else(PoisonError::into_inner) = Some(began);
    cx.spawn(async move |this, cx| {
        while began.elapsed() < SHAKE_FOR + SHAKE_TICK {
            // lint-allow(hot-notify, waffle-notify): the whole window moves, for a fifth of a second
            if this.update(cx, |_, cx| cx.notify()).is_err() {
                return;
            }
            cx.background_executor().timer(SHAKE_TICK).await;
        }
    })
    // lint-allow(detached-task): ends itself after SHAKE_FOR
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn channel(kind: ChannelKind) -> Channel {
        let json = serde_json::json!({ "id": "1", "name": "general", "type": 0 });
        Channel { kind, ..crate::discord::parse_channel(&json, "1").expect("a text channel parses") }
    }

    #[test]
    fn unread_steps_pass_muted_channels_that_hold_no_mention() {
        let text = channel(ChannelKind::Text);
        assert!(stops_at(&text, None, true, 0, false, false));
        assert!(!stops_at(&text, None, false, 0, false, false));
        let muted: GuildSettings = GuildSettings { channels: [("1".to_owned(), crate::discord::ChannelSettings { muted: true, ..Default::default() })].into(), ..Default::default() };
        assert!(!stops_at(&text, Some(&muted), true, 0, false, false));
        assert!(stops_at(&text, Some(&muted), true, 1, false, false));
    }

    #[test]
    fn voice_channels_count_for_mentions_or_while_you_are_in_them() {
        let voice = channel(ChannelKind::Voice);
        assert!(!stops_at(&voice, None, true, 0, false, false));
        assert!(stops_at(&voice, None, true, 0, true, false));
        assert!(stops_at(&voice, None, true, 2, false, false));
    }

    #[test]
    fn mention_steps_stop_only_at_mentions() {
        let text = channel(ChannelKind::Text);
        assert!(!stops_at(&text, None, true, 0, false, true));
        assert!(stops_at(&text, None, true, 1, false, true));
    }

    #[test]
    fn servers_start_from_the_open_one() {
        let places = || ["a", "b", "c"].map(str::to_owned).to_vec();
        assert_eq!(from_open(places(), Some("b")), ["b", "c", "a"]);
        assert_eq!(from_open(places(), None), ["a", "b", "c"]);
    }

    #[test]
    fn a_held_key_steps_twenty_times_a_second_at_most() {
        let (mut last, now) = (None, Instant::now());
        assert!(take_step(&mut last, now));
        assert!(!take_step(&mut last, now + STEP_GAP / 2));
        assert!(take_step(&mut last, now + STEP_GAP));
    }
}
