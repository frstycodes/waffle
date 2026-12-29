// The design's scales (design/tokens.css) in Rust; keep the two in step. Colours live in `palette`, curves
// and springs in `motion`.
//
// Spacing has no constants here: the window's rem is 16px and nothing changes it, so gpui's own scale is the
// design's. `gap_0p5` 2px, `gap_1` 4px, `p_1p5` 6px, `gap_2` 8px, `px_2p5` 10px, `p_3` 12px, `gap_3p5` 14px,
// `p_4` 16px, `gap_6` 24px, `p_8` 32px, `p_12` 48px. The same steps exist for every padding, margin, gap
// and inset method (`px_3`, `mt_1p5`, `top_2`, …).
use std::time::Duration;

use gpui_kit::{CornerShape, Pixels, px};

// Type sizes. Xxs is the uppercase tag and badge size; the rest are tokens.css `--text-*`.
pub const TEXT_XXS: Pixels = px(10.);
pub const TEXT_XS: Pixels = px(12.);
// A row's second line: descriptions, hints, topics.
pub const TEXT_DETAIL: Pixels = px(13.);
pub const TEXT_SM: Pixels = px(14.);
// Discord's reading size in the composer, server rules and onboarding prompts.
pub const TEXT_LEAD: Pixels = px(15.);
pub const TEXT_MD: Pixels = px(16.);
pub const TEXT_LG: Pixels = px(20.);
pub const TEXT_XL: Pixels = px(28.);
// The one figure a page is about (how much space is free).
pub const TEXT_FIGURE: Pixels = px(40.);
// A full-window moment's headline (the winter welcome).
pub const TEXT_DISPLAY: Pixels = px(48.);

// Line heights, for `line_height(relative(..))`: titles, then running text.
pub const LEADING_TIGHT: f32 = 1.2;
pub const LEADING_BODY: f32 = 1.45;
// Fixed line heights, for `line_height(..)`, each named for the type size it usually sets.
pub const LINE_XS: Pixels = px(16.);
pub const LINE_DETAIL: Pixels = px(18.);
pub const LINE_SM: Pixels = px(20.);
pub const LINE_LEAD: Pixels = px(22.);
pub const LINE_LG: Pixels = px(24.);
pub const LINE_XL: Pixels = px(28.);
pub const LINE_FIGURE: Pixels = px(44.);

// Radius tiers: tags and tooltips, rows and menu items, controls, cards and tiles, dialogs. Sized for the
// squircle, whose curve hugs the corner tighter than a circular arc of the same radius. Applied with
// `Squircle::squircle`; people, status marks and pills stay `rounded_full`.
// The widths a dialog comes in: a confirm or a short form, the usual form, a form with a picker or two columns,
// and a browser (templates, a gallery). A dialog takes the step that fits; none carries a width of its own.
pub const DIALOG_SM: f32 = 440.;
pub const DIALOG_MD: f32 = 480.;
pub const DIALOG_LG: f32 = 560.;

// The one height scale every control shares (button, icon button, toggle, pill tab, field): 24 / 32 / 40.
pub const CONTROL_SM: f32 = 24.;
pub const CONTROL_MD: f32 = 32.;
pub const CONTROL_LG: f32 = 40.;
pub const RADIUS_XS: f32 = 8.;
pub const RADIUS_SM: f32 = 11.;
pub const RADIUS_MD: f32 = 14.;
pub const RADIUS_LG: f32 = 20.;
pub const RADIUS_XL: f32 = 28.;
// CSS `corner-shape: superellipse(1.4)`.
pub const SQUIRCLE: CornerShape = CornerShape::Superellipse(1.4);

// Glyph sizes, for `Icon::size`.
pub const ICON_XS: Pixels = px(12.);
pub const ICON_SM: Pixels = px(14.);
pub const ICON_MD: Pixels = px(16.);
pub const ICON_LG: Pixels = px(18.);
pub const ICON_XL: Pixels = px(20.);

// People, for `avatar` and the stacks built on it.
pub const AVATAR_XS: f32 = 16.;
pub const AVATAR_SM: f32 = 20.;
pub const AVATAR_MD: f32 = 24.;
pub const AVATAR_LG: f32 = 32.;
pub const AVATAR_XL: f32 = 40.;

// Rules, seams and rings.
pub const HAIRLINE: Pixels = px(1.);
pub const FOCUS_RING: Pixels = px(3.);
// Padding a surface keeps between its rounded edge and its rows.
pub const SURFACE_INSET: f32 = 6.;
// A menu row's side padding, the space between its icon, label and keys, and between two key caps.
pub const MENU_ROW_PAD: f32 = 10.;
pub const MENU_ROW_GAP: f32 = 10.;
// An action tile in a menu: its glyph over its name.
pub const MENU_TILE: f32 = 54.;
pub const KBD_GAP: f32 = 4.;
// The least a floating surface keeps from the window's edge.
pub const WINDOW_MARGIN: Pixels = px(8.);

// Motion durations (tokens.css `--dur-*`): press, hover, pop, panel.
pub const DUR_PRESS: Duration = Duration::from_millis(120);
pub const DUR_HOVER: Duration = Duration::from_millis(150);
pub const DUR_POP: Duration = Duration::from_millis(200);
pub const DUR_PANEL: Duration = Duration::from_millis(260);
// A hover roll's swap (Discord's HoverRoll).
pub const DUR_ROLL: Duration = Duration::from_millis(220);
// How long a scrollbar stays after the last scroll, once the pointer is off its strip.
pub const SCROLLBAR_HOLD: Duration = Duration::from_millis(700);

// Scrollbar thumb widths: resting, under the pointer, dragged. All sit `SCROLLBAR_INSET` in from the edge, so the
// thumb widens inward from the same line.
pub const SCROLLBAR_THIN: Pixels = px(3.);
pub const SCROLLBAR_HOVER: Pixels = px(6.);
pub const SCROLLBAR_ACTIVE: Pixels = px(8.);
pub const SCROLLBAR_INSET: Pixels = px(3.);
// How far a scrolling list fades out at an edge it runs on past.
pub const SCROLL_FADE: Pixels = px(32.);
