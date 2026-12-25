//! What the composer offers for the word at the caret: people, roles and everyone after `@`, channels after
//! `#`, emoji and stickers after `:`.
use std::ops::Range;

use gpui_kit::{App, Context, Entity, SharedString, Window};

use super::times;
use crate::{
    ComposerState, InlineToken, Waffle,
    completion::{complete_mention, complete_text},
    composer_emoji,
    discord::{Channel, ChannelKind, Emoji, Guild, ListItem, Mark, Role, Status, Sticker, User, perm},
    icons::Glyph,
    settings::proto::picks::Pick,
};

const PEOPLE_MAX: usize = 10;
// A channel list scrolls, so this only bounds what one redraw builds.
const CHANNELS_MAX: usize = 50;
const STICKERS_MAX: usize = 4;
// How many of the locked emoji the Nitro row shows.
const UPSELL_FACES: usize = 3;
// The pause after a keystroke before the server is asked for members it hasn't sent.
const ASK_AFTER: std::time::Duration = std::time::Duration::from_millis(200);

/// A server and the name asked of it.
pub(crate) type Asked = (String, String);

#[derive(Clone)]
pub(crate) struct Suggestion {
    pub label: String,
    pub insert: String,
    // The wire form substituted on send: `<@id>`, `<#id>` or `<:name:id>`.
    pub wire: String,
    pub lead: SuggestLead,
    // A muted note at the row's end: a username, a channel's category, the server a custom emoji comes from.
    pub detail: Option<String>,
    // A role's own colour, on its name.
    pub color: Option<u32>,
}

#[derive(Clone)]
pub(crate) enum SuggestLead {
    Person(String, Mark),
    Role(Option<String>),
    Channel(Box<Channel>),
    Sticker(Sticker),
    Emoji(Emoji),
    // A glyph of its own: a built-in command, @everyone, a server's page.
    Command(Glyph),
    // One of an app's commands, by its place in the index.
    AppCommand(Box<crate::app_commands::App>, usize),
    // The emoji you can't send without Nitro, as one row after the others; it can't be chosen.
    Upsell(Vec<Emoji>),
}

#[derive(Clone)]
pub(crate) struct Autocomplete {
    // The word being finished: where it is in the text, and the word itself.
    pub range: Range<usize>,
    pub token: String,
    pub items: Vec<Suggestion>,
    // Each group's first row and its heading.
    pub headings: Vec<(usize, SharedString)>, // lint-allow(unbounded-growth): a couple per list, made anew with it
    pub selected: usize,
    // Offered beside a message that's fine as it is: Enter sends it until a row is chosen.
    pub optional: bool,
}

impl Autocomplete {
    pub(crate) fn new(range: Range<usize>, token: &str) -> Self {
        Self { range, token: token.to_owned(), items: Vec::new(), headings: Vec::new(), selected: 0, optional: false }
    }

    // A group with nothing in it draws no heading.
    pub(crate) fn group(&mut self, heading: String, items: Vec<Suggestion>) {
        if !items.is_empty() {
            self.headings.push((self.items.len(), heading.into()));
            self.items.extend(items);
        }
    }

    /// Moves the highlight, round the ends.
    pub(crate) fn step(&mut self, delta: isize) {
        if std::mem::take(&mut self.optional) {
            self.selected = if delta < 0 { self.chooseable().saturating_sub(1) } else { 0 };
            return;
        }
        self.selected = (self.selected as isize + delta).rem_euclid(self.chooseable().max(1) as isize) as usize;
    }

    /// The highlighted row's place in the scrolled list, whose headings are rows of their own; the first row shows
    /// its heading too.
    pub(crate) fn scroll_row(&self) -> usize {
        match self.selected {
            0 => 0,
            row => row + self.headings.iter().filter(|(at, _)| *at <= row).count(),
        }
    }

    fn reacting(&self) -> bool {
        self.token.starts_with("+:")
    }

    pub(crate) fn any(self) -> Option<Self> {
        (!self.items.is_empty()).then_some(self)
    }
}

