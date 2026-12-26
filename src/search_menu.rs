// The header search's popover (design/overlays.html#search): with the field focused and empty it offers
// the filters, each with its syntax, and your history; typing a filter's word opens its values (people,
// channels, kinds of attachment, a calendar for dates). A pick becomes an atomic token in the field whose
// text is the filter's syntax with an id, so Enter parses picked and typed filters alike.
use std::collections::HashMap;

use chrono::{Datelike, Months, NaiveDate};
use gpui_kit::{
    AnyElement, App, Context, Entity, FontWeight, KeyDownEvent, MouseButton, SharedString, Window,
    component::{
        input::{InlineToken, InlineTokenContext, InputContent, InputEvent},
    },
    div, prelude::*, px,
};

use crate::ui::Icon;
use crate::{
    RightPanel, Waffle, SearchState,
    discord::ChannelKind,
    icons::Glyph,
    palette,
    search::{self, ALL_DMS, Key, Saved},
    ui::{self, RADIUS_XS, Squircle},
};
use crate::part::Column;

// The tallest the search popover grows.
const POPOVER_MAX: f32 = 520.;
// A filter chip's height.
const CHIP_HEIGHT: f32 = 22.;

pub(crate) const WIDTH: f32 = 360.;
const VALUES_SHOWN: usize = 10;
// People and channels are suggested for a word this long, this many of each.
const SUGGEST_FROM: usize = 2;
const SUGGESTED: usize = 3;
const CALENDAR_DAY: f32 = 36.;
// Discord's ids have at least this many digits.
const ID_LENGTH: usize = 15;

pub(crate) enum Row {
    Filter(Key),
    More,
    Recent(usize),
    Value(Pick),
    // Searches what's typed.
    Run,
    // Whether a search in a DM looks through every DM (Discord's own setting).
    AllDms(bool),
}

#[derive(Clone)]
pub(crate) struct Pick {
    // The token's text: `from:42`, `has:image`.
    text: String,
    label: String,
    lead: Lead,
}

#[derive(Clone)]
enum Lead {
    Avatar(String),
    Glyph(Glyph),
}

