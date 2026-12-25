// The settings Waffle keeps in `Prefs` that Discord keeps on the account: spoilers, density, sound volumes, how
// you hear each person. A change here goes to the account once it rests; the account's own come in when they change
// there. What it had the first time only fills in what was never touched here.
use std::{
    collections::{BTreeMap, HashMap},
    time::Duration,
};

use gpui_kit::Context;
use serde::{Deserialize, Serialize};

use super::{
    Density, Prefs, Spoilers, ThemePref,
    proto::picks::{self, HeardAs, Pick, STREAM},
};
use crate::Waffle;

// An account's settings as they last arrived.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Seen {
    // By the setting's name; None where the account had nothing.
    picks: BTreeMap<String, Option<u32>>,
    // None before the first arrival. Someone not in it was as normal.
    // lint-allow(unbounded-growth): replaced whole each time, and Discord keeps at most a few hundred people
    people: Option<HashMap<String, HeardAs>>,
    // Sent from here and not heard back yet: its echo is no news, whatever was chosen since.
    #[serde(skip)]
    sent_picks: BTreeMap<String, u32>,
    // lint-allow(unbounded-growth): one per person whose volume you moved this session
    #[serde(skip)]
    sent_people: HashMap<String, HeardAs>,
}

impl Seen {
    fn take(&mut self, prefs: &mut Prefs, there: impl Fn(Pick) -> Option<u32>, people: Vec<(String, HeardAs)>) {
        let untouched = Prefs::default();
        for pick in SYNCED {
            let (name, value) = (format!("{pick:?}"), there(pick));
            let before = self.picks.insert(name.clone(), value);
            if before == Some(value) {
                continue;
            }
            let echo = self.sent_picks.remove(&name).is_some_and(|sent| Some(sent) == value);
            let theirs = before.is_some() || kept(prefs, pick) == kept(&untouched, pick);
            if let Some(value) = value.filter(|_| theirs && !echo) {
                keep(prefs, pick, value);
            }
        }
        let normal = HeardAs::default();
        let last = self.people.take();
        for (id, value) in &people {
            let before = last.as_ref().map(|p| p.get(id).copied().unwrap_or(normal));
            if before == Some(*value) {
                continue;
            }
            let echo = self.sent_people.remove(id) == Some(*value);
            if !echo && (before.is_some() || heard(prefs, id) == normal) {
                hear(prefs, id, *value);
            }
        }
        self.people = Some(people.into_iter().collect());
    }

    // What was sent and never reached the account goes back to what the account has, unless it changed here since.
    fn take_back(&mut self, prefs: &mut Prefs, there: impl Fn(Pick) -> Option<u32>, people: &HashMap<String, HeardAs>) {
        let untouched = Prefs::default();
        for pick in SYNCED {
            let (name, value) = (format!("{pick:?}"), there(pick));
            let Some(sent) = self.sent_picks.get(&name).copied().filter(|sent| Some(*sent) != value) else { continue };
            self.sent_picks.remove(&name);
            if kept(prefs, pick) == Some(sent)
                && let Some(value) = value.or_else(|| kept(&untouched, pick))
            {
                keep(prefs, pick, value);
            }
        }
        self.sent_people.retain(|id, sent| {
            let value = people.get(id).copied().unwrap_or_default();
            if value != *sent && heard(prefs, id) == *sent {
                hear(prefs, id, value);
            }
            value == *sent
        });
    }
}

const SYNCED: [Pick; 9] = [Pick::Spoilers, Pick::ImageDescriptions, Pick::TtsCommand, Pick::AlwaysPreviewVideo, Pick::Density, Pick::SoundboardVolume, Pick::SoundmojiVolume, Pick::SkinTone, Pick::Theme];
// A dragged slider changes many times a second; only where it rests is sent.
const REST: Duration = Duration::from_millis(600);
const LOUDEST: f32 = 200.;

// UIDensity: compact 1, cozy 2, responsive 3, default 4.
const DENSITIES: [(Density, u32); 3] = [(Density::Compact, 1), (Density::Spacious, 2), (Density::Default, 4)];

// Discord's theme numbers. It has three dark ones where Waffle has one, so any but light comes in as dark.
const DARK: u32 = 1;
const LIGHT: u32 = 2;

// Nothing while the theme is this computer's own business: not synced, or following the system.
fn theme_kept(prefs: &Prefs) -> Option<u32> {
    match prefs.theme {
        _ if !prefs.extras.theme_sync => None,
        ThemePref::System => None,
        ThemePref::Dark => Some(DARK),
        ThemePref::Light => Some(LIGHT),
    }
}

