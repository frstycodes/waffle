use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering};

use gpui_kit::{
    App, Hsla, Window,
    component::{ActiveTheme, Theme, ThemeMode, scroll::ScrollbarMode},
    rgb,
};

use crate::coat::Coat;

mod tokens;
use tokens::{Tokens, look};

// Waffle's colours. The coat the user wears (`crate::coat`) gives each mode its surfaces, inks and accent; the rest
// of a mode's roles are derived from those in `dye`. design/tokens.css mirrors the default coat; keep the two in step.
//
// The accent comes in two: `accent` is a fill with words on it (`on_accent`), light in most coats, and `accent_mark`
// is the accent drawn on its own (a switch, a ring, a tab's line), dark enough to read on a light page. What asks for
// you (counts, LIVE, Do Not Disturb) is a true red, and danger is crimson, so Delete never looks like the primary
// action.
const DANGER: u32 = 0xC21F3A;
const DANGER_HOVER: u32 = 0xA8172F;
const SUCCESS: u32 = 0x00753E;
const SUCCESS_HOVER: u32 = 0x00662F;
const DND: u32 = 0xDB2B33;
const OFFLINE: u32 = 0x83868C;
// Discord's presence marks (its GREEN_NEW_38, YELLOW_NEW_30, RED_NEW_46, NEUTRAL_34, Twitch purple).
const PRESENCE_ONLINE: u32 = 0x45A366;
const PRESENCE_IDLE: u32 = 0xFFC04E;
const PRESENCE_DND: u32 = 0xDA3E44;
const PRESENCE_OFFLINE: u32 = 0x84858D;
const PRESENCE_STREAMING: u32 = 0x9147FF;
// The cast of the few neutrals no coat colours.
const NEUTRAL_HUE: f32 = 260.;
const NEUTRAL_CHROMA: f32 = 0.004;

fn tokens(cx: &App) -> &'static Tokens {
    look(coat(), is_dark(cx), HIGH_CONTRAST.load(Ordering::Relaxed))
}

// The tokens on screen, for colours asked for without an App: `apply` keeps the mode.
fn now() -> &'static Tokens {
    look(coat(), DARK.load(Ordering::Relaxed), HIGH_CONTRAST.load(Ordering::Relaxed))
}

// The coat's dark tokens, for what stays dark in both themes (a call, a picture).
fn night_tokens() -> &'static Tokens {
    look(coat(), true, false)
}

fn day_tokens() -> &'static Tokens {
    look(coat(), false, false)
}

pub fn is_dark(cx: &App) -> bool {
    cx.theme().is_dark()
}

// The coat being worn.
pub fn coat() -> Coat {
    WORN.load()
}

// Settings › Accessibility's look, read by every colour built here (atomics: `hex` runs without an App).
static SATURATION: AtomicU32 = AtomicU32::new(1f32.to_bits());
static DESATURATE_USER_COLORS: AtomicBool = AtomicBool::new(false);
static HIGH_CONTRAST: AtomicBool = AtomicBool::new(false);
static PROFILES_FOLLOW: AtomicBool = AtomicBool::new(true);

/// Themed profiles sit on the app's own light or dark; off, each on the one its colours suit.
pub fn profiles_follow() -> bool {
    PROFILES_FOLLOW.load(Ordering::Relaxed)
}

static DARK: AtomicBool = AtomicBool::new(true);
static WORN: Worn = Worn(AtomicU8::new(Coat::Ball as u8));

struct Worn(AtomicU8);

impl Worn {
    fn load(&self) -> Coat {
        let worn = self.0.load(Ordering::Relaxed);
        Coat::ALL.into_iter().find(|coat| *coat as u8 == worn).unwrap_or_default()
    }
}

// Stores the prefs' look; true when it changed, so the caller re-applies the theme (`apply`).
pub fn set_look(prefs: &crate::settings::Prefs) -> bool {
    let saturation = prefs.saturation.clamp(0., 1.).to_bits();
    let changed = [
        crate::ui::set_glass(glazes(prefs)),
        SATURATION.swap(saturation, Ordering::Relaxed) != saturation,
        DESATURATE_USER_COLORS.swap(prefs.desaturate_user_colors, Ordering::Relaxed) != prefs.desaturate_user_colors,
        HIGH_CONTRAST.swap(prefs.contrasts(), Ordering::Relaxed) != prefs.contrasts(),
        PROFILES_FOLLOW.swap(prefs.extras.theme_profiles, Ordering::Relaxed) != prefs.extras.theme_profiles,
        WORN.0.swap(worn(prefs) as u8, Ordering::Relaxed) != worn(prefs) as u8,
    ];
    changed.contains(&true)
}

// Whether floating controls are glass. Debug builds' `WAFFLE_GLASS=0` (demo scenes, screenshots) goes over the pref.
fn glazes(prefs: &crate::settings::Prefs) -> bool {
    #[cfg(debug_assertions)]
    if let Ok(asked) = std::env::var("WAFFLE_GLASS") {
        return asked != "0";
    }
    prefs.glazed() && !prefs.stays_solid()
}