/// The word the caret is in: from the space before it to the space after it.
pub(crate) fn word_at(text: &str, caret: usize) -> Range<usize> {
    let caret = caret.min(text.len());
    if !text.is_char_boundary(caret) {
        return caret..caret;
    }
    let start = text[..caret].rfind(char::is_whitespace).map_or(0, |i| i + text[i..].chars().next().map_or(1, char::len_utf8));
    let end = text[caret..].find(char::is_whitespace).map_or(text.len(), |i| caret + i);
    start..end
}

// How well `names` answer `query`: 0 starts with it, 1 has a word that does, 2 holds it, None doesn't.
fn fit(query: &str, names: &[&str]) -> Option<u8> {
    names
        .iter()
        .filter_map(|name| {
            let name = name.to_lowercase();
            let at = name.find(query)?;
            Some(match at {
                0 => 0,
                at if name[..at].ends_with(|c: char| !c.is_alphanumeric()) => 1,
                _ => 2,
            })
        })
        .min()
}

// What someone is found by: their name here, their account's own under a nickname, and their username.
fn names(user: &User) -> [&str; 3] {
    [&user.name, user.global_name.as_deref().unwrap_or_default(), &user.username]
}

// The best `max` of `all`, ones that fit equally well in the order given.
fn best<T>(all: impl IntoIterator<Item = T>, max: usize, fit: impl Fn(&T) -> Option<u8>) -> Vec<T> {
    let mut found: Vec<(u8, T)> = all.into_iter().filter_map(|item| Some((fit(&item)?, item))).collect();
    found.sort_by_key(|(rank, _)| *rank);
    found.truncate(max);
    found.into_iter().map(|(_, item)| item).collect()
}

fn heading(query: &str, all: &str, matching: &str, token: &str) -> String {
    if query.is_empty() { all.to_owned() } else { format!("{matching} matching {token}") }
}

// The roles you may ping: the mentionable ones, or every one with Mention Everyone. Highest first.
fn role_rows(guild: &Guild, query: &str, all: bool, max: usize) -> Vec<Suggestion> {
    let mut roles: Vec<&Role> = guild.roles.iter().filter(|r| r.id != guild.id && (all || r.mentionable)).collect();
    roles.sort_by_key(|r| std::cmp::Reverse(r.position));
    best(roles, max, |r| fit(query, &[&r.name]))
        .into_iter()
        .map(|r| Suggestion {
            label: format!("@{}", r.name),
            insert: format!("@{}", r.name),
            wire: format!("<@&{}>", r.id),
            lead: SuggestLead::Role(r.icon.clone()),
            detail: None,
            color: Some(r.color).filter(|c| *c != 0),
        })
        .collect()
}

fn everyone_rows(query: &str) -> Vec<Suggestion> {
    [("everyone", "Notify everyone who has permission to view this channel."), ("here", "Notify everyone online who has permission to view this channel.")]
        .into_iter()
        .filter(|(name, _)| name.starts_with(query))
        .map(|(name, why)| Suggestion { label: format!("@{name}"), insert: format!("@{name}"), wire: format!("@{name}"), lead: SuggestLead::Command(Glyph::Megaphone), detail: Some(why.into()), color: None })
        .collect()
}

// Discord's page links, which a community server's `#` list leads with.
fn page_rows(guild: &Guild, query: &str) -> Vec<Suggestion> {
    let guide = guild.has_feature("GUILD_SERVER_GUIDE").then_some(("Server Guide", "guide", Glyph::Compass));
    let onboards = guild.has_feature("GUILD_ONBOARDING");
    let more = [("Browse Channels", "browse", Glyph::Hashtag), ("Channels & Roles", "customize", Glyph::Settings)].into_iter().filter(|_| onboards);
    guide
        .into_iter()
        .chain(more)
        .filter(|(name, ..)| fit(query, &[name]).is_some())
        .map(|(name, id, glyph)| Suggestion { label: name.into(), insert: format!("#{name}"), wire: format!("<id:{id}>"), lead: SuggestLead::Command(glyph), detail: None, color: None })
        .collect()
}

