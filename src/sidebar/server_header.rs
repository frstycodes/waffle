// What heads the channel list: the server's name over its banner, which fades as the list scrolls under it.
use gpui_kit::{MouseButton, MouseDownEvent, Task, linear_color_stop, linear_gradient};

use super::*;

// The banner's height, the header row over its top included.
const BANNER: f32 = 88.;
// How long a moving banner plays when its server opens.
const PLAYS_FOR: Duration = Duration::from_secs(5);
// The line that says a server is discoverable.
const DISCOVERABLE: f32 = 20.;
// Past this much of the banner, the name keeps its white ink.
const OVER_ART: f32 = 0.5;

// How much of the banner shows with the list scrolled `from` down.
fn banner_alpha(from: f32) -> f32 {
    (1. - from / BANNER).clamp(0., 1.)
}

/// A server's moving banner: it plays for a while when the server opens, and under the pointer.
#[derive(Default)]
pub(crate) struct BannerPlay {
    // The server it last opened on, and the wait that stills it.
    on: Option<String>,
    opening: Option<Task<()>>,
    hovered: bool,
}

// Discord marks a picture that moves in its hash, and sends it still unless asked.
fn moving(banner: &str) -> Option<String> {
    banner.rsplit('/').next().is_some_and(|file| file.starts_with("a_")).then(|| format!("{banner}&animated=true"))
}

// Where the server menu drops from: the name button's bottom edge, at its left.
fn server_menu_at() -> gpui_kit::Point<gpui_kit::Pixels> {
    point(px(RAIL_WIDTH + 8.), px(crate::layout::HEADER_HEIGHT - 4.))
}

// The name button's parts: its verified or partnered mark, whether its menu is down, and whether it sits on a banner.
#[derive(Default)]
struct NameButton {
    mark: Option<&'static str>,
    star: bool,
    open: bool,
    over_art: bool,
}

// The open server's name as one button that drops the server menu, heading the channel list.
fn server_name_button(name: SharedString, look: NameButton, cx: &mut Context<Waffle>) -> Stateful<Div> {
    let white = gpui_kit::white();
    let (hover, ink, quiet) = match look.over_art {
        true => (white.opacity(0.16), white, white.opacity(0.8)),
        false => (palette::hover(cx), palette::strong(cx), palette::muted(cx)),
    };
    let mark_ink = if look.over_art { white } else { palette::positive_ink(cx) };
    // lint-allow(custom-button): ui::Button (Ghost) is 36px with a 14px label; this one is the header's full-width name button, 16px semibold.
    ui::row()
        .id("server-header")
        .occlude()
        .flex_1()
        .h(px(HEADER_BUTTON))
        .px_2()
        .squircle(ui::RADIUS_SM)
        .gap_2()
        .cursor_pointer()
        .text_size(ui::TEXT_MD)
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(ink)
        .hover(move |s| s.bg(hover))
        .when(look.star, |r| r.child(Icon::new(Glyph::Star).size(ui::ICON_MD).flex_none().text_color(quiet)))
        .children(look.mark.map(|tip| {
            let mark = Icon::new(Glyph::CheckCircle).size(ui::ICON_MD).text_color(mark_ink);
            div().id("server-mark").flex_none().child(mark).tooltip(ui::Tooltip::text(tip))
        }))
        .child(ui::truncating("server-name", name).flex_1())
        .child(Icon::new(if look.open { Glyph::X } else { Glyph::ChevronDown }).size(ui::ICON_MD).flex_none().text_color(quiet))
        .on_mouse_down(MouseButton::Right, cx.listener(|this, e: &MouseDownEvent, _, cx| {
            if this.in_favorites() {
                return this.open_favorites_menu(e.position, cx);
            }
            let Some(guild_id) = this.guild_id.clone() else { return };
            this.open_server_menu(guild_id, e.position, false, cx);
        }))
        .on_mouse_down(MouseButton::Left, cx.listener(|this, _: &MouseDownEvent, _, cx| {
            let at = server_menu_at();
            if this.in_favorites() {
                return this.open_favorites_menu(at, cx);
            }
            let Some(guild_id) = this.guild_id.clone() else { return };
            this.open_server_menu(guild_id, at, true, cx);
        }))
}

fn server_mark(guild: &Guild) -> Option<&'static str> {
    [("VERIFIED", "Verified"), ("PARTNERED", "Partnered")].into_iter().find(|(feature, _)| guild.has_feature(feature)).map(|(_, tip)| tip)
}

impl Waffle {
    fn banner_shown(&self) -> f32 {
        banner_alpha(-f32::from(self.channels_scroll.offset().y))
    }

