use crate::ui::Icon;
use crate::ui;
use super::{overlay::{Overlay, bare_button}, *};
use crate::sidebar::VoiceMark;

// Discord's tile overlay thresholds: compact chips at this width and under, no foot at all at the second.
pub(super) const COMPACT: f32 = 220.;
pub(super) const NO_FOOT: f32 = 124.;
// A narrower tile's Watch button says only "Watch", and goes small under the second width.
const WATCH_SHORT: f32 = 175.;
const WATCH_SMALL: f32 = 195.;
// The avatar on a tile without a picture. It needs a tile twice its height, or it runs into the name row along
// the tile's foot (four stage speakers); a shorter tile takes the 40px avatar.
const TILE_AVATAR: f32 = 80.;
const TILE_AVATAR_FROM: f32 = 2. * TILE_AVATAR * 16. / 9.;
// The speaking ring: 2px of green with a 1px dark line inside it.
const RING: f32 = 2.;
// An unwatched stream's preview shows faintly behind its Watch button.
const UNWATCHED_PREVIEW: f32 = 0.15;
// A stream that stopped delivering, or ended, keeps its last picture this faint and grey behind what happened.
const HELD_PICTURE: f32 = 0.35;
// Our own tile while our voice connection is still being made.
const CONNECTING_FACE: f32 = 0.55;

impl TileSize {
    fn width(self) -> f32 {
        match self {
            TileSize::Card(w) | TileSize::Focus { w, .. } => w,
            TileSize::Fill => f32::INFINITY,
        }
    }

    // A focused tile fills the stage edge to edge, so it has no corners.
    fn radius(self) -> f32 {
        match self {
            TileSize::Card(_) => RADIUS_LG,
            TileSize::Focus { .. } | TileSize::Fill => 0.,
        }
    }

    // The tile's own corners: it clips everything in it, a zoomed picture included.
    fn shape(self, d: Stateful<Div>) -> Stateful<Div> {
        match self {
            TileSize::Card(w) => d.w(px(w)).h(px(w * 9. / 16.)).flex_none().squircle(self.radius()).overflow_hidden(),
            TileSize::Focus { w, h, .. } => d.w(px(w)).h(px(h)).flex_none().squircle(self.radius()).overflow_hidden(),
            TileSize::Fill => d.size_full(),
        }
    }
}

impl Waffle {
    // A watched stream that ended, in its card's place: that it ended and why, and Close stream to clear
    // it. While it's up, the streamer going live again brings us back in as a viewer, as Discord's does.
    pub(super) fn ended_tile(&self, streamer: &str, size: TileSize, cx: &mut Context<Self>) -> AnyElement { // lint-allow(custom-component): ui::Empty::new lacks a compact stage tile with a close action
        let name = self.user_name(streamer, cx);
        let line = match (self.participants().iter().any(|s| s.user_id == streamer), self.activity_name(streamer, cx)) {
            (false, _) => format!("{name} left the call"),
            (true, Some(app)) => format!("{name} stopped sharing {app}"),
            (true, None) => format!("{name} stopped streaming"),
        };
        let close = streamer.to_owned();
        let held = self.stream_preview(streamer).map(|url| held_picture(url.into()).into_any_element());
        self.notice_over(format!("ended-{streamer}"), size, ("Stream ended", line, "Close Stream"), held, move |this, cx| this.close_ended_stream(&close, cx), cx)
    }

    // Discord's failed-stream screen: what went wrong, its error code, and Close, which stops watching.
    pub(super) fn failed_tile(&self, streamer: &str, code: u16, size: TileSize, cx: &mut Context<Self>) -> AnyElement { // lint-allow(custom-component): ui::Empty::new lacks a compact stage tile with a close action
        let close = streamer.to_owned();
        let line = format!("{} Error code: {code}", failure_line(code));
        self.stage_notice(format!("failed-{streamer}"), size, ("The stream couldn't start", line, "Close stream"), move |this, cx| {
            this.unwatch_stream(&close, cx);
            if this.focused_stream().as_deref() == Some(close.as_str()) {
                this.call_focus = None;
            }
        }, cx)
    }

