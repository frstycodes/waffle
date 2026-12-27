// The search filters dialog, from the header search's "More filters" and the results' Filters: any number of people,
// channels, kinds and dates at once. Applying writes them into the field as the tokens picking them one by one makes.
use chrono::NaiveDate;
use gpui_kit::{
    AnyElement, App, Context, Entity, SharedString, Subscription, Window,
    base::{CalendarEvent, CalendarState, Matcher},
    component::input::InputContent,
    div,
    prelude::*,
};

use crate::{
    SearchState, Waffle,
    discord::ChannelKind,
    search::{self, Key, today},
    ui::prelude::*,
};

// People or channels listed at once; typing narrows them.
const OFFERED: usize = 50;
const DATES: [(Key, &str); 3] = [(Key::After, "After"), (Key::Before, "Before"), (Key::During, "During")];
// The kinds the dialog edits; the rest stay in the field as typed.
const PICKED: [Key; 6] = [Key::From, Key::Mentions, Key::In, Key::Has, Key::AuthorType, Key::Pinned];

// Someone or somewhere a list offers. `find` is every name it goes by, lowercase.
struct Offer {
    id: String,
    name: String,
    avatar: Option<String>,
    find: String,
}

#[derive(Clone, Debug, PartialEq)]
struct Pick {
    key: Key,
    value: String,
    label: String,
}

#[derive(Clone, Copy, PartialEq)]
enum Open {
    List(Key),
    // A date row's Before, After or During.
    Kind(u64),
}

struct DateRow {
    id: u64,
    key: Key,
    day: Entity<CalendarState>,
    _picked: Subscription,
}

pub(crate) struct SearchFilters {
    content: InputContent,
    people: Vec<Offer>,
    channels: Vec<Offer>,
    in_server: bool,
    picks: Vec<Pick>, // lint-allow(unbounded-growth): what's ticked in one dialog, which Discord's 512 characters cap
    dates: Vec<DateRow>, // lint-allow(unbounded-growth): the date filters added by hand in one dialog
    next_date: u64,
    open: Option<Open>,
    typed: Entity<SearchState>,
    _typing: Subscription,
}

// The field's plain filters the dialog can show; one turned round (`-has:`) or a whole month stays as typed.
fn read(content: &InputContent) -> (Vec<Pick>, Vec<(Key, NaiveDate)>) {
    let (mut picks, mut dates) = (Vec::new(), Vec::new());
    for token in content.tokens() {
        let Some((word, value)) = token.token().text().split_once(':') else { continue };
        let Some(key) = Key::from_word(word) else { continue };
        if PICKED.contains(&key) {
            picks.push(Pick { key, value: value.to_owned(), label: token.token().label().to_string() });
        } else if let Some(day) = key.is_date().then(|| NaiveDate::parse_from_str(value, "%Y-%m-%d").ok()).flatten() {
            dates.push((key, day));
        }
    }
    (picks, dates)
}

// The field holding these filters in place of the ones `read` found, its words untouched.
fn write(content: &InputContent, picks: &[Pick], dates: &[(Key, NaiveDate)]) -> InputContent {
    let (old_picks, old_dates) = read(content);
    let dated = |(key, day): &(Key, NaiveDate)| Pick { key: *key, value: day.format("%Y-%m-%d").to_string(), label: search::day_label(*day) };
    let text = |pick: &Pick| format!("{}:{}", pick.key.word(), pick.value);
    let bare = old_picks.into_iter().chain(old_dates.iter().map(dated)).fold(content.clone(), |next, pick| search::without_token(&next, &text(&pick)));
    picks.iter().cloned().chain(dates.iter().map(dated)).fold(bare, |next, pick| search::with_token(&next, &text(&pick), &pick.label))
}

impl SearchFilters {
    fn toggle(&mut self, key: Key, value: &str, label: &str) {
        match self.picks.iter().position(|p| p.key == key && p.value == value) {
            Some(i) => {
                self.picks.remove(i);
            }
            None => self.picks.push(Pick { key, value: value.to_owned(), label: label.to_owned() }),
        }
    }

