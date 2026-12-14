// The media player's pieces: the spinning record, art with its equalizer, and the transport glyphs in each state.
use super::*;
use gpui_kit::SharedString;

fn frame(kind: Kind, title: &'static str, lede_text: &'static str, content: Div, cx: &App) -> Frame {
    (kind, section(title, lede_text, cx).child(board(cx).child(content)).into_any_element())
}

// A sample cover: a real piece of art keeps the record and the equalizer honest.
const COVER: &str = "https://is1-ssl.mzstatic.com/image/thumb/Music125/v4/f3/a6/ba/f3a6ba4b-0e1a-1d6e-7d4e-e2b9f0e1a0e1/source/100x100bb.jpg";
const RECORD: f32 = 52.;
const ART: f32 = 48.;

pub(super) fn transport_frames(window: &mut Window, cx: &mut App) -> Vec<Frame> {
    let (ink, on) = (palette::strong(cx), palette::accent_ink(cx));
    let cover = || Some(SharedString::from(COVER));
    let records = row()
        .gap_6()
        .child(captioned(ui::record("ds-record-playing", cover(), RECORD, true), "Playing · turns", cx))
        .child(captioned(ui::record("ds-record-paused", cover(), RECORD, false), "Paused · still", cx))
        .child(captioned(ui::record("ds-record-bare", None, RECORD, false), "No art · grooves only", cx));
    let art = row()
        .gap_6()
        .child(captioned(ui::now_playing(ui::artwork(cover(), ART), "ds-now-playing", true), "Now playing · bars over art", cx))
        .child(captioned(ui::now_playing(ui::artwork(cover(), ART), "ds-now-paused", false), "Paused · bars rest", cx))
        .child(captioned(ui::equalizer("ds-equalizer", true, on), "Equalizer beside a name", cx))
        .child(captioned(ui::artwork(None, ART), "Missing art", cx))
        .child(captioned(ui::art_edit("ds-art-edit", ui::artwork(cover(), ART), "Choose photo"), "Editable · hover", cx));
    let glyph = |el: AnyElement, caption: &'static str, cx: &App| captioned(ui::row().size_8().justify_center().child(el), caption, cx);
    let glyphs = row()
        .gap_6()
        .child(glyph(ui::play_pause("ds-play", false, ui::ICON_XL, ink, window, cx).into_any_element(), "Play", cx))
        .child(glyph(ui::play_pause("ds-pause", true, ui::ICON_XL, ink, window, cx).into_any_element(), "Pause", cx))
        .child(glyph(ui::skip("ds-prev", false, 0, ui::ICON_XL, ink, window, cx).into_any_element(), "Previous", cx))
        .child(glyph(ui::skip("ds-next", true, 0, ui::ICON_XL, ink, window, cx).into_any_element(), "Next", cx))
        .child(glyph(ui::shuffle("ds-shuffle-off", ui::ShuffleMode::Off, 0, ui::ICON_XL, ink, window, cx).into_any_element(), "Shuffle off", cx))
        .child(glyph(ui::shuffle("ds-shuffle-on", ui::ShuffleMode::On, 0, ui::ICON_XL, on, window, cx).into_any_element(), "Shuffle", cx))
        .child(glyph(ui::shuffle("ds-shuffle-smart", ui::ShuffleMode::Smart, 0, ui::ICON_XL, on, window, cx).into_any_element(), "Smart Shuffle", cx))
        .child(captioned(ui::mode_dot(true, on), "Mode dot", cx));
    vec![
        frame(Kind::Variants, "Transport / Record", "ui::record: the cover pressed into a record. It turns once every 3.6s only while something plays, and stops dead on pause.", records, cx),
        frame(Kind::Variants, "Transport / Art", "ui::artwork, ui::now_playing, ui::equalizer and ui::art_edit: a cover, the bars that mark the playing song, and a cover you can change.", art, cx),
        frame(Kind::States, "Transport / Glyphs", "Soft, round-joined glyphs. Play morphs into pause, skip slides on each press, shuffle cuts its tail and sparkles in Smart mode.", glyphs, cx),
    ]
}

fn captioned(el: impl IntoElement, caption: &'static str, cx: &App) -> Div {
    ui::col().gap_2().items_center().child(el).child(note(caption, cx))
}
