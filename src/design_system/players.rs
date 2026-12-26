// Picture-in-picture: the call's card on its own, the same one the stack holds, for every kind of stream and camera.
use gpui_kit::{ElementId, Stateful};

use super::pip_stack::{LONG_NAME, viewers};
use super::*;
use crate::pip::card::{Card, Feed, card};

fn frame(kind: Kind, title: &'static str, lede_text: &'static str, content: Div, cx: &App) -> Frame {
    (kind, section(title, lede_text, cx).child(board(cx).child(content)).into_any_element())
}

pub(super) fn pip_frames(window: &mut Window, cx: &mut App) -> Vec<Frame> {
    let your_stream = || Card { viewers: viewers(3), ..Card::new(Feed::OwnStream, "me", "kiwi", "Lounge") };
    let still = |id: &'static str, c: Card, shown: f32, caption: &'static str, cx: &App| captioned(card(id.into(), &c, shown, shown, false, None, cx), caption, cx);
    let owners = row()
        .gap_6()
        .flex_wrap()
        .child(still("ds-pip-own-stream", your_stream(), 1., "Your stream", cx))
        .child(still("ds-pip-own-camera", Card::new(Feed::OwnCamera, "me", "kiwi", "Lounge"), 1., "Your camera", cx))
        .child(still("ds-pip-their-stream", Card { viewers: viewers(3), ..Card::new(Feed::Stream, "moss", "moss lantern", "Lounge") }, 1., "Someone else's stream", cx))
        .child(still("ds-pip-their-camera", Card::new(Feed::Camera, "toma", "toma reed", "Lounge"), 1., "Someone else's camera", cx));
    let chrome = row()
        .gap_6()
        .flex_wrap()
        .child(still("ds-pip-hidden", your_stream(), 0., "Hidden · at rest", cx))
        .child(still("ds-pip-easing", your_stream(), 0.5, "Easing · header and foot 4px from home", cx))
        .child(captioned(live("ds-pip-live", your_stream(), window, cx), "Live · hover it", cx));
    let watched = |count| Card { viewers: viewers(count), ..your_stream() };
    let viewer_counts = row()
        .gap_6()
        .flex_wrap()
        .child(still("ds-pip-none", watched(0), 1., "No one watching · no stack", cx))
        .child(still("ds-pip-few", watched(3), 1., "Three · every face", cx))
        .child(still("ds-pip-many", watched(7), 1., "Seven · three faces and +4", cx));
    let long = Card { viewers: viewers(99), ..Card::new(Feed::Stream, "long", LONG_NAME, "a-channel-name-long-enough-to-run-out-of-room") };
    let edges = row()
        .gap_6()
        .flex_wrap()
        .child(still("ds-pip-long", long, 1., "Long names · both cut short", cx))
        .child(still("ds-pip-live-wait", Card { waiting: Some("You're live".into()), ..Card::new(Feed::OwnStream, "me", "kiwi", "Lounge") }, 1., "Ours before its preview", cx))
        .child(still("ds-pip-joining", Card { waiting: Some("Joining moss lantern's stream…".into()), ..Card::new(Feed::Stream, "moss", "moss lantern", "Lounge") }, 1., "Theirs while joining", cx));
    // A call tile's foot and head fades over the pictures that test them hardest: a white one, a busy one.
    let faded = |id: &'static str, ground: gpui_kit::Hsla, caption: &'static str, cx: &App| {
        let ink = gpui_kit::black().opacity(0.65);
        let tile = div()
            .id(id)
            .relative()
            .w(px(FADE_TILE.0))
            .h(px(FADE_TILE.1))
            .squircle(ui::RADIUS_LG)
            .bg(ground)
            .child(ui::edge_fade(true, FADE_HEAD, ink, 0.5).squircle(ui::RADIUS_LG))
            .child(ui::edge_fade(false, FADE_FOOT, ink, 0.5).squircle(ui::RADIUS_LG))
            .child(
                ui::row()
                    .absolute()
                    .left_2()
                    .bottom_1p5()
                    .h_8()
                    .gap_1()
                    .child(ui::media_chip(false).child(Icon::new(Glyph::MicOff).size(ui::ICON_MD).text_color(palette::stage::muted_ink())))
                    .child(ui::media_chip(false).child(ui::line("toma reed"))),
            );
        captioned(tile, caption, cx)
    };
    let fades = row()
        .gap_6()
        .flex_wrap()
        .child(faded("ds-fade-white", gpui_kit::white(), "Over white · the name holds 7:1", cx))
        .child(faded("ds-fade-ground", palette::stage::ended(), "Over the stage's ground", cx));
    vec![
        frame(Kind::Variants, "Edge fade and media chip", "ui::edge_fade: ink at a box's edge, held part of the way in, then clear; a call tile's buttons sit bare on a 56px foot and a 44px head of it under the pointer. ui::media_chip: a tile's name and its mute marks, always white on 65% black.", fades, cx),
        frame(Kind::Variants, "Picture-in-picture / Owner", "One card for everything, alone or stacked. Hovered, whose it is shows top left (yours the accent You badge), the way back to the call bottom left, who's watching a stream top right. Bottom right ends only what the card shows: Stream Settings and Stop Streaming on your stream, Turn Off Camera on your camera, Stop Watching on someone's stream, Hide Video on their camera. Never the call.", owners, cx),
        frame(Kind::States, "Picture-in-picture / Chrome", "Hovered, the header and foot fade in over 200ms on the ease-out curve while sliding 8px in from their edges, and leave the same way, whose it is with them.", chrome, cx),
        frame(Kind::States, "Picture-in-picture / Viewers", "The call stage's stack of faces, capped at four with +n, the full list on hover.", viewer_counts, cx),
        frame(Kind::Edges, "Picture-in-picture / Worst case", "Names never push the corners off; 99 viewers still fit one slot.", edges, cx),
    ]
}

// The edge-fade sample: a 248px call tile, and the fades the stage gives it.
const FADE_TILE: (f32, f32) = (248., 140.);
const FADE_FOOT: f32 = 56.;
const FADE_HEAD: f32 = 44.;

// A card whose chrome eases in while it's hovered.
fn live(id: &'static str, c: Card, window: &mut Window, cx: &mut App) -> Stateful<Div> {
    let id = ElementId::from(id);
    let (hovered, on_hover) = ui::hover_state(id.clone(), window, cx);
    let shown = ui::pip_reveal(&id, hovered, window, cx);
    card(id, &c, shown, shown, false, None, cx).on_hover(on_hover)
}

fn captioned(player: impl IntoElement, caption: &'static str, cx: &App) -> Div {
    ui::col().gap_2().child(player).child(note(caption, cx))
}
