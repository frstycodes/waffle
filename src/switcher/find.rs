// What the switcher lists for what's typed: every kind of place at once, one kind behind its prefix, or, with
// nothing typed, where you've been and what's waiting.
use std::collections::HashSet;

use gpui_kit::{App, SharedString};

use super::{Line, Purpose, Row, Target};
use crate::{
    Waffle,
    discord::{Channel, ChannelKind, Guild, Relation, User},
    settings,
};

// With no prefix, at most this many of each kind; behind one, this many in all.
const PER_KIND: usize = 5;
const NARROWED: usize = 100;
// Rows an empty switcher gives the last places: fewer when anything follows them.
const PREVIOUS: usize = 7;
const PREVIOUS_BESIDE: usize = 3;
// The open server's own channels rank ahead of the same name elsewhere.
const HERE: f32 = 1.3;
// Discord's ids have at least this many digits.
const ID_LENGTH: usize = 15;

// What the first characters narrow the search to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Narrow {
    All,
    Users,
    // Everyone in any server you share, not only friends and this server.
    EveryUser,
    Text,
    Voice,
    Servers,
    Games,
}

pub(super) fn narrow(query: &str) -> (Narrow, &str) {
    let kinds = [("@@", Narrow::EveryUser), ("@", Narrow::Users), ("#", Narrow::Text), ("!", Narrow::Voice), ("*", Narrow::Servers), ("$", Narrow::Games)];
    kinds.into_iter().find_map(|(prefix, kind)| Some((kind, query.strip_prefix(prefix)?.trim()))).unwrap_or((Narrow::All, query))
}

// How well `name` fits `query` (both lowercase): the whole name, its start, a word's start, anywhere, then the
// letters in order. None when it doesn't.
fn fit(name: &str, query: &str) -> Option<f32> {
    if query.is_empty() || name == query {
        return Some(10.);
    }
    if name.trim_start_matches(|c: char| !c.is_alphanumeric()).starts_with(query) {
        return Some(7.);
    }
    if let Some(at) = name.find(query) {
        let word_start = |at: usize| name[..at].chars().next_back().is_none_or(|c| !c.is_alphanumeric());
        return Some(if name.match_indices(query).any(|(at, _)| word_start(at)) { 5. } else { 3. - at.min(20) as f32 / 40. });
    }
    // Letters in order, only for a query long enough to mean it, and the closer together the better.
    let mut letters = query.chars().filter(|c| !c.is_whitespace()).peekable();
    let (mut first, mut last, mut taken) = (None, 0, 0usize);
    for (i, c) in name.chars().enumerate() {
        if letters.next_if_eq(&c).is_some() {
            first.get_or_insert(i);
            (last, taken) = (i, taken + 1);
        }
    }
    let spread = last + 1 - first?;
    (letters.peek().is_none() && taken >= 3 && spread <= taken * 3).then_some(taken as f32 / spread as f32)
}

// As `fit`, where the words that don't fit the name may be its category's or server's: "general waffle".
fn fit_within(name: &str, around: &[&str], query: &str) -> Option<f32> {
    if let Some(score) = fit(name, query) {
        return Some(score);
    }
    let mut own = None;
    for word in query.split_whitespace() {
        match fit(name, word).filter(|s| *s >= 1.) {
            Some(score) => own = Some(own.unwrap_or(0f32).max(score)),
            None if around.iter().any(|a| a.contains(word)) => {}
            None => return None,
        }
    }
    own.map(|score| score * 0.6)
}

struct Found {
    row: Row,
    kind: usize,
    score: f32,
}

