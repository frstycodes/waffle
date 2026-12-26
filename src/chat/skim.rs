// The catch-up's drawing (catch_up.rs; design/explore-catch-up.html, direction E): the banner docked over the
// composer of a skimmed feed, the reason above each kept message, and the folded chatter's line.
use super::*;
use crate::ui::Icon;
use crate::catch_up::{Reason, Skim};

/// The distinct people in a run of chatter, most messages first.
pub(crate) fn chatter_people(fold: &[Message]) -> Vec<&User> {
    let mut people: Vec<(&User, usize)> = Vec::new();
    for m in fold {
        match people.iter_mut().find(|(u, _)| u.id == m.author.id) {
            Some((_, n)) => *n += 1,
            None => people.push((&m.author, 1)),
        }
    }
    people.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    people.into_iter().map(|(u, _)| u).collect()
}

/// "37 messages from Benji, Ana and 6 others".
pub(crate) fn chatter_label(count: usize, people: &[&User], ctx: &RowContext) -> String {
    let names: Vec<String> = people.iter().take(2).map(|u| ctx.name_of(u)).collect();
    format!("{count} messages from {}", who(&names, people.len()))
}

// Two names and how many more: "Benji", "Benji and Ana", "Benji, Ana and 6 others".
fn who(names: &[String], total: usize) -> String {
    match (names, total) {
        ([one], 1) => one.clone(),
        ([a, b], 2) => format!("{a} and {b}"),
        ([a, b], 3) => format!("{a}, {b} and 1 other"),
        ([a, b], n) => format!("{a}, {b} and {} others", n - 2),
        _ => String::new(),
    }
}

// Above a kept message, in the content column: why it stayed open.
pub(crate) fn reason_line(reason: Reason, message: &Message, ctx: &RowContext, cx: &App) -> AnyElement {
    let me = ctx.me.as_ref().map_or("", |u| u.id.as_str());
    let line = ui::row()
        .pl(px(CONTENT_INSET))
        .gap_1()
        .text_size(ui::TEXT_XS)
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(palette::accent_ink(cx))
        .child(Icon::new(reason.glyph()).size(ui::ICON_XS))
        .child(reason.label(message, me));
    line.into_any_element()
}

// The most faces after a chip's label.
const CHIP_FACES: usize = 3;
// The waving hand waves twice, swinging this far either way, as the banner arrives.
const WAVE: Duration = Duration::from_millis(1200);
const WAVE_SWING: f32 = 14.;
// The count tile: a square a little taller than the title and its line.
const COUNT_TILE: f32 = 56.;

impl Waffle {
    // Docked over the composer, where nobody misses it while the channel stays skimmed
    // (design/explore-catch-up-banner.html, D3): the count as the hero over the unread line's squiggle, a waving
    // welcome, Show all and Mark as read, then a chip per reason with the faces behind it. Nothing kept: no chips.
    pub(super) fn catch_up_bar(&self, skim: &Skim, channel_id: &str, cast: bool, cx: &mut Context<Self>) -> Option<AnyElement> {
        let read = self.unread_marker?;
        let feed = self.feeds.get(channel_id)?;
        let first = feed.messages.iter().find(|m| crate::order(&m.id) > read)?;
        let estimated = feed.has_more && feed.messages.first().is_some_and(|m| crate::order(&m.id) > read);
        let names: Vec<String> = skim.people.iter().take(2).filter_map(|(id, _)| feed.messages.iter().find(|m| &m.author.id == id)).map(|m| self.member_name(&m.author, cx)).collect();
        let (title, detail) = match skim.quiet() {
            true => ("Welcome back! Nothing stood out", format!("{} · mostly {}", since_when(&first.timestamp), who(&names, skim.people.len()))),
            false => ("Welcome back! Here's what you missed", format!("{} · from {} people", since_when(&first.timestamp), skim.people.len())),
        };
        let channel = channel_id.to_owned();
        let show_all = ui::Button::new("catch-up-all")
            .variant(ui::ButtonVariant::Ghost)
            .size(ui::ButtonSize::Sm)
            .child(if self.catch_up.all { "Skim" } else { "Show all" })
            .on_click(cx.listener(|this, _, _, cx| this.toggle_show_all(cx)));
        let read_button = ui::Button::new("catch-up-read")
            .variant(ui::ButtonVariant::Secondary)
            .size(ui::ButtonSize::Sm)
            .child("Mark as read")
            .on_click(cx.listener(move |this, _, _, cx| this.mark_channel_read(&channel, cx)));
        let hand = Icon::new(Glyph::Wave).size(ui::ICON_XL).text_color(palette::accent_ink(cx)).flex_none();
        let hand = match cx.reduce_motion() {
            true => hand.into_any_element(),
            false => hand.with_animation(SharedString::from(format!("catch-up-wave-{channel_id}")), Animation::new(WAVE), |hand, t| hand.rotate(gpui_kit::Radians(wave(t).to_radians()))).into_any_element(),
        };
        let heading = ui::col()
            .flex_1()
            .min_w_0()
            .child(ui::row().gap_1p5().child(hand).child(ui::line(title).text_size(ui::TEXT_MD).font_weight(FontWeight::BOLD).text_color(palette::strong(cx))))
            .child(ui::line(detail).text_size(ui::TEXT_DETAIL).text_color(palette::muted(cx)));
        let top = ui::row().gap_3().child(count_tile(skim.unread, estimated, cx)).child(heading).child(show_all.flex_none()).child(read_button.flex_none());
        let chips: Vec<AnyElement> = Reason::ALL.into_iter().filter_map(|reason| self.catch_up_chip(skim, reason, &feed.messages, cx)).collect();
        Some(
            ui::Alert::strip(ui::StripFill::Raised, cx)
                .id("catch-up-bar")
                // lint-allow(raw-margin): insets the bar from the composer column it is returned into, as the guide bar does
                .mx_4()
                .flex_col()
                .items_stretch()
                .p_3()
                .gap_2p5()
                .squircle(RADIUS_LG)
                .relative()
                .child(top)
                .when(!chips.is_empty(), |bar| bar.child(ui::row().gap_2().overflow_hidden().children(chips)))
                // Topmost over the composer, so the winter cast stands on the banner rather than behind it.
                .children(cast.then(crate::winter::anchor))
                .into_any_element(),
        )
    }

