// The picker's skin tone: a hand beside search wearing your tone, which opens the row of tones to pick from.
// Every emoji that has skin tones follows it.
use emojis::SkinTone;

use super::*;

// What the row offers, in order: Discord's name for each tone and the colour of its swatch.
const TONES: [(SkinTone, &str, u32); 6] = [
    (SkinTone::Default, "Default skin tone", 0xF2B92C),
    (SkinTone::Light, "Light skin tone", 0xF5C9A6),
    (SkinTone::MediumLight, "Medium-light skin tone", 0xE0B48E),
    (SkinTone::Medium, "Medium skin tone", 0xC08A5E),
    (SkinTone::MediumDark, "Medium dark skin tone", 0x8D5B3A),
    (SkinTone::Dark, "Dark skin tone", 0x5A3825),
];

// The emoji the button wears.
const HAND: &str = "\u{1F44B}";
const BUTTON_SIZE: f32 = 40.;

// Whether the picker lists `emoji` itself: a skin tone's variants are the tone applied to it, not entries.
pub(super) fn is_listed(emoji: &emojis::Emoji) -> bool {
    emoji.skin_tone().is_none_or(|tone| tone == SkinTone::Default)
}

// `emoji` in the tone at `index` of `TONES`, itself when it has none.
pub(super) fn toned(emoji: &'static emojis::Emoji, index: u8) -> &'static emojis::Emoji {
    let Some((tone, ..)) = TONES.get(usize::from(index)) else { return emoji };
    emoji.with_skin_tone(*tone).unwrap_or(emoji)
}

impl Waffle {
    // The picker's top: search and the skin tone button, then the tones themselves while it's open.
    pub(super) fn emoji_head(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let open = window.use_keyed_state("emoji-skin-tone-open", cx, |_, _| false);
        let is_open = *open.read(cx);
        let tone = self.prefs.emoji_skin_tone;
        let hand = emojis::get(HAND).map_or(HAND, |hand| toned(hand, tone).as_str());
        let button = ui::icon_slot("emoji-skin-tone", "Select emoji skin tone", cx)
            .sized(BUTTON_SIZE)
            .toggled(is_open, cx)
            .child(div().text_size(ui::TEXT_XL).line_height(ui::LINE_XL).child(hand))
            .on_click(move |_, _, cx| {
                open.update(cx, |open, cx| {
                    *open = !*open;
                    cx.notify(); // lint-allow(global-notify): notifies the open flag's own entity, not Waffle
                });
            });
        let search = ui::row().gap_2().child(div().flex_1().min_w_0().child(ui::InputGroup::search("emoji-search", &self.emoji_search, cx))).child(button);
        let ring = palette::surface(palette::Level::Overlay, cx);
        let tones = is_open.then(|| {
            ui::row().px_2p5().pb_2().gap_1p5().children(TONES.iter().enumerate().map(|(i, &(_, name, color))| {
                ui::swatch(SharedString::from(format!("emoji-tone-{i}")), palette::data_color(color), i == usize::from(tone), ring)
                    .tooltip(move |window, cx| ui::Tooltip::new(name).build(window, cx))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.update_prefs(cx, |p| p.emoji_skin_tone = i as u8);
                        this.redraw_overlays(cx);
                    }))
            }))
        });
        let head = div().p_2p5().child(search);
        [Some(head.into_any_element()), tones.map(IntoElement::into_any_element)].into_iter().flatten().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_picker_lists_each_emoji_once_and_wears_the_chosen_tone() {
        let wave = emojis::get(HAND).unwrap();
        assert!(is_listed(wave));
        assert!(!is_listed(emojis::get("\u{1F44B}\u{1F3FD}").unwrap()));
        assert_eq!(toned(wave, 0).as_str(), HAND);
        assert_eq!(toned(wave, 3).as_str(), "\u{1F44B}\u{1F3FD}");
        assert_eq!(toned(wave, 9).as_str(), HAND, "an unknown tone leaves it be");
        let smile = emojis::get("\u{1F600}").unwrap();
        assert_eq!(toned(smile, 5).as_str(), "\u{1F600}", "an emoji without tones stays");
    }
}
