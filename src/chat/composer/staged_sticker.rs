// A sticker picked while there are words or files in the box: it waits above them and goes out with the message.
use super::*;
use crate::discord::Sticker;

const FACE: f32 = 80.;

impl Waffle {
    /// A sticker chosen in the picker: sent on its own from an empty box, else kept to go with what's there.
    pub(crate) fn pick_sticker(&mut self, sticker: Sticker, cx: &mut Context<Self>) {
        let alone = self.composer.read(cx).value().trim().is_empty() && self.pending_files.is_empty();
        if alone && self.staged_sticker().is_none() && self.scheduled_at().is_none() {
            return self.send_sticker(sticker, cx);
        }
        let Some(channel_id) = self.compose_channel().map(|c| c.id.clone()) else { return };
        self.update_prefs(cx, |p| p.record_sticker(&sticker));
        self.extras.sticker = Some((channel_id, sticker));
        self.gif_picker = None;
        self.redraw_overlays(cx);
        self.redraw_main(cx);
    }

    /// The sticker waiting in this composer.
    pub(crate) fn staged_sticker(&self) -> Option<&Sticker> {
        let here = &self.compose_channel()?.id;
        self.extras.sticker.as_ref().filter(|(of, _)| of == here).map(|(_, sticker)| sticker)
    }

    /// Takes it for a message going to `channel_id`.
    pub(crate) fn take_sticker(&mut self, channel_id: &str) -> Vec<Sticker> {
        self.extras.sticker.take_if(|(of, _)| of == channel_id).map(|(_, sticker)| sticker).into_iter().collect()
    }

    pub(super) fn sticker_tray(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let sticker = self.staged_sticker()?;
        let remove = ui::Button::new("staged-sticker-remove").variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::IconXs).icon(Glyph::X).tooltip_text(format!("Remove attached {} sticker from message", sticker.name)).on_click(cx.listener(|this, _, _, cx| {
            this.extras.sticker = None;
            this.redraw_main(cx);
        }));
        Some(ui::row().items_start().gap_1().p_2p5().border_b_1().border_color(palette::line(cx)).child(crate::stickers::picture(sticker, FACE, true)).child(remove))
    }
}
