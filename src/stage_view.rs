// A stage channel's view (design/explore-stage.html): the topic over the speakers' cards and the audience's
// faces, raised hands numbered in the order they went up, and a foot bar saying where you stand. Discord's
// behaviour and copy (docs/discord-stage-re.md); dark in both themes, like the call.
use std::time::Duration;

use gpui_kit::{
    AnyElement, App, Context, Div, FontWeight, MouseButton, MouseDownEvent, SharedString, Stateful, Window,
    div, prelude::*, px, relative,
};

use crate::ui::Icon;
use crate::{
    Waffle,
    call::{CONTROLS_HEIGHT, Control, DOCK_PAD, STAGE_PAD, control, control_group, stage_button, stage_icon_button, tabular},
    discord::{Channel, Guild, OnStage, VoiceState},
    icons::Glyph,
    menu::item,
    palette::{self, stage},
    stage::{STAGE, hand_queue, ordinal},
    stage_floor::Powers,
    ui::{self, Squircle},
};
use crate::part::Column;

// Where the requests badge sits on its button, the empty stage's art, an option row, and the hand badge.
// The caret beside Disconnect, in the solid look.
const STAGE_CARET: f32 = 28.;
const REQUEST_BADGE_TOP: f32 = 3.;
const REQUEST_BADGE_RIGHT: f32 = 5.;
const EMPTY_ART: f32 = 56.;
const HAND_BADGE_PAD: f32 = 5.;

// The foot bar: 12px over its 48px controls, 16px under.
const FOOT_HEIGHT: f32 = 12. + CONTROLS_HEIGHT + 16.;
const FACE: f32 = 48.;
const FACE_CELL: f32 = 88.;
const INVITE_WIDTH: f32 = 440.;

// Who's where on the stage, read once per frame.
pub(crate) struct Room<'a> {
    pub(crate) guild: &'a Guild,
    pub(crate) channel: &'a Channel,
    pub(crate) topic: Option<&'a str>,
    pub(crate) powers: Powers,
    me: OnStage,
    speakers: usize,
    // Raised hands first, numbered by their place in line, then everyone else in the order they joined.
    pub(crate) audience: Vec<(&'a VoiceState, Option<usize>)>,
    hands: usize,
}

impl Room<'_> {
    fn my_place(&self, me: &str) -> Option<usize> {
        self.audience.iter().find(|(v, _)| v.user_id == me).and_then(|(_, place)| *place)
    }
}

impl Waffle {
    pub(crate) fn render_stage(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(room) = self.room() else { return self.stage_root(cx).into_any_element() };
        let (width, _) = self.stage_size(window, cx);
        let asked = room.me == OnStage::Invited && !self.stage_ui.invite_dismissed;
        let welcome = !asked && room.topic.is_some() && !self.prefs.stage_welcomed;
        let body = match room.topic {
            Some(_) => self.stage_people(&room, width - STAGE_PAD * 2., cx),
            None => self.stage_waiting(&room, cx).into_any_element(),
        };
        self.stage_root(cx)
            .flex()
            .flex_col()
            .child(self.stage_head(self.stage_header(&room, cx), self.stage_reaches_edge(window, cx)))
            .child(body)
            .child(self.stage_foot(&room, cx))
            .when(welcome, |d| d.child(welcome_card(width, cx)))
            .when(asked, |d| d.child(self.invite_card(&room, width, cx)))
            .into_any_element()
    }

    pub(crate) fn call_is_stage(&self) -> bool {
        self.call.as_ref().is_some_and(|c| c.channel.raw_type == STAGE)
    }

    pub(crate) fn stage_call(&self) -> Option<(&Guild, &Channel)> {
        let call = self.call.as_ref().filter(|_| self.call_is_stage())?;
        let guild = self.guilds.iter().find(|g| Some(&g.id) == call.guild_id.as_ref())?;
        Some((guild, guild.channel(&call.channel.id)?))
    }

