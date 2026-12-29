// Date and time pickers drawn as Waffle's own dropdowns: the select trigger, and under it the menu
// surface with a calendar (gpui-base's unstyled one) or a list of times. The accent marks only the
// picked day or time.
use chrono::{Datelike, Month, NaiveDate, NaiveTime, Timelike};
use gpui_kit::{
    AnyElement, App, ElementId, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window,
    base::{Calendar, CalendarItem, CalendarItemKind, CalendarItemState, CalendarState, TimeFieldState},
    div, prelude::FluentBuilder, px,
};

use super::Icon;
use super::{
    Align, RADIUS_SM, Squircle,
    control::part,
    drop_layer::{DropBody, DropLayer},
};
use crate::{icons::Glyph, palette};

/// A day as the calendar holds it, for `CalendarState::set_date` and its matchers. gpui-base's pickers speak `jiff`,
/// the app speaks `chrono`.
// Keywords: chrono to jiff, set date, convert day, calendar value
pub fn calendar_day(day: NaiveDate) -> jiff::civil::Date {
    jiff::civil::Date::new(day.year() as i16, day.month() as i8, day.day() as i8).unwrap_or_default()
}

/// The day picked in a calendar.
// Keywords: selected date, jiff to chrono, read calendar, chosen day
pub fn picked_day(calendar: &CalendarState) -> Option<NaiveDate> {
    let day = calendar.date().start()?;
    NaiveDate::from_ymd_opt(day.year().into(), day.month() as u32, day.day() as u32)
}

/// A time as the time field holds it, for `TimeFieldState::set_time`.
// Keywords: chrono to jiff, set time, convert time, time value
pub fn field_time(time: NaiveTime) -> jiff::civil::Time {
    jiff::civil::Time::new(time.hour() as i8, time.minute() as i8, time.second() as i8, 0).unwrap_or_default()
}

/// The time picked in a time field.
// Keywords: selected time, jiff to chrono, read time field, chosen time
pub fn picked_time(field: &TimeFieldState) -> NaiveTime {
    let time = field.time();
    NaiveTime::from_hms_opt(time.hour() as u32, time.minute() as u32, time.second() as u32).unwrap_or_default()
}

const CELL: f32 = 36.;
const TRIGGER: f32 = 40.;
const STEP_MINUTES: u32 = 15;

// The picked day in the dropdown trigger; the calendar opens under it and closes on a pick, a click
// outside or the trigger again.
pub fn date_field(id: impl Into<ElementId>, calendar: &Entity<CalendarState>, error: bool, window: &mut Window, cx: &mut App) -> AnyElement {
    let id = id.into();
    let open = window.use_keyed_state(part(&id, "open"), cx, |_, _| false);
    let is_open = *open.read(cx);
    let value = picked_day(calendar.read(cx)).map_or_else(|| "Pick a date".to_owned(), |day| day.format("%a, %b %-d, %Y").to_string());
    let toggle = open.clone();
    let trigger = super::select(part(&id, "trigger"), Some(Glyph::Calendar), value, is_open, cx).invalid(error, cx).on_click(move |_, _, cx| set_open(&toggle, None, cx));
    let popover = is_open.then(|| {
        let close = open.clone();
        let grid = Calendar::new(part(&id, "grid"), calendar).label(calendar_label).item(move |item, state, _, cx| calendar_item(item, state, &close, cx));
        let mut card = super::surface(cx).id(part(&id, "calendar")).occlude().p(px(10.)).gap(px(4.)).child(grid);
        let skin = super::drop_layer::Skin::lift(&mut card);
        drop_layer(&id, DropBody::Panel(card.into_any_element(), skin), open, None)
    });
    div().relative().w_full().child(trigger).children(popover).into_any_element()
}

