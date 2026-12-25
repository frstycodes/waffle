// What a message's `waffle://` links draw as inside its text: mentions, channels, messages, server pages, commands,
// times, emoji and spoilers (`wire.rs` writes the links).
use std::sync::Arc;

use super::{markdown::MENTION_PAD, *};
use crate::{discord::SoundboardSound, ui::Icon};

pub(super) const SPOILER_SHUT: &str = "waffle://spoiler/shut/";
pub(super) const SPOILER_OPEN: &str = "waffle://spoiler/open/";

// The emoji in an emoji's tooltip.
const TIP_EMOJI: f32 = 48.;

pub(super) struct Pills {
    this: WeakEntity<Waffle>,
    role_inks: Arc<HashMap<String, Hsla>>,
    marks: Arc<HashMap<String, wire::ChannelMark>>,
    animate: bool,
    fill: Hsla,
    hover: Hsla,
    ink: Hsla,
    sounds: Arc<HashMap<String, SoundboardSound>>,
}

#[derive(Clone)]
struct Pill {
    url: SharedString,
    label: String,
}

impl Pills {
    pub(super) fn new(ctx: &RowContext) -> Self {
        Self { this: ctx.this.clone(), role_inks: ctx.role_inks.clone(), marks: ctx.channel_marks.clone(), animate: ctx.media.emoji, fill: ctx.mention_fill, hover: ctx.mention_hover, ink: ctx.mention_ink, sounds: ctx.sounds.clone() }
    }

    fn mention(&self, pill: &Pill) -> AnyElement {
        let url = pill.url.as_ref();
        // Discord tints a role mention with the role's colour (not verified: the fill's alpha; 10% here, 20% on hover).
        let role = url.strip_prefix("waffle://role/").and_then(|id| self.role_inks.get(id)).copied();
        let (fill, ink, hover) = role.map_or((self.fill, self.ink, self.hover), |ink| (ink.opacity(0.1), ink, ink.opacity(0.2)));
        let bounds = Rc::new(Cell::new(None));
        let measured = bounds.clone();
        // A channel leads with its own glyph, in the place of the "#" its text keeps for copying.
        let channel = url.strip_prefix("waffle://channel/").or_else(|| url.strip_prefix("waffle://message/")?.split('/').nth(1));
        let glyph = match channel {
            Some(id) => Some(self.marks.get(id).map_or(Glyph::Hashtag, |m| m.glyph)),
            None => url.strip_prefix("waffle://page/").and_then(wire::Page::parse).map(wire::Page::glyph),
        };
        let label = if channel.is_some() { pill.label.trim_start_matches('#').to_owned() } else { pill.label.clone() };
        let badge = match glyph {
            Some(glyph) => led_by(glyph, label.into(), fill, ink),
            None => mention_badge(label.into(), fill, ink),
        };
        // Only what the menu knows: a member, a role, a channel (a message's too).
        let has_menu = ["user/", "role/", "channel/", "message/"].iter().any(|kind| url["waffle://".len()..].starts_with(kind));
        let (this, menu_this, target, menu) = (self.this.clone(), self.this.clone(), pill.url.clone(), pill.url.clone());
        let mention = badge
            .id("pill")
            .relative()
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .child(gpui_kit::canvas(move |b, _, _| measured.set(Some(b)), |_, _, _, _| {}).absolute().size_full())
            .when(has_menu, |badge| {
                badge.on_mouse_down(gpui_kit::MouseButton::Right, move |event, _, cx| {
                    cx.stop_propagation();
                    menu_this.update(cx, |this, cx| this.open_mention_menu(&menu, event.position, cx)).ok();
                })
            })
            .on_click(move |event, window, cx| {
                cx.stop_propagation();
                let beside = bounds.get().map_or(event.position(), crate::role_popout::beside);
                this.update(cx, |this, cx| this.open_mention(&target, event.position(), beside, window, cx)).ok();
            });
        ui::pressable(mention, 1.).into_any_element()
    }

    // `<sound:…>`: its emoji and name, heard on a click at the Soundmoji volume.
    fn sound(&self, guild: &str, id: &str, cx: &App) -> impl IntoElement + use<> {
        let sound = self.sounds.get(id).cloned().unwrap_or_else(|| SoundboardSound { id: id.to_owned(), name: "Soundmoji".into(), guild_id: guild.to_owned(), volume: 1., emoji: None, available: true });
        let name = match sound.emoji.as_ref().filter(|e| e.id.is_none()) {
            Some(emoji) => format!("{} {}", emoji.name, clipped(&sound.name)),
            None => clipped(&sound.name),
        };
        let (this, hover) = (self.this.clone(), palette::hover(cx));
        let chip = led_by(Glyph::VolumeHigh, name.into(), palette::selected(cx), palette::strong(cx));
        ui::pressable(chip.id("sound"), 1.).cursor_pointer().hover(move |s| s.bg(hover)).on_click(move |_, _, cx| {
            cx.stop_propagation();
            this.update(cx, |this, cx| this.play_soundmoji(&sound, cx)).ok();
        })
    }