    pub(crate) fn room(&self) -> Option<Room<'_>> {
        let (guild, channel) = self.stage_call()?;
        let me = self.me.as_ref()?.id.as_str();
        let people: Vec<&VoiceState> = guild.voice_states.iter().filter(|v| v.channel_id.as_deref() == Some(channel.id.as_str())).collect();
        let queue = hand_queue(people.iter().copied());
        let rest = people.iter().copied().filter(|v| matches!(v.on_stage(), OnStage::Audience | OnStage::Invited));
        let audience: Vec<_> = queue.iter().enumerate().map(|(i, v)| (*v, Some(i + 1))).chain(rest.map(|v| (v, None))).collect();
        Some(Room {
            guild,
            channel,
            topic: guild.stage(&channel.id).map(|s| s.topic.as_str()),
            powers: Powers::of(guild, me, channel),
            me: self.my_stage_state(&guild.id).unwrap_or(OnStage::Audience),
            speakers: people.iter().filter(|v| v.on_stage() == OnStage::Speaker).count(),
            hands: queue.len(),
            audience,
        })
    }

    // Whether someone on this stage's call moderates it, for the mark on their card.
    pub(crate) fn stage_moderator(&self, user_id: &str, cx: &gpui_kit::App) -> bool {
        let Some((guild, channel)) = self.stage_call() else { return false };
        if self.me.as_ref().is_some_and(|m| m.id == user_id) {
            return guild.is_stage_moderator(user_id, channel);
        }
        // GAP: someone the member list hasn't loaded yet reads as holding no roles.
        let roles = self.members.read(cx).roles.get(&guild.id).and_then(|r| r.get(user_id)).map_or(&[][..], Vec::as_slice);
        guild.is_stage_moderator_with(user_id, roles, channel)
    }

    // The topic as the title, then who's speaking and listening; moderators can edit the topic, and anyone can
    // open the audience beside it, where the raised hands wait.
    fn stage_header(&self, room: &Room, cx: &mut Context<Self>) -> Div {
        let (title, line) = match room.topic {
            Some(topic) => (topic.to_owned(), format!("{} · {} speaking · {} in audience", room.channel.name, room.speakers, room.audience.len())),
            None => (room.channel.name.clone(), "Stage Channel".to_owned()),
        };
        let live = room.topic.is_some();
        let manage = live && room.powers.moderate;
        let (guild_id, channel_id) = (room.guild.id.clone(), room.channel.id.clone());
        let edit = stage_icon_button("stage-edit", Glyph::Pen, "Edit Stage", false, cx).occlude().on_click(cx.listener(move |this, _, window, cx| this.open_stage_topic(guild_id.clone(), channel_id.clone(), window, cx)));
        let open = self.audience_shown();
        let hands = if room.powers.seat { room.hands } else { 0 };
        let tip = audience_tip(open, hands);
        let audience = div()
            .relative()
            .flex_none()
            .child(stage_icon_button("stage-audience-toggle", Glyph::Users, "Show Audience", open, cx).tooltip_text(tip).occlude().on_click(cx.listener(|this, _, window, cx| this.toggle_audience(window, cx))))
            .when(hands > 0, |d| d.child(ui::Badge::count(hands as u32).absolute().top(px(-REQUEST_BADGE_TOP)).right(px(-REQUEST_BADGE_RIGHT))));
        ui::row()
            .h_10()
            .gap_2p5()
            .child(Icon::new(Glyph::Stage).size(ui::ICON_XL).text_color(stage::muted()))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(ui::line(title).text_size(ui::TEXT_LEAD).font_weight(FontWeight::SEMIBOLD).text_color(stage::strong()))
                    .child(ui::line(line).text_size(ui::TEXT_XS).text_color(stage::muted()).font_features(tabular())),
            )
            .when(live, |d| d.child(ui::Badge::live()))
            .when(!live, |d| d.child(self.music_button(cx)))
            .when(manage, |d| d.child(edit))
            .child(audience)
            .child(ui::Separator::new().orientation(ui::Orientation::Vertical).bg(stage::wash(0.14)))
            .child(self.chat_toggle(cx))
    }

    fn stage_people(&self, room: &Room, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let hands = match room.hands {
            0 => String::new(),
            1 => " · 1 hand raised".to_owned(),
            n => format!(" · {n} hands raised"),
        };
        let (speakers_folded, audience_folded) = (self.stage_ui.speakers_folded, self.stage_ui.audience_folded);
        let faces: Vec<AnyElement> = room.audience.iter().filter(|_| !audience_folded).map(|(state, place)| self.audience_face(state, *place, cx).into_any_element()).collect();
        ui::col().min_h_0()
            .id("stage-body")
            .flex_1()
            // lint-allow(raw-scroll): the stage body is the full-height page under the stage header, not a short box
            .overflow_y_scroll()
            .scroll_fade(ui::SCROLL_FADE)
            .px(px(STAGE_PAD))
            .pt_4()
            .pb(px(STAGE_PAD))
            .gap_10()
            .when(room.speakers > 0, |d| {
                let head = section_head("stage-speakers", Glyph::Mic, format!("Speakers · {}", room.speakers), speakers_folded, cx).on_click(cx.listener(|this, _, _, cx| {
                    this.stage_ui.speakers_folded = !this.stage_ui.speakers_folded;
                    this.redraw(Column::Main, cx);
                }));
                d.child(ui::col().gap_3p5().child(head).when(!speakers_folded, |c| c.child(self.speaker_grid(width, cx))))
            })
            .when(!room.audience.is_empty(), |d| {
                let head = section_head("stage-listeners", Glyph::Headphones, format!("Audience · {}{hands}", room.audience.len()), audience_folded, cx).on_click(cx.listener(|this, _, _, cx| {
                    this.stage_ui.audience_folded = !this.stage_ui.audience_folded;
                    this.redraw(Column::Main, cx);
                }));
                d.child(ui::col().gap_3p5().child(head).when(!audience_folded, |c| c.child(ui::row().items_stretch().flex_wrap().gap_x_2().gap_y_5().children(faces))))
            })
            .into_any_element()
    }

    // One listener: their face, a raised hand carrying its place in line, their name and why they're asked for.
    fn audience_face(&self, state: &VoiceState, place: Option<usize>, cx: &mut Context<Self>) -> ui::Control {
        let (id, open) = (state.user_id.clone(), state.user_id.clone());
        let (name, avatar) = (self.voice_name(state, cx), self.voice_avatar(state, cx));
        let why = match (place, state.on_stage()) {
            (Some(n), _) => Some(format!("{} in line", ordinal(n))),
            (None, OnStage::Invited) => Some("Invited".to_owned()),
            _ => None,
        };
        ui::Card::interactive(SharedString::from(format!("stage-face-{id}")), cx)
            .flat()
            .on_stage()
            .stacked()
            .w(px(FACE_CELL))
            .px_1()
            .py_2()
            .items_center()
            .gap_1()
            .child(ui::badged(ui::Avatar::new(avatar, FACE), FACE, ui::Shape::Round, stage::bg()).when_some(place, |face, place| face.mark(ui::Spot::TopRight, ui::avatar_badge(hand_badge(place)))))
            .child(ui::line(name).max_w(relative(1.)).text_size(ui::TEXT_XS).text_color(stage::text()))
            .children(why.map(|why| div().text_size(ui::TEXT_XXS).font_weight(FontWeight::SEMIBOLD).text_color(palette::stage::accent()).font_features(tabular()).child(why)))
            .on_click(cx.listener(move |this, e: &gpui_kit::ClickEvent, _, cx| this.open_voice_profile(&open, e.position(), cx)))
            .on_mouse_down(MouseButton::Right, cx.listener(move |this, e: &MouseDownEvent, _, cx| this.voice_user_menu(&id, None, e.position, cx)))
    }

    fn stage_waiting(&self, room: &Room, cx: &mut Context<Self>) -> Div {
        let (title, body) = match room.powers.moderate {
            true => ("Start the Stage", "Pick a topic to start the conversation."),
            false => ("Waiting for the Stage to start", "What will you be talking about today?"),
        };
        let (guild_id, channel_id) = (room.guild.id.clone(), room.channel.id.clone());
        ui::col().min_h_0()
            .flex_1()
            .items_center()
            .justify_center()
            .gap_2()
            .child(div().pb_1().child(ui::ItemMedia::icon(Glyph::Stage, stage::wash(0.08), stage::strong()).size(px(EMPTY_ART))))
            .child(div().text_size(ui::TEXT_MD).font_weight(FontWeight::SEMIBOLD).text_color(stage::strong()).child(title))
            .child(div().text_size(ui::TEXT_DETAIL).text_color(stage::muted()).child(body))
            .when(room.powers.moderate, |d| {
                d.child(div().pt_2().child(ui::Button::new("stage-start").child("Start Stage").on_click(cx.listener(move |this, _, window, cx| this.open_stage_topic(guild_id.clone(), channel_id.clone(), window, cx)))))
            })
    }

    // Where you stand, your mic (and for speakers camera and screen), the stage's own action, and the way out.
    fn stage_foot(&self, room: &Room, cx: &mut Context<Self>) -> Div {
        let live = room.topic.is_some();
        let speaker = room.me == OnStage::Speaker;
        let me = self.me.as_ref().map(|m| m.id.as_str()).unwrap_or_default();
        let say = live.then(|| say(room, room.my_place(me), self.muted || self.deafened));
        ui::row()
            .flex_none()
            .gap_3()
            .px(px(STAGE_PAD))
            .pt_3()
            .pb_4()
            .child(div().flex_1().min_w_0().children(say))
            .child(control_group(cx).child(self.mic_control(true, cx)).when(speaker, |g| g.child(self.camera_control(true, cx)).child(self.share_control(true, cx))))
            .when(live, |d| d.child(control_group(cx).children(self.stage_actions(room, cx))))
            .child(self.disconnect_control(room, cx))
    }

    fn stage_actions(&self, room: &Room, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let (guild_id, channel_id) = (room.guild.id.clone(), room.channel.id.clone());
        if room.me == OnStage::Speaker {
            let leave = control("stage-leave-stage", Glyph::ArrowLineDown, "Leave the Stage", Control::Rest, true).on_click(cx.listener(move |this, _, _, cx| this.leave_the_stage(&guild_id, &channel_id, cx)));
            return vec![leave.into_any_element()];
        }
        if room.me == OnStage::Invited {
            let (guild, channel) = (guild_id.clone(), channel_id.clone());
            let accept = wide_action("stage-accept", "Accept").on_click(cx.listener(move |this, _, _, cx| this.set_my_suppress(&guild, &channel, false, false, cx)));
            let decline = control("stage-decline", Glyph::X, "Decline", Control::Rest, true).on_click(cx.listener(move |this, _, _, cx| this.set_my_suppress(&guild_id, &channel_id, true, false, cx)));
            return vec![accept.into_any_element(), decline.into_any_element()];
        }
        let suppressed = matches!(room.me, OnStage::Audience | OnStage::HandRaised);
        let speak = (room.powers.seat && suppressed).then(|| {
            let (guild_id, channel_id) = (guild_id.clone(), channel_id.clone());
            wide_action("stage-speak", "Speak on Stage").on_click(cx.listener(move |this, _, _, cx| this.set_my_suppress(&guild_id, &channel_id, false, false, cx))).into_any_element()
        });
        let raised = room.me == OnStage::HandRaised;
        let can_ask = room.powers.ask;
        let tip = match (can_ask, raised) {
            (false, _) => "Raise Hand Disabled",
            (true, true) => "Cancel Request",
            (true, false) => "Request to Speak",
        };
        let hand = control("stage-hand", Glyph::Hand, tip, if raised { Control::Active } else { Control::Rest }, can_ask)
            .when(can_ask, |b| b.on_click(cx.listener(move |this, _, _, cx| this.raise_hand(&guild_id, &channel_id, !raised, cx))));
        speak.into_iter().chain([hand.into_any_element()]).collect()
    }

    // The red button leaves quietly; a moderator's chevron beside it ends the stage for everyone.
    fn disconnect_control(&self, room: &Room, cx: &mut Context<Self>) -> AnyElement {
        let (guild_id, channel_id) = (room.guild.id.clone(), room.channel.id.clone());
        let can_end = room.powers.end && room.topic.is_some();
        let leave = ui::Button::new("stage-disconnect").variant(ui::ButtonVariant::Destructive)
            .h(px(CONTROLS_HEIGHT))
            .px_3p5()
            .child(Icon::new(Glyph::CallEnd).size(ui::ICON_XL))
            .tooltip(ui::Tooltip::text("Disconnect Quietly"))
            .on_click(cx.listener(move |this, _, _, cx| this.disconnect_from_stage(guild_id.clone(), channel_id.clone(), cx)));
        if !can_end {
            return ui::capsule(leave, ui::RADIUS_MD).into_any_element();
        }
        let channel_id = room.channel.id.clone();
        let more = ui::Button::new("stage-disconnect-more").variant(ui::ButtonVariant::Destructive)
            .h(px(CONTROLS_HEIGHT))
            .child(Icon::new(Glyph::ChevronUpBold).size(ui::ICON_XS))
            .tooltip(ui::Tooltip::text("More ways to leave"))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    let channel_id = channel_id.clone();
                    let end = item("End Stage for Everyone", move |this, _, cx| this.open_end_stage(channel_id.clone(), cx)).icon(Glyph::Stage).danger().entry();
                    this.open_menu(e.position, vec![end], cx);
                }),
            );
        ui::ButtonGroup::new().outer(crate::call::leave_radius()).item(ui::capsule(leave, ui::RADIUS_MD)).item(ui::capsule(more, ui::RADIUS_MD).px_0().w(px(crate::call::leave_caret(STAGE_CARET)))).into_any_element()
    }

    // A card over the stage rather than Discord's modal. Not Now only puts it away: the foot bar keeps Accept and
    // Decline.
    fn invite_card(&self, room: &Room, stage_width: f32, cx: &mut Context<Self>) -> AnyElement {
        let place = room.topic.map(str::to_owned).unwrap_or_else(|| room.channel.name.clone());
        let width = (stage_width - 24.).min(INVITE_WIDTH);
        let (accept_guild, accept_channel) = (room.guild.id.clone(), room.channel.id.clone());
        let card = ui::PopoverContent::stage(cx)
            .flex_row()
            .items_center()
            .id("stage-invite")
            .occlude()
            .absolute()
            .left(px((stage_width - width) / 2.))
            .bottom(px(FOOT_HEIGHT + 8.))
            .w(px(width))
            .py_3()
            .pl_3p5()
            .pr_3()
            .gap_3()
            .child(ui::ItemMedia::icon(Glyph::Stage, stage::wash(0.08), stage::strong()))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().text_size(ui::TEXT_SM).font_weight(FontWeight::SEMIBOLD).text_color(stage::strong()).child("You have been invited to speak."))
                    .child(
                        ui::row()
                            .gap_1()
                            .text_size(ui::TEXT_XS)
                            .text_color(stage::muted())
                            .child(div().flex_none().child("Join the speakers in"))
                            .child(Icon::new(Glyph::Stage).size(ui::ICON_XS))
                            .child(ui::line(place)),
                    )
                    .children(self.hidden_listeners().map(|line| div().text_size(ui::TEXT_XS).text_color(stage::muted()).child(line))),
            )
            .child(stage_button("stage-invite-later", "Not Now", cx).on_click(cx.listener(|this, _, _, cx| {
                this.stage_ui.invite_dismissed = true;
                this.redraw(Column::Main, cx);
            })))
            .child(ui::Button::new("stage-invite-accept").child("Accept").on_click(cx.listener(move |this, _, _, cx| this.set_my_suppress(&accept_guild, &accept_channel, false, false, cx))));
        ui::rise(card.transform_origin(gpui_kit::point(relative(0.5), relative(1.))), "stage-invite", Duration::ZERO).into_any_element()
    }
}