// The picked time in the dropdown trigger; the list steps every quarter hour, opens scrolled to the
// pick, and keeps an off-step time someone already set.
pub fn time_field(id: impl Into<ElementId>, state: &Entity<TimeFieldState>, error: bool, window: &mut Window, cx: &mut App) -> AnyElement {
    let id = id.into();
    let open = window.use_keyed_state(part(&id, "open"), cx, |_, _| false);
    let is_open = *open.read(cx);
    let picked = to_minute(picked_time(state.read(cx)));
    let times = time_options(picked);
    let toggle = open.clone();
    let at = times.iter().position(|t| *t == picked).unwrap_or(0);
    let trigger = super::select(part(&id, "trigger"), Some(Glyph::Clock), clock(picked), is_open, cx).invalid(error, cx).on_click(move |_, _, cx| set_open(&toggle, None, cx));
    let popover = is_open.then(|| {
        let (strong, accent_ink) = (palette::strong(cx), palette::accent_ink(cx));
        let rows = times.into_iter().enumerate().map(|(ix, time)| {
            let (state, close, selected) = (state.clone(), open.clone(), time == picked);
            super::menu_row(SharedString::from(format!("{id:?}-time-{ix}")), cx)
                .when(selected, |d| d.text_color(strong))
                .child(div().flex_1().font_features(super::tabular()).child(clock(time)))
                .child(div().text_color(accent_ink).when(!selected, |d| d.invisible()).child(Icon::new(Glyph::Checkmark).size(px(16.))))
                .on_click(move |_, window, cx| {
                    state.update(cx, |s, cx| s.set_time(field_time(time), window, cx));
                    set_open(&close, Some(false), cx);
                    window.refresh();
                })
                .into_any_element()
        });
        drop_layer(&id, DropBody::Rows { rows: rows.collect(), start: at }, open, Some(160.))
    });
    div().relative().w_full().child(trigger).children(popover).into_any_element()
}

fn clock(time: NaiveTime) -> String {
    time.format(crate::chat::time_format(false)).to_string()
}

// Every quarter hour of the day, plus `picked` in its place when it falls between steps.
fn time_options(picked: NaiveTime) -> Vec<NaiveTime> {
    let mut times: Vec<NaiveTime> = (0..24 * 60 / STEP_MINUTES).filter_map(|n| NaiveTime::from_hms_opt(n * STEP_MINUTES / 60, n * STEP_MINUTES % 60, 0)).collect();
    let picked = to_minute(picked);
    if let Err(at) = times.binary_search(&picked) {
        times.insert(at, picked);
    }
    times
}

fn to_minute(time: NaiveTime) -> NaiveTime {
    time.with_second(0).and_then(|t| t.with_nanosecond(0)).unwrap_or(time)
}

fn set_open(open: &Entity<bool>, to: Option<bool>, cx: &mut App) {
    open.update(cx, |open, cx| {
        *open = to.unwrap_or(!*open);
        cx.notify();
    });
}

fn drop_layer(id: &ElementId, body: DropBody, open: Entity<bool>, min_width: Option<f32>) -> AnyElement {
    DropLayer { id: part(id, "drop"), body, trigger: TRIGGER, align: Align::Start, min_width, on_dismiss: std::rc::Rc::new(move |_, cx| set_open(&open, Some(false), cx)) }.into_any_element()
}

fn calendar_label(kind: CalendarItemKind, value: i32) -> SharedString {
    let month = || Month::try_from(value as u8).map(|m| m.name()).unwrap_or_default();
    match kind {
        CalendarItemKind::Previous => "Previous month".into(),
        CalendarItemKind::Next => "Next month".into(),
        CalendarItemKind::Weekday => ["Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"][value.rem_euclid(7) as usize].into(),
        CalendarItemKind::MonthToggle => month().into(),
        CalendarItemKind::Month => month().get(..3).unwrap_or_default().to_owned().into(),
        _ => value.to_string().into(),
    }
}

