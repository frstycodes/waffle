// Files dragged over a chat: the whole pane says where they'll go and takes the drop anywhere, its composer
// included.
use super::*;

impl Waffle {
    // Invisible until a file is dragged; its hitbox blocks nothing beneath. `thread` is the thread pane's.
    pub(crate) fn drop_zone(&self, channel: &Channel, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        if !self.can_attach(channel) {
            return None;
        }
        let thread = self.thread_in_pane().is_some_and(|t| t.id == channel.id);
        let accent = palette::accent_ink(cx);
        let (title, body) = match self.shift_held {
            true => ("Insta Upload Mode!".to_owned(), "Let go to send them straight away."),
            false => (format!("Upload to {}", crate::channel_mention(channel)), "You can add comments before uploading. Hold shift to upload directly."),
        };
        let card = ui::col()
            .size_full()
            .items_center()
            .justify_center()
            .gap_2()
            .px_4()
            .text_center()
            .squircle(RADIUS_LG)
            .bg(palette::surface(Level::Raised, cx).opacity(0.92))
            .border_2()
            .border_color(accent)
            .child(div().text_color(accent).child(Icon::new(Glyph::Upload).size_10()))
            .child(div().max_w_full().text_size(ui::TEXT_LG).font_weight(FontWeight::SEMIBOLD).text_color(palette::strong(cx)).child(title))
            .child(div().max_w_full().text_size(ui::TEXT_SM).text_color(palette::muted(cx)).child(body));
        let shown = cfg!(debug_assertions) && std::env::var("WAFFLE_DEMO").as_deref() == Ok("attachments-drop");
        Some(
            div()
                .id(if thread { "thread-drop-zone" } else { "drop-zone" })
                .absolute()
                .inset_0()
                .p_3()
                .opacity(if shown { 1. } else { 0. })
                .drag_over::<gpui_kit::ExternalPaths>(|style, _, _, _| style.opacity(1.))
                .on_drop(cx.listener(move |this, paths: &gpui_kit::ExternalPaths, window, cx| {
                    this.use_compose(thread, cx);
                    // Shift sends just these, leaving what's written and attached.
                    match window.modifiers().shift {
                        true => this.send_at_once(paths.paths().to_vec(), window, cx),
                        false => this.add_files(paths.paths().to_vec(), window, cx),
                    }
                }))
                .child(card),
        )
    }
}