// A section's label over its people, sentence case, counts in tabular figures; a click folds it.
fn section_head(id: &'static str, glyph: Glyph, label: String, folded: bool, _cx: &App) -> Stateful<Div> {
    ui::row()
        .id(id)
        .gap_1p5()
        .cursor_pointer()
        .text_size(ui::TEXT_XS)
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(stage::muted())
        .hover(|s| s.text_color(stage::strong()))
        .font_features(tabular())
        .child(Icon::new(glyph).size(ui::ICON_SM))
        .child(ui::line(label))
        .child(Icon::new(if folded { Glyph::ChevronRight } else { Glyph::ChevronDown }).size(ui::ICON_XS))
}

// Discord's words for the audience button; whoever answers requests hears how many wait.
fn audience_tip(open: bool, hands: usize) -> String {
    let what = if open { "Hide Audience" } else { "Show Audience" };
    match hands {
        0 => what.to_owned(),
        1 => format!("{what}, 1 request to speak pending"),
        n => format!("{what}, {n} requests to speak pending"),
    }
}

// The first time on a stage: what being in the audience means.
// lint-allow(custom-component): built on ui::PopoverContent, placed over the stage's foot as the invite card is
fn welcome_card(stage_width: f32, cx: &mut Context<Waffle>) -> AnyElement {
    let width = (stage_width - 24.).min(INVITE_WIDTH);
    let line = |glyph: Glyph, text: &'static str| ui::row().items_start().gap_2().child(Icon::new(glyph).size(ui::ICON_MD).flex_none().text_color(palette::accent_mark())).child(div().flex_1().min_w_0().child(text));
    let card = ui::PopoverContent::stage(cx)
        .id("stage-welcome")
        .occlude()
        .absolute()
        .left(px((stage_width - width) / 2.))
        .bottom(px(FOOT_HEIGHT + 8.))
        .w(px(width))
        .p_4()
        .gap_3()
        .text_size(ui::TEXT_SM)
        .text_color(stage::text())
        .child(div().text_size(ui::TEXT_MD).font_weight(FontWeight::SEMIBOLD).text_color(stage::strong()).child("Welcome to Stages!"))
        .child(line(Glyph::MicOff, "Your mic will be muted unless you are invited to speak."))
        .child(line(Glyph::CallEnd, "You can leave and rejoin anytime without making noise."))
        .child(line(Glyph::Hand, "Request to speak to join the conversation!"))
        .child(ui::row().justify_end().child(ui::Button::new("stage-welcome-done").child("Got it!").on_click(cx.listener(|this, _, _, cx| this.update_prefs(cx, |p| p.stage_welcomed = true)))));
    ui::rise(card.transform_origin(gpui_kit::point(relative(0.5), relative(1.))), "stage-welcome", Duration::ZERO).into_any_element()
}

