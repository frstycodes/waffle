// The mic test on Voice & Video: our processed mic, looped back and metered.
use super::*;

const RETUNE_AFTER: Duration = Duration::from_millis(250);

impl Waffle {
    // Discord's Mic Test: our processed mic, looped back to the speaker, metered. Deafened while it
    // runs, so a call's voices don't play over it.
    pub(crate) fn toggle_mic_test(&mut self, cx: &mut Context<Self>) {
        if self.mic_test.is_some() {
            self.stop_mic_test();
            // lint-allow(global-notify): the settings window is built in Waffle's own render_root, not in a column, so only an app redraw shows this change
            return cx.notify();
        }
        match self.start_mic_test(cx) {
            Ok((test, task)) => {
                let held = HeldDeafen::hold(&mut self.deafened);
                self.sync_voice_flags();
                self.mic_test = Some(MicTestRun { _test: test, _task: task, again: None, held });
            }
            Err(error) => self.voice_error = Some(error.into()),
        }
        // lint-allow(global-notify): the settings window is built in Waffle's own render_root, not in a column, so only an app redraw shows this change
        cx.notify();
    }

    fn start_mic_test(&self, cx: &mut Context<Self>) -> Result<(voice::MicTest, Task<()>), String> {
        let (test, mut levels) = voice::mic_test(None, &self.prefs.voice_settings())?;
        let task = cx.spawn(async move |this, cx| {
            while let Some(level) = futures::StreamExt::next(&mut levels).await {
                if this.update(cx, |this, cx| {
                    this.mic_level = level.db;
                    if let Some(view) = &mut this.settings {
                        (view.mic_speaking, view.mic_input) = (level.speaking, level.input_detected);
                    }
                    // lint-allow(global-notify): the settings window is built in Waffle's own render_root, not in a column, so only an app redraw shows this change
                    cx.notify();
                })
                .is_err()
                {
                    return;
                }
            }
            // The test ended by itself (its device failed): give deafen back.
            let _ = this.update(cx, |this, cx| {
                this.stop_mic_test();
                // lint-allow(global-notify): the settings window is built in Waffle's own render_root, not in a column, so only an app redraw shows this change
                cx.notify();
            });
        });
        Ok((test, task))
    }

    // A running test hears the mic as the settings were when it started, so a change starts it again, once
    // whatever is being dragged pauses.
    pub(super) fn retune_mic_test(&mut self, cx: &mut Context<Self>) {
        let Some(run) = &mut self.mic_test else { return };
        run.again = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(RETUNE_AFTER).await;
            let _ = this.update(cx, |this, cx| {
                let Some(held) = this.mic_test.take().map(|run| run.held) else { return };
                match this.start_mic_test(cx) {
                    Ok((test, task)) => this.mic_test = Some(MicTestRun { _test: test, _task: task, again: None, held }),
                    Err(error) => {
                        held.release(&mut this.deafened);
                        this.mic_level = crate::SILENCE_DB;
                        this.sync_voice_flags();
                        this.voice_error = Some(error.into());
                        // lint-allow(global-notify): the settings window is built in Waffle's own render_root, not in a column, so only an app redraw shows this change
                        cx.notify();
                    }
                }
            });
        }));
    }

    // Ends the mic test, if one runs, and restores deafen as the user last chose it.
    pub(crate) fn stop_mic_test(&mut self) {
        let Some(run) = self.mic_test.take() else { return };
        run.held.release(&mut self.deafened);
        self.mic_level = crate::SILENCE_DB;
        self.sync_voice_flags();
    }

    // A mute or deafen toggle during the mic test is what its end gives back.
    pub(super) fn keep_mic_test_choice(&mut self) {
        if let Some(run) = &mut self.mic_test {
            run.held.chosen(self.deafened);
        }
    }
}