impl Waffle {
    pub(super) fn switcher_lines(&self, purpose: Purpose, cx: &App) -> Vec<Line> {
        let typed = self.switcher_input.read(cx).value();
        let typed = typed.trim();
        if matches!(purpose, Purpose::Favorite(_)) {
            return self.favorite_candidates(&typed.to_lowercase());
        }
        if typed.is_empty() {
            return self.switcher_home();
        }
        if let Some(target) = self.pasted_place(typed, cx) {
            return vec![Line::Row(target)];
        }
        let (kind, query) = narrow(typed);
        let games = self.switcher_games(kind, query);
        let query = query.to_lowercase();
        let here = self.guild();
        let mut found = Vec::new();
        if matches!(kind, Narrow::All | Narrow::Users | Narrow::EveryUser) {
            found.extend(self.find_users(&query, kind, cx));
        }
        if matches!(kind, Narrow::All | Narrow::Text | Narrow::Voice) {
            found.extend(self.find_channels(&query, kind));
        }
        if matches!(kind, Narrow::All | Narrow::Servers) {
            let elsewhere = self.guilds.iter().filter(|g| kind == Narrow::Servers || here.is_none_or(|h| h.id != g.id));
            found.extend(elsewhere.filter_map(|g| {
                let score = fit(&g.name.to_lowercase(), &query)? * self.places.boost(&g.id);
                let (unread, mentions) = self.guild_badge(g);
                Some(Found { row: Row { target: Target::Server(g.id.clone()), label: g.name.clone().into(), icon: g.icon.clone(), detail: None, place: Some("Server".into()), unread, mentions }, kind: 3, score })
            }));
        }
        if kind == Narrow::All {
            let pages = settings::pages().map(|page| (Target::Settings(page), page.label())).chain([(Target::Friends, "Friends")]);
            found.extend(pages.filter_map(|(target, label)| {
                let score = fit(&label.to_lowercase(), &query).filter(|s| *s >= 5.)?;
                let place = matches!(target, Target::Settings(_)).then(|| "Settings".into());
                Some(Found { row: Row { target, label: label.into(), icon: None, detail: None, place, unread: false, mentions: 0 }, kind: 4, score })
            }));
        }
        // A bare prefix lists its kind in order; anything typed ranks.
        if !query.is_empty() {
            found.sort_by(|a, b| b.score.total_cmp(&a.score).then_with(|| a.row.label.cmp(&b.row.label)));
        }
        let mut rows = keep(found, if kind == Narrow::All { PER_KIND } else { NARROWED });
        rows.extend(games);
        let head: Option<SharedString> = match kind {
            Narrow::All => None,
            Narrow::Users => Some(here.map_or_else(|| "Searching All Users".into(), |g| format!("Search friends and users in: {}", g.name).into())),
            Narrow::EveryUser => Some("Searching All Users".into()),
            Narrow::Text => Some("Searching Text Channels".into()),
            Narrow::Voice => Some("Searching Voice Channels".into()),
            Narrow::Servers => Some("Searching Servers".into()),
            Narrow::Games => Some("Searching Game Profiles".into()),
        };
        // The heading alone would read as a list with nothing in it.
        head.filter(|_| !rows.is_empty()).map(Line::Head).into_iter().chain(rows.drain(..).map(Line::Row)).collect()
    }

    // Every channel, thread and conversation that isn't a favorite yet.
    fn favorite_candidates(&self, query: &str) -> Vec<Line> {
        let query = query.trim_start_matches(['@', '#', '!']).trim();
        let mut found = self.find_channels(query, Narrow::All);
        found.extend(self.dms.iter().filter_map(|dm| {
            let user = dm.recipient.as_ref()?;
            let name = self.friend_name(user);
            let score = fit(&name.to_lowercase(), query)?;
            let row = Row { target: Target::Channel(None, Box::new(dm.clone())), ..self.user_row(user, name, Some(dm)) };
            Some(Found { row, kind: 0, score })
        }));
        found.retain(|f| matches!(&f.row.target, Target::Channel(_, c) if !self.is_favorite_channel(&c.id)));
        if !query.is_empty() {
            found.sort_by(|a, b| b.score.total_cmp(&a.score).then_with(|| a.row.label.cmp(&b.row.label)));
        }
        keep(found, NARROWED).into_iter().map(Line::Row).collect()
    }

