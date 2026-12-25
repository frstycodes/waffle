// The card over a server's channel list while an event or a stage is on: what it is, who's speaking and the way in.
use crate::ui::Icon;
use super::*;

// How many speakers' faces it and an event show.
const SPEAKER_FACES: usize = 3;
const FACE: f32 = 20.;

#[derive(Debug)]
pub(super) enum Live<'a> {
    Event(&'a ScheduledEvent),
    Stage(&'a discord::StageInstance),
}

// The event that's on, else a stage nobody made an event for. `closed` holds the ones you closed.
pub(super) fn live_now<'a>(guild: &'a Guild, me: &str, closed: impl Fn(&str, &str) -> bool) -> Option<Live<'a>> {
    let on: Vec<&ScheduledEvent> = listed(guild, me).into_iter().filter(|e| e.status == ScheduledEvent::ACTIVE).collect();
    if let Some(event) = on.iter().find(|e| !closed("event", &e.id)) {
        return Some(Live::Event(event));
    }
    let seen = |id: &str| guild.channel(id).is_some_and(|c| guild.channel_permissions(me, c) & discord::VIEW_CHANNEL != 0);
    let has_event = |id: &str| on.iter().any(|e| e.channel_id.as_deref() == Some(id));
    guild.stage_instances.iter().find(|s| !closed("stage", &s.id) && !has_event(&s.channel_id) && seen(&s.channel_id)).map(Live::Stage)
}

fn there<'a>(guild: &'a Guild, channel: &discord::Channel) -> Vec<&'a discord::VoiceState> {
    guild.voice_states.iter().filter(|v| v.channel_id.as_deref() == Some(channel.id.as_str())).collect()
}

impl Waffle {
    pub(super) fn live_card(&self, guild: &Guild, cx: &mut Context<Self>) -> Option<AnyElement> {
        let live = live_now(guild, self.my_id(), |kind, id| self.notice_closed(kind, id))?;
        let (title, channel, close) = match live {
            Live::Event(event) => (event.name.clone(), event.channel_id.clone(), self.notice_close("event", &event.id, cx)),
            Live::Stage(stage) => (stage.topic.clone(), Some(stage.channel_id.clone()), self.notice_close("stage", &stage.id, cx)),
        };
        let channel = channel.and_then(|c| guild.channel(&c)).cloned();
        let there = |c: &discord::Channel| there(guild, c);
        let (lead, place) = match (&channel, &live) {
            (Some(c), _) if is_stage(c) => {
                let audience = there(c).iter().filter(|v| v.on_stage() != discord::OnStage::Speaker).count();
                (crate::sidebar::channel_glyph(c), format!("{} · {audience} in audience", c.name))
            }
            (Some(c), _) => (crate::sidebar::channel_glyph(c), format!("{} · {} in voice", c.name, there(c).len())),
            (None, Live::Event(event)) => (Icon::new(Glyph::MapPoint), self.event_place(event)),
            (None, Live::Stage(_)) => return None,
        };
        let details = match live {
            Live::Event(event) => Some((event.guild_id.clone(), event.id.clone())),
            Live::Stage(_) => None,
        };
        let way_in = match (&channel, &details) {
            // Already there: nothing to press.
            (Some(c), _) if there(c).iter().any(|v| v.user_id == self.my_id()) => None,
            (Some(c), _) => {
                let locked = !self.may_join(c);
                let label = if locked { "Channel Locked" } else if is_stage(c) { "Listen In" } else { "Join" };
                let join = c.clone();
                Some(ui::Button::new("events-live-join").size(ui::ButtonSize::Sm).w_full().child(label).disabled(locked).on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.join_voice(join.clone(), cx);
                })))
            }
            // The card's own click opens them.
            (None, Some(_)) => Some(ui::Button::new("events-live-details").variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::Sm).w_full().child("Event Details")),
            (None, None) => None,
        };
        let speakers = channel.as_ref().filter(|c| is_stage(c)).and_then(|c| speakers(guild, &c.id, palette::surface(palette::Level::Group, cx), cx));
        let (strong, muted) = (palette::strong(cx), palette::muted(cx));
        let card = ui::Card::new(cx)
            .id("events-live-card")
            .flex_none()
            .p_3()
            .gap_2()
            .cursor_pointer()
            .child(ui::row().gap_2().child(ui::Badge::live()).child(ui::line(title).flex_1().font_weight(FontWeight::SEMIBOLD).text_color(strong)).child(close))
            .child(ui::row().gap_1().text_size(ui::TEXT_XS).text_color(muted).child(lead.size(ui::ICON_SM).flex_none()).child(ui::line(place)))
            .children(speakers)
            .children(way_in)
            .on_click(cx.listener(move |this, _, window, cx| match (&details, &channel) {
                (Some((guild, event)), _) => this.open_event_details(guild.clone(), event.clone(), cx),
                (None, Some(stage)) => this.press_channel(stage.clone(), window, cx),
                (None, None) => {}
            }));
        Some(ui::col().flex_none().pb_2().child(card).into_any_element())
    }
}

// A live stage's speakers: a few faces and how many more. `ring` is the surface they sit on.
pub(super) fn speakers(guild: &Guild, channel: &str, ring: gpui_kit::Hsla, cx: &App) -> Option<AnyElement> {
    let speakers: Vec<&discord::VoiceState> = guild.voice_states.iter().filter(|v| v.channel_id.as_deref() == Some(channel) && v.on_stage() == discord::OnStage::Speaker).collect();
    if speakers.is_empty() {
        return None;
    }
    let faces = speakers.iter().take(SPEAKER_FACES).filter_map(|v| v.user.as_ref().map(|u| u.avatar.clone()));
    let more = speakers.len().saturating_sub(SPEAKER_FACES);
    let label = match (more, speakers.len()) {
        (0, 1) => "1 Speaker".to_owned(),
        (0, n) => format!("{n} Speakers"),
        (more, _) => format!("+{more} Speakers"),
    };
    Some(
        ui::row()
            .gap_2()
            .text_size(ui::TEXT_XS)
            .text_color(palette::muted(cx))
            .child(ui::AvatarGroup::new(faces, FACE, ring).flex_none())
            .child(ui::line(label))
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stage_without_an_event_gets_its_own_card() {
        let stage = discord::parse_channel(&json!({ "id": "s", "type": 13, "name": "hall" }), "g").expect("a stage");
        let everyone = discord::Role { id: "g".into(), permissions: discord::VIEW_CHANNEL, ..Default::default() };
        let mut guild = Guild { id: "g".into(), channels: vec![stage], roles: vec![everyone], ..Default::default() };
        guild.stage_instances = vec![discord::StageInstance { id: "i".into(), channel_id: "s".into(), topic: "Town hall".into(), ..Default::default() }];
        assert!(matches!(live_now(&guild, "me", |_, _| false), Some(Live::Stage(s)) if s.id == "i"));
        assert!(live_now(&guild, "me", |kind, _| kind == "stage").is_none());
        guild.events = vec![ScheduledEvent { id: "e".into(), channel_id: Some("s".into()), status: ScheduledEvent::ACTIVE, entity_type: ScheduledEvent::STAGE, ..Default::default() }];
        assert!(matches!(live_now(&guild, "me", |_, _| false), Some(Live::Event(e)) if e.id == "e"));
        assert!(live_now(&guild, "me", |kind, _| kind == "event").is_none(), "closing the event's card doesn't bring up the stage's");
        guild.roles[0].permissions = 0;
        guild.events.clear();
        assert!(live_now(&guild, "me", |_, _| false).is_none(), "a stage you can't see");
    }
}
