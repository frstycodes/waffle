// The + beside the text box: what can go in a message besides words. An item you can't use here isn't listed.
use super::*;
use crate::{
    discord::perm,
    menu::{Entry, item},
    ui::OnPress as _,
};

impl Waffle {
    pub(super) fn plus_button(&self, cx: &mut Context<Self>) -> Option<ui::Button> {
        if self.plus_entries(cx).is_empty() {
            return None;
        }
        let open = cx.listener(|this, e: &gpui_kit::ClickEvent, _, cx| this.open_plus_menu(e.position(), cx));
        Some(ui::Button::new("attach").variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::IconSm).icon(Glyph::PlusCircle).tooltip_text("More message options").on_press(open))
    }

    pub(crate) fn open_plus_menu(&mut self, at: gpui_kit::Point<gpui_kit::Pixels>, cx: &mut Context<Self>) {
        let entries = self.plus_entries(cx);
        self.open_menu(at, entries, cx);
        // A double click goes straight to the files.
        if self.can_attach_here() {
            self.set_menu_twice(|this, window, cx| this.upload(window, cx));
        }
    }

    fn plus_entries(&self, cx: &App) -> Vec<Entry> {
        let Some(channel) = self.compose_channel() else { return Vec::new() };
        let dm = channel.kind == crate::discord::ChannelKind::Dm;
        let mut out = Vec::new();
        if self.can_attach(channel) {
            out.push(item("Upload a File", |this, window, cx| this.upload(window, cx)).icon(Glyph::Upload).entry());
            if !self.composer.read(cx).value().trim().is_empty() {
                out.push(item("Upload your message as a file", |this, window, cx| this.draft_to_file(window, cx)).icon(Glyph::File).entry());
            }
        }
        if channel.kind == crate::discord::ChannelKind::Forum {
            return out;
        }
        // A thread that isn't made yet takes words and files; the rest needs its channel.
        if crate::discord::is_unmade(&channel.id) {
            return out;
        }
        if channel.kind == crate::discord::ChannelKind::Text && self.can_create_thread(channel) {
            let channel = channel.clone();
            out.push(item("Create Thread", move |this, window, cx| this.open_create_thread(channel.clone(), window, cx)).icon(Glyph::ThreadNew).entry());
        }
        if dm || self.can_in(&channel.id, perm::SEND_POLLS) {
            out.push(item("Create Poll", |this, window, cx| this.open_poll_creator(window, cx)).icon(Glyph::Poll).entry());
        }
        out.push(item("Use Apps", |this, window, cx| this.start_command(window, cx)).icon(Glyph::Apps).entry());
        out.extend(self.party_entries(channel, cx));
        out.push(self.schedule_entry());
        if self.can_send_voice(channel) && !crate::discord::is_unmade(&channel.id) && self.pending_files.is_empty() && self.staged_sticker().is_none() {
            let record = |this: &mut Waffle, window: &mut Window, cx: &mut Context<Waffle>| {
                this.start_voice_note(window, cx);
            };
            out.push(item("Record Voice Message", record).icon(Glyph::Mic).shortcut(crate::voice_message::RECORD_KEY).entry());
        }
        out
    }
}