// Debug builds' `WAFFLE_COAT` (demo scenes, screenshots) over the pref.
fn worn(prefs: &crate::settings::Prefs) -> Coat {
    #[cfg(debug_assertions)]
    if let Some(coat) = std::env::var("WAFFLE_COAT").ok().and_then(|key| Coat::named(&key)) {
        return coat;
    }
    prefs.coat
}

fn saturation() -> f32 {
    f32::from_bits(SATURATION.load(Ordering::Relaxed))
}

// Scales saturation alone, so hue and lightness hold.
fn desaturate(mut colour: Hsla, saturation: f32) -> Hsla {
    colour.s *= saturation;
    colour
}

// Every UI colour passes through here, so the saturation setting reaches all of them. Pictures (images,
// video, avatars, emoji) never do.
fn hex(value: u32) -> Hsla {
    desaturate(rgb(value).into(), saturation())
}

// A colour given as data (a role, an embed, a profile theme, a folder, a nameplate, a theme preview), exactly
// as given: the saturation setting doesn't reach it.
pub fn data_color(value: u32) -> Hsla {
    rgb(value).into()
}

// A stream's tile before its first frame: a deep ground under a teal-to-magenta glow, in both themes.
pub fn stream_ground() -> Hsla {
    rgb(0x1D1E39).into()
}

pub fn stream_glow() -> (Hsla, Hsla) {
    (rgb(0x0097A1).into(), rgb(0x9D2398).into())
}

// The design's media scrim, oklch(0.14 0.004 260): what dims the edges of images and video.
pub fn media_scrim() -> Hsla {
    rgb(0x08090B).into()
}

// Strong ink on a fill that's light whatever the theme (a light profile theme, a pale brand tile).
pub fn ink_on_light() -> Hsla {
    rgb(0x1A1A1E).into()
}

// Status green deepened to stay readable on a light profile card (the status green is ~2:1 there).
pub fn online_on_light() -> Hsla {
    rgb(0x1E7A46).into()
}

// The QR code's modules: dark on white in both themes, or phones can't read it: oklch(0.22 0.004 260).
pub fn qr_ink() -> Hsla {
    rgb(0x191B1C).into()
}

// A call's media badge on the rail while not connected: dark under white ink in both themes, as Discord draws it.
pub fn media_badge() -> Hsla {
    gpui_kit::hsla(0., 0., 0.08, 1.)
}

// Windows 11's caption red, not the app's danger tone: Close should look like every other window's.
pub fn window_close_hover() -> Hsla {
    rgb(0xC42B1C).into()
}

// macOS's close, minimise and zoom buttons, for a picture of a window.
pub fn window_lights() -> [Hsla; 3] {
    [0xFF5F57, 0xFEBC2E, 0x28C840].map(|light| rgb(light).into())
}

pub fn sync(window: &mut Window, cx: &mut App) {
    Theme::sync_system_appearance(Some(window), cx);
    let prefs = crate::settings::Prefs::load();
    set_look(&prefs);
    match prefs.theme {
        crate::settings::ThemePref::Dark => Theme::change(ThemeMode::Dark, Some(window), cx),
        crate::settings::ThemePref::Light => Theme::change(ThemeMode::Light, Some(window), cx),
        crate::settings::ThemePref::System => {}
    }
    if let Some(dark) = theme_override() {
        Theme::change(if dark { ThemeMode::Dark } else { ThemeMode::Light }, Some(window), cx);
    }
    apply(cx);
}

// Debug builds' `WAFFLE_THEME` (demo scenes, screenshots): a fixed look, dark or not, whatever the pref says.
pub fn theme_override() -> Option<bool> {
    #[cfg(debug_assertions)]
    {
        static MODE: std::sync::OnceLock<Option<bool>> = std::sync::OnceLock::new();
        *MODE.get_or_init(|| std::env::var("WAFFLE_THEME").ok().map(|mode| mode == "dark"))
    }
    #[cfg(not(debug_assertions))]
    None
}

// Paints Waffle's tokens onto the current theme mode (call after `Theme::change`).
// Code colours: One Dark Pro's in the dark theme, One Light's in the light one, on Waffle's own surfaces.
// Each is that palette's hue at a lightness that holds 4.5:1 on the raised surface code blocks sit on
// (only One Dark's comment and most of One Light needed moving). Variables keep the text colour: every
// identifier is one, so One Dark's red would flood the block.
const SYNTAX_DARK: [(&str, u32); 12] = [
    ("keyword", 0xC678DD),
    ("function", 0x61AFEF),
    ("string", 0x98C379),
    ("number", 0xD19A66),
    ("type", 0xE5C07B),
    ("comment", 0x868B94),
    ("variable.special", 0xE06C75),
    ("property", 0xE06C75),
    ("tag", 0xE06C75),
    ("operator", 0x56B6C2),
    ("string.escape", 0x56B6C2),
    ("punctuation", 0xABB2BF),
];
const SYNTAX_LIGHT: [(&str, u32); 12] = [
    ("keyword", 0xA626A4),
    ("function", 0x1358EF),
    ("string", 0x397338),
    ("number", 0x9A4F00),
    ("type", 0x7A5F00),
    ("comment", 0x65666D),
    ("variable.special", 0xC32B1D),
    ("property", 0xC32B1D),
    ("tag", 0xC32B1D),
    ("operator", 0x016D9B),
    ("string.escape", 0x016D9B),
    ("punctuation", 0x383A42),
];

