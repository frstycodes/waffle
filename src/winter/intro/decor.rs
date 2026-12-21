// The intro's set dressing: stockings hung from the lights' string, and a snowy floor with the tree, presents under
// it and a snowman, for the reindeer to run along.
use gpui_kit::{AnyElement, Div, img, prelude::*, px};

use super::{BULBS, LIGHTS, Scene, dot, noise};
use crate::{motion, palette};

const STOCKINGS: &str = "illustrations/winter/stockings.png";
// Three stockings (red, green, honey) then three presents, each stood on its cell's PRESENT_FOOT.
const STOCKING_CELLS: usize = 6;
const PRESENT_FOOT: f32 = 0.8;
// A stocking's loop, at the top left of its cell.
const STOCKING_LOOP: (f32, f32) = (0.24, 0.07);
const STOCKING: f32 = 64.;
const PRESENT: f32 = 72.;
const TREE: &str = "illustrations/winter/tree-intro.png";
const SNOWMAN: &str = "illustrations/winter/snowman-intro.png";
// Their heights, and how far down their art the base sits.
const TREE_HEIGHT: f32 = 220.;
const TREE_FOOT: f32 = 0.96;
const SNOWMAN_HEIGHT: f32 = 150.;
const SNOWMAN_FOOT: f32 = 0.97;
// Both sheets are 3 wide by 4 tall.
const ART_ASPECT: f32 = 0.75;
const DRIFTS: u32 = 22;
const DRIFT: f32 = 90.;

impl Scene {
    // Where things stand: just above the window's bottom edge.
    pub(super) fn floor(&self) -> f32 {
        self.h - 10. * self.s
    }

    // Two stockings on each swag, between the bulbs, each dropping on after the lights and swaying a little.
    pub(super) fn stockings(&self) -> impl Iterator<Item = Div> + '_ {
        let per_swag = BULBS / 2;
        [2.5, 4.5, 8.5, 10.5].into_iter().enumerate().map(move |(i, slot): (usize, f32)| {
            let (x0, x1) = self.swags()[(slot as usize) / per_swag];
            let u = (slot % per_swag as f32) / (per_swag as f32 + 1.);
            let (x, y) = (x0 + u * (x1 - x0), self.swag_top() + self.sag() * 4. * u * (1. - u));
            let size = STOCKING * self.s;
            let drop = if self.still { 1. } else { motion::spring_at(self.t - LIGHTS - 0.3 - 0.08 * i as f32, 0.4, 0.4) };
            let sway = 0.06 * (self.t * 1.7 + i as f32 * 1.3).sin();
            let top = y - STOCKING_LOOP.1 * size - (1. - drop) * 30. * self.s;
            super::super::sprite(STOCKINGS, i % 3, STOCKING_CELLS, size, size, x - STOCKING_LOOP.0 * size, top)
                .rotate(gpui_kit::radians(sway))
                .opacity(drop.clamp(0., 1.) * self.presence())
        })
    }

    // The floor: a bank of snow along the bottom, the tree on the left with presents beside it, the snowman on the
    // right, all rising in with the dim.
    pub(super) fn floor_decor(&self) -> Vec<AnyElement> {
        let (floor, alpha) = (self.floor(), self.presence());
        let rise = (1. - self.ease(0.2, 0.6)) * 24. * self.s;
        let stand = |art: &'static str, height: f32, foot: f32, left: f32| {
            let height = height * self.s;
            img(art).absolute().left(px(left)).top(px(floor - foot * height + rise)).w(px(height * ART_ASPECT)).h(px(height)).opacity(alpha).into_any_element()
        };
        let tree_left = self.w * 0.03;
        let mut out: Vec<AnyElement> = (0..DRIFTS)
            .map(|i| {
                let size = DRIFT * self.s * (0.8 + 0.4 * noise(i, 5));
                let x = (i as f32 + 0.5) / DRIFTS as f32 * self.w;
                dot(palette::winter::snow().opacity(0.9 * alpha), x, self.h + 0.3 * size, size * 1.6, size).blur(px(size * 0.12)).into_any_element()
            })
            .collect();
        out.push(stand(TREE, TREE_HEIGHT, TREE_FOOT, tree_left));
        out.extend((0..3).map(|k| {
            let size = PRESENT * self.s * [1., 0.85, 0.95][k];
            let left = tree_left + TREE_HEIGHT * self.s * ART_ASPECT * 0.75 + k as f32 * 0.7 * PRESENT * self.s;
            super::super::sprite(STOCKINGS, 3 + k, STOCKING_CELLS, size, size, left, floor - PRESENT_FOOT * size + rise).opacity(alpha).into_any_element()
        }));
        let snowman_left = self.w * 0.97 - SNOWMAN_HEIGHT * self.s * ART_ASPECT;
        out.push(stand(SNOWMAN, SNOWMAN_HEIGHT, SNOWMAN_FOOT, snowman_left));
        out
    }
}
