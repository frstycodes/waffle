// A select for the pages that keep their own choices (AutoMod's rule editor, Enable Community): the open one is
// named in `Lists::picker`, and choosing calls `on_pick` with the option's id.
use gpui_kit::{AnyElement, App, Context, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window, div};

use crate::{Waffle, ui};

impl Waffle {
    pub(super) fn ss_picker(
        &self,
        key: &'static str,
        options: &[(String, String)],
        chosen: &str,
        placeholder: &str,
        on_pick: impl Fn(&mut Waffle, String, &mut Context<Waffle>) + Clone + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let open = self.server_settings.as_ref().and_then(|v| v.lists.picker) == Some(key);
        let value = options.iter().find(|(id, _)| id == chosen).map_or_else(|| placeholder.to_owned(), |(_, name)| name.clone());
        let trigger = ui::Select::new(SharedString::from(format!("ss-picker-{key}")), None, value, open, cx).on_click(cx.listener(move |this, _, _, cx| {
            let was_open = this.server_settings.as_ref().and_then(|v| v.lists.picker) == Some(key);
            this.set_picker(if was_open { None } else { Some(key) }, cx);
        }));
        let list = open.then(|| {
            let (pick, close) = (cx.entity(), cx.entity());
            let dismiss = move |_: &mut Window, cx: &mut App| close.update(cx, |this, cx| this.set_picker(None, cx));
            let choose = move |id: String, _: &mut Window, cx: &mut App| {
                pick.update(cx, |this, cx| {
                    this.set_picker(None, cx);
                    on_pick(this, id, cx);
                })
            };
            ui::Select::options(SharedString::from(format!("ss-picker-options-{key}")), options, chosen, 40., choose, dismiss, cx)
        });
        div().relative().w_full().child(trigger).children(list).into_any_element()
    }

    fn set_picker(&mut self, key: Option<&'static str>, cx: &mut Context<Self>) {
        if let Some(l) = self.lists() {
            l.picker = key;
        }
        cx.notify(); // lint-allow(global-notify): the server settings window is built by the root render over the columns, so every column's draw reads it
    }
}
