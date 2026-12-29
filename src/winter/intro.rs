// The winter welcome, once a season: the window dims to night, a string of fairy lights comes on bulb by bulb
// across the top with stockings hung from it, the app icon springs in and a Santa hat drops onto it, Discord's
// holiday line rises under it, and a reindeer gallops along the snowy floor past the tree and the snowman, to its own music (assets/winter/intro.mp3,
// rendered by tools/winter_intro.py on the beats below). It's all drawn live, a frame each time the display asks,
// in its own view so a frame redraws it alone. A click skips it.
use std::{f32::consts::TAU, time::Instant};

use gpui_kit::{Context, Div, EdgeField, EdgeLight, EdgeStop, FontWeight, Hsla, IntoElement, PathBuilder, PostEffect, Render, Reveal, Ripple, ScaledPixels, WeakEntity, Window, base::Easing, canvas, div, img, point, prelude::*, px};

use crate::{Waffle, motion, palette, ui};

mod decor;

// The beats, in seconds; the sound strikes on the same ones.
const LIGHTS: f32 = 0.2;
const BULB_STEP: f32 = 0.045;
const BULBS: usize = 12;
const LAND: f32 = 0.62;
const HAT: f32 = 1.02;
const LEAP: f32 = 1.3;
const OUT: f32 = 3.8;
const LENGTH: f32 = 4.4;
// The reindeer's run from one side to the other.
const DASH: f32 = 1.9;
// With reduced motion nothing travels: the lights, the icon and the title fade in and hold, this long in all.
const STILL: f32 = 2.6;

// The beats run in order, the lights are all on before the reindeer sets off, and a still intro outlasts its exit.
const _: () = assert!(LIGHTS < LAND && LAND < HAT && HAT < LEAP && LEAP + DASH <= OUT && OUT < LENGTH);
const _: () = assert!(LIGHTS + (BULBS - 1) as f32 * BULB_STEP < LEAP && STILL > LENGTH - OUT);

const SOUND: &[u8] = include_bytes!("../../assets/winter/intro.mp3");
const SOUND_KEY: &str = "winter-intro";
const MARK: f32 = 128.;
const TITLE_GAP: f32 = 24.;
const TITLE_LINE: f32 = 0.95;
// How far a title line rises into place, and lifts as it leaves.
const TITLE_RISE: f32 = 22.;
const TITLE_LIFT: f32 = 10.;
// How far out of focus the icon and the title come in from, and go out to as they leave (a blur's sigma).
const FOCUS: f32 = 6.;
const UNFOCUS: f32 = 10.;
// How dark the window goes: near black in both themes, so the lights burn.
const DIM: f32 = 0.88;
// The edge light, after Alibi's like burst at window scale (EDGE_SCALE times its card sizes, in points): the rim's
// fine line and glow, the pools' bloom and inner wash, each with its blur (a Gaussian's sigma), how many turns a
// second the rim makes (the pools turn the other way at EDGE_COUNTER_SPIN of it), and how far a swell pushes it in.
const EDGE_SCALE: f32 = 2.;
const EDGE_LINE: f32 = 2.;
const EDGE_LINE_BLUR: f32 = 0.3;
const EDGE_GLOW: f32 = 6.;
const EDGE_GLOW_BLUR: f32 = 2.5;
const EDGE_BLOOM: f32 = 18.;
const EDGE_BLOOM_BLUR: f32 = 8.;
const EDGE_BLOOM_OPACITY: f32 = 0.85;
const EDGE_WASH: f32 = 28.;
const EDGE_WASH_BLUR: f32 = 9.;
const EDGE_WASH_OPACITY: f32 = 0.4;
const EDGE_SPIN: f32 = 0.15;
const EDGE_COUNTER_SPIN: f32 = 0.7;
const EDGE_SWELL: f32 = 0.8;
// The window's corner, which macOS draws and gpui can't read: macOS 26's, matched by eye.
const WINDOW_CORNER: f32 = 16.;
// The ripple the landing sends through the window, after Alibi's but deeper and longer, since it moves a dimmed window:
// points per second, points, radians a second, per second, how much the crest brightens, and how soft the light's
// arriving front is.
const RIPPLE_SPEED: f32 = 1100.;
const RIPPLE_AMPLITUDE: f32 = 20.;
const RIPPLE_FREQUENCY: f32 = 16.;
const RIPPLE_DECAY: f32 = 4.;
const RIPPLE_LIGHT: f32 = 0.35;
const RIPPLE_FRONT: f32 = 48.;
// How much of the dim lifts as the ripple runs out, so the window it moves shows through.
const RIPPLE_LIFT: f32 = 0.5;
const REINDEER: &str = "illustrations/winter/reindeer-run-intro.png";
// The reindeer's height, its feet at REINDEER_FEET of its cell.
const REINDEER_SIZE: f32 = 150.;
const REINDEER_FEET: f32 = 0.95;
// The bulbs: lit red, gold, green, white, then the same four dark; drawn BULB tall (before scaling), hung from the
// cell's top edge, the glass's middle BULB_GLASS of the way down.
const BULB_ART: &str = "illustrations/winter/bulbs.png";
const BULB_CELLS: usize = 8;
const BULB: f32 = 46.;
const BULB_GLASS: f32 = 0.56;
const STRIDES: usize = 6;
const FLAKES: u32 = 110;
const ORBS: u32 = 12;
const SPARKS: u32 = 22;
const TRAIL: u32 = 70;
const WIRE: f32 = 2.;

