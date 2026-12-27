// One bar for things of one kind that hold different amounts (storage accounts), each a stretch as long as it is big.
use std::rc::Rc;

use gpui_kit::{
    App, Hsla, InteractiveElement, IntoElement, ParentElement, RenderOnce, SharedString, StatefulInteractiveElement, Styled, Window,
    base::{Transition, transition},
    div, prelude::FluentBuilder, px, relative,
};

use super::DUR_POP;
use crate::motion;

const HEIGHT: f32 = 24.;
// The bar's own ends, the cut between two stretches, and the split between what's used and what's left.
const END: f32 = 9.;
const CUT: f32 = 4.;
const SPLIT: f32 = 3.;
// How strongly each piece takes the stretch's ink: the main one, the rest that's used, what's left.
const SHADES: [f32; 3] = [1., 0.5, 0.2];
const OUT_OF_USE: f32 = 0.4;
const UNLIT: f32 = 0.25;

/// One stretch of a `ShareBar`: its size against the others, and how much of it (0 to 1) is `main` and is `other`.
pub struct Share {
    pub id: SharedString,
    pub size: f32,
    pub main: f32,
    pub other: f32,
    pub ink: Hsla,
    // Can't be used now, so it stands back.
    pub off: bool,
}

type OnHover = Rc<dyn Fn(&SharedString, bool, &mut Window, &mut App)>;

// A bar cut into a stretch per thing, each showing its main part, the rest that's used and what's left, in one ink.
// `lit` keeps one at full strength and dims the others, for the row under the pointer.
// Keywords: share bar, storage bar, space used, disk usage, stacked bar, quota, segmented bar, accounts, free space
#[derive(IntoElement)]
pub struct ShareBar {
    shares: Vec<Share>,
    lit: Option<SharedString>,
    on_hover: Option<OnHover>,
}

impl ShareBar {
    pub fn new(shares: Vec<Share>) -> Self {
        Self { shares, lit: None, on_hover: None }
    }

    pub fn lit(mut self, id: Option<SharedString>) -> Self {
        self.lit = id;
        self
    }

    pub fn on_hover(mut self, on_hover: impl Fn(&SharedString, bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_hover = Some(Rc::new(on_hover));
        self
    }

    // The three inks, for a legend beside the bar.
    pub fn shades(ink: Hsla) -> [Hsla; 3] {
        SHADES.map(|shade| ink.opacity(shade))
    }
}

impl RenderOnce for ShareBar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let last = self.shares.len().saturating_sub(1);
        let mut bar = div().flex().w_full().gap(px(8.)).h(px(HEIGHT));
        for (i, share) in self.shares.into_iter().enumerate() {
            let strength = match &self.lit {
                Some(lit) if *lit != share.id => UNLIT,
                _ if share.off => OUT_OF_USE,
                _ => 1.,
            };
            let strength = transition(SharedString::from(format!("share-{}", share.id)), strength, Transition::new(DUR_POP).easing(motion::ease_out()), window, cx);
            let (left, right) = (if i == 0 { END } else { CUT }, if i == last { END } else { CUT });
            let [main, other, free] = Self::shades(share.ink);
            let (first, second) = (share.main.clamp(0., 1.), share.other.clamp(0., 1. - share.main.clamp(0., 1.)));
            let used: Vec<(f32, Hsla)> = [(first, main), (second, other)].into_iter().filter(|(part, _)| *part > 0.).collect();
            let (count, full) = (used.len(), first + second >= 1.);
            let whole = first + second;
            let pieces = used.into_iter().enumerate().map(move |(n, (part, ink))| {
                let end = if full { right } else { SPLIT };
                div().h_full().w(relative(part / whole)).bg(ink).when(n == 0, |d| d.rounded_l(px(left))).when(n + 1 == count, |d| d.rounded_r(px(end)))
            });
            let used = (count > 0).then(|| div().flex().h_full().w(relative(whole)).children(pieces));
            let rest = (!full).then(|| div().flex_1().h_full().min_w(px(CUT)).bg(free).rounded_r(px(right)).rounded_l(px(if count == 0 { left } else { SPLIT })));
            let (id, hover) = (share.id.clone(), self.on_hover.clone());
            bar = bar.child(
                div()
                    .id(SharedString::from(format!("share-bar-{}", share.id)))
                    .flex()
                    .flex_grow(share.size.max(0.))
                    .flex_basis(px(0.))
                    .min_w(px(8.))
                    .h_full()
                    .gap(px(SPLIT))
                    .opacity(strength)
                    .children(used)
                    .children(rest)
                    .when_some(hover, |d, hover| d.on_hover(move |on, window, cx| hover(&id, *on, window, cx))),
            );
        }
        bar
    }
}
