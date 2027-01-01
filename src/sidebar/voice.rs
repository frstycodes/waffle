// People in a voice channel's rows, and the card a streamer's row opens.
use crate::ui::Icon;
use super::*;

// A stage lists only its speakers; everyone else folds into one row, as Discord's does.
pub(super) fn audience_row(count: usize, cx: &App) -> Div {
    ui::row()
        .h(px(VOICE_ROW))
        .flex_none()
        .pl(px(AUDIENCE_INDENT))
        .pr_2()
        .gap_2()
        .font_weight(FontWeight::NORMAL)
        .text_color(palette::muted(cx))
        .child(Icon::new(Glyph::Headphones).size(ui::ICON_MD).flex_none())
        .child(ui::line(format!("{count} in audience")).flex_1())
}

// A voice occupant's avatar in its decoration, which plays while they speak; then a green ring sits 1px clear
// of it, as Discord's does, and while their soundboard sound plays the ring takes the accent, as their call
// tile does.
pub(super) fn speaking_avatar(user_id: &str, avatar: &str, decoration: Option<&str>, talking: bool, sounding: bool, cx: &App) -> Div {
    let ring = if sounding { Some(palette::accent_mark()) } else { talking.then(|| palette::status_in(crate::discord::Status::Online, cx)) };
    let mark = ring.map(|color| ui::speaking_ring(VOICE_AVATAR, color));
    let face = crate::profile::speaking_face(&format!("voice-{user_id}"), avatar, decoration, VOICE_AVATAR, talking, None, palette::surface(palette::Level::Sidebar, cx));
    div().relative().flex_none().size(px(VOICE_AVATAR)).child(face).children(mark)
}

// What a voice occupant's row shows at its end, as Discord's: their mute and deafen (server ones red),
// then camera, then LIVE. Speaking shows as a ring on the avatar instead.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum VoiceMark {
    ServerMuted,
    ServerDeafened,
    Live,
    Camera,
    // Muted by you, for you alone.
    MutedForMe,
    Muted,
    Deafened,
}

// The limit a voice row shows, and whether cameras set the terms; None without one.
fn capacity_limit(user_limit: u32, video_cap: u32, video: bool) -> Option<(u32, bool)> {
    let capped = video && video_cap > 0;
    match (user_limit, capped) {
        (0, false) => None,
        (0, true) => Some((video_cap, true)),
        (n, true) => Some((n.min(video_cap), true)),
        (n, false) => Some((n, false)),
    }
}

impl VoiceMark {
    // What Discord calls the mark under the pointer; camera and LIVE say themselves.
    fn tip(self) -> Option<&'static str> {
        Some(match self {
            VoiceMark::ServerMuted => "Server Muted",
            VoiceMark::ServerDeafened => "Server Deafened",
            VoiceMark::MutedForMe => "Muted for me",
            VoiceMark::Muted => "Muted",
            VoiceMark::Deafened => "Deafened",
            VoiceMark::Live | VoiceMark::Camera => return None,
        })
    }

    // The mark's element, saying what it means under the pointer.
    pub(crate) fn with_tip(self, user_id: &str, mark: Div) -> AnyElement {
        let Some(tip) = self.tip() else { return mark.into_any_element() };
        mark.id(SharedString::from(format!("mark-{tip}-{user_id}"))).tooltip(move |window, cx| ui::Tooltip::new(tip).build(window, cx)).into_any_element()
    }
}

// Deafening yourself also mutes you, so a self-deafen shows both marks, as Discord's list does; a
// server deafen alone shows only its own, and a server mute and deafen together show both.
pub(crate) fn voice_marks(state: &crate::discord::VoiceState) -> Vec<VoiceMark> {
    // The mic slot and the headphones slot fill on their own, so a server mute shows beside a server
    // deafen. `muted` and `deafened` include the server's flags, so only a self-deafen fills the mic slot.
    let mic = match (state.server_muted, state.muted || (state.deafened && !state.server_deafened)) {
        (true, _) => Some(VoiceMark::ServerMuted),
        (false, true) => Some(VoiceMark::Muted),
        _ => None,
    };
    let ears = match (state.server_deafened, state.deafened) {
        (true, _) => Some(VoiceMark::ServerDeafened),
        (false, true) => Some(VoiceMark::Deafened),
        _ => None,
    };
    let mut marks: Vec<VoiceMark> = mic.into_iter().chain(ears).collect();
    if state.camera {
        marks.push(VoiceMark::Camera);
    }
    if state.streaming {
        marks.push(VoiceMark::Live);
    }
    marks
}

