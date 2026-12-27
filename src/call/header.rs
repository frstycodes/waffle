use crate::ui::Icon;
use crate::ui;
use super::*;

// Someone writing in the voice chat: the typing mark on the chat button's corner.
const TYPING_MARK: f32 = 8.;

impl Waffle {
    // The call view, with the voice channel's chat beside it when open (the stage shrinks; the
    // chat never covers the stream).
    // The panel slides in from the window's right edge and back out the same way, the stage narrowing
    // with it: its width rides one critically damped spring, so a click mid-slide reverses from where
    // it is. The panel keeps its full width inside a clip that grows from the right.
    pub(crate) fn render_call_with_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.call.is_none() {
            return self.join_screen(cx);
        }
        if self.stage_ui.popout.is_some() {
            return Some(self.popped_out_stage(cx));
        }
        self.call_and_chat(window, cx)
    }

    // The stage and the chat beside or over it, in whichever window draws the call.
    pub(super) fn call_and_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let call_channel = self.call.as_ref()?.channel.clone();
        let reveal = self.call_chat_reveal(window, cx);
        // Leaving shows another channel's messages, so only the call's own chat slides out.
        let on_call_channel = self.channel.as_ref().is_some_and(|c| c.id == call_channel.id);
        let floats = self.call_chat_floats(window);
        let drawer = (reveal > 0.001 && on_call_channel).then(|| {
            let width = self.call_chat_width(window);
            let panel = self.call_chat_drawer(&call_channel, window, cx);
            if floats {
                return self.floating_chat(panel, width, reveal, window, cx);
            }
            self.above_game(div().w(px(width * reveal)).flex_none().h_full().overflow_hidden().child(div().w(px(width)).h_full().child(panel)))
        });
        let audience_reveal = self.audience_reveal(window, cx);
        let audience = (audience_reveal > 0.001).then(|| self.audience_drawer(cx)).flatten().map(|panel| {
            let width = self.call_chat_width(window);
            match floats {
                true => self.floating_chat(panel, width, audience_reveal, window, cx),
                false => div().w(px(width * audience_reveal)).flex_none().h_full().overflow_hidden().child(div().w(px(width)).h_full().child(panel)).into_any_element(),
            }
        });
        let drawer = drawer.into_iter().chain(audience).collect::<Vec<_>>();
        let (floating, docked) = if floats { (drawer, Vec::new()) } else { (Vec::new(), drawer) };
        let call = self.render_call(window, cx)?;
        let previews = self.render_call_previews(cx).map(|p| self.above_game(p));
        Some(ui::row().items_stretch().size_full().child(div().relative().flex_1().min_w_0().h_full().child(call).children(previews).children(floating)).children(docked).into_any_element())
    }

    // 0 closed to 1 open. A critically damped spring keeps its velocity when re-targeted, so reversing
    // mid-slide never snaps; reduced motion lands at once. 260ms: Apple's drawer response (~0.3s) at the
    // app's quicker pace.
    pub(super) fn call_chat_reveal(&self, window: &mut Window, cx: &mut App) -> f32 {
        let target = if self.call_chat_shown() { 1. } else { 0. };
        gpui_kit::base::spring("call-chat-reveal", target, gpui_kit::base::Spring::new(ui::DUR_PANEL), window, cx)
    }

    pub(super) fn call_chat_drawer(&mut self, channel: &discord::Channel, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let pins = self.stage_ui.chat_pins;
        let body = match pins {
            true => ui::col().flex_1().min_h_0().px_2().child(self.pins_body(cx)),
            false => {
                let messages = self.render_messages(0., cx).into_any_element();
                let composer = self.render_composer(window, cx).into_any_element();
                self.feed_above_composer(messages, cx).child(composer)
            }
        };
        ui::col()
            .relative()
            .size_full()
            .bg(theme.background)
            .border_l_1()
            .border_color(theme.sidebar_border)
            .child(
                ui::row()
                    .h(px(HEADER_HEIGHT))
                    .flex_none()
                    .pl_4()
                    .pr_2()
                    .gap_2()
                    .window_control_area(gpui_kit::WindowControlArea::Drag)
                    .border_b_1()
                    .border_color(theme.sidebar_border)
                    .child(Icon::new(if pins { Glyph::Pin } else { Glyph::VolumeHigh }).size(ui::ICON_XL).text_color(theme.muted_foreground))
                    .child(ui::line(if pins { "Pinned Messages".to_owned() } else { channel.name.clone() }).flex_1().font_weight(FontWeight::MEDIUM).text_color(palette::strong(cx)))
                    .children(self.chat_tools(channel, cx))
                    .child(ui::Button::new("call-chat-close").variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::IconSm).icon(Glyph::X).tooltip_text("Close Chat").occlude().on_click(cx.listener(|this, _, _, cx| {
                        this.call_chat = false;
                        cx.notify(); // lint-allow(global-notify): closing the call chat reshapes the stage (main) and the columns beside it
                    })))
                    .child(self.caption_clearance(true))
                    .map(|bar| ui::drag_through(bar, None)),
            )
            .child(body)
            .child(self.resize_handle(crate::Edge::CallChat, cx))
            .into_any_element()
    }

    // The chat's own tools, as over any channel: its notifications and its pins, which take the chat's place.
    fn chat_tools(&self, channel: &discord::Channel, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let tool = |id: &'static str, glyph, tip: &'static str| ui::Button::new(id).variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::IconSm).icon(glyph).tooltip_text(tip).occlude();
        let bell = self.call.as_ref().and_then(|c| c.guild_id.clone()).map(|guild_id| {
            let muted = self.guild_settings.get(&guild_id).is_some_and(|s| s.channel_muted(&channel.id));
            let (tip, glyph) = if muted { ("Unmute or change notifications", Glyph::BellSlash) } else { ("Notification Settings", Glyph::Bell) };
            let channel = channel.clone();
            tool("call-chat-notify", glyph, tip).on_mouse_down(MouseButton::Left, cx.listener(move |this, e: &MouseDownEvent, _, cx| this.open_notify_menu(channel.clone(), guild_id.clone(), e.position, cx))).into_any_element()
        });
        let pins = tool("call-chat-pins", Glyph::Pin, if self.stage_ui.chat_pins { "Show Chat" } else { "Pinned Messages" }).toggled(self.stage_ui.chat_pins).on_click(cx.listener(|this, _, _, cx| {
            this.stage_ui.chat_pins = !this.stage_ui.chat_pins;
            match this.stage_ui.chat_pins {
                true => this.open_pins(cx),
                false => this.redraw(Column::Main, cx),
            }
        }));
        bell.into_iter().chain([pins.into_any_element()]).collect()
    }

    // Shows or hides the voice channel's text chat beside the call, as Discord's chat button does.
    pub(crate) fn toggle_call_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.call_chat_shown() {
            self.call_chat = false;
            return cx.notify(); // lint-allow(global-notify): closing the call chat reshapes the stage (main) and the columns beside it
        }
        let Some(channel) = self.call.as_ref().map(|c| c.channel.clone()) else { return };
        self.open_call_chat(channel, window, cx);
    }

    pub(crate) fn call_chat_width(&self, window: &Window) -> f32 {
        chat_width(self.prefs.call_chat_width, f32::from(window.viewport_size().width))
    }

    // The header line over the stage: it drags the window, and clears Windows' caption buttons while the
    // stage runs to the window's right edge (`stage_reaches_edge`).
    pub(crate) fn stage_head(&self, header: impl IntoElement, reaches_edge: bool) -> Div {
        ui::row()
            .h(px(FOCUS_HEAD))
            .flex_none()
            .pl(px(STAGE_PAD))
            .pr_2()
            // Drag area: every control inside it occludes it, or Windows' caption takes its clicks.
            .window_control_area(gpui_kit::WindowControlArea::Drag)
            .child(div().flex_1().min_w_0().child(header))
            .child(self.caption_clearance(reaches_edge))
            .map(|bar| ui::drag_through(bar, None))
    }

    // Whether the stage reaches the window's right edge: no chat docked beside it, or one still sliding in (its
    // header's room for the caption buttons isn't there yet), or one floating over it.
    pub(crate) fn stage_reaches_edge(&self, window: &mut Window, cx: &mut App) -> bool {
        self.call_chat_floats(window) || (!self.call_chat_shown() || self.call_chat_reveal(window, cx) < 1.) && (!self.audience_shown() || self.audience_reveal(window, cx) < 1.)
    }

    pub(crate) fn call_chat_shown(&self) -> bool {
        self.call_chat && self.call.as_ref().is_some_and(|call| self.channel.as_ref().is_some_and(|c| c.id == call.channel.id))
    }

    // .callhead, as Discord's: the room and its status; a focused stream adds whose screen it is on the left and
    // its quality and LIVE on the right; the participant count shows while the strip is folded away, and Show Chat
    // only while the chat is closed.
    pub(super) fn call_header(&self, cx: &mut Context<Self>) -> AnyElement {
        let call = self.call.as_ref().expect("in a call");
        let me = self.me.as_ref().map(|m| m.id.as_str());
        let streamer = self.focused_stream();
        let connecting = call.stage != Stage::Connected;
        let screen = streamer.clone().map(|id| {
            let name = self.user_name(&id, cx);
            // What they're sharing, when their presence says: the app's icon and name after whose screen it is.
            let app = self.activity_name(&id, cx).map(|app| {
                let icon = self.playing(&id, cx).map(|p| p.icon);
                ui::row().gap_1p5().min_w_0().text_color(stage::muted()).child(ui::app_tile(icon.as_deref(), &app, &app, ui::AVATAR_SM, cx)).child(ui::line(app))
            });
            ui::row().gap_2().min_w_0().child(ui::Separator::new().orientation(ui::Orientation::Vertical).bg(stage::wash(0.24))).child(ui::Avatar::new(self.user_avatar(&id, cx), ui::AVATAR_MD)).child(ui::line(format!("{name}’s Screen")).font_weight(FontWeight::MEDIUM)).children(app)
        });
        let quality = streamer.as_ref().and_then(|id| match me == Some(id.as_str()) {
            true => Some(quality_label(self.prefs.stream_resolution, self.prefs.stream_fps)),
            false => call.watched(id).and_then(arriving_quality),
        });
        let live = streamer.is_some().then(|| ui::row().gap_1().children(quality.map(|q| ui::Badge::empty().colors(gpui_kit::black().opacity(0.56), gpui_kit::white()).font_features(tabular()).child(q.to_uppercase()))).child(ui::Badge::live()));
        let count = self.participants().len();
        let people = (self.call_focus.is_some() && self.stage_ui.strip_hidden).then(|| {
            ui::row().id("call-people").flex_none().gap_1().text_color(stage::muted()).child(Icon::new(Glyph::Users).size(ui::ICON_XL)).child(count.to_string()).tooltip(ui::Tooltip::text("Participants"))
        });
        // A DM call's stage is opened from its window; this is the way back to the chat (Esc too).
        let back = call.guild_id.is_none().then(|| keeps_chrome(stage_button("back-to-chat", "Back to chat", cx), cx).occlude().on_click(cx.listener(|this, _, window, cx| this.back_to_chat(window, cx))));
        let chat = (call.guild_id.is_some() && !self.call_chat_shown()).then(|| self.chat_toggle(cx));
        ui::row()
            .h(px(FOCUS_HEAD))
            .gap_2()
            .text_color(stage::strong())
            .child(
                ui::row()
                    .flex_1()
                    .gap_2()
                    .child(Icon::new(Glyph::VolumeHigh).size(ui::ICON_XL).text_color(stage::muted()))
                    .child(ui::line(self.activity_title(&call.channel.name, cx)).text_size(ui::TEXT_MD).font_weight(FontWeight::SEMIBOLD))
                    .when(connecting, |d| d.child(div().flex_none().text_size(ui::TEXT_XS).font_weight(FontWeight::MEDIUM).text_color(stage::muted()).child("Connecting")))
                    .children(self.call_status_line(&call.channel, cx))
                    .children(screen),
            )
            .child(ui::row().flex_none().gap_4().children(self.verified_mark()).children(live).children(people).children(self.activity_invite_button(cx)).children(back).children(chat))
            .into_any_element()
    }

    // The voice channel's chat: "Show Chat" / "Hide Chat", highlighted while mentions wait or for a
    // while after new messages, with the count on its corner (mentions, else unread).
    pub(crate) fn chat_toggle(&self, cx: &mut Context<Self>) -> ui::Button {
        let open = self.call_chat_shown();
        // Someone writing there shows as dots in the bubble, and keeps the button lit.
        let typing = !open && self.call.as_ref().is_some_and(|c| !self.typers_in(&c.channel.id).is_empty());
        keeps_chrome(stage_icon_button("call-chat", Glyph::ChatRound, if open { "Hide Chat" } else { "Show Chat" }, open || typing || self.call_chat_highlighted(), cx), cx)
            .autofocus(self.stage_ui.chat_left_by_key && !open)
            .relative()
            .children(self.call_chat_badge().or_else(|| typing.then(|| corner_mark(ui::status_mark(crate::discord::Mark::Typing, TYPING_MARK)))))
            .occlude()
            .on_click(cx.listener(|this, _, window, cx| this.toggle_call_chat(window, cx)))
    }

    // Only for the voice channel we're in.
    pub(super) fn call_chat_badge(&self) -> Option<Div> {
        let (mentions, unread) = self.call_chat_counts()?;
        let badge = match (mentions, unread) {
            (0, 0) => return None,
            (0, unread) => ui::Badge::count(unread),
            (mentions, _) => ui::Badge::count(mentions),
        };
        Some(corner_mark(badge))
    }

    // The chevron above the filmstrip that folds it away and back, as Discord's.
    pub(super) fn strip_toggle(&self, shown: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> { // lint-allow(custom-component): ui::Button lacks a stage tone with a corner badge; this wraps it for the call header
        let (glyph, tip) = if shown { (Glyph::ChevronDown, "Hide Members") } else { (Glyph::ChevronUp, "Show Members") };
        // It occludes, so it counts as the stage's chrome: hovering it keeps the header and the bar up.
        ui::icon_area("strip-toggle", keeps_chrome(ui::row().id("strip-toggle"), cx) // lint-allow(custom-button): ui::round_button lacks a stage toggle with a corner badge
            .occlude()
            .h(px(STRIP_TOGGLE))
            .px_2p5()
            .gap_1p5()
            .rounded_full()
            .bg(gpui_kit::black().opacity(0.6))
            .text_color(gpui_kit::white())
            .cursor_pointer()
            .hover(|s| s.bg(gpui_kit::black().opacity(0.75)))
            .child(Icon::new(glyph).size(ui::ICON_SM))
            .child(Icon::new(Glyph::Users).size(ui::ICON_MD))
            .tooltip(move |window, cx| ui::Tooltip::new(tip).build(window, cx))
            .on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.stage_ui.strip_hidden = !this.stage_ui.strip_hidden;
                this.redraw(Column::Main, cx);
            })))
    }
}