    // `text`: the heading, the line under it, and the button's label.
    pub(super) fn stage_notice(&self, key: String, size: TileSize, text: (&'static str, String, &'static str), close: impl Fn(&mut Self, &mut Context<Self>) + 'static, cx: &mut Context<Self>) -> AnyElement {
        self.notice_over(key, size, text, None, close, cx)
    }

    // A notice over what the tile last showed (`held`, faint and grey), or over the plain ground.
    fn notice_over(&self, key: String, size: TileSize, text: (&'static str, String, &'static str), held: Option<AnyElement>, close: impl Fn(&mut Self, &mut Context<Self>) + 'static, cx: &mut Context<Self>) -> AnyElement {
        let (heading, line, button) = text;
        let card = size.shape(ui::col().id(SharedString::from(key.clone()))).relative().bg(stage::ended()).items_center().justify_center().gap_1().p_3().text_center().children(held);
        if size.width() <= COMPACT {
            return card.child(Icon::new(Glyph::ScreenOff).size_6().text_color(stage::muted())).into_any_element();
        }
        card.child(div().text_size(ui::TEXT_MD).font_weight(FontWeight::MEDIUM).text_color(stage::strong()).child(heading))
            .child(div().text_size(ui::TEXT_XS).text_color(stage::muted()).child(line))
            .child(div().mt_1p5().child(stage_button(SharedString::from(format!("{key}-close")), button, cx).on_click(cx.listener(move |this, _, _, cx| { // lint-allow(raw-margin): optical gap under a tile's message before its action; the column is built by the caller
                cx.stop_propagation();
                close(this, cx);
            }))))
            .with_animation(SharedString::from(format!("{key}-in")), Animation::new(ui::DUR_PANEL), |d, t| d.opacity(t.min(1.)))
            .into_any_element()
    }

    pub(super) fn close_ended_stream(&mut self, streamer: &str, cx: &mut Context<Self>) {
        if let Some(call) = &mut self.call {
            call.ended.retain(|id| id != streamer);
        }
        if self.focused_stream().as_deref() == Some(streamer) {
            self.call_focus = None;
        }
        cx.notify(); // lint-allow(global-notify): dropping the focus swaps the stage layout (main) and the activity frame
    }

    // Over a stream not yet watched: Watch Stream switches to it alone and focuses it; shift-click adds it to the
    // streams already playing, as Discord's.
    fn watch_cta(&self, tile: &Tile, w: f32, cx: &mut Context<Self>) -> ui::Button {
        let card = tile.clone();
        let label = if w < WATCH_SHORT { "Watch" } else { "Watch Stream" };
        let button = ui::Button::new(SharedString::from(format!("watch-{}", tile_key(tile)))).scope(ui::ButtonScope::Stage).child(label);
        if w < WATCH_SMALL { button.size(ui::ButtonSize::Sm) } else { button }.on_click(cx.listener(move |this, e: &gpui_kit::ClickEvent, _, cx| {
            cx.stop_propagation();
            let Tile::Stream(state) = &card else { return };
            if e.modifiers().shift {
                return this.watch_stream(state.user_id.clone(), cx);
            }
            this.stop_watching(cx);
            this.call_focus = None;
            this.toggle_card(&card, cx);
        }))
    }