pub struct Intro {
    waffle: WeakEntity<Waffle>,
    icon: &'static str,
    start: Instant,
    still: bool,
}

impl Intro {
    pub fn new(waffle: WeakEntity<Waffle>, icon: &'static str, sound: bool, cx: &mut Context<Self>) -> Self {
        if sound {
            crate::sounds::play_clip(SOUND_KEY.into(), bytes::Bytes::from_static(SOUND), 1.);
        }
        Self { waffle, icon, start: Instant::now(), still: cx.reduce_motion() }
    }

    fn finish(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.set_post_effect(None);
        if self.start.elapsed().as_secs_f32() < OUT {
            crate::sounds::stop_clip(SOUND_KEY.into());
        }
        let waffle = self.waffle.clone();
        cx.defer(move |cx| {
            waffle.update(cx, |waffle, cx| waffle.end_winter_intro(cx)).ok();
        });
    }
}

impl Render for Intro {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("Winter intro");
        let t = self.start.elapsed().as_secs_f32();
        // A screenshot catches one moment: WAFFLE_INTRO_AT holds the intro there.
        #[cfg(feature = "shots")]
        let t = std::env::var("WAFFLE_INTRO_AT").ok().and_then(|at| at.parse().ok()).unwrap_or(t);
        let scene = Scene::new(t, window, self.still);
        if t >= scene.length {
            self.finish(window, cx);
            return div().into_any_element();
        }
        window.request_animation_frame();
        window.set_post_effect(Some(scene.post_effect()));
        // lint-allow(unreachable-click): ui::pressable would make the whole window a Tab stop; a click only skips a welcome that ends itself in 4s
        div()
            .id("winter-intro")
            .absolute()
            .inset_0()
            .occlude()
            .bg(palette::stage::bg().opacity(DIM * scene.dim()))
            .on_click(cx.listener(|this, _, window, cx| this.finish(window, cx)))
            .children(scene.orbs())
            .children(scene.snow(false))
            .children(scene.floor_decor())
            .children(scene.trail())
            .children(scene.reindeer())
            .children(scene.landing())
            .child(scene.mark(self.icon))
            .child(scene.title())
            .children(scene.snow(true))
            .children(scene.stockings())
            .child(scene.wire())
            .children(scene.bulbs())
            .into_any_element()
    }
}

impl Waffle {
    // What greets the main window as it opens: the winter welcome once a season, and this version's notes.
    pub(crate) fn greet(&mut self, cx: &mut Context<Self>) {
        // The setup greets again once it's over.
        if self.first_launch.is_some() || self.first_run.is_some() {
            return;
        }
        self.open_whats_new(cx);
        self.open_try_out(cx);
        let season = super::season(chrono::Local::now().date_naive());
        if super::active() && self.prefs.winter_intro_seen != Some(season) {
            self.update_prefs(cx, |p| p.winter_intro_seen = Some(season));
            self.play_winter_intro(cx);
        }
    }

