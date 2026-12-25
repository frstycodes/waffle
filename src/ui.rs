// The façades (`Dialog::new`, `Field::new`, …) give shadcn's names to the builders the design system already had, which
// return those builders rather than `Self`.
#![allow(clippy::new_ret_no_self)]
// Waffle's shared controls, ported from the design system (design/css/primitives.css, overlays.css). Each
// returns an element the caller keeps composing (`.on_click`, layout, extra children), so call sites never
// restate a control's look. `design_system.rs` shows every one of them in both themes, section for
// section with design/primitives.html.
//
// Pressable controls (buttons, icon buttons, chips, swatches, tab options, menu rows) live in `control`,
// fields and dropdowns in `field`, the ruled data table in `table`, the sliding strips in `tabs`, tracks and waits in `feedback`, grouped settings in
// `group`; this file holds the marks, badges, people, surfaces, motion helpers and the live switch, check
// and radio.
//
// Corners are the design's squircle (`Squircle::squircle`); people, status marks, the switch, radios,
// the wave's bars and anything `rounded_full` stay round.
//
// Clipping: gpui's `overflow_hidden` clips to a plain rectangle, never to rounded corners. Anything
// painted against a rounded edge (an image, a header strip, a hover fill) must round itself to
// match, or sit inset by the surface's padding. `surface` insets its content; `media` and `edge`
// round theirs.
use std::{
    sync::atomic::{AtomicU8, Ordering},
    time::Duration,
};

use gpui_kit::{
    Animation, AnimationElement, AnimationExt, AnyElement, App, BoxShadow, Corners, Div, ElementId, FontWeight, Hsla, ImageSource, Img, InteractiveElement, IntoElement, ParentElement, Pixels, SharedString, SizeRefinement,
    StatefulInteractiveElement, Stateful, Styled, Window,
    base::InteractiveElementExt as _,
    component::scroll::ScrollableElement as _,
    div, img, linear_color_stop, linear_gradient, point, prelude::FluentBuilder, px, relative,
};

use crate::{icons::Glyph, illustration::Illustration, mascot, motion, palette, settings::Density};

mod button;
mod control;
// Unused until the call sites migrate to the shadcn names (stage c of the shadcn rewrite).
#[allow(dead_code)]
pub mod theme;
mod dark_scope;
mod date;
mod dialog;
mod feedback;
mod field;
mod group;
mod table;
mod overflow;
mod badge;
mod capacity;
mod button_group;
mod alert;
mod avatar;
mod card;
mod bar_card;
mod sheet;
mod sidebar_inset;
mod date_picker;
mod ago;
mod char_count;
mod drop_layer;
mod dropdown_menu;
mod edge_glow;
mod countdown;
mod elapsed;
mod empty;
mod feed_card;
mod feed_popout;
mod hover_card;
mod confetti;
mod image_cropper;
mod input;
mod input_group;
mod input_otp;
mod item;
mod pip;
mod popover;
mod scroll_area;
mod select;
mod sonner;
mod signal_bars;
mod sparkline;
mod spinner;
mod looping;
mod icon;
mod textarea;
mod kbd;
mod progress;
mod checkbox;
mod color_picker;
mod combobox;
mod radio_group;
mod separator;
mod slider;
mod slider_range;
mod switch;
mod skeleton;
mod tabs;
mod toggle;
mod tooltip;
mod tri;
mod tunnel;
mod tokens;
mod layout;
mod face;
pub mod feel;
mod focus_layer;
mod picked_edge;
mod roving;
mod status_mark;
mod kit;
mod notice;
mod roll;
mod rolling_number;
pub mod prelude;