fn channel_rows(guild: &Guild, me: &str, query: &str, voice: bool) -> Vec<Suggestion> {
    let takes = |c: &Channel| match voice {
        true => c.kind == ChannelKind::Voice,
        false => matches!(c.kind, ChannelKind::Text | ChannelKind::Voice | ChannelKind::Forum | ChannelKind::Thread),
    };
    // Only channels you can see: the names of the others are private.
    let seen = guild.viewable(me, guild.channels.iter().chain(&guild.threads)).filter(|c| takes(c));
    best(seen, CHANNELS_MAX, |c| fit(query, &[&c.name]))
        .into_iter()
        .map(|c| {
            let parent = c.parent_id.as_ref().and_then(|id| guild.channels.iter().find(|p| p.id == *id));
            Suggestion { label: c.name.clone(), insert: format!("#{}", c.name), wire: format!("<#{}>", c.id), lead: SuggestLead::Channel(Box::new(c.clone())), detail: parent.map(|p| p.name.clone()), color: None }
        })
        .collect()
}

pub(crate) fn emoji_wire(emoji: &Emoji) -> String {
    match &emoji.id {
        Some(id) => format!("<{}:{}:{id}>", if emoji.animated { "a" } else { "" }, emoji.name),
        None => emoji.name.clone(),
    }
}

/// Puts an emoji over `range` with a space after it: the character, or a custom one's chip, which goes out as its
/// `<:name:id>`.
pub(crate) fn insert_emoji(state: &mut ComposerState, range: Range<usize>, emoji: &Emoji, window: &mut Window, cx: &mut Context<ComposerState>) {
    match emoji.id.is_some() {
        true => complete_mention(state, range, InlineToken::new(emoji_wire(emoji), format!(":{}:", emoji.name)), window, cx),
        false => complete_text(state, range, &emoji.name, window, cx),
    }
}

// People come first: a time is offered where nobody's name fits.
fn suggest_time(text: &str, caret: usize) -> Option<Autocomplete> {
    let now = chrono::Local::now();
    let (start, phrase) = times::phrase_at(text, caret)?;
    let at = times::moment(phrase, now)?;
    let mut auto = Autocomplete::new(start..caret, &text[start..caret]);
    let named = phrase.eq_ignore_ascii_case("time");
    auto.group(if named { "Time formats".into() } else { format!("Time formats for {phrase}") }, times::rows(at, now));
    auto.any()
}

impl Waffle {
    /// Suggestions for `text` with the caret at its end.
    pub(crate) fn suggest(&self, text: &str, cx: &App) -> Option<Autocomplete> {
        self.suggest_at(text, text.len(), cx)
    }

    pub(crate) fn suggest_at(&self, text: &str, caret: usize, cx: &App) -> Option<Autocomplete> {
        let range = word_at(text, caret);
        let word = &text[range.clone()];
        let auto = Autocomplete::new(range.clone(), word);
        // `+:smile:` alone in the box reacts to the newest message.
        let reacting = range.start == 0 && word.starts_with("+:") && range.end == text.len();
        if let Some(query) = composer_emoji::emoji_query(if reacting { &word[1..] } else { word }) {
            return self.suggest_emoji(auto, query, reacting);
        }
        match word.chars().next()? {
            '@' => self.suggest_people(auto, &word[1..].to_lowercase(), cx).or_else(|| suggest_time(text, caret)),
            '#' => self.suggest_channels(auto, &word[1..].to_lowercase()),
            _ => suggest_time(text, caret),
        }
    }

    fn suggest_emoji(&self, mut auto: Autocomplete, query: &str, reacting: bool) -> Option<Autocomplete> {
        let token = auto.token.clone();
        let emoji = self.emoji_suggestions(query).into_iter().map(|m| Suggestion { label: format!(":{}:", m.name), insert: emoji_wire(&m.emoji), wire: emoji_wire(&m.emoji), lead: SuggestLead::Emoji(m.emoji), detail: m.server, color: None }).collect();
        if reacting {
            auto.group(format!("Add reaction {token}"), emoji);
            return auto.any();
        }
        auto.group(format!("Emoji matching {token}"), emoji);
        let stickers = self.sticker_suggestions(query).into_iter().map(|s| Suggestion { label: s.name.clone(), insert: String::new(), wire: String::new(), lead: SuggestLead::Sticker(s), detail: None, color: None }).collect();
        auto.group(format!("Stickers matching {query}"), stickers);
        let locked = self.locked_emoji(query);
        // The Nitro row only follows what you can pick: Enter would otherwise have nothing to take.
        if !auto.items.is_empty() && !locked.is_empty() {
            auto.items.push(Suggestion { label: format!("Get {} more matching emoji with Nitro", locked.len()), insert: String::new(), wire: String::new(), lead: SuggestLead::Upsell(locked.into_iter().take(UPSELL_FACES).collect()), detail: None, color: None });
        }
        auto.any()
    }

