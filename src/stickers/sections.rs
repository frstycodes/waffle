//! The sticker picker's section heads, which fold, and a server's section while it has none.
use super::*;

// A server's section: its lead and name, with the arrow that folds what's under it.
pub(super) fn head(place: usize, lead: AnyElement, name: SharedString, key: Option<String>, folded: bool, cx: &mut Context<Waffle>) -> impl IntoElement + use<> {
    let glyph = if folded { Glyph::ChevronRight } else { Glyph::ChevronDown };
    let content = ui::row().w_full().gap_1p5().text_size(ui::TEXT_XS).font_weight(FontWeight::MEDIUM).text_color(palette::muted(cx)).child(lead).child(ui::line(name)).child(Icon::new(glyph).size(ui::ICON_XS));
    ui::Button::new(("sticker-section", place)).variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::Sm).w_full().px_1().child(content).on_click(cx.listener(move |this, _, _, cx| {
        let Some(key) = key.clone() else { return };
        this.update_prefs(cx, |p| {
            let folded = &mut p.extras.folded_stickers;
            match folded.iter().position(|k| *k == key) {
                Some(at) => _ = folded.remove(at),
                None => folded.push(key),
            }
        });
        this.redraw_overlays(cx);
    }))
}

pub(super) fn waiting(manages: bool, cx: &mut Context<Waffle>) -> impl IntoElement + use<> {
    let button = manages.then(|| {
        ui::Button::new("sticker-manage").variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::Sm).child("Manage Stickers").on_click(cx.listener(|this, _, window, cx| {
            let Some(guild) = this.guild_id.clone() else { return };
            this.gif_picker = None;
            this.open_server_settings(guild, window, cx);
            this.open_server_page(crate::server_settings::access::Page::Stickers, cx);
        }))
    });
    ui::col().items_center().gap_2().p_4().text_center().text_size(ui::TEXT_SM).text_color(palette::muted(cx)).child("Your server is waiting for you to upload some stickers!").children(button)
}

impl Waffle {
    pub(super) fn manages_stickers(&self) -> bool {
        self.guild().is_some_and(|guild| guild.can(self.my_id(), crate::server_settings::perms::MANAGE_GUILD_EXPRESSIONS))
    }

    /// Up to `max` stickers you can send here whose name or tags match `query`.
    pub(crate) fn stickers_named(&self, query: &str, max: usize) -> Vec<Sticker> {
        self.sticker_sections(query).into_iter().filter(|s| !s.locked).flat_map(|s| s.stickers).take(max).collect()
    }
}
