// Stickers (media.html#stickers): drawn bare at 160px in chat, picked from the Stickers tab of the GIF
// picker (recently used, each server's, then Discord's own packs), sent on click as a message of their own.
use gpui_kit::{
    AnyElement, App, Context, Div, Entity, FontWeight, Hsla, ObjectFit, ScrollHandle, SharedString, StyledImage, Window,
    component::{
        input::{InputEvent, InputState as SearchState},
    },
    div, img,
    prelude::*,
    px, relative,
};

use crate::ui::Icon;
use crate::{
    Waffle,
    discord::{Message, SendState, Sticker, perm},
    icons::Glyph,
    lottie::Lottie,
    overlays::grid_nav::{GridCursor, grid_keys, reveal, step},
    palette,
    ui::{self, RADIUS_LG, RADIUS_MD, RADIUS_SM, RADIUS_XS, Squircle},
};

mod sections;

// A sticker tile's height, how many stand in a row, and the space under each pack's last row.
const TILE_HEIGHT: f32 = 84.;
const COLUMNS: usize = 4;
const PACK_FOOT: f32 = 4.;
// The preview foot's least height.
const FOOT_HEIGHT: f32 = 60.;
// The dashed empty-slot edge.
const DASH_WIDTH: f32 = 1.5;

const IN_CHAT: f32 = 160.;
// Fetched at twice the drawn size so they stay sharp on Retina.
const FETCH: u32 = 320;
// The picker's cells are half that; animated stickers run near 1 MB at 320.
const FETCH_SMALL: u32 = 160;
const RECENT: usize = 8;

// Discord's "Play sticker animations" (`animate_stickers`: 0 always, 1 on interaction, 2 never). Reduced
// motion overrides it to on interaction, whatever it was (docs/discord-settings-re.md).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum StickerMotion {
    Always,
    OnHover,
    Never,
}

impl StickerMotion {
    pub(crate) fn of(setting: u8, reduce_motion: bool) -> Self {
        match setting {
            _ if reduce_motion => Self::OnHover,
            0 => Self::Always,
            2 => Self::Never,
            _ => Self::OnHover,
        }
    }

    pub(crate) fn plays(self, hovered: bool) -> bool {
        match self {
            Self::Always => true,
            Self::OnHover => hovered,
            Self::Never => false,
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq)]
pub(crate) enum PickerTab {
    #[default]
    Gifs,
    Stickers,
}

struct Section {
    lead: Lead,
    name: SharedString,
    stickers: Vec<Sticker>,
    // Another server's stickers without Nitro: shown, not sendable.
    locked: bool,
    // What its fold is kept under; None for one that doesn't fold.
    key: Option<String>,
    folded: bool,
}

// How faint a locked sticker sits in the grid: readable, plainly not for picking.
const LOCKED_DIM: f32 = 0.55;

// Why a locked sticker can't go out, in Discord's words.
const LOCKED_REASON: &str = "This sticker is from one of your servers. Get Nitro to use it everywhere.";
const BARRED_REASON: &str = "External stickers are disabled in this channel.";

enum Lead {
    Recent,
    Favorites,
    Server { icon: Option<String>, name: String },
    // Discord's own packs: their first sticker stands for them.
    Pack(Sticker),
}

impl Lead {
    fn render(&self, size: f32, motion: StickerMotion, cx: &App) -> AnyElement {
        match self {
            Lead::Favorites => Icon::new(Glyph::Star).size(px(size * 0.75)).into_any_element(),
            Lead::Recent => Icon::new(Glyph::Recent).size(px(size * 0.75)).into_any_element(),
            Lead::Server { icon, name } => ui::server_tile(icon.as_deref(), name, size, cx),
            Lead::Pack(cover) => picture(cover, size, motion.plays(false)),
        }
    }
}

impl Waffle {
    pub(crate) fn open_stickers(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.gif_picker.is_none() {
            self.open_gifs(window, cx);
        }
        self.set_picker_tab(PickerTab::Stickers, window, cx);
    }

