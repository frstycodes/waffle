// What the system shows around the preview: its notifications, and the Dock (the taskbar on Windows) with Waffle in it.
use std::{f32::consts::PI, time::Instant};

use gpui_kit::{
    App, Div, FontWeight, SharedString, Window,
    base::{Transition, transition},
    div, img, prelude::*, px,
};

use super::Step;
use crate::{
    Waffle,
    icons::Glyph,
    motion, palette,
    ui::{self, Icon, Squircle},
};

const TOAST_WIDTH: f32 = 320.;
const APP: f32 = 56.;
// The apps either side of Waffle's, drawn as plain tiles so only one icon says anything.
const OTHERS: usize = 2;
// A new icon hops as an app does when it opens, twice and lower the second time.
const HOPS: [(f32, f32, f32); 2] = [(0., 0.34, 26.), (0.34, 0.24, 9.)];

fn hop(t: f32) -> f32 {
    HOPS.iter().filter(|(from, over, _)| (*from..from + over).contains(&t)).map(|(from, over, high)| high * ((t - from) / over * PI).sin()).sum()
}

impl Waffle {
    // Two of the system's own notifications, as they'd arrive with these switches.
    pub(super) fn toasts(&self, on: bool, top: f32, window: &mut Window, cx: &mut App) -> Div {
        let prefs = &self.prefs;
        let loud = !prefs.silenced_cues.contains(&crate::sounds::Cue::Mention);
        let mut toast = |id: &'static str, title: &'static str, text: SharedString, on: bool| {
            let away = transition(id, f32::from(!on), Transition::new(super::GLIDE).easing(motion::ease_out()), window, cx);
            ui::PopoverContent::new(cx)
                .w(px(TOAST_WIDTH))
                .p_2p5()
                .flex_row()
                .items_center()
                .gap_3()
                // lint-allow(raw-px): how far off the window's edge it still is
                .translate_x(px((TOAST_WIDTH + 60.) * away))
                .child(img(prefs.app_icon.asset()).size_10().flex_none())
                .child(
                    ui::col()
                        .flex_1()
                        .text_size(ui::TEXT_DETAIL)
                        .line_height(ui::LINE_DETAIL)
                        .child(ui::line(title).font_weight(FontWeight::SEMIBOLD).text_color(palette::strong(cx)))
                        .child(ui::line(text).text_color(palette::text(cx))),
                )
                .when(loud, |d| d.child(Icon::new(Glyph::VolumeHigh).size(ui::ICON_LG).flex_none().text_color(palette::muted(cx))))
        };
        let you = self.me.as_ref().map_or("you", |me| me.name.as_str());
        let first = toast("first-run-mention", "Pilar in #general", format!("@{you} are you still driving?").into(), on && prefs.desktop_notifications);
        let second = toast("first-run-friend", "Ode is online", "Say hi in your DMs".into(), on && prefs.desktop_notifications && self.account_settings.friend_online_notifications);
        // lint-allow(raw-px): below the panel's own top edge, wherever the platform puts that
        ui::col().absolute().right_7().top(px(top + 12.)).gap_2().child(first).child(second)
    }

    // The Dock along the panel's foot, Waffle's icon in the middle of it.
    pub(super) fn first_run_dock(&self, step: Option<Step>, middle: f32, window: &mut Window, cx: &mut App) -> Div {
        let on = step.is_some_and(Step::docked);
        let away = transition("first-run-dock", f32::from(!on), Transition::new(super::GLIDE).easing(motion::ease_out()), window, cx);
        let since = self.first_run.as_ref().and_then(|run| run.hopped).map(|at| Instant::now().duration_since(at).as_secs_f32());
        let up = since.filter(|_| !cx.reduce_motion()).map_or(0., hop);
        if since.is_some_and(|t| t < HOPS[1].0 + HOPS[1].1) && !cx.reduce_motion() {
            window.request_animation_frame();
        }
        // lint-allow(custom-mark): ui::badged marks a face with a ring in its surface's colour; the system draws a Dock badge with none
        let count = (step == Some(Step::Alerts) && self.prefs.dock_badge).then(|| div().absolute().top_0().right_0().child(ui::Badge::count(4)));
        // lint-allow(raw-px): the hop's height at this moment
        let ours = div().relative().size(px(APP)).flex_none().translate_y(px(-up)).child(img(self.prefs.app_icon.asset()).size_full()).children(count);
        // An app icon's own margins: its tile fills about four fifths of the picture.
        let other = || div().size(px(APP)).flex_none().p_1p5().child(div().size_full().squircle(ui::RADIUS_SM).bg(palette::selected(cx)));
        let dock = ui::PopoverContent::new(cx)
            .p_1p5()
            .flex_row()
            .items_center()
            .gap_1()
            .squircle(ui::RADIUS_LG)
            .children((0..OTHERS).map(|_| other()))
            .child(ours)
            .children((0..OTHERS).map(|_| other()));
        let width = APP * 5. + 28.;
        // lint-allow(raw-px): centred under the preview, and how far under the window's edge it still is
        div().absolute().bottom_5().left(px(middle - width / 2.)).w(px(width)).translate_y(px((APP * 2.4) * away)).child(dock)
    }
}

#[cfg(test)]
mod tests {
    use super::hop;

    #[test]
    fn a_hop_starts_and_ends_on_the_dock() {
        assert!(hop(0.) < 0.01 && hop(1.) == 0.);
        assert!(hop(0.17) > hop(0.46) && hop(0.46) > 5.);
    }
}
