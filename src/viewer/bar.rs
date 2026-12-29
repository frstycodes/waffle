// What floats over the viewer's top edge: who posted the item and when, and what can be done with it.
use gpui_kit::{AnyElement, ClickEvent, Context, FontWeight, MouseButton, Pixels, Point, SharedString, Window, prelude::*, px};

use super::Viewer;
use crate::{
    Waffle,
    discord::{File, Media, MediaKind, Message},
    forward::Only,
    icons::Glyph,
    layout::TITLE_HEIGHT,
    menu::{Entry, item, submenu},
    palette,
    ui::{self, OnPress as _},
};

const BUTTON: f32 = 32.;
// The fade the bar sits on, so its marks read over a zoomed picture.
const SHADE: f32 = 140.;
const HEAD_WIDTH: f32 = 320.;

impl Viewer {
    pub(super) fn item(&self) -> Option<&Media> {
        self.items.get(self.index)
    }

    // The upload behind the item, which names it and gives its size.
    fn file(&self) -> Option<&File> {
        let (id, message) = (self.item()?.id.as_deref()?, self.posted.as_deref()?);
        std::iter::once(message).chain(message.forward.as_deref()).flat_map(|m| &m.media_files).find(|f| f.id == id)
    }
}

impl Waffle {
    pub(super) fn viewer_top(&self, viewer: &Viewer, cx: &mut Context<Self>) -> Vec<AnyElement> {
        // Each piece's own glass keeps it readable over a zoomed picture.
        let shade = (!ui::glass_on()).then(|| ui::edge_fade(true, SHADE, gpui_kit::black().opacity(0.6), 0.).into_any_element());
        let head = viewer.posted.as_ref().map(|message| self.viewer_head(message, cx));
        [shade, head, Some(self.viewer_tools(viewer, cx))].into_iter().flatten().collect()
    }

