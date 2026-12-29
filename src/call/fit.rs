// How the call stage fits the space it has: the control bar drops Invite, then its second section, as it narrows
// (Discord's widths, `Tray`), and the voice chat floats over the stage once docking it beside the stage would crowd it.
use crate::ui::Icon;
use super::{grid::{CARETS_UNTIL, Tray}, *};

// The stage keeps at least this width beside a docked chat; narrower, the chat floats over it instead.
const CHAT_DOCKS_FROM: f32 = 480.;
// The chat is never wider than this, so on a big screen it always docks beside the stage rather than float.
pub(super) const CHAT_MAX_WIDTH: f32 = 640.;
// The red button: wider and taller than the bar's other controls, so leaving is the easiest press to find.
const LEAVE_WIDTH: f32 = 64.;
// The caret beside it, while the channel has an event or a stage to end.
const LEAVE_CARET: f32 = 24.;

impl Waffle {
    // Whether the voice chat floats over the stage rather than taking its width.
    pub(crate) fn call_chat_floats(&self, window: &Window) -> bool {
        self.call_stage_room(window) - self.call_chat_width(window) < CHAT_DOCKS_FROM
    }

    // The stage's width with no chat beside it.
    fn call_stage_room(&self, window: &Window) -> f32 {
        let beside = if self.call_fullscreen || self.is_call_popout(window) { 0. } else { RAIL_WIDTH + self.channels_width };
        f32::from(window.viewport_size().width) - beside
    }

    // The voice chat as a sheet over the stage's right edge, sliding in from it as it opens.
    pub(super) fn floating_chat(&self, panel: AnyElement, width: f32, reveal: f32, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let width = width.min(self.call_stage_room(window) - ui::Sheet::INSET * 2.);
        self.above_game(ui::Sheet::new("call-chat-float", panel, width, reveal, cx))
    }

    // The control bar for the width its slot has this frame (`Tray`): Invite at the left, then the mic and camera,
    // share, activities, soundboard and More, Disconnect, and the volume and full screen at the right.
    pub(super) fn call_controls(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.weak_entity();
        div().w_full().h(px(CONTROLS_HEIGHT)).child(ui::sized(move |size, window, cx| {
            let tray = Tray::for_width(f32::from(size.width));
            let carets = f32::from(window.viewport_size().width) > CARETS_UNTIL;
            this.update(cx, |waffle, cx| waffle.tray(tray, carets, cx).into_any_element()).unwrap_or_else(|_| div().into_any_element())
        }))
    }