// The same with your own mute of them, which outranks theirs and gives way to the server's.
pub(crate) fn marks_with_mine(state: &crate::discord::VoiceState, local_muted: bool) -> Vec<VoiceMark> {
    let mut marks = voice_marks(state);
    if local_muted && !state.server_muted {
        marks.retain(|m| *m != VoiceMark::Muted);
        marks.insert(0, VoiceMark::MutedForMe);
    }
    marks
}

pub(crate) fn voice_mark_for(state: &crate::discord::VoiceState, local_muted: bool, cx: &App) -> Option<AnyElement> {
    let marks = marks_with_mine(state, local_muted);
    if marks.is_empty() {
        return None;
    }
    let (faint, danger) = (palette::faint(cx), palette::danger_ink(cx));
    let mark = |icon: Icon, color: Hsla| ui::row().items_stretch().flex_none().text_color(color).child(icon.size(ui::ICON_MD)).into_any_element();
    let tip = |m: VoiceMark, icon: Icon, color: Hsla| m.with_tip(&state.user_id, ui::row().flex_none().text_color(color).child(icon.size(ui::ICON_MD)));
    let elements = marks.into_iter().map(|m| match m {
        VoiceMark::ServerMuted => tip(m, Icon::new(Glyph::MicOff), danger),
        VoiceMark::ServerDeafened => tip(m, Icon::new(Glyph::HeadphonesOff), danger),
        VoiceMark::Live => ui::Badge::live().h(px(LIVE_MARK_HEIGHT)).px_1p5().text_size(ui::TEXT_XXS).into_any_element(),
        VoiceMark::Camera => mark(Icon::new(Glyph::Video), faint),
        VoiceMark::MutedForMe => tip(m, Icon::new(Glyph::VolumeOff), faint),
        VoiceMark::Muted => tip(m, Icon::new(Glyph::MicOff), faint),
        VoiceMark::Deafened => tip(m, Icon::new(Glyph::HeadphonesOff), faint),
    });
    Some(ui::row().flex_none().gap_1().children(elements).into_any_element())
}

pub(super) const STREAM_CARD_WIDTH: f32 = 260.;
// A way in that can't be taken.
const CLOSED: f32 = 0.6;

pub(super) struct Streamer<'a> {
    pub(super) id: &'a str,
    pub(super) name: &'a str,
    pub(super) avatar: &'a str,
    // Their channel has no room for you.
    pub(super) full: bool,
}

// The row and its card share one hover key, so moving from one onto the other keeps the card open.
pub(super) fn stream_hover_key(user_id: &str) -> String {
    format!("stream-{user_id}")
}

// "Theo watching", "Theo and Ivy watching", "Theo, Ivy and Sam watching", "Theo, Ivy and 2 others watching".
pub(super) fn viewer_line(names: &[String]) -> Option<String> {
    let who = match names {
        [] => return None,
        [one] => one.clone(),
        [a, b] => format!("{a} and {b}"),
        [a, b, c] => format!("{a}, {b} and {c}"),
        [a, b, rest @ ..] => format!("{a}, {b} and {} others", rest.len()),
    };
    Some(format!("{who} watching"))
}

// The shared app and how long it's been live, "Blender · 24 min"; either half may be missing.
pub(super) fn stream_meta(app: Option<&str>, live: Option<Duration>) -> Option<String> {
    let parts: Vec<String> = app.map(str::to_owned).into_iter().chain(live.map(live_for)).collect();
    (!parts.is_empty()).then(|| parts.join(" · "))
}