pub use alert::{Alert};
pub use avatar::{Avatar, AvatarFallback, AvatarGroup};
pub use card::{Card};
pub use bar_card::{CARD_BAR, bar_card};
pub use sheet::{Sheet};
pub use sidebar_inset::{SidebarInset};
pub use dark_scope::{DarkScope, inside_dark};
pub use date_picker::{DatePicker};
pub use dialog::{Dialog, DialogContent, DialogFooter};
pub use dropdown_menu::{DropdownMenu, DropdownMenuItem};
pub use edge_glow::{EdgeLight, Glow};
pub use countdown::Countdown;
pub use elapsed::Elapsed;
pub(crate) use elapsed::clock;
pub use empty::{Empty};
pub use feed_card::{FeedCard, FeedMeta};
pub use feed_popout::{FEED_POPOUT_WIDTH, FEED_REACTION, FeedPopout};
pub use field::{Field, FieldDescription, FieldError};
pub use ago::{ago, ago_within_month};
pub use char_count::CharCount;
pub use focus_layer::note_focus;
pub use picked_edge::picked_edge;
pub use roving::Roving;
pub use hover_card::{HoverCard};
pub use input::{Input};
pub use confetti::{Confetti};
pub use image_cropper::{CropMask, CropperState, ImageCropper, is_animated};
pub use input_group::{InputGroup};
pub use input_otp::{InputOTP};
pub use item::{Item, ItemMedia};
pub use pip::{PIP_SIZE, CHROME_DRIFT, PipChrome, pip_button, pip_reveal, pip_shade, pip_shaped, pip_title};
pub use popover::{Popover, PopoverContent};
pub use scroll_area::{ScrollArea};
pub use select::{Select};
pub use sonner::{Sonner};
pub use signal_bars::{signal_bars};
pub use sparkline::{sparkline};
pub use spinner::{Spinner};
pub use looping::Looping;
pub use icon::{Icon, IconPlay, icon_area};
pub use table::{Table};
pub use textarea::{Textarea};
pub use button_group::{ButtonGroup};
pub use badge::{Badge, BadgeVariant};
pub use capacity::capacity;
pub use kbd::{Kbd, KbdGroup};
pub use checkbox::{Check, Checkbox};
pub use color_picker::ColorPicker;
pub use combobox::Combobox;
pub use radio_group::{RadioGroupItem};
pub use switch::{Switch, set_switch_icons};
pub use separator::{Orientation, Separator, WaveFrom};
pub use toggle::{Toggle, ToggleSize};
pub use tooltip::{Tooltip};
pub use button::{Button, ButtonScope, ButtonSize, ButtonVariant};
pub use control::{Control, Pressable, REMOVE_GLYPH_SM, chip_remove, icon_slot, hover_fade, hover_state, pressable, round_button, swatch};
use control::{card, menu_row};
use date::{date_field, time_field};
use dialog::{dialog, dialog_body, dialog_fixed, dialog_scroll, modal};
pub use feedback::{media_track, meter, meter_with, ring, squiggle};
pub use slider::{Slider, SliderVariant};
pub use slider_range::SliderRange;
pub use progress::{Progress};
pub use skeleton::{Skeleton};
pub use field::{Align, InputSize, drop_zone};
use field::{check_options, code_cell, dropdown, field, field_error, field_marked, field_frame, field_hint, menu_dropdown, search_button, search_field, search_frame, select, select_options, stepper, text_area, text_field};
pub use group::{settings_caption, settings_choice, settings_close, settings_column, settings_group, SettingsHighlight, settings_warning, settings_nav_item, settings_page, SETTINGS_NAV_WIDTH, SETTINGS_WIDTH, settings_nav_edge, settings_sidebar, settings_switch, settings_text, settings_title, settings_window};
use group::{settings_card, settings_row};
pub use overflow::{Entry};
use overflow::{overflow_list, overflow_list_with_dialog};
pub use table::{Col, table_min_width};
use table::{table, table_head, table_row};
pub use tabs::{Tab, Tabs, TabsVariant, ToggleGroup};
pub use tri::{Tri, tri_state};
pub use tunnel::{TUNNEL_GRACE, Tunnel};
pub use tokens::*;
pub use roll::{hover_roll};
pub use rolling_number::RollingNumber;
pub use notice::{StripFill, number_mark, panel, thought_bubble};
use notice::{strip, surface_in, toast_text};
pub use kit::{Heading, RowHeight, dialog_header, edge_fade, media_chip, media_label, section_label, toolbar};
use kit::{list_row};
pub use face::{Badged, MarkFill, Shape, Spot, app_tile, avatar_badge, badged, dm_face, gap, name_hue, server_tile};
use face::{avatar, monogram};
pub use status_mark::{avatar_ring, status_mark};
pub use layout::{FLOAT_EDGES, clamped, rich_line, room_above, col, line, row, sized, tabular, visible_rows};
use layout::{floating, floating_at};

/// Rounds an element with the design's soft squircle.
pub trait Squircle: Styled + Sized {
    fn squircle(self, radius: f32) -> Self {
        self.rounded(px(radius)).corner_shape(SQUIRCLE)
    }
}

impl<T: Styled> Squircle for T {}

// Settings › Accessibility's density and switch indicators, read while laying out (atomics: the rail's
// geometry helpers run without an App).
static DENSITY: AtomicU8 = AtomicU8::new(Density::Default as u8);

pub fn set_density(density: Density) {
    DENSITY.store(density as u8, Ordering::Relaxed);
}

// UI density, the space between the server, channel and member lists: `default` is the Default
// density's padding or gap, about a quarter less in Compact and more in Spacious. Discord's channel
// rows step 4px either way (`NAME_LINE_HEIGHT` 20/24/28), which a 16px row padding scaled here matches.
// Not verified: Discord's rail and member list gaps per density; these are scaled, not its numbers.
pub fn density_pad(default: f32) -> f32 {
    by_density(default * 0.75, default, default * 1.25)
}

