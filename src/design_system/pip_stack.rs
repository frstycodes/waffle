// The call's PiP stack (crate::pip::stack) on the design page: live on a stage with made-up cards, and held
// in three poses.
use crate::{
    call::Viewer,
    pip::{
        card::{Card, Feed},
        stack::{Area, PipStack},
    },
};

use super::*;

// The stage the live stack floats over, and the room it keeps from the stage's top and bottom.
const STAGE: (f32, f32) = (760., 440.);
const STAGE_MARGIN: f32 = 16.;
pub(super) const LONG_NAME: &str = "a member whose display name never ends";
const NAMES: [&str; 7] = ["Wren", "toma reed", "moss lantern", "kiwi", "ferris", "juniper", "pip"];

// `count` made-up people watching a stream.
pub(super) fn viewers(count: usize) -> Vec<Viewer> {
    (0..count).map(|i| Viewer { name: NAMES[i % NAMES.len()].into(), avatar: String::new() }).collect()
}

// Your camera, someone's stream and someone's camera, as the call's stack would show them.
fn cards() -> Vec<Card> {
    vec![
        Card::new(Feed::OwnCamera, "me", "kiwi", "Lounge"),
        Card { viewers: viewers(3), ..Card::new(Feed::Stream, "moss", "moss lantern", "Lounge") },
        Card::new(Feed::Camera, "long", LONG_NAME, "Lounge"),
    ]
}

// The live stack and its three stills, made once with the page.
pub(super) struct PipStacks {
    live: Entity<PipStack>,
    stills: [Entity<PipStack>; 3],
}

impl PipStacks {
    pub(super) fn new(cx: &mut App) -> Self {
        let area = Area { size: Some(STAGE), top: STAGE_MARGIN, bottom: STAGE_MARGIN };
        let stack = |key| PipStack::new(key, area, |_| cards(), |_, _, _| {});
        let mut still = |key, spread, lean| cx.new(|_| stack(key).still(spread, lean));
        let stills = [still("ds-rest", 0., -1.), still("ds-up", 1., -1.), still("ds-down", 1., 1.)];
        Self { live: cx.new(|_| stack("ds-live").corner(true, true)), stills }
    }
}

// The stage leads the page, so it's the first thing to try; the stills follow with the other states.
pub(super) fn pip_stack_frames(stacks: &PipStacks, cx: &App) -> Vec<Frame> {
    let lede = "Every stream you watch and your own camera share one stack, the call's own. Pick it up and it lifts, trails the pointer on a spring and leans with its speed, the cards behind trailing a step later each; throw it and it lands in the corner the throw points at with a little bounce. Grab it mid-flight and it's yours again. Hover it and the cards behind fan into tabs; click one to bring it forward.";
    // lint-allow(custom-surface): the stage stands in for the app window behind the stack; ui::Card would add its own padding and fill rules
    let stage = div().relative().w(px(STAGE.0)).h(px(STAGE.1)).flex_none().squircle(ui::RADIUS_LG).overflow_hidden().bg(palette::surface(Level::Page, cx)).border_1().border_color(palette::line(cx)).child(stacks.live.clone());
    let live = stacks.live.clone();
    let reset = ui::Button::new("ds-pip-stack-reset").variant(ui::ButtonVariant::Secondary).child("Watch all three again").on_click(move |_, _, cx| live.update(cx, |s, cx| s.restore(cx)));
    let playground = ui::col().gap_3().child(stage).child(ui::row().gap_3().child(reset).child(note("Drag it, throw it at a corner, hover it, click a tab, close one from its hover controls.", cx)));
    let live = (Kind::Variants, section("Picture-in-picture / Stack", lede, cx).child(board(cx).child(playground)).into_any_element());
    const CAPTIONS: [&str; 3] = ["At rest · a bottom corner, the cards behind peek above", "Hovered · fanned into tabs above", "Hovered in a top corner · tabs fan below"];
    let stills = stacks.stills.iter().zip(CAPTIONS).map(|(s, caption)| ui::col().gap_2().justify_end().child(s.clone()).child(note(caption, cx)));
    let states_lede = "At rest the cards behind show an 8px edge; hovered they fan into 36px tabs on the side facing the window's middle, each labelled with its face, name and a camera or screen glyph. Yours is the honey You badge. Every card is the one a single PiP uses, with the 20px card squircle. Click a tab here to bring it forward.";
    let states = (Kind::States, section("Picture-in-picture / Stack poses", states_lede, cx).child(board(cx).child(ui::row().gap_6().flex_wrap().items_end().children(stills))).into_any_element());
    vec![live, states]
}