    // .tile: a person (camera, or their avatar on their colour) or someone's Go Live. Its foot carries the name
    // chip and, on hover, Options (and Mute on a watched stream); streams say LIVE. Speaking draws the green ring
    // above everything. Click focuses, double-click goes full screen on it.
    // lint-allow(custom-component): ui::Card has no face that fills it with live video or an avatar's colour, nor a 16:9 size worked out by the call grid
    pub(super) fn tile(&self, tile: &Tile, size: TileSize, shown: f32, cx: &mut Context<Self>) -> AnyElement {
        let call = self.call.as_ref().expect("in a call");
        let (w, radius, big) = (size.width(), size.radius(), !matches!(size, TileSize::Card(_)));
        let state = match tile {
            Tile::User(state) | Tile::Stream(state) => state,
            Tile::Ended(streamer) => return self.ended_tile(streamer, size, cx),
            Tile::Activity(app_id) => return self.activity_tile(app_id, (!big).then_some(w), cx),
        };
        let mut user = state.user.clone().unwrap_or_else(|| User {
            id: state.user_id.clone(),
            name: self.user_name(&state.user_id, cx),
            avatar: discord::avatar_url(&state.user_id, None),
            ..Default::default()
        });
        // In a DM or group call a friend goes by the nickname you gave them.
        if let Some(nickname) = self.friend_nickname(&state.user_id).filter(|_| self.call.as_ref().is_some_and(|c| c.guild_id.is_none())) {
            user.name = nickname.to_owned();
        }
        let me = self.me.as_ref().is_some_and(|m| m.id == state.user_id);
        // Our own flags are local the moment we toggle them; the voice state catches up later.
        let own = me.then(|| discord::VoiceState { muted: self.muted || self.deafened, deafened: self.deafened, ..state.clone() });
        let local_muted = !me && self.prefs.local_mutes.contains(&state.user_id);
        let is_stream = matches!(tile, Tile::Stream(_));
        let watch_state = call.watched(&state.user_id).map(|w| w.state);
        if is_stream
            && let Some(crate::WatchState::Failed(code)) = watch_state
        {
            return self.failed_tile(&state.user_id, code, size, cx);
        }
        let waiting = call.issues.contains(&(format!("stream:{}", state.user_id), voice::issues::RECEIVER_READY_TIMEOUT));
        if is_stream && waiting {
            let streamer = state.user_id.clone();
            let line = format!("Connected, but no picture has come through. Error code: {}", voice::issues::RECEIVER_READY_TIMEOUT);
            return self.stage_notice(format!("no-video-{}", state.user_id), size, ("No video yet", line, "Try again"), move |this, cx| this.retry_watch(&streamer, cx), cx);
        }
        if is_stream && me && self.self_stream_hidden() {
            return self.stage_notice(format!("hidden-{}", state.user_id), size, ("Stream preview hidden", "You're still live; only your own preview is off.".into(), "Show preview"), |this, cx| this.toggle_self_stream_hidden(cx), cx);
        }
        let talking = !is_stream && self.speaking(&state.user_id);
        let sounding = !is_stream && self.soundboard_playing(&state.user_id);
        // Disable Video hides their camera here, and the SFU stops sending it (`sync_video_wants`).
        let camera = (!is_stream && !self.prefs.hidden_video.contains(&state.user_id)).then(|| call.cameras.get(&state.user_id)).flatten();
        // A stream card plays the stream once it's watched (our own from the local capture), and shows
        // Discord's preview still until then. A watched stream that stopped delivering goes back to the loader
        // instead of freezing on its last frame; a paused one keeps it.
        let stalled = !me && call.watched(&state.user_id).is_some_and(|w| w.arrivals.back().is_some_and(|at| at.elapsed() > STALL_AFTER)) && !self.stream_paused(&state.user_id);
        let live_frame = match me {
            true => call.self_view.as_ref().map(|(frame, _)| frame.clone()),
            false => call.watched(&state.user_id).and_then(|w| w.frame.clone()).filter(|_| !stalled),
        };
        let held = (stalled || watch_state == Some(crate::WatchState::Reconnecting)).then(|| call.watched(&state.user_id).and_then(|w| w.frame.clone())).flatten();
        let watching = call.watched(&state.user_id).is_some();
        let watchable = is_stream && !watching && !me;
        let loading = is_stream && live_frame.is_none() && (me || watching);
        let zoom = call.watched(&state.user_id).filter(|_| is_stream && live_frame.is_some()).map(|w| w.zoom.clone());
        // Focused, the picture keeps its whole frame (bars on the axis that doesn't fit); a card is cropped to fill.
        let fit = if big && !(is_stream && self.prefs.fill_streams) { gpui_kit::ObjectFit::Contain } else { gpui_kit::ObjectFit::Cover };
        let connecting = me && !is_stream && Link::of(call.stage, call.stats.as_ref()) == Link::Connecting;
        let face: AnyElement = match (is_stream, camera) {
            // Playing, the picture letterboxes on black; the gradient only holds the place before it.
            (true, _) => match big || live_frame.is_some() || loading {
                true => div().relative().size_full().bg(gpui_kit::black()),
                false => stream_fill(radius).size_full(),
            }
            .map(|f| match live_frame {
                Some(frame) => f.child(gpui_kit::img(ImageSource::Render(frame)).absolute().inset_0().size_full().object_fit(fit)),
                // Discord's preview is a stale, soft still: once we're waiting on the real picture, say so.
                None if loading => f
                    .children(held.map(|frame| held_picture(ImageSource::Render(frame))))
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap_2()
                    .child(mascot::loader(SharedString::from(format!("stream-loading-{}", state.user_id)), if big { 64. } else { 40. }, palette::logo(), cx))
                    // Discord's reconnecting overlay, with its error code.
                    .when(watch_state == Some(crate::WatchState::Reconnecting) && w > COMPACT, |f| {
                        f.child(div().text_size(ui::TEXT_XS).text_color(stage::muted()).child(format!("Reconnecting… Error code: {}", crate::STREAM_RECONNECTING)))
                    }),
                None => f.children(self.stream_preview(&state.user_id).map(|url| gpui_kit::img(url).absolute().inset_0().size_full().object_fit(fit).when(watchable, |m| m.opacity(UNWATCHED_PREVIEW)))),
            })
            .into_any_element(),
            // Our own camera reads as a mirror, as every call app shows it; others see it unflipped.
            (false, Some(frame)) => gpui_kit::img(ImageSource::Render(frame.clone())).absolute().inset_0().size_full().object_fit(picture_fit(frame, !big)).when(me, mirrored).into_any_element(),
            (false, None) => ui::row()
                .size_full()
                .bg(self.tile_fill(&state.user_id))
                .justify_center()
                .child(self.tile_face(&user, if w < TILE_AVATAR_FROM { ui::AVATAR_XL } else { TILE_AVATAR }, talking).when(local_muted, |a| a.opacity(0.5)).when(connecting, |a| a.opacity(CONNECTING_FACE)))
                .into_any_element(),
        };
        let face = match &zoom {
            Some(zoom) => self.zoomed_picture(face, zoom, size),
            None => face,
        };
        let marks = match is_stream {
            true => Vec::new(),
            false => crate::sidebar::voice_marks(own.as_ref().unwrap_or(state)).into_iter().filter(|m| !matches!(m, VoiceMark::Camera | VoiceMark::Live)).collect(),
        };
        let group = SharedString::from(format!("tile-{}-{is_stream}-{}", state.user_id, w.min(9999.) as u32));
        let overlay = Overlay {
            user_id: state.user_id.clone(),
            name: user.name.clone(),
            app: is_stream.then(|| self.activity_name(&state.user_id, cx)).flatten(),
            me,
            is_stream,
            watching,
            picture: is_stream || camera.is_some(),
            w,
            radius,
            shown,
            marks,
            local_muted,
            issues: self.tile_issues(&state.user_id, is_stream, me, cx),
            moderator: !is_stream && self.stage_moderator(&state.user_id, cx),
            connecting,
            group: group.clone(),
        };
        let paused = (is_stream && (me || watching) && w > COMPACT && self.stream_paused(&state.user_id)).then(|| paused_notice(me, &user.name));
        let (card, double, menu_user) = (tile.clone(), tile.clone(), state.user_id.clone());
        let streamer = state.user_id.clone();
        size.shape(div().id(group.clone()))
            .group(group.clone())
            .relative()
            .child(face)
            .children(zoom.as_ref().map(|zoom| self.zoom_probe(zoom)))
            .children(paused)
            .when(watchable, |d| d.child(ui::row().absolute().inset_0().justify_center().child(self.watch_cta(tile, w, cx))))
            .when(!matches!(size, TileSize::Focus { .. }), |d| d.children(self.tile_overlay(&overlay, cx)))
            .children((!is_stream).then(|| self.soundboard_tile_effect(&state.user_id, effect_area(size), cx)).flatten())
            .children(is_stream.then(|| {
                // LIVE holds the corner; what comes with the pointer or a zoom stacks under it.
                let live = (!matches!(size, TileSize::Focus { .. })).then(|| self.live_mark(&overlay)).flatten();
                let info = self.stream_info(&state.user_id, me, group.clone()).filter(|_| w > COMPACT && (me || watching));
                let hint = zoom.as_ref().filter(|zoom| w > COMPACT && zoom.is_zoomed()).map(|_| ui::media_label().child("Drag to pan"));
                let corner = ui::col().absolute().max_w_full().items_start().gap_1();
                let corner = if w <= COMPACT { corner.top_1p5().left_1p5() } else { corner.top_2().left_2() };
                corner.children(live).children(hint).children(info)
            }))
            .children(zoom.as_ref().filter(|_| w > COMPACT).map(|zoom| self.zoom_bar(&state.user_id, zoom, group.clone(), size, cx)))
            .cursor(zoom.as_ref().map_or(gpui_kit::CursorStyle::PointingHand, Self::zoom_cursor))
            .when(zoom.is_some(), |d| {
                let (wheel, press, drag, release) = (streamer.clone(), streamer.clone(), streamer.clone(), streamer.clone());
                d.on_scroll(cx.listener(move |this, e: &gpui_kit::ScrollEvent, _, cx| this.zoom_wheel(&wheel, e, size, cx)))
                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, e: &MouseDownEvent, _, _| this.zoom_press(&press, e.position)))
                    .on_mouse_move(cx.listener(move |this, e: &gpui_kit::MouseMoveEvent, _, cx| this.zoom_drag(&drag, e, size, cx)))
                    .on_mouse_up(MouseButton::Left, cx.listener(move |this, _, _, _| this.zoom_release(&release)))
                    .on_mouse_up_out(MouseButton::Left, cx.listener({
                        let release = streamer.clone();
                        move |this, _, _, _| this.zoom_release(&release)
                    }))
            })
            .on_click(cx.listener(move |this, e: &gpui_kit::ClickEvent, window, cx| {
                if this.zoom_took_click(&streamer) {
                    return;
                }
                match e.click_count() {
                    1 => this.toggle_card(&card, cx),
                    _ => this.fullscreen_tile(&double, window, cx),
                }
            }))
            .when(talking || sounding, |d| d.child(tile_ring(sounding, local_muted, radius)))
            .on_mouse_down(MouseButton::Right, cx.listener(move |this, e: &MouseDownEvent, _, cx| match is_stream {
                true => this.open_stream_tile_menu(menu_user.clone(), e.position, cx),
                false => this.voice_user_menu(&menu_user, None, e.position, cx),
            }))
            .into_any_element()
    }

    // Options, bottom right on hover: the person's menu, or the stream's.
    pub(super) fn tile_options(&self, user_id: &str, is_stream: bool, cx: &mut Context<Self>) -> ui::Button {
        let id = user_id.to_owned();
        bare_button(SharedString::from(format!("tile-options-{user_id}-{is_stream}")), Glyph::More, "Options").on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                match is_stream {
                    true => this.open_stream_tile_menu(id.clone(), e.position, cx),
                    false => this.voice_user_menu(&id, None, e.position, cx),
                }
            }),
        )
    }

    // Mute on a stream we watch: its sound off, and back to where it was.
    pub(super) fn stream_mute_button(&self, streamer_id: &str, cx: &mut Context<Self>) -> ui::Button {
        let volume = self.stream_volume(streamer_id);
        let (glyph, tip) = if volume == 0. { (Glyph::VolumeOff, "Unmute") } else { (Glyph::VolumeHigh, "Mute") };
        let id = streamer_id.to_owned();
        bare_button(SharedString::from(format!("tile-mute-{streamer_id}")), glyph, tip).on_click(cx.listener(move |this, _, _, cx| {
            cx.stop_propagation();
            this.toggle_stream_mute(&id, cx);
        }))
    }

    // A double-click focuses the tile and takes the call full screen.
    fn fullscreen_tile(&mut self, tile: &Tile, window: &mut Window, cx: &mut Context<Self>) {
        if self.call_focus.as_deref() != Some(tile_key(tile).as_str()) {
            self.toggle_card(tile, cx);
        }
        self.set_call_fullscreen(true, window, cx);
    }

    // A person's tile ground: their avatar's colour, as Discord takes its dominant one; until it's fetched their
    // banner colour if their profile is already cached, else a dark tint from their id, so the grid isn't one grey.
    pub(super) fn tile_fill(&self, user_id: &str) -> Hsla {
        if let Some(color) = self.avatar_colors.get(user_id).copied().flatten() {
            return color;
        }
        if let Some(accent) = self.profiles.peek(&crate::profile::profile_key(user_id, None)).and_then(|p| p.accent) {
            return banner_tile_color(accent);
        }
        let hue = user_id.bytes().fold(0u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32)) as f32 % 360.;
        palette::oklch(0.24, 0.02, hue)
    }
}