/// The one of three sizes that Settings' UI density asks for.
// Keywords: compact, cozy, density, message display, spacing
pub fn by_density(compact: f32, default: f32, spacious: f32) -> f32 {
    const COMPACT: u8 = Density::Compact as u8;
    const SPACIOUS: u8 = Density::Spacious as u8;
    match DENSITY.load(Ordering::Relaxed) {
        COMPACT => compact,
        SPACIOUS => spacious,
        _ => default,
    }
}

/// Whether a list has scrolled down from its top. A pull on a list with no room to scroll still dips the offset below 0.
pub fn scrolled(scroll: &gpui_kit::ScrollHandle) -> bool {
    scroll.max_offset().y > px(0.) && scroll.offset().y < px(0.)
}

/// A header with a hard edge over the list below it: a faint hairline along that edge shows once the list has scrolled
/// under it. `scrolled` is asked as the frame paints, after the list's layout: asked while rendering, it answers for
/// the frame before, and a list that settles without a re-render (a pull with no room to scroll) leaves it stale.
pub fn hard_edge(scrolled: impl Fn() -> bool + 'static, cx: &App) -> Div {
    let line = palette::line(cx);
    let rule = gpui_kit::canvas(|_, _, _| {}, move |bounds, _, window, _| {
        if scrolled() {
            window.paint_quad(gpui_kit::fill(bounds, line));
        }
    });
    div().relative().flex_none().w_full().child(rule.absolute().bottom_0().left_0().right_0().h(px(1.)))
}

/// A vertical scroll area moving `list` on `scroll`, with the kit's scrollbar over it. Not `overflow_y_scrollbar`: that
/// tracks a handle of its own, which nothing outside can read.
fn scroll_area(list: Stateful<Div>, scroll: &gpui_kit::ScrollHandle) -> Div {
    // The list scrolls itself, so the handle sees its rows (`bounds_for_item`, which the DM list's virtualizer
    // reads). Its items keep their height because `ui::col` does; a column item that may shrink (`min_h_0`)
    // would squeeze inside it.
    div()
        .relative()
        .flex_1()
        .min_h_0()
        .child(list.size_full().overflow_y_scroll().lock_scroll_axis().track_scroll(scroll))
        .vertical_scrollbar(scroll)
}

/// A list that scrolls inside a fixed box, its top and bottom edges fading into `surface` wherever there is
/// more to scroll to: a short box of rows doesn't look scrollable on its own, and the fade says it is.
// How far a scroll area's edge fade reaches in.
const FADE_EDGE: f32 = 32.;

fn scroll_fade(list: Stateful<Div>, scroll: &gpui_kit::ScrollHandle, surface: Hsla) -> Div {
    // gpui's offset runs negative as you scroll down; max_offset is positive.
    let (scrolled, max) = (-f32::from(scroll.offset().y), f32::from(scroll.max_offset().y));
    let edge = |top: bool| {
        let fade = div().absolute().left_0().right_0().h(px(FADE_EDGE)).bg(linear_gradient(if top { 180. } else { 0. }, linear_color_stop(surface, 0.), linear_color_stop(surface.opacity(0.), 1.)));
        if top { fade.top_0() } else { fade.bottom_0() }
    };
    // A column whose list may shrink: boxed in by a parent (a popover at its height cap), the list scrolls
    // inside the box; without `min_h_0` it kept its content's height and drew on over whatever came next.
    div()
        .relative()
        .flex()
        .flex_col()
        .flex_shrink(1.)
        .min_h_0()
        .min_w_0()
        .child(list.min_h_0().min_w_0().overflow_y_scroll().track_scroll(scroll))
        .children((scrolled > 1.).then(|| edge(true)))
        .children((scrolled < max - 1.).then(|| edge(false)))
        .vertical_scrollbar(scroll)
}

thread_local! {
    // Labels whose text overflowed their box when last painted, by key; they show the full text on hover.
    static CLIPPED: std::cell::RefCell<std::collections::HashSet<SharedString>> = Default::default();
}

/// A one-line label that truncates with an ellipsis and, when it does, shows its full text in a tooltip.
/// It measures its text against its own width as it paints, so the tooltip appears from the next frame on
/// and only for labels that are actually cut. `key` must be unique among labels on screen.
pub fn truncating(key: impl Into<SharedString>, text: impl Into<SharedString>) -> Stateful<Div> {
    let (key, text): (SharedString, SharedString) = (key.into(), text.into());
    let clipped = CLIPPED.with(|c| c.borrow().contains(&key));
    let (measure_key, measure_text) = (key.clone(), text.clone());
    let measure = gpui_kit::canvas(|_, _, _| {}, move |bounds, _, window, _| {
        let style = window.text_style();
        let size = style.font_size.to_pixels(window.rem_size());
        let width = window.text_system().layout_line(&measure_text, size, &[style.to_run(measure_text.len())], None).width;
        let over = width > bounds.size.width + px(0.5);
        CLIPPED.with(|c| {
            let mut c = c.borrow_mut();
            if over {
                c.insert(measure_key.clone());
            } else {
                c.remove(&measure_key);
            }
        });
    })
    .absolute()
    .top_0()
    .left_0()
    .size_full();
    div()
        .id(ElementId::Name(key))
        .relative()
        .min_w_0()
        .truncate()
        .child(text.clone())
        .child(measure)
        .when(clipped, |d| gpui_kit::StatefulInteractiveElement::tooltip(d, move |window, cx| gpui_kit::component::tooltip::Tooltip::new(text.clone()).build(window, cx)))
}

