// The emoji picker's section heads: each folds its section away, which your account remembers, and the one you've
// scrolled into stays at the grid's top.
use super::{sections::EmojiSection, *};
use crate::{settings::proto::picks, ui::Icon};

#[derive(Clone)]
pub(super) struct Head {
    lead: SectionLead,
    name: SharedString,
    // What the account calls the section; None while searching, when nothing folds.
    key: Option<String>,
    folded: bool,
}

impl Head {
    pub(super) fn of(section: &EmojiSection, searching: bool) -> Self {
        Self { lead: section.lead.clone(), name: section.name.clone(), key: (!searching).then(|| section.key.clone()), folded: section.folded }
    }

    // `line`: where the head sits in the grid, which a click scrolls to so the fold happens under the pointer.
    pub(super) fn render(&self, id: (&'static str, usize), line: usize, scroll: &gpui_kit::ListState, cx: &mut Context<Waffle>) -> AnyElement {
        let glyph = if self.folded { Glyph::ChevronRight } else { Glyph::ChevronDown };
        let content = ui::row()
            .w_full()
            .gap_1p5()
            .text_size(ui::TEXT_XS)
            .font_weight(FontWeight::MEDIUM)
            .text_color(palette::muted(cx))
            .child(self.lead.small(cx))
            .child(ui::line(self.name.clone()))
            .children(self.key.is_some().then(|| Icon::new(glyph).size(ui::ICON_XS).flex_none()));
        let row = ui::row().w_full().h_8().px_2();
        let Some(key) = self.key.clone() else { return row.px_3().child(content).into_any_element() };
        let scroll = scroll.clone();
        let fold = cx.listener(move |this, _, _, cx| {
            scroll.scroll_to(gpui_kit::ListOffset { item_ix: line, offset_in_item: gpui_kit::Pixels::ZERO });
            this.fold_emoji_section(&key, cx);
        });
        row.child(ui::Button::new(id).variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::Sm).w_full().px_1().child(content).on_click(fold)).into_any_element()
    }
}

impl Waffle {
    fn fold_emoji_section(&mut self, key: &str, cx: &mut Context<Self>) {
        let before = self.account_settings.clone();
        let folded = &mut self.account_settings.emoji_folded;
        match folded.iter().position(|k| k == key) {
            Some(at) => _ = folded.remove(at),
            None => folded.push(key.to_owned()),
        }
        let edit = picks::emoji_folded(folded);
        self.save_settings_proto(before, edit, cx);
        self.redraw_emoji_picker(cx);
    }
}