// A banner colour as a tile ground, held as dark as the avatar's colour so white names stay readable.
fn banner_tile_color(rgb: u32) -> Hsla {
    let mut color = palette::data_color(rgb);
    color.l = color.l.clamp(0.2, 0.45);
    color
}

// A camera cropped to fill its card, unless it's portrait (a phone held upright): that one keeps its
// whole frame, with bars beside it, rather than lose two thirds of it to a landscape card.
pub(crate) fn picture_fit(frame: &gpui_kit::RenderImage, crop: bool) -> gpui_kit::ObjectFit {
    let size = frame.size(0);
    if crop && size.width >= size.height { gpui_kit::ObjectFit::Cover } else { gpui_kit::ObjectFit::Contain }
}

// A stream's last picture, faint and grey, behind what happened to it (reconnecting, ended).
fn held_picture(source: ImageSource) -> gpui_kit::Img {
    gpui_kit::img(source).absolute().inset_0().size_full().object_fit(gpui_kit::ObjectFit::Contain).grayscale(true).opacity(HELD_PICTURE)
}

// The tile a soundboard effect plays across.
// GAP: a focused tile filling an activity's stage has no known size here; 960 wide stands in.
pub(super) fn effect_area(size: TileSize) -> (f32, f32) {
    match size {
        TileSize::Card(w) => (w, w * 9. / 16.),
        TileSize::Focus { w, h, .. } => (w, h),
        TileSize::Fill => (960., 540.),
    }
}