// A role: its colour as a dot and a light tint of the capsule. The text keeps the normal ink, since role
// colours are often too pale to read on their own tint.
pub fn role_chip(name: impl Into<SharedString>, color: Hsla, cx: &App) -> Div {
    let tint = if dark(cx) { 0.2 } else { 0.14 };
    pill(cx).bg(color.opacity(tint)).child(div().size(px(10.)).rounded_full().bg(color)).child(name.into())
}

// The role chip's capsule, for a lead mark other than a colour dot (a permission's shield).
pub fn pill(cx: &App) -> Div {
    div()
        .h(px(24.))
        .px(px(8.))
        .flex_none()
        .flex()
        .items_center()
        .gap(px(6.))
        .squircle(RADIUS_XS)
        .bg(palette::selected(cx))
        .text_color(palette::text(cx))
        .text_size(px(12.))
        .font_weight(FontWeight::MEDIUM)
        .whitespace_nowrap()
}

// What a key does, after its caps: "[Esc] Cancel".
pub fn key_hint(caps: impl IntoElement, label: impl Into<SharedString>, cx: &App) -> Div {
    div().flex_none().flex().items_center().gap(px(6.)).text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(palette::muted(cx)).child(caps).child(label.into())
}

// The segmented thumb's lift: a soft drop plus, on dark, a lit top edge; on light, a hairline.
pub(crate) fn seg_lift(cx: &App) -> Vec<BoxShadow> {
    let shade = palette::shade(cx);
    if dark(cx) {
        return vec![shadow(shade.opacity(0.4), 0., 1., 3., 0., false), shadow(gpui_kit::white().opacity(0.14), 0., 0.5, 0., 0., true)];
    }
    vec![shadow(shade.opacity(0.2), 0., 1., 3., 0., false), shadow(shade.opacity(0.1), 0., 0., 0., 0.5, false)]
}

// What floats (menus, popovers, toasts): a long soft drop and a hairline ring in place of a border.
pub fn shadow_pop(cx: &App) -> Vec<BoxShadow> {
    shadow_pop_on(palette::line_strong(cx), cx)
}

// The pop shadow with its hairline in `ring`, for a scope with its own line colour (the call stage).
pub fn shadow_pop_on(ring: Hsla, cx: &App) -> Vec<BoxShadow> {
    let drop = palette::shade(cx).opacity(if dark(cx) { 0.45 } else { 0.16 });
    vec![shadow(drop, 0., 12., 32., 0., false), shadow(ring, 0., 0., 0., 1., false)]
}

pub fn shadow(color: Hsla, x: f32, y: f32, blur: f32, spread: f32, inset: bool) -> BoxShadow {
    BoxShadow { color, offset: point(px(x), px(y)), blur_radius: px(blur), spread_radius: px(spread), inset }
}

// A setting that applies at once: its title and a line of detail, the switch at the end. The whole row
// is the hit area and fills on hover, and holding the row swells the switch's knob; the caller toggles
// on click.
pub fn toggle_row(id: impl Into<ElementId>, title: impl Into<SharedString>, detail: Option<SharedString>, on: bool, window: &mut Window, cx: &mut App) -> Control {
    let id: ElementId = id.into();
    let pressed = control::pressed(&id, window, cx);
    let switch = switch::track(div(), &control::part(&id, "switch"), on, pressed, window, cx);
    control::choice(id, cx).child(choice_text(title.into(), detail, cx)).child(switch)
}

// One of a set to pick from: the check or radio first, then its title and detail.
pub fn pick_row(id: impl Into<ElementId>, mark: impl IntoElement, title: impl Into<SharedString>, detail: Option<SharedString>, cx: &App) -> Control {
    control::choice(id, cx).child(mark).child(choice_text(title.into(), detail, cx))
}

// A choice whose kind has an icon (a channel type, a place): the icon leads the title, as in Create Channel.
pub fn pick_row_icon(id: impl Into<ElementId>, mark: impl IntoElement, icon: Icon, title: impl Into<SharedString>, detail: Option<SharedString>, cx: &App) -> Control {
    let title = div().flex().items_center().gap(px(6.)).child(icon.size(px(18.)).flex_none()).child(title.into());
    control::choice(id, cx).child(mark).child(choice_text(title, detail, cx))
}

fn choice_text(title: impl IntoElement, detail: Option<SharedString>, cx: &App) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .child(div().font_weight(FontWeight::NORMAL).text_color(palette::strong(cx)).child(title))
        .when_some(detail, |d, detail| d.child(div().text_size(px(12.)).text_color(palette::muted(cx)).child(detail)))
}

