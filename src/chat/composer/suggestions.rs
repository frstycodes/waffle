// The suggestion list above a text box: the composer's, and the one a message is edited in.
use gpui_kit::component::ActiveTheme;

use super::*;
use crate::composer::suggest::{Autocomplete, SuggestLead, Suggestion};

// The detail's widest (a username, a channel's category) and the list's tallest.
const DETAIL_MAX: f32 = 180.;
const LIST_MAX_H: f32 = 340.;
const FACE: f32 = 28.;
// How faint the Nitro row's emoji sit: you can see them, not pick them.
const UPSELL_DIM: f32 = 0.55;

// What a click on a row does with its place in the list.
pub(crate) type Pick = Rc<dyn Fn(usize, &mut Window, &mut App)>;

// A suggestion's face: an avatar with its status, a role's icon, a channel's glyph, an emoji.
pub(crate) fn suggest_lead(lead: &SuggestLead, cx: &App) -> AnyElement {
    let slot = || ui::row().size_7().flex_none().justify_center().text_color(palette::muted(cx));
    match lead {
        SuggestLead::Person(url, mark) => crate::layout::avatar_with_status(url, FACE, Some(*mark), ui::theme::popover(cx)),
        SuggestLead::Role(Some(icon)) => slot().child(img(icon.clone()).size(ui::ICON_XL)).into_any_element(),
        SuggestLead::Role(None) => slot().child(Icon::new(Glyph::Users).size(ui::ICON_MD)).into_any_element(),
        SuggestLead::Channel(channel) => slot().child(crate::sidebar::channel_glyph(channel).size(ui::ICON_MD)).into_any_element(),
        SuggestLead::Sticker(sticker) => slot().child(crate::stickers::picture(sticker, FACE, false)).into_any_element(),
        SuggestLead::Emoji(emoji) => slot().child(crate::menu::emoji_face(emoji, 22.)).into_any_element(),
        SuggestLead::Upsell(emojis) => ui::row().h_7().flex_none().gap_1().opacity(UPSELL_DIM).children(emojis.iter().map(|e| crate::menu::emoji_face(e, 22.))).child(Icon::new(Glyph::HashtagLock).size(ui::ICON_SM)).into_any_element(),
        SuggestLead::AppCommand(app, _) => ui::app_tile(app.icon.as_deref(), &app.name, &app.id, FACE, cx),
        SuggestLead::Command(glyph) => slot().child(Icon::new(*glyph).size(ui::ICON_XL)).into_any_element(),
    }
}

fn suggestion_row(i: usize, item: &Suggestion, highlighted: bool, pick: &Pick, cx: &App) -> AnyElement {
    let (strong, muted) = (palette::strong(cx), palette::muted(cx));
    let upsell = matches!(item.lead, SuggestLead::Upsell(_));
    let ink = match item.color {
        Some(color) => palette::role_ink(color, cx.theme().is_dark()),
        None if upsell => muted,
        None => strong,
    };
    let why = matches!(item.lead, SuggestLead::Command(_) | SuggestLead::AppCommand(..));
    let detail = item.detail.clone().map(|d| ui::line(d).when(!why, |d| d.max_w(px(DETAIL_MAX))).flex_none().text_size(ui::TEXT_XS).text_color(muted));
    let pick = pick.clone();
    ui::DropdownMenuItem::new(SharedString::from(format!("suggest-{i}")), cx)
        .highlighted(highlighted)
        .min_h_10()
        .squircle(RADIUS_LG)
        .child(suggest_lead(&item.lead, cx))
        .child(ui::line(item.label.clone()).flex_1().font_weight(FontWeight::MEDIUM).text_color(ink))
        .children(detail)
        .when(!upsell, |r| r.cursor_pointer().on_click(move |_, window, cx| pick(i, window, cx)))
        .into_any_element()
}

// The list over the box it belongs to: each group under its heading, a rule between groups.
pub(crate) fn suggestion_list(id: &'static str, auto: &Autocomplete, scroll: &gpui_kit::ScrollHandle, pick: &Pick, cx: &App) -> impl IntoElement + use<> {
    let muted = palette::muted(cx);
    let mut rows: Vec<AnyElement> = Vec::new();
    for (i, item) in auto.items.iter().enumerate() {
        if let Some((_, heading)) = auto.headings.iter().find(|(at, _)| *at == i) {
            let label = ui::line(heading.clone()).flex_none().pt_1p5().px_2p5().pb_1().text_size(ui::TEXT_XS).font_weight(FontWeight::MEDIUM).text_color(muted);
            rows.push(ui::col().when(i > 0, |d| d.pt_1().child(ui::Separator::new())).child(label).into_any_element());
        }
        rows.push(suggestion_row(i, item, i == auto.selected && !auto.optional, pick, cx));
    }
    // msg-pop: it grows from 95% at its bottom centre as it fades in.
    ui::PopoverContent::rising(
        ui::PopoverContent::above(id, cx)
            .p_1p5()
            .max_h(px(LIST_MAX_H))
            // The rows scroll inside the popup's height rather than spilling out over the box.
            // lint-allow(unvirtualized-list): ten people, or fifty channels at most (composer/suggest.rs caps them)
            .child(ui::ScrollArea::faded(ui::col().id(SharedString::from(format!("{id}-list"))).flex_1().gap_0p5().children(rows), scroll, ui::theme::popover(cx)).flex_1()),
        id,
    )
}

impl Waffle {
    pub(super) fn autocomplete_popup(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let auto = self.autocomplete.as_ref()?;
        let this = cx.weak_entity();
        let pick: Pick = Rc::new(move |i, window, cx| {
            this.update(cx, |this, cx| {
                if let Some(auto) = &mut this.autocomplete {
                    auto.selected = i;
                }
                this.accept_completion(window, cx);
            })
            .ok();
        });
        Some(suggestion_list("autocomplete", auto, &self.autocomplete_scroll, &pick, cx))
    }
}