    // A link to an attachment, by its file name.
    fn file(&self, link: String, name: String, cx: &App) -> impl IntoElement + use<> {
        let (this, open) = (self.this.clone(), link.clone());
        let (menu_this, hover) = (self.this.clone(), palette::hover(cx));
        let chip = led_by(Glyph::File, clipped(&name).into(), palette::selected(cx), palette::link(cx));
        ui::pressable(chip.id("file"), 1.)
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .tooltip(ui::Tooltip::text(name))
            .on_mouse_down(gpui_kit::MouseButton::Right, move |_, _, cx| {
                menu_this.update(cx, |this, cx| this.point_at(crate::message_menu::Pointed::Link(link.clone()), cx)).ok();
            })
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                this.update(cx, |this, cx| this.open_file_link(open.clone(), cx)).ok();
            })
    }
}

impl MarkdownPlugin for Pills {
    fn name(&self) -> &str {
        "mention"
    }

    fn parse(&self, node: &markdown_ast::Node, _: &MarkdownParseContext<'_>) -> Option<MarkdownNode> {
        let markdown_ast::Node::Link(link) = node else { return None };
        if !link.url.starts_with("waffle://") {
            return None;
        }
        let label = node.to_string();
        Some(MarkdownNode::new("mention", Pill { url: link.url.clone().into(), label: label.clone() }).text(label))
    }

    fn render_inline(&self, node: &MarkdownNode, _: &InlineRenderContext, window: &mut Window, cx: &mut App) -> Option<InlineElement> {
        let pill = node.data::<Pill>()?;
        let url = pill.url.as_ref();
        if let Some(key) = url.strip_prefix(SPOILER_SHUT) {
            return Some(InlineElement::new(shut_spoiler(pill.label.clone().into(), key.to_owned(), self.this.clone(), window.current_view(), cx)));
        }
        if url.starts_with(SPOILER_OPEN) {
            // lint-allow(custom-badge): ui::Badge is a 20px block, and an opened spoiler's shade must run inside a line of text at its size
            return Some(InlineElement::new(div().px(px(MENTION_PAD)).rounded_sm().bg(palette::selected(cx)).child(pill.label.clone())));
        }
        if url == found::FOUND {
            // lint-allow(custom-badge): ui::Badge is a 20px block, and a found word must run inside a line of text at its size
            return Some(InlineElement::new(div().rounded_sm().bg(self.hover).child(pill.label.clone())));
        }
        if let Some(link) = url.strip_prefix(file_chip::FILE) {
            return Some(InlineElement::new(self.file(link.to_owned(), pill.label.clone(), cx)));
        }
        if let Some((guild, id)) = url.strip_prefix("waffle://sound/").and_then(|s| s.split_once('/')) {
            return Some(InlineElement::new(self.sound(guild, id, cx)));
        }
        if url == "waffle://closed" {
            return Some(InlineElement::new(led_by(Glyph::HashtagLock, pill.label.clone().into(), palette::selected(cx), palette::muted(cx))));
        }
        if let Some((secs, style)) = url.strip_prefix("waffle://time/").and_then(|t| t.split_once('/')) {
            return Some(InlineElement::new(time_chip(secs.parse().ok()?, style == "R", pill.label.clone(), window, cx)));
        }
        if let Some((kind, id)) = url.strip_prefix("waffle://emoji/").and_then(|e| e.split_once('/')) {
            let emoji = match kind {
                "u" => Emoji::unicode(&pill.label),
                _ => Emoji { id: Some(id.to_owned()), name: pill.label.trim_matches(':').to_owned(), animated: kind == "a" },
            };
            return Some(InlineElement::new(inline_emoji_face(emoji, self.animate, self.this.clone())));
        }
        Some(InlineElement::new(self.mention(pill)))
    }
}

// A long file name keeps its start and its ending: a chip is one word, and a line can't break inside it.
fn clipped(name: &str) -> String {
    const MOST: usize = 40;
    const TAIL: usize = 10;
    let count = name.chars().count();
    if count <= MOST {
        return name.to_owned();
    }
    let tail: String = name.chars().skip(count - TAIL).collect();
    format!("{}…{tail}", name.chars().take(MOST - TAIL - 1).collect::<String>())
}