// Speaking: a 2px ring in `color` (presence green; the accent while a soundboard sound plays) 1px clear of a face
// `size` across, its gap left clear so it reads over any surface, a sidebar's material included. Lay it over the
// face inside a relative parent.
// Keywords: speaking ring, talking, voice, avatar ring, soundboard
pub fn speaking_ring(size: f32, color: Hsla) -> Div {
    div().absolute().top(px(-SPEAKING_CLEARANCE)).left(px(-SPEAKING_CLEARANCE)).size(px(size + 2. * SPEAKING_CLEARANCE)).rounded_full().border_2().border_color(color)
}

// How far a speaking ring's outer edge sits from the face: its 2px stroke and a 1px clear gap.
const SPEAKING_CLEARANCE: f32 = 3.;

// Overlapping avatars, each ringed in `ring` (the surface colour) so they read apart.
fn avatar_stack(urls: impl IntoIterator<Item = String>, size: f32, ring: Hsla) -> Div {
    stacked(urls.into_iter().map(move |url| avatar(url, size).into_any_element()), size, ring)
}

// Avatars of one `size` (photos, monograms, a "+3"), overlapped 6px and ringed in the surface's colour.
// Placed absolutely in a box sized to the overlap, not as a flex row with -6px margins: taffy 0.13's flex
// intrinsic sizing reads a negative margin as the item asking to shrink below its basis, so such a row
// measures too narrow (four 24px avatars at -6px measure 0 wide, at -1px one avatar wide) and whatever
// follows slides underneath.
fn stacked(avatars: impl IntoIterator<Item = AnyElement>, size: f32, ring: Hsla) -> Div {
    let avatars: Vec<AnyElement> = avatars.into_iter().collect();
    let step = size - 6.;
    let width = size + step * avatars.len().saturating_sub(1) as f32;
    div().relative().flex_none().w(px(width)).h(px(size)).children(avatars.into_iter().enumerate().map(move |(i, avatar)| {
        div().absolute().top_0().left(px(step * i as f32)).size(px(size)).child(gap(ring, 2.)).child(avatar)
    }))
}

// Each tumbled face's tilt in degrees and how far it drops, and how far a hop lifts it. The faces sit 2px lower so
// the highest still clears the box's top.
const TUMBLE_POSES: [(f32, f32); 3] = [(-10., -1.), (8., 2.), (-5., -2.)];
const TUMBLE_ROOM: f32 = 2.;
const TUMBLE_HOP_LIFT: f32 = 5.;
const TUMBLE_HOP: Duration = Duration::from_millis(360);
// Each face starts its hop this share of the hop after the one before.
const TUMBLE_HOP_STAGGER: f32 = 0.17;

// Up to three faces as `stacked`, but loose: each ringed face tilted and dropped a little, its ring with it. With
// `hop`, a key that changes each time, they hop one after another.
fn tumbled(avatars: impl IntoIterator<Item = AnyElement>, size: f32, ring: Hsla, hop: Option<ElementId>) -> Div {
    let avatars: Vec<AnyElement> = avatars.into_iter().take(TUMBLE_POSES.len()).collect();
    let step = size - 6.;
    let width = size + step * avatars.len().saturating_sub(1) as f32;
    div().relative().flex_none().w(px(width)).h(px(size + 2. * TUMBLE_ROOM)).children(avatars.into_iter().zip(TUMBLE_POSES).enumerate().map(move |(i, (avatar, (tilt, drop)))| {
        let rest = TUMBLE_ROOM + drop;
        let face = div().absolute().top(px(rest)).left(px(step * i as f32)).size(px(size)).rotate(gpui_kit::Radians(tilt.to_radians())).child(gap(ring, 2.)).child(avatar);
        match hop.clone() {
            None => face.into_any_element(),
            Some(key) => face
                .with_animation(ElementId::NamedInteger(SharedString::from(format!("{key}")), i as u64), Animation::new(TUMBLE_HOP), move |face, t| {
                    let local = ((t - i as f32 * TUMBLE_HOP_STAGGER) / (1. - 2. * TUMBLE_HOP_STAGGER)).clamp(0., 1.);
                    face.top(px(rest - TUMBLE_HOP_LIFT * (local * std::f32::consts::PI).sin()))
                })
                .into_any_element(),
        }
    }))
}

