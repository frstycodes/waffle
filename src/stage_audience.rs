//! The stage's audience beside it (Discord's Audience side panel): who asks to speak and who listens, searched,
//! opened from the stage's header in the voice chat's place.

use std::rc::Rc;

use gpui_kit::{
    AnyElement, App, AppContext, Context, Div, Entity, FontWeight, MouseButton, MouseDownEvent, SharedString, Window,
    component::{
        ActiveTheme,
        input::{InputEvent, InputState},
    },
    prelude::*,
    px, uniform_list,
};

use crate::{
    Waffle,
    discord::{OnStage, VoiceState},
    icons::Glyph,
    illustration::Illustration,
    layout::HEADER_HEIGHT,
    palette,
    part::Column,
    stage::{ordinal, requests_allowed},
    stage_view::Room,
    ui::{self, RowHeight},
};

const ROW: f32 = 48.;
const FACE: f32 = 32.;

pub(crate) struct AudiencePanel {
    pub(crate) open: bool,
    search: Entity<InputState>,
    // The place it was opened for, so another stage doesn't inherit the search.
    channel_id: String,
}

#[derive(Clone)]
struct Person {
    id: String,
    name: SharedString,
    avatar: String,
    place: Option<usize>,
    invited: bool,
    // Asked under a second ago (`Waffle::hand_is_fresh`).
    fresh: bool,
}

#[derive(Clone)]
enum Row {
    Head(SharedString),
    // A raised hand or an invite pending, with its answers for whoever may give them.
    Asking(Person),
    Listener(Person),
}

// "Audience · 12", or "Audience · 2 of 12" while searching.
fn head(title: &str, shown: usize, total: usize, searching: bool) -> SharedString {
    match searching {
        true => format!("{title} · {shown} of {total}").into(),
        false => format!("{title} · {total}").into(),
    }
}

// The panel's rows for `query`: the requests first, where they're ours to answer, then everyone listening.
fn rows(asking: Vec<Person>, listeners: Vec<Person>, query: &str) -> Vec<Row> {
    let query = query.trim().to_lowercase();
    let found = |people: Vec<Person>| -> (usize, Vec<Person>) {
        let total = people.len();
        (total, people.into_iter().filter(|p| p.name.to_lowercase().contains(&query)).collect())
    };
    let mut out = Vec::new();
    for (title, people, row) in [("Requests to Speak", asking, Row::Asking as fn(Person) -> Row), ("Audience", listeners, Row::Listener)] {
        let (total, people) = found(people);
        if people.is_empty() {
            continue;
        }
        out.push(Row::Head(head(title, people.len(), total, !query.is_empty())));
        out.extend(people.into_iter().map(row));
    }
    out
}

impl Waffle {
    pub(crate) fn audience_shown(&self) -> bool {
        let Some(panel) = self.stage_ui.audience.as_ref().filter(|p| p.open) else { return false };
        self.call_is_stage() && self.call.as_ref().is_some_and(|c| c.channel.id == panel.channel_id)
    }

    // 0 closed to 1 open, on the voice chat's own spring.
    pub(crate) fn audience_reveal(&self, window: &mut Window, cx: &mut App) -> f32 {
        let target = if self.audience_shown() { 1. } else { 0. };
        gpui_kit::base::spring("stage-audience-reveal", target, gpui_kit::base::Spring::new(ui::DUR_PANEL), window, cx)
    }