pub(crate) enum Menu {
    Home(Vec<Row>),
    // Filters whose word starts with what's typed, or one filter's values.
    List(SharedString, Vec<Row>),
    // Words typed: the search itself, then who and where they may name, with the headings by first row.
    Suggest(Vec<Row>, Vec<(usize, &'static str)>),
    Calendar(Key),
}

impl Menu {
    fn rows(&self) -> &[Row] {
        match self {
            Menu::Home(rows) | Menu::List(_, rows) | Menu::Suggest(rows, _) => rows,
            Menu::Calendar(_) => &[],
        }
    }
}

impl Waffle {
    pub(crate) fn search_menu(&self, cx: &App) -> Menu {
        let state = self.search_input.read(cx);
        let text = state.value();
        let token_end = state.tokens().last().map_or(0, |s| s.range().end);
        if let Some((key, typed, _)) = search::typing(&text, token_end) {
            if key.is_date() {
                return Menu::Calendar(key);
            }
            return Menu::List(format!("{}:", key.word()).into(), self.search_values(key, typed, cx));
        }
        let keys = self.search_keys(&search::keys_matching(&text, token_end));
        if !keys.is_empty() {
            return Menu::List("Filters".into(), keys.into_iter().map(Row::Filter).collect());
        }
        if search::last_word_start(&text) < text.len() {
            return self.search_suggestions(&text[search::last_word_start(&text)..], cx);
        }
        let mut rows: Vec<Row> = self.search_keys(&Key::MAIN).into_iter().map(Row::Filter).collect();
        rows.push(Row::More);
        if text.trim().is_empty() {
            // A DM can't take a server search that names a channel.
            let kept = if crate::streamer_mode::hides(crate::streamer_mode::Hide::Personal) { 0 } else { self.search_history().len() };
            rows.extend((0..kept).map(Row::Recent));
            if self.guild_id.is_none() {
                rows.extend([Row::AllDms(false), Row::AllDms(true)]);
            }
        }
        Menu::Home(rows)
    }

    // `Search for **word**`, then the people and channels it may be the name of.
    fn search_suggestions(&self, word: &str, cx: &App) -> Menu {
        let mut rows = vec![Row::Run];
        let mut heads = Vec::new();
        for (key, head) in [(Key::From, "From User"), (Key::Mentions, "Mentions User"), (Key::In, "In Channel")] {
            if word.chars().count() < SUGGEST_FROM || self.search_keys(&[key]).is_empty() {
                continue;
            }
            let values = self.search_values(key, word, cx);
            if !values.is_empty() {
                heads.push((rows.len(), head));
                rows.extend(values.into_iter().take(SUGGESTED));
            }
        }
        Menu::Suggest(rows, heads)
    }

    fn search_values(&self, key: Key, typed: &str, cx: &gpui_kit::App) -> Vec<Row> {
        let typed = typed.to_lowercase();
        // `-has:` keeps its minus.
        let minus = if matches!(key, Key::Has | Key::AuthorType) && self.search_input.read(cx).value().split_whitespace().last().is_some_and(|w| w.starts_with('-')) { "-" } else { "" };
        let word = format!("{minus}{}", key.word());
        let pick = |value: &str, label: &str, lead: Lead| Row::Value(Pick { text: format!("{word}:{value}"), label: if minus.is_empty() { label.to_owned() } else { format!("not {label}") }, lead });
        let words = |list: &[&str], glyph: fn(&str) -> Glyph| list.iter().filter(|w| w.starts_with(&typed)).map(|w| pick(w, w, Lead::Glyph(glyph(w)))).collect();
        match key {
            Key::From | Key::Mentions => {
                let mut users: Vec<crate::discord::User> = self.search_people(cx).into_iter().filter(|u| u.name.to_lowercase().contains(&typed) || self.friend_name(u).to_lowercase().contains(&typed)).collect();
                // Names that start with what's typed first, then by name, so the top row is the likely pick.
                users.sort_by_cached_key(|u| (!self.friend_name(u).to_lowercase().starts_with(&typed), self.friend_name(u).to_lowercase()));
                users.into_iter().take(VALUES_SHOWN).map(|u| pick(&u.id, self.friend_name(&u), Lead::Avatar(u.avatar.clone()))).collect()
            }
            Key::In => self
                .guild()
                .into_iter()
                .flat_map(|g| g.channels.iter())
                .filter(|c| matches!(c.kind, ChannelKind::Text | ChannelKind::Forum) && c.name.to_lowercase().contains(&typed))
                .take(VALUES_SHOWN)
                .map(|c| pick(&c.id, &c.name, Lead::Glyph(Glyph::Hashtag)))
                .collect(),
            Key::Has => words(&search::HAS, has_glyph),
            Key::Pinned => words(&["true", "false"], |_| Glyph::Pin),
            Key::AuthorType => words(&search::AUTHOR_TYPES, |w| match w {
                "bot" => Glyph::Id,
                "webhook" => Glyph::Link,
                _ => Glyph::User,
            }),
            // Nothing to pick from: what's typed is the value.
            Key::LinkFrom | Key::FileType | Key::FileName if typed.is_empty() => Vec::new(),
            Key::LinkFrom | Key::FileType => search::fixed_value(key, &typed).map(|(value, label)| pick(&value, &label, Lead::Glyph(key_glyph(key)))).into_iter().collect(),
            Key::FileName => vec![pick(&typed, &typed, Lead::Glyph(key_glyph(key)))],
            Key::Before | Key::After | Key::During => Vec::new(),
        }
    }

    // Where the field searches: the server, this DM, or every DM.
    fn search_scope(&self) -> Option<String> {
        match (&self.guild_id, &self.channel) {
            (Some(guild), _) => Some(format!("guilds/{guild}")),
            (None, Some(_)) if self.account_settings.search_all_dms => Some(ALL_DMS.to_owned()),
            (None, Some(dm)) => Some(format!("channels/{}", dm.id)),
            (None, None) => None,
        }
    }

    // Past searches are kept by place, so a server's never offer its channels in a DM.
    pub(crate) fn history_key(&self) -> String {
        format!("{}/{}", self.my_id(), self.search_scope().unwrap_or_default())
    }

    pub(crate) fn search_history(&self) -> &[Saved] {
        self.prefs.search_history.get(&self.history_key()).map_or(&[], Vec::as_slice)
    }

    pub(crate) fn on_search_input(&mut self, _: &Entity<SearchState>, event: &InputEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            InputEvent::Change => {
                self.search_pick = None;
                self.chip_search_filters(false, window, cx);
                self.redraw(Column::Main, cx);
            }
            InputEvent::PressEnter { .. } => {
                let menu = self.search_menu(cx);
                match self.search_pick(&menu) {
                    Some(i) => self.accept_search_row(i, window, cx),
                    None if matches!(menu, Menu::Calendar(_)) => self.pick_search_day(self.search_day, window, cx),
                    None => self.run_search(window, cx),
                }
            }
            _ => {}
        }
    }

    pub(crate) fn on_search_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        // Esc empties the field, then leaves it, as ⌘F again does (the header sits outside the Chat context, so its binding can't toggle it).
 if key == "escape" && !self.search_input.read(cx).value().is_empty() {
            self.search_input.update(cx, |state, cx| state.set_value("", window, cx));
            self.search_pick = None;
            self.redraw(Column::Main, cx);
            return cx.stop_propagation();
        }
        if key == "escape" || (key == "f" && event.keystroke.modifiers.secondary(cx)) {
            self.leave_search(window, cx);
            return cx.stop_propagation();
        }
        let menu = self.search_menu(cx);
        if let Menu::Calendar(_) = menu {
            let days = match key {
                "left" => -1,
                "right" => 1,
                "up" => -7,
                "down" => 7,
                _ => return,
            };
            self.search_day = (self.search_day + chrono::Duration::days(days)).clamp(search::first_day(), today());
            self.redraw(Column::Main, cx);
            return cx.stop_propagation();
        }
        let count = menu.rows().len();
        if count == 0 {
            return;
        }
        let step = match key {
            "down" => 1,
            "up" => count - 1,
            _ => return,
        };
        self.search_pick = Some(self.search_pick(&menu).map_or(if step == 1 { 0 } else { count - 1 }, |i| (i + step) % count));
        self.redraw(Column::Main, cx);
        cx.stop_propagation();
    }

