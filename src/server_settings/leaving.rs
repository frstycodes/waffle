// Unsaved edits hold a settings window where it is: leaving the page turns its save bar red for a moment
// instead, and the edits stay until they are saved or reset.
use std::time::Duration;

use gpui_kit::{Context, Task};

use super::access::Page;
use crate::{Waffle, channel_settings::ChannelSettings};

pub const CAREFUL: &str = "Careful, you have unsaved changes!";
const HOLD: Duration = Duration::from_millis(2400);

// Red while its timer runs; dropping it with the window ends the timer.
#[derive(Default)]
pub struct Refusal(Option<Task<()>>);

impl Refusal {
    pub fn shown(&self) -> bool {
        self.0.is_some()
    }

    pub fn clear(&mut self) {
        self.0 = None;
    }

    fn show(&mut self, of: fn(&mut Waffle) -> Option<&mut Refusal>, cx: &mut Context<Waffle>) {
        self.0 = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(HOLD).await;
            this.update(cx, |this, cx| {
                if let Some(refusal) = of(this) {
                    refusal.clear();
                    cx.notify(); // lint-allow(global-notify): the settings windows are built by the root render over the columns, so every column's draw reads them
                }
            })
            .ok();
        }));
        cx.notify(); // lint-allow(global-notify): the settings windows are built by the root render over the columns, so every column's draw reads them
    }
}

impl Waffle {
    // A page picked by hand: refused while this one holds edits.
    pub(super) fn switch_server_page(&mut self, page: Page, cx: &mut Context<Self>) {
        let here = self.server_settings.as_ref().map(|v| v.page);
        if here != Some(page) && self.ask_unsaved_rule(move |this, _, cx| this.switch_server_page(page, cx), cx) {
            return;
        }
        if here == Some(page) || !self.server_dirty(cx) {
            return self.open_server_page(page, cx);
        }
        self.refuse_server_leave(cx);
    }

    pub(super) fn refuse_server_leave(&mut self, cx: &mut Context<Self>) {
        if let Some(view) = &mut self.server_settings {
            view.refusal.show(|this| this.server_settings.as_mut().map(|v| &mut v.refusal), cx);
        }
    }

    pub(crate) fn refuse_channel_leave(&mut self, cx: &mut Context<Self>) {
        if let Some(view) = &mut self.channel_settings {
            view.refusal().show(|this| this.channel_settings.as_mut().map(ChannelSettings::refusal), cx);
        }
    }
}