    // One panel beside the stage at a time: opening the audience closes the chat.
    pub(crate) fn toggle_audience(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let open = !self.audience_shown();
        let Some(channel_id) = self.call.as_ref().map(|c| c.channel.id.clone()) else { return };
        if !open {
            if let Some(panel) = &mut self.stage_ui.audience {
                panel.open = false;
            }
            return self.redraw(Column::Main, cx);
        }
        self.call_chat = false;
        if self.stage_ui.audience.as_ref().is_none_or(|p| p.channel_id != channel_id) {
            let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search audience"));
            cx.subscribe(&search, |this, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.redraw(Column::Main, cx);
                }
            })
            .detach(); // lint-allow(detached-task): the subscription ends with the search input it watches
            self.stage_ui.audience = Some(AudiencePanel { open, search, channel_id });
        }
        if let Some(panel) = &mut self.stage_ui.audience {
            panel.open = true;
        }
        self.redraw(Column::Main, cx);
    }

    fn stage_person(&self, state: &VoiceState, place: Option<usize>, cx: &App) -> Person {
        Person {
            name: self.voice_name(state, cx),
            avatar: self.voice_avatar(state, cx),
            place,
            invited: state.on_stage() == OnStage::Invited,
            fresh: self.hand_is_fresh(&state.user_id),
            id: state.user_id.clone(),
        }
    }

    pub(crate) fn audience_drawer(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let panel = self.stage_ui.audience.as_ref()?;
        let room = self.room()?;
        let asks = |v: &VoiceState, place: Option<usize>| room.powers.seat && (place.is_some() || v.on_stage() == OnStage::Invited);
        let (asking, listening): (Vec<_>, Vec<_>) = room.audience.iter().partition(|(v, place)| asks(v, *place));
        let people = |list: Vec<&(&VoiceState, Option<usize>)>| list.into_iter().map(|(v, place)| self.stage_person(v, *place, cx)).collect::<Vec<_>>();
        let query = panel.search.read(cx).value().to_string();
        let rows = rows(people(asking), people(listening), &query);
        let theme = cx.theme().clone();
        let close = ui::Button::new("stage-audience-close").variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::IconSm).icon(Glyph::X).tooltip_text("Hide Audience").occlude().on_click(cx.listener(|this, _, window, cx| this.toggle_audience(window, cx)));
        let head = ui::row()
            .h(px(HEADER_HEIGHT))
            .flex_none()
            .pl_4()
            .pr_2()
            .gap_2()
            .window_control_area(gpui_kit::WindowControlArea::Drag)
            .border_b_1()
            .border_color(theme.sidebar_border)
            .child(ui::Icon::new(Glyph::Users).size(ui::ICON_XL).text_color(theme.muted_foreground))
            .child(ui::line("Audience").flex_1().font_weight(FontWeight::MEDIUM).text_color(palette::strong(cx)))
            .child(close)
            .child(self.caption_clearance(true))
            .map(|bar| ui::drag_through(bar, None));
        let body = match rows.is_empty() {
            true => audience_empty(room.audience.is_empty(), cx).into_any_element(),
            false => self.audience_list(rows, &room, cx),
        };
        let allow = (room.powers.open_requests && room.topic.is_some()).then(|| self.allow_requests_row(&room, cx));
        Some(
            ui::col()
                .relative()
                .size_full()
                .bg(theme.background)
                .border_l_1()
                .border_color(theme.sidebar_border)
                .child(head)
                .child(ui::col().flex_none().gap_2().p_3().child(ui::InputGroup::search("stage-audience-search", &panel.search, cx)).children(allow))
                .child(ui::col().flex_1().min_h_0().child(body))
                .child(self.resize_handle(crate::Edge::CallChat, cx))
                .into_any_element(),
        )
    }

    fn audience_list(&self, rows: Vec<Row>, room: &Room, cx: &mut Context<Self>) -> AnyElement {
        let (this, rows, place) = (cx.weak_entity(), Rc::new(rows), (room.guild.id.clone(), room.channel.id.clone()));
        let count = rows.len();
        uniform_list("stage-audience", count, move |range, _, cx| {
            rows[range]
                .iter()
                .map(|row| match row {
                    Row::Head(label) => ui::row().h(px(ROW)).items_end().px_3().pb_1p5().text_size(ui::TEXT_XS).font_weight(FontWeight::SEMIBOLD).text_color(palette::muted(cx)).child(ui::line(label.clone())).into_any_element(),
                    Row::Asking(person) => person_row(person, Some(&place), this.clone(), cx),
                    Row::Listener(person) => person_row(person, None, this.clone(), cx),
                })
                .collect()
        })
        .scroll_fade(ui::SCROLL_FADE)
        .size_full()
        .px_1()
        .into_any_element()
    }

    // Whether @everyone may ask, for whoever may change it.
    fn allow_requests_row(&self, room: &Room, cx: &mut Context<Self>) -> AnyElement {
        let allowed = requests_allowed(room.guild, &room.channel.overwrites);
        let (guild_id, channel_id) = (room.guild.id.clone(), room.channel.id.clone());
        ui::Item::new("stage-allow-requests", "Allow requests from @everyone", cx)
            .subtitle(ui::line("Turn off to stop new hands going up."))
            .height(RowHeight::Exact(ROW))
            .trailing(ui::Switch::new("stage-allow-switch").checked(allowed))
            .on_click(cx.listener(move |this, _, _, cx| this.allow_requests(&guild_id, &channel_id, !allowed, cx)))
            .into_any_element()
    }
}