    // Back to the composer, as Discord does: a bare blur leaves nothing focused, so the Chat context's ⌘F has
    // nowhere to dispatch from and the next press is lost.
    fn leave_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.composer.update(cx, |state, cx| state.focus(window, cx));
        self.redraw(Column::Main, cx);
    }

    // Tab takes the highlighted row, as Enter does, and never moves focus out of the field.
    pub(crate) fn on_search_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        let menu = self.search_menu(cx);
        if let Some(index) = self.search_pick(&menu) {
            self.accept_search_row(index, window, cx);
        }
    }

    // The keyboard's row: the one moved to, else the first of a list of values or matching filters, so
    // Enter takes the top match. The home list starts with none, so Enter searches what's typed.
    fn search_pick(&self, menu: &Menu) -> Option<usize> {
        self.search_pick.or_else(|| matches!(menu, Menu::List(_, rows) if !rows.is_empty()).then_some(0))
    }

    // Filters written out as text become tokens. While typing, a person or channel waits for the space
    // after it; `submit` (Enter) takes one at the very end too.
    fn chip_search_filters(&mut self, submit: bool, window: &mut Window, cx: &mut Context<Self>) {
        let mut content = self.search_input.read(cx).content();
        if submit {
            content = content.tokens().iter().fold(InputContent::new(format!("{} ", content.text())), |next, t| next.clone().with_token(t.range(), t.token().clone()).unwrap_or(next));
        }
        let users = self.search_people(cx);
        let channels = self.guild().map(|g| g.channels.clone()).unwrap_or_default();
        let resolve = |key: Key, value: &str| match key {
            Key::From | Key::Mentions => match self.me.as_ref().filter(|_| value.eq_ignore_ascii_case("me")) {
                Some(me) => Some((me.id.clone(), me.name.clone())),
                None => users.iter().find(|u| u.id == value || u.name.eq_ignore_ascii_case(value) || self.friend_name(u).eq_ignore_ascii_case(value)).map(|u| (u.id.clone(), self.friend_name(u).to_owned())),
            },
            Key::In => channels.iter().find(|c| c.id == value || c.name.eq_ignore_ascii_case(value)).map(|c| (c.id.clone(), c.name.clone())),
            _ => None,
        };
        let Some(next) = search::chip(&content, resolve) else { return };
        self.search_input.update(cx, |state, cx| state.set_value(next, window, cx));
    }

    fn accept_search_row(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let menu = self.search_menu(cx);
        let Some(row) = menu.rows().get(index) else { return };
        match row {
            Row::Filter(key) => self.replace_search_word(&format!("{}:", key.word()), None, window, cx),
            Row::More => {
                self.leave_search(window, cx);
                self.open_search_filters(window, cx);
            }
            Row::Run => self.run_search(window, cx),
            Row::AllDms(all) => {
                let (all, before) = (*all, self.account_settings.clone());
                if before.search_all_dms != all {
                    self.account_settings.search_all_dms = all;
                    self.save_settings_proto(before, crate::settings::proto::search_all_dms(all), cx);
                }
            }
            Row::Value(pick) => {
                let pick = pick.clone();
                self.replace_search_word(&pick.text, Some(&pick.label), window, cx);
            }
            Row::Recent(i) => {
                let Some(saved) = self.search_history().get(*i).cloned() else { return };
                self.search_input.update(cx, |state, cx| state.set_value(saved.to_content(), window, cx));
                self.run_search(window, cx);
            }
        }
    }

    fn pick_search_day(&mut self, day: NaiveDate, window: &mut Window, cx: &mut Context<Self>) {
        let Menu::Calendar(key) = self.search_menu(cx) else { return };
        self.replace_search_word(&format!("{}:{}", key.word(), day.format("%Y-%m-%d")), Some(&search::day_label(day)), window, cx);
    }

    // Swaps the word being typed for `text`: a token labelled `label` and a space after it, or plain text
    // (a filter's `key:`) that opens that filter's values. The caret ends after it.
    fn replace_search_word(&mut self, text: &str, label: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        let content = self.search_input.read(cx).content();
        let start = search::last_word_start(content.text());
        let kept = content.text()[..start].to_owned();
        let spaced = if label.is_some() { " " } else { "" };
        let next = content.tokens().iter().filter(|s| s.range().end <= start).fold(InputContent::new(format!("{kept}{text}{spaced}")), |next, span| {
            next.clone().with_token(span.range(), span.token().clone()).unwrap_or(next)
        });
        let next = match label {
            Some(label) => {
                let token = InlineToken::new(text.to_owned(), text.to_owned()).with_label(label.to_owned());
                next.clone().with_token(start..start + text.len(), token).unwrap_or(next)
            }
            None => next,
        };
        self.search_input.update(cx, |state, cx| {
            state.set_value(next, window, cx);
            state.focus(window, cx);
        });
        self.search_pick = None;
        self.search_day = today();
        self.redraw(Column::Main, cx);
    }

    pub(crate) fn run_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.chip_search_filters(true, window, cx);
        let content = self.search_input.read(cx).content();
        let query = content.text().trim().to_owned();
        if self.client.is_none() {
            return;
        }
        let Some(scope) = self.search_scope() else { return };
        if query.is_empty() {
            return;
        }
        if query.chars().count() > search::MAX_LENGTH {
            return self.alert("Unable to add filter", "You have reached the maximum length for a search query.", cx);
        }
        let users = self.search_people(cx);
        let channels = self.guild().map(|g| g.channels.clone()).unwrap_or_default();
        // An id stands for itself: a past search may name someone who isn't loaded, or a channel since deleted.
        let id = |text: &str| (text.len() >= ID_LENGTH && text.bytes().all(|b| b.is_ascii_digit())).then(|| text.to_owned());
        let parsed = search::parse(
            &query,
            |name| {
                let name = name.to_lowercase();
                let me = self.me.as_ref().filter(|_| name == "me").map(|me| me.id.clone());
                me.or_else(|| users.iter().find(|u| u.name.to_lowercase() == name || u.id == name || self.friend_name(u).to_lowercase() == name).map(|u| u.id.clone())).or_else(|| id(&name))
            },
            |name| {
                let name = name.to_lowercase();
                channels.iter().find(|c| c.name.to_lowercase() == name || c.id == name).map(|c| c.id.clone()).or_else(|| id(&name))
            },
        );
        if !parsed.unresolved.is_empty() {
            self.show_failure(format!("Couldn't find {}", parsed.unresolved.join(", ")), cx);
        }
        let place = self.history_key();
        self.update_prefs(cx, |p| search::remember(p.search_history.entry(place).or_default(), Saved::from_content(&content)));
        window.blur(cx);
        let sort = match &self.right_panel {
            RightPanel::Search(results) => results.sort(),
            _ => search::Sort::default(),
        };
        self.show_search(crate::search_results::Results::new(scope, &query, parsed, sort), cx);
    }

    fn clear_search_history(&mut self, cx: &mut Context<Self>) {
        let place = self.history_key();
        self.update_prefs(cx, |p| {
            p.search_history.remove(&place);
        });
    }

    // Avatars by user id, for tokens: the field's and the history's.
    pub(crate) fn search_avatars(&self, cx: &gpui_kit::App) -> HashMap<String, String> {
        self.search_people(cx).into_iter().map(|u| (u.id, u.avatar)).collect()
    }

    // Who `from:` and `mentions:` offer, each once: a server's members, or the people in this DM and you.
    pub(crate) fn search_people(&self, cx: &gpui_kit::App) -> Vec<crate::discord::User> {
        let mut seen = std::collections::HashSet::new();
        let people: Vec<crate::discord::User> = match &self.guild_id {
            Some(guild) => self.members.read(cx).by_guild.get(guild).into_iter().flat_map(|m| m.values().cloned()).chain(self.known_users(cx)).collect(),
            None if self.account_settings.search_all_dms => self.me.iter().cloned().chain(self.dms.iter().flat_map(|c| c.recipients.iter().cloned().chain(c.recipient.clone()))).collect(),
            None => self.channel.iter().flat_map(|c| c.recipients.iter().cloned().chain(c.recipient.clone())).chain(self.me.clone()).collect(),
        };
        people.into_iter().filter(|u| seen.insert(u.id.clone())).collect()
    }

    // The filters this place takes: a DM is one channel, so no `in:`.
    pub(crate) fn search_keys(&self, keys: &[Key]) -> Vec<Key> {
        keys.iter().copied().filter(|k| self.guild_id.is_some() || *k != Key::In).collect()
    }

    // The popover under the field, right-aligned to it. None while the menu has nothing to offer.
    pub(crate) fn search_popover(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let menu = self.search_menu(cx);
        let avatars = self.search_avatars(cx);
        let pick = self.search_pick(&menu);
        let body: Vec<AnyElement> = match &menu {
            Menu::List(_, rows) if rows.is_empty() => vec![group("No matches", cx).into_any_element()],
            Menu::List(heading, rows) => std::iter::once(group(heading.clone(), cx).into_any_element()).chain(rows.iter().enumerate().map(|(i, row)| self.search_row(i, row, pick, &avatars, cx))).collect(),
            Menu::Suggest(rows, heads) => {
                let mut out = Vec::new();
                for (i, row) in rows.iter().enumerate() {
                    out.extend(heads.iter().find(|(at, _)| *at == i).map(|(_, head)| group(*head, cx).into_any_element()));
                    out.push(self.search_row(i, row, pick, &avatars, cx));
                }
                out
            }
            Menu::Home(rows) => {
                let mut out: Vec<AnyElement> = self.all_dms_tip(cx).into_iter().collect();
                out.push(group("Filters", cx).into_any_element());
                let first_recent = rows.iter().position(|r| matches!(r, Row::Recent(_)));
                for (i, row) in rows.iter().enumerate() {
                    if Some(i) == first_recent {
                        out.push(div().px_2().py_1().child(ui::Separator::new().w_full()).into_any_element());
                        let clear = ui::Button::new("search-history-clear").variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::IconXs).icon(Glyph::Trash).tooltip_text("Clear Search History").on_click(cx.listener(|this, _, _, cx| this.clear_search_history(cx)));
                        out.push(group("History", cx).child(ui::row().flex_1().justify_end().child(clear)).into_any_element());
                    }
                    if matches!(row, Row::AllDms(false)) {
                        out.push(div().px_2().py_1().child(ui::Separator::new().w_full()).into_any_element());
                        out.push(group("By default…", cx).into_any_element());
                    }
                    out.push(self.search_row(i, row, pick, &avatars, cx));
                }
                out
            }
            Menu::Calendar(key) => vec![self.calendar(*key, cx)],
        };
        let card = ui::PopoverContent::new(cx)
            .id("search-popover")
            .w(px(WIDTH))
            .max_h(px(POPOVER_MAX))
            .occlude()
            // Clicks inside keep the field focused; the field's own mouse-down-out closes it.
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                cx.stop_propagation();
                window.prevent_default();
            })
            .child(ui::ScrollArea::fading("search-popover-list", ui::col().gap_px().children(body), ui::theme::popover(cx)));
        Some(card.into_any_element())
    }

    // Said until it's dismissed: a search in one DM looks through them all.
    fn all_dms_tip(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.guild_id.is_some() || !self.account_settings.search_all_dms || self.prefs.all_dms_tip_seen {
            return None;
        }
        let close = ui::Button::new("search-all-dms-tip-close").variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::IconXs).icon(Glyph::X).tooltip_text("Dismiss").on_click(cx.listener(|this, _, _, cx| {
            this.update_prefs(cx, |p| p.all_dms_tip_seen = true);
            this.redraw(Column::Main, cx);
        }));
        let words = ui::col()
            .flex_1()
            .child(div().font_weight(FontWeight::SEMIBOLD).text_color(palette::strong(cx)).child("You're searching all DMs"))
            .child(div().text_size(ui::TEXT_XS).text_color(palette::muted(cx)).child("Want to search only this DM? Change your default setting below."));
        Some(ui::row().items_start().gap_2().px_2p5().pt_2().child(words).child(close).into_any_element())
    }

    fn search_row(&self, index: usize, row: &Row, pick: Option<usize>, avatars: &HashMap<String, String>, cx: &mut Context<Self>) -> AnyElement {
        let (muted, strong) = (palette::muted(cx), palette::strong(cx));
        let base = ui::DropdownMenuItem::new(("search-row", index), cx).highlighted(pick == Some(index)).on_click(cx.listener(move |this, _, window, cx| this.accept_search_row(index, window, cx)));
        let lead = |glyph: Glyph| div().flex_none().text_color(muted).child(Icon::new(glyph).size(ui::ICON_LG));
        match row {
            Row::Filter(key) => base
                .child(lead(key_glyph(*key)))
                .child(
                    ui::col().min_h_0()
                        .flex_1()
                        .child(ui::line(key.title()).text_color(strong))
                        .child(ui::row().gap_1().text_size(ui::TEXT_XS).text_color(muted).child(div().flex_none().font_weight(FontWeight::SEMIBOLD).text_color(strong).child(format!("{}:", key.word()))).child(ui::line(key.takes()))),
                )
                .into_any_element(),
            Row::More => base
                .child(lead(Glyph::Filter))
                .child(ui::col().min_h_0().flex_1().child(div().text_color(strong).child("More filters")).child(ui::line("dates, author type, and more").text_size(ui::TEXT_XS).text_color(muted)))
                .into_any_element(),
            Row::Run => base
                .child(lead(Glyph::Search))
                .child(ui::row().flex_1().gap_1().child(div().flex_none().child("Search for")).child(ui::line(self.search_input.read(cx).value()).font_weight(FontWeight::SEMIBOLD).text_color(strong)))
                .into_any_element(),
            Row::AllDms(all) => {
                let on = self.account_settings.search_all_dms == *all;
                let radio = ui::RadioGroupItem::mark(on);
                base.child(ui::line(if *all { "Search all DMs" } else { "Search this DM" }).flex_1().text_color(strong)).child(radio).into_any_element()
            }
            Row::Recent(i) => {
                let Some(saved) = self.search_history().get(*i) else { return div().into_any_element() };
                let parts = saved.parts().into_iter().map(|(key, text)| match key {
                    Some(key) => {
                        let avatar = matches!(key, "from" | "mentions").then(|| saved_id(saved, text).and_then(|id| avatars.get(&id).cloned())).flatten();
                        token_chip(key, text, avatar, false, cx).into_any_element()
                    }
                    None => ui::line(text.to_owned()).into_any_element(),
                });
                base.child(lead(Glyph::Search)).child(ui::row().flex_1().overflow_hidden().gap_1().children(parts)).into_any_element()
            }
            Row::Value(pick) => {
                let lead_el = match &pick.lead {
                    Lead::Avatar(url) => ui::Avatar::new(url.clone(), 24.).flex_none().into_any_element(),
                    Lead::Glyph(glyph) => lead(*glyph).into_any_element(),
                };
                base.child(lead_el).child(ui::line(pick.label.clone()).flex_1().text_color(strong)).into_any_element()
            }
        }
    }

    // A month of days for `before:` `after:` `during:`. The keyboard's day carries the selected fill; days
    // after today can't be picked.
    fn calendar(&self, key: Key, cx: &mut Context<Self>) -> AnyElement {
        let (now, cursor) = (today(), self.search_day);
        let first = cursor.with_day(1).expect("first of month");
        let blanks = first.weekday().num_days_from_monday() as usize;
        let length = (first + Months::new(1) - first).num_days() as u32;
        let (selected, hover, accent_ink, faint, text) = (palette::selected(cx), palette::hover(cx), palette::accent_ink(cx), palette::faint(cx), palette::text(cx));
        let cell = || ui::row().w(px(CALENDAR_DAY)).h_8().justify_center();
        let weekdays = ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"].map(|d| cell().text_size(ui::TEXT_XS).font_weight(FontWeight::SEMIBOLD).text_color(faint).child(d));
        let days = (1..=length).map(|n| {
            let day = first.with_day(n).expect("day in month");
            let future = day > now || day < search::first_day();
            cell()
                .id(("search-day", n))
                .squircle(RADIUS_XS)
                .text_color(if future { faint.opacity(0.5) } else if day == now { accent_ink } else { text })
                .when(day == now, |c| c.font_weight(FontWeight::SEMIBOLD))
                .when(day == cursor, |c| c.bg(selected))
                .when(!future && day != cursor, |c| c.cursor_pointer().hover(move |s| s.bg(hover)))
                .when(!future, |c| c.on_click(cx.listener(move |this, _, window, cx| this.pick_search_day(day, window, cx))))
                .child(n.to_string())
        });
        let step = |id: &'static str, glyph, tip, months: i32| {
            ui::Button::new(id).variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::IconXs).icon(glyph).tooltip_text(tip).on_click(cx.listener(move |this, _, _, cx| {
                let moved = if months < 0 { this.search_day.checked_sub_months(Months::new(1)) } else { this.search_day.checked_add_months(Months::new(1)) };
                this.search_day = moved.unwrap_or(this.search_day).clamp(search::first_day(), today());
                this.redraw(Column::Main, cx);
            }))
        };
        ui::col()
            .child(
                group(format!("{}:", key.word()), cx)
                    .child(ui::row().flex_1().justify_end().font_weight(FontWeight::NORMAL).text_color(palette::muted(cx)).child(first.format("%B %Y").to_string()))
                    .child(step("search-month-back", Glyph::ChevronLeft, "Previous month", -1))
                    .child(step("search-month-next", Glyph::ChevronRight, "Next month", 1)),
            )
            .child(ui::row().justify_center().child(ui::row().items_stretch().w(px(CALENDAR_DAY * 7. + 12.)).pb_1().flex_wrap().gap_0p5().children(weekdays).children((0..blanks).map(|_| cell())).children(days)))
            .into_any_element()
    }
}

