// A media player's pieces: art, a spinning record, the bars that mark what's playing, and transport glyphs drawn
// rather than taken from the icon font so they can move like SF Symbols (play and pause morph, skip slides its
// triangles through by layer, shuffle pulls a line back for Smart Shuffle's sparkle). Glyphs sit on Reicon's 24
// grid with round joins, as the icon set does.
use std::{f32::consts::PI, time::Duration};

use gpui_kit::{
    Animation, AnimationExt, AnyElement, App, Bounds, Div, ElementId, Hsla, IntoElement, ParentElement, PathBuilder, PathStyle, Pixels, Point, SharedString, StrokeOptions, Styled, Window,
    InteractiveElement,
    base::{Transition, transition},
    StyledImage, canvas, div, img, point, px,
};
use lyon_tessellation::{LineCap, LineJoin};

use super::{DUR_PANEL, DUR_ROLL, row};
use crate::{motion, palette};

// Reicon's stroke on its 24 grid, and the round edge a filled glyph gets so its corners come out soft.
const LINE: f32 = 2.;
const EDGE: f32 = 2.5;
const SKIP_RUN: Duration = Duration::from_millis(300);
// One turn of a record.
const TURN: Duration = Duration::from_millis(3600);

/// Shuffle's three modes, as music players show them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShuffleMode {
    Off,
    On,
    // Shuffled with recommendations mixed in (Spotify's Smart Shuffle): the glyph adds a sparkle.
    Smart,
}

// Cover art at `size`, square-cornered like a sleeve; the muted fill shows while it loads and when there is none.
// Keywords: album art, cover, artwork, thumbnail, song image, playlist cover
pub fn artwork(source: Option<SharedString>, size: f32) -> Div {
    div().size(px(size)).flex_none().overflow_hidden().bg(gpui_kit::black().opacity(0.25)).children(source.map(|s| img(s).size_full().object_fit(gpui_kit::ObjectFit::Cover)))
}

// `art` that shows a pen and `label` on a dark wash while hovered: a cover you can change by clicking it.
// Keywords: choose photo, edit cover, change artwork, upload image, hover to edit picture
pub fn art_edit(id: impl Into<SharedString>, art: Div, label: impl Into<SharedString>) -> gpui_kit::Stateful<Div> {
    let id = id.into();
    let wash = super::col()
        .absolute()
        .inset_0()
        .justify_center()
        .items_center()
        .gap_2()
        .bg(gpui_kit::black().opacity(0.55))
        .text_color(gpui_kit::white())
        .opacity(0.)
        .group_hover(id.clone(), |s| s.opacity(1.))
        .child(gpui_kit::component::Icon::new(crate::icons::Glyph::Pen).size(super::ICON_XXL))
        .child(div().text_size(super::TEXT_SM).font_weight(gpui_kit::FontWeight::SEMIBOLD).child(label.into()));
    div().id(ElementId::Name(id.clone())).group(id).relative().flex_none().cursor_pointer().child(art).child(wash)
}

// `art` with the playing bars over it on a dark wash, Spotify's mark for the song that's on.
// Keywords: now playing, current song, playing indicator, equalizer over cover
pub fn now_playing(art: Div, id: impl Into<SharedString>, playing: bool) -> Div {
    div().relative().flex_none().child(art).child(row().absolute().inset_0().justify_center().bg(gpui_kit::black().opacity(0.45)).child(equalizer(id, playing, palette::accent())))
}

// Three bars bouncing at their own paces while something plays, held still while it's paused.
// Keywords: equalizer, eq bars, playing bars, audio bars, now playing indicator, music
pub fn equalizer(id: impl Into<SharedString>, playing: bool, ink: Hsla) -> AnyElement {
    let id: SharedString = id.into();
    let bar = move |i: usize| {
        let rest = [0.5, 0.9, 0.65][i];
        let b = div().w(px(3.)).h(px(12. * rest)).rounded(px(1.5)).bg(ink);
        match playing {
            // Runs only while playing; a pause holds the bars where they rest.
            true => b.with_animation(ElementId::NamedInteger(id.clone(), i as u64), Animation::new(Duration::from_millis([900, 700, 1100][i])).repeat(), move |b, t| b.h(px(12. * (0.3 + 0.7 * ((t + rest) * PI).sin().abs())))).into_any_element(),
            false => b.into_any_element(),
        }
    };
    row().gap(px(2.)).items_end().h(px(12.)).flex_none().children((0..3).map(bar)).into_any_element()
}

