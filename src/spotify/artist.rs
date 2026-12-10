// An artist's page: their banner with the verified mark, name and monthly listeners; play, shuffle and follow; their
// popular songs with play counts (five, or ten with See more); then their releases, what they appear on, playlists
// featuring them, artists fans also like, and About.
use gpui_kit::{AnyElement, Context, IntoElement, ParentElement, SharedString, Styled, Window, component::Icon, div, img, linear_color_stop, linear_gradient, prelude::*, px};

use super::{
    browse::heading,
    model::PlayerState,
    player::{Loaded, SpotifyPlayer},
    row::{Slot, grouped},
};
use crate::{mascot::Mood, ui::prelude::*};

const BANNER: f32 = 320.;
const AVATAR: f32 = 184.;
const POPULAR: usize = 5;
const ABOUT_WIDTH: f32 = 680.;

impl SpotifyPlayer {
    pub(super) fn artist_page(&mut self, state: &PlayerState, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let a = match &self.browse.artist {
            Loaded::Loading => return self.scrolled_page("spotify-artist", ui::col().gap_6().child(ui::Skeleton::new("spotify-artist-banner").h(px(BANNER)).w_full()).child(ui::Skeleton::cover_rows("spotify-artist-loading", POPULAR, 40.)).into_any_element(), cx),
            Loaded::Failed(_) => return ui::Empty::new("spotify-artist-failed", Mood::Idle, "Spotify didn't send this artist", "Try again in a moment.", cx).py_8().into_any_element(),
            Loaded::Ready(a) => a.clone(),
        };
        let following = self.browse.liked.get(&a.uri) == Some(&true);
        let follow = ui::Button::new("spotify-artist-follow").variant(ui::ButtonVariant::Outline).size(ui::ButtonSize::Sm).child(if following { "Following" } else { "Follow" }).on_click({
            let uri = a.uri.clone();
            cx.listener(move |this, _, _, cx| this.save_list(uri.clone(), !following, cx))
        });
        let thing = super::item_menu::Thing { uri: a.uri.clone(), name: a.name.clone(), kind: super::catalog::ItemKind::Artist, pinned: false };
        let more = ui::Button::new("spotify-artist-menu")
            .variant(ui::ButtonVariant::Toolbar)
            .size(ui::ButtonSize::IconLg)
            .icon(Glyph::More)
            .tooltip_text(format!("More options for {}", a.name))
            .on_click(cx.listener(move |this, e: &gpui_kit::ClickEvent, window, cx| this.open_thing_menu(thing.clone(), e.position(), window, cx)));
        let actions = ui::row().gap_4().child(self.play_key("spotify-artist", &a.name, a.top.is_empty(), state, window, cx)).child(self.shuffle_key("spotify-artist", state, window, cx)).child(follow).child(more);
        let columns = self.columns(false);
        let shown = if self.browse.more { a.top.len() } else { POPULAR.min(a.top.len()) };
        let popular: Vec<_> = a.top.iter().take(shown).enumerate().map(|(i, (t, plays))| self.track_row(Slot::Loose(i), t, *plays, columns, state, cx)).collect();
        let more = (a.top.len() > POPULAR).then(|| {
            let more = self.browse.more;
            ui::Button::new("spotify-artist-more").variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::Sm).child(if more { "Show less" } else { "See more" }).on_click(cx.listener(move |this, _, _, cx| {
                this.browse.more = !more;
                cx.notify();
            }))
        });
        // lint-allow(unvirtualized-list): an artist's popular songs, ten at most.
        let popular = ui::col().gap_2().child(heading("Popular", cx)).child(ui::col().children(popular)).children(more.map(|m| div().child(m)));
        let shelves = [("Discography", &a.releases), ("Appears On", &a.appears_on), (&*format!("Featuring {}", a.name), &a.playlists), ("Fans also like", &a.related)]
            .into_iter()
            .enumerate()
            .filter(|(_, (_, c))| !c.is_empty())
            .map(|(i, (t, c))| self.shelf(&format!("artist-{i}"), t, c, cx))
            .collect::<Vec<_>>();
        let body = ui::col().gap_8().child(self.banner(&a, cx)).child(actions).child(popular).children(shelves).children(self.about(&a, cx));
        self.scrolled_page("spotify-artist", body.into_any_element(), cx)
    }

    fn banner(&self, a: &super::catalog::Artist, cx: &mut Context<Self>) -> AnyElement {
        let verified = a.verified.then(|| ui::row().gap_1().text_size(TEXT_SM).text_color(palette::strong(cx)).child(Icon::new(Glyph::CheckCircle).size(ICON_MD).text_color(palette::accent_ink(cx))).child("Verified Artist"));
        let name = div().line_clamp(2).text_size(TEXT_DISPLAY).line_height(LINE_DISPLAY).font_weight(gpui_kit::FontWeight::EXTRA_BOLD).text_color(palette::strong(cx)).child(a.name.clone());
        let listeners = a.listeners.map(|n| ui::line(format!("{} monthly listeners", grouped(n))).text_size(TEXT_SM).text_color(palette::text(cx)));
        let words = ui::col().gap_2().children(verified).child(name).children(listeners);
        match &a.header {
            Some(src) => {
                let page = palette::surface(palette::Level::Overlay, cx);
                let art = img(SharedString::from(src.clone())).absolute().inset_0().size_full().object_fit(gpui_kit::ObjectFit::Cover);
                let shade = div().absolute().inset_0().bg(linear_gradient(180., linear_color_stop(page.opacity(0.), 0.3), linear_color_stop(page.opacity(0.85), 1.)));
                // lint-allow(custom-surface): ui::panel is the raised fill with a hairline; this banner is the artist's photo under a shade, no fill or edge.
                div().relative().h(px(BANNER)).w_full().overflow_hidden().rounded(px(RADIUS_LG)).child(art).child(shade).child(ui::col().absolute().left_0().right_0().bottom_0().p_6().child(words)).into_any_element()
            }
            None => ui::row().gap_6().items_end().pt_8().child(ui::artwork(a.avatar.clone().map(SharedString::from), AVATAR).rounded_full().shadow_lg()).child(words.flex_1()).into_any_element(),
        }
    }

    fn about(&self, a: &super::catalog::Artist, cx: &mut Context<Self>) -> Option<AnyElement> {
        let bio = a.biography.clone()?;
        let listeners = a.listeners.map(|n| div().text_size(TEXT_LG).font_weight(gpui_kit::FontWeight::BOLD).text_color(palette::strong(cx)).child(format!("{} monthly listeners", grouped(n))));
        let artist = a.clone();
        let card = ui::Card::interactive("spotify-artist-about", cx)
            .stacked()
            .gap_3()
            .p_6()
            .max_w(px(ABOUT_WIDTH))
            .children(listeners)
            .child(div().w_full().whitespace_normal().line_clamp(6).text_color(palette::text(cx)).child(bio))
            .on_click(cx.listener(move |this, _, _, cx| this.open_about(artist.clone(), cx)));
        Some(ui::col().gap_2().child(heading("About", cx)).child(card).into_any_element())
    }
}