    pub(crate) fn set_picker_tab(&mut self, tab: PickerTab, window: &mut Window, cx: &mut Context<Self>) {
        self.picker_tab = tab;
        let search = match tab {
            PickerTab::Gifs => &self.gif_search,
            PickerTab::Stickers => &self.sticker_search,
        };
        search.update(cx, |state, cx| state.focus(window, cx));
        if tab == PickerTab::Stickers && self.sticker_packs.as_ref().is_none_or(|packs| packs.is_err()) {
            self.fetch_sticker_packs(cx);
        }
        cx.notify(); // lint-allow(global-notify): the sticker picker is drawn by the root's overlays, over every column
    }

    /// Discord's packs, asked for when they aren't here yet.
    pub(crate) fn want_sticker_packs(&mut self, cx: &mut Context<Self>) {
        if self.sticker_packs.is_none() {
            self.fetch_sticker_packs(cx);
        }
    }

    fn fetch_sticker_packs(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        self.sticker_packs = None;
        cx.spawn(async move |this, cx| {
            let result = client.sticker_packs().await;
            this.update(cx, |this, cx| {
                this.sticker_packs = Some(result.map_err(Into::into));
                cx.notify(); // lint-allow(global-notify): the sticker picker is drawn by the root's overlays, over every column
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): one fetch: ends when the request returns, or when Waffle is dropped
    }

    pub(crate) fn on_sticker_search(&mut self, _: &Entity<SearchState>, event: &InputEvent, _: &mut Window, cx: &mut Context<Self>) {
        if let InputEvent::Change = event {
            cx.notify(); // lint-allow(global-notify): the sticker picker is drawn by the root's overlays, over every column
        }
    }

    /// Sends a sticker on its own, shown at once and settled when Discord answers.
    pub(crate) fn send_sticker(&mut self, sticker: Sticker, cx: &mut Context<Self>) {
        if self.sticker_for_post(&sticker, cx) {
            return;
        }
        let first = sticker.clone();
        if self.make_thread_first(true, move |this, cx| this.send_sticker(first, cx), cx) {
            return;
        }
        let (Some(client), Some(channel), Some(me)) = (self.client.clone(), self.compose_channel().cloned(), self.me.clone()) else { return };
        self.gif_picker = None;
        self.update_prefs(cx, |p| p.record_sticker(&sticker));
        let nonce = crate::nonce();
        let reply = self.replying.take();
        let ping = self.reply_ping;
        let pending = Message {
            id: format!("pending-{nonce}"),
            channel_id: channel.id.clone(),
            guild_id: self.guild_id.clone(),
            author: me,
            timestamp: chrono::Utc::now().to_rfc3339(),
            reply_to: reply.as_ref().map(|r| r.id.clone()),
            reply: reply.clone().map(Box::new),
            nonce: Some(nonce.clone()),
            state: SendState::Sending,
            stickers: vec![sticker.clone()],
            quiet_reply: !ping,
            ..Default::default()
        };
        self.push_local(pending, cx);
        cx.spawn(async move |this, cx| {
            let result = client.send_sticker(&channel.id, &sticker.id, &nonce, reply.as_ref().map(|r| r.id.as_str()), ping).await;
            this.update(cx, |this, cx| this.settle(&channel.id, &nonce, result, cx)).ok();
        })
        .detach(); // lint-allow(detached-task): one send: ends when the request returns, or when Waffle is dropped
    }

    /// Whether a sticker can go out in the open chat: this server's and Discord's own packs always, another server's
    /// with Nitro where it's allowed.
    pub(crate) fn sticker_usable_here(&self) -> impl Fn(&Sticker) -> bool + use<> {
        let away = self.my_account.premium && self.external_allowed(perm::USE_EXTERNAL_STICKERS);
        let here = self.guild_id.as_ref();
        let others = self.guilds.iter().filter(|g| !away && Some(&g.id) != here).flat_map(|g| g.stickers.iter().map(|s| s.id.clone()));
        let barred: std::collections::HashSet<String> = others.collect();
        move |sticker| !barred.contains(&sticker.id)
    }

    // Recently used (before you search), this server's, your other servers' (locked without Nitro, as Discord
    // shows them), then Discord's packs; a search keeps the stickers whose name or tags match.
    fn sticker_sections(&self, query: &str) -> Vec<Section> {
        let query = query.trim();
        let mut sections = Vec::new();
        if query.is_empty() {
            let ready = self.sticker_usable_here();
            let favorites: Vec<_> = self.favorite_stickers().into_iter().filter(|s| ready(s)).collect();
            if !favorites.is_empty() {
                sections.push(Section { lead: Lead::Favorites, name: "Favorites".into(), stickers: favorites, locked: false, key: Some("favorites".into()), folded: false });
            }
            let recent: Vec<_> = self.prefs.frequent_stickers(RECENT).into_iter().filter(|s| ready(s)).collect();
            if !recent.is_empty() {
                sections.push(Section { lead: Lead::Recent, name: "Recently used".into(), stickers: recent, locked: false, key: Some("recent".into()), folded: false });
            }
        }
        let here = self.guild_id.as_deref();
        let away = self.my_account.premium && self.external_allowed(perm::USE_EXTERNAL_STICKERS);
        let usable = |id: &str| Some(id) == here || away;
        let mut guilds: Vec<_> = self.guilds.iter().filter(|g| !g.stickers.is_empty() || (query.is_empty() && Some(g.id.as_str()) == here)).collect();
        guilds.sort_by_key(|g| (!usable(&g.id), Some(g.id.as_str()) != here));
        for guild in guilds {
            sections.push(Section { lead: Lead::Server { icon: guild.icon.clone(), name: guild.name.clone() }, name: guild.name.clone().into(), stickers: guild.stickers.clone(), locked: !usable(&guild.id), key: Some(guild.id.clone()), folded: false });
        }
        for pack in self.sticker_packs.iter().flatten().flatten() {
            sections.push(Section { lead: Lead::Pack(pack.stickers[0].clone()), name: pack.name.clone().into(), stickers: pack.stickers.clone(), locked: false, key: Some(pack.name.clone()), folded: false });
        }
        for section in &mut sections {
            section.stickers.retain(|s| query.is_empty() || s.matches(query));
            if let (Lead::Pack(_), Some(first)) = (&section.lead, section.stickers.first()) {
                section.lead = Lead::Pack(first.clone());
            }
        }
        // This server's own stays when it has none: it says so.
        sections.retain(|s| !s.stickers.is_empty() || (query.is_empty() && s.key.as_deref() == here));
        // A search looks inside folded ones.
        for section in sections.iter_mut().filter(|_| query.is_empty()) {
            section.folded = section.key.as_ref().is_some_and(|key| self.prefs.extras.folded_stickers.contains(key));
        }
        sections
    }

    // The Stickers tab: search, then a rail of packs beside the grid, and the hovered sticker named at the foot.
    pub(crate) fn sticker_tab(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let query = self.sticker_search.read(cx).value().to_string();
        let mut sections = self.sticker_sections(&query);
        sections.iter_mut().filter(|s| s.folded).for_each(|s| s.stickers.clear());
        let scroll = window.use_keyed_state("sticker-scroll", cx, |_, _| ScrollHandle::new()).read(cx).clone();
        let cursor = window.use_keyed_state("sticker-cursor", cx, |_, _| GridCursor::default());
        let sizes: Vec<usize> = sections.iter().map(|s| s.stickers.len()).collect();
        let at = cursor.update(cx, |cursor, _| cursor.settle(query.trim(), &sizes));
        let motion = self.media_prefs().stickers;
        // The foot names the picked sticker, or the first while none is.
        let (shown, first) = at.unwrap_or_default();
        let preview = sections.get(shown).and_then(|s| Some((s.stickers.get(first)?.clone(), s.name.clone())));
        let preview_locked = sections.get(shown).is_some_and(|s| s.locked);
        let cells: Vec<(bool, Vec<Sticker>)> = sections.iter().map(|s| (s.locked, s.stickers.clone())).collect();
        let keys = sticker_keys(sizes, cells, cursor.clone(), scroll.clone());
        let head = div().p_2p5().child(ui::InputGroup::search("sticker-search", &self.sticker_search, cx));
        let loading = self.sticker_packs.is_none() && sections.is_empty();
        let body: AnyElement = match (&self.sticker_packs, sections.is_empty()) {
            _ if loading => div().flex_1().p_4().child(ui::Skeleton::tiles("sticker-wait", 12, TILE_HEIGHT)).into_any_element(),
            (Some(Err(error)), true) => note(error.clone(), cx),
            (_, true) if !query.trim().is_empty() => note("No stickers match your search", cx),
            (_, true) => note("No stickers yet", cx),
            _ => ui::row().items_stretch().flex_1().min_h_0().child(self.sticker_rail(&sections, &scroll, motion, cx)).child(sticker_grid(sections, &scroll, at, &cursor, motion, self.manages_stickers(), cx)).into_any_element(),
        };
        let content = ui::col().flex_1().min_h_0().w_full().child(head).child(body).child(sticker_foot(preview, preview_locked.then_some(if self.my_account.premium { BARRED_REASON } else { LOCKED_REASON }), motion, cx));
        vec![grid_keys(content, keys, cx).into_any_element()]
    }

    fn sticker_rail(&self, sections: &[Section], scroll: &ScrollHandle, motion: StickerMotion, cx: &mut Context<Self>) -> impl IntoElement {
        let in_view = scroll.top_item();
        let rail = ui::col()
            .px_1p5()
            .pb_1p5()
            .items_center()
            .gap_0p5()
            .children(sections.iter().enumerate().flat_map(|(i, section)| {
                let scroll = scroll.clone();
                // A line sets Discord's packs apart from yours.
                let first_pack = matches!(section.lead, Lead::Pack(_)) && i > 0 && !matches!(sections[i - 1].lead, Lead::Pack(_));
                let line = first_pack.then(|| div().py_1().flex_none().child(ui::Separator::new().w_full().w_5()).into_any_element());
                let tab = ui::Card::interactive(("sticker-pack", i), cx)
                    .toggled(i == in_view, cx)
                    .size_9()
                    .p_0()
                    .squircle(RADIUS_SM)
                    .child(section.lead.render(24., motion, cx))
                    .tooltip({
                        let name = section.name.clone();
                        move |window, cx| ui::Tooltip::new(name.clone()).build(window, cx)
                    })
                    .on_click(cx.listener(move |_, _, _, cx| {
                        scroll.scroll_to_top_of_item(i);
                        cx.notify(); // lint-allow(global-notify): the sticker picker is drawn by the root's overlays, over every column
                    }));
                line.into_iter().chain([tab.into_any_element()])
            }));
        ui::ScrollArea::fading("sticker-rail", rail, ui::theme::popover(cx)).w_12().flex_none().border_r_1().border_color(palette::line(cx))
    }
}

fn sticker_grid(sections: Vec<Section>, scroll: &ScrollHandle, at: Option<(usize, usize)>, cursor: &Entity<GridCursor>, motion: StickerMotion, manages: bool, cx: &mut Context<Waffle>) -> impl IntoElement {
    // lint-allow(unvirtualized-list): Discord's packs and yours, a few dozen stickers each, a few hundred cells at most
    let fill = ui::theme::popover(cx);
    let grid = div()
        .id("sticker-scroll")
        .flex_1()
        .px_2()
        .pb_2()
        .children(sections.into_iter().enumerate().map(|(place, section)| {
            let mut cells = Vec::with_capacity(section.stickers.len());
            for (i, sticker) in section.stickers.iter().enumerate() {
                cells.push(sticker_cell(sticker, (place, i), section.locked, at == Some((place, i)), cursor, motion, cx));
            }
            ui::col()
                .pb(px(PACK_FOOT))
                .child(sections::head(place, section.lead.render(16., motion, cx), section.name.clone(), section.key.clone(), section.folded, cx))
                .children((section.stickers.is_empty() && !section.folded).then(|| sections::waiting(manages, cx)))
                .child(ui::row().items_stretch().flex_wrap().children(cells))
        }));
    ui::ScrollArea::faded(grid, scroll, fill).flex_1().h_full()
}

// Four to a row; animated ones carry a small play mark (the design's answer to "nothing says it moves"), and a locked
// sticker a lock in its place.
fn sticker_cell(sticker: &Sticker, place: (usize, usize), locked: bool, on: bool, cursor: &Entity<GridCursor>, motion: StickerMotion, cx: &mut Context<Waffle>) -> AnyElement {
    let plays = motion.plays(on);
    let (picked, asked, cursor) = (sticker.clone(), sticker.clone(), cursor.clone());
    let glyph = if locked { Some(Glyph::HashtagLock) } else { sticker.animated().then_some(Glyph::Play) };
    let mark = glyph.map(|glyph| {
        // lint-allow(custom-mark): ui::badged hangs a mark past a tile's corner; this play mark sits 4px inside the cell's
        ui::row()
            .absolute()
            .right_1()
            .bottom_1()
            .size_5()
            .squircle(RADIUS_XS)
            .justify_center()
            .bg(palette::surface(palette::Level::Overlay, cx))
            .border_1()
            .border_color(palette::line(cx))
            .text_color(palette::muted(cx))
            .child(Icon::new(glyph).size(ui::ICON_XS))
    });
    ui::pressable(div().id(SharedString::from(format!("sticker-{}-{}", place.0, place.1))), 0.95)
        .relative()
        .w(relative(1. / COLUMNS as f32))
        .h(px(TILE_HEIGHT))
        .p_2()
        .squircle(RADIUS_MD)
        .when(on, |cell| cell.bg(palette::selected(cx)))
        .when(!locked, |cell| cell.cursor_pointer().hover(|s| s.bg(palette::selected(cx))))
        .when(locked, |cell| cell.opacity(LOCKED_DIM))
        .child(picture(sticker, 68., plays))
        .children(mark)
        .on_hover(cx.listener(move |this, on: &bool, window, cx| {
            // Rows sliding under a still pointer as the arrows scroll them don't take the pick.
            if *on && !window.last_input_was_keyboard() && cursor.update(cx, |cursor, _| cursor.pick(place)) {
                this.redraw_overlays(cx);
            }
        }))
        .on_mouse_down(gpui_kit::MouseButton::Right, cx.listener(move |this, e: &gpui_kit::MouseDownEvent, _, cx| {
            let entries = this.sticker_entries(&asked);
            this.open_menu(e.position, entries, cx);
        }))
        .on_click(cx.listener(move |this, e: &gpui_kit::ClickEvent, _, cx| {
            if e.modifiers().alt {
                this.toggle_favorite(crate::expression_favorites::Favorite::Sticker(picked.id.clone()), cx);
            } else if !locked {
                this.pick_sticker(picked.clone(), cx);
            }
        }))
        .into_any_element()
}

// The arrows move the picked sticker while the search field keeps the keyboard; Enter picks it.
fn sticker_keys(sizes: Vec<usize>, cells: Vec<(bool, Vec<Sticker>)>, cursor: Entity<GridCursor>, scroll: ScrollHandle) -> impl Fn(&mut Waffle, &str, bool, &mut Window, &mut Context<Waffle>) -> bool + 'static {
    move |this, key, _, _, cx| {
        let at = cursor.read(cx).at();
        if key == "enter" {
            let Some((locked, sticker)) = at.and_then(|(section, cell)| cells.get(section).and_then(|(locked, stickers)| Some((*locked, stickers.get(cell)?)))) else { return false };
            if !locked {
                this.pick_sticker(sticker.clone(), cx);
            }
            return true;
        }
        let Some((section, cell)) = step(&sizes, COLUMNS, at, key) else { return false };
        if let Some(pack) = scroll.bounds_for_item(section) {
            let (row, rows) = (cell / COLUMNS, sizes[section].div_ceil(COLUMNS));
            let bottom = pack.bottom() - px(PACK_FOOT + (rows - row - 1) as f32 * TILE_HEIGHT);
            // A pack's first row brings its name along.
            reveal(&scroll, if row == 0 { pack.top() } else { bottom - px(TILE_HEIGHT) }, bottom);
        }
        if cursor.update(cx, |cursor, _| cursor.pick((section, cell))) {
            this.redraw_overlays(cx);
        }
        true
    }
}

fn sticker_foot(preview: Option<(Sticker, SharedString)>, locked: Option<&'static str>, motion: StickerMotion, cx: &App) -> Div {
    ui::row()
        .min_h(px(FOOT_HEIGHT))
        .flex_none()
        .py_1p5()
        .px_3()
        .gap_2p5()
        .border_t_1()
        .border_color(palette::line(cx))
        .children(preview.map(|(sticker, pack)| {
            let detail = if sticker.animated() { format!("{pack} · Animated") } else { pack.to_string() };
            ui::row()
                .gap_2p5()
                .child(div().size_11().flex_none().child(picture(&sticker, 44., motion.plays(true))))
                .child(
                    ui::col()
                        .min_w_0()
                        .child(ui::line(format!(":{}:", sticker.name)).font_weight(FontWeight::SEMIBOLD).text_color(palette::strong(cx)))
                        .child(ui::line(detail).text_size(ui::TEXT_XS).text_color(palette::muted(cx)))
                        .children(locked.map(|why| div().text_size(ui::TEXT_XS).text_color(palette::muted(cx)).child(why))),
                )
        }))
}

fn note(text: impl Into<SharedString>, cx: &App) -> AnyElement {
    div().flex_1().p_4().text_color(palette::muted(cx)).child(text.into()).into_any_element()
}

// The sticker's picture at `size`, contained, still unless `animate`; one that fails to load shows the
// sticker mark instead.
pub(crate) fn picture(sticker: &Sticker, size: f32, animate: bool) -> AnyElement {
    if let Some(url) = sticker.lottie() {
        return Lottie::new(url, size, move |_| stand_in(size)).moving(animate).into_any_element();
    }
    let Some(url) = sticker.url(FETCH_SMALL) else { return stand_in(size) };
    let image = img(url).size(px(size)).object_fit(ObjectFit::Contain).with_fallback(move || stand_in(size));
    ui::row().size(px(size)).justify_center().child(crate::chat::moving(image, animate)).into_any_element()
}

fn stand_in(size: f32) -> AnyElement {
    ui::row().size(px(size)).flex_none().justify_center().child(Icon::new(Glyph::Sticker).size(px(size * 0.45))).into_any_element()
}

/// A sticker in a message: bare at 160px, still unless `animate`. One that can't be drawn keeps its name
/// in a dashed outline.
pub(crate) fn in_chat(sticker: &Sticker, animate: bool, cx: &App) -> AnyElement {
    let name = sticker.name.clone();
    let picture: AnyElement = match (sticker.lottie(), sticker.url(FETCH)) {
        (Some(url), _) => Lottie::new(url, IN_CHAT, move |cx| missing(&name, Inks::of(cx))).moving(animate).live().into_any_element(),
        (None, Some(url)) => {
            let inks = Inks::of(cx);
            crate::chat::moving(img(url).size_full().object_fit(ObjectFit::Contain).with_fallback(move || missing(&name, inks)), animate)
        }
        (None, None) => missing(&name, Inks::of(cx)),
    };
    div().pt(px(crate::chat::ACCESSORY_GAP)).flex_none().child(div().size(px(IN_CHAT)).flex_none().child(picture)).into_any_element()
}

#[derive(Clone, Copy)]
struct Inks {
    line: Hsla,
    text: Hsla,
    icon: Hsla,
}

impl Inks {
    fn of(cx: &App) -> Self {
        Self { line: palette::line_strong(cx), text: palette::muted(cx), icon: palette::faint(cx) }
    }
}

fn missing(name: &str, inks: Inks) -> AnyElement {
    ui::col()
        .size(px(IN_CHAT))
        .p_3()
        .items_center()
        .justify_center()
        .gap_1()
        .squircle(RADIUS_LG)
        .border(px(DASH_WIDTH))
        .border_dashed()
        .border_color(inks.line)
        .text_size(ui::TEXT_XS)
        .text_color(inks.text)
        .child(div().text_color(inks.icon).child(Icon::new(Glyph::Sticker).size_7()))
        .child(div().text_center().child(format!("Couldn't load {name}")))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::StickerMotion;

    #[test]
    fn reduced_motion_overrides_sticker_animation_to_on_interaction() {
        assert_eq!([0, 1, 2].map(|v| StickerMotion::of(v, false)), [StickerMotion::Always, StickerMotion::OnHover, StickerMotion::Never]);
        assert_eq!([0, 1, 2].map(|v| StickerMotion::of(v, true)), [StickerMotion::OnHover; 3]);
        assert!(StickerMotion::OnHover.plays(true) && !StickerMotion::OnHover.plays(false) && !StickerMotion::Never.plays(true));
    }
}