// Names that take the colour of a listed one, the way One Dark groups them.
const SYNTAX_ALIASES: [(&str, &str); 16] = [
    ("comment.doc", "comment"),
    ("preproc", "keyword"),
    ("tag.doctype", "keyword"),
    ("constructor", "type"),
    ("enum", "number"),
    ("constant", "number"),
    ("boolean", "number"),
    ("attribute", "number"),
    ("variant", "function"),
    ("link_text", "function"),
    ("link_uri", "operator"),
    ("string.regex", "string.escape"),
    ("string.special", "string.escape"),
    ("string.special.symbol", "string.escape"),
    ("punctuation.bracket", "punctuation"),
    ("punctuation.delimiter", "punctuation"),
];

fn highlight_theme(dark: bool) -> std::sync::Arc<gpui_kit::component::highlighter::HighlightTheme> {
    let colours = if dark { &SYNTAX_DARK } else { &SYNTAX_LIGHT };
    let colour = |name: &str| colours.iter().find(|(n, _)| *n == name).map(|(_, c)| format!("#{c:06X}"));
    let mut syntax = serde_json::Map::new();
    for (name, _) in colours {
        syntax.insert((*name).into(), serde_json::json!({ "color": colour(name), "font_style": (*name == "comment").then_some("italic") }));
    }
    for (name, like) in SYNTAX_ALIASES {
        syntax.insert(name.into(), serde_json::json!({ "color": colour(like), "font_style": (like == "comment").then_some("italic") }));
    }
    let json = serde_json::json!({ "name": if dark { "Waffle One Dark" } else { "Waffle One Light" }, "appearance": if dark { "dark" } else { "light" }, "style": { "syntax": syntax } });
    std::sync::Arc::new(serde_json::from_value(json).expect("a valid highlight theme"))
}

pub fn apply(cx: &mut App) {
    DARK.store(cx.theme().is_dark(), Ordering::Relaxed);
    let t = tokens(cx);
    // `update`, not `global_mut`: gpui-component's own widgets paint from `theme.tokens`, which only
    // `update` reconciles with the colours set here.
    Theme::update(cx, |theme| {
        // The picked interface and code fonts: Figtree and Roboto Mono, bundled, by default.
        let prefs = crate::settings::Prefs::load();
        theme.font_family = prefs.ui_font.into();
        theme.mono_font_family = prefs.mono_font.into();
        theme.highlight_theme = highlight_theme(theme.is_dark());
        let text = hex(t.text);
        let line = hex(t.ink_wash).opacity(t.line);
        theme.background = hex(t.page);
        theme.title_bar = hex(t.rail);
        theme.sidebar = hex(t.sidebar);
        theme.popover = hex(t.overlay);
        theme.muted = hex(t.raised);
        theme.border = line;
        theme.sidebar_border = line;
        theme.input = hex(t.ink_wash).opacity(t.line_strong);
        theme.foreground = text;
        theme.sidebar_foreground = text;
        theme.popover_foreground = text;
        theme.caret = text;
        theme.muted_foreground = hex(t.muted);
        theme.sidebar_accent = hex(t.ink_wash).opacity(t.selected);
        theme.sidebar_accent_foreground = hex(t.strong);
        theme.list_hover = hex(t.ink_wash).opacity(t.hover);
        theme.primary = accent();
        theme.primary_hover = accent_hover();
        theme.primary_active = accent_press();
        theme.primary_foreground = on_accent();
        theme.ring = accent_mark();
        theme.selection = accent().opacity(if theme.is_dark() { 0.3 } else { 0.45 });
        theme.link = hex(t.link);
        theme.link_hover = theme.link;
        theme.danger = danger();
        theme.danger_hover = danger_hover();
        theme.danger_active = danger_hover();
        theme.danger_foreground = gpui_kit::white();
        theme.success = hex(SUCCESS);
        theme.warning = hex(t.idle);
        theme.scrollbar_thumb = hex(t.ink_wash).opacity(t.line_strong);
        theme.scrollbar = gpui_kit::transparent_black();
        // Revealed by scrolling or by the pointer over the bar's strip; init's system sync picks `Scrolling`
        // on macOS, which never shows the bar to a pointer that hasn't scrolled.
        theme.scrollbar_mode = ScrollbarMode::Hover;
    });
    // After `update`: it rebuilds the scrollbar's look from the kit's own values.
    crate::ui::ScrollArea::install_look(cx);
}