    // The stickers you can send here whose name or tags hold `query`.
    fn sticker_suggestions(&self, query: &str) -> Vec<Sticker> {
        if self.account_settings.pick(Pick::StickerSuggestions) == 0 {
            return Vec::new();
        }
        let query = query.to_lowercase();
        let ready = self.sticker_usable_here();
        // This server's first, so its own win a tie.
        let here = self.guild_id.as_deref();
        let (own, others): (Vec<&Guild>, Vec<&Guild>) = self.guilds.iter().partition(|g| Some(g.id.as_str()) == here);
        let packs = self.sticker_packs.iter().flatten().flatten().flat_map(|p| &p.stickers);
        let all = own.into_iter().chain(others).flat_map(|g| &g.stickers).chain(packs).filter(|s| ready(s));
        best(all, STICKERS_MAX, |s| fit(&query, &[&s.name, &s.tags])).into_iter().cloned().collect()
    }

    // Up to ten people, the roles that fit in what's left of the ten, then @everyone and @here.
    fn suggest_people(&self, mut auto: Autocomplete, query: &str, cx: &App) -> Option<Autocomplete> {
        let token = auto.token.clone();
        let mut people = self.mention_candidates(cx);
        if let Some(known) = self.guild_id.as_ref().filter(|_| !query.is_empty()).and_then(|g| self.members.read(cx).by_guild.get(g)) {
            let listed: std::collections::HashSet<&str> = people.iter().map(|u| u.id.as_str()).collect();
            let mut others: Vec<User> = known.values().filter(|u| !listed.contains(u.id.as_str()) && fit(query, &names(u)).is_some()).cloned().collect();
            others.sort_by(|a, b| a.name.cmp(&b.name));
            people.extend(others);
        }
        let presences = self.presences.read(cx);
        let people: Vec<Suggestion> = best(people, PEOPLE_MAX, |u| fit(query, &names(u)))
            .into_iter()
            .map(|u| Suggestion {
                label: u.name.clone(),
                insert: format!("@{}", u.name),
                wire: format!("<@{}>", u.id),
                lead: SuggestLead::Person(u.avatar, presences.get(&u.id).map_or(Mark::Status(Status::Offline), |p| p.mark())),
                detail: Some(u.username).filter(|n| !n.is_empty() && *n != u.name).map(|n| crate::streamer_mode::username(&n).into_owned()),
                color: None,
            })
            .collect();
        let left = PEOPLE_MAX - people.len();
        auto.group(heading(query, "Members", "Members", &token), people);
        if let (Some(guild), Some(channel)) = (self.guild(), self.compose_channel()) {
            let everyone = self.can_in(&channel.id, perm::MENTION_EVERYONE);
            auto.group(heading(query, "Roles", "Roles", &token), role_rows(guild, query, everyone, left));
            if everyone {
                auto.group(heading(query, "Options", "Options", &token), everyone_rows(query));
            }
        }
        auto.any()
    }

    fn suggest_channels(&self, mut auto: Autocomplete, query: &str) -> Option<Autocomplete> {
        let guild = self.guild()?;
        let token = auto.token.clone();
        if let Some(query) = query.strip_prefix('!') {
            auto.group(heading(query, "Voice Channels", "Voice channels", &token), channel_rows(guild, self.my_id(), query, true));
            return auto.any();
        }
        let rows = page_rows(guild, query).into_iter().chain(channel_rows(guild, self.my_id(), query, false)).collect();
        auto.group(heading(query, "Text Channels", "Text channels", &token), rows);
        auto.any()
    }