// One calendar cell: chevrons for paging, the month and year as quiet toggles, days as squircle cells
// with the accent fill only on the picked one and accent ink on today.
fn calendar_item(item: CalendarItem, state: CalendarItemState, close: &Entity<bool>, cx: &App) -> AnyElement {
    let (strong, text, faint, hover) = (palette::strong(cx), palette::text(cx), palette::faint(cx), palette::hover(cx));
    let (accent_soft, accent_ink) = (palette::accent_soft(cx), palette::accent_ink(cx));
    let cell = item.flex().items_center().justify_center().flex_none().squircle(RADIUS_SM).text_size(px(14.)).font_features(super::tabular());
    let live = !state.is_disabled();
    match state.kind() {
        CalendarItemKind::Previous | CalendarItemKind::Next => {
            let glyph = if state.kind() == CalendarItemKind::Previous { Glyph::ChevronLeft } else { Glyph::ChevronRight };
            cell.size(px(CELL)).clear_children().text_color(palette::muted(cx)).child(Icon::new(glyph).size(px(16.))).when(live, |c| c.cursor_pointer().hover(|s| s.bg(hover))).when(!live, |c| c.opacity(0.4)).into_any_element()
        }
        CalendarItemKind::MonthToggle | CalendarItemKind::YearToggle => cell
            .h(px(CELL))
            .px(px(8.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(strong)
            .cursor_pointer()
            .when(state.kind() == CalendarItemKind::MonthToggle, |c| c.ml_auto())
            .when(state.kind() == CalendarItemKind::YearToggle, |c| c.mr_auto())
            .map(|c| if state.is_active() { c.bg(accent_soft).text_color(accent_ink) } else { c.hover(|s| s.bg(hover)) })
            .into_any_element(),
        CalendarItemKind::Weekday => cell.w(px(CELL)).h(px(28.)).text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(faint).into_any_element(),
        CalendarItemKind::Day => {
            let close = close.clone();
            cell.size(px(CELL))
                .text_color(if state.is_muted() { faint } else { text })
                .when(state.is_disabled(), |c| c.opacity(0.45))
                .when(state.is_today() && !state.is_active(), |c| c.text_color(accent_ink).font_weight(FontWeight::SEMIBOLD))
                .map(|c| match (state.is_active(), live) {
                    (true, _) => c.bg(palette::accent()).text_color(palette::on_accent()).font_weight(FontWeight::SEMIBOLD),
                    (false, true) => c.cursor_pointer().hover(|s| s.bg(hover)),
                    (false, false) => c,
                })
                .when(live, |c| c.on_click(move |_, _, cx| set_open(&close, Some(false), cx)))
                .into_any_element()
        }
        CalendarItemKind::Month | CalendarItemKind::Year => cell
            .h(px(40.))
            .text_color(text)
            .cursor_pointer()
            .map(|c| if state.is_active() { c.bg(palette::accent()).text_color(palette::on_accent()).font_weight(FontWeight::SEMIBOLD) } else { c.hover(|s| s.bg(hover)) })
            .into_any_element(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::AppContext;

    #[test]
    fn days_and_times_survive_the_pickers_types() {
        let day = calendar_day(NaiveDate::from_ymd_opt(2028, 2, 29).unwrap());
        assert_eq!((day.year(), day.month(), day.day()), (2028, 2, 29));
        let time = field_time(NaiveTime::from_hms_opt(23, 59, 58).unwrap());
        assert_eq!((time.hour(), time.minute(), time.second()), (23, 59, 58));
    }

    #[test]
    fn time_options_step_by_quarter_hour_and_keep_an_off_step_pick() {
        let at = |h, m| NaiveTime::from_hms_opt(h, m, 0).unwrap();
        let on_step = time_options(at(17, 0));
        assert_eq!(on_step.len(), 96);
        assert_eq!((on_step[0], on_step[95]), (at(0, 0), at(23, 45)));
        let off_step = time_options(NaiveTime::from_hms_opt(17, 7, 42).unwrap());
        assert_eq!(off_step.len(), 97);
        let ix = off_step.iter().position(|t| *t == at(17, 7)).unwrap();
        assert_eq!((off_step[ix - 1], off_step[ix + 1]), (at(17, 0), at(17, 15)));
    }

    struct Form(Entity<CalendarState>);

    impl gpui_kit::Render for Form {
        fn render(&mut self, window: &mut Window, cx: &mut gpui_kit::Context<Self>) -> impl IntoElement {
            div().size_full().child(date_field("day", &self.0, false, window, cx))
        }
    }

    // Opens the calendar, then presses lower and lower in its Monday column until a day takes the click.
    #[gpui_kit::test]
    fn clicking_a_day_picks_it(cx: &mut gpui_kit::TestAppContext) {
        cx.update(gpui_kit::init);
        let first = NaiveDate::from_ymd_opt(2028, 2, 1).unwrap();
        let (form, cx) = cx.add_window_view(|window, cx| {
            Form(cx.new(|cx| {
                let mut state = CalendarState::new(window, cx);
                state.set_date(calendar_day(first), window, cx);
                state
            }))
        });
        let mut click = |x: f32, y: f32| {
            cx.simulate_click(gpui_kit::point(px(x), px(y)), gpui_kit::Modifiers::default());
            cx.run_until_parked();
            form.read_with(cx, |form, cx| picked_day(form.0.read(cx)))
        };
        click(20., 20.);
        let picked = (0..40).map(|step| click(64., 130. + step as f32 * 9.)).find(|day| *day != Some(first)).flatten();
        assert_eq!(picked.map(|day| day.weekday()), Some(chrono::Weekday::Mon), "picked {picked:?}");
    }
}
