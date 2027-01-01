// What heads the channel list: the server's name on its banner, which closes to a strip behind the name as the list
// scrolls. It stands clear of the traffic lights and the chat's header, as there's no title bar over it.
use gpui_kit::{MouseButton, MouseDownEvent, Task};

use super::*;

// The banner's tallest, cropped past it in a wide column; narrower, it's the 16:9 servers upload.
const BANNER: f32 = 144.;
const BANNER_SHAPE: f32 = 16. / 9.;
// How far it stands in from the top, and round the name on it.
const BANNER_INSET: f32 = 4.;
// How far it stands in from the column's sides, level with the rows.
const BANNER_SIDE: f32 = 8.;
// What's left behind the name once the list has scrolled.
const BANNER_CLOSED: f32 = crate::layout::HEADER_HEIGHT - BANNER_INSET * 2.;
// The list's own padding under the header.
const LIST_PAD: f32 = 8.;
// Between the banner and the first row.
const BANNER_GAP: f32 = 8.;
// How deep the shade under the name reaches; fixed, so the name reads the same open or closed.
const SHADE: f32 = 96.;
// How long a moving banner plays when its server opens.
const PLAYS_FOR: Duration = Duration::from_secs(5);
// The line that says a server is discoverable.
const DISCOVERABLE: f32 = 20.;

// The banner's height at rest in a column `width` wide.
fn banner_height(width: f32) -> f32 {
    ((width - BANNER_SIDE * 2.) / BANNER_SHAPE).clamp(BANNER_CLOSED, BANNER)
}

fn banner_left(window: &Window) -> f32 {
    crate::layout::traffic_lights_clearance(window).max(BANNER_SIDE)
}

// What's left of a banner `tall` with the list scrolled `from` down; pulled past its top, it grows.
fn banner_open(tall: f32, from: f32) -> f32 {
    (tall - from).max(BANNER_CLOSED)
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

// The name button's parts: its verified or partnered mark, whether its menu is down, and whether it's on a banner.
#[derive(Default)]
struct NameButton {
    mark: Option<(&'static str, &'static str)>,
    star: bool,
    open: bool,
    on_art: bool,
}

// The open server's name as one button that drops the server menu, heading the channel list.
fn server_name_button(name: SharedString, look: NameButton, cx: &mut Context<Waffle>) -> Stateful<Div> {
    let white = gpui_kit::white();
    let (hover, ink, quiet) = match look.on_art {
        true => (white.opacity(0.16), white, white),
        false => (palette::hover(cx), palette::strong(cx), palette::muted(cx)),
    };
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
        .children(look.mark.map(|(art, tip)| div().id("server-mark").flex_none().child(img(art).size(ui::ICON_MD)).tooltip(ui::Tooltip::text(tip))))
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

impl Waffle {
    // Starts the open server's banner playing when the server changes; its row draws what's playing.
    pub(super) fn open_banner(&mut self, cx: &mut Context<Self>) {
        let Some(guild) = self.guild().filter(|_| !self.in_favorites()) else { return };
        if self.banner_play.on.as_ref() == Some(&guild.id) {
            return;
        }
        let Some(banner) = &guild.banner else { return };
        let (id, plays) = (guild.id.clone(), moving(banner).is_some() && !cx.reduce_motion());
        let opening = plays.then(|| {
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

    fn open_server_banner(&self) -> Option<&String> {
        self.guild().filter(|_| !self.in_favorites())?.banner.as_ref()
    }

    // The header row's insets, left and right: round the name on its banner, else level with the rows and past the
    // traffic lights' `overhang`.
    pub(super) fn header_pads(&self, overhang: f32, window: &Window) -> (f32, f32) {
        match self.open_server_banner() {
            Some(_) => (banner_left(window) + BANNER_INSET, BANNER_SIDE + BANNER_INSET),
            None => (HEADER_PAD + overhang, HEADER_PAD),
        }
    }

    // The open server's banner, behind the header and clear of the traffic lights.
    pub(super) fn header_art(&self, window: &Window, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let still = self.open_server_banner()?;
        let plays = (self.banner_play.hovered || self.banner_play.opening.is_some()) && !cx.reduce_motion();
        let banner = moving(still).filter(|_| plays).unwrap_or_else(|| still.clone());
        let tall = banner_height(self.channels_width);
        let open = banner_open(tall, -f32::from(self.channels_scroll.offset().y));
        // The picture keeps its size and stays centred as its frame closes over it.
        let picture = tall.max(open);
        // lint-allow(custom-mark): ui::badged sets a small mark on a face; this is the picture behind the whole header
        let art = div()
            .id("server-banner")
            .absolute()
            .top(px(BANNER_INSET))
            .left(px(banner_left(window)))
            .right(px(BANNER_SIDE))
            .h(px(open))
            .overflow_hidden()
            .squircle(ui::RADIUS_MD)
            .bg(palette::media_scrim())
            .child(img(banner).absolute().left_0().w_full().top(px((open - picture) / 2.)).h(px(picture)).object_fit(gpui_kit::ObjectFit::Cover))
            .child(ui::edge_fade(true, SHADE, gpui_kit::black().opacity(0.72), 0.))
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                if this.banner_play.hovered != *hovered {
                    this.banner_play.hovered = *hovered;
                    this.redraw(crate::part::Column::Nav, cx);
                }
            }));
        Some(art)
    }

    // What the list opens with under the header, and the height it takes: the room its banner needs, or "Discoverable".
    pub(super) fn header_rows(&self, guild: &Guild, cx: &mut Context<Self>) -> (Vec<AnyElement>, f32) {
        let mut rows = Vec::new();
        let mut height = 0.;
        if guild.banner.is_some() {
            // The list starts 8px under the header, which the banner reaches past.
            let room = banner_height(self.channels_width) + BANNER_INSET + BANNER_GAP - crate::layout::HEADER_HEIGHT - LIST_PAD - row_gap();
            height += room + row_gap();
            rows.push(div().flex_none().h(px(room)).into_any_element());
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
        let (guild_id, on_art, white) = (guild.id.clone(), guild.banner.is_some(), gpui_kit::white());
        let invite = action("server-invite", Glyph::GroupPlus, "Invite to Server")
            .when(on_art, |b| b.scope(ui::ButtonScope::Themed { rest: gpui_kit::transparent_black(), hover: white.opacity(0.16), ink: white, ink_hover: white }))
            .on_click(cx.listener(move |this, _, window, cx| this.invite_to_server(guild_id.clone(), window, cx)));
        let name = server_name_button(guild.name.clone().into(), NameButton { mark: crate::profile::badges::server_mark(guild), open, on_art, star: false }, cx);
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
    fn a_banner_keeps_its_shape_until_the_column_is_wide() {
        assert_eq!([banner_height(176.), banner_height(256.), banner_height(400.)], [90., 135., BANNER]);
    }

    #[test]
    fn a_banner_closes_to_the_names_strip_and_no_further() {
        assert_eq!([banner_open(BANNER, 0.), banner_open(BANNER, 50.), banner_open(BANNER, 900.)], [BANNER, BANNER - 50., BANNER_CLOSED]);
        assert_eq!(banner_open(BANNER, -20.), BANNER + 20., "pulled past its top");
    }
}
