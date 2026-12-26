// The bar over words selected with the mouse: the marks Discord's markdown has, each pressed when the selection
// already wears it.
use std::time::Duration;

use super::*;
use crate::composer::{mark_on, toggle_format, toggle_quote};

const SHOWS_AFTER: Duration = Duration::from_millis(100);
// How far the bar rides above the first selected line.
const LIFT: f32 = 6.;

#[derive(Clone, Copy, PartialEq)]
enum Format {
    Mark(&'static str),
    Quote,
    // Backticks round one line, a fence round several.
    Code,
}

const FORMATS: [(Format, &str, &str, Option<&str>); 7] = [
    (Format::Mark("**"), "format-bold", "Bold", Some("secondary+b")),
    (Format::Mark("*"), "format-italic", "Italic", Some("secondary+i")),
    (Format::Mark("__"), "format-underline", "Underline", Some("secondary+u")),
    (Format::Mark("~~"), "format-strike", "Strikethrough", Some("secondary+shift+s")),
    (Format::Quote, "format-quote", "Quote", None),
    (Format::Code, "format-code", "Code", None),
    (Format::Mark("||"), "format-spoiler", "Spoiler", None),
];

fn code_mark(text: &str, selection: &std::ops::Range<usize>) -> &'static str {
    match text[selection.clone()].contains('\n') {
        true => "```",
        false => "`",
    }
}

fn face(format: Format) -> AnyElement {
    let letter = div().text_size(ui::TEXT_SM).font_weight(FontWeight::SEMIBOLD);
    match format {
        Format::Mark("**") => letter.font_weight(FontWeight::BOLD).child("B").into_any_element(),
        Format::Mark("*") => letter.italic().child("I").into_any_element(),
        Format::Mark("__") => letter.underline().child("U").into_any_element(),
        Format::Mark("~~") => letter.line_through().child("S").into_any_element(),
        Format::Quote => letter.child("❝").into_any_element(),
        Format::Code => letter.child("</>").into_any_element(),
        Format::Mark(_) => Icon::new(Glyph::EyeSlash).size(ui::ICON_MD).into_any_element(),
    }
}

impl Waffle {
    /// The mouse let go in the text box: with words selected, their bar shows a moment later.
    pub(super) fn offer_format_bar(&mut self, cx: &mut Context<Self>) {
        self.extras.format_wake = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SHOWS_AFTER).await;
            this.update(cx, |this, cx| {
                let show = !this.composer.read(cx).selected_range().is_empty() && !this.command_typed(cx);
                if show != this.extras.format_bar {
                    this.extras.format_bar = show;
                    this.redraw_main(cx);
                }
            })
            .ok();
        }));
    }

    fn format_selection(&mut self, format: Format, window: &mut Window, cx: &mut Context<Self>) {
        let input = self.composer.clone();
        match format {
            Format::Mark(mark) => toggle_format(&input, mark, window, cx),
            Format::Quote => toggle_quote(&input, window, cx),
            Format::Code => {
                let state = input.read(cx);
                let mark = code_mark(&state.value(), &state.selected_range());
                toggle_format(&input, mark, window, cx);
            }
        }
        input.update(cx, |state, cx| state.focus(window, cx));
        self.offer_format_bar(cx);
    }

    pub(super) fn format_bar(&self, focused: bool, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.extras.format_bar || !focused || self.autocomplete.is_some() {
            return None;
        }
        let state = self.composer.read(cx);
        let (text, selection) = (state.value(), state.selected_range());
        if selection.is_empty() {
            return None;
        }
        let at = state.range_to_bounds(&(selection.start..selection.start))?;
        let on = |format: Format| match format {
            Format::Mark(mark) => mark_on(&text, selection.clone(), mark),
            Format::Quote => crate::composer::quoted(&text, &selection),
            Format::Code => mark_on(&text, selection.clone(), code_mark(&text, &selection)),
        };
        let buttons = FORMATS.map(|(format, id, label, keys)| {
            let tip = match keys {
                Some(keys) => format!("{label} ({})", crate::feed_keys::platform_combo(keys).split('+').map(|key| crate::settings::key_name(key).to_string()).collect::<Vec<_>>().join(if cfg!(target_os = "macos") { "" } else { "+" })),
                None => label.to_owned(),
            };
            ui::Button::new(id).variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::IconSm).toggled(on(format)).tooltip_text(tip).child(face(format)).on_click(cx.listener(move |this, _, window, cx| this.format_selection(format, window, cx))).into_any_element()
        });
        let mut row = ui::row().p_1().gap_0p5();
        for (i, button) in buttons.into_iter().enumerate() {
            if FORMATS[i].0 == Format::Quote {
                row = row.child(ui::Separator::new().orientation(ui::Orientation::Vertical).h_4());
            }
            row = row.child(button);
        }
        let card = ui::PopoverContent::new(cx).child(row);
        let corner = gpui_kit::point(at.left(), at.top() - px(LIFT));
        Some(ui::Popover::floating_at("format-bar", corner, gpui_kit::Anchor::BottomLeft, card).into_any_element())
    }
}