// What the theme picker's previews are drawn with: a mode's greys under the accent being worn.
pub struct Preview {
    pub side: Hsla,
    pub page: Hsla,
    pub raise: Hsla,
    pub ink: Hsla,
    pub fill: Hsla,
    pub accent_ink: Hsla,
}

pub fn preview(dark: bool) -> Preview {
    let t = look(coat(), dark, false);
    Preview { side: data_color(t.sidebar), page: data_color(t.page), raise: data_color(t.group), ink: data_color(t.strong), fill: data_color(t.accent), accent_ink: data_color(t.accent_ink) }
}

// The accent as a fill, with `on_accent` on it.
pub fn accent() -> Hsla {
    hex(now().accent)
}

// The accent with nothing on it, over a surface: a switch, a slider, a ring, a tab's line.
pub fn accent_mark() -> Hsla {
    hex(now().accent_mark)
}

// A tick or a knob on `accent_mark`.
pub fn on_accent_mark() -> Hsla {
    hex(now().on_accent_mark)
}

// The dog on what stays dark in both themes: a call, a picture.
pub fn logo() -> Hsla {
    hex(night_tokens().dog)
}

// The dog on the current theme's surfaces.
pub fn logo_ink(cx: &App) -> Hsla {
    hex(tokens(cx).dog)
}

// The dog on a surface that's light whatever the theme (the sign-in QR card).
pub fn logo_on_light() -> Hsla {
    hex(day_tokens().dog)
}

// The app icon's ground and the dog on it, the same in both themes.
pub fn icon_inks() -> (Hsla, Hsla) {
    let dyed = coat().dyed();
    (hex(dyed.tile), hex(dyed.light.dog))
}

// Text and icons on an accent fill.
pub fn on_accent() -> Hsla {
    hex(now().on_accent)
}

pub fn accent_hover() -> Hsla {
    hex(now().accent_hover)
}

pub fn accent_press() -> Hsla {
    hex(now().accent_press)
}

// The accent as a tint: mention rows, your own reactions, selected chips, the focus ring.
pub fn accent_soft(cx: &App) -> Hsla {
    let t = tokens(cx);
    hex(t.accent_soft.0).opacity(t.accent_soft.1)
}

// The tint behind a callout of each tone (design/css/primitives.css, `.callout--*`). Same in both themes.
pub fn info_tint() -> Hsla {
    hex(0x3D98D1).opacity(0.12)
}

pub fn warning_tint() -> Hsla {
    hex(0xF2B036).opacity(0.13)
}

pub fn danger_tint() -> Hsla {
    hex(0xDE3E2D).opacity(0.12)
}

pub fn success_tint() -> Hsla {
    hex(0x3BB974).opacity(0.12)
}

// What drop shadows are made of, at full strength: black on dark, Graphite's near-black on light.
pub fn shade(cx: &App) -> Hsla {
    hex(tokens(cx).shade)
}

// What dims the app behind a dialog (tokens.css --scrim): a deep Graphite veil on dark, a lighter one on light.
pub fn scrim(cx: &App) -> Hsla {
    if is_dark(cx) {
        return oklch(0.08, NEUTRAL_CHROMA, NEUTRAL_HUE).opacity(0.7);
    }
    oklch(0.2, NEUTRAL_CHROMA, NEUTRAL_HUE).opacity(0.4)
}

// The chat wallpaper's ink: a faint step off the page, just enough to read as texture behind text.
pub fn wallpaper_ink(cx: &App) -> Hsla {
    if is_dark(cx) { strong(cx).opacity(0.028) } else { strong(cx).opacity(0.035) }
}

// The same pattern on a picker's swatch, where it has to be told from its neighbours at a glance.
pub fn wallpaper_swatch_ink(cx: &App) -> Hsla {
    if cx.theme().is_dark() { strong(cx).opacity(0.14) } else { strong(cx).opacity(0.16) }
}

// A search box's fill, the same on the page, a sidebar and glass: a wash, so it reads lighter than dark ground and
// darker than light ground.
pub fn field(cx: &App) -> Hsla {
    hex(tokens(cx).ink_wash).opacity(if is_dark(cx) { 0.08 } else { 0.07 })
}

// The skeleton's sweep.
pub fn shimmer(cx: &App) -> Hsla {
    let (c, a) = tokens(cx).shimmer;
    hex(c).opacity(a)
}

// The call stage is dark in both themes (design/css/voice.css `.call`), so whatever sits on it reads
// Graphite's dark tokens instead of the current theme's.
// The winter welcome's lights, the same in both themes: they burn over the dimmed window.
pub mod winter {
    use super::{Hsla, hex};

    // Candlelight, whatever coat the app wears.
    pub fn gold() -> Hsla {
        hex(0xEFA831)
    }

    pub fn bulbs() -> [Hsla; 4] {
        [hex(0xE5243B), hex(0xFFC75A), hex(0x2FA35F), hex(0xFFE9BF)]
    }

