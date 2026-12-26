// The cards under a link to a scheduled event, a server template or an app.
use serde_json::Value;

use super::*;
use crate::discord::{self, ScheduledEvent};

const CARD_WIDTH: f32 = invite::WIDTH;

// What an event's card shows, as fetched: from its own link, or with the invite that carries it.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct EventPreview {
    pub guild: String,
    pub event: String,
    pub name: String,
    pub start: String,
    pub active: bool,
    pub over: bool,
    // Held in a voice or stage channel.
    #[serde(default)]
    pub venue: bool,
    pub place: String,
    pub interested: u32,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct TemplatePreview {
    pub name: String,
    pub description: Option<String>,
    pub uses: u64,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct AppPreview {
    pub name: String,
    pub icon: Option<String>,
    pub about: String,
    pub activity: bool,
}

// `invite` names the channel an event is held in; an event's own reply only has its id.
pub(super) fn event_preview(found: &Value, channel: Option<&str>) -> Option<EventPreview> {
    let event = discord::parse_scheduled_event(found)?;
    let place = event.location.clone().or(channel.map(str::to_owned)).unwrap_or_default();
    Some(EventPreview {
        active: event.status == ScheduledEvent::ACTIVE,
        over: matches!(event.status, ScheduledEvent::COMPLETED | ScheduledEvent::CANCELED),
        venue: event.channel_id.is_some(),
        guild: event.guild_id,
        event: event.id,
        name: event.name,
        start: event.start,
        place,
        interested: event.interested,
    })
}

pub(super) fn template_preview(found: &Value) -> Option<TemplatePreview> {
    Some(TemplatePreview {
        name: found["name"].as_str()?.to_owned(),
        description: found["description"].as_str().filter(|d| !d.is_empty()).map(str::to_owned),
        uses: found["usage_count"].as_u64().unwrap_or(0),
    })
}

// An application's flag for having an activity to launch.
const EMBEDDED: u64 = 1 << 17;

pub(super) fn app_preview(found: &Value) -> Option<AppPreview> {
    let app = found.as_array()?.first()?;
    let id = app["id"].as_str()?;
    Some(AppPreview {
        name: app["name"].as_str()?.to_owned(),
        icon: app["icon"].as_str().map(|icon| discord::app_icon_url(id, icon)),
        about: app["description"].as_str().unwrap_or_default().to_owned(),
        activity: app["flags"].as_u64().unwrap_or(0) & EMBEDDED != 0,
    })
}

// Icon, a name over a muted line, and one button: every one of these cards.
fn place_card(id: String, caption: &'static str, icon: AnyElement, name: String, detail: String, action: Option<ui::Button>, cx: &App) -> Stateful<gpui_kit::Div> {
    let text = ui::col()
        .min_h_0()
        .flex_1()
        .gap_0p5()
        .child(ui::line(name).text_size(ui::TEXT_MD).font_weight(FontWeight::MEDIUM).text_color(palette::strong(cx)))
        .child(ui::line(detail).text_size(ui::TEXT_XS).text_color(palette::muted(cx)));
    card(id, CARD_WIDTH, cx)
        .flex_col()
        .gap_2p5()
        .child(div().text_size(ui::TEXT_XS).text_color(palette::faint(cx)).child(caption))
        .child(ui::row().gap_3().child(icon).child(text).children(action.map(|a| div().flex_none().child(a))))
}

fn tile(glyph: Glyph, cx: &App) -> AnyElement {
    ui::ItemMedia::icon(glyph, palette::selected(cx), palette::muted(cx)).flex_none().into_any_element()
}

pub(super) fn event_card(id: String, event: &EventPreview, joined: bool, invite: Option<&str>, ctx: &CardContext, cx: &App) -> AnyElement {
    let when = match (event.active, event.over) {
        (true, _) => "Happening now".to_owned(),
        (_, true) => "This event has ended".to_owned(),
        _ => (ctx.stamp)(&event.start),
    };
    let interested = crate::events::interested_label(event.interested);
    let detail = [when, event.place.clone(), interested].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
    let key = SharedString::from(format!("{id}-event"));
    let (this, guild, target) = (ctx.this.clone(), event.guild.clone(), event.event.clone());
    let action = match invite.map(str::to_owned).filter(|_| !joined) {
        Some(code) => Some(ui::Button::new(key).child("Join and View Event").on_click(move |_, _, cx| {
            cx.stop_propagation();
            let (guild, target, code) = (guild.clone(), target.clone(), code.clone());
            this.update(cx, |this, cx| {
                this.show_event_after_join(guild, target);
                this.join_invite(code, cx);
            })
            .ok();
        })),
        None => joined.then(|| {
            let following = ctx.followed_events.contains(&event.event);
            let button = ui::Button::new(key);
            let button = match offer(event) {
                Offer::Join => button.child("Join"),
                Offer::Interested => button.variant(ui::ButtonVariant::Secondary).toggled(following).child(Icon::new(if following { Glyph::BellRinging } else { Glyph::Bell }).size(ui::ICON_MD)).child("Interested"),
                Offer::Details => button.variant(ui::ButtonVariant::Secondary).child("Event Details"),
            };
            button.on_click(move |_, window, cx| {
                cx.stop_propagation();
                this.update(cx, |this, cx| this.answer_event_link(guild.clone(), target.clone(), window, cx)).ok();
            })
        }),
    };
    let card = place_card(id, "Event", tile(Glyph::Calendar, cx), event.name.clone(), detail, action, cx);
    if !joined {
        return card.into_any_element();
    }
    let (this, guild, target) = (ctx.this.clone(), event.guild.clone(), event.event.clone());
    ui::pressable(card, 1.).cursor_pointer().on_click(move |_, _, cx| _ = this.update(cx, |this, cx| this.open_event_link(guild.clone(), target.clone(), cx))).into_any_element()
}

// What a linked event's button does, in a server you're in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Offer {
    Join,
    Interested,
    Details,
}

