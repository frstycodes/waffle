// An artist's About, as Spotify opens it from the About cards: their picture large, where they rank, followers
// and monthly listeners, the whole biography, then their pages elsewhere and the cities that play them most.
use gpui_kit::{AnyElement, Context, IntoElement, ParentElement, SharedString, Styled, Window, div, img, prelude::*, px};

use super::{catalog::Artist, player::SpotifyPlayer, row::grouped};
use crate::ui::prelude::*;

const ABOUT_WIDTH: f32 = 720.;
const PICTURE_HEIGHT: f32 = 360.;
// The column of links and cities beside the biography.
const ASIDE_WIDTH: f32 = 200.;

impl SpotifyPlayer {
    pub(super) fn open_about(&mut self, artist: Artist, cx: &mut Context<Self>) {
        self.about = Some(artist);
        cx.notify();
    }

    fn close_about(&mut self, cx: &mut Context<Self>) {
        if self.about.take().is_some() {
            cx.notify();
        }
    }

    // Over the whole window, not just the player's column: the backdrop takes clicks outside and closes it.
    pub(super) fn about_dialog(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let a = self.about.as_ref()?;
        let close = ui::Button::new("spotify-about-close").variant(ui::ButtonVariant::Toolbar).size(ui::ButtonSize::Icon).icon(Glyph::X).tooltip_text("Close").on_click(cx.listener(|this, _, _, cx| this.close_about(cx)));
        let picture = a.gallery.first().or(a.header.as_ref()).or(a.avatar.as_ref()).map(|src| img(SharedString::from(src.clone())).w_full().h(px(PICTURE_HEIGHT)).object_fit(gpui_kit::ObjectFit::Cover).rounded(px(RADIUS_LG)).corner_shape(SQUIRCLE).into_any_element());
        let rank = a.world_rank.map(|r| ui::Badge::new(format!("#{r} in the world")).into_any_element());
        let stat = |n: u64, what: &'static str| ui::col().child(div().text_size(TEXT_XL).line_height(LINE_XL).font_weight(gpui_kit::FontWeight::BOLD).text_color(palette::strong(cx)).child(grouped(n))).child(div().text_size(TEXT_SM).text_color(palette::muted(cx)).child(what));
        let stats = ui::row().gap_8().children(a.followers.map(|n| stat(n, "Followers"))).children(a.listeners.map(|n| stat(n, "Monthly listeners")));
        let bio = a.biography.clone().map(|b| div().w_full().whitespace_normal().text_color(palette::text(cx)).child(b));
        let main = ui::col().flex_1().gap_4().children(rank).child(stats).children(bio);
        let aside = ui::col().w(px(ASIDE_WIDTH)).flex_none().gap_6().children(self.about_links(a, cx)).children(about_cities(a, cx));
        let columns = ui::row().items_start().gap_8().child(main).child(aside).into_any_element();
        let head = ui::row().justify_between().gap_4().px_6().pt_6().pb_2().child(ui::line(a.name.clone()).text_size(TEXT_XL).font_weight(gpui_kit::FontWeight::BOLD).text_color(palette::strong(cx))).child(close);
        let scroll = ui::DialogContent::scroll("spotify-about-body", picture.into_iter().chain([columns]), window, cx);
        let body = ui::col().child(head).child(div().flex_1().min_h_0().flex().flex_col().px_6().pb_6().child(scroll));
        let size = window.viewport_size();
        let backdrop = div().id("spotify-about-backdrop").w(size.width).h(size.height).occlude().on_mouse_down(gpui_kit::MouseButton::Left, cx.listener(|this, _, _, cx| this.close_about(cx)));
        let modal = ui::Dialog::modal(backdrop, div().on_mouse_down(gpui_kit::MouseButton::Left, |_, _, cx| cx.stop_propagation()).child(ui::Dialog::new("spotify-about", ABOUT_WIDTH, body, window, cx)), cx);
        Some(gpui_kit::deferred(gpui_kit::anchored().position(gpui_kit::Point::default()).child(modal)).with_priority(1).into_any_element())
    }

    fn about_links(&self, a: &Artist, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        if a.links.is_empty() {
            return None;
        }
        let links = a.links.iter().enumerate().map(|(i, (name, url))| {
            let url = url.clone();
            ui::Button::new(SharedString::from(format!("spotify-about-link-{i}"))).variant(ui::ButtonVariant::Link).size(ui::ButtonSize::Sm).child(site(name)).on_click(move |_, _, cx| cx.open_url(&url))
        });
        // lint-allow(unvirtualized-list): an artist's pages elsewhere, a handful.
        Some(ui::col().items_start().gap_1().child(label("Elsewhere", cx)).children(links))
    }
}

// Where they're listened to most, as Spotify lists it: city and country over the listeners there.
fn about_cities(a: &Artist, cx: &mut Context<SpotifyPlayer>) -> Option<impl IntoElement> {
    if a.cities.is_empty() {
        return None;
    }
    let (strong, muted) = (palette::strong(cx), palette::muted(cx));
    let cities: Vec<_> = a.cities.iter().map(|(city, country, n)| ui::col().child(ui::line(format!("{city}, {country}")).text_color(strong)).child(ui::line(format!("{} listeners", grouped(*n))).text_size(TEXT_SM).text_color(muted))).collect();
    // lint-allow(unvirtualized-list): Spotify's top cities, five.
    Some(ui::col().gap_3().child(label("Top cities", cx)).children(cities))
}

fn label(text: &'static str, cx: &mut Context<SpotifyPlayer>) -> impl IntoElement {
    div().font_weight(gpui_kit::FontWeight::BOLD).text_color(palette::strong(cx)).child(text)
}

// Spotify names a site in capitals (INSTAGRAM); shown as a word.
fn site(name: &str) -> String {
    let lower = name.to_lowercase();
    let mut chars = lower.chars();
    chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    #[test]
    fn sites_read_as_words() {
        assert_eq!((super::site("INSTAGRAM"), super::site("")), ("Instagram".to_owned(), String::new()));
    }
}