    fn add_date(&mut self, key: Key, day: NaiveDate, window: &mut Window, cx: &mut Context<Self>) {
        let (id, first, last) = (self.next_date, ui::calendar_day(search::first_day()), ui::calendar_day(today()));
        self.next_date += 1;
        let state = cx.new(|cx| {
            let mut state = CalendarState::new(window, cx).disabled_matcher(Matcher::custom(move |d| *d > last || *d < first));
            state.set_date(ui::calendar_day(day), window, cx);
            state
        });
        // lint-allow(global-notify): notifies this dialog's own view, not Waffle
        let _picked = cx.subscribe(&state, |_, _, _: &CalendarEvent, cx| cx.notify());
        self.dates.push(DateRow { id, key, day: state, _picked });
    }

    fn result(&self, cx: &App) -> InputContent {
        let dates: Vec<_> = self.dates.iter().filter_map(|row| Some((row.key, ui::picked_day(row.day.read(cx))?))).collect();
        write(&self.content, &self.picks, &dates)
    }

    fn show(&mut self, open: Open, window: &mut Window, cx: &mut Context<Self>) {
        self.open = (self.open != Some(open)).then_some(open);
        if matches!(self.open, Some(Open::List(Key::From | Key::Mentions | Key::In))) {
            self.typed.update(cx, |state, cx| {
                state.set_value("", window, cx);
                state.focus(window, cx);
            });
        }
        cx.notify(); // lint-allow(global-notify): notifies this dialog's own view, not Waffle
    }

