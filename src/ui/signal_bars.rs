use gpui_kit::{Div, Hsla, ParentElement, Pixels, Styled, div, px};

const BARS: u8 = 4;
const UNLIT: f32 = 0.25;

// A phone's signal mark: four rising bars, `strength` of them lit in `color` and the rest faint.
// Keywords: signal, signal bars, connection strength, ping, cellular, reception, link quality, wifi bars
pub fn signal_bars(strength: u8, color: Hsla, height: Pixels) -> Div {
    let height = f32::from(height);
    // iOS proportions: each bar a quarter of the height wide, half a bar apart, its corners softened not round.
    let width = height / f32::from(BARS);
    div().h(px(height)).flex_none().flex().items_end().gap(px(width / 2.)).children((1..=BARS).map(move |bar| {
        let ink = if bar <= strength { color } else { color.opacity(UNLIT) };
        div().w(px(width)).h(px(height * f32::from(bar) / f32::from(BARS))).rounded(px(width / 3.)).bg(ink)
    }))
}