// A record `size` across with `label` (cover art) at its centre; its shine turns while it plays.
// Keywords: vinyl, record, disc, spinning, music, now playing, turntable
pub fn record(id: impl Into<ElementId>, label: Option<SharedString>, size: f32, playing: bool) -> AnyElement {
    let label = div().absolute().inset(px(size * 0.3)).rounded_full().overflow_hidden().bg(gpui_kit::black()).children(label.map(|t| img(t).size_full().object_fit(gpui_kit::ObjectFit::Cover)));
    let hole = div().absolute().inset(px(size * 0.46)).rounded_full().bg(palette::stage::bg());
    let disc = div().relative().size(px(size)).rounded_full().bg(gpui_kit::rgb(0x18191c)).shadow_md().child(canvas(|_, _, _| {}, |bounds, _, window, _| grooves(bounds, window)).absolute().inset_0()).child(label).child(hole);
    match playing {
        // Runs only while playing; a pause draws the still record.
        true => disc.with_animation(id, Animation::new(TURN).repeat(), |disc, t| disc.child(sheen(t))).into_any_element(),
        false => disc.child(sheen(0.)).into_any_element(),
    }
}

fn grooves(bounds: Bounds<Pixels>, window: &mut Window) {
    let centre = bounds.center();
    let r = f32::from(bounds.size.width) / 2.;
    for i in 0..6 {
        let radius = r * (0.42 + 0.09 * i as f32);
        let mut path = PathBuilder::stroke(px(0.75));
        path.move_to(centre + point(px(radius), px(0.)));
        path.arc_to(point(px(radius), px(radius)), px(0.), false, true, centre - point(px(radius), px(0.)));
        path.arc_to(point(px(radius), px(radius)), px(0.), false, true, centre + point(px(radius), px(0.)));
        if let Ok(path) = path.build() {
            window.paint_path(path, gpui_kit::white().opacity(0.06));
        }
    }
}

// Light caught by the grooves at `turn` (0 to 1) of a rotation: two opposite wedges.
fn sheen(turn: f32) -> impl IntoElement {
    canvas(|_, _, _| {}, move |bounds, _, window, _| {
        let centre = bounds.center();
        let r = f32::from(bounds.size.width) / 2. - 1.;
        for offset in [0., 0.5] {
            let a = (turn + offset) * std::f32::consts::TAU;
            let mut path = PathBuilder::fill();
            path.move_to(centre);
            for step in 0..=8 {
                let b = a + (step as f32 / 8. - 0.5) * 0.7;
                path.line_to(centre + point(px(r * b.cos()), px(r * b.sin())));
            }
            path.close();
            if let Ok(path) = path.build() {
                window.paint_path(path, gpui_kit::white().opacity(0.07));
            }
        }
    })
    .absolute()
    .inset_0()
}

// The dot under a key whose mode is on (shuffle, repeat), Spotify's mark; the key's own glyph takes `ink` too.
// Keywords: mode on, toggle dot, active dot, shuffle on, repeat on
pub fn mode_dot(on: bool, ink: Hsla) -> Div {
    row().absolute().bottom(px(2.)).left_0().right_0().justify_center().child(div().size(px(4.)).rounded_full().bg(ink).opacity(if on { 1. } else { 0. }))
}

type Quad = [(f32, f32); 4];
const PLAY: [Quad; 2] = [[(7.5, 5.5), (13., 8.6), (13., 15.4), (7.5, 18.5)], [(13., 8.6), (18.5, 12.), (18.5, 12.), (13., 15.4)]];
const PAUSE: [Quad; 2] = [[(6.5, 5.5), (9., 5.5), (9., 18.5), (6.5, 18.5)], [(15., 5.5), (17.5, 5.5), (17.5, 18.5), (15., 18.5)]];