    fn tray(&self, tray: Tray, carets: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let call = self.call.as_ref().expect("in a call");
        let connected = call.stage == Stage::Connected;
        // While a game runs the control stays pressed, its app's icon in the corner.
        let running = self.running_app_icon(cx);
        let launcher = if self.activities.launcher.is_some() || running.is_some() { Control::Open } else { Control::Rest };
        let activities = control("call-activities", Glyph::ActivitiesFill, "Start An Activity", launcher, connected)
            .relative()
            .children(running)
            .when(connected, |b| b.on_mouse_down(MouseButton::Left, cx.listener(|this, e: &MouseDownEvent, window, cx| this.toggle_launcher(e.position, window, cx))));
        let access = self.soundboard_access();
        let soundboard = (access != soundboard::Access::Hidden).then(|| {
            let on = connected && access == soundboard::Access::Ready;
            control("call-soundboard", Glyph::Soundboard, access.tip(), if self.soundboard_open() { Control::Open } else { Control::Rest }, on)
                .relative()
                .child(self.soundboard_probe(soundboard::CALL_CONTROL))
                .when(on, |b| b.on_click(cx.listener(|this, _, window, cx| this.open_soundboard(Some(soundboard::CALL_CONTROL), window, cx))))
        });
        let more = control("call-more", Glyph::More, "More Options", if self.menu.is_some() { Control::Open } else { Control::Rest }, true)
            .on_mouse_down(MouseButton::Left, cx.listener(|this, e: &MouseDownEvent, _, cx| this.open_stage_menu(e.position, cx)))
            .on_mouse_down(MouseButton::Right, cx.listener(|this, e: &MouseDownEvent, _, cx| this.open_stage_menu(e.position, cx)));
        let invite = (tray == Tray::Full).then(|| call.guild_id.clone().map(|guild| (guild, call.channel.id.clone()))).flatten().map(|(guild, channel)| {
            stage_icon_button("call-invite", Glyph::GroupPlus, "Invite to Voice", false, cx).on_click(cx.listener(move |this, _, window, cx| this.show_invite(guild.clone(), channel.clone(), window, cx)))
        });
        let fullscreen = self.call_fullscreen;
        let fullscreen = stage_icon_button("call-fullscreen", if fullscreen { Glyph::FullscreenExit } else { Glyph::Fullscreen }, if fullscreen { "Exit Full Screen" } else { "Full Screen" }, false, cx)
            .on_click(cx.listener(move |this, _, window, cx| this.set_call_fullscreen(!fullscreen, window, cx)));
        // Discord's Pop Out, left of Full Screen: the stage in a window of its own; there, it brings it back.
        let popped = self.stage_ui.popout.is_some();
        let on_top = self.stage_ui.popout_on_top;
        let pin = popped.then(|| {
            stage_icon_button("call-on-top", if on_top { Glyph::PinSlash } else { Glyph::Pin }, if on_top { "Remove From Top" } else { "Stay On Top" }, on_top, cx).on_click(cx.listener(|this, _, window, cx| this.toggle_popout_on_top(window, cx)))
        });
        let pop = stage_icon_button("call-popout", Glyph::Open, if popped { "Pop In" } else { "Pop Out" }, false, cx).on_click(cx.listener(|this, _, _, cx| this.toggle_call_popout(cx)));
        // A focused stream's volume (or a focused person's) sits beside it, as Discord's.
        let me = self.me.as_ref().map(|m| m.id.clone());
        let volume = self.call_focus.as_deref().and_then(|key| match key.split_once(':') {
            Some(("stream", id)) if call.watched(id).is_some() => Some((id.to_owned(), true)),
            Some(("user", id)) if me.as_deref() != Some(id) => Some((id.to_owned(), false)),
            _ => None,
        });
        let volume = volume.map(|(id, stream)| {
            stage_icon_button("call-focus-volume", Glyph::VolumeHigh, if stream { "Stream Volume" } else { "User Volume" }, false, cx).on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, e: &MouseDownEvent, _, cx| match stream {
                    true => this.open_stream_volume(id.clone(), e.position, cx),
                    false => this.voice_user_menu(&id, None, e.position, cx),
                }),
            )
        });
        // Floats over the focused tile: without occluding, a press on any control also reached the tile under it,
        // whose toggle re-focused (and re-watched) what Stop watching ended.
        keeps_chrome(div().id("call-controls"), cx)
            .occlude()
            .relative()
            .h(px(CONTROLS_HEIGHT))
            .flex()
            .justify_center()
            .items_center()
            .gap_3()
            .child(control_group(cx).child(self.mic_control(carets, cx)).child(self.camera_control(carets, cx)))
            .when(tray != Tray::Minimal, |bar| bar.child(control_group(cx).child(self.share_control(carets, cx)).child(activities).children(soundboard).child(more)))
            .child(self.leave_control(cx))
            .child(ui::row().absolute().left_0().top_0().h(px(CONTROLS_HEIGHT)).children(invite))
            .child(ui::row().absolute().right_0().top_0().h(px(CONTROLS_HEIGHT)).gap_2().children(volume).children(pin).child(pop).child(fullscreen))
    }

    // The one red button. Watching the stream shown big, it stops watching it rather than leaving, as
    // Discord's. One element across both, so a press that spans the switch still lands, and the glyph
    // cross-fades into the new action.
    fn leave_control(&self, cx: &mut Context<Self>) -> ui::ButtonGroup {
        let call = self.call.as_ref().expect("in a call");
        let me = self.me.as_ref().map(|m| m.id.as_str());
        let watching = self.focused_stream().filter(|id| call.watched(id).is_some() && me != Some(id.as_str()));
        let (glyph, tip) = match watching {
            Some(_) => (Glyph::ScreenOff, "Stop watching"),
            None => self.red_button_look(),
        };
        let icon = div().child(Icon::new(glyph).size(ui::ICON_XL)).with_animation(
            ElementId::Name(SharedString::from(format!("call-leave-{tip}"))),
            Animation::new(ui::DUR_POP).with_easing(|t| crate::motion::ease_out().sample(t)),
            |icon, t| icon.opacity(t).scale(0.25 + 0.75 * t),
        );
        let red = |id: &'static str, width: f32| ui::pressable(div().id(id), 0.92)
            .w(px(width))
            .h(px(CONTROLS_HEIGHT))
            .flex_none()
            .map(|b| ui::capsule(b, RADIUS_MD))
            .border_1()
            .border_color(stage::wash(0.2))
            .flex()
            .items_center()
            .justify_center()
            .bg(palette::danger())
            .text_color(gpui_kit::white())
            .cursor_pointer()
            .hover(|s| s.bg(palette::danger_hover()));
        let leave = red("call-leave", ui::softer(CONTROLS_HEIGHT, LEAVE_WIDTH))
            .child(icon)
            .tooltip(move |window, cx| ui::Tooltip::new(tip).build(window, cx))
            .on_click(cx.listener(move |this, _, _, cx| match watching.clone() {
                Some(id) => {
                    this.call_focus = None;
                    this.unwatch_stream(&id, cx);
                }
                None => this.press_red_button(cx),
            }));
        // With something of the channel's to end (its event, its stage), a caret holds that beside leaving.
        let ends = call.guild_id.as_ref().is_some_and(|guild| self.end_live_entry(&call.channel, guild).is_some());
        let leave = leave.when(ends, |b| {
            b.on_mouse_down(MouseButton::Right, cx.listener(|this, e: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                this.open_leave_menu(e.position, cx);
            }))
        });
        let group = ui::ButtonGroup::new().outer(super::leave_radius()).item(leave);
        match ends {
            false => group,
            true => group.item(red("call-leave-more", super::leave_caret(LEAVE_CARET)).child(Icon::new(Glyph::ChevronUpBold).size(ui::ICON_XS)).tooltip(ui::Tooltip::text("More Options")).on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.open_leave_menu(e.position, cx);
                }),
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_chat_stops_widening_and_docks_on_a_big_screen() {
        assert_eq!(chat_width(2000., 3000.), CHAT_MAX_WIDTH);
        assert_eq!(chat_width(500., 3000.), 500.);
        assert_eq!(chat_width(100., 3000.), CHAT_MIN_WIDTH);
        // A 1600-wide window with the default rail and channel list: the widest chat still leaves the stage room.
        assert!(1600. - (RAIL_WIDTH + crate::layout::CHANNELS_WIDTH) - chat_width(5000., 1600.) >= CHAT_DOCKS_FROM);
    }
}