    fn find_users(&self, query: &str, kind: Narrow, cx: &App) -> Vec<Found> {
        let members = self.members.read(cx);
        let shared = members.by_guild.iter().filter(|(guild, _)| kind == Narrow::EveryUser || self.guild_id.as_ref() == Some(*guild) || self.guild_id.is_none() && kind == Narrow::Users);
        let friends = self.relationships.iter().filter(|r| r.kind == Relation::Friend).map(|r| &r.user);
        let people = self.dms.iter().filter_map(|d| d.recipient.as_ref()).chain(friends).chain(shared.flat_map(|(_, m)| m.values()));
        let mut seen: HashSet<&str> = HashSet::from([self.my_id()]);
        people
            .filter(|u| seen.insert(u.id.as_str()))
            .filter_map(|user| {
                let name = self.friend_name(user);
                let score = [name, &user.name, &user.username].into_iter().chain(user.global_name.as_deref()).filter(|n| !n.is_empty()).filter_map(|n| fit(&n.to_lowercase(), query)).max_by(f32::total_cmp)?;
                Some((user, name, score))
            })
            .map(|(user, name, score)| {
                let dm = self.dms.iter().find(|d| d.recipient.as_ref().is_some_and(|r| r.id == user.id));
                let boost = dm.map_or(1., |d| self.places.boost(&d.id) * HERE);
                Found { row: self.user_row(user, name, dm), kind: 0, score: score * boost }
            })
            .collect()
    }

    fn user_row(&self, user: &User, name: &str, dm: Option<&Channel>) -> Row {
        let detail = (!user.username.is_empty() && user.username != name).then(|| crate::streamer_mode::username(&user.username).into_owned().into());
        let (unread, mentions) = dm.map_or((false, 0), |d| (self.unread(&d.id), self.mention_count(&d.id)));
        Row { target: Target::User(Box::new(user.clone())), label: crate::streamer_mode::display_name(name, &user.username).into_owned().into(), icon: None, detail, place: None, unread, mentions }
    }

    fn find_channels(&self, query: &str, kind: Narrow) -> Vec<Found> {
        let mut found = Vec::new();
        if kind == Narrow::All {
            for group in self.dms.iter().filter(|d| d.recipient.is_none()) {
                let people = group.recipients.iter().filter_map(|u| fit(&u.name.to_lowercase(), query)).max_by(f32::total_cmp).map(|s| s * 0.6);
                let score = fit(&group.name.to_lowercase(), query).into_iter().chain(people).max_by(f32::total_cmp);
                found.extend(score.map(|score| Found { row: self.channel_row(None, group), kind: 1, score: score * self.places.boost(&group.id) }));
            }
        }
        for guild in &self.guilds {
            let here = self.guild_id.as_ref() == Some(&guild.id);
            // A bare `#` or `!` lists the open server's; the rest would be a wall of every channel there is.
            if query.is_empty() && !here && self.guild().is_some() {
                continue;
            }
            let server = guild.name.to_lowercase();
            let threads = guild.threads.iter().filter(|t| t.thread.as_ref().is_some_and(|m| m.joined && !m.archived));
            let wanted = guild.channels.iter().chain(threads).filter(|c| match c.kind {
                ChannelKind::Text | ChannelKind::Forum | ChannelKind::Thread => kind != Narrow::Voice,
                ChannelKind::Voice => kind != Narrow::Text,
                _ => false,
            });
            let fits: Vec<(&Channel, f32)> = wanted
                .filter_map(|c| {
                    let parent = parent_of(guild, c).map(|p| p.name.to_lowercase()).unwrap_or_default();
                    let score = fit_within(&c.name.to_lowercase(), &[&parent, &server], query)?;
                    Some((c, score * self.places.boost(&c.id) * if here { HERE } else { 1. }))
                })
                .collect();
            let viewable: HashSet<&str> = guild.viewable(self.my_id(), fits.iter().map(|(c, _)| *c)).map(|c| c.id.as_str()).collect();
            found.extend(fits.iter().filter(|(c, _)| viewable.contains(c.id.as_str())).map(|(c, score)| Found { row: self.channel_row(Some(guild), c), kind: if c.kind == ChannelKind::Voice { 2 } else { 1 }, score: *score }));
        }
        found
    }

