// The voice widget's right-click: how people show while you play, without going to settings.
use gpui_kit::{Anchor, AnyElement, Context, MouseButton, MouseDownEvent, SharedString, StatefulInteractiveElement, div, prelude::*, px};

use super::{GameOverlay, OverlayPrefs, RosterView};
use crate::ui::prelude::*;

const WIDTH: f32 = 232.;
#[cfg(debug_assertions)]
const DEMO_AT: (f32, f32) = (140., 150.);
const LARGE: f32 = 1.;
const SMALL: f32 = 0.75;
// The most Max Users Displayed goes to; 0 lists everyone.
const MAX_USERS: f32 = 25.;

type Set = fn(&mut OverlayPrefs);
type Choice = (&'static str, bool, Set);

// A group's title, then each choice: what it says, whether it's on, what picking it does.
fn groups(prefs: &OverlayPrefs) -> [(&'static str, Vec<Choice>); 3] {
    let small = prefs.voice_scale <= (LARGE + SMALL) / 2.;
    let names = prefs.roster;
    [
        ("Avatar Size", vec![("Large", !small, |p| p.voice_scale = LARGE), ("Small", small, |p| p.voice_scale = SMALL)]),
        (
            "Display Names",
            vec![
                ("Always", matches!(names, RosterView::Both | RosterView::Names), |p| p.roster = RosterView::Both),
                ("Only While Speaking", names == RosterView::NamesTalking, |p| p.roster = RosterView::NamesTalking),
                ("Never", names == RosterView::Avatars, |p| p.roster = RosterView::Avatars),
            ],
        ),
        ("Display Users", vec![("Always", !prefs.only_talking, |p| p.only_talking = false), ("Only While Speaking", prefs.only_talking, |p| p.only_talking = true)]),
    ]
}

#[cfg(debug_assertions)]
impl crate::Waffle {
    pub(crate) fn demo_widget_menu(&self, cx: &mut Context<Self>) {
        let Some(handle) = self.games.overlay else { return };
        cx.defer(move |cx| {
            _ = handle.update(cx, |view, _, cx| {
                view.menu = Some(gpui_kit::point(px(DEMO_AT.0), px(DEMO_AT.1)));
                cx.notify(); // lint-allow(waffle-notify, global-notify): the overlay window's own view, in a demo
            })
        });
    }
}

impl GameOverlay {
    pub(super) fn open_widget_menu(&mut self, event: &MouseDownEvent, cx: &mut Context<Self>) {
        cx.stop_propagation();
        self.menu = Some(event.position);
        cx.notify();
    }

    fn close_widget_menu(&mut self, cx: &mut Context<Self>) {
        if self.menu.take().is_some() {
            cx.notify();
        }
    }

    pub(super) fn widget_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let at = self.menu?;
        let prefs = &self.snap.prefs;
        let title = |text: &'static str| div().px_2p5().pt_2().pb_0p5().text_size(ui::TEXT_XS).font_weight(gpui_kit::FontWeight::SEMIBOLD).text_color(palette::faint(cx)).child(text);
        let sections = groups(prefs).map(|(name, choices)| {
            let rows = choices.into_iter().map(|(label, on, set)| {
                let id = SharedString::from(format!("overlay-{name}-{label}"));
                ui::DropdownMenuItem::new(id, cx)
                    .child(ui::line(label).flex_1())
                    .child(ui::RadioGroupItem::mark(on))
                    .on_click(cx.listener(move |this, _, _, cx| this.with_waffle(cx, |w, cx| w.update_prefs(cx, |p| set(&mut p.game_overlay)))))
            });
            // lint-allow(unvirtualized-list): the menu's fixed choices, seven in all
            ui::col().child(title(name)).children(rows)
        });
        let this = cx.weak_entity();
        let max = prefs.max_users;
        let slider = ui::Slider::new("overlay-menu-max").value(f32::from(max) / MAX_USERS).on_value_change(move |v, _, cx| {
            let max = (v.clamp(0., 1.) * MAX_USERS).round() as u8;
            _ = this.update(cx, |this, cx| {
                if this.snap.prefs.max_users != max {
                    this.with_waffle(cx, |w, cx| w.update_prefs(cx, |p| p.game_overlay.max_users = max));
                }
            });
        });
        let shown = if max == 0 { "Off".to_owned() } else { max.to_string() };
        let most = ui::col().child(ui::row().justify_between().pr_2p5().child(title("Max Users Displayed")).child(div().pt_2().text_size(ui::TEXT_XS).text_color(palette::muted(cx)).child(shown))).child(div().px_2p5().py_1p5().child(slider));
        let card = ui::PopoverContent::new(cx).id("overlay-voice-menu").w(px(WIDTH)).p_1p5().occlude().children(sections).child(most);
        let close = |this: &mut Self, _: &MouseDownEvent, _: &mut gpui_kit::Window, cx: &mut Context<Self>| this.close_widget_menu(cx);
        let away = div().id("overlay-menu-away").absolute().inset_0().occlude().on_mouse_down(MouseButton::Left, cx.listener(close)).on_mouse_down(MouseButton::Right, cx.listener(close));
        Some(away.child(ui::Popover::floating_at("overlay-menu-at", at, Anchor::TopLeft, card)).into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_group_has_one_choice_on_and_picking_moves_it() {
        let mut prefs = OverlayPrefs::default();
        for group in 0..3 {
            for choice in 0..groups(&prefs)[group].1.len() {
                groups(&prefs)[group].1[choice].2(&mut prefs);
                let on: Vec<usize> = groups(&prefs)[group].1.iter().enumerate().filter(|(_, c)| c.1).map(|(i, _)| i).collect();
                assert_eq!(on, [choice]);
            }
        }
    }
}