// Play, or pause while `playing`: the triangle's two halves morph into the two bars.
// Keywords: play pause, play button, pause button, media controls, transport, morph
pub fn play_pause(id: impl Into<ElementId>, playing: bool, size: Pixels, ink: Hsla, window: &mut Window, cx: &mut App) -> impl IntoElement {
    let t = transition(id.into(), if playing { 1f32 } else { 0. }, Transition::new(DUR_ROLL).easing(motion::ease_out()), window, cx);
    glyph(size, move |pen| {
        for (play, pause) in PLAY.iter().zip(PAUSE.iter()) {
            let quad: Vec<(f32, f32)> = play.iter().zip(pause).map(|(a, b)| (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)).collect();
            pen.shape(&quad, ink);
        }
    })
}

// Next, or previous mirrored: each press (counted in `presses`) slides the front triangle off, moves the back one up
// and grows a new one in behind.
// Keywords: next, previous, skip, forward, back, track, media controls, transport
pub fn skip(id: impl Into<ElementId>, forward: bool, presses: u32, size: Pixels, ink: Hsla, window: &mut Window, cx: &mut App) -> impl IntoElement {
    let run = transition(id.into(), presses as f32, Transition::new(SKIP_RUN).easing(motion::ease_out()), window, cx);
    let t = (1. - (presses as f32 - run)).clamp(0., 1.);
    let t = if t >= 1. { 0. } else { t };
    let tri = move |x: f32, dx: f32, scale: f32| -> Vec<(f32, f32)> {
        let (cx_, cy) = (x + 4., 12.);
        [(x, 7.5), (x + 8., 12.), (x, 16.5)].iter().map(|&(px_, py)| (cx_ + (px_ - cx_) * scale + dx, cy + (py - cy) * scale)).collect()
    };
    glyph(size, move |pen| {
        pen.mirror = !forward;
        if t > 0. {
            pen.shape(&tri(3.5, 0., 0.3 + 0.7 * t), ink.opacity(t));
        }
        pen.shape(&tri(3.5, 8. * t, 1.), ink);
        pen.shape(&tri(11.5, 6. * t, 1. - 0.4 * t), ink.opacity(1. - t));
    })
}

// Shuffle in `mode`: turning it on (counted in `nudges`) pushes the arrows forward; Smart pulls the crossing line
// back and spins a soft sparkle in where it began.
// Keywords: shuffle, smart shuffle, random order, media controls, transport, sparkle
pub fn shuffle(id: impl Into<ElementId>, mode: ShuffleMode, nudges: u32, size: Pixels, ink: Hsla, window: &mut Window, cx: &mut App) -> impl IntoElement {
    let id: ElementId = id.into();
    let smart = transition((id.clone(), "smart"), if mode == ShuffleMode::Smart { 1f32 } else { 0. }, Transition::new(DUR_PANEL).easing(motion::ease_spring()), window, cx);
    let run = transition((id, "nudge"), nudges as f32, Transition::new(DUR_PANEL).easing(motion::ease_out()), window, cx);
    let nudge = (PI * (1. - (nudges as f32 - run)).clamp(0., 1.)).sin() * 2.;
    glyph(size, move |pen| {
        pen.line(&[(3., 17.), (5.6, 17.)], ink);
        pen.curve((5.6, 17.), (6.6, 17.), (7.5, 16.5), (8.1, 15.7), ink);
        pen.line(&[(8.1, 15.7), (13.9, 7.3)], ink);
        pen.curve((13.9, 7.3), (14.5, 6.5), (15.4, 6.), (16.4, 6.), ink);
        pen.line(&[(16.4, 6.), (20., 6.)], ink);
        pen.line(&[(13.8, 13.4), (14.6, 14.6)], ink);
        pen.curve((14.6, 14.6), (15.2, 15.4), (16.1, 16.), (17.1, 16.), ink);
        pen.line(&[(17.1, 16.), (20., 16.)], ink);
        // The crossing line's tail, from the middle out, cut back while the sparkle takes its place.
        let tail = [(10.2, 10.6), (8.6, 8.4), (7.6, 7.4), (6.1, 7.), (3., 7.)];
        pen.line(&cut(&tail, 1. - 0.62 * smart.clamp(0., 1.)), ink);
        for y in [3., 13.] {
            pen.line(&[(17. + nudge, y), (20. + nudge, y + 3.), (17. + nudge, y + 6.)], ink);
        }
        if smart > 0.02 {
            pen.shape(&sparkle((5., 6.), 3.5 * smart, -PI / 2. * (1. - smart)), ink);
        }
    })
}

