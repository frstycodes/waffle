// Toasts: one line rising over the bottom of the window, and the kind that carries one way back (Rejoin).
use std::{
    rc::Rc,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

use gpui_kit::{AnyElement, Context, IntoElement, ParentElement, SharedString, Styled, div, prelude::*, px};

use crate::{Waffle, icons::Glyph, palette, ui};

impl Waffle {
    pub(crate) fn show_toast(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.show(Toast::plain(text), cx);
    }

    // Something the user asked for didn't happen: the warning glyph in the danger ink leads it.
    pub(crate) fn show_failure(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.show(Toast { tone: ToastTone::Failed, ..Toast::plain(text) }, cx);
    }

    /// Something the user started is still under way; it stays until the next toast, which says how it went.
    pub(crate) fn show_working(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.toast = Some(Toast { tone: ToastTone::Working, ..Toast::plain(text) });
        self.toast_action = None;
        cx.notify(); // lint-allow(global-notify): the toast is drawn by the root, over every column
    }

    pub(crate) fn show_done(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.show(Toast { tone: ToastTone::Done, ..Toast::plain(text) }, cx);
    }

    fn show(&mut self, toast: Toast, cx: &mut Context<Self>) {
        self.toast = Some(toast.clone());
        self.toast_action = None;
        // Settings › Accessibility's minimum lengthens a toast, never shortens it.
        let shown = std::time::Duration::from_secs(u64::from(self.prefs.min_toast_secs.max(4)));
        self.clear_toast_after(toast, shown, cx);
    }

    // A toast with a way back, held longer than a plain one (6s) so there's time to take it.
    pub(crate) fn show_toast_action(&mut self, text: impl Into<SharedString>, action: ToastAction, cx: &mut Context<Self>) {
        let toast = Toast::plain(text);
        self.toast = Some(toast.clone());
        self.toast_action = Some(action);
        self.clear_toast_after(toast, TOAST_ACTION_HOLD, cx);
    }

    fn clear_toast_after(&mut self, toast: Toast, shown: Duration, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(shown).await;
            this.update(cx, |this, cx| {
                if this.toast.as_ref() == Some(&toast) {
                    this.toast = None;
                    this.toast_action = None;
                    cx.notify(); // lint-allow(global-notify): the toast is drawn by the root, over every column
                }
            })
            .ok();
        })
        // lint-allow(detached-task): ends after the one timer, and holds only a WeakEntity.
        .detach();
        cx.notify(); // lint-allow(global-notify): the toast is drawn by the root, over every column
    }

    pub(crate) fn render_toast(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let Toast { text, tone, .. } = self.toast.clone()?;
        let id = SharedString::from(format!("toast-{text}"));
        let toast = match &self.toast_action {
            Some(action) => {
                let run = action.run.clone();
                let button = ui::Button::new("toast-action").variant(ui::ButtonVariant::Secondary).child(action.label.clone()).on_click(cx.listener(move |this, _, _, cx| {
                    this.toast = None;
                    this.toast_action = None;
                    run(this, cx);
                    cx.notify(); // lint-allow(global-notify): the toast is drawn by the root, over every column
                }));
                ui::Sonner::toast_with(id, action.glyph, palette::muted(cx), text, action.detail.clone(), Some(button.into_any_element()), cx)
            }
            None => {
                let led = |glyph, ink| ui::Sonner::toast(id.clone(), glyph, ink, text.clone(), None, cx);
                match tone {
                    ToastTone::Plain => led(Glyph::Info, palette::muted(cx)),
                    ToastTone::Failed => led(Glyph::WarningCircle, palette::danger_ink(cx)),
                    ToastTone::Done => led(Glyph::CheckCircle, palette::positive_ink(cx)),
                    ToastTone::Working => ui::Sonner::loading(id.clone(), text.clone(), cx),
                }
            }
        };
        // The band is as wide as the window and takes no pointer; the toast itself does, so nothing under it lights up.
        // lint-allow(raw-px): the composer's measured height, so the toast never covers what is being typed
        let clear_of_composer = px(self.composer_height.get() + TOAST_GAP);
        Some(ui::row().items_stretch().absolute().left_0().right_0().bottom(clear_of_composer).justify_center().child(div().id("toast").occlude().child(toast)).into_any_element())
    }
}

// What a toast says and whether it reports a failure.
#[derive(Clone, PartialEq)]
pub(crate) struct Toast {
    text: SharedString,
    tone: ToastTone,
    // Tells one toast from the next with the same words, so each stays its full time.
    serial: u64,
}

impl Toast {
    pub(crate) fn plain(text: impl Into<SharedString>) -> Self {
        static SHOWN: AtomicU64 = AtomicU64::new(0);
        Self { text: text.into(), tone: ToastTone::Plain, serial: SHOWN.fetch_add(1, Ordering::Relaxed) }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum ToastTone {
    Plain,
    Failed,
    Done,
    Working,
}

// Space between the composer's top edge and a toast.
const TOAST_GAP: f32 = 8.;
const TOAST_ACTION_HOLD: Duration = Duration::from_secs(6);

// The one action a toast can carry, with the glyph that leads it and a line of detail.
pub(crate) struct ToastAction {
    pub glyph: crate::icons::Glyph,
    pub detail: Option<SharedString>,
    pub label: SharedString,
    pub run: ToastRun,
}

pub(crate) type ToastRun = Rc<dyn Fn(&mut Waffle, &mut Context<Waffle>)>;