// What a watched stream comes in at: "1080P 60FPS", without the rate until there's a second of it.
pub(super) fn arriving_quality(watch: &crate::live_call::Watching) -> Option<String> {
    let height = watch.frame.as_ref()?.size(0).height.0;
    Some(match frame_rate(watch.arrivals.iter().map(Instant::elapsed)) {
        Some(fps) => format!("{height}P {fps}FPS"),
        None => format!("{height}P"),
    })
}

// The rate a stream runs at, from how long ago its frames came: the nearest of Discord's, so a late frame doesn't
// flicker the badge. None until there's a second of them.
fn frame_rate(ages: impl Iterator<Item = Duration>) -> Option<u32> {
    let (mut recent, mut whole_second) = (0u32, false);
    for age in ages {
        match age < Duration::from_secs(1) {
            true => recent += 1,
            false => whole_second = true,
        }
    }
    [5, 15, 30, 60].into_iter().min_by_key(|rate| recent.abs_diff(*rate)).filter(|_| whole_second && recent > 0)
}

// A mark on a header button's corner, ringed in the stage's own ground.
fn corner_mark(mark: impl IntoElement) -> Div {
    div().absolute().right_neg_1().bottom_neg_1().rounded_full().border_2().border_color(stage::bg()).child(mark) // lint-allow(custom-mark): ui::badged lacks a stage-ringed corner badge on a control
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stream_says_the_rate_its_frames_come_at() {
        let every = |ms: u64, n: u64| (0..n).map(move |i| Duration::from_millis(i * ms));
        assert_eq!(frame_rate(every(33, 60)), Some(30));
        assert_eq!(frame_rate(every(16, 120)), Some(60));
        assert_eq!(frame_rate(every(33, 10)), None, "not a second of it yet");
        assert_eq!(frame_rate(every(2000, 3).skip(1)), None, "stalled");
    }
}