    // The open server's banner behind the header.
    pub(super) fn header_art(&mut self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let guild = self.guild().filter(|_| !self.in_favorites())?;
        let (id, still) = (guild.id.clone(), guild.banner.clone()?);
        let moving = moving(&still).filter(|_| !cx.reduce_motion());
        if self.banner_play.on.as_ref() != Some(&id) {
            let opening = moving.is_some().then(|| {
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(PLAYS_FOR).await;
                    this.update(cx, |this, cx| {
                        this.banner_play.opening = None;
                        this.redraw(crate::part::Column::Nav, cx);
                    })
                    .ok();
                })
            });
            self.banner_play = BannerPlay { on: Some(id), opening, hovered: false };
        }
        let plays = self.banner_play.hovered || self.banner_play.opening.is_some();
        let banner = moving.filter(|_| plays).unwrap_or(still);
        let shown = self.banner_shown();
        let (dark, clear) = (gpui_kit::black().opacity(0.6), gpui_kit::black().opacity(0.));
        let art = div()
            .id("server-banner")
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                if this.banner_play.hovered != *hovered {
                    this.banner_play.hovered = *hovered;
                    this.redraw(crate::part::Column::Nav, cx);
                }
            }))
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .h(px(BANNER))
            .bg(palette::media_scrim())
            .opacity(shown)
            .child(img(banner).size_full().object_fit(gpui_kit::ObjectFit::Cover))
            .child(div().absolute().inset_0().bg(linear_gradient(180., linear_color_stop(dark, 0.), linear_color_stop(clear, 1.))));
        (shown > 0.).then_some(art)
    }

    // What the list opens with under the header, and the height it takes: the room the banner needs, or "Discoverable".
    pub(super) fn header_rows(&self, guild: &Guild, cx: &mut Context<Self>) -> (Vec<AnyElement>, f32) {
        let mut rows = Vec::new();
        let mut height = 0.;
        if guild.banner.is_some() {
            height += BANNER - crate::layout::HEADER_HEIGHT + row_gap();
            rows.push(div().flex_none().h(px(BANNER - crate::layout::HEADER_HEIGHT)).into_any_element());
        } else if guild.has_feature("DISCOVERABLE") {
            height += DISCOVERABLE + row_gap();
            let line = ui::row()
                .id("server-discoverable")
                .flex_none()
                .h(px(DISCOVERABLE))
                .px_2()
                .gap_1()
                .text_size(ui::TEXT_XS)
                .child(Icon::new(Glyph::Compass).size(ui::ICON_SM))
                .child(ui::line("Discoverable"))
                .tooltip(ui::Tooltip::text("Anyone can join this server."));
            rows.push(line.into_any_element());
        }
        if let Some((notice, tall)) = self.server_notice(guild, cx) {
            height += tall + row_gap();
            rows.push(notice);
        }
        (rows, height)
    }

    /// What heads the channel list: the open server's name, or "Home" (its search leads the list below).
    pub(super) fn channel_list_head(&self, cx: &mut Context<Self>) -> AnyElement {
        let open = self.menu_at() == Some(server_menu_at());
        let action = |id: &'static str, glyph: Glyph, tip: &'static str| ui::Button::new(id).variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::IconSm).icon(glyph).tooltip_text(tip).occlude();
        if self.in_favorites() {
            let name = server_name_button("Favorites".into(), NameButton { open, star: true, ..Default::default() }, cx);
            let add = action("favorites-add", Glyph::Plus, "Add to Favorites").on_click(cx.listener(|this, _, window, cx| this.open_favorite_picker(0, window, cx)));
            return ui::row().flex_1().gap_1().child(name).child(add).into_any_element();
        }
        let Some(guild) = self.guild() else {
            return ui::line(self.outage_open().unwrap_or("Home").to_owned()).flex_1().px_2().text_size(ui::TEXT_MD).font_weight(FontWeight::SEMIBOLD).text_color(palette::strong(cx)).into_any_element();
        };
        let over_art = guild.banner.is_some() && self.banner_shown() > OVER_ART;
        let guild_id = guild.id.clone();
        let white = gpui_kit::white();
        let on_art = ui::ButtonScope::Themed { rest: gpui_kit::transparent_black(), hover: white.opacity(0.16), ink: white, ink_hover: white };
        let invite = action("server-invite", Glyph::GroupPlus, "Invite to Server")
            .when(over_art, |b| b.scope(on_art))
            .on_click(cx.listener(move |this, _, window, cx| this.invite_to_server(guild_id.clone(), window, cx)));
        let name = server_name_button(guild.name.clone().into(), NameButton { mark: server_mark(guild), open, over_art, star: false }, cx);
        ui::row().flex_1().gap_1().child(name).child(invite).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_moving_banner_plays() {
        assert_eq!(moving("https://cdn/banners/1/a_beef.webp?size=480").as_deref(), Some("https://cdn/banners/1/a_beef.webp?size=480&animated=true"));
        assert_eq!(moving("https://cdn/banners/1/beef.webp?size=480"), None);
    }

    #[test]
    fn the_banner_is_gone_once_the_list_has_scrolled_its_height() {
        assert_eq!([banner_alpha(0.), banner_alpha(BANNER / 2.), banner_alpha(BANNER), banner_alpha(900.)], [1., 0.5, 0., 0.]);
        assert_eq!(banner_alpha(-20.), 1., "pulled past its top");
    }
}
