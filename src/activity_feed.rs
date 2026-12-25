// The member list's Activity section: Discord's feed of what people played, watched and heard, fetched again
// when Discord says to, filtered the way Discord's member list filters it, and drawn as cards over the groups.
pub(crate) mod card;
mod header;
mod impressions;
mod popout;

use std::{collections::HashSet, time::Duration};

use gpui_kit::{AnyElement, Bounds, Context, Div, Pixels, SharedString, Task, Window, div, prelude::*, px};

use crate::{
    Waffle,
    discord::{Feed, FeedEntry, FeedKind, Guild, Status, VIEW_CHANNEL},
    ui,
};
use card::{Byline, Now};

// The section shows this many cards until its header's chevron unfolds it.
const SHOWN: usize = 3;
// The panel list's padding each side (`px_2`), which the cards span inside.
const LIST_INSET: f32 = 8.;
// Discord draws the section only in servers smaller than this, unless the server turned it on or off.
const LARGE_SERVER: u32 = 10_000;
// A forum's channel type, where Discord leaves the section out.
const FORUM: u8 = 15;
// Discord asks again when the last answer's `wait_ms_until_next_fetch` says to, retrying a failure four times
// from a minute, doubling. GAP: Discord's client also stops while idle 15 minutes; Waffle keeps no idle time,
// so only a window in the background pauses it.
const DEFAULT_WAIT: Duration = Duration::from_secs(10 * 60);
const MIN_WAIT: Duration = Duration::from_secs(60);
const RETRIES: u32 = 4;
const BACKGROUND_CHECK: Duration = Duration::from_secs(30);

#[derive(Default)]
pub(crate) struct ActivityFeed {
    pub(crate) entries: Vec<FeedEntry>,
    refresh_token: Option<String>,
    // Every card shows, not the first three.
    pub(crate) expanded: bool,
    // The "About Recent Activity" dialog is open.
    about: bool,
    poll: Option<Task<()>>,
    pub(crate) popout: Option<popout::OpenPopout>,
    // A popout about to open or close; replacing it cancels the last.
    popout_timer: Option<Task<()>>,
    impressions: impressions::Impressions,
    // Each entry's popout art (a game's cover) and the colour its hero takes from it, kept for the feed's entries.
    art: std::collections::HashMap<String, popout::Art>,
}

impl Waffle {
    // Asks for the feed now and keeps asking while the app runs; a new connection starts over.
    pub(crate) fn load_activity_feed(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        let account = crate::store::account();
        self.activity_feed.poll = Some(cx.spawn(async move |this, cx| {
            if let Some(account) = account {
                let seen = cx.background_executor().spawn(async move { impressions::Impressions::load(&account) }).await;
                if this.update(cx, |this, _| this.activity_feed.impressions = seen).is_err() {
                    return;
                }
            }
            let mut failures = 0;
            loop {
                let Ok((active, token)) = this.update(cx, |this, _| (this.window_active, this.activity_feed.refresh_token.clone())) else { return };
                if !active {
                    cx.background_executor().timer(BACKGROUND_CHECK).await;
                    continue;
                }
                let wait = match client.activity_feed(token.as_deref()).await {
                    Ok(feed) => {
                        failures = 0;
                        let wait = feed.wait_ms.map_or(DEFAULT_WAIT, Duration::from_millis);
                        if this.update(cx, |this, cx| this.set_activity_feed(feed, cx)).is_err() {
                            return;
                        }
                        wait
                    }
                    Err(_) if failures < RETRIES => {
                        failures += 1;
                        MIN_WAIT * 2u32.pow(failures - 1)
                    }
                    Err(_) => return,
                };
                cx.background_executor().timer(wait.max(MIN_WAIT)).await;
            }
        }));
    }

