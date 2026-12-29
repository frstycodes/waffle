// The switcher's surface: the field, its lines and the hints under them.
use std::ops::Range;

use gpui_kit::{AnyElement, App, Context, FontWeight, HighlightStyle, MouseButton, MouseDownEvent, SharedString, StyledText, Window, canvas, div, prelude::*, px, uniform_list};

use super::{Line, Purpose, Row, Target};
use crate::{
    Waffle,
    discord::{Channel, ChannelKind},
    icons::Glyph,
    layout::avatar_with_status,
    overlays::backdrop,
    palette,
    quiet_mentions::Tally,
    ui::{self, Icon},
};

const WIDTH: f32 = 560.;
// Where it hangs from the window's top, and how tall its list grows before it scrolls.
const TOP: f32 = 120.;
const LIST_HEIGHT: f32 = 380.;
const ROW: f32 = 34.;
const PREFIXES: [(&str, &str); 5] = [("@", "Usernames"), ("#", "Text Channels"), ("!", "Voice Channels"), ("*", "Servers"), ("$", "Game Profile")];
const HELP: &str = "https://support.discord.com/hc/en-us/articles/115000070311";
const LESSON_WIDTH: f32 = 360.;

impl Waffle {
    pub(crate) fn switcher_overlay(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let switcher = self.switcher.as_ref()?;
        let query = self.switcher_input.read(cx).value().trim().to_owned();
        let field = div().flex_none().child(ui::InputGroup::search("switcher-search", &self.switcher_input, cx));
        let count = switcher.lines.len();
        let body = match count {
            0 if switcher.games.waiting(&query) => ui::row().justify_center().py_6().child(ui::Spinner::new("switcher-spinner", palette::muted(cx), f32::from(ui::ICON_MD))).into_any_element(),
            0 => ui::Empty::new("switcher-empty", crate::mascot::Mood::Waiting, "Can\u{2019}t seem to find what you\u{2019}re looking for?", "Try another name, or @ # ! * $ in front to look for one kind of place.", cx)
                .child(learn_more("switcher-empty-help", "Learn more about Quick Switcher"))
                .into_any_element(),
            _ => {
                let rows = uniform_list("switcher-list", count, cx.processor(|this, range: Range<usize>, _, cx| range.filter_map(|i| this.switcher_line(i, cx)).collect::<Vec<_>>())).track_scroll(&switcher.scroll).scroll_fade(ui::SCROLL_FADE).size_full();
                div().h(px((count as f32 * ROW).min(LIST_HEIGHT))).child(rows).into_any_element()
            }
        };
        let body = ui::col()
            .p_2p5()
            .gap_2()
            .capture_key_down(cx.listener(Self::on_switcher_key))
            .child(field)
            .child(body)
            .child(self.switcher_foot(query.is_empty() && switcher.purpose == Purpose::Go, count > 0, cx));
        let lesson = (!self.prefs.switcher_learned && switcher.purpose == Purpose::Go).then(|| lesson(cx));
        let dialog = ui::Dialog::glass("switcher", WIDTH, body, window, cx);
        Some(
            backdrop("switcher-backdrop", cx)
                // Glass needs what's behind it as it is.
                .when(!ui::glass_on(), |b| b.bg(palette::scrim(cx)))
                .child(ui::col().absolute().top(px(TOP)).left_0().right_0().items_center().gap_3().child(dialog).children(lesson))
                .into_any_element(),
        )
    }