fn kept(prefs: &Prefs, pick: Pick) -> Option<u32> {
    Some(match pick {
        Pick::Spoilers => prefs.spoilers as u32,
        Pick::ImageDescriptions => prefs.show_image_descriptions.into(),
        Pick::TtsCommand => prefs.tts_command.into(),
        Pick::AlwaysPreviewVideo => prefs.always_preview_video.into(),
        Pick::Density => DENSITIES.iter().find(|(d, _)| *d == prefs.ui_density)?.1,
        Pick::SoundboardVolume => prefs.soundboard_volume.to_bits(),
        Pick::SoundmojiVolume => prefs.extras.soundmoji_volume.to_bits(),
        Pick::SkinTone => prefs.emoji_skin_tone.into(),
        Pick::Theme => theme_kept(prefs)?,
        _ => return None,
    })
}

fn keep(prefs: &mut Prefs, pick: Pick, value: u32) {
    match pick {
        Pick::Spoilers => prefs.spoilers = [Spoilers::OnClick, Spoilers::IfModerator, Spoilers::Always][value.min(2) as usize],
        Pick::ImageDescriptions => prefs.show_image_descriptions = value != 0,
        Pick::TtsCommand => prefs.tts_command = value != 0,
        Pick::AlwaysPreviewVideo => prefs.always_preview_video = value != 0,
        Pick::Density => prefs.ui_density = DENSITIES.iter().find(|(_, n)| *n == value).map_or(Density::Default, |(d, _)| *d),
        Pick::SoundboardVolume => prefs.soundboard_volume = f32::from_bits(value),
        Pick::SoundmojiVolume => prefs.extras.soundmoji_volume = f32::from_bits(value),
        Pick::SkinTone => prefs.emoji_skin_tone = value.min(5) as u8,
        Pick::Theme if theme_kept(prefs).is_some() => prefs.theme = if value == LIGHT { ThemePref::Light } else { ThemePref::Dark },
        _ => {}
    }
}

fn heard(prefs: &Prefs, user_id: &str) -> HeardAs {
    if let Some(id) = user_id.strip_prefix(STREAM) {
        return prefs.extras.streams.get(id).copied().unwrap_or_default();
    }
    let on = |list: &[String]| list.iter().any(|u| u == user_id);
    let volume = prefs.user_volumes.get(user_id).map_or(100., |v| HeardAs::at((v * 100.).clamp(0., LOUDEST)));
    HeardAs { volume, muted: on(&prefs.local_mutes), soundboard_muted: on(&prefs.soundboard_mutes) }
}

fn hear(prefs: &mut Prefs, user_id: &str, heard: HeardAs) {
    if let Some(id) = user_id.strip_prefix(STREAM) {
        match heard == HeardAs::default() {
            true => _ = prefs.extras.streams.remove(id),
            false => _ = prefs.extras.streams.insert(id.to_owned(), heard),
        }
        return;
    }
    // The account can't say more than 200%, so a louder one here stays while theirs is still at the top.
    if heard.volume == self::heard(prefs, user_id).volume {
    } else if heard.volume == HeardAs::default().volume {
        prefs.user_volumes.remove(user_id);
    } else {
        prefs.user_volumes.insert(user_id.to_owned(), heard.volume.clamp(0., LOUDEST) / 100.);
    }
    for (list, on) in [(&mut prefs.local_mutes, heard.muted), (&mut prefs.soundboard_mutes, heard.soundboard_muted)] {
        list.retain(|u| u != user_id);
        if on {
            list.push(user_id.to_owned());
        }
    }
}

fn heard_differently(before: &Prefs, after: &Prefs) -> Vec<String> {
    let people = [before, after].into_iter().flat_map(|p| p.user_volumes.keys().chain(&p.local_mutes).chain(&p.soundboard_mutes)).cloned();
    let streams = [before, after].into_iter().flat_map(|p| p.extras.streams.keys()).map(|id| format!("{STREAM}{id}"));
    let mut ids: Vec<String> = people.chain(streams).filter(|id| heard(before, id) != heard(after, id)).collect();
    ids.sort_unstable();
    ids.dedup();
    ids
}