    // The string they hang on: dark pine, as a real one is.
    pub fn wire() -> Hsla {
        hex(0x1F4D35)
    }

    // Candlelight's deeper tone.
    pub fn amber() -> Hsla {
        hex(0xBF7D06)
    }

    pub fn ember() -> Hsla {
        hex(0xFFE3A8)
    }

    // Snow at night reads cool.
    pub fn snow() -> Hsla {
        hex(0xF2F6FF)
    }
}

pub mod stage {
    use super::{DND, Hsla, day_tokens, hex, night_tokens};

    // The stage is black, as video players are: a picture's letterbox bars and the stage around it are one.
    pub fn bg() -> Hsla {
        hex(night_tokens().shade)
    }

    pub fn overlay() -> Hsla {
        hex(night_tokens().overlay)
    }

    pub fn ended() -> Hsla {
        hex(night_tokens().sidebar)
    }

    // The control bar's groups: opaque, a step up from the stage, so they hold over any picture.
    pub fn dock() -> Hsla {
        hex(night_tokens().page)
    }

    // The accent as text, a mark or an edge on the stage.
    pub fn accent() -> Hsla {
        hex(night_tokens().accent_mark)
    }

    pub fn strong() -> Hsla {
        hex(night_tokens().strong)
    }

    pub fn text() -> Hsla {
        hex(night_tokens().text)
    }

    pub fn muted() -> Hsla {
        hex(night_tokens().muted)
    }

    pub fn faint() -> Hsla {
        hex(night_tokens().faint)
    }

    pub fn online() -> Hsla {
        hex(night_tokens().online)
    }

    pub fn idle() -> Hsla {
        hex(night_tokens().idle)
    }

    // Translucent white: hover .05, press .09, selected .08, line .08, strong line .14.
    pub fn wash(alpha: f32) -> Hsla {
        hex(night_tokens().ink_wash).opacity(alpha)
    }

    // Off states (muted, camera off) are soft coral, apart from the red that leaves.
    pub fn off(hover: bool) -> Hsla {
        hex(DND).opacity(if hover { 0.3 } else { 0.2 })
    }

    pub fn off_ink() -> Hsla {
        hex(0xFF9079)
    }

    // A muted mic on the call's bar and tiles, as Discord's: the light red ink on a 12% wash of red (16% hovered,
    // 24% pressed).
    pub fn muted_fill(alpha: f32) -> Hsla {
        hex(DND).opacity(alpha)
    }

    pub fn muted_ink() -> Hsla {
        hex(night_tokens().danger_ink)
    }

    // On states (camera on) are a light fill with dark ink.
    pub fn on(hover: bool) -> Hsla {
        hex(if hover { night_tokens().text } else { night_tokens().strong })
    }

    pub fn on_ink() -> Hsla {
        hex(day_tokens().strong)
    }
}

// An OKLCH colour (hue in degrees), for colours the design computes: avatar gradients, role dots, swatches.
pub fn oklch(l: f32, c: f32, hue: f32) -> Hsla {
    hex(from_oklch(l, c, hue.to_radians()))
}

// An OKLCH colour standing in for a picture (an avatar's monogram), which keeps its colour at any saturation.
pub fn picture_oklch(l: f32, c: f32, hue: f32) -> Hsla {
    rgb(from_oklch(l, c, hue.to_radians())).into()
}

pub fn danger() -> Hsla {
    hex(DANGER)
}

pub fn danger_hover() -> Hsla {
    hex(DANGER_HOVER)
}

// The positive fill (an app's Success button), under white ink.
pub fn success() -> Hsla {
    hex(SUCCESS)
}

pub fn success_hover() -> Hsla {
    hex(SUCCESS_HOVER)
}

// Counts, unread marks and LIVE: what asks for you.
pub fn alert() -> Hsla {
    hex(now().alert)
}

// The surface ramp, deepest first.
// WCAG relative luminance of an opaque colour, 0 to 1.
pub fn luminance(c: Hsla) -> f32 {
    let c = gpui_kit::Rgba::from(c);
    let lin = |v: f32| if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
    0.2126 * lin(c.r) + 0.7152 * lin(c.g) + 0.0722 * lin(c.b)
}

// WCAG contrast ratio between two opaque colours, 1 to 21.
pub fn contrast(a: Hsla, b: Hsla) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Level {
    Rail,
    Sidebar,
    Page,
    Raised,
    // A settings group: borderless rows one step from the page (lighter in dark, darker in light).
    Group,
    Overlay,
}

pub fn surface(level: Level, cx: &App) -> Hsla {
    let t = tokens(cx);
    hex(match level {
        Level::Rail => t.rail,
        Level::Sidebar => t.sidebar,
        Level::Page => t.page,
        Level::Raised => t.raised,
        Level::Group => t.group,
        Level::Overlay => t.overlay,
    })
}