    pub(crate) fn play_winter_intro(&mut self, cx: &mut Context<Self>) {
        let (waffle, icon, sound) = (cx.entity().downgrade(), self.prefs.app_icon.asset(), self.prefs.winter_sounds);
        self.winter_intro = Some(cx.new(|cx| Intro::new(waffle, icon, sound, cx)));
        self.redraw_overlays(cx);
    }

    fn end_winter_intro(&mut self, cx: &mut Context<Self>) {
        self.winter_intro = None;
        self.redraw_overlays(cx);
    }
}

// One frame: where every piece is `t` seconds in, in a window `w` by `h`.
struct Scene {
    t: f32,
    w: f32,
    h: f32,
    // Scales the pieces that belong to the window (the reindeer, the lights, the snow) rather than to the type.
    s: f32,
    // Device pixels per point, for the pass over the frame, which works in device pixels.
    scale: f32,
    still: bool,
    out: f32,
    length: f32,
    ease: Easing,
}

impl Scene {
    fn new(t: f32, window: &Window, still: bool) -> Self {
        let size = window.viewport_size();
        let (w, h) = (f32::from(size.width), f32::from(size.height));
        let length = if still { STILL } else { LENGTH };
        let out = length - (LENGTH - OUT);
        let (s, scale) = ((h / 700.).clamp(0.8, 1.5), window.scale_factor());
        Self { t, w, h, s, scale, still, out, length, ease: motion::ease_out() }
    }

    fn ease(&self, from: f32, over: f32) -> f32 {
        self.ease.sample(span(self.t, from, from + over))
    }

    // How much of the light shows: in with the dim, out as everything lifts away.
    fn presence(&self) -> f32 {
        self.ease(0., 0.5) * (1. - self.ease(self.out, 0.5))
    }

    fn dim(&self) -> f32 {
        let lift = if self.still || self.t < LAND { 0. } else { (1. - (-(self.t - LAND) * 10.).exp()) * (-(self.t - LAND) * 1.4).exp() };
        self.ease(0., 0.4) * (1. - self.ease(self.out + 0.15, self.length - self.out - 0.15)) * (1. - RIPPLE_LIFT * lift)
    }

    // Leaving: the icon and the title lift and fade, faster than they came.
    fn leave(&self) -> f32 {
        self.ease(self.out, 0.45)
    }

    fn mark_centre(&self) -> (f32, f32) {
        (self.w / 2., self.h * 0.4)
    }

    // Siri-style edge light, after Alibi's like burst: two uneven fields of warm light turning against each other round
    // the window's rounded edge, the rim a fine line and a glow, the pools a bloom and a wash inside, with the frame
    // under it rippling out from where the icon lands. The light arrives on that ripple's front, breathes, swells
    // when the icon lands and on the way out, and leaves with everything else. The renderer draws it over each
    // finished frame until `finish` clears it.
    fn post_effect(&self) -> PostEffect {
        let (k, landed) = (self.scale * EDGE_SCALE, self.t - LAND);
        let (cx, cy) = self.mark_centre();
        let origin = point(ScaledPixels(cx * self.scale), ScaledPixels(cy * self.scale));
        let speed = RIPPLE_SPEED * self.scale;
        let swell = 1. + EDGE_SWELL * self.swell();
        let arrived = self.still || landed > 0.;
        let ripple = (!self.still && landed > 0.).then_some(Ripple {
            origin,
            time: landed,
            amplitude: RIPPLE_AMPLITUDE * self.scale,
            frequency: RIPPLE_FREQUENCY,
            decay: RIPPLE_DECAY,
            speed,
            light: RIPPLE_LIGHT,
        });
        let reveal = (!self.still).then_some(Reveal { origin, radius: speed * landed.max(0.), softness: RIPPLE_FRONT * self.scale });
        let spin = self.t * EDGE_SPIN;
        let edge_light = arrived.then(|| EdgeLight {
            corner_radius: WINDOW_CORNER * self.scale,
            level: self.presence() * (0.85 + 0.15 * (self.t * 2.1).sin()),
            rim: EdgeField { stops: rim_stops(), turn: spin },
            pools: EdgeField { stops: pool_stops(), turn: -spin * EDGE_COUNTER_SPIN },
            line: EDGE_LINE * k,
            line_blur: EDGE_LINE_BLUR * k,
            glow: EDGE_GLOW * k,
            glow_blur: EDGE_GLOW_BLUR * k,
            bloom: EDGE_BLOOM * k * swell,
            bloom_blur: EDGE_BLOOM_BLUR * k * swell,
            bloom_opacity: EDGE_BLOOM_OPACITY,
            wash: EDGE_WASH * k * swell,
            wash_blur: EDGE_WASH_BLUR * k * swell,
            wash_opacity: EDGE_WASH_OPACITY,
            reveal,
        });
        PostEffect { ripple, edge_light }
    }