impl Waffle {
    // After a change to the prefs: what of it the account should hear about.
    pub(super) fn send_synced_prefs(&mut self, before: &Prefs, cx: &mut Context<Self>) {
        for pick in SYNCED {
            let value = kept(&self.prefs, pick);
            if value != kept(before, pick) && value != self.account_settings.picked(pick) {
                self.send_rested(move |this, cx| this.send_pref(pick, value, cx), cx);
            }
        }
        let people: Vec<(String, HeardAs)> = heard_differently(before, &self.prefs).into_iter().map(|id| (heard(&self.prefs, &id), id)).map(|(wanted, id)| (id, wanted)).collect();
        for (id, wanted) in people {
            self.send_rested(move |this, cx| this.send_heard(&id, wanted, cx), cx);
        }
    }

    fn send_rested(&self, send: impl FnOnce(&mut Self, &mut Context<Self>) + 'static, cx: &mut Context<Self>) {
        if self.client.is_none() {
            return;
        }
        let who = self.my_id().to_owned();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(REST).await;
            this.update(cx, |this, cx| {
                if this.my_id() == who {
                    send(this, cx);
                }
            })
            .ok();
        })
        // lint-allow(detached-task): one short wait and one write, holding a WeakEntity
        .detach();
    }

    // Nothing is sent when it moved on since: that change sends itself.
    fn send_pref(&mut self, pick: Pick, value: Option<u32>, cx: &mut Context<Self>) {
        let Some(value) = value.filter(|v| kept(&self.prefs, pick) == Some(*v) && self.account_settings.picked(pick) != Some(*v)) else { return };
        self.seen_here().sent_picks.insert(format!("{pick:?}"), value);
        self.save_pick(pick, value, cx);
    }

    fn seen_here(&mut self) -> &mut Seen {
        let account = self.my_id().to_owned();
        self.prefs.extras.seen.entry(account).or_default()
    }

    fn send_heard(&mut self, user_id: &str, wanted: HeardAs, cx: &mut Context<Self>) {
        let known = self.account_settings.proto.as_deref().and_then(|p| picks::heard_as(p, false)).unwrap_or_default();
        let there = known.iter().find(|(id, _)| id == user_id).map_or_else(HeardAs::default, |(_, heard)| *heard);
        if heard(&self.prefs, user_id) != wanted || there == wanted {
            return;
        }
        let now = chrono::Utc::now().timestamp_millis().max(0) as u64;
        let Some(edit) = picks::hear_as(user_id, wanted, now) else { return };
        self.seen_here().sent_people.insert(user_id.to_owned(), wanted);
        self.save_settings_proto(self.account_settings.clone(), edit, cx);
    }

    pub(super) fn take_back_synced_prefs(&mut self, cx: &mut Context<Self>) {
        self.merge_synced_prefs(|seen, prefs, there, people| seen.take_back(prefs, there, &people.into_iter().collect()), cx);
    }

    // The account's settings arrived. Only what the account changed since it was last seen comes in, so a choice
    // made here stands until someone changes that same setting elsewhere.
    pub(super) fn take_synced_prefs(&mut self, cx: &mut Context<Self>) {
        self.merge_synced_prefs(|seen, prefs, there, people| seen.take(prefs, there, people), cx);
    }

    fn merge_synced_prefs(&mut self, merge: impl FnOnce(&mut Seen, &mut Prefs, &dyn Fn(Pick) -> Option<u32>, Vec<(String, HeardAs)>), cx: &mut Context<Self>) {
        // Until the whole of them has come, what's missing can't be told from what's unset.
        let Some(settings) = self.account_settings.proto.as_deref() else { return };
        let people = picks::heard_as(settings, false).unwrap_or_default();
        let account = self.my_id().to_owned();
        let mut next = self.prefs.clone();
        let mut seen = next.extras.seen.remove(&account).unwrap_or_default();
        merge(&mut seen, &mut next, &|pick| self.account_settings.picked(pick), people);
        next.extras.seen.insert(account, seen);
        if next == self.prefs {
            return;
        }
        if let Some(call) = &self.call {
            for id in heard_differently(&self.prefs, &next) {
                if let Some(streamer) = id.strip_prefix(STREAM) {
                    call.session.set_stream_volume(streamer, heard(&next, &id).loudness());
                    continue;
                }
                call.session.set_user_volume(&id, next.user_volumes.get(&id).copied().unwrap_or(1.));
                call.session.set_user_muted(&id, next.local_mutes.contains(&id));
            }
        }
        if next.show_image_descriptions != self.prefs.show_image_descriptions {
            self.list.remeasure();
        }
        // What came in is what the account has, so sending finds nothing to say.
        self.update_prefs(cx, |p| *p = next);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::extras::Extras;

    #[test]
    fn each_synced_setting_survives_the_trip() {
        let mine = Prefs { spoilers: Spoilers::Always, show_image_descriptions: true, tts_command: false, always_preview_video: false, ui_density: Density::Spacious, soundboard_volume: 42.5, emoji_skin_tone: 3, theme: ThemePref::Light, extras: Extras { theme_sync: true, soundmoji_volume: 12.5, ..Default::default() }, ..Default::default() };
        // One that follows the system keeps doing so.
        let mut other = Prefs { theme: ThemePref::Dark, extras: Extras { theme_sync: true, ..Default::default() }, ..Default::default() };
        for pick in SYNCED {
            keep(&mut other, pick, kept(&mine, pick).unwrap());
        }
        assert_eq!(other, mine);
    }

    #[test]
    fn a_theme_moves_only_while_it_is_synced_and_chosen() {
        let synced = |theme| Prefs { theme, extras: Extras { theme_sync: true, ..Default::default() }, ..Default::default() };
        assert_eq!([ThemePref::Dark, ThemePref::Light, ThemePref::System].map(|t| kept(&synced(t), Pick::Theme)), [Some(DARK), Some(LIGHT), None]);
        let mut prefs = synced(ThemePref::Light);
        keep(&mut prefs, Pick::Theme, 4);
        assert_eq!(prefs.theme, ThemePref::Dark, "midnight is one of Discord's dark ones");
        let mut off = Prefs { theme: ThemePref::Light, ..Default::default() };
        keep(&mut off, Pick::Theme, DARK);
        assert_eq!((off.theme, kept(&off, Pick::Theme)), (ThemePref::Light, None));
    }

    #[test]
    fn someone_back_at_normal_leaves_nothing_here() {
        let mut prefs = Prefs::default();
        let quiet = HeardAs { volume: 40., muted: true, soundboard_muted: true };
        hear(&mut prefs, "7", quiet);
        assert_eq!((heard(&prefs, "7"), prefs.user_volumes["7"]), (quiet, 0.4));
        assert_eq!(heard_differently(&Prefs::default(), &prefs), ["7"]);
        hear(&mut prefs, "7", HeardAs::default());
        assert_eq!(prefs, Prefs::default());
    }

    #[test]
    fn what_the_account_says_is_never_news_to_send_back() {
        for tenths in 0..=2000u16 {
            let theirs = volume(HeardAs::at(f32::from(tenths) / 10.));
            let mut prefs = Prefs::default();
            hear(&mut prefs, "7", theirs);
            assert_eq!(heard(&prefs, "7"), theirs);
        }
    }

    #[test]
    fn a_streams_sound_is_its_own() {
        let mut prefs = Prefs::default();
        let quiet = HeardAs { volume: 40., muted: true, soundboard_muted: false };
        hear(&mut prefs, "stream:7", quiet);
        assert_eq!((heard(&prefs, "stream:7"), heard(&prefs, "7")), (quiet, HeardAs::default()));
        assert_eq!((quiet.loudness(), HeardAs { muted: false, ..quiet }.loudness()), (0., 0.4));
        assert_eq!(heard_differently(&Prefs::default(), &prefs), ["stream:7"]);
        hear(&mut prefs, "stream:7", HeardAs::default());
        assert_eq!(prefs, Prefs::default());
    }

    const NOBODY: Vec<(String, HeardAs)> = Vec::new();

    fn spoilers(value: u32) -> impl Fn(Pick) -> Option<u32> {
        move |pick| (pick == Pick::Spoilers).then_some(value)
    }

    fn volume(percent: f32) -> HeardAs {
        HeardAs { volume: percent, ..Default::default() }
    }

    #[test]
    fn the_first_arrival_keeps_a_choice_made_here() {
        let mut prefs = Prefs { spoilers: Spoilers::Always, ..Default::default() };
        let mut seen = Seen::default();
        seen.take(&mut prefs, spoilers(1), NOBODY);
        assert_eq!(prefs.spoilers, Spoilers::Always);
        seen.take(&mut prefs, spoilers(1), NOBODY);
        assert_eq!(prefs.spoilers, Spoilers::Always, "the same value again is no news");
    }

    #[test]
    fn the_first_arrival_fills_in_an_untouched_default() {
        let mut prefs = Prefs::default();
        Seen::default().take(&mut prefs, spoilers(1), vec![("7".into(), volume(40.))]);
        assert_eq!((prefs.spoilers, prefs.user_volumes["7"]), (Spoilers::IfModerator, 0.4));
    }

    #[test]
    fn a_change_on_the_account_comes_in() {
        let mut prefs = Prefs { spoilers: Spoilers::Always, ..Default::default() };
        let mut seen = Seen::default();
        seen.take(&mut prefs, |_| None, NOBODY);
        seen.take(&mut prefs, spoilers(1), NOBODY);
        assert_eq!(prefs.spoilers, Spoilers::IfModerator, "set there for the first time");
        seen.take(&mut prefs, spoilers(0), NOBODY);
        assert_eq!(prefs.spoilers, Spoilers::OnClick);
    }

    #[test]
    fn the_echo_of_an_older_choice_leaves_the_newer_one() {
        let mut prefs = Prefs::default();
        let mut seen = Seen::default();
        seen.take(&mut prefs, spoilers(0), NOBODY);
        prefs.spoilers = Spoilers::Always;
        seen.sent_picks.insert("Spoilers".into(), 1);
        seen.take(&mut prefs, spoilers(1), NOBODY);
        assert_eq!(prefs.spoilers, Spoilers::Always);
    }

    #[test]
    fn a_persons_volume_and_mutes_follow_the_same_rules() {
        let mut prefs = Prefs::default();
        prefs.user_volumes.insert("7".into(), 0.5);
        prefs.local_mutes.push("8".into());
        let mut seen = Seen::default();
        let account = vec![("7".into(), volume(80.)), ("8".into(), volume(80.)), ("9".into(), HeardAs { muted: true, ..Default::default() })];
        seen.take(&mut prefs, |_| None, account.clone());
        assert_eq!((prefs.user_volumes.get("7"), prefs.user_volumes.get("8")), (Some(&0.5), None));
        assert_eq!(prefs.local_mutes, ["8", "9"], "only the untouched one took the account's");
        let mut changed = account;
        changed[0].1 = volume(30.);
        changed[1].1 = HeardAs::default();
        seen.take(&mut prefs, |_| None, changed);
        assert_eq!((prefs.user_volumes["7"], prefs.local_mutes.clone()), (0.3, vec!["9".to_owned()]));
    }

    #[test]
    fn louder_than_the_account_allows_survives_what_changes_someone_else() {
        let mut prefs = Prefs::default();
        prefs.user_volumes.insert("7".into(), 3.5);
        let mut seen = Seen::default();
        seen.take(&mut prefs, |_| None, vec![("7".into(), volume(100.))]);
        seen.take(&mut prefs, |_| None, vec![("7".into(), volume(LOUDEST)), ("8".into(), volume(40.))]);
        assert_eq!(prefs.user_volumes["7"], 3.5, "its own echo, cut to the account's top");
        seen.take(&mut prefs, |_| None, vec![("7".into(), HeardAs { muted: true, ..volume(LOUDEST) }), ("8".into(), volume(60.))]);
        assert_eq!((prefs.user_volumes["7"], prefs.local_mutes.clone()), (3.5, vec!["7".to_owned()]));
        seen.take(&mut prefs, |_| None, vec![("7".into(), volume(60.))]);
        assert_eq!(prefs.user_volumes["7"], 0.6, "changed elsewhere");
    }

    #[test]
    fn a_change_that_never_arrived_goes_back() {
        let mut prefs = Prefs { spoilers: Spoilers::Always, ..Default::default() };
        prefs.user_volumes.insert("7".into(), 0.5);
        prefs.user_volumes.insert("8".into(), 0.6);
        let mut seen = Seen { sent_picks: [("Spoilers".into(), 2)].into(), sent_people: [("7".into(), volume(50.)), ("8".into(), volume(40.))].into(), ..Default::default() };
        seen.take_back(&mut prefs, spoilers(1), &[("7".to_owned(), volume(80.))].into());
        assert_eq!((prefs.spoilers, prefs.user_volumes["7"]), (Spoilers::IfModerator, 0.8));
        assert_eq!(prefs.user_volumes["8"], 0.6, "moved again since");
    }

    #[test]
    fn what_was_seen_outlives_a_restart() {
        let mut seen = Seen::default();
        seen.take(&mut Prefs::default(), spoilers(2), vec![("7".into(), volume(40.))]);
        assert_eq!(serde_json::from_str::<Seen>(&serde_json::to_string(&seen).unwrap()).unwrap(), seen);
    }
}