// Translucent fills that work over any surface.
pub fn hover(cx: &App) -> Hsla {
    let t = tokens(cx);
    hex(t.ink_wash).opacity(t.hover)
}

pub fn press(cx: &App) -> Hsla {
    let t = tokens(cx);
    hex(t.ink_wash).opacity(t.press)
}

pub fn selected(cx: &App) -> Hsla {
    let t = tokens(cx);
    hex(t.ink_wash).opacity(t.selected)
}

pub fn line(cx: &App) -> Hsla {
    let t = tokens(cx);
    hex(t.ink_wash).opacity(t.line)
}

pub fn line_strong(cx: &App) -> Hsla {
    let t = tokens(cx);
    hex(t.ink_wash).opacity(t.line_strong)
}

// A switch's track while it's off, as strong as iOS's in each theme.
pub fn switch_off(cx: &App) -> Hsla {
    hex(tokens(cx).ink_wash).opacity(if is_dark(cx) { 0.27 } else { 0.23 })
}

pub fn track(cx: &App) -> Hsla {
    hex(tokens(cx).track)
}

pub fn seg_track(cx: &App) -> Hsla {
    let (c, a) = tokens(cx).seg_track;
    hex(c).opacity(a)
}

pub fn seg_thumb(cx: &App) -> Hsla {
    let (c, a) = tokens(cx).seg_thumb;
    hex(c).opacity(a)
}

// Text, strongest to faintest. Faint still clears 4.5:1 on every surface.
pub fn strong(cx: &App) -> Hsla {
    hex(tokens(cx).strong)
}

pub fn text(cx: &App) -> Hsla {
    hex(tokens(cx).text)
}

pub fn muted(cx: &App) -> Hsla {
    hex(tokens(cx).muted)
}

pub fn faint(cx: &App) -> Hsla {
    hex(tokens(cx).faint)
}

pub fn accent_ink(cx: &App) -> Hsla {
    hex(tokens(cx).accent_ink)
}

pub fn link(cx: &App) -> Hsla {
    hex(tokens(cx).link)
}

pub fn positive_ink(cx: &App) -> Hsla {
    hex(tokens(cx).online_ink)
}

// Twitch purple deepened (light) or lifted (dark) to read as text and glyphs: the Live row on a rail tile's card.
pub fn streaming_ink(cx: &App) -> Hsla {
    hex(tokens(cx).streaming_ink)
}

// Discord's server-boost pink, for the gem beside a booster's name.
pub fn boost_ink(cx: &App) -> Hsla {
    hex(if is_dark(cx) { 0xF07CF5 } else { 0xB21FC4 })
}

// Green on a tooltip, whose surface is the other theme's (`ui::tip` inverts the page).
pub fn positive_ink_inverted(cx: &App) -> Hsla {
    hex(if is_dark(cx) { day_tokens().online_ink } else { night_tokens().online_ink })
}

pub fn danger_ink(cx: &App) -> Hsla {
    hex(tokens(cx).danger_ink)
}

pub fn info_ink(cx: &App) -> Hsla {
    hex(tokens(cx).info_ink)
}

pub fn warning_ink(cx: &App) -> Hsla {
    hex(tokens(cx).warning_ink)
}

// Presence colours. Status is never colour alone: `ui::status` gives each its shape.
pub fn status_in(status: crate::discord::Status, cx: &App) -> Hsla {
    use crate::discord::Status;
    let t = tokens(cx);
    hex(match status {
        Status::Online => t.online,
        Status::Idle => t.idle,
        Status::Dnd => DND,
        Status::Offline => OFFLINE,
    })
}

// A presence mark's colour, Discord's own and the same in both themes.
pub fn presence(mark: crate::discord::Mark) -> Hsla {
    use crate::discord::{Mark, Status};
    hex(match mark {
        Mark::Status(Status::Online) | Mark::Mobile | Mark::Vr | Mark::Console | Mark::Typing => PRESENCE_ONLINE,
        Mark::Status(Status::Idle) => PRESENCE_IDLE,
        Mark::Status(Status::Dnd) => PRESENCE_DND,
        Mark::Status(Status::Offline) => PRESENCE_OFFLINE,
        Mark::Streaming => PRESENCE_STREAMING,
    })
}

// Presence colours for callers without a theme at hand (the dark values).
pub fn status(status: crate::discord::Status) -> Hsla {
    use crate::discord::Status;
    hex(match status {
        Status::Online => night_tokens().online,
        Status::Idle => night_tokens().idle,
        Status::Dnd => DND,
        Status::Offline => OFFLINE,
    })
}

// A role's colour as a name colour: the role's own hex, as Discord shows it. Only a role too dark for the
// dark theme (or too light for the light one) moves, in lightness alone, to the floor that still reads.
// Deviates from design/css/navigation.css's .role-ink, whose clamp turned every role pastel.
// Saturation reaches it only with "Apply saturation setting to custom colors" on.
pub fn role_ink(color: u32, dark: bool) -> Hsla {
    let (l, c, h) = to_oklch(color);
    let readable = if dark { l.max(0.62) } else { l.min(0.55) };
    let ink = rgb(if readable == l { color } else { from_oklch(readable, c, h) }).into();
    if !DESATURATE_USER_COLORS.load(Ordering::Relaxed) {
        return ink;
    }
    desaturate(ink, saturation())
}