    // How far the edge light reaches in: a kick when the icon lands and again on the way out, each easing off.
    fn swell(&self) -> f32 {
        let kick = |at: f32| if self.t < at { 0. } else { (-(self.t - at) * 2.5).exp() };
        kick(LAND).max(kick(self.out))
    }

    // Out-of-focus tree lights in the bands above and below the middle, drifting.
    fn orbs(&self) -> impl Iterator<Item = Div> + '_ {
        let bulbs = palette::winter::bulbs();
        (0..ORBS).map(move |i| {
            let band = if i % 2 == 0 { 0.08 + 0.2 * noise(i, 1) } else { 0.72 + 0.22 * noise(i, 1) };
            let phase = noise(i, 2) * TAU;
            let x = noise(i, 3) * self.w + (self.t * 0.5 + phase).sin() * 14. * self.s;
            let y = band * self.h + (self.t * 0.4 + phase).cos() * 9. * self.s;
            let alpha = (0.16 + 0.2 * noise(i, 4)) * self.presence();
            glow(bulbs[i as usize % 3], x, y, (34. + 46. * noise(i, 5)) * self.s, alpha, 0.22)
        })
    }

    // Snow in three depths: far flakes small and slow, near ones big, soft and quick, so it has depth. `near`
    // picks the layer that falls in front of the icon.
    fn snow(&self, near: bool) -> impl Iterator<Item = Div> + '_ {
        let fall = if self.still { 0. } else { self.t };
        (0..FLAKES).filter(move |i| (i % 10 == 9) == near).map(move |i| {
            let depth = match i % 10 {
                0..=5 => 0.,
                6..=8 => 1.,
                _ => 2.,
            };
            let size = [2.2, 3.6, 7.][depth as usize] * self.s;
            let speed = [26., 55., 120.][depth as usize] * self.s;
            let span = self.h + 40.;
            let y = (noise(i, 1) * span + speed * fall) % span - 20.;
            let x = noise(i, 2) * self.w + (fall * 0.9 + noise(i, 3) * TAU).sin() * (5. + 7. * depth) * self.s;
            let alpha = [0.5, 0.8, 0.55][depth as usize] * self.presence();
            // Out of focus away from the icon's plane: the near flakes soft, the farthest barely.
            dot(palette::winter::snow().opacity(alpha), x, y, size, size).blur(px(size * [0.15, 0.08, 0.35][depth as usize]))
        })
    }

    // The lights' string: two swags from the window's top corners, meeting in the middle.
    fn swags(&self) -> [(f32, f32); 2] {
        [(-0.02 * self.w, 0.5 * self.w), (0.5 * self.w, 1.02 * self.w)]
    }

    fn swag_top(&self) -> f32 {
        self.h * 0.02
    }

    fn sag(&self) -> f32 {
        self.h * 0.11
    }

    fn wire(&self) -> impl IntoElement {
        let (swags, top, sag) = (self.swags(), self.swag_top(), self.sag());
        let color = palette::winter::wire().opacity(self.presence());
        canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let mut path = PathBuilder::stroke(px(WIRE));
                for (x0, x1) in swags {
                    path.move_to(bounds.origin + point(px(x0), px(top)));
                    path.curve_to(bounds.origin + point(px(x1), px(top)), bounds.origin + point(px((x0 + x1) / 2.), px(top + 2. * sag)));
                }
                if let Ok(path) = path.build() {
                    window.paint_path(path, color);
                }
            },
        )
        .absolute()
        .inset_0()
    }

    // Each bulb pops on in turn, left to right, flashes and settles to a slow twinkle; before that it's dark glass.
    fn bulbs(&self) -> impl Iterator<Item = Div> + '_ {
        let colors = palette::winter::bulbs();
        let per_swag = BULBS / 2;
        (0..BULBS).flat_map(move |i| {
            let (x0, x1) = self.swags()[i / per_swag];
            let u = ((i % per_swag) as f32 + 1.) / (per_swag as f32 + 1.);
            let x = x0 + u * (x1 - x0);
            let y = self.swag_top() + self.sag() * 4. * u * (1. - u);
            let color = colors[i % colors.len()];
            let on_at = LIGHTS + i as f32 * BULB_STEP;
            let lit = if self.still { self.ease(0., 0.4) } else { self.ease(on_at, 0.25) };
            let pop = if self.still { 1. } else { 0.7 + 0.3 * motion::spring_at(self.t - on_at, 0.35, 0.45) };
            let flash = 1. + 0.8 * (1. - self.ease(on_at, 0.6));
            let twinkle = 0.86 + 0.14 * (self.t * 3.1 + i as f32 * 1.7).sin();
            let level = lit * flash * twinkle * self.presence();
            let (cell, kind) = (BULB * self.s, i % (BULB_CELLS / 2));
            let (left, top) = (x - cell / 2., y);
            let glass = y + cell * BULB_GLASS;
            let bulb = |art: usize, alpha: f32| {
                super::sprite(BULB_ART, art, BULB_CELLS, cell, cell, left, top).opacity(alpha).scale(pop)
            };
            [
                // The light thrown round it, the dark glass, and the lit glass over it as it comes on.
                glow(color, x, glass, cell * 0.9, 0.55 * level, 0.45),
                bulb(kind + BULB_CELLS / 2, self.presence()),
                bulb(kind, lit * self.presence()),
            ]
        })
    }

    // The reindeer's middle at time `at`, galloping at an even pace along the floor from past the left edge to past
    // the right.
    fn run_at(&self, at: f32) -> (f32, f32) {
        let size = REINDEER_SIZE * self.s;
        let u = span(at, LEAP, LEAP + DASH);
        (-0.6 * size + u * (self.w + 1.2 * size), self.floor() - (REINDEER_FEET - 0.5) * size)
    }

    fn reindeer(&self) -> Option<Div> {
        if self.still || !(LEAP..=LEAP + DASH).contains(&self.t) {
            return None;
        }
        let (x, y) = self.run_at(self.t);
        let size = REINDEER_SIZE * self.s;
        let stride = (self.t * 13.) as usize % STRIDES;
        let halo = glow(palette::winter::ember(), x, y, size * 0.6, 0.22 * self.presence(), 0.45);
        let deer = super::sprite(REINDEER, stride, STRIDES, size, size, x - size / 2., y - size / 2.);
        Some(div().absolute().inset_0().child(halo).child(deer))
    }

    // Gold and snow kicked up from the reindeer's heels: sparks left along its path, floating up and back as they fade.
    fn trail(&self) -> impl Iterator<Item = Div> + '_ {
        let colors = [palette::winter::gold(), palette::winter::ember(), palette::winter::snow()];
        (0..TRAIL).filter(|_| !self.still).filter_map(move |i| {
            let born = LEAP + i as f32 / TRAIL as f32 * DASH;
            let age = self.t - born;
            if !(0. ..1.1).contains(&age) {
                return None;
            }
            let (x, _) = self.run_at(born);
            let size = REINDEER_SIZE * self.s;
            let life = age / 1.1;
            let sx = x - 0.3 * size + (noise(i, 1) - 0.5) * 40. * self.s - 30. * age * self.s;
            let sy = self.floor() - 0.04 * size + (noise(i, 2) - 0.5) * 16. * self.s - (50. * age - 20. * age * age) * self.s;
            let alpha = (1. - life).powf(1.3) * (0.7 + 0.3 * (age * 22. + i as f32).sin()) * self.presence();
            Some(glow(colors[i as usize % 3], sx, sy, (4. + 5. * noise(i, 3)) * self.s * (1. - 0.5 * life), alpha, 0.2))
        })
    }

    // The icon's landing: a bloom behind it, a ring of gold running out, and sparks thrown wide.
    fn landing(&self) -> Vec<Div> {
        let (cx, cy) = self.mark_centre();
        let bloom = self.ease(LAND, 0.3) * (1. - 0.5 * self.ease(LAND + 0.3, 1.2)) * self.presence();
        let mut out = vec![glow(palette::winter::gold(), cx, cy, MARK * 1.2, 0.4 * bloom, 0.4)];
        if self.still {
            return out;
        }
        let ring = span(self.t, LAND - 0.03, LAND + 0.9);
        if ring > 0. && ring < 1. {
            let r = MARK * 0.6 + 240. * self.s * self.ease.sample(ring);
            let alpha = 0.6 * (1. - self.ease.sample(ring));
            let across = r * 2.;
            out.push(
                // lint-allow(custom-mark): ui::badged pins a mark to a corner; this ring is centred on the icon and grows from it
                div()
                    .absolute()
                    .left(px(cx - r))
                    .top(px(cy - r))
                    .size(px(across))
                    .rounded_full()
                    .border_2()
                    .border_color(palette::winter::ember().opacity(alpha))
                    .blend_additive(),
            );
        }
        let colors = [palette::winter::gold(), palette::winter::ember(), palette::winter::snow()];
        out.extend((0..SPARKS).filter_map(|i| {
            let x = span(self.t, LAND + 0.1 * noise(i, 1), LAND + 0.1 * noise(i, 1) + 1.);
            if x <= 0. || x >= 1. {
                return None;
            }
            let angle = i as f32 / SPARKS as f32 * TAU + 0.3 * noise(i, 2);
            let d = (110. + 170. * noise(i, 3)) * self.s * self.ease.sample(x);
            let (sx, sy) = (cx + angle.cos() * d, cy + angle.sin() * d * 0.85 + 40. * self.s * x * x);
            let alpha = (1. - x).powf(1.5) * self.presence();
            Some(glow(colors[i as usize % 3], sx, sy, (4. + 4. * noise(i, 4)) * self.s * (1. - 0.5 * x), alpha, 0.2))
        }));
        out
    }

    fn mark(&self, icon: &'static str) -> Div {
        let (cx, cy) = self.mark_centre();
        let (arrive, fall) = match self.still {
            true => (1., 1.),
            false => (0.4 + 0.6 * motion::spring_at(self.t - LAND, 0.55, 0.32), motion::spring_at(self.t - HAT, 0.42, 0.35)),
        };
        let leave = self.leave();
        let hatted = super::corner_hat(img(icon).size(px(MARK)).flex_none(), MARK, fall);
        div()
            .absolute()
            .left(px(cx - MARK / 2.))
            .top(px(cy - MARK / 2.))
            .opacity(self.ease(if self.still { 0. } else { LAND }, 0.18) * (1. - leave).powi(2))
            .scale(arrive * (1. + 0.06 * leave))
            // It comes into focus as it lands and goes out of it as it leaves, as Phoenix's does.
            .blur(px(FOCUS * (1. - self.ease(if self.still { 0. } else { LAND }, 0.3)) + UNFOCUS * leave))
            .child(hatted)
    }

    // Discord's holiday line, a line at a time, each rising on a soft spring.
    fn title(&self) -> Div {
        let (_, cy) = self.mark_centre();
        let leave = self.leave();
        let line = |k: usize, text: &'static str| {
            let from = if self.still { 0. } else { LAND + 0.12 + 0.07 * k as f32 };
            let rise = if self.still { 1. } else { motion::spring_at(self.t - from, 0.6, 0.15) };
            let drop = TITLE_RISE * (1. - rise) - TITLE_LIFT * leave;
            let focus = FOCUS * (1. - self.ease(from, 0.35)) + UNFOCUS * leave;
            // Gone before its blur peaks, so no ghost of it hangs over the window.
            div().opacity(self.ease(from, 0.3) * (1. - leave).powi(2)).translate_y(px(drop)).blur(px(focus)).child(text)
        };
        ui::col()
            .absolute()
            .left_0()
            .right_0()
            .top(px(cy + MARK / 2. + TITLE_GAP))
            .items_center()
            .font_family("Gabarito")
            .font_weight(FontWeight::EXTRA_BOLD)
            .text_size(ui::TEXT_DISPLAY)
            .line_height(gpui_kit::relative(TITLE_LINE))
            .text_color(palette::stage::strong())
            .child(line(0, "THE HOLIDAYS"))
            .child(line(1, "ARE HERE!"))
    }
}