    // Empty, how to narrow a search; typing, the keys that work the list.
    fn switcher_foot(&self, empty: bool, rows: bool, cx: &mut Context<Self>) -> AnyElement {
        let foot = ui::row().pt_2p5().px_2p5().pb_1().flex_wrap().gap_y_2().border_t_1().border_color(palette::line(cx)).text_size(ui::TEXT_XS).text_color(palette::muted(cx));
        if empty {
            let chips = PREFIXES.into_iter().map(|(prefix, kind)| {
                ui::Button::new(SharedString::from(format!("switcher-{kind}")))
                    .variant(ui::ButtonVariant::Secondary)
                    .size(ui::ButtonSize::IconXs)
                    .tooltip_text(kind)
                    .child(prefix)
                    .on_click(cx.listener(move |this, _, window, cx| this.narrow_switcher(prefix, window, cx)))
            });
            return foot.gap_1p5().child(div().font_weight(FontWeight::SEMIBOLD).text_color(palette::strong(cx)).child("PROTIP:")).child("Start searches with").children(chips).child("to narrow results.").child(learn_more("switcher-help", "Learn more")).into_any_element();
        }
        let hint = |keys: Vec<AnyElement>, label: &'static str| ui::row().gap_1().children(keys).child(label);
        let key = |glyph: Glyph| ui::Kbd::new("").child(Icon::new(glyph).size(ui::ICON_XS)).into_any_element();
        foot.gap_x_4()
            .when(rows, |f| f.child(hint(vec![key(Glyph::ChevronUp), key(Glyph::ChevronDown)], "Move")).child(hint(vec![ui::Kbd::new("Enter").into_any_element()], "Open")))
            .child(hint(vec![ui::Kbd::new("Esc").into_any_element()], "Close"))
            .into_any_element()
    }

    fn switcher_line(&self, at: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        let switcher = self.switcher.as_ref()?;
        Some(match switcher.lines.get(at)? {
            Line::Head(label) => ui::row()
                .h(px(ROW))
                .items_end()
                .px_2p5()
                .pb_1()
                .text_size(ui::TEXT_XS)
                .font_weight(FontWeight::MEDIUM)
                .text_color(palette::faint(cx))
                .child(ui::line(label.clone()))
                .into_any_element(),
            Line::Row(row) => self.switcher_row(at, row, at == switcher.picked, cx),
        })
    }

    fn row_tally(&self, row: &Row) -> Tally {
        match &row.target {
            Target::Channel(_, channel) => self.mentions(&channel.id),
            Target::Server(id) => self.guilds.iter().find(|g| &g.id == id).map(|g| self.guild_tally(g).1).unwrap_or_default(),
            Target::User(_) | Target::Friends | Target::Settings(_) | Target::Game(_) | Target::Link(_) => Tally::loud(row.mentions),
        }
    }

    fn switcher_row(&self, at: usize, row: &Row, active: bool, cx: &mut Context<Self>) -> AnyElement {
        let typed = self.switcher_input.read(cx).value();
        let query = typed.trim().trim_start_matches(super::MARKS).trim().to_lowercase();
        let (strong, faint) = (palette::strong(cx), palette::faint(cx));
        let loud = active || row.unread || row.mentions > 0;
        let marked = matched(&row.label, &query).map(|r| (r, HighlightStyle { color: Some(strong), font_weight: Some(FontWeight::SEMIBOLD), ..Default::default() }));
        let name = StyledText::new(row.label.clone()).with_highlights(marked);
        let title = ui::row()
            .flex_1()
            .gap_2()
            .child(ui::rich_line(name).when(loud, |n| n.font_weight(FontWeight::MEDIUM)))
            .children(row.detail.clone().map(|d| ui::line(d).text_size(ui::TEXT_XS).font_weight(FontWeight::NORMAL).text_color(faint)));
        let place = row.place.clone().map(|p| ui::line(p).max_w_48().text_size(ui::TEXT_XS).text_color(faint));
        let trailing = ui::row().flex_none().pl_3().gap_2().children(place).children(self.row_tally(row).badge());
        let (open, menu) = (row.target.clone(), row.target.clone());
        let item = ui::Item::new(("switch", at), row.label.clone(), cx)
            .height(ui::RowHeight::Exact(ROW))
            .px_2p5()
            .flex_none()
            .gap_2p5()
            .control(|c| c.toggled(active, cx))
            .title_ink(if loud { strong } else { palette::text(cx) })
            .title_element(title)
            .lead(self.switcher_lead(row, cx))
            .trailing(trailing)
            .on_click(cx.listener(move |this, event: &gpui_kit::ClickEvent, window, cx| this.go_to(open.clone(), event.modifiers().shift, window, cx)));
        let drawn = self.switcher.as_ref().filter(|_| active).map(|s| s.at.clone());
        div()
            .id(("switch-menu", at))
            .relative()
            .children(drawn.map(|drawn| canvas(move |bounds, _, _| drawn.set(bounds), |_, _, _, _| {}).absolute().size_full()))
            // Moving, not hovering: a list the arrows scroll under a still pointer keeps the keyboard's row.
            .on_mouse_move(cx.listener(move |this, _, _, cx| this.point_switcher(at, cx)))
            .on_mouse_down(MouseButton::Right, cx.listener(move |this, event: &MouseDownEvent, _, cx| this.open_switcher_menu(menu.clone(), event.position, cx)))
            .child(item)
            .into_any_element()
    }

