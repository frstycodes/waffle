// The box a message's text becomes while you edit it, with its two ways out under it.
use super::*;
use crate::composer::edit_box::EditView;

// Its line, "escape to cancel • enter to save", each word that acts a link.
fn footer(this: &WeakEntity<Waffle>, cx: &App) -> Div {
    let act = |id: &'static str, label: &'static str, run: fn(&mut Waffle, &mut Window, &mut Context<Waffle>)| {
        let this = this.clone();
        ui::Button::new(id).variant(ui::ButtonVariant::Link).size(ui::ButtonSize::Sm).px_0().child(label).on_click(move |_, window, cx| {
            this.update(cx, |this, cx| run(this, window, cx)).ok();
        })
    };
    ui::row()
        .gap_1()
        .text_size(ui::TEXT_XS)
        .text_color(palette::muted(cx))
        .child("escape to")
        .child(act("edit-cancel", "cancel", Waffle::cancel_edit))
        .child("• enter to")
        .child(act("edit-save", "save", Waffle::save_edit_box))
}

pub(super) fn edit_box(edit: &EditView, limit: usize, this: &WeakEntity<Waffle>, cx: &App) -> AnyElement {
    let weak = this.clone();
    let pick: composer::suggestions::Pick = Rc::new(move |i, window, cx| {
        weak.update(cx, |this, cx| this.pick_edit_suggestion(Some(i), window, cx)).ok();
    });
    // Drawn after the feed, whose edge would cut the list off over a message near its top.
    // lint-allow(raw-floating): ui::PopoverContent::above places and occludes it; this only lifts it over the feed
    let list = edit.auto.as_ref().map(|auto| gpui_kit::deferred(composer::suggestions::suggestion_list("edit-autocomplete", auto, &edit.scroll, &pick, cx)));
    let (keys, tab, paste, emoji) = (this.clone(), this.clone(), this.clone(), this.clone());
    let [indented, outdented, pasted, pressed] = std::array::from_fn(|_| edit.input.clone());
    let picking = edit.auto.is_some();
    let field = Textarea::new(&edit.input).appearance(false).with_size(Size::XSmall).text_size(ui::TEXT_MD).line_height(ui::LINE_LEAD).text_color(palette::strong(cx)).token(composer_tokens(cx));
    let typed = crate::completion::wire_text(&edit.input.read(cx).content()).chars().count();
    // lint-allow(custom-surface): ui::Textarea takes no inline tokens; this is the composer's field, in a message
    let card = ui::row()
        .relative()
        .items_end()
        .gap_2()
        .px_3()
        .py_2()
        .squircle(RADIUS_LG)
        .bg(palette::surface(Level::Raised, cx))
        .border_1()
        .border_color(palette::line(cx))
        .child(div().flex_1().min_w_0().child(field))
        .child(ui::CharCount::new("edit-count", typed, limit))
        .child(ui::Button::new("edit-emoji").variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::IconXs).icon(Glyph::Emoji).tooltip_text("Select Emoji").on_click(move |_, window, cx| {
            cx.stop_propagation();
            emoji.update(cx, |this, cx| this.open_emoji_picker(crate::EmojiTarget::Edit, window, cx)).ok();
        }))
        .children(list);
    ui::col()
        .id("edit-box")
        .w_full()
        .py_1()
        .gap_1()
        // The row under it takes the keyboard on a click, and what's typed next would go to the composer.
        .on_mouse_down(gpui_kit::MouseButton::Left, move |_, window, cx| {
            cx.stop_propagation();
            window.prevent_default();
            pressed.update(cx, |state, cx| state.focus(window, cx));
        })
        .capture_key_down(move |event, window, cx| {
            keys.update(cx, |this, cx| this.on_edit_key(event, window, cx)).ok();
        })
        .capture_action(move |_: &gpui_kit::component::input::IndentInline, window, cx| {
            if picking {
                tab.update(cx, |this, cx| this.pick_edit_suggestion(None, window, cx)).ok();
            } else if !crate::composer::lines::indent(&indented, false, window, cx) {
                return;
            }
            cx.stop_propagation();
        })
        .capture_action(move |_: &gpui_kit::component::input::OutdentInline, window, cx| {
            if crate::composer::lines::indent(&outdented, true, window, cx) {
                cx.stop_propagation();
            }
        })
        .capture_action(move |_: &gpui_kit::component::input::Paste, window, cx| {
            if paste.update(cx, |this, cx| this.paste_clean_in(&pasted, window, cx)).unwrap_or(false) {
                cx.stop_propagation();
            }
        })
        .child(card)
        .child(footer(this, cx))
        .children(edit.error.clone().map(|why| div().text_size(ui::TEXT_XS).text_color(palette::danger_ink(cx)).child(why)))
        .into_any_element()
}
