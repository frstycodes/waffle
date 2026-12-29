// Files, words, a link or a picture dragged over a chat: the whole pane says where they'll go and takes the drop
// anywhere, its composer included.
use gpui_kit::{ExternalPaths, ExternalText};

use super::*;

impl Waffle {
    // Invisible until something is dragged; its hitbox blocks nothing beneath.
    pub(crate) fn drop_zone(&self, channel: &Channel, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let (files, words) = (self.can_attach(channel), self.can_write_in(channel));
        if !files && !words {
            return None;
        }
        let thread = self.thread_in_pane().is_some_and(|t| t.id == channel.id);
        let (title, body) = match self.shift_held {
            true => ("Insta Upload Mode!".to_owned(), "Let go to send them straight away."),
            false => (format!("Upload to {}", crate::channel_mention(channel)), "You can add comments before uploading. Hold shift to upload directly."),
        };
        let held = |scene: &str| cfg!(debug_assertions) && std::env::var("WAFFLE_DEMO").as_deref() == Ok(scene);
        let zone = |id: &'static str, scene: &str| div().id(id).absolute().inset_0().p_3().opacity(if held(scene) { 1. } else { 0. });
        let files = files.then(|| {
            zone(if thread { "thread-drop-zone" } else { "drop-zone" }, "attachments-drop")
                .drag_over::<ExternalPaths>(|style, _, _, _| style.opacity(1.))
                .on_drop(cx.listener(move |this, paths: &ExternalPaths, window, cx| {
                    this.use_compose(thread, cx);
                    // Shift sends just these, leaving what's written and attached.
                    match window.modifiers().shift {
                        true => this.send_at_once(paths.paths().to_vec(), window, cx),
                        false => this.add_files(paths.paths().to_vec(), window, cx),
                    }
                }))
                .child(card(Glyph::Upload, title, body, cx))
        });
        let words = words.then(|| {
            zone(if thread { "thread-drop-words" } else { "drop-words" }, "attachments-drop-text")
                .drag_over::<ExternalText>(|style, _, _, _| style.opacity(1.))
                .on_drop(cx.listener(move |this, drag: &ExternalText, window, cx| {
                    this.use_compose(thread, cx);
                    this.take_dragged(drag, window, cx);
                }))
                .child(card(Glyph::Pen, "Drop it in your message".to_owned(), "Text and links go in the message box. Pictures get attached.", cx))
        });
        Some(div().absolute().inset_0().children(files).children(words))
    }
}

// lint-allow(custom-component): ui::drop_zone is a dashed field in a form; this covers a whole chat
fn card(glyph: Glyph, title: String, body: &'static str, cx: &App) -> Div {
    let accent = palette::accent_ink(cx);
    ui::col()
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
        .child(div().text_color(accent).child(Icon::new(glyph).size_10()))
        .child(div().max_w_full().text_size(ui::TEXT_LG).font_weight(FontWeight::SEMIBOLD).text_color(palette::strong(cx)).child(title))
        .child(div().max_w_full().text_size(ui::TEXT_SM).text_color(palette::muted(cx)).child(body))
}