    fn dismiss(cx: &Context<Self>) -> impl Fn(&mut Window, &mut App) + 'static {
        let this = cx.weak_entity();
        move |_, cx| {
            this.update(cx, |this, cx| {
                this.open = None;
                cx.notify(); // lint-allow(global-notify): notifies this dialog's own view, not Waffle
            })
            .ok();
        }
    }

    // One filter: its name, what's picked, and the list to pick from.
    fn field(&self, key: Key, cx: &mut Context<Self>) -> AnyElement {
        let (title, detail) = match key {
            Key::From => ("From", "Sent by any of the selected users"),
            Key::Mentions => ("Mentions", "Mentions any of the selected users"),
            Key::In => ("In", "Sent in any of the selected channels"),
            Key::Has => ("Has", "Includes any of the selected types of data"),
            Key::AuthorType => ("Author Type", "Sent by any of the selected types of author"),
            _ => ("Pinned", "If the message is pinned or not"),
        };
        let offers = match key {
            Key::From | Key::Mentions => Some(&self.people),
            Key::In => Some(&self.channels),
            _ => None,
        };
        let chosen: Vec<&str> = self.picks.iter().filter(|p| p.key == key).map(|p| p.label.as_str()).collect();
        let hint = match (key, offers) {
            (_, Some(offers)) => offers.first().map(|o| o.name.as_str()),
            (Key::Has, _) => Some("image"),
            (Key::AuthorType, _) => Some("bot"),
            _ => Some("true"),
        };
        let shown = if chosen.is_empty() { hint.map(|name| format!("ex. {name}")).unwrap_or_default() } else { chosen.join(", ") };
        let word = key.word();
        let is_open = self.open == Some(Open::List(key));
        let trigger = ui::Select::new(SharedString::from(format!("search-filter-{word}")), Some(crate::search_menu::key_glyph(key)), shown, is_open, cx).on_click(cx.listener(move |this, _, window, cx| this.show(Open::List(key), window, cx)));
        let list = is_open.then(|| match offers {
            Some(offers) => {
                let typed = self.typed.read(cx).value().to_lowercase();
                let rows = offers.iter().filter(|o| o.find.contains(typed.trim())).take(OFFERED).map(|offer| {
                    let on = self.picks.iter().any(|p| p.key == key && p.value == offer.id);
                    let (id, name) = (offer.id.clone(), offer.name.clone());
                    ui::DropdownMenuItem::new(SharedString::from(format!("search-filter-{word}-{id}")), cx)
                        .children(offer.avatar.clone().map(|url| ui::Avatar::new(url, ui::AVATAR_XS).flex_none()))
                        .child(ui::line(name.clone()).flex_1())
                        .child(ui::Checkbox::mark(if on { ui::Check::On } else { ui::Check::Off }))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.toggle(key, &id, &name);
                            cx.notify(); // lint-allow(global-notify): notifies this dialog's own view, not Waffle
                        }))
                        .into_any_element()
                });
                let rows = rows.collect();
                let empty = if key == Key::In { "No channels found." } else { "No one with that name could be found." };
                ui::Combobox::list(SharedString::from(format!("search-filter-{word}-list")), &self.typed, rows, empty, ui::CONTROL_MD, Self::dismiss(cx))
            }
            None => {
                let values: &[&str] = match key {
                    Key::Has => &search::HAS,
                    Key::AuthorType => &search::AUTHOR_TYPES,
                    _ => &["true", "false"],
                };
                let options: Vec<(String, String, bool)> = values.iter().map(|v| ((*v).to_owned(), (*v).to_owned(), self.picks.iter().any(|p| p.key == key && p.value == *v))).collect();
                let this = cx.weak_entity();
                let toggle = move |value: String, _: &mut Window, cx: &mut App| {
                    this.update(cx, |this, cx| {
                        // Pinned or not, never both.
                        if key == Key::Pinned {
                            this.picks.retain(|p| p.key != key || p.value == value);
                        }
                        this.toggle(key, &value, &value);
                        cx.notify(); // lint-allow(global-notify): notifies this dialog's own view, not Waffle
                    })
                    .ok();
                };
                ui::Select::check_options(SharedString::from(format!("search-filter-{word}-list")), &options, ui::CONTROL_MD, toggle, Self::dismiss(cx), cx)
            }
        });
        ui::Field::new(title, cx).child(div().relative().w_full().child(trigger).children(list)).child(ui::FieldDescription::new(detail, None, cx)).into_any_element()
    }

    fn date_row(&self, row: &DateRow, number: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let id = row.id;
        let label = DATES.iter().find(|(key, _)| *key == row.key).map_or("", |(_, label)| *label);
        let is_open = self.open == Some(Open::Kind(id));
        let trigger = ui::Select::new(("search-date-kind", id), None, label, is_open, cx).on_click(cx.listener(move |this, _, window, cx| this.show(Open::Kind(id), window, cx)));
        let list = is_open.then(|| {
            let options: Vec<(String, String)> = DATES.iter().map(|(key, label)| (key.word().to_owned(), (*label).to_owned())).collect();
            let this = cx.weak_entity();
            let choose = move |word: String, _: &mut Window, cx: &mut App| {
                this.update(cx, |this, cx| {
                    if let (Some(row), Some(key)) = (this.dates.iter_mut().find(|r| r.id == id), Key::from_word(&word)) {
                        row.key = key;
                    }
                    this.open = None;
                    cx.notify(); // lint-allow(global-notify): notifies this dialog's own view, not Waffle
                })
                .ok();
            };
            ui::Select::options(SharedString::from(format!("search-date-kinds-{id}")), &options, row.key.word(), ui::CONTROL_MD, choose, Self::dismiss(cx), cx)
        });
        let remove = ui::Button::new(("search-date-remove", id)).variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::IconSm).icon(Glyph::X).tooltip_text(format!("Remove date filter {number}")).on_click(cx.listener(move |this, _, _, cx| {
            this.dates.retain(|r| r.id != id);
            cx.notify(); // lint-allow(global-notify): notifies this dialog's own view, not Waffle
        }));
        ui::row()
            .gap_2()
            .child(div().relative().w_1_3().flex_none().child(trigger).children(list))
            .child(div().flex_1().min_w_0().child(ui::DatePicker::date(("search-date-day", id), &row.day, false, window, cx)))
            .child(remove)
            .into_any_element()
    }
}

impl Render for SearchFilters {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("SearchFilters");
        let mut pair = |left: Key, right: Option<Key>| {
            let fields = std::iter::once(left).chain(right).map(|key| div().flex_1().min_w_0().child(self.field(key, cx))).collect::<Vec<_>>();
            ui::row().items_start().gap_4().children(fields)
        };
        let fields = [pair(Key::From, Some(Key::Mentions)), pair(Key::Has, self.in_server.then_some(Key::In)), pair(Key::AuthorType, Some(Key::Pinned))];
        let dates: Vec<_> = self.dates.iter().enumerate().map(|(i, row)| self.date_row(row, i + 1, window, cx)).collect();
        let add = ui::Button::new("search-date-add").variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::Sm).icon(Glyph::Plus).child("Add date").on_click(cx.listener(|this, _, window, cx| {
            this.add_date(Key::After, today(), window, cx);
            cx.notify(); // lint-allow(global-notify): notifies this dialog's own view, not Waffle
        }));
        let filtered = !self.picks.is_empty() || !self.dates.is_empty();
        let clear = filtered.then(|| {
            ui::Button::new("search-filters-clear").variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::Sm).child("Clear Filters").on_click(cx.listener(|this, _, _, cx| {
                this.picks.clear();
                this.dates.clear();
                cx.notify(); // lint-allow(global-notify): notifies this dialog's own view, not Waffle
            }))
        });
        let date = ui::Field::new("Date", cx)
            .child(ui::col().gap_2().children(dates).child(ui::row().justify_between().child(add).children(clear)))
            .child(ui::FieldDescription::new("When the message was sent", None, cx));
        ui::col().gap_4().children(fields).child(date)
    }
}

