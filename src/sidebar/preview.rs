// A rail tile's hover card, as Discord's: its name, then who's talking in voice and who's live.
use gpui_kit::{Context, FontWeight, Hsla, IntoElement, ParentElement, Render, SharedString, Styled, Window, div, prelude::FluentBuilder as _, px};

use crate::ui::prelude::*;

// Six faces at most per row, the last a "+n" when they don't all fit; the card stays a glance, not a roster.
const PREVIEW_FACES: usize = 6;
const PREVIEW_WIDTH: f32 = 280.;

#[derive(Clone, Default)]
pub(super) struct ServerPreview {
    pub(super) name: SharedString,
    pub(super) badge: Option<Glyph>,
    // Speakers on a live stage, and how many listen.
    pub(super) stage: Vec<ui::Entry>,
    pub(super) listening: usize,
    pub(super) voice: Vec<ui::Entry>,
    pub(super) live: Vec<ui::Entry>,
    pub(super) playing: Vec<ui::Entry>,
    pub(super) notes: Vec<SharedString>,
    // "Muted", or until when.
    pub(super) muted: Option<SharedString>,
}

impl Render for ServerPreview {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("ServerPreview");
        let surface = palette::surface(palette::Level::Overlay, cx);
        let muted = palette::muted(cx);
        let (positive, streaming) = (palette::positive_ink(cx), palette::streaming_ink(cx));
        let (wash, strong) = (palette::selected(cx), palette::strong(cx));
        let row = |key: &'static str, title: &'static str, glyph: Glyph, ink: Hsla, people: &[ui::Entry]| {
            ui::row().gap_2().child(Icon::new(glyph).size(ui::ICON_MD).text_color(ink)).child(ui::AvatarGroup::listed(key, title, people.to_vec(), PREVIEW_FACES, ui::AVATAR_MD, surface, wash, strong))
        };
        // Anchored flush to the tile; the 12px gap to the art is this card's own padding.
        div().pl_3().child(
            ui::PopoverContent::new(cx)
                .max_w(px(PREVIEW_WIDTH))
                .p_3()
                .gap_2()
                .child(
                    ui::row()
                        .gap_1p5()
                        .children(self.badge.map(|glyph| Icon::new(glyph).size(ui::ICON_SM).text_color(positive)))
                        .child(ui::line(self.name.clone()).text_size(ui::TEXT_SM).font_weight(FontWeight::SEMIBOLD).text_color(strong)),
                )
                .children(self.notes.iter().map(|note| div().text_size(ui::TEXT_XS).text_color(muted).child(note.clone())))
                .when(!self.stage.is_empty() || self.listening > 0, |c| {
                    let audience = ui::row().flex_none().gap_1().text_size(ui::TEXT_XS).text_color(muted).child(Icon::new(Glyph::Headphones).size(ui::ICON_SM)).child(self.listening.to_string());
                    c.child(row("server-preview-stage", "On stage", Glyph::Stage, positive, &self.stage).child(audience))
                })
                .when(!self.voice.is_empty(), |c| c.child(row("server-preview-voice", "In voice", Glyph::VolumeHigh, positive, &self.voice)))
                .when(!self.live.is_empty(), |c| c.child(row("server-preview-live", "Live", Glyph::ShareScreen, streaming, &self.live)))
                .when(!self.playing.is_empty(), |c| c.child(row("server-preview-playing", "In an activity", Glyph::Game, positive, &self.playing)))
                .children(self.muted.clone().map(|line| div().text_size(ui::TEXT_XS).text_color(muted).child(line))),
        )
    }
}