// One person: a click opens their profile, a right click their menu. `place` is the server and stage, for the
// answers to their request.
fn person_row(person: &Person, place: Option<&(String, String)>, this: gpui_kit::WeakEntity<Waffle>, cx: &App) -> AnyElement {
    let id = person.id.clone();
    let detail = match (person.place, person.invited) {
        (Some(n), _) => Some(format!("{} in line", ordinal(n))),
        (None, true) => Some("Invited, waiting for them to accept".to_owned()),
        (None, false) => None,
    };
    let answers = place.map(|(guild_id, channel_id)| {
        let answer = |yes: bool| {
            let (this, guild_id, channel_id, id) = (this.clone(), guild_id.clone(), channel_id.clone(), id.clone());
            move |_: &gpui_kit::ClickEvent, _: &mut Window, cx: &mut App| {
                cx.stop_propagation();
                this.update(cx, |this, cx| this.answer_request(&guild_id, &channel_id, &id, yes, cx)).ok();
            }
        };
        let invite = ui::Button::new(SharedString::from(format!("stage-invite-{id}")))
            .size(ui::ButtonSize::Sm)
            .child(if person.invited { "Invite Sent" } else { "Invite to Speak" })
            .disabled(person.invited || person.fresh)
            .when(!person.invited && !person.fresh, |b| b.on_click(answer(true)));
        let dismiss = ui::Button::new(SharedString::from(format!("stage-dismiss-{id}"))).variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::IconSm).icon(Glyph::X).tooltip_text("Dismiss").on_click(answer(false));
        ui::row().flex_none().gap_1().child(invite).child(dismiss)
    });
    let (open, menu) = ((this.clone(), id.clone()), (this, id.clone()));
    ui::Item::new(SharedString::from(format!("stage-person-{id}")), person.name.clone(), cx)
        .lead(ui::Avatar::new(person.avatar.clone(), FACE))
        .when_some(detail, |r, detail| r.subtitle(ui::line(detail)))
        .when_some(answers, |r, answers| r.trailing(answers))
        .height(RowHeight::Exact(ROW))
        .on_click(move |e, _, cx| {
            open.0.update(cx, |this, cx| this.open_voice_profile(&open.1, e.position(), cx)).ok();
        })
        .on_mouse_down(MouseButton::Right, move |e: &MouseDownEvent, _, cx| {
            menu.0.update(cx, |this, cx| this.voice_user_menu(&menu.1, None, e.position, cx)).ok();
        })
        .into_any_element()
}

fn audience_empty(nobody: bool, cx: &App) -> Div {
    match nobody {
        true => ui::Empty::new("stage-audience-empty", Illustration::FriendsOnline, "No listeners yet", "Audience members will show up here.", cx),
        false => ui::Empty::new("stage-audience-none", Illustration::SearchEmpty, "Nobody found", "Try another name.", cx),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn person(name: &str) -> Person {
        Person { id: name.into(), name: name.to_owned().into(), avatar: String::new(), place: None, invited: false, fresh: false }
    }

    fn shown(rows: Vec<Row>) -> Vec<String> {
        rows.into_iter()
            .map(|r| match r {
                Row::Head(label) => format!("[{label}]"),
                Row::Asking(p) | Row::Listener(p) => p.name.to_string(),
            })
            .collect()
    }

    #[test]
    fn the_panel_lists_requests_then_listeners_and_counts_what_a_search_finds() {
        let people = || (vec![person("Jun")], vec![person("Rosa"), person("June")]);
        let (asking, listening) = people();
        assert_eq!(shown(rows(asking, listening, "")), ["[Requests to Speak · 1]", "Jun", "[Audience · 2]", "Rosa", "June"]);
        let (asking, listening) = people();
        assert_eq!(shown(rows(asking, listening, " JUNE ")), ["[Audience · 1 of 2]", "June"]);
        let (asking, listening) = people();
        assert!(rows(asking, listening, "zz").is_empty());
    }
}
