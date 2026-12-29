// The player's controls drawn over the video: the centre button, the bar, the scrubber, the corners and the volume.
use crate::ui::{Icon, Squircle as _};
use crate::ui;

use super::*;

// Under this width the time says only where the clip is; under the second there's no room for it at all.
const NARROW: f32 = 300.;
const TIMED: f32 = 190.;
// The volume slider, out beside the speaker.
const VOLUME_WIDTH: f32 = 76.;
const VOLUME_LEAST: f32 = 40.;
// The row's padding, both ends together.
const ROW_PAD: f32 = 16.;
// Half the widest time the scrubber's label says, so it never leaves the video.
const LABEL_HALF: f32 = 24.;
// The shade's black where the scrubber sits and at the foot.
const SHADE: (f32, f32) = (0.6, 0.84);
// A control under the pointer.
const WASH: f32 = 0.16;

impl VideoPlayer {
    // The round play button over the poster, and over the last frame once the video ends.
    pub(super) fn center_button(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement { // lint-allow(custom-component): ui::round_button lacks a video-tone centre play button that fades with the chrome
        let loading = matches!(self.stage, Stage::Loading);
        let size = self.press_frame(Control::Center, CENTER, window, cx);
        let lift = size.target().y_px();
        let side = size.target().width_px().unwrap_or(CENTER);
        let face = ui::row()
            .relative()
            .top(px(lift))
            .size(px(side))
            .rounded_full()
            .map(|face| ui::glazed(face, ui::GlassVariant::Clear, cx))
            .justify_center()
            .text_color(gpui_kit::white())
            .child(match loading {
                true => loading_dots(),
                false => Icon::new(Glyph::Play).size(px(side / 2.)).into_any_element(),
            });
        let ended = matches!(&self.stage, Stage::Ready(p) if !p.is_playing() && p.is_ended());
        self.control(Control::Center, if ended { "Play Again" } else { "Play" }, ui::row().size(px(CENTER)).justify_center().child(face), |this, _, cx| this.toggle(cx), cx)
    }

    // The controls along the foot, bare on a soft shade (design/explore-video-player.html, No bar): the scrubber across the
    // whole width, then play, volume and time, with tracks and full screen at the far end. Never glass. Before it has played,
    // only volume and full screen are there.
    pub(super) fn bar(&mut self, alpha: f32, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let times = match &self.stage {
            Stage::Ready(p) => Some((self.scrub.as_ref().map_or(p.position(), |s| s.at), p.duration())),
            _ => None,
        };
        let width = self.size.get().0;
        let play = times.is_some().then(|| {
            let (glyph, label) = if self.is_playing() { (Glyph::Pause, "Pause") } else { (Glyph::Play, "Play") };
            self.icon_button(Control::Play, glyph, label, |this, _, cx| this.toggle(cx), window, cx)
        });
        let scrubber = times.map(|(position, duration)| self.scrubber(if duration.is_zero() { 0. } else { position.as_secs_f32() / duration.as_secs_f32() }, duration, cx));
        let tracks = self.track_picker(window, cx);
        // What the row's padding and its other buttons leave the volume slider.
        let buttons = 2 + usize::from(play.is_some()) + usize::from(tracks.is_some());
        let volume = self.volume(width - ROW_PAD - buttons as f32 * SLOT, window, cx);
        let (glyph, label) = if self.fullscreen { (Glyph::FullscreenExit, "Exit Full Screen") } else { (Glyph::Fullscreen, "Full Screen") };
        let full = self.icon_button(Control::Fullscreen, glyph, label, |this, window, cx| this.set_fullscreen(!this.fullscreen, window, cx), window, cx);
        // Its sound is in something nothing here plays: said once, over the scrubber.
        let unheard = match &self.stage {
            Stage::Ready(playback) => playback.unheard().map(|name| format!("No sound: it's in {name}, which Waffle can't play.")),
            _ => None,
        };
        // A narrow video says only where it is, and gives that up to the volume while it's out.
        let narrow = width < NARROW;
        let time = times.filter(|_| width >= TIMED && !(narrow && self.volume_open())).map(|(position, duration)| {
            ui::row()
                .flex_none()
                .gap_1()
                .pl_1()
                .text_size(ui::TEXT_XS)
                .font_features(ui::tabular())
                .text_color(gpui_kit::white())
                .child(crate::playback::time_label(position))
                .when(!narrow, |time| time.child(div().text_color(gpui_kit::white().opacity(0.72)).child("/")).child(crate::playback::time_label(duration)))
        });
        let shade = |top: f32, bottom: f32| linear_gradient(180., linear_color_stop(gpui_kit::black().opacity(top), 0.), linear_color_stop(gpui_kit::black().opacity(bottom), 1.));
        // lint-allow(unreachable-click): only keeps a click between the controls off the video; the ui::Slider and the buttons in it carry the actions, and the player's keys do the same
        let foot = ui::col()
            .id("video-bar")
            .absolute()
            .left_0()
            .right_0()
            .bottom_0()
            .px_2()
            .pb_1()
            .children(unheard.map(|note| ui::line(note).px_1p5().text_size(ui::TEXT_XS).text_color(gpui_kit::white())))
            .children(scrubber)
            .child(ui::row().children(play).child(volume).children(time).child(div().flex_1()).children(tracks).child(full))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(|_, _, cx| cx.stop_propagation());
        // A three-stop gradient as two halves, dark enough under the scrubber that white reads on a white picture.
        let shade = div()
            .absolute()
            .left_0()
            .right_0()
            .bottom_0()
            .h_24()
            .child(div().absolute().top_0().left_0().right_0().h(relative(0.45)).bg(shade(0., SHADE.0)))
            .child(div().absolute().top(relative(0.45)).bottom_0().left_0().right_0().bg(shade(SHADE.0, SHADE.1)));
        div().absolute().inset_0().opacity(alpha).child(shade).child(foot).into_any_element()
    }

    // Hover lifts a control 1px; pressing shrinks it to 94%, springing back with a slight overshoot.
    pub(super) fn press_frame(&mut self, control: Control, side: f32, window: &mut Window, cx: &App) -> gpui_motion_kit::core::Frame {
        let (hot, pressed) = (self.hot == Some(control), self.pressed == Some(control));
        let target = Target::default().y(if hot && !pressed { -1. } else { 0. }).width(if pressed { side * 0.94 } else { side });
        *self.motions.frame_one(control, Motion::new(target).transition(pop()), window, cx)
    }

    pub(super) fn icon_button( // lint-allow(custom-component): ui::Button lacks the OnMedia tone with a toggled state
        &mut self,
        control: Control,
        glyph: Glyph,
        label: &'static str,
        action: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let frame = self.press_frame(control, SLOT, window, cx);
        let scale = frame.target().width_px().unwrap_or(SLOT) / SLOT;
        let face = div()
            .relative()
            .top(px(frame.target().y_px()))
            .text_color(gpui_kit::white())
            .opacity(if self.hot == Some(control) { 1. } else { 0.86 })
            .child(Icon::new(glyph).size(px(ICON * scale)));
        let slot = ui::row().size(px(SLOT)).flex_none().justify_center().squircle(ui::RADIUS_SM).when(self.hot == Some(control), |slot| slot.bg(gpui_kit::white().opacity(WASH))).child(face);
        self.control(control, label, slot, action, cx)
    }

    // Wires a control's hover, press and click; the click stays off the video under it.
    pub(super) fn control(&mut self, control: Control, label: &'static str, body: gpui_kit::Div, action: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static, cx: &mut Context<Self>) -> AnyElement {
        body.id(SharedString::from(format!("video-{control:?}")))
            .cursor_pointer()
            .tooltip(move |window, cx| ui::Tooltip::new(label).build(window, cx))
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                match *hovered {
                    true => this.hot = Some(control),
                    false if this.hot == Some(control) => this.hot = None,
                    false => {}
                }
                cx.notify();
            }))
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                this.pressed = Some(control);
                cx.stop_propagation();
                cx.notify();
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| {
                this.pressed = None;
                cx.notify();
            }))
            .on_mouse_up_out(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                if this.pressed == Some(control) {
                    this.pressed = None;
                    cx.notify();
                }
            }))
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                window.focus(&this.focus, cx);
                action(this, window, cx);
            }))
            .into_any_element()
    }

    // Plain white until the pointer is on it; the bar stays up while it is, or while it's dragged.
    pub(super) fn scrubber(&mut self, fraction_played: f32, duration: Duration, cx: &mut Context<Self>) -> AnyElement {
        let (this, done) = (cx.weak_entity(), cx.weak_entity());
        let white = gpui_kit::white();
        let slider = ui::Slider::new("video-seek")
            .variant(ui::SliderVariant::Subtle)
            .value(fraction_played)
            .step(if duration.is_zero() { 0. } else { SKIP.as_secs_f32() / duration.as_secs_f32() })
            .colors(white.opacity(0.8), white.opacity(0.24), white)
            .on_value_change(move |at, _, cx| {
                this.update(cx, |this, cx| this.scrub_to(at, cx)).ok();
            })
            // The keyboard goes back to the player, whose arrows skip.
            .on_value_commit(move |window, cx| {
                done.update(cx, |this, cx| {
                    window.focus(&this.focus, cx);
                    this.end_scrub(cx);
                })
                .ok();
            });
        let record = self.seek_bounds.clone();
        // The time under the pointer, kept whole at either end of the scrubber.
        let pointed = match (&self.scrub, self.hot) {
            (Some(_), _) => Some(fraction_played),
            (None, Some(Control::Scrubber)) => self.seek_at,
            _ => None,
        };
        let long = f32::from(self.seek_bounds.get().size.width);
        let label = pointed.filter(|_| long > 2. * LABEL_HALF).map(|at| {
            let middle = (at * long).clamp(LABEL_HALF, long - LABEL_HALF);
            ui::row().absolute().bottom_full().left(px(middle)).w_0().justify_center().child(ui::media_label().font_features(ui::tabular()).child(crate::playback::time_label(duration.mul_f32(at))))
        });
        div()
            .id("video-scrubber")
            .relative()
            .mx_1p5() // lint-allow(raw-margin): the scrubber's ends line up with the glyphs under it, which sit inside their slots
            .child(canvas(move |bounds, _, _| record.set(bounds), |_, _, _, _| {}).absolute().size_full())
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                match *hovered {
                    true => this.hot = Some(Control::Scrubber),
                    false if this.hot == Some(Control::Scrubber) => this.hot = None,
                    false => {}
                }
                cx.notify();
            }))
            .on_mouse_move(cx.listener(|this, e: &gpui_kit::MouseMoveEvent, _, cx| {
                let bounds = this.seek_bounds.get();
                let at = Some(fraction(e.position.x - bounds.left(), bounds.size.width));
                if this.seek_at != at {
                    this.seek_at = at;
                    cx.notify();
                }
            }))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(slider)
            .children(label)
            .into_any_element()
    }

    fn volume_open(&self) -> bool {
        self.over_volume || self.adjusting_volume
    }

    // The speaker mutes on click; with the pointer on it its slider comes out beside it.
    fn volume(&mut self, room: f32, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let glyph = if self.level.heard() == 0. { Glyph::VolumeOff } else { Glyph::VolumeHigh };
        let label = if self.level.muted { "Unmute" } else { "Mute" };
        let button = self.icon_button(Control::Volume, glyph, label, |this, _, cx| this.set_level(Level { muted: !this.level.muted, ..this.level }, cx), window, cx);
        let full = room.clamp(VOLUME_LEAST, VOLUME_WIDTH);
        let open = if self.volume_open() { full } else { 0. };
        let out = self.motions.frame_one(Control::VolumePanel, Motion::new(Target::default().width(open)).transition(fade()), window, cx).target().width_px().unwrap_or(open).max(0.);
        let (this, done) = (cx.weak_entity(), cx.weak_entity());
        let white = gpui_kit::white();
        let slider = (out > 0.5).then(|| {
            let slider = ui::Slider::new("video-volume-level")
                .value(self.level.heard())
                .step(0.05)
                .colors(white, white.opacity(0.32), white)
                .on_value_change(move |volume, _, cx| {
                    this.update(cx, |this, cx| {
                        this.adjusting_volume = true;
                        this.set_level(Level { volume, muted: volume == 0. }, cx);
                    })
                    .ok();
                })
                // The keyboard goes back to the player, whose keys play, skip and mute.
                .on_value_commit(move |window, cx| {
                    done.update(cx, |this, cx| {
                        window.focus(&this.focus, cx);
                        this.adjusting_volume = false;
                        cx.notify();
                    })
                    .ok();
                });
            div().w(px(out)).flex_none().overflow_hidden().opacity((out / full).min(1.)).child(div().w(px(full)).px_1p5().child(slider))
        });
        ui::row()
            .id("video-volume")
            .flex_none()
            .child(button)
            .children(slider)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                if this.over_volume != *hovered {
                    this.over_volume = *hovered;
                    cx.notify();
                }
            }))
            .into_any_element()
    }
}
