use gpui_kit::{Canvas, Hsla, PathBuilder, canvas, point, px};

// A small line of recent values (a speed over the last half minute), scaled to fill the box it's given; the
// caller sizes it. Fewer than two values draw nothing.
// Keywords: sparkline, spark line, mini chart, trend line, speed graph, history line, tiny graph
pub fn sparkline(values: Vec<f32>, color: Hsla) -> Canvas<()> {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let peak = values.iter().copied().fold(0., f32::max);
            if values.len() < 2 || peak <= 0. {
                return;
            }
            let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
            // Half the stroke in from the top and bottom, so the line's peak and floor aren't cut in half.
            let inset = STROKE / 2.;
            let at = |i: usize, v: f32| bounds.origin + point(px(w * i as f32 / (values.len() - 1) as f32), px(inset + (h - STROKE) * (1. - v / peak)));
            let mut path = PathBuilder::stroke(px(STROKE));
            path.move_to(at(0, values[0]));
            for (i, v) in values.iter().enumerate().skip(1) {
                path.line_to(at(i, *v));
            }
            if let Ok(path) = path.build() {
                window.paint_path(path, color);
            }
        },
    )
}

const STROKE: f32 = 1.5;