// A point of light `size` across centred on (x, y), blurred by `soft` of its size (a spark's edge 0.2, a far-off
// light 0.5) and adding to what's under it, so lights that overlap brighten as real ones do.
fn glow(color: Hsla, x: f32, y: f32, size: f32, alpha: f32, soft: f32) -> Div {
    dot(color.opacity(alpha), x, y, size, size).blur(px(size * soft)).blend_additive()
}

// The rim: bright and broken, warm light from cherry to gold with gaps between, as Alibi's reds are.
fn rim_stops() -> Vec<EdgeStop> {
    let ([red, ..], gold, ember, amber) = (palette::winter::bulbs(), palette::winter::gold(), palette::winter::ember(), palette::winter::amber());
    let stop = |color, strength, at| EdgeStop { color, strength, at };
    vec![stop(gold, 1., 0.), stop(ember, 0.8, 0.12), stop(ember, 0., 0.24), stop(red, 0.9, 0.42), stop(amber, 0.6, 0.58), stop(amber, 0., 0.7), stop(ember, 0.85, 0.86), stop(gold, 1., 1.)]
}

// The pools: fewer, wider.
fn pool_stops() -> Vec<EdgeStop> {
    let ([red, ..], gold, amber) = (palette::winter::bulbs(), palette::winter::gold(), palette::winter::amber());
    let stop = |color, strength, at| EdgeStop { color, strength, at };
    vec![stop(red, 0.9, 0.), stop(red, 0., 0.2), stop(gold, 1., 0.38), stop(gold, 0., 0.56), stop(amber, 0.8, 0.74), stop(red, 0.9, 1.)]
}