// A soft four-pointed star about `centre`, `radius` to each tip, turned `angle`.
fn sparkle(centre: (f32, f32), radius: f32, angle: f32) -> Vec<(f32, f32)> {
    (0..32)
        .map(|i| {
            let a = i as f32 / 32. * 2. * PI;
            // An astroid: tips on the axes, sides curved in.
            let (x, y) = (a.cos().powi(3), a.sin().powi(3));
            let (s, c) = angle.sin_cos();
            (centre.0 + radius * (x * c - y * s), centre.1 + radius * (x * s + y * c))
        })
        .collect()
}

// The first `fraction` of a polyline's length.
fn cut(points: &[(f32, f32)], fraction: f32) -> Vec<(f32, f32)> {
    let lengths: Vec<f32> = points.windows(2).map(|w| ((w[1].0 - w[0].0).powi(2) + (w[1].1 - w[0].1).powi(2)).sqrt()).collect();
    let mut left = lengths.iter().sum::<f32>() * fraction.clamp(0., 1.);
    let mut kept = vec![points[0]];
    for (w, length) in points.windows(2).zip(lengths) {
        if left >= length {
            kept.push(w[1]);
            left -= length;
            continue;
        }
        let f = left / length.max(f32::EPSILON);
        kept.push((w[0].0 + (w[1].0 - w[0].0) * f, w[0].1 + (w[1].1 - w[0].1) * f));
        break;
    }
    kept
}

// Draws on the 24 grid scaled into the glyph's box.
struct Pen<'a> {
    window: &'a mut Window,
    bounds: Bounds<Pixels>,
    mirror: bool,
}

impl Pen<'_> {
    fn at(&self, (x, y): (f32, f32)) -> Point<Pixels> {
        let unit = f32::from(self.bounds.size.width) / 24.;
        let x = if self.mirror { 24. - x } else { x };
        self.bounds.origin + point(px(x * unit), px(y * unit))
    }

    fn stroke(&self, grid: f32) -> PathBuilder {
        let width = grid * f32::from(self.bounds.size.width) / 24.;
        let options = StrokeOptions::default().with_line_width(width).with_line_join(LineJoin::Round).with_line_cap(LineCap::Round);
        PathBuilder::stroke(px(width)).with_style(PathStyle::Stroke(options))
    }

    // A filled shape with a round edge, so its corners come out soft.
    fn shape(&mut self, points: &[(f32, f32)], ink: Hsla) {
        let mut fill = PathBuilder::fill();
        let mut edge = self.stroke(EDGE);
        for path in [&mut fill, &mut edge] {
            path.move_to(self.at(points[0]));
            points[1..].iter().for_each(|&p| path.line_to(self.at(p)));
            path.close();
        }
        for path in [fill, edge] {
            if let Ok(path) = path.build() {
                self.window.paint_path(path, ink);
            }
        }
    }

    fn line(&mut self, points: &[(f32, f32)], ink: Hsla) {
        if points.len() < 2 {
            return;
        }
        let mut path = self.stroke(LINE);
        path.move_to(self.at(points[0]));
        points[1..].iter().for_each(|&p| path.line_to(self.at(p)));
        if let Ok(path) = path.build() {
            self.window.paint_path(path, ink);
        }
    }

    fn curve(&mut self, from: (f32, f32), c1: (f32, f32), c2: (f32, f32), to: (f32, f32), ink: Hsla) {
        let mut path = self.stroke(LINE);
        path.move_to(self.at(from));
        path.cubic_bezier_to(self.at(to), self.at(c1), self.at(c2));
        if let Ok(path) = path.build() {
            self.window.paint_path(path, ink);
        }
    }
}

fn glyph(size: Pixels, draw: impl Fn(&mut Pen) + 'static) -> impl IntoElement {
    canvas(|_, _, _| {}, move |bounds, _, window, _| draw(&mut Pen { window, bounds, mirror: false })).size(size).flex_none()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cut_line_keeps_its_start_and_ends_partway() {
        let line = [(0., 0.), (10., 0.), (10., 10.)];
        assert_eq!(cut(&line, 1.), line.to_vec());
        assert_eq!(cut(&line, 0.25), vec![(0., 0.), (5., 0.)]);
        assert_eq!(cut(&line, 0.75), vec![(0., 0.), (10., 0.), (10., 5.)]);
    }
}