pub(super) fn live_for(live: Duration) -> String {
    let minutes = live.as_secs() / 60;
    match (minutes / 60, minutes % 60) {
        (0, 0) => "Just started".into(),
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} hr"),
        (h, m) => format!("{h} hr {m} min"),
    }
}

// Unlike Discord, joining leaves the view where it is; the stage opens from a second click.
#[derive(Debug, PartialEq)]
pub(super) enum VoiceRowClick {
    Join,
    OpenStage,
}

pub(super) fn voice_row_click(in_call: Option<&str>, clicked: &str) -> VoiceRowClick {
    match in_call == Some(clicked) {
        true => VoiceRowClick::OpenStage,
        false => VoiceRowClick::Join,
    }
}

impl Waffle {
    // How full a voice channel with a limit is. A camera on brings in the server's video cap.
    pub(super) fn voice_capacity(&self, channel: &Channel, guild: &Guild, cx: &App) -> Option<Div> {
        if channel.kind != ChannelKind::Voice || channel.raw_type == crate::discord::STAGE_TYPE {
            return None;
        }
        let present = || guild.voice_states.iter().filter(|v| v.channel_id.as_ref() == Some(&channel.id));
        let limit = capacity_limit(channel.props.user_limit, guild.max_video_users, present().any(|v| v.camera));
        let (limit, video) = limit?;
        Some(ui::capacity(present().count() as u32, limit, video, cx))
    }

