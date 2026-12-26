// While a call rings here and Waffle isn't in front: the Dock icon bounces, the taskbar button flashes, and the
// window's title says so in turns.
use std::time::Duration;

use gpui_kit::Context;

use crate::Waffle;

const TITLE: &str = "Incoming Call";
const TURN: Duration = Duration::from_secs(1);

impl Waffle {
    pub(crate) fn ring_for_attention(&mut self, cx: &mut Context<Self>) {
        let ringing = self.ringing_in.clone();
        if ringing.is_none() || self.window_active {
            return;
        }
        #[cfg(target_os = "macos")]
        let bounce = super::platform::Bounce::start();
        #[cfg(not(target_os = "macos"))]
        crate::taskbar_badge::flash();
        cx.spawn(async move |this, cx| {
            #[cfg(target_os = "macos")]
            let _bounce = bounce;
            let mut told = false;
            loop {
                let Ok((rings, title, window)) = this.update(cx, |this, _| (this.ringing_in == ringing && !this.window_active, this.window_title.clone(), this.main_window)) else { return };
                told = rings && !told;
                window.update(cx, |_, window, _| window.set_window_title(if told { TITLE } else { &title })).ok();
                if !rings {
                    return;
                }
                cx.background_executor().timer(TURN).await;
            }
        })
        // lint-allow(detached-task): ends within a second of the ring stopping, the window coming forward or Waffle closing
        .detach();
    }
}