    fn channel_row(&self, guild: Option<&Guild>, channel: &Channel) -> Row {
        let settings = guild.and_then(|g| self.guild_settings.get(&g.id));
        let muted = settings.is_some_and(|s| s.channel_muted(&channel.id)) || channel.thread.as_ref().is_some_and(|t| t.muted);
        Row {
            target: Target::Channel(guild.map(|g| g.id.clone()), Box::new(channel.clone())),
            label: channel.name.clone().into(),
            icon: None,
            detail: guild.and_then(|g| parent_of(g, channel)).map(|p| p.name.clone().into()),
            place: guild.map(|g| g.name.clone().into()),
            unread: self.unread(&channel.id) && !muted,
            mentions: self.mention_count(&channel.id),
        }
    }

    // The row for a place by its channel id, wherever it is; None once it's gone or hidden from you.
    fn place_row(&self, id: &str) -> Option<Row> {
        let (guild, channel) = self.place_of(None, id)?;
        match (guild.and_then(|g| self.guilds.iter().find(|x| x.id == g)), &channel.recipient) {
            (Some(guild), _) => guild.can_view(self.my_id(), &channel).then(|| self.channel_row(Some(guild), &channel)),
            (None, Some(user)) => Some(self.user_row(user, self.friend_name(user), Some(&channel))),
            (None, None) => Some(self.channel_row(None, &channel)),
        }
    }

    // A pasted id or Discord link goes straight to its place.
    fn pasted_place(&self, text: &str, cx: &App) -> Option<Row> {
        use crate::link_preview::{DiscordLink, parse};
        // An address copied without its `https://` is one all the same.
        let url = if text.contains("://") { text.to_owned() } else { format!("https://{text}") };
        if let Some(link) = parse(&url) {
            let label = match &link {
                DiscordLink::Channel { channel, .. } => return self.place_row(channel).or_else(|| Some(link_row(url, "Go to link"))),
                DiscordLink::Message { .. } => "Go to message",
                DiscordLink::Invite(_) | DiscordLink::InviteEvent { .. } => "Open invite",
                _ => "Go to link",
            };
            return Some(link_row(url, label));
        }
        if text.len() < ID_LENGTH || !text.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let server = || self.guilds.iter().find(|g| g.id == text).map(|g| Row { target: Target::Server(g.id.clone()), label: g.name.clone().into(), icon: g.icon.clone(), detail: None, place: Some("Server".into()), unread: false, mentions: 0 });
        let user = || {
            let members = self.members.read(cx);
            let friends = self.relationships.iter().map(|r| &r.user);
            let user = friends.chain(self.dms.iter().filter_map(|d| d.recipient.as_ref())).find(|u| u.id == text).or_else(|| members.by_guild.values().find_map(|m| m.get(text)))?;
            Some(self.user_row(user, self.friend_name(user), None))
        };
        self.place_row(text).or_else(server).or_else(user)
    }