    fn set_activity_feed(&mut self, feed: Feed, cx: &mut Context<Self>) {
        self.activity_feed.refresh_token = feed.refresh_token;
        if self.activity_feed.entries == feed.entries {
            return;
        }
        let replying = self.activity_feed.popout.as_ref().filter(|p| p.replying()).map(|p| p.entry_id.clone());
        let kept = replying.and_then(|id| self.activity_feed.entries.iter().find(|e| e.id == id)).filter(|e| !feed.entries.iter().any(|n| n.id == e.id)).cloned();
        self.activity_feed.entries = feed.entries;
        // The entry being answered stays until its popout closes.
        self.activity_feed.entries.extend(kept);
        let gone = self.activity_feed.popout.as_ref().is_some_and(|p| !self.activity_feed.entries.iter().any(|e| e.id == p.entry_id));
        if gone {
            self.dismiss_feed_popout(cx);
        }
        let entries = &self.activity_feed.entries;
        self.activity_feed.art.retain(|id, _| entries.iter().any(|e| &e.id == id));
        self.request_feed_authors(cx);
        self.redraw(crate::part::Column::Panel, cx);
    }

    // Asks the open server for each author not known to be a member yet, as Discord does; a non-member's
    // card never shows.
    pub(crate) fn request_feed_authors(&mut self, cx: &mut Context<Self>) {
        let authors: HashSet<String> = self.activity_feed.entries.iter().map(|e| e.author_id.clone()).collect();
        self.request_missing_roles(authors.into_iter().collect(), cx);
    }

    // The entries Discord's member list shows for the open channel, in the feed's order: by members who can see
    // the channel, not expired, not first shown over three days ago unless live, not live from someone now offline, with nobody whose DMs you muted, and a
    // listening session only while its author still listens.
    pub(crate) fn guild_activity<'a>(&'a self, cx: &gpui_kit::App) -> Vec<&'a FeedEntry> {
        let (Some(guild), Some(channel)) = (self.guild(), self.channel.as_ref()) else { return Vec::new() };
        if !feed_enabled(guild) || channel.raw_type == FORUM {
            return Vec::new();
        }
        let Some(members) = self.members.read(cx).roles.get(&guild.id) else { return Vec::new() };
        let known = self.members.read(cx).by_guild.get(&guild.id);
        let presences = self.presences.read(cx);
        let now = chrono::Utc::now().timestamp_millis();
        let muted = self.muted_dm_people();
        let capped = self.activity_feed.impressions.capped(now);
        self.activity_feed
            .entries
            .iter()
            .filter(|e| {
                let Some(roles) = members.get(&e.author_id).filter(|_| known.is_some_and(|k| k.contains_key(&e.author_id))) else { return false };
                let presence = presences.get(&e.author_id);
                let offline = presence.is_none_or(|p| p.status == Status::Offline);
                let listening = e.kind != FeedKind::ListenedSession || card::matching(e, presence.map(|p| p.activities.as_slice()).unwrap_or_default()).is_some();
                !e.expired(now)
                    && (e.traits.live || !capped.contains(e.id.as_str()))
                    && guild.channel_permissions_with(&e.author_id, roles, channel) & VIEW_CHANNEL != 0
                    && !(e.traits.live && offline)
                    && !e.participants.iter().any(|p| muted.contains(p.as_str()))
                    && listening
            })
            .collect()
    }

    // The people whose 1:1 DMs are muted.
    fn muted_dm_people(&self) -> HashSet<&str> {
        let Some(settings) = self.guild_settings.get("@me") else { return HashSet::new() };
        self.dms.iter().filter(|dm| settings.channel_muted(&dm.id)).filter_map(|dm| dm.recipient.as_ref().map(|u| u.id.as_str())).collect()
    }

    // "Activity · N" over the member groups, then three cards, and past three a button that shows the rest.
    pub(crate) fn activity_section(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        let entries: Vec<FeedEntry> = self.guild_activity(cx).into_iter().cloned().collect();
        if entries.is_empty() {
            return None;
        }
        let count = entries.len();
        let head = self.activity_head(count, cx);
        if self.activity_feed.impressions.hidden() {
            return Some(ui::col().child(head));
        }
        let shown = if self.activity_feed.expanded { count } else { SHOWN };
        let now = chrono::Utc::now().timestamp_millis();
        let cards: Vec<AnyElement> = entries.iter().take(shown).filter_map(|entry| self.feed_card(entry, now, window, cx)).collect();
        self.activity_feed.impressions.record(entries.iter().take(shown).map(|e| e.id.as_str()), now);
        // One gap between the head and the cards and between the cards.
        Some(ui::col().gap_2().child(head).children(cards))
    }

    fn feed_card(&self, entry: &FeedEntry, now: i64, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let guild = self.guild()?;
        let author = self.feed_author(entry, cx)?;
        let known = self.members.read(cx).by_guild.get(&guild.id);
        let dark = gpui_kit::component::ActiveTheme::theme(&**cx).is_dark();
        let (ink, _) = crate::chat::role_marks(self.prefs.role_style, self.role_color(Some(&guild.id), &entry.author_id, None, dark, cx));
        let people = entry.participants.iter().filter_map(|id| known.and_then(|k| k.get(id)));
        let faces = people.clone().map(|u| ui::Avatar::new(u.avatar.clone(), ui::AVATAR_XS).into_any_element()).collect();
        let others = people.skip(1).map(|u| u.name.clone()).collect();
        let byline = Byline { name: author.user.name.clone(), ink, faces, others };
        let id = SharedString::from(format!("activity-{}", entry.id));
        let voice = author.voice.map(|(channel, live)| (channel.name.clone(), live));
        let open = self.activity_feed.popout.as_ref().is_some_and(|p| p.entry_id == entry.id);
        let profile = self.profile_card.as_ref().is_some_and(|p| !p.panel && p.user.id == entry.author_id);
        // Where the card was painted, which its popout opens beside.
        let bounds = window.use_keyed_state(SharedString::from(format!("activity-bounds-{}", entry.id)), cx, |_, _| Bounds::<Pixels>::default());
        let (hover_bounds, click_bounds, record) = (bounds.clone(), bounds.clone(), bounds);
        let (hover_id, click_id) = (entry.id.clone(), entry.id.clone());
        let card = card::feed_card(id, entry, byline, &Now { activity: author.activity.as_ref(), voice, at: now }, author.art.clone(), window, cx)?
            .width(px(self.panel_width - 2. * LIST_INSET))
            .selected(open || profile)
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                let at = *hover_bounds.read(cx);
                this.hover_feed_card(hover_id.clone(), at, *hovered, cx);
            }))
            .on_click(cx.listener(move |this, _: &gpui_kit::ClickEvent, _, cx| {
                let at = *click_bounds.read(cx);
                this.click_feed_card(click_id.clone(), at, cx);
            }));
        let measure = gpui_kit::canvas(move |at, _, cx| record.update(cx, |b, _| *b = at), |_, _, _, _| {}).absolute().top_0().left_0().size_full();
        Some(div().relative().child(card).child(measure).into_any_element())
    }
}