impl Waffle {
    pub(crate) fn open_search_filters(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let content = self.search_input.read(cx).content();
        let mut people: Vec<Offer> = self
            .search_people(cx)
            .into_iter()
            .map(|u| {
                let name = self.friend_name(&u).to_owned();
                Offer { find: format!("{} {} {}", name, u.name, u.username).to_lowercase(), id: u.id, avatar: Some(u.avatar), name }
            })
            .collect();
        people.sort_by_cached_key(|p| p.name.to_lowercase());
        let me = self.my_id();
        let channels = self.guild().into_iter().flat_map(|g| g.viewable(me, g.channels.iter())).filter(|c| matches!(c.kind, ChannelKind::Text | ChannelKind::Forum | ChannelKind::Voice)).map(|c| Offer { id: c.id.clone(), name: c.name.clone(), avatar: None, find: c.name.to_lowercase() }).collect();
        let in_server = self.guild_id.is_some();
        let view = cx.new(|cx| {
            let typed = cx.new(|cx| SearchState::new(window, cx).placeholder("Search"));
            // lint-allow(global-notify): notifies this dialog's own view, not Waffle
            let _typing = cx.observe(&typed, |_, _, cx| cx.notify());
            let (picks, dates) = read(&content);
            let mut view = SearchFilters { content, people, channels, in_server, picks, dates: Vec::new(), next_date: 0, open: None, typed, _typing };
            for (key, day) in dates {
                view.add_date(key, day, window, cx);
            }
            view
        });
        self.present_search_filters(view, cx);
    }

    fn present_search_filters(&mut self, view: Entity<SearchFilters>, cx: &mut Context<Self>) {
        let form = view.clone();
        let apply = move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            let content = form.read(cx).result(cx);
            if content.text().trim().chars().count() > search::MAX_LENGTH {
                let form = form.clone();
                this.confirm("Unable to add filter", "You have reached the maximum length for a search query.", "Back to editing", move |this, _, cx| this.present_search_filters(form.clone(), cx), cx);
                return this.calm_dialog();
            }
            this.search_input.update(cx, |state, cx| state.set_value(content, window, cx));
            this.run_search(window, cx);
        };
        self.confirm("Search Filters", "", "Apply Filters", apply, cx);
        self.calm_dialog();
        self.set_dialog_view(view.into());
    }

    fn calm_dialog(&mut self) {
        if let Some(dialog) = &mut self.dialog {
            dialog.danger = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pick(key: Key, value: &str, label: &str) -> Pick {
        Pick { key, value: value.into(), label: label.into() }
    }

    #[test]
    fn filters_go_in_and_come_back_out_of_the_field() {
        let day = NaiveDate::from_ymd_opt(2026, 3, 9).expect("a day");
        let picks = [pick(Key::From, "1", "Mia"), pick(Key::From, "2", "Theo"), pick(Key::Has, "image", "image")];
        let content = write(&InputContent::new("late trains"), &picks, &[(Key::After, day)]);
        assert_eq!(content.text().trim(), "from:1 from:2 has:image after:2026-03-09 late trains");
        assert_eq!(read(&content), (picks.to_vec(), vec![(Key::After, day)]));
    }

    #[test]
    fn what_the_dialog_cannot_show_stays_in_the_field() {
        let content = [("-has:link", "not link"), ("fileType:pdf", "pdf"), ("before:2025", "2025"), ("from:1", "Mia")].iter().fold(InputContent::new("notes"), |c, (text, label)| search::with_token(&c, text, label));
        let kept = write(&content, &[], &[]);
        assert_eq!(kept.text().trim(), "-has:link fileType:pdf before:2025 notes");
        assert_eq!(kept.tokens().len(), 3);
    }
}