// At most `cap` faces; past that the last slot becomes a "+n" chip in `more_fill`, so the stack stays a
// glance, not a roster.
fn capped_stack(people: &[Entry], cap: usize, size: f32, ring: Hsla, more_fill: Hsla, more_ink: Hsla) -> Div {
    let shown = if people.len() > cap { cap - 1 } else { people.len() };
    let more = people.len() - shown;
    // No photo: the name's monogram, never an empty ring.
    let faces = people[..shown].iter().map(|p| match p.icon.is_empty() {
        true => monogram(&p.name, size).into_any_element(),
        false => avatar(p.icon.clone(), size).into_any_element(),
    });
    let more_chip = (more > 0).then(|| {
        div()
            .size(px(size))
            .rounded_full()
            .bg(more_fill)
            .text_color(more_ink)
            .text_size(px((size * 0.43).round().max(11.)))
            .font_weight(FontWeight::SEMIBOLD)
            .flex()
            .items_center()
            .justify_center()
            .child(format!("+{more}"))
            .into_any_element()
    });
    stacked(faces.chain(more_chip), size, ring)
}

// A capped stack whose "+n" isn't a dead end: hovering it lists everyone, under `title`.
#[allow(clippy::too_many_arguments)]
fn listed_stack(id: impl Into<ElementId>, title: impl Into<SharedString>, people: Vec<Entry>, cap: usize, size: f32, ring: Hsla, more_fill: Hsla, more_ink: Hsla) -> Stateful<Div> {
    let el = div().id(id).flex_none().child(capped_stack(&people, cap, size, ring, more_fill, more_ink));
    match people.len() > cap {
        true => overflow_list(el, title, people),
        false => el,
    }
}

// A floating surface (menu, popover, picker): rounded, ringed and shadowed, with its content inset so
// nothing reaches the rounded edge. A menu card is `surface(cx).w(px(248.))`.
// Keywords: popover, card, menu, panel, popup, picker
fn surface(cx: &App) -> Div {
    div().squircle(RADIUS_LG).bg(palette::surface(palette::Level::Overlay, cx)).shadow(shadow_pop(cx)).p(px(SURFACE_INSET)).flex().flex_col().gap(px(1.))
}

// A bar that floats over a page's foot (unsaved changes, bulk actions): the overlay card at the settings
// column's width. It occludes, so the rows under it never take its hover or clicks.
fn floating_bar(id: impl Into<ElementId>, cx: &App) -> Stateful<Div> {
    div()
        .id(id.into())
        .occlude()
        .w_full()
        .max_w(px(SETTINGS_WIDTH))
        .py(px(10.))
        .pl(px(16.))
        .pr(px(10.))
        .squircle(RADIUS_LG)
        .bg(palette::surface(palette::Level::Overlay, cx))
        .shadow(shadow_pop(cx))
        .flex()
        .items_center()
        .gap(px(12.))
}

// Docks a floating bar 16px above the foot of the nearest relative parent, centred, rising in.
pub fn foot_dock(bar: impl IntoElement, id: impl Into<ElementId>) -> AnimationElement<Div> {
    rise(div().absolute().bottom(px(16.)).left(px(40.)).right(px(40.)).flex().justify_center().child(bar), id, Duration::ZERO)
}

// The one entrance of every floating surface (selects, menus, popovers, pickers, hover cards, tooltips): a fade with
// a slight grow from 0.97 over the hover timing, after `delay` (a submenu's intent delay). It grows from the top-left
// corner unless the caller set a `transform_origin` toward its trigger. No overshoot, no tilt.
pub fn rise<E: IntoElement + Styled + 'static>(mut el: E, id: impl Into<ElementId>, delay: Duration) -> AnimationElement<E> {
    if el.style().transform_origin.x.is_none() {
        el = el.transform_origin(point(relative(0.), relative(0.)));
    }
    let lead = delay.as_secs_f32() / (delay + DUR_HOVER).as_secs_f32();
    el.with_animation(id, Animation::new(delay + DUR_HOVER), move |el, t| {
        let t = motion::ease_out().sample(((t - lead) / (1. - lead)).clamp(0., 1.));
        // Untransformed once settled, so a resting surface's text stays pixel-snapped and crisp.
        match t < 1. {
            true => el.opacity(t).scale(0.97 + 0.03 * t),
            false => el,
        }
    })
}