// Discord's rule: on where the server turned it on, off where it turned it off, else only under 10,000 members.
// Not verified: the feature names are read from Discord's client, not seen on a live server.
pub(crate) fn feed_enabled(guild: &Guild) -> bool {
    if guild.has_feature("ACTIVITY_FEED_ENABLED_BY_USER") {
        return true;
    }
    !guild.has_feature("ACTIVITY_FEED_DISABLED_BY_USER") && guild.member_count > 0 && guild.member_count < LARGE_SERVER
}

// A server's features with the feed turned on or off by hand.
pub(crate) fn feed_features(features: &[String], on: bool) -> Vec<String> {
    let mut features: Vec<String> = features.iter().filter(|f| !matches!(f.as_str(), "ACTIVITY_FEED_ENABLED_BY_USER" | "ACTIVITY_FEED_DISABLED_BY_USER")).cloned().collect();
    features.push(if on { "ACTIVITY_FEED_ENABLED_BY_USER" } else { "ACTIVITY_FEED_DISABLED_BY_USER" }.into());
    features
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn large_servers_hide_the_feed_unless_they_turned_it_on() {
        let guild = |count, features: &[&str]| Guild { member_count: count, features: features.iter().map(|f| f.to_string()).collect(), ..Default::default() };
        assert!(feed_enabled(&guild(120, &[])));
        assert!(!feed_enabled(&guild(12_000, &[])));
        assert!(feed_enabled(&guild(12_000, &["ACTIVITY_FEED_ENABLED_BY_USER"])));
        assert!(!feed_enabled(&guild(120, &["ACTIVITY_FEED_DISABLED_BY_USER"])));
        let off = feed_features(&["COMMUNITY".into(), "ACTIVITY_FEED_ENABLED_BY_USER".into()], false);
        assert_eq!(off, ["COMMUNITY", "ACTIVITY_FEED_DISABLED_BY_USER"]);
    }
}
