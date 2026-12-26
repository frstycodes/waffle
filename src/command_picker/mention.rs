// A command named in a message (`</name:id>`): a click puts it in the composer with its options.
use super::*;

impl Waffle {
    // Written as its name until the server's commands are in, then filled as if picked from the list.
    pub(crate) fn compose_command(&mut self, id: &str, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let (id, name) = (id.to_owned(), name.to_owned());
        self.clear_for_command(move |this, window, cx| {
            if let Some(at) = this.mentioned_command(&id, &name) {
                return this.pick_command(at, window, cx);
            }
            this.begin_command(window, cx);
            this.composer.update(cx, |state, cx| state.set_value(format!("/{name}"), window, cx));
            this.on_composer_change(window, cx);
            this.command_picker.wanted = matches!(this.command_index(), Some(IndexState::Loading)).then(|| (id.clone(), name.clone()));
        }, window, cx);
    }

    // The commands came: the one waited for, unless something else has been typed since.
    pub(super) fn finish_mention(&mut self, cx: &mut Context<Self>) {
        let Some((id, name)) = self.command_picker.wanted.take() else { return };
        let Some(at) = self.mentioned_command(&id, &name).filter(|_| self.composer.read(cx).value() == format!("/{name}")) else { return };
        let (this, main) = (cx.weak_entity(), self.main_window);
        // The main window's root is this view, so it can only be borrowed once this update ends.
        cx.defer(move |cx| {
            main.update(cx, |_, window, cx| this.update(cx, |this, cx| this.pick_command(at, window, cx))).ok();
        });
    }

    fn mentioned_command(&self, id: &str, name: &str) -> Option<usize> {
        self.ready_index()?.commands.iter().position(|c| c.id == id && c.display_name() == name)
    }
}