// A transform origin at one of an element's corners: where a floating surface rises from, toward its trigger.
pub fn corner(right: bool, bottom: bool) -> gpui_kit::Point<gpui_kit::DefiniteLength> {
    point(relative(if right { 1. } else { 0. }), relative(if bottom { 1. } else { 0. }))
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Notice {
    Accent,
    Info,
    Warning,
    Danger,
    Success,
}

// An inline notice inside the view it's about: a tinted surface, a leading icon, a title and a line.
// An action button, if any, goes last and centres itself.
fn callout(kind: Notice, glyph: Glyph, title: impl Into<SharedString>, body: impl Into<SharedString>, cx: &App) -> Div {
    let (tone, tint) = notice_colors(kind, cx);
    callout_frame(tone, tint, glyph).child(callout_text(title, body, cx))
}

// A callout whose actions sit under its text (`actions` is laid out by the caller), for notices that
// offer more than one way on.
fn callout_with(kind: Notice, glyph: Glyph, title: impl Into<SharedString>, body: impl Into<SharedString>, actions: impl IntoElement, cx: &App) -> Div {
    let (tone, tint) = notice_colors(kind, cx);
    callout_frame(tone, tint, glyph).child(callout_text(title, body, cx).child(actions))
}

fn notice_colors(kind: Notice, cx: &App) -> (Hsla, Hsla) {
    match kind {
        Notice::Accent => (palette::accent_ink(cx), palette::accent_soft(cx)),
        Notice::Info => (palette::info_ink(cx), palette::info_tint()),
        Notice::Warning => (palette::warning_ink(cx), palette::warning_tint()),
        Notice::Danger => (palette::danger_ink(cx), palette::danger_tint()),
        Notice::Success => (palette::positive_ink(cx), palette::success_tint()),
    }
}

fn callout_frame(tone: Hsla, tint: Hsla, glyph: Glyph) -> Div {
    div()
        .w_full()
        .py(px(12.))
        .px(px(14.))
        .squircle(RADIUS_LG)
        .bg(tint)
        .flex()
        .gap(px(12.))
        .items_start()
        .child(div().mt(px(1.)).text_color(tone).flex_none().child(Icon::new(glyph).size(px(20.))))
}

fn callout_text(title: impl Into<SharedString>, body: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .text_size(px(14.))
        .child(div().font_weight(FontWeight::MEDIUM).text_color(palette::strong(cx)).child(title.into()))
        .child(div().text_color(palette::text(cx)).child(body.into()))
}

// A toast: one line (and an optional detail) on the floating surface, rising in over 240ms from 8px lower
// and 0.97. GAP: the design also un-blurs it from 4px (`filter: blur`); gpui has no element blur.
fn toast(id: impl Into<ElementId>, glyph: Glyph, ink: Hsla, title: impl Into<SharedString>, detail: Option<SharedString>, cx: &App) -> AnyElement {
    toast_with(id, glyph, ink, title, detail, None, cx)
}

// A toast with its one action (Undo) at the end.
fn toast_with(id: impl Into<ElementId>, glyph: Glyph, ink: Hsla, title: impl Into<SharedString>, detail: Option<SharedString>, action: Option<AnyElement>, cx: &App) -> AnyElement {
    let (strong, muted) = (palette::strong(cx), palette::muted(cx));
    div()
        .relative()
        .w_full()
        .max_w(px(380.))
        .flex()
        .items_center()
        .gap(px(12.))
        .py(px(10.))
        .pr(px(10.))
        .pl(px(14.))
        .squircle(RADIUS_LG)
        .bg(palette::surface(palette::Level::Overlay, cx))
        .shadow(shadow_pop(cx))
        .child(div().flex_none().text_color(ink).child(Icon::new(glyph).size(px(20.))))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .text_size(TEXT_SM)
                .line_height(LINE_SM)
                .font_weight(FontWeight::NORMAL)
                .text_color(strong)
                .child(title.into())
                .when_some(detail, |d, detail| d.child(div().text_size(px(12.)).font_weight(FontWeight::NORMAL).text_color(muted).child(detail))),
        )
        .children(action)
        .with_animation(id, Animation::new(Duration::from_millis(240)).with_easing(|t| motion::ease_out().sample(t)), |toast, t| toast.opacity(t).translate_y(px(8. * (1. - t))).scale(0.97 + 0.03 * t))
        .into_any_element()
}

// An empty or waiting state: spot art (the mascot, or an illustration where Discord leads with one), what's
// missing, and room for one action.
fn empty_state(id: &'static str, art: impl Into<Art>, title: impl Into<SharedString>, body: impl Into<SharedString>, cx: &App) -> Div {
    let art = match art.into() {
        Art::Mascot(mood) => mascot::mascot_at(id, mood, 0.6, cx),
        Art::Illustration(art) => img(art.path()).w(px(200.)).h(px(150.)).into_any_element(),
    };
    // Centred in the space it empties (`flex_1` in a column that has room), with its own type sizes so the
    // surface around it can't change how it reads.
    div()
        .flex()
        .flex_col()
        .flex_1()
        .items_center()
        .justify_center()
        .gap_2()
        .py_8()
        .px_4()
        .text_center()
        .child(div().pb_2().child(art))
        .child(div().text_size(TEXT_MD).line_height(LINE_LG).font_weight(FontWeight::SEMIBOLD).text_color(palette::strong(cx)).child(title.into()))
        .child(div().max_w(px(320.)).text_size(TEXT_SM).line_height(LINE_SM).text_color(palette::muted(cx)).child(body.into()))
}

pub enum Art {
    Mascot(mascot::Mood),
    Illustration(Illustration),
}

impl From<mascot::Mood> for Art {
    fn from(mood: mascot::Mood) -> Self {
        Self::Mascot(mood)
    }
}

impl From<Illustration> for Art {
    fn from(art: Illustration) -> Self {
        Self::Illustration(art)
    }
}

