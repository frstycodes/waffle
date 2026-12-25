// Waffle's winter edition: everyone wears a hat (`hatted`), and a small cast stands on the composer's top edge: a
// tree, a gingerbread man, a candy cane and a snowman, with a reindeer that walks after the pointer along it. The
// Christmas chat wallpaper comes on with it (wallpaper.rs). The cast is one layer over the columns (`Winter`,
// view.rs), a cached view of its own, so a reindeer frame redraws that layer alone, and only while it
// moves; an unfocused window, or reduced motion, draws nothing for it at all.
//
// The composer marks where it was laid out with `anchor`; the layer reads that, so the columns never redraw for it.
use std::{
    cell::{Cell, RefCell},
    sync::atomic::{AtomicBool, Ordering},
    thread::LocalKey,
};

use chrono::Datelike;
use gpui_kit::{AnyElement, App, Bounds, IntoElement, Pixels, Styled, WeakEntity, canvas, div, img, prelude::*, px};

mod deer;
mod intro;
mod view;

pub use intro::Intro;
pub use view::Winter;

// The column that draws the composer (part.rs names it).
const COMPOSER_COLUMN: &str = "Main column";
// How tall the cast stands above the composer, px: the feed ends this far above it so no message is covered.
const SHELF: f32 = 52.;

#[derive(Clone, Copy)]
struct Mark {
    bounds: Bounds<Pixels>,
    // Its column rendered since this was recorded; dropped if the next layout doesn't record it again.
    doubted: bool,
}

thread_local! {
    static COMPOSER: Cell<Option<Mark>> = const { Cell::new(None) };
    // The side panel while it floats over the chat, and so over the cast.
    static COVER: Cell<Option<Mark>> = const { Cell::new(None) };
    static LAYER: RefCell<Option<WeakEntity<Winter>>> = const { RefCell::new(None) };
}

static ON: AtomicBool = AtomicBool::new(false);

// Turns the edition on or off from the switch in Settings; out of season it stays off.
pub fn set_on(pref: bool) {
    ON.store(pref && in_season(chrono::Local::now().date_naive()), Ordering::Relaxed);
}

pub fn active() -> bool {
    ON.load(Ordering::Relaxed)
}

// The room the feed leaves above the composer for the cast.
pub fn shelf() -> f32 {
    if active() { SHELF } else { 0. }
}

// The season `day` falls in, named for its December: 3 January belongs to the one that began the December before.
pub(crate) fn season(day: chrono::NaiveDate) -> i32 {
    if day.month() == 1 { day.year() - 1 } else { day.year() }
}

// 1 December to 6 January, local time.
pub(crate) fn in_season(day: chrono::NaiveDate) -> bool {
    day.month() == 12 || (day.month() == 1 && day.day() <= 6)
}

// Marks the composer (the positioned element it's a child of) as where the cast stands.
pub fn anchor() -> AnyElement {
    mark(&COMPOSER)
}

// Marks a panel floating over the chat (the positioned element it's a child of): the cast, drawn over the columns,
// stops at its left edge.
pub fn cover() -> AnyElement {
    mark(&COVER)
}

fn mark(slot: &'static LocalKey<Cell<Option<Mark>>>) -> AnyElement {
    if !active() {
        return div().into_any_element();
    }
    canvas(move |bounds, _, cx| record(slot, bounds, cx), |_, _, _, _| {}).absolute().inset_0().into_any_element()
}

// Keeps where the marked element was laid out; a move tells the layer, which may not be drawing frames (an unfocused
// window).
fn record(slot: &'static LocalKey<Cell<Option<Mark>>>, bounds: Bounds<Pixels>, cx: &mut App) {
    let old = slot.replace(Some(Mark { bounds, doubted: false }));
    if old.is_none_or(|old| old.bounds != bounds) {
        poke(cx);
    }
}

fn poke(cx: &mut App) {
    if let Some(layer) = LAYER.with(|l| l.borrow().clone()) {
        cx.defer(move |cx| {
            layer.update(cx, |_, cx| cx.notify()).ok();
        });
    }
}

// Called as `column` renders: if it no longer lays out the composer, the cast is gone after this frame, and so is what
// covered it.
pub fn forget(column: &str, cx: &mut App) {
    if !active() || column != COMPOSER_COLUMN {
        return;
    }
    for slot in [&COMPOSER, &COVER] {
        if let Some(mark) = slot.get() {
            slot.set(Some(Mark { doubted: true, ..mark }));
            poke(cx);
        }
    }
}

fn composer() -> Option<Bounds<Pixels>> {
    seen(&COMPOSER)
}

fn covered() -> Option<Bounds<Pixels>> {
    seen(&COVER)
}

// A marked element as the layer sees it this frame; a doubted mark seen twice is dropped.
fn seen(slot: &'static LocalKey<Cell<Option<Mark>>>) -> Option<Bounds<Pixels>> {
    let mark = slot.get()?;
    if mark.doubted {
        slot.set(None);
    }
    Some(mark.bounds)
}

const HATS: &str = "illustrations/winter/hats.png";
// Every hat's brim, measured in its 512px master cell: centred at x 255, about 310 wide, its bottom at y 360.
const BRIM: (f32, f32, f32) = (255., 310., 360.);
const HAT_STYLES: usize = 6;
// The red Santa hat's cell in hats.png.
const SANTA: usize = 0;

