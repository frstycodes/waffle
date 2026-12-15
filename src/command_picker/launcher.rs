// The composer's Apps button: opens the `/` picker, or closes it again.
use super::*;

impl Waffle {
    pub(crate) fn toggle_command_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.command_picker.is_open() {
            return self.start_command(window, cx);
        }
        self.command_picker.reset();
        self.composer.update(cx, |state, cx| {
            state.set_value("", window, cx);
            state.focus(window, cx);
        });
        self.has_draft = !self.pending_files.is_empty();
        self.redraw(Column::Main, cx);
    }
}