    // Nothing typed: the last places, then drafts, mentions and the open server's unread channels, each once.
    fn switcher_home(&self) -> Vec<Line> {
        let open = self.channel.as_ref().map(|c| c.id.as_str());
        let mut seen: HashSet<String> = open.map(str::to_owned).into_iter().collect();
        let previous: Vec<Row> = self.places.recent().filter(|id| Some(*id) != open).filter_map(|id| self.place_row(id)).take(PREVIOUS).collect();

        let sendable = |id: &str| match self.place_of(None, id) {
            Some((Some(guild), channel)) => self.guilds.iter().find(|g| g.id == guild).is_some_and(|g| g.can_send(self.my_id(), &channel)),
            Some((None, _)) => true,
            None => false,
        };
        let drafts: Vec<Row> = self.drafts.channels().into_iter().filter(|id| sendable(id) && seen.insert((*id).to_owned())).filter_map(|id| self.place_row(id)).collect();

        let mut waiting: Vec<(&String, u64)> = self.read_states.iter().filter(|(_, r)| r.mentions > 0).map(|(id, _)| (id, self.last_message.get(id).copied().unwrap_or(0))).collect();
        waiting.sort_by_key(|(_, last)| std::cmp::Reverse(*last));
        let mentions: Vec<Row> = waiting.into_iter().filter(|(id, _)| seen.insert((*id).clone())).filter_map(|(id, _)| self.place_row(id)).take(NARROWED).collect();

        let unread: Vec<Row> = self.guild().into_iter().flat_map(|guild| {
            let settings = self.guild_settings.get(&guild.id);
            let muted = move |id: &String| settings.is_some_and(|s| s.channel_muted(id));
            let threads = guild.threads.iter().filter(|t| t.thread.as_ref().is_some_and(|m| m.joined && !m.archived && !m.muted));
            let listed = guild.channels.iter().filter(|c| c.kind == ChannelKind::Text).chain(threads);
            guild.viewable(self.my_id(), listed).filter(move |c| self.unread(&c.id) && !muted(&c.id) && !c.parent_id.as_ref().is_some_and(muted)).map(move |c| self.channel_row(Some(guild), c))
        }).filter(|row| matches!(&row.target, Target::Channel(_, c) if !seen.contains(&c.id))).take(NARROWED).collect();

        let alone = drafts.is_empty() && mentions.is_empty() && unread.is_empty();
        let previous = previous.into_iter().take(if alone { PREVIOUS } else { PREVIOUS_BESIDE }).collect();
        let sections = [("Previous Channels", previous), ("Drafts", drafts), ("Mentions", mentions), ("Unread Channels", unread)];
        sections.into_iter().filter(|(_, rows)| !rows.is_empty()).flat_map(|(head, rows)| std::iter::once(Line::Head(head.into())).chain(rows.into_iter().map(Line::Row))).collect()
    }
}

fn link_row(url: String, label: &'static str) -> Row {
    let shown = url.trim_start_matches("https://").trim_start_matches("http://").to_owned();
    Row { target: Target::Link(url), label: label.into(), icon: None, detail: Some(shown.into()), place: None, unread: false, mentions: 0 }
}

// A channel's category, a thread's channel.
fn parent_of<'a>(guild: &'a Guild, channel: &Channel) -> Option<&'a Channel> {
    let id = channel.parent_id.as_ref()?;
    guild.channels.iter().find(|c| &c.id == id)
}

// The first `most` of each kind, in the order found.
fn keep(found: Vec<Found>, most: usize) -> Vec<Row> {
    let mut counts = [0; 5];
    let mut kept = Vec::new();
    for one in found {
        counts[one.kind] += 1;
        if counts[one.kind] <= most && kept.len() < NARROWED {
            kept.push(one.row);
        }
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefixes_narrow() {
        assert_eq!(narrow("@@wren"), (Narrow::EveryUser, "wren"));
        assert_eq!(narrow("@ wren"), (Narrow::Users, "wren"));
        assert_eq!(narrow("#"), (Narrow::Text, ""));
        assert_eq!(narrow("!lounge"), (Narrow::Voice, "lounge"));
        assert_eq!(narrow("*"), (Narrow::Servers, ""));
        assert_eq!(narrow("$ balatro"), (Narrow::Games, "balatro"));
        assert_eq!(narrow("wren #1"), (Narrow::All, "wren #1"));
    }

    #[test]
    fn closer_names_score_higher() {
        let ladder = ["general", "general-chat", "waffle-general", "degeneral", "g-e-n-e-r-a-l"].map(|name| fit(name, "general").expect("fits"));
        assert!(ladder.windows(2).all(|w| w[0] > w[1]), "{ladder:?}");
        assert_eq!(fit("👋-general", "gen"), Some(7.), "marks in front of a name don't count against it");
        assert_eq!(fit("lounge", "general"), None);
        assert_eq!(fit("great-big-endless-night", "gen"), None, "letters scattered too far");
    }

    #[test]
    fn other_words_may_name_the_category_or_server() {
        assert!(fit_within("general", &["town", "waffle hall"], "general waffle").is_some());
        assert_eq!(fit_within("general", &["town", "waffle hall"], "waffle"), None, "the name itself has to fit");
        assert_eq!(fit_within("general", &["town", "waffle hall"], "general pancake"), None);
    }
}
