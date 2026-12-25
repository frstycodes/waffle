//! A short list of radios inside a dialog, which its confirm reads: which of a headset's devices, which console.
use gpui_kit::{Context, IntoElement, Render, SharedString, StatefulInteractiveElement, Window, prelude::*};

use crate::{palette, ui};

// Spinner bars' height while there's nothing to pick from yet.
const WAITING: f32 = 16.;

pub(crate) struct PickCard {
    options: Vec<SharedString>,
    pub(crate) chosen: usize,
}

impl PickCard {
    // No options yet draws a wait.
    pub(crate) fn new(options: Vec<SharedString>) -> Self {
        Self { options, chosen: 0 }
    }
}

impl Render for PickCard {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("PickCard");
        if self.options.is_empty() {
            return ui::row().justify_center().p_4().child(ui::Spinner::new("pick-wait", palette::muted(cx), WAITING));
        }
        let rows = self.options.iter().enumerate().map(|(i, label)| {
            let row = ui::DropdownMenuItem::new(("pick", i), cx).child(ui::RadioGroupItem::mark(self.chosen == i)).child(ui::line(label.clone()).flex_1());
            row.on_click(cx.listener(move |this, _, _, cx| {
                if std::mem::replace(&mut this.chosen, i) != i {
                    cx.notify();
                }
            }))
        });
        // lint-allow(unvirtualized-list): the choices of one question, a few at most
        ui::col().gap_0p5().children(rows)
    }
}