// A filter as a chip, in the field and in history: its word, then the avatar and name it stands for.
pub(crate) fn token_chip(key: &str, label: &str, avatar: Option<String>, in_field: bool, cx: &App) -> gpui_kit::Div {
    let (fill, word) = if in_field { (palette::accent_soft(cx), palette::accent_ink(cx)) } else { (palette::selected(cx), palette::muted(cx)) };
    ui::pill(cx)
        .h(px(CHIP_HEIGHT))
        .px_1p5()
        .gap_1()
        .font_weight(FontWeight::NORMAL)
        .bg(fill)
        .text_size(ui::TEXT_SM)
        .text_color(palette::strong(cx))
        .child(div().font_weight(FontWeight::SEMIBOLD).text_color(word).child(format!("{key}:")))
        .children(avatar.map(|url| ui::Avatar::new(url, 16.)))
        .child(div().whitespace_nowrap().child(shown(key, label)))
}

// The field's tokens: `token_chip`, with the avatar looked up by the id in the token's text.
pub(crate) fn render_token(context: &InlineTokenContext, avatars: &HashMap<String, String>, cx: &App) -> gpui_kit::Div {
    let token = context.token();
    let (key, value) = token.text().split_once(':').unwrap_or(("", token.text()));
    let key = key.trim_start_matches('-');
    let avatar = matches!(key, "from" | "mentions").then(|| avatars.get(value).cloned()).flatten();
    let chip = token_chip(key, token.label(), avatar, true, cx);
    if context.is_selected() { chip.bg(palette::accent().opacity(0.3)) } else { chip }
}