// A mention's badge led by a glyph.
fn led_by(glyph: Glyph, label: SharedString, fill: Hsla, ink: Hsla) -> Div {
    let label = ui::row().gap_0p5().child(Icon::new(glyph).size(ui::ICON_SM)).child(label);
    // lint-allow(custom-badge): ui::Badge is a 20px block, and a mention must run inside a line of text at its size
    div().px(px(MENTION_PAD)).rounded_sm().bg(fill).text_color(ink).font_weight(FontWeight::MEDIUM).whitespace_nowrap().child(label)
}

// A spoiler in a line: a veil as wide as its words, lifted by a click on it alone.
fn shut_spoiler(label: SharedString, key: String, this: WeakEntity<Waffle>, drawn_by: gpui_kit::EntityId, cx: &App) -> impl IntoElement {
    // From the page's own tone, so it stands out as much on white as on graphite.
    let page = palette::surface(Level::Page, cx);
    let (ground, hover) = (ui::mix(page, palette::strong(cx), 0.16), ui::mix(page, palette::strong(cx), 0.24));
    // lint-allow(custom-button): ui::Button is a block, and a veil must run inside a line of text at its size
    ui::pressable(div().id("spoiler"), 1.)
        .px(px(MENTION_PAD))
        .rounded_sm()
        .cursor_pointer()
        .bg(ground)
        .hover(move |s| s.bg(hover))
        .text_color(gpui_kit::transparent_black())
        .child(label)
        .on_click(move |_, _, cx| {
            cx.stop_propagation();
            // Only the view this text is drawn in: the feed, the panel, or a popover.
            if this.read_with(cx, |this, _| this.revealed.borrow_mut().insert(key.clone())).unwrap_or(false) {
                cx.notify(drawn_by);
            }
        })
}

// `<t:…>`: a soft chip in the text's own font, its full date on hover. A relative one keeps itself current.
fn time_chip(secs: i64, relative: bool, label: String, window: &mut Window, cx: &mut App) -> Stateful<Div> {
    let words = if relative { times::Relative::keyed(secs, window, cx).into_any_element() } else { label.into_any_element() };
    // lint-allow(custom-badge): ui::Badge is a 20px block, and a time must run inside a line of text at its size
    div()
        .id("time")
        .px(px(MENTION_PAD))
        .rounded_sm()
        .whitespace_nowrap()
        .bg(palette::selected(cx))
        .child(words)
        .tooltip(move |window, cx| ui::Tooltip::new(times::full_label(secs).unwrap_or_default()).build(window, cx))
}

fn inline_emoji_face(emoji: Emoji, animate: bool, this: WeakEntity<Waffle>) -> Stateful<Div> {
    let shown = media::shown_emoji(&emoji, animate);
    let face = match shown.url() {
        Some(url) => img(url).id("picture").size(px(format::EMOJI_SIZE)).into_any_element(),
        None => emoji.name.clone().into_any_element(),
    };
    emoji_card(div().id("emoji").child(face), emoji, this)
}

// An emoji in a message: what it is on hover, its card on click.
pub(super) fn emoji_card(el: Stateful<Div>, emoji: Emoji, this: WeakEntity<Waffle>) -> Stateful<Div> {
    let bounds = Rc::new(Cell::new(None));
    let measured = bounds.clone();
    let tip = emoji.clone();
    let (menu_this, pointed) = (this.clone(), emoji.clone());
    // lint-allow(unreachable-click): ui::pressable makes each emoji a Tab stop, and a line of them would bury the message's own controls
    el.relative()
        .cursor_pointer()
        .child(gpui_kit::canvas(move |b, _, _| measured.set(Some(b)), |_, _, _, _| {}).absolute().size_full())
        .tooltip(move |window, cx| {
            let face = tip.clone();
            ui::Tooltip::new("Click to learn more").title(crate::message_menu::shortcode(&tip)).lead(move || crate::menu::emoji_face(&face, TIP_EMOJI)).build(window, cx)
        })
        .on_mouse_down(gpui_kit::MouseButton::Right, move |_, _, cx| {
            menu_this.update(cx, |this, cx| this.point_at(crate::message_menu::Pointed::Emoji(pointed.clone()), cx)).ok();
        })
        .on_click(move |event, _, cx| {
            cx.stop_propagation();
            let at = bounds.get().map_or(event.position(), crate::role_popout::beside);
            this.update(cx, |this, cx| this.open_emoji_popout(emoji.clone(), at, cx)).ok();
        })
}
