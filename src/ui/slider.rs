// shadcn/ui's Slider: a 0 to 1 value, dragged or stepped by arrow keys.
use gpui_kit::{App, ElementId, Hsla, IntoElement, RenderOnce, Window};

use super::feedback;
use crate::palette;

type OnValueChange = Box<dyn Fn(f32, &mut Window, &mut App) + 'static>;

// A slider's look: the quiet one that shows its accent only under the pointer, or the solid accent control.
// Keywords: slider variant, quiet slider, solid slider, scrubber, volume, seek bar
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SliderVariant {
    // A thin neutral track at rest; the split, the accent and a narrow thumb come out under the pointer.
    #[default]
    Default,
    // The accent split track with its tall thumb, always out: a level that is the point of its screen.
    Solid,
}

// The quiet slider's colours on a surface with its own ink (the call stage).
#[derive(Clone, Copy)]
pub(super) struct SliderInks {
    pub(super) done: Hsla,
    pub(super) left: Hsla,
    pub(super) thumb: Hsla,
}

// A slider that opens up under the pointer; `.on_value_change` hears every move, and `.step` is what an arrow key
// moves it by.
// Keywords: slider, range, volume, seek, scrub, drag value, shadcn
#[derive(IntoElement)]
pub struct Slider {
    id: ElementId,
    value: f32,
    variant: SliderVariant,
    step: f32,
    inks: Option<SliderInks>,
    on_value_change: Option<OnValueChange>,
}

impl Slider {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self { id: id.into(), value: 0., variant: SliderVariant::default(), step: 0.01, inks: None, on_value_change: None }
    }

    pub fn variant(mut self, variant: SliderVariant) -> Self {
        self.variant = variant;
        self
    }

    pub fn value(mut self, value: f32) -> Self {
        self.value = value;
        self
    }

    pub fn step(mut self, step: f32) -> Self {
        self.step = step;
        self
    }

    // The resting done part, what's left and the thumb, for a surface with its own ink.
    pub fn colors(mut self, done: Hsla, left: Hsla, thumb: Hsla) -> Self {
        self.inks = Some(SliderInks { done, left, thumb });
        self
    }

    pub fn on_value_change(mut self, change: impl Fn(f32, &mut Window, &mut App) + 'static) -> Self {
        self.on_value_change = Some(Box::new(change));
        self
    }
}

impl RenderOnce for Slider {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let change = self.on_value_change.unwrap_or_else(|| Box::new(|_, _, _| {}));
        let inks = self.inks.unwrap_or_else(|| SliderInks { done: palette::muted(cx), left: palette::line_strong(cx), thumb: palette::strong(cx) });
        let quiet = (self.variant == SliderVariant::Default).then_some(inks);
        feedback::slider_live(self.id, self.value, quiet, self.step, change, window, cx)
    }
}