    // .preview, the hover card on someone live: the stream's thumbnail under LIVE, with a way in
    // over it on hover, then what they share and how many watch. It grows toward its row from 96%
    // with a fade, passing 100% before it settles.
    pub(super) fn stream_card(&self, streamer: Streamer, channel: &Channel, stream_key: &str, connected: bool, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Only once the bytes are in, so the fade below shows the picture rather than an empty box.
        let preview = self.stream_preview(streamer.id).filter(|url| matches!(crate::images::use_image(&gpui_kit::Resource::Uri(url.clone().into()), window, cx), Some(Ok(_))));
        let app = self.presences.read(cx).get(streamer.id).and_then(|p| p.activity.as_ref()).filter(|a| matches!(a.kind, ActivityKind::Playing | ActivityKind::Streaming)).map(|a| a.text.as_str());
        let viewer_ids: Vec<&String> = self.stream_viewers.get(stream_key).into_iter().flatten().filter(|id| *id != streamer.id).collect();
        let viewer_names: Vec<String> = viewer_ids.iter().map(|id| self.user_name(id, cx)).collect();
        let watching = (!viewer_ids.is_empty()).then(|| format!("{} watching", viewer_ids.len()));
        let live = stream_meta(None, self.stream_live_since.get(stream_key).map(|at| at.elapsed()));
        let detail: Vec<String> = app.map(|_| streamer.name.to_owned()).into_iter().chain(watching).chain(live).collect();
        let who: Option<SharedString> = viewer_line(&viewer_names).map(Into::into);
        let hover_key = stream_hover_key(streamer.id);
        let full = streamer.full;
        let (watch_id, watch_channel) = (streamer.id.to_owned(), channel.clone());
        let thumb_group = SharedString::from(format!("stream-thumb-{}", streamer.id));
        let thumb = div()
            .id(SharedString::from(format!("stream-card-thumb-{}", streamer.id)))
            .group(thumb_group.clone())
            .relative()
            .w_full()
            .aspect_ratio(16. / 9.)
            .squircle(ui::RADIUS_MD)
            .overflow_hidden()
            .cursor_pointer()
            .child(crate::call::stream_fill(ui::RADIUS_MD).absolute().inset_0())
            .children(preview.map(|url| {
                gpui_kit::img(url)
                    .absolute()
                    .size_full()
                    .object_fit(gpui_kit::ObjectFit::Cover)
                    .with_animation(SharedString::from(format!("stream-preview-{}", streamer.id)), Animation::new(ui::DUR_POP), |el, t| el.opacity(t))
            }))
            .child(ui::Badge::live().absolute().top_2().left_2())
            .child(
                // lint-allow(custom-mark): ui::media_label is a label over media; this is a hover scrim over the thumbnail holding the watch button.
                ui::row()
                    .absolute()
                    .inset_0()
                    .bg(gpui_kit::black().opacity(0.45))
                    .justify_center()
                    .opacity(0.)
                    .group_hover(thumb_group, |s| s.opacity(1.))
                    .child(crate::call::watch_button(match (streamer.full, connected) {
                        (true, _) => "Channel is full",
                        (false, true) => "Watch stream",
                        (false, false) => "Join and watch",
                    }).when(streamer.full, |b| b.opacity(CLOSED))),
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                if full {
                    return;
                }
                this.stream_card_hover = None;
                match connected {
                    true => this.watch_stream(watch_id.clone(), cx),
                    // Not in that call yet: join it, then watch once connected.
                    false => this.watch_on_connect = Some(watch_id.clone()),
                }
                this.show_call(watch_channel.clone(), window, cx);
            }));
        let cap = ui::row()
            .id(SharedString::from(format!("stream-card-cap-{}", streamer.id)))
            .px_1p5()
            .pt_0p5()
            .pb_1()
            .gap_2()
            .child(ui::Avatar::new(streamer.avatar.to_owned(), 24.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(ui::line(app.unwrap_or(streamer.name).to_owned()).text_size(ui::TEXT_SM).font_weight(FontWeight::MEDIUM).text_color(palette::strong(cx)))
                    .child(ui::line(detail.join(" · ")).text_size(ui::TEXT_XS).text_color(palette::faint(cx))),
            )
            .when_some(who, |d, who| d.tooltip(move |window, cx| ui::Tooltip::new(who.clone()).build(window, cx)));
        let record = self.stream_card_bounds.clone();
        ui::PopoverContent::new(cx)
            .id(SharedString::from(format!("stream-card-{}", streamer.id)))
            // Blocks the rows under it; its own hover keeps it open once the pointer leaves the row.
            .occlude()
            .w(px(STREAM_CARD_WIDTH))
            .child(gpui_kit::canvas(move |bounds, _, _| record.set(bounds), |_, _, _, _| {}).absolute().inset_0())
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                this.stream_card_hover = hovered.then(|| hover_key.clone());
                this.redraw(crate::part::Column::Nav, cx);
            }))
            .gap_1p5()
            .text_size(ui::TEXT_SM)
            .child(thumb)
            .child(cap)
            .transform_origin(point(relative(0.), relative(0.)))
            .with_animation(SharedString::from(format!("stream-card-open-{}", streamer.id)), Animation::new(Duration::from_millis(180)).with_easing(motion::back_out), |card, t| {
                card.scale(0.96 + 0.04 * t).opacity((t / 0.6).clamp(0., 1.))
            })
    }

    // A voice channel takes people dropped anywhere on it, its row or the people under it. Each part
    // claims the target while the pointer is on it and lets go only of its own claim, so moving
    // between parts of one channel never drops it.
    pub(super) fn voice_drop_zone(&self, zone: Stateful<Div>, part: SharedString, channel: &Channel, cx: &mut Context<Self>) -> Stateful<Div> {
        let (target, name, drop_target) = (channel.id.clone(), channel.name.clone(), channel.clone());
        zone.on_drag_move::<crate::drag::VoiceDrag>(cx.listener(move |this, e: &gpui_kit::DragMoveEvent<crate::drag::VoiceDrag>, _, cx| {
            let claim = Some((target.clone(), part.clone()));
            let allowed = this.can_move_voice(&e.drag(cx).guild_id, &e.drag(cx).user_id, &target);
            let inside = allowed && e.bounds.contains(&e.event.position);
            // A claim holds across the gap to the next row: letting go there closes the slot, the rows jump, and
            // the target flickers back on the next move.
            let near = allowed && e.bounds.dilate(px(row_gap())).contains(&e.event.position);
            match (inside, near, this.drag_motion.voice_target == claim) {
                (true, _, false) => {
                    let joining = this.me.as_ref().is_some_and(|me| me.id == e.drag(cx).user_id);
                    let home = this.guilds.iter().flat_map(|g| &g.voice_states).any(|v| v.user_id == e.drag(cx).user_id && v.channel_id.as_ref() == Some(&target));
                    // Their own channel claims the drag on its first move, as it's picked up: no tick for that.
                    let from = this.drag_motion.voice_ticked.clone().or(home.then(|| target.clone()));
                    crate::sounds::drag_tick(from.as_ref(), Some(&target));
                    this.drag_motion.voice_ticked = Some(target.clone());
                    this.drag_motion.voice_target = claim;
                    this.drag_motion.set_tag((!home).then(|| format!("{} {name}", if joining { "Join" } else { "Move to" }).into()), cx);
                }
                (_, false, true) => {
                    this.drag_motion.voice_target = None;
                    this.drag_motion.set_tag(None, cx);
                }
                _ => return,
            }
            this.redraw(crate::part::Column::Nav, cx);
        }))
        .on_drop(cx.listener(move |this, drag: &crate::drag::VoiceDrag, _, cx| this.drop_voice_user(drag, drop_target.clone(), cx)))
    }

    // Held over this voice channel by someone from elsewhere: it lights up, people and all.
    pub(super) fn welcomes_voice_drop(&self, channel: &Channel, guild: &Guild) -> bool {
        let targeted = self.drag_motion.voice_target.as_ref().is_some_and(|(id, _)| *id == channel.id);
        targeted && !guild.voice_states.iter().any(|v| v.channel_id.as_ref() == Some(&channel.id) && self.drag_motion.row(&format!("voice-{}", v.user_id)) == RowDrag::Hole)
    }

    // Who a carried voice channel takes along, as its ghost shows them.
    pub(super) fn voice_people(&self, channel: &Channel, guild: &Guild, cx: &gpui_kit::App) -> Vec<(String, SharedString)> {
        guild
            .voice_states
            .iter()
            .filter(|v| v.channel_id.as_ref() == Some(&channel.id))
            .map(|v| {
                let avatar = v.user.as_ref().map(|u| u.avatar.clone()).unwrap_or_else(|| crate::discord::avatar_url(&v.user_id, None));
                let name = v.user.as_ref().map(|u| u.name.clone()).unwrap_or_else(|| self.user_name(&v.user_id, cx));
                (avatar, name.into())
            })
            .collect()
    }

    // Leaving a streaming row toward its card holds the card open for the tunnel's grace.
    pub(super) fn hover_stream_row(&mut self, key: &str, hovered: bool, at: gpui_kit::Point<gpui_kit::Pixels>, cx: &mut Context<Self>) {
        if !hovered && self.stream_tunnel.heading_to(at, self.stream_card_bounds.get()) {
            self.stream_hold = Some(key.to_owned());
            let key = key.to_owned();
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(ui::TUNNEL_GRACE).await;
                this.update(cx, |this, cx| {
                    if this.stream_hold.as_deref() == Some(key.as_str()) {
                        this.stream_hold = None;
                        this.set_hovered(&key, false, cx);
                    }
                })
                .ok();
            })
            // lint-allow(detached-task): ends itself once the one grace timer fires, and holds only a WeakEntity.
            .detach();
            return;
        }
        self.stream_hold = None;
        self.set_hovered(key, hovered, cx);
    }

    // Who is in a voice channel: 30px rows under it, the mini wave for whoever speaks, then one mark.
    pub(super) fn voice_rows(&self, channel: &Channel, guild: &Guild, in_call: bool, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let speaking = self.call.as_ref().filter(|_| in_call).map(|c| c.speaking.clone()).unwrap_or_default();
        let watching: Vec<String> = self.call.as_ref().map(|c| c.watching.iter().map(|w| w.streamer_id.clone()).collect()).unwrap_or_default();
        let connected = self.call.as_ref().is_some_and(|c| c.connected && in_call);
        let can_drag_people = self.can_in(&channel.id, crate::discord::perm::MOVE_MEMBERS);
        let (mut present, audience): (Vec<&crate::discord::VoiceState>, Vec<_>) = guild
            .voice_states
            .iter()
            .filter(|v| v.channel_id.as_ref() == Some(&channel.id))
            .partition(|v| channel.raw_type != STAGE || v.on_stage() == OnStage::Speaker);
        // Whoever is streaming leads, then by the name shown.
        present.sort_by_cached_key(|v| (!v.streaming, v.user.as_ref().map_or_else(|| self.user_name(&v.user_id, cx), |u| u.name.clone()).to_lowercase(), v.user_id.clone()));
        let avatar_of = |v: &crate::discord::VoiceState| v.user.as_ref().map(|u| u.avatar.clone()).unwrap_or_else(|| crate::discord::avatar_url(&v.user_id, None));
        if self.prefs.hidden_voice_names.contains(&channel.id) && !present.is_empty() {
            let sidebar = crate::material::sidebar_fill(cx);
            return vec![ui::row().h(px(VOICE_ROW)).pl_8().child(ui::AvatarGroup::new(present.iter().map(|v| avatar_of(v)), VOICE_AVATAR, sidebar)).into_any_element()];
        }
        let (hover, selected, text) = (palette::hover(cx), palette::selected(cx), palette::text(cx));
        let mut rows = self.activity_rows(channel, cx);
        let me = self.me.as_ref().map(|m| m.id.clone());
        let elsewhere = |user_id: &str| me.as_deref() == Some(user_id) && !in_call;
        for state in present {
            let name = state.user.as_ref().map(|u| u.name.clone()).unwrap_or_else(|| self.user_name(&state.user_id, cx));
            let avatar = avatar_of(state);
            let decoration = state.user.as_ref().and_then(|u| u.decoration.clone());
            let name_style = state.user.as_ref().and_then(|u| u.name_style.clone()).filter(|_| self.prefs.display_name_styles);
            let talking = speaking.contains(&state.user_id);
            let is_watched = watching.contains(&state.user_id);
            let hover_key = stream_hover_key(&state.user_id);
            // Open while the row or the card itself is hovered, so the card's button can be reached.
            let card_open = self.hovered.as_deref() == Some(hover_key.as_str()) || self.stream_card_hover.as_deref() == Some(hover_key.as_str());
            let stream_card = (state.streaming && card_open).then(|| {
                let stream_key = format!("guild:{}:{}:{}", guild.id, channel.id, state.user_id);
                self.stream_card(Streamer { id: &state.user_id, name: &name, avatar: &avatar, full: crate::voice_gate::channel_full(guild, self.my_id(), channel) }, channel, &stream_key, connected, window, cx).into_any_element()
            });
            let stream_hover = cx.listener(move |this, hovered: &bool, window, cx| this.hover_stream_row(&hover_key, *hovered, window.mouse_position(), cx));
            let end = voice_mark_for(state, self.prefs.local_mutes.contains(&state.user_id) && me.as_deref() != Some(&state.user_id), cx);
            let game = self.activity_mark(&state.user_id, &channel.id).or_else(|| self.playing(&state.user_id, cx)).map(|game| {
                div()
                    .id(SharedString::from(format!("voice-game-{}", state.user_id)))
                    .flex_none()
                    .child(img(game.icon.clone()).size_4().squircle(4.))
                    .tooltip(move |window, cx| ui::Tooltip::new(game.label()).build(window, cx))
            });
            let key = SharedString::from(format!("voice-{}", state.user_id));
            let tag = state.user.as_ref().and_then(|u| u.tag.as_ref()).map(|tag| crate::profile::tag_chip(tag, &format!("voice-{}", state.user_id), cx.weak_entity()));
            let carried = self.drag_motion.row(&key);
            let row = div().id(key.clone()).h(px(VOICE_ROW)).flex_none().squircle(ui::RADIUS_SM);
            let row = self.voice_drop_zone(row, key.clone(), channel, cx);
            let row = match can_drag_people || self.me.as_ref().is_some_and(|m| m.id == state.user_id) {
                true => {
                    let drag = crate::drag::VoiceDrag { user_id: state.user_id.clone(), guild_id: guild.id.clone(), name: name.clone().into(), avatar: avatar.clone() };
                    let look = crate::drag::Look::Person { avatar: drag.avatar.clone(), name: drag.name.clone(), state: Box::new(state.clone()) };
                    row.on_drag(drag, crate::drag::hold(cx.weak_entity(), key, look, point(px(self.channels_width - 16.), px(VOICE_ROW))))
                }
                false => row,
            };
            rows.push(
                row.when(carried == RowDrag::Hole, |r| r.opacity(DRAGGED_ROW_OPACITY))
                    .pl_8()
                    .pr_2()
                    .flex()
                    .items_center()
                    .gap_2()
                    .relative()
                    .font_weight(FontWeight::NORMAL)
                    .text_color(if talking { palette::strong(cx) } else { palette::muted(cx) })
                    .hover(move |s| s.bg(hover).text_color(text))
                    // You, in this call from another client (not this app): avatar and name faded, as Discord does.
                    .child(speaking_avatar(&state.user_id, &avatar, decoration.as_deref(), talking, self.soundboard_playing(&state.user_id), cx).when(elsewhere(&state.user_id), |a| a.opacity(0.45)))
                    .child(ui::row().flex_1().gap_1().child(crate::profile::styled_name(&name, name_style.as_ref(), palette::surface(palette::Level::Sidebar, cx), crate::profile::NameShow::Plain)).children(tag).when(elsewhere(&state.user_id), |n| n.opacity(0.45)))
                    .children(game.map(|g| g.when(elsewhere(&state.user_id), |g| g.opacity(0.45))))
                    .children(end)
                    .on_mouse_down(gpui_kit::MouseButton::Right, {
                        let (user_id, guild_id) = (state.user_id.clone(), guild.id.clone());
                        cx.listener(move |this, e: &gpui_kit::MouseDownEvent, _, cx| this.voice_user_menu(&user_id, Some(&guild_id), e.position, cx))
                    })
                    .when(state.streaming, |r| r.on_hover(stream_hover).on_mouse_move(cx.listener(|this, e: &gpui_kit::MouseMoveEvent, _, _| this.stream_tunnel.track(e.position))).children(stream_card.map(|card| div().absolute().top_0().right_1().child(ui::Popover::floating("stream-card-float", card)))))
                    .when(is_watched, |r| r.bg(selected))
                    // A click opens their profile beside the channel list, as Discord's; a stream is watched from
                    // the preview its row shows on hover.
                    .cursor_pointer()
                    .on_click({
                        let (user_id, x) = (state.user_id.clone(), crate::layout::RAIL_WIDTH + self.channels_width + 8.);
                        cx.listener(move |this, e: &gpui_kit::ClickEvent, _, cx| this.open_voice_profile(&user_id, point(px(x), e.position().y - px(PROFILE_LIFT)), cx))
                    })
                    .into_any_element(),
            );
        }
        if !audience.is_empty() {
            rows.push(audience_row(audience.len(), cx).into_any_element());
        }
        rows
    }
}

#[cfg(test)]
mod capacity_tests {
    use super::{VoiceMark, capacity_limit, marks_with_mine};
    use crate::discord::VoiceState;

    #[test]
    fn your_mute_of_someone_shows_over_their_own() {
        let quiet = VoiceState { muted: true, ..Default::default() };
        assert_eq!(marks_with_mine(&quiet, true), [VoiceMark::MutedForMe]);
        assert_eq!(marks_with_mine(&quiet, false), [VoiceMark::Muted]);
        let held = VoiceState { muted: true, server_muted: true, ..Default::default() };
        assert_eq!(marks_with_mine(&held, true), [VoiceMark::ServerMuted]);
    }

    #[test]
    fn cameras_bring_in_the_server_cap() {
        assert_eq!(capacity_limit(0, 25, false), None);
        assert_eq!(capacity_limit(0, 25, true), Some((25, true)));
        assert_eq!(capacity_limit(40, 25, true), Some((25, true)));
        assert_eq!(capacity_limit(5, 25, false), Some((5, false)));
    }
}
