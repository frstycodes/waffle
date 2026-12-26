// The emoji picker's body: the category rail, the grid and the foot naming the emoji under the pointer.
use super::super::grid_nav::GridCursor;
use super::{
    folds::Head,
    keys::{COLUMNS, EmojiGrid},
    lines::{EmojiScroll, Line, head_line, lines, section_at},
    *,
};
use crate::expression_favorites::Favorite;

// How faint an emoji you can't use here sits in the grid.
const LOCKED_DIM: f32 = 0.4;

const FAVORITE_HINT: &str = if cfg!(target_os = "macos") { "Hold Opt and click to add to favorites" } else { "Hold Alt and click to add to favorites" };

impl Waffle {
    // Search, the category rail beside the grid, and the hovered emoji named at the foot.
    pub(crate) fn emoji_content(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut sections = self.emoji_sections(cx);
        sections.iter_mut().filter(|s| s.folded).for_each(|s| s.items.clear());
        let query = self.emoji_search.read(cx).value();
        let sizes: Vec<usize> = sections.iter().map(|s| s.items.len()).collect();
        let scroll = window.use_keyed_state("emoji-scroll", cx, |_, _| EmojiScroll::default()).update(cx, |scroll, _| scroll.settle(query.trim(), &sizes));
        let cursor = window.use_keyed_state("emoji-cursor", cx, |_, _| GridCursor::default());
        let at = cursor.update(cx, |cursor, _| cursor.settle(query.trim(), &sizes));
        let grid = EmojiGrid { cells: std::rc::Rc::new(sections.iter().map(|s| s.items.clone()).collect()), cursor: cursor.clone(), scroll: scroll.clone() };
        // The foot names the picked emoji, or the first while none is.
        let preview = grid.picked(cx).or_else(|| sections.iter().find_map(|s| s.items.first())).map(|emoji| (emoji.clone(), self.emoji_source(emoji), !self.emoji_usable_here()(emoji)));
        let in_view = section_at(&sizes, scroll.logical_scroll_top().item_ix);
        let rail = ui::col()
            .px_1p5()
            .pb_1p5()
            .items_center()
            .gap_0p5()
            .children(sections.iter().enumerate().flat_map(|(i, section)| {
                let (scroll, start) = (scroll.clone(), head_line(&sizes, i));
                // A line sets the server's own emoji apart from the Unicode groups after them.
                let after_server = i > 0 && matches!(sections[i - 1].lead, SectionLead::Server { .. }) && !matches!(section.lead, SectionLead::Server { .. });
                let line = after_server.then(|| ui::col().py_1().items_center().flex_none().child(ui::Separator::new().w_full().w_5()).into_any_element());
                let tab = ui::icon_slot(("emoji-cat", i), section.name.clone(), cx)
                    .sized(36.)
                    .toggled(i == in_view, cx)
                    .child(section.lead.render(cx))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        scroll.scroll_to(gpui_kit::ListOffset { item_ix: start, offset_in_item: gpui_kit::Pixels::ZERO });
                        this.redraw_emoji_picker(cx);
                    }));
                line.into_iter().chain([tab.into_any_element()])
            }));
        let rail = ui::ScrollArea::fading("emoji-rail", rail, ui::theme::popover(cx)).h_full().w_12().flex_none();
        let rows = lines(&sizes);
        let heads: Vec<Head> = sections.iter().map(|s| Head::of(s, !query.is_empty())).collect();
        // The section you're in keeps its head over the grid.
        let stuck = heads.get(in_view).map(|head| {
            let row = head.render(("emoji-head-stuck", in_view), head_line(&sizes, in_view), &scroll, cx);
            div().id("emoji-stuck").absolute().top_0().left_0().right_2().bg(ui::theme::popover(cx)).block_mouse_except_scroll().child(row)
        });
        let (starts, head_scroll) = (sizes.clone(), scroll.clone());
        let cells = grid.cells.clone();
        let list = gpui_kit::list(
            scroll.clone(),
            cx.processor(move |this: &mut Self, ix: usize, _, cx| match rows.get(ix) {
                Some(&Line::Head(section)) => heads[section].render(("emoji-head", section), head_line(&starts, section), &head_scroll, cx),
                Some(&Line::Cells(section, from)) => {
                    let line = cells[section].iter().enumerate().skip(from).take(COLUMNS);
                    ui::row().w_full().px_2().children(line.map(|(i, emoji)| this.emoji_cell(emoji, (section, i), at == Some((section, i)), &cursor, cx))).into_any_element()
                }
                None => div().into_any_element(),
            }),
        )
        .size_full();
        let body = match sizes.is_empty() {
            true => ui::Empty::new("emoji-none", crate::illustration::Illustration::SearchEmpty, "No emoji match your search", "Try another word.", cx).into_any_element(),
            false => div().relative().flex_1().min_w_0().h_full().child(ui::ScrollArea::list(list, &scroll).size_full()).children(stuck).into_any_element(),
        };
        let foot = ui::row()
            .min_h(px(EMOJI_FOOT_HEIGHT))
            .flex_none()
            .py_1p5()
            .px_3()
            .gap_2p5()
            .border_t_1()
            .border_color(palette::line(cx))
            .children(preview.map(|(emoji, source, locked)| {
                let face = match emoji.url() {
                    Some(url) => img(url).size_7().into_any_element(),
                    None => div().text_size(ui::TEXT_XL).line_height(ui::LINE_XL).child(emoji.name.clone()).into_any_element(),
                };
                ui::row()
                    .gap_2p5()
                    .child(ui::row().items_stretch().w_8().flex_none().justify_center().child(face))
                    .child(
                        ui::col()
                            .child(ui::line(crate::message_menu::shortcode(&emoji)).font_weight(FontWeight::MEDIUM).text_color(palette::strong(cx)))
                            .child(div().text_size(ui::TEXT_XS).text_color(palette::muted(cx)).child(source))
                            .when(locked, |col| col.child(div().text_size(ui::TEXT_XS).text_color(palette::muted(cx)).child(self.locked_emoji_reason()))),
                    )
            }));
        let mut content = self.emoji_head(window, cx);
        content.extend([
            ui::row().items_stretch().flex_1().min_h_0().child(rail).child(body).into_any_element(),
            foot.into_any_element(),
        ]);
        // One column, so the keys are heard whichever part has the keyboard.
        vec![self.emoji_keys(ui::col().flex_1().min_h_0().w_full().children(content), grid, cx).into_any_element()]
    }

    fn emoji_cell(&self, emoji: &Emoji, place: (usize, usize), picked: bool, cursor: &Entity<GridCursor>, cx: &mut Context<Self>) -> AnyElement {
        let face = match emoji.url() {
            Some(url) => img(url).size_7().into_any_element(),
            None => div().text_size(px(EMOJI_GLYPH)).line_height(px(EMOJI_GLYPH)).child(emoji.name.clone()).into_any_element(),
        };
        let locked = !self.emoji_usable_here()(emoji);
        let (chosen, shown, asked) = (emoji.clone(), emoji.clone(), emoji.clone());
        let cursor = cursor.clone();
        // The arrows in the search field reach a cell.
        // lint-allow(custom-button, unreachable-click): ui::Button is a square taking a Glyph; an emoji cell is a ninth of the grid's width
        ui::row()
            .id(SharedString::from(format!("emoji-{}-{}", place.0, place.1)))
            .w(relative(1. / COLUMNS as f32))
            .aspect_ratio(1.)
            .squircle(RADIUS_SM)
            .justify_center()
            .when(picked, |d| d.bg(palette::selected(cx)))
            .when(!locked, |d| d.cursor_pointer().hover(|s| s.bg(palette::selected(cx))))
            .when(locked, |d| d.opacity(LOCKED_DIM))
            .child(face)
            // Only until you keep one: the row under each head would otherwise say it for good.
            .when(self.favorite_emojis().is_empty() && Favorite::emoji(emoji).is_some(), |d| d.tooltip(ui::Tooltip::text(FAVORITE_HINT)))
            .on_hover(cx.listener(move |this, on: &bool, window, cx| {
                // Rows sliding under a still pointer as the arrows scroll them don't take the pick.
                if *on && !window.last_input_was_keyboard() && cursor.update(cx, |cursor, _| cursor.pick(place)) {
                    this.name_picked_emoji(&shown, window, cx);
                    this.redraw_emoji_picker(cx);
                }
            }))
            .on_mouse_down(MouseButton::Right, cx.listener(move |this, e: &gpui_kit::MouseDownEvent, _, cx| {
                let entries = this.emoji_entries(&asked);
                if !entries.is_empty() {
                    this.open_menu(e.position, entries, cx);
                }
            }))
            .on_click(cx.listener(move |this, e: &gpui_kit::ClickEvent, window, cx| match Favorite::emoji(&chosen).filter(|_| e.modifiers().alt) {
                Some(favorite) => this.toggle_favorite(favorite, cx),
                None => this.choose_emoji(chosen.clone(), e.modifiers().shift, window, cx),
            }))
            .into_any_element()
    }
}