fn shown(key: &str, label: &str) -> String {
    if key == "in" { format!("#{label}") } else { label.to_owned() }
}

// The id behind a saved token's label: the token text's value.
fn saved_id(saved: &Saved, label: &str) -> Option<String> {
    let t = saved.tokens.iter().find(|t| t.label == label)?;
    saved.text.get(t.start..t.end)?.split_once(':').map(|(_, id)| id.to_owned())
}

fn group(label: impl Into<SharedString>, cx: &App) -> gpui_kit::Div {
    ui::section_label(label, ui::Heading::Muted, cx).px_2p5().pt_2().pb_1()
}

pub(crate) fn key_glyph(key: Key) -> Glyph {
    match key {
        Key::From => Glyph::User,
        Key::In => Glyph::Hashtag,
        Key::Has => Glyph::Link,
        Key::Mentions => Glyph::At,
        Key::Before | Key::After | Key::During => Glyph::Calendar,
        Key::Pinned => Glyph::Pin,
        Key::AuthorType => Glyph::Id,
        Key::LinkFrom => Glyph::Open,
        Key::FileType | Key::FileName => Glyph::File,
    }
}

fn has_glyph(kind: &str) -> Glyph {
    match kind {
        "link" => Glyph::Link,
        "embed" => Glyph::AppWindow,
        "image" => Glyph::Image,
        "video" => Glyph::Video,
        "sound" => Glyph::VolumeHigh,
        "sticker" => Glyph::Emoji,
        "poll" => Glyph::Checks,
        "forward" => Glyph::ArrowRight,
        _ => Glyph::File,
    }
}

pub(crate) use search::today;
