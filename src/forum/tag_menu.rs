//! What a forum tag offers on a right-click: its id, in developer mode.
use super::*;

/// With developer mode off a tag has no menu of its own, and the click goes to what it sits on.
pub(super) fn open_tag_menu(tag: &ForumTag, cx: &Context<Waffle>) -> impl Fn(&gpui_kit::MouseDownEvent, &mut Window, &mut gpui_kit::App) + 'static {
    let id = tag.id.clone();
    cx.listener(move |this, e: &gpui_kit::MouseDownEvent, _, cx| {
        let Some(copy) = this.copy_id_entry("Copy Tag ID", &id) else { return };
        cx.stop_propagation();
        this.open_menu(e.position, vec![copy], cx);
    })
}