fn to_oklch(color: u32) -> (f32, f32, f32) {
    let lin = |shift: u32| {
        let c = ((color >> shift) & 0xFF) as f32 / 255.;
        if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    };
    let (r, g, b) = (lin(16), lin(8), lin(0));
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    let (lab_l, a, bb) = (0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s, 1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s, 0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s);
    (lab_l, a.hypot(bb), bb.atan2(a))
}

fn from_oklch(l: f32, c: f32, h: f32) -> u32 {
    let (a, b) = (c * h.cos(), c * h.sin());
    let l_ = (l + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
    let m_ = (l - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
    let s_ = (l - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
    let channel = |v: f32| {
        let v = v.clamp(0., 1.);
        let srgb = if v <= 0.0031308 { 12.92 * v } else { 1.055 * v.powf(1. / 2.4) - 0.055 };
        (srgb * 255.).round() as u32
    };
    let r = channel(4.076_741_7 * l_ - 3.307_711_6 * m_ + 0.230_969_94 * s_);
    let g = channel(-1.268_438 * l_ + 2.609_757_4 * m_ - 0.341_319_38 * s_);
    let b = channel(-0.0041960863 * l_ - 0.703_418_6 * m_ + 1.707_614_7 * s_);
    (r << 16) | (g << 8) | b
}

#[cfg(test)]
mod tests {
    use super::{tokens::WARDROBE, *};

    fn luminance(value: u32) -> f32 {
        let channel = |shift: u32| {
            let c = ((value >> shift) & 0xFF) as f32 / 255.;
            if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0)
    }

    fn contrast(a: u32, b: u32) -> f32 {
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    fn every_look() -> impl Iterator<Item = &'static Tokens> {
        WARDROBE.iter().flat_map(|w| [&w.dark, &w.light, &w.dark_hc, &w.light_hc])
    }

    // `top` at `alpha` composited over `bottom`.
    fn over(top: u32, alpha: f32, bottom: u32) -> u32 {
        [16, 8, 0].iter().fold(0, |acc, shift| {
            let mix = ((top >> shift) & 0xFF) as f32 * alpha + ((bottom >> shift) & 0xFF) as f32 * (1. - alpha);
            acc | ((mix.round() as u32) << shift)
        })
    }

    #[test]
    fn text_meets_aa_on_every_surface() {
        for t in every_look() {
            let selected_row = over(t.ink_wash, t.selected, t.sidebar);
            let surfaces = [t.rail, t.sidebar, t.page, t.raised, t.group, t.overlay, selected_row];
            for ink in [t.text, t.strong, t.muted, t.faint] {
                for surface in surfaces {
                    let ratio = contrast(ink, surface);
                    assert!(ratio >= 4.5, "{ink:06X} on {surface:06X} is {ratio:.2}:1");
                }
            }
            for ink in [t.accent_ink, t.online_ink, t.streaming_ink, t.danger_ink, t.info_ink, t.warning_ink, t.link] {
                for surface in [t.sidebar, t.page, t.raised] {
                    let ratio = contrast(ink, surface);
                    assert!(ratio >= 4.5, "{ink:06X} on {surface:06X} is {ratio:.2}:1");
                }
            }
        }
        for fill in [DANGER, SUCCESS, DND].into_iter().chain(every_look().map(|t| t.alert)) {
            assert!(contrast(0xFFFFFF, fill) >= 4.5, "white on {fill:06X}");
        }
    }

    #[test]
    fn the_accent_reads_in_every_coat() {
        for t in every_look() {
            for fill in [t.accent, t.accent_hover, t.accent_press] {
                assert!(contrast(t.on_accent, fill) >= 4.5, "{:06X} on {fill:06X}", t.on_accent);
            }
            for surface in [t.sidebar, t.page, t.raised, t.group] {
                assert!(contrast(t.accent_mark, surface) >= 3., "the mark {:06X} on {surface:06X}", t.accent_mark);
                assert!(contrast(t.dog, surface) >= 4.5, "the dog {:06X} on {surface:06X}", t.dog);
            }
            assert!(contrast(t.on_accent_mark, t.accent_mark) >= 3., "a tick on {:06X}", t.accent_mark);
            for surface in [t.sidebar, t.page] {
                let tint = over(t.accent_soft.0, t.accent_soft.1, surface);
                assert!(contrast(t.accent_ink, tint) >= 4.5, "{:06X} on the tint {tint:06X}", t.accent_ink);
            }
        }
    }

    // A surface set apart by tone alone (no hairline, no shadow) must read apart from what it sits on, or it
    // vanishes: dark `group` once equalled `raised`, so a settings card in a dialog disappeared. Raised and
    // overlay carry a shadow or edge, so they aren't held to this.
    #[test]
    fn surfaces_set_apart_by_tone_read_apart() {
        const APART: f32 = 1.05;
        for t in every_look() {
            let nested = [("group on page", t.group, t.page), ("group on raised", t.group, t.raised), ("page on sidebar", t.page, t.sidebar)];
            for (name, top, under) in nested {
                let ratio = contrast(top, under);
                assert!(ratio >= APART, "{name}: {top:06X} on {under:06X} is {ratio:.3}:1, under {APART}");
            }
        }
    }

    // One grey family, faintly cool, whatever the coat: a near-grey with a warm cast (the old ink-and-bone or plum
    // ramps) anywhere in src/ fails here.
    #[test]
    fn no_warm_neutrals_in_src() {
        let mut warm = Vec::new();
        for entry in std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/src")).unwrap() {
            let path = entry.unwrap().path();
            let Ok(source) = std::fs::read_to_string(&path) else { continue };
            for (i, line) in source.lines().enumerate() {
                for hex in line.split("0x").skip(1).filter_map(|rest| rest.get(..6)) {
                    let Ok(value) = u32::from_str_radix(hex, 16) else { continue };
                    let (_, chroma, hue) = to_oklch(value);
                    let hue = hue.to_degrees().rem_euclid(360.);
                    let is_warm = (0.005..=0.045).contains(&chroma) && !(110. ..290.).contains(&hue);
                    if is_warm {
                        warm.push(format!("{}:{}: 0x{hex}", path.display(), i + 1));
                    }
                }
            }
        }
        assert!(warm.is_empty(), "warm neutrals left in src/:\n{}", warm.join("\n"));
    }

    #[test]
    fn code_colours_meet_aa_where_code_sits() {
        for (t, colours) in WARDROBE.iter().flat_map(|w| [(&w.dark, &SYNTAX_DARK), (&w.light, &SYNTAX_LIGHT)]) {
            for (name, ink) in colours {
                for surface in [t.raised, t.page] {
                    let ratio = contrast(*ink, surface);
                    assert!(ratio >= 4.5, "{name} {ink:06X} on {surface:06X} is {ratio:.2}:1");
                }
            }
        }
        for dark in [true, false] {
            let theme = super::highlight_theme(dark);
            for name in ["keyword", "comment", "comment.doc", "string.special", "punctuation.bracket"] {
                assert!(theme.style.syntax.style(name).and_then(|s| s.color).is_some(), "{name} has a colour");
            }
        }
    }

    #[test]
    fn a_keyword_and_a_number_take_different_colours() {
        for dark in [true, false] {
            let theme = super::highlight_theme(dark);
            let colour = |name: &str| theme.style.syntax.style(name).and_then(|s| s.color);
            let (keyword, number) = (colour("keyword"), colour("number"));
            assert!(keyword.is_some() && number.is_some(), "dark={dark}");
            assert_ne!(keyword, number, "dark={dark}: a keyword and a number share a colour");
        }
    }

    #[test]
    fn desaturating_keeps_hue_and_lightness() {
        let gold: Hsla = rgb(0xEFA831).into();
        let grey = desaturate(gold, 0.);
        assert_eq!((grey.h, grey.l, grey.s), (gold.h, gold.l, 0.));
        let soft = desaturate(gold, 0.3);
        assert!((soft.s - gold.s * 0.3).abs() < 1e-6 && soft.h == gold.h && soft.l == gold.l);
        assert_eq!(desaturate(gold, 1.), gold);
    }

    #[test]
    fn high_contrast_steps_secondary_text_up() {
        for (t, hc) in WARDROBE.iter().flat_map(|w| [(&w.dark, &w.dark_hc), (&w.light, &w.light_hc)]) {
            assert!(contrast(hc.muted, t.sidebar) > contrast(t.muted, t.sidebar));
            assert!(contrast(hc.faint, t.sidebar) > contrast(t.faint, t.sidebar));
            assert!(hc.line == t.line_strong && hc.selected > t.selected);
        }
    }

    #[test]
    fn role_colours_stay_readable_in_both_themes() {
        for role in [0xFFFF00, 0x0000FF, 0xE67E22, 0x1ABC9C, 0xFFFFFF, 0x000001] {
            let ink = |dark| {
                let (l, c, h) = to_oklch(role);
                let l = if dark { l.clamp(0.72, 0.92) } else { l.clamp(0.30, 0.45) };
                from_oklch(l, c.min(0.16), h)
            };
            for surface in WARDROBE.iter().flat_map(|w| [w.dark.page, w.dark.sidebar]) {
                assert!(contrast(ink(true), surface) >= 4.5, "role {role:06X} on dark {surface:06X}");
            }
            for surface in WARDROBE.iter().flat_map(|w| [w.light.page, w.light.sidebar]) {
                assert!(contrast(ink(false), surface) >= 4.5, "role {role:06X} on light {surface:06X}");
            }
        }
    }
}