// The raised hand on a face, carrying its place in line.
fn hand_badge(place: usize) -> ui::Badge {
    ui::Badge::empty()
        .h(ui::LINE_LEAD)
        .min_w(ui::LINE_LEAD)
        .pl(px(HAND_BADGE_PAD))
        .pr_1p5()
        .rounded_full()
        .gap_0p5()
        .text_size(ui::TEXT_XS)
        .font_weight(FontWeight::BOLD)
        .font_features(tabular())
        .child(Icon::new(Glyph::Hand).size(ui::ICON_XS))
        .child(place.to_string())
}

// What the foot bar says about you, its title in the accent when you're waiting on someone.
fn say(room: &Room, place: Option<usize>, muted: bool) -> Div {
    let (title, detail) = match (room.me, place) {
        (OnStage::Speaker, _) => ("You're a speaker".to_owned(), if muted { "You're muted. Unmute when it's your turn." } else { "Everyone on the Stage hears you." }),
        (OnStage::Invited, _) => ("Invited to speak".to_owned(), "Accept to join the speakers."),
        (OnStage::HandRaised, Some(n)) => (format!("Hand raised, {} in line", ordinal(n)), "Moderators can see your request. Press the hand again to lower it."),
        _ if !room.powers.ask => ("You're in the audience".to_owned(), "Moderators turned off requests to speak."),
        _ => ("You're in the audience".to_owned(), "Your mic will be muted unless you are invited to speak."),
    };
    let asks = matches!(room.me, OnStage::Invited | OnStage::HandRaised);
    div()
        .text_size(ui::TEXT_XS)
        .text_color(stage::muted())
        .font_features(tabular())
        .child(ui::line(title).text_size(ui::TEXT_SM).font_weight(FontWeight::SEMIBOLD).text_color(if asks { palette::stage::accent() } else { stage::strong() }))
        .child(ui::line(detail))
}

// .cbtn.wide: a control with its words, for the action that changes where you stand.
fn wide_action(id: &'static str, label: &'static str) -> ui::Pressable {
    ui::pressable(div().id(id), 0.92)
        .h(px(CONTROLS_HEIGHT - DOCK_PAD * 2.))
        .px_3p5()
        .flex_none()
        .squircle(10.)
        .flex()
        .items_center()
        .gap_2()
        .text_color(gpui_kit::white())
        .text_size(ui::TEXT_SM)
        .font_weight(FontWeight::SEMIBOLD)
        .cursor_pointer()
        .hover(|s| s.bg(stage::wash(0.08)))
        .child(Icon::new(Glyph::MicFill).size(ui::ICON_XL))
        .child(label)
}