// A hard-edged oval `w` by `h` centred on (x, y): a flake, a bulb's glass, its cap.
fn dot(color: Hsla, x: f32, y: f32, w: f32, h: f32) -> Div {
    // lint-allow(custom-mark): ui::badged pins a mark to a corner; a flake or a bulb is placed by the scene
    div().absolute().left(px(x - w / 2.)).top(px(y - h / 2.)).w(px(w)).h(px(h)).rounded_full().bg(color)
}

// 0 before `a`, 1 after `b`, linear between.
fn span(t: f32, a: f32, b: f32) -> f32 {
    ((t - a) / (b - a)).clamp(0., 1.)
}

// A fixed pseudo-random 0..1 for piece `i`'s `k`th property: the same every frame, so pieces don't jump.
fn noise(i: u32, k: u32) -> f32 {
    let mut x = i.wrapping_mul(0x9E37_79B9) ^ k.wrapping_mul(0x85EB_CA6B).rotate_left(13);
    x ^= x >> 16;
    x = x.wrapping_mul(0x7FEB_352D);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846C_A68B);
    x ^= x >> 16;
    x as f32 / u32::MAX as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sound_strikes_on_the_picture_beats() {
        let tool = include_str!("../../tools/winter_intro.py");
        let beats = [("LIGHTS", LIGHTS), ("BULB_STEP", BULB_STEP), ("LAND", LAND), ("HAT", HAT), ("LEAP", LEAP), ("OUT", OUT), ("LENGTH", LENGTH)];
        for line in beats.map(|(name, value)| format!("{name} = {value}")).into_iter().chain([format!("BULBS = {BULBS}")]) {
            assert!(tool.lines().any(|l| l == line), "tools/winter_intro.py lacks `{line}`");
        }
    }

    #[test]
    fn noise_stays_in_range_and_holds_still() {
        for i in 0..500 {
            let n = noise(i, 3);
            assert!((0. ..=1.).contains(&n) && n == noise(i, 3));
        }
    }
}