    fn viewer_head(&self, message: &Message, cx: &mut Context<Self>) -> AnyElement {
        let author = message.author.clone();
        let stamp = crate::chat::format_stamp(&message.timestamp);
        let ink = palette::stage::strong();
        let guild = message.guild_id.as_ref().or(self.guild_id.as_ref());
        // The viewer's ground is dark in both themes, so the role's dark-theme ink.
        let name_ink = self.role_color(guild, &author.id, None, true, cx).unwrap_or(ink);
        let who = author.clone();
        ui::pressable(ui::row().id("viewer-author"), 1.)
            .elastic()
            .when(ui::glass_on(), |head| ui::capsule(ui::glazed(head, ui::GlassVariant::Clear, cx), ui::RADIUS_LG).p_1p5().pr_3p5())
            .absolute()
            .top(px(TITLE_HEIGHT + 4.))
            .left_4()
            .max_w(px(HEAD_WIDTH))
            .gap_2p5()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(ui::Avatar::new(author.avatar.clone(), ui::AVATAR_XL))
            .child(
                ui::col()
                    .child(ui::line(self.member_name(&author, cx)).font_weight(FontWeight::MEDIUM).text_color(name_ink))
                    .child(crate::chat::dated(ui::line(stamp).id("viewer-time"), &message.timestamp).text_size(ui::TEXT_XS).text_color(ink.opacity(0.7))),
            )
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| this.open_profile(who.clone(), event.position(), cx)))
            .into_any_element()
    }

    fn viewer_tools(&self, viewer: &Viewer, cx: &mut Context<Self>) -> AnyElement {
        let tool = |id: &'static str, glyph: Glyph, tip: SharedString| ui::Button::new(id).variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::Square(BUTTON)).scope(ui::ButtonScope::on_clear_glass(ui::ButtonScope::Stage)).icon(glyph).tooltip_text(tip);
        let picture = viewer.item().is_some_and(|m| matches!(m.kind, MediaKind::Image));
        let zoomed = viewer.zoom.read(cx).zoomed();
        let (glyph, tip) = if zoomed { (Glyph::Minus, "Zoom Out") } else { (Glyph::Plus, "Zoom In") };
        let forwards = viewer.posted.as_deref().is_some_and(|m| self.can_forward(m));
        let is_video = viewer.item().is_some_and(|m| matches!(m.kind, MediaKind::Video { .. }));
        let saves = viewer.posted.as_deref().is_none_or(|m| self.can_save_media(&m.channel_id));
        ui::springy(ui::row())
            .absolute()
            .top(px(TITLE_HEIGHT + 8.))
            .right_4()
            .map(|bar| match ui::glass_on() {
                true => ui::capsule(ui::glazed(bar, ui::GlassVariant::Clear, cx), ui::RADIUS_LG).p_1().gap_0p5(),
                false => bar.gap_2(),
            })
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .when(picture, |row| row.child(tool("viewer-zoom", glyph, tip.into()).on_click(cx.listener(|this, _, window, cx| this.zoom_viewer(window, cx)))))
            .when(forwards, |row| row.child(tool("viewer-forward", Glyph::Forward, "Forward".into()).on_click(cx.listener(|this, _, window, cx| this.forward_viewed(window, cx)))))
            .when(saves, |row| row.child(tool("viewer-save", Glyph::Download, if is_video { "Save Video" } else { "Save Image" }.into()).on_click(cx.listener(|this, _, _, cx| this.save_viewed(cx)))))
            .when(saves, |row| row.child(tool("viewer-open", Glyph::Open, "Open in Browser".into()).on_click(cx.listener(|this, _, _, cx| {
                if let Some(item) = this.viewer.as_ref().and_then(Viewer::item) {
                    crate::link_preview::open_web(&item.url, cx);
                }
            }))))
            .child(tool("viewer-more", Glyph::More, "More".into()).on_press(cx.listener(|this, event: &ClickEvent, _, cx| this.open_viewer_menu(event.position(), false, cx))))
            .child(tool("viewer-close", Glyph::X, "Close".into()).on_click(cx.listener(|this, _, _, cx| this.close_viewer(cx))))
            .into_any_element()
    }

    pub(crate) fn zoom_viewer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(zoom) = self.viewer.as_ref().map(|v| v.zoom.clone()) else { return };
        // After this update: the stage tells the app it changed.
        window.defer(cx, move |window, cx| zoom.update(cx, |zoom, cx| zoom.toggle(None, window, cx)));
    }

    fn save_viewed(&mut self, cx: &mut Context<Self>) {
        let Some(viewer) = &self.viewer else { return };
        let Some(item) = viewer.item().cloned() else { return };
        let name = viewer.file().map(|f| f.name.clone());
        self.save_media(&item, name, cx);
    }

    // The item alone, not the rest of its message.
    fn forward_viewed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(viewer) = &self.viewer else { return };
        let (Some(item), Some(message)) = (viewer.item().cloned(), viewer.posted.clone()) else { return };
        self.close_viewer(cx);
        self.open_forward_only((*message).clone(), Only::item(&message, &item.url), window, cx);
    }

    // The toolbar's More, or everything when the picture itself is right-clicked.
    pub(crate) fn open_viewer_menu(&mut self, at: Point<Pixels>, all: bool, cx: &mut Context<Self>) {
        let entries = self.viewer_menu(all);
        self.open_menu(at, entries, cx);
    }

    fn viewer_menu(&self, all: bool) -> Vec<Entry> {
        let Some(viewer) = &self.viewer else { return Vec::new() };
        let Some(media) = viewer.item().cloned() else { return Vec::new() };
        if viewer.posted.as_deref().is_some_and(|m| !self.can_save_media(&m.channel_id)) {
            return vec![submenu("View Details", details(&media, viewer.file())).icon(Glyph::Info).entry()];
        }
        let mut out = Vec::new();
        if matches!(media.kind, MediaKind::Image | MediaKind::Gif { .. }) {
            let url = media.url.clone();
            out.push(item("Copy Image", move |this, _, cx| this.copy_image(url.clone(), cx)).icon(Glyph::Copy).entry());
        }
        let url = media.url.clone();
        out.push(copies("Copy Media Link", url, "Link Copied!").icon(Glyph::Link).entry());
        if all {
            out.push(item("Save", |this, _, cx| this.save_viewed(cx)).icon(Glyph::Download).entry());
            if viewer.posted.as_deref().is_some_and(|m| self.can_forward(m)) {
                out.push(item("Forward", |this, window, cx| this.forward_viewed(window, cx)).icon(Glyph::Forward).entry());
            }
            let url = media.url.clone();
            out.push(item("Open in Browser", move |_, _, cx| crate::link_preview::open_web(&url, cx)).icon(Glyph::Open).entry());
        }
        out.push(submenu("View Details", details(&media, viewer.file())).icon(Glyph::Info).entry());
        if let Some(id) = media.id.clone().filter(|_| self.developer_mode) {
            out.push(Entry::Separator);
            out.push(copies("Copy Attachment ID", id, COPIED).icon(Glyph::Id).entry());
        }
        out
    }
}

const COPIED: &str = "Copied to clipboard.";

fn copies(label: impl Into<SharedString>, text: String, toast: &'static str) -> crate::menu::Item {
    item(label, move |this, _, cx| {
        this.copy_text(text.clone(), cx);
        this.show_toast(toast, cx);
    })
}

// Each fact copies itself on a click.
fn details(media: &Media, file: Option<&File>) -> Vec<Entry> {
    let name = file.map_or_else(|| crate::message_menu::file_name(&media.url), |f| f.name.clone());
    let size = dimensions(media, file.map(|f| f.size));
    let alt = media.description.clone().filter(|alt| !alt.is_empty());
    let rows = [("Filename", Some(name)), ("Size", Some(size)), ("Description (Alt Text)", alt)];
    rows.into_iter().filter_map(|(label, value)| value.map(|v| copies(v.clone(), v, COPIED).hint(label).entry())).collect()
}

// "1920x1080 (2.4 MB)"
fn dimensions(media: &Media, bytes: Option<u64>) -> String {
    let shape = format!("{}x{}", media.width.round(), media.height.round());
    match bytes.filter(|b| *b > 0) {
        Some(bytes) => format!("{shape} ({})", crate::chat::format_size(bytes)),
        None => shape,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn details_read_the_shape_and_size() {
        let media = Media { width: 1920., height: 1080., ..Default::default() };
        assert_eq!(dimensions(&media, None), "1920x1080");
        assert!(dimensions(&media, Some(2_500_000)).starts_with("1920x1080 ("));
    }
}