    fn switcher_lead(&self, row: &Row, cx: &App) -> AnyElement {
        let glyph = |glyph| div().text_color(palette::faint(cx)).child(Icon::new(glyph).size(ui::ICON_LG)).into_any_element();
        match &row.target {
            Target::User(user) => {
                let status = self.presences.read(cx).get(&user.id).map(|p| p.mark());
                avatar_with_status(&user.avatar, ui::AVATAR_XS, status, ui::float_ground(cx))
            }
            Target::Channel(_, channel) => self.channel_lead(channel, cx),
            Target::Server(_) => ui::server_tile(row.icon.as_deref(), &row.label, ui::AVATAR_XS, cx),
            Target::Friends => glyph(Glyph::Users),
            Target::Settings(_) => glyph(Glyph::Settings),
            Target::Game(_) => ui::server_tile(row.icon.as_deref(), &row.label, ui::AVATAR_XS, cx),
            Target::Link(_) => glyph(Glyph::Link),
        }
    }

    // A channel's mark in a list of places: the person with their status, a group's faces, else the kind's glyph.
    pub(crate) fn channel_lead(&self, channel: &Channel, cx: &App) -> AnyElement {
        match (&channel.recipient, channel.kind) {
            (Some(user), _) => {
                let status = self.presences.read(cx).get(&user.id).map(|p| p.mark());
                avatar_with_status(&user.avatar, 20., status, palette::surface(palette::Level::Overlay, cx))
            }
            (None, ChannelKind::Dm) => ui::dm_face(&channel.face(), 20., palette::surface(palette::Level::Overlay, cx)),
            (None, kind) => {
                let glyph = match kind {
                    ChannelKind::Dm => Glyph::User,
                    ChannelKind::Voice => Glyph::VolumeHigh,
                    _ if channel.private => Glyph::HashtagLock,
                    _ => Glyph::Hashtag,
                };
                div().text_color(palette::faint(cx)).child(Icon::new(glyph).size(ui::ICON_LG)).into_any_element()
            }
        }
    }
}

fn learn_more(id: &'static str, label: &'static str) -> ui::Button {
    ui::Button::new(id).variant(ui::ButtonVariant::Link).size(ui::ButtonSize::Sm).child(label).on_click(|_, _, cx| cx.open_url(HELP))
}

// Shown until the first time it takes you somewhere.
fn lesson(cx: &App) -> AnyElement {
    let words = ui::col()
        .w(px(LESSON_WIDTH))
        .p_3()
        .gap_1()
        .text_center()
        .child(div().text_size(ui::TEXT_MD).font_weight(FontWeight::SEMIBOLD).text_color(palette::strong(cx)).child("Search for servers, channels or DMs"))
        .child(div().text_size(ui::TEXT_SM).text_color(palette::muted(cx)).child("Select a result and press ENTER to jump to it"));
    ui::PopoverContent::new(cx).id("switcher-lesson").occlude().child(words).into_any_element()
}

// Where the typed letters stand in the name, for the mark over them.
fn matched(label: &str, query: &str) -> Option<Range<usize>> {
    // A letter's lowercase can be longer than it is, so a place in one isn't the same place in the other.
    let mut lower = String::with_capacity(label.len());
    let mut from = Vec::with_capacity(label.len() + 1);
    for (at, letter) in label.char_indices() {
        let written = lower.len();
        lower.extend(letter.to_lowercase());
        from.extend(std::iter::repeat_n(at, lower.len() - written));
    }
    from.push(label.len());
    let at = lower.find(query).filter(|_| !query.is_empty())?;
    let range = from[at]..from[at + query.len()];
    label.get(range.clone()).filter(|marked| !marked.is_empty()).map(|_| range)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mark_never_splits_a_letter() {
        assert_eq!(matched("👋-General", "gen"), Some(5..8));
        assert_eq!(matched("general", ""), None);
        assert_eq!(matched("İstanbul", "st"), Some(2..4), "the first letter's lowercase is a byte longer");
    }
}