    // The reason's icon and count, then the faces behind it; "1 of 2" while it's being stepped through.
    fn catch_up_chip(&self, skim: &Skim, reason: Reason, messages: &[Message], cx: &mut Context<Self>) -> Option<AnyElement> {
        let steps = skim.steps(reason);
        if steps.is_empty() {
            return None;
        }
        let at = self.catch_up.step.filter(|(r, _)| *r == reason).map(|(_, at)| at);
        let label = match at {
            Some(at) => format!("{} of {}", at + 1, steps.len()),
            None => format!("{} {}", steps.len(), reason.chip()),
        };
        let mut faces: Vec<String> = Vec::new();
        for m in steps.iter().filter_map(|&ix| messages.get(ix)) {
            if faces.len() < CHIP_FACES && !faces.contains(&m.author.avatar) {
                faces.push(m.author.avatar.clone());
            }
        }
        let hop = self.catch_up.hover.filter(|(r, _)| *r == reason && !cx.reduce_motion()).map(|(_, n)| gpui_kit::ElementId::from(SharedString::from(format!("catch-up-hop-{n}"))));
        let faces = faces.into_iter().map(|url| ui::Avatar::new(url, ui::AVATAR_SM).into_any_element());
        // The soft fill, not an outline: the chips are a row of quiet buttons under the welcome.
        let chip = ui::Button::new(SharedString::from(format!("catch-up-{}", reason.chip())))
            .variant(ui::ButtonVariant::Secondary)
            .icon(reason.glyph())
            .toggled(at.is_some())
            .flex_none()
            .child(label)
            .child(ui::AvatarGroup::tumbled(faces, ui::AVATAR_SM, ui::theme::secondary(cx), hop))
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                let now = hovered.then_some(reason);
                if this.catch_up.hover.map(|(r, _)| r) == now {
                    return;
                }
                this.catch_up.hops = this.catch_up.hops.wrapping_add(1);
                this.catch_up.hover = now.map(|r| (r, this.catch_up.hops));
                this.redraw(crate::part::Column::Main, cx);
            }))
            .on_click(cx.listener(move |this, _, _, cx| this.step_catch_up(reason, cx)));
        Some(chip.into_any_element())
    }
}

// The unread count as the bar's hero: big, the unread line's red squiggle under it, then "new".
fn count_tile(count: usize, estimated: bool, cx: &App) -> Div {
    let number = match (count, estimated) {
        (n, _) if n > 999 => "999+".to_owned(),
        (n, true) => format!("{n}+"),
        (n, false) => n.to_string(),
    };
    ui::col()
        .flex_none()
        .w(px(COUNT_TILE))
        .h(px(COUNT_TILE))
        .items_center()
        .justify_center()
        .gap_1()
        .squircle(RADIUS_MD)
        .bg(palette::selected(cx))
        .child(div().text_size(ui::TEXT_LG).font_weight(FontWeight::EXTRA_BOLD).line_height(gpui_kit::relative(1.)).text_color(palette::strong(cx)).child(number))
        .child(div().h_1p5().w_8().flex().items_center().child(ui::Separator::new().wavy(ui::WaveFrom::Start).color(palette::alert()).w_full()))
        .child(div().text_size(ui::TEXT_XXS).font_weight(FontWeight::BOLD).line_height(gpui_kit::relative(1.)).text_color(palette::muted(cx)).child("new"))
}

// Two waves, each smaller than the last, settling flat.
fn wave(t: f32) -> f32 {
    WAVE_SWING * (t * 4. * std::f32::consts::PI).sin() * (1. - t)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(n: &[&str]) -> Vec<String> {
        n.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn who_names_two_and_counts_the_rest() {
        assert_eq!(who(&names(&["Benji"]), 1), "Benji");
        assert_eq!(who(&names(&["Benji", "Ana"]), 2), "Benji and Ana");
        assert_eq!(who(&names(&["Benji", "Ana"]), 3), "Benji, Ana and 1 other");
        assert_eq!(who(&names(&["Benji", "Ana"]), 8), "Benji, Ana and 6 others");
    }
}