// `avatar` (`size` across) wearing one of the season's hats, picked by `who` so a person keeps theirs. The brim
// wraps just past the head and sits 30% down it, so the face still shows.
pub fn hatted(avatar: impl IntoElement, size: f32, who: &str) -> AnyElement {
    if !active() {
        return avatar.into_any_element();
    }
    let style = who.bytes().fold(0usize, |n, b| n.wrapping_mul(31).wrapping_add(b as usize)) % HAT_STYLES;
    let k = size * 1.08 / BRIM.1;
    let cell = 512. * k;
    let (left, top) = (size * 0.5 - BRIM.0 * k, size * 0.3 - BRIM.2 * k);
    div().relative().flex_none().child(avatar).child(sprite(HATS, style, HAT_STYLES, cell, cell, left, top)).into_any_element()
}

// The Santa hat seated on a `size` tile (the app icon), cocked to the right: its brim spans the tile's top, wrapping
// just past both edges, and covers the top quarter. `fall` drops it on: 0 is a tile's height above and unseen, 1
// seated; past 1 it squashes down.
pub(crate) fn corner_hat(tile: impl IntoElement, size: f32, fall: f32) -> AnyElement {
    let k = size * 1.1 / BRIM.1;
    let cell = 512. * k;
    let (left, top) = (size * 0.55 - BRIM.0 * k, size * 0.3 - BRIM.2 * k - size * (1. - fall));
    let hat = sprite(HATS, SANTA, HAT_STYLES, cell, cell, left, top).rotate(gpui_kit::radians(0.18)).opacity((fall * 4.).clamp(0., 1.));
    div().relative().flex_none().child(tile).child(hat).into_any_element()
}

// Cell `cell` of a sheet of `cells` square cells, drawn `w` by `h` at (`x`, `y`) in its positioned parent.
fn sprite(path: &'static str, cell: usize, cells: usize, w: f32, h: f32, x: f32, y: f32) -> gpui_kit::Div {
    let strip = img(path).absolute().top_0().left(px(-(cell as f32) * w)).w(px(w * cells as f32)).h(px(h));
    div().absolute().left(px(x)).top(px(y)).w(px(w)).h(px(h)).overflow_hidden().child(strip)
}

// The art, sized for drawing at 2x (the masters beside them are 512px cells).
pub const ASSETS: [(&str, &[u8]); 17] = [
    ("illustrations/winter/hats.png", include_bytes!("../assets/illustrations/winter/app/hats.png")),
    ("illustrations/winter/decor.png", include_bytes!("../assets/illustrations/winter/app/decor.png")),
    ("illustrations/winter/tree.png", include_bytes!("../assets/illustrations/winter/app/tree.png")),
    ("illustrations/winter/snowman.png", include_bytes!("../assets/illustrations/winter/app/snowman.png")),
    ("illustrations/winter/reindeer-run.png", include_bytes!("../assets/illustrations/winter/app/reindeer-run.png")),
    ("illustrations/winter/reindeer-walk.png", include_bytes!("../assets/illustrations/winter/app/reindeer-walk.png")),
    ("illustrations/winter/reindeer-poses.png", include_bytes!("../assets/illustrations/winter/app/reindeer-poses.png")),
    ("illustrations/winter/reindeer-play.png", include_bytes!("../assets/illustrations/winter/app/reindeer-play.png")),
    ("illustrations/winter/reindeer-run-left.png", include_bytes!("../assets/illustrations/winter/app/reindeer-run-left.png")),
    ("illustrations/winter/reindeer-walk-left.png", include_bytes!("../assets/illustrations/winter/app/reindeer-walk-left.png")),
    ("illustrations/winter/reindeer-poses-left.png", include_bytes!("../assets/illustrations/winter/app/reindeer-poses-left.png")),
    ("illustrations/winter/reindeer-play-left.png", include_bytes!("../assets/illustrations/winter/app/reindeer-play-left.png")),
    // The intro's, drawn far larger.
    ("illustrations/winter/reindeer-run-intro.png", include_bytes!("../assets/illustrations/winter/app/reindeer-run-intro.png")),
    ("illustrations/winter/bulbs.png", include_bytes!("../assets/illustrations/winter/app/bulbs.png")),
    ("illustrations/winter/stockings.png", include_bytes!("../assets/illustrations/winter/app/stockings.png")),
    ("illustrations/winter/tree-intro.png", include_bytes!("../assets/illustrations/winter/app/tree-intro.png")),
    ("illustrations/winter/snowman-intro.png", include_bytes!("../assets/illustrations/winter/app/snowman-intro.png")),
];

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;

    use super::*;

    #[test]
    fn the_season_runs_from_december_to_twelfth_night() {
        let day = |m, d| NaiveDate::from_ymd_opt(2026, m, d).expect("a real date");
        assert!(in_season(day(12, 1)) && in_season(day(1, 6)));
        assert!(!in_season(day(1, 7)) && !in_season(day(11, 30)));
    }

    #[test]
    fn every_winter_asset_is_a_png() {
        for (path, bytes) in ASSETS {
            assert!(bytes.starts_with(b"\x89PNG"), "{path}");
        }
    }
}