    /// What `input` offers at its caret; none beside a mention chip, whose text only looks like a query.
    pub(crate) fn suggest_in(&self, input: &Entity<ComposerState>, cx: &App) -> Option<Autocomplete> {
        let state = input.read(cx);
        let (text, caret) = (state.value(), state.cursor());
        let word = word_at(&text, caret);
        let chipped = state.tokens().iter().any(|t| t.range().start < word.end && word.start < t.range().end);
        (!chipped).then(|| self.suggest_at(&text, caret, cx)).flatten()
    }

    /// Puts row `row` of `auto` into `input` where its word was.
    pub(crate) fn take_completion(&mut self, input: &Entity<ComposerState>, auto: &Autocomplete, row: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pick) = auto.items.get(row) else { return };
        let range = auto.range.clone();
        match &pick.lead {
            SuggestLead::Upsell(_) => {}
            SuggestLead::AppCommand(_, command) => self.pick_command(*command, window, cx),
            // A sticker goes out on its own at once, as Discord's; the word that found it goes away.
            SuggestLead::Sticker(sticker) => {
                let sticker = sticker.clone();
                input.update(cx, |state, cx| {
                    state.set_selected_range(range, cx);
                    state.replace("", window, cx);
                });
                self.send_sticker(sticker, cx);
            }
            // `+:x` finishes as `+:name:`, which Enter reacts with.
            SuggestLead::Emoji(emoji) if auto.reacting() => {
                let emoji = emoji.clone();
                input.update(cx, |state, cx| state.set_value("", window, cx));
                self.react_to_newest(emoji, cx);
            }
            SuggestLead::Emoji(emoji) => {
                let emoji = emoji.clone();
                input.update(cx, |state, cx| insert_emoji(state, range, &emoji, window, cx));
            }
            _ => {
                let chip = InlineToken::new(pick.wire.clone(), pick.insert.clone());
                input.update(cx, |state, cx| complete_mention(state, range, chip, window, cx));
            }
        }
    }

    /// The caret left the word being finished, without typing.
    pub(crate) fn leave_suggestions(&mut self, cx: &mut Context<Self>) {
        let caret = self.composer.read(cx).cursor();
        if self.autocomplete.as_ref().is_some_and(|a| caret < a.range.start || caret > a.range.end) {
            self.autocomplete = None;
            self.redraw_main(cx);
        }
    }

    /// Asks the server for members the typed name might be, once per name; they answer as a member chunk.
    pub(crate) fn ask_members(&mut self, cx: &mut Context<Self>) {
        let Some(guild_id) = self.guild_id.clone() else { return };
        let query = |this: &Self, cx: &App| {
            let state = this.composer.read(cx);
            let text = state.value();
            let word = &text[word_at(&text, state.cursor())];
            word.strip_prefix('@').filter(|q| !q.is_empty()).map(str::to_lowercase)
        };
        let Some(asked) = query(self, cx) else { return };
        if self.client.is_none() || self.desk.asked.contains(&(guild_id.clone(), asked.clone())) {
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(ASK_AFTER).await;
            this.update(cx, |this, cx| {
                // Typed on since: the later keystroke asks.
                if query(this, cx).as_ref() != Some(&asked) || !this.desk.asked.insert((guild_id.clone(), asked.clone())) {
                    return;
                }
                if let Some(client) = &this.client {
                    client.search_members(&guild_id, &asked, PEOPLE_MAX as u32);
                }
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): one short timer, then it ends
    }

    /// Members the server just sent join the list that's open.
    pub(crate) fn members_arrived(&mut self, cx: &mut Context<Self>) {
        if self.autocomplete.as_ref().is_some_and(|a| a.token.starts_with('@')) || (self.autocomplete.is_none() && !self.desk.asked.is_empty() && !self.command_picker.is_open() && !self.command_typed(cx)) {
            let selected = self.autocomplete.as_ref().map_or(0, |a| a.selected);
            self.autocomplete = self.suggest_in(&self.composer, cx);
            if let Some(auto) = &mut self.autocomplete {
                auto.selected = selected.min(auto.chooseable().saturating_sub(1));
            }
            self.redraw_main(cx);
        }
    }

    // Who `@` offers: in a DM or group DM only its own people, in a server everyone known there; you last.
    pub(crate) fn mention_candidates(&self, cx: &App) -> Vec<User> {
        let me = self.me.as_ref().map(|m| m.id.as_str());
        match self.compose_channel().filter(|_| self.guild_id.is_none()) {
            Some(dm) => crate::mention_order(dm.recipients.iter().cloned().chain(dm.recipient.clone()).chain(self.me.clone()), me),
            None => {
                let members = self.guild_id.as_ref().and_then(|g| self.members.read(cx).lists.get(g)).into_iter().flatten().filter_map(|i| match i {
                    ListItem::Member(m) => Some(m.user.clone()),
                    ListItem::Group { .. } => None,
                });
                let authors = self.compose_channel().and_then(|c| self.feeds.get(&c.id)).into_iter().flat_map(|f| f.messages.iter().rev().map(|m| m.author.clone()));
                crate::mention_order(members.chain(authors), me)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_word_at_the_caret_runs_to_the_spaces_around_it() {
        let text = "hey @fe later";
        assert_eq!(&text[word_at(text, 7)], "@fe");
        assert_eq!(&text[word_at(text, 5)], "@fe");
        assert_eq!(&text[word_at(text, 2)], "hey");
        assert_eq!(&text[word_at(text, text.len())], "later");
        assert_eq!(word_at("", 0), 0..0);
        assert_eq!(&"é @x"[word_at("é @x", 5)], "@x");
    }

    #[test]
    fn a_name_that_starts_with_the_query_beats_one_that_holds_it() {
        let names = best(["Diana", "ana", "Big Ana", "Bob"], 10, |n| fit("ana", &[n]));
        assert_eq!(names, ["ana", "Big Ana", "Diana"]);
        assert_eq!(fit("", &["x"]), Some(0));
    }

    #[test]
    fn roles_offer_the_mentionable_ones_unless_you_may_ping_all() {
        let role = |id: &str, position: i64, mentionable: bool| Role { id: id.into(), name: format!("{id} crew"), position, mentionable, ..Default::default() };
        let guild = Guild { id: "g".into(), roles: vec![role("g", 0, true), role("a", 1, true), role("b", 2, false)], ..Default::default() };
        let wires = |all| role_rows(&guild, "crew", all, 10).into_iter().map(|r| r.wire).collect::<Vec<_>>();
        assert_eq!(wires(false), ["<@&a>"]);
        assert_eq!(wires(true), ["<@&b>", "<@&a>"], "highest first, never @everyone's own role");
        assert_eq!(role_rows(&guild, "crew", true, 1).len(), 1);
        assert_eq!(everyone_rows("he").len(), 1);
        assert_eq!(everyone_rows("").len(), 2);
    }

    #[test]
    fn a_nickname_hides_no_other_name() {
        let user = User { name: "Chef".into(), global_name: Some("Marigold".into()), username: "mg_77".into(), ..Default::default() };
        for query in ["chef", "mari", "mg_"] {
            assert_eq!(fit(query, &names(&user)), Some(0), "{query}");
        }
        assert_eq!(fit("bob", &names(&user)), None);
    }

    #[test]
    fn a_community_servers_pages_lead_from_the_first_key() {
        let guild = Guild { features: vec!["GUILD_ONBOARDING".into(), "GUILD_SERVER_GUIDE".into()], ..Default::default() };
        let labels = |query: &str| page_rows(&guild, query).into_iter().map(|r| r.label).collect::<Vec<_>>();
        assert_eq!(labels(""), ["Server Guide", "Browse Channels", "Channels & Roles"]);
        assert_eq!(labels("bro"), ["Browse Channels"]);
        assert!(page_rows(&Guild::default(), "").is_empty());
    }

    #[test]
    fn groups_with_nothing_in_them_have_no_heading() {
        let mut auto = Autocomplete::new(0..1, "@");
        auto.group("Members".into(), Vec::new());
        auto.group("Options".into(), everyone_rows(""));
        assert_eq!(auto.headings, [(0, SharedString::from("Options"))]);
    }
}