// Speaking: 2px of green with a 1px dark line inside it (neutral when they're muted for you).
// A soundboard sound gets the accent instead, the colour the picker marks a playing sound with, so it never reads as
// someone talking; it outranks the green while it plays.
pub(super) fn tile_ring(sounding: bool, local_muted: bool, radius: f32) -> Div {
    // The stage is always dark, so the dark theme's green.
    let color = match (sounding, local_muted) {
        (true, _) => palette::stage::accent(),
        (false, true) => stage::wash(0.42),
        (false, false) => palette::status(crate::discord::Status::Online),
    };
    // Both lines share the tile's outline, so each is inset by its own width.
    let line = |width: f32, color| div().absolute().inset_0().squircle(radius).border(px(width)).border_color(color); // lint-allow(custom-mark): ui::speaking_ring lacks a double ring sized by the tile's computed radius
    div().absolute().inset_0().child(line(RING + 1., gpui_kit::black())).child(line(RING, color))
}

// Discord's paused stream: the streamer's app is out of sight, so its last picture stays under this.
fn paused_notice(mine: bool, name: &str) -> gpui_kit::Div {
    let line = match mine {
        true => "Swap to your application to resume.".to_owned(),
        false => format!("{name} has minimized their application... sit tight!"),
    };
    // lint-allow(custom-mark): ui::badged places marks on a corner; this scrim covers the whole tile
    ui::col()
        .absolute()
        .inset_0()
        .items_center()
        .justify_center()
        .gap_1()
        .p_3()
        .text_center()
        .bg(stage::ended().opacity(PAUSED_SCRIM))
        .child(div().text_size(ui::TEXT_MD).font_weight(FontWeight::MEDIUM).text_color(stage::strong()).child("Stream Paused"))
        .child(div().text_size(ui::TEXT_XS).text_color(stage::muted()).child(line))
}

// How much of the paused picture the notice covers.
const PAUSED_SCRIM: f32 = 0.85;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn banner_colour_stays_dark_enough_for_white_names() {
        assert!(banner_tile_color(0xFFFFFF).l <= 0.45);
        assert!(banner_tile_color(0x000000).l >= 0.2);
    }
}
