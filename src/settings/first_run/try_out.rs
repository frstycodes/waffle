// "Try it out": the setup's steps for someone who did the setup before it had them. It holds every step whose setting
// was never chosen (`Step::unset`), however many have piled up, the setup's own controls on the left and a picture that
// follows them on the right. A step counts as answered once it was on screen, so each comes up once.
use gpui_kit::{AnyElement, Context, FontWeight, Window, div, prelude::*, px};

use super::Step;
use crate::{Waffle, login::frame, overlays::backdrop, palette, ui};

const WIDTH: f32 = 880.;
const HEIGHT: f32 = 468.;
const CONTROLS_WIDTH: f32 = 364.;
// Between the dialog and the window's edges, at the least.
const ROOM: f32 = 24.;

pub(crate) struct TryOut {
    // Taken as it opens: a step stays while its setting changes.
    steps: Vec<Step>,
    at: usize,
    // How many of them were on screen.
    seen: usize,
    // The menu in the glass picture.
    pub(super) menu: bool,
}

impl TryOut {
    fn new(steps: Vec<Step>) -> Option<Self> {
        (!steps.is_empty()).then_some(Self { steps, at: 0, seen: 0, menu: true })
    }
}

impl Waffle {
    pub(crate) fn open_try_out(&mut self, cx: &mut Context<Self>) {
        // A demo scene shows itself; `try-out` is the one for this.
        if cfg!(debug_assertions) && std::env::var_os("WAFFLE_DEMO").is_some() {
            return;
        }
        let unset = Step::all(&self.prefs).into_iter().filter(|step| step.unset(&self.prefs)).collect();
        self.greeting.try_out = TryOut::new(unset);
        self.redraw_overlays(cx);
    }

    // `WAFFLE_TRY_OUT=3` piles up that many steps.
    #[cfg(debug_assertions)]
    pub(crate) fn demo_try_out(&mut self, cx: &mut Context<Self>) {
        let count = std::env::var("WAFFLE_TRY_OUT").ok().and_then(|count| count.parse().ok()).unwrap_or(1);
        self.greeting.try_out = TryOut::new([Step::Glass, Step::Comfort, Step::Look].into_iter().take(count).collect());
        self.redraw_overlays(cx);
    }

    pub(crate) fn close_try_out(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(open) = self.greeting.try_out.take() else { return false };
        self.update_prefs(cx, |prefs| open.steps[..open.seen].iter().for_each(|step| step.settle(prefs)));
        self.redraw_overlays(cx);
        true
    }

    fn try_out_go(&mut self, at: usize, cx: &mut Context<Self>) {
        if let Some(open) = &mut self.greeting.try_out {
            open.at = at;
        }
        self.redraw_overlays(cx);
    }

    pub(crate) fn try_out_overlay(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.greeting.notes.is_some() {
            return None;
        }
        let open = self.greeting.try_out.as_mut()?;
        open.seen = open.seen.max(open.at + 1);
        let (step, at, count) = (*open.steps.get(open.at)?, open.at, open.steps.len());
        let (title, detail) = step.words();
        let size = window.viewport_size();
        let width = WIDTH.min(f32::from(size.width) - 2. * ROOM);
        let height = HEIGHT.min(f32::from(size.height) - 2. * ROOM);

        let answers = self.step_answers(step, window, cx);
        let heading = ui::col()
            .gap_1p5()
            .child(div().text_size(ui::TEXT_XL).line_height(gpui_kit::relative(ui::LEADING_TIGHT)).font_weight(FontWeight::BOLD).text_color(palette::strong(cx)).child(title))
            .child(div().text_size(ui::TEXT_LEAD).line_height(ui::LINE_LEAD).text_color(palette::muted(cx)).child(detail));
        let body = ui::ScrollArea::fading(("try-out-step", at), ui::col().size_full().gap_6().px_6().pt_8().pb_2().child(heading).child(answers)).flex_1().min_h_0().w_full();
        let pager = (count > 1).then(|| div().text_size(ui::TEXT_DETAIL).text_color(palette::muted(cx)).child(format!("{} of {count}", at + 1)));
        let back = (at > 0).then(|| ui::Button::new("try-out-back").variant(ui::ButtonVariant::Secondary).child("Back").on_click(cx.listener(move |this, _, _, cx| this.try_out_go(at - 1, cx))));
        let last = at + 1 == count;
        let next = ui::Button::new("try-out-next").child(if last { "Start using Waffle" } else { "Continue" }).on_click(cx.listener(move |this, _, _, cx| {
            if last {
                this.close_try_out(cx);
            } else {
                this.try_out_go(at + 1, cx);
            }
        }));
        let foot = ui::row().flex_none().px_6().pt_2().pb_6().child(ui::row().flex_1().children(pager)).child(ui::DialogFooter::new().children(back).child(next));
        let controls = ui::col().w(px(CONTROLS_WIDTH)).flex_none().h_full().child(body).child(foot);
        let picture = match step {
            Step::Glass => self.glass_scene(cx),
            Step::Look | Step::Icon | Step::Comfort | Step::Alerts | Step::Sound => frame::dog("try-out-dog", crate::mascot::Mood::Idle, cx),
        };
        let close = ui::Button::close("try-out-close").scope(ui::ButtonScope::Media).glass().on_click(cx.listener(|this, _, _, cx| _ = this.close_try_out(cx)));
        let picture = div().relative().flex_1().min_w_0().h_full().p_2().child(picture).child(div().absolute().top_4().right_4().child(close));
        let card = ui::col().child(ui::row().items_stretch().h(px(height)).child(controls).child(picture));
        let card = div().id("try-out").occlude().child(ui::Dialog::new("try-out-dialog", width, card, window, cx));
        Some(ui::Dialog::modal(backdrop("try-out-backdrop", cx), card, cx))
    }
}