// A squircle holding an icon, for row leads and settings.
fn icon_tile(glyph: Glyph, fill: Hsla, ink: Hsla) -> Div {
    div().size(px(36.)).flex_none().squircle(RADIUS_MD).bg(fill).text_color(ink).flex().items_center().justify_center().child(Icon::new(glyph).size(px(20.)))
}

// The mini wave: three bars, the mark for speaking, typing, loading and live.
fn bars(id: impl Into<ElementId>, color: Hsla, height: f32) -> AnyElement {
    // Three 3px bars and the two 2px gaps between them.
    let size = gpui_kit::StyleRefinement::default().w(px(13.)).h(px(height)).flex_none();
    Looping::new(id, size, Duration::from_millis(900), (color, height), |&(color, height), t| {
        div().h(px(height)).flex().items_center().gap(px(2.)).children([0.55_f32, 1., 0.7].iter().enumerate().map(move |(i, base)| {
            let phase = (t * std::f32::consts::TAU + i as f32 * 2.1).sin().abs();
            div().w(px(3.)).h(px(height * base * (0.35 + 0.65 * phase))).rounded_full().bg(color)
        }))
        .into_any_element()
    })
    .into_any_element()
}

// An image placed against a rounded container's edge, rounded to `corners` itself because gpui
// can't clip children to rounded corners.
pub fn media(source: impl Into<ImageSource>, corners: Corners<Pixels>) -> Img {
    edge(img(source), corners)
}

// Corner sets for `media` and edge strips: all four, or only the top or bottom pair.
pub fn all(radius: f32) -> Corners<Pixels> {
    Corners::all(px(radius))
}

pub fn top(radius: f32) -> Corners<Pixels> {
    Corners { top_left: px(radius), top_right: px(radius), bottom_left: px(0.), bottom_right: px(0.) }
}

pub fn left(radius: f32) -> Corners<Pixels> {
    Corners { top_left: px(radius), top_right: px(0.), bottom_left: px(radius), bottom_right: px(0.) }
}

// A strip (header, footer, scroll area) that runs edge to edge of a rounded container, rounded to
// match on the corners it touches, in the container's squircle.
pub fn edge<E: Styled>(el: E, corners: Corners<Pixels>) -> E {
    el.rounded_tl(corners.top_left).rounded_tr(corners.top_right).rounded_bl(corners.bottom_left).rounded_br(corners.bottom_right).corner_shape(SQUIRCLE)
}

fn dark(cx: &App) -> bool {
    crate::palette::is_dark(cx)
}

// CSS `color-mix` in sRGB: `t` of `to` over `from`, for fills that follow a transition. Premultiplied, as CSS
// is: straight channels would carry an opaque fill fading to a faint white wash through a bright half-white grey.
pub fn mix(from: Hsla, to: Hsla, t: f32) -> Hsla {
    let (a, b) = (gpui_kit::Rgba::from(from), gpui_kit::Rgba::from(to));
    let lerp = |x: f32, y: f32| x + (y - x) * t;
    let alpha = lerp(a.a, b.a);
    if alpha <= 0. {
        return gpui_kit::Rgba { r: 0., g: 0., b: 0., a: 0. }.into();
    }
    let channel = |x: f32, y: f32| lerp(x * a.a, y * b.a) / alpha;
    gpui_kit::Rgba { r: channel(a.r, b.r), g: channel(a.g, b.g), b: channel(a.b, b.b), a: alpha }.into()
}

// `wash` (a translucent hover, selected or card fill) laid solid over `surface`: the colour a row shows in that
// state, which an avatar's presence ring takes to read cut out of the face.
// Keywords: composite, blend, flatten, solid hover colour, cutout ring, status ring background
pub fn over(surface: Hsla, wash: Hsla) -> Hsla {
    mix(surface, wash.opacity(1.), wash.a)
}

// Scales an element by `x` and `y` about its transform origin: gpui's `scale` builder is uniform only.
fn stretch<E: Styled>(mut el: E, x: f32, y: f32) -> E {
    el.style().scale = SizeRefinement { width: Some(x), height: Some(y) };
    el
}

#[cfg(test)]
mod tests {
    #[test]
    fn mix_fades_an_opaque_fill_to_a_faint_wash_without_brightening() {
        let (fill, wash) = (gpui_kit::Rgba { r: 0.2, g: 0.2, b: 0.2, a: 1. }, gpui_kit::Rgba { r: 1., g: 1., b: 1., a: 0.06 });
        let half = gpui_kit::Rgba::from(super::mix(fill.into(), wash.into(), 0.5));
        // Over a 0.15 grey page: straight channels gave ~0.39 at the halfway point, a visible flash.
        let shown = half.r * half.a + 0.15 * (1. - half.a);
        assert!((shown - 0.2).abs() < 0.02, "halfway shows {shown}");
        assert_eq!(super::mix(fill.into(), fill.into(), 0.3), gpui_kit::Hsla::from(fill));
    }
}