fn offer(event: &EventPreview) -> Offer {
    match (event.over, event.active, event.venue) {
        (false, true, true) => Offer::Join,
        (false, false, _) => Offer::Interested,
        _ => Offer::Details,
    }
}

pub(super) fn template_card(id: String, code: &str, template: &TemplatePreview, ctx: &CardContext, cx: &App) -> AnyElement {
    let (this, code) = (ctx.this.clone(), code.to_owned());
    let uses = match template.uses {
        1 => "1 person has used this template".to_owned(),
        n => format!("{} people have used this template", grouped(n)),
    };
    let action = ui::Button::new(SharedString::from(format!("{id}-use"))).child("Use This Template").on_click(move |_, window, cx| {
        cx.stop_propagation();
        this.update(cx, |this, cx| this.preview_template(code.clone(), window, cx)).ok();
    });
    place_card(id, "Server template", tile(Glyph::Compass, cx), template.name.clone(), template.description.clone().unwrap_or(uses), Some(action), cx).into_any_element()
}

pub(super) fn app_card(id: String, app_id: &str, app: &AppPreview, ctx: &CardContext, cx: &App) -> AnyElement {
    let icon = match &app.icon {
        Some(url) => img(url.clone()).size(px(invite::ICON)).flex_none().squircle(RADIUS_MD).into_any_element(),
        None => tile(Glyph::Apps, cx),
    };
    let button = |label: &'static str, part: &str| ui::Button::new(SharedString::from(format!("{id}-{part}"))).child(label);
    let (this, app_id) = (ctx.this.clone(), app_id.to_owned());
    let action = match app.activity {
        true => button("Launch", "launch").on_click(move |_, _, cx| {
            cx.stop_propagation();
            this.update(cx, |this, cx| this.launch_activity(app_id.clone(), cx)).ok();
        }),
        false => button("Add App", "add").on_click(move |_, _, cx| {
            cx.stop_propagation();
            this.update(cx, |this, cx| this.open_app_link(&app_id, cx)).ok();
        }),
    };
    place_card(id, "App", icon, app.name.clone(), app.about.lines().next().unwrap_or_default().to_owned(), Some(action), cx).into_any_element()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn previews_read_discords_replies() {
        let event = json!({ "id": "2", "guild_id": "1", "name": "Movie night", "status": 2, "entity_type": 2, "scheduled_start_time": "2026-12-01T19:00:00+00:00", "user_count": 4 });
        let read = event_preview(&event, Some("lounge")).unwrap();
        assert_eq!((read.name.as_str(), read.place.as_str(), read.active, read.over, read.interested), ("Movie night", "lounge", true, false, 4));
        assert_eq!(offer(&read), Offer::Details, "nowhere to join");
        assert_eq!(offer(&EventPreview { venue: true, ..read.clone() }), Offer::Join);
        assert_eq!(offer(&EventPreview { active: false, ..read.clone() }), Offer::Interested);
        assert_eq!(offer(&EventPreview { over: true, active: false, ..read }), Offer::Details);
        assert_eq!(template_preview(&json!({ "name": "Club", "description": "", "usage_count": 3 })).unwrap(), TemplatePreview { name: "Club".into(), description: None, uses: 3 });
        let app = app_preview(&json!([{ "id": "7", "name": "Trivia", "icon": "h", "description": "Quiz", "flags": 1 << 17 }])).unwrap();
        assert!(app.activity && app.icon.is_some());
        assert_eq!(app_preview(&json!([])), None);
    }
}
