// shadcn/ui's Slider: a 0 to 1 value, dragged or stepped by arrow keys.
use gpui_kit::{App, ElementId, Hsla, IntoElement, RenderOnce, Window};

use super::feedback;
use crate::palette;

type OnValueChange = Box<dyn Fn(f32, &mut Window, &mut App) + 'static>;

// A slider's look. Both are one shape; they differ only at rest.
// Keywords: slider variant, primary slider, subtle slider, quiet slider, scrubber, volume, seek bar
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SliderVariant {
    // The accent and the thumb always out: a level the user sets (volume, zoom, a setting).
    #[default]
    Primary,
    // A plain colourless line until it's hovered, held or focused: something that moves by itself (playback progress).
    Subtle,
}

// The slider's colours on a surface with its own ink (the call stage, a video).
#[derive(Clone, Copy)]
pub(super) struct SliderInks {
    pub(super) done: Hsla,
    pub(super) left: Hsla,
    pub(super) thumb: Hsla,
}

// A slider with its thumb in a gap between what's done and what's left; `.on_value_change` hears every move,
// `.on_value_commit` the end of a drag, and `.step` is what an arrow key moves it by.
// Keywords: slider, range, volume, seek, scrub, drag value, shadcn
#[derive(IntoElement)]
pub struct Slider {
    id: ElementId,
    value: f32,
    variant: SliderVariant,
    step: f32,
    inks: Option<SliderInks>,
    on_value_change: Option<OnValueChange>,
    on_value_commit: Option<feedback::OnCommit>,
}

impl Slider {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self { id: id.into(), value: 0., variant: SliderVariant::default(), step: 0.01, inks: None, on_value_change: None, on_value_commit: None }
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

    // A subtle slider's done part at rest, what's left and the thumb, for a surface with its own ink.
    pub fn colors(mut self, done: Hsla, left: Hsla, thumb: Hsla) -> Self {
        self.inks = Some(SliderInks { done, left, thumb });
        self
    }

    pub fn on_value_change(mut self, change: impl Fn(f32, &mut Window, &mut App) + 'static) -> Self {
        self.on_value_change = Some(Box::new(change));
        self
    }

    pub fn on_value_commit(mut self, commit: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_value_commit = Some(std::rc::Rc::new(commit));
        self
    }
}

impl RenderOnce for Slider {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let change = self.on_value_change.unwrap_or_else(|| Box::new(|_, _, _| {}));
        let inks = self.inks.unwrap_or_else(|| SliderInks { done: palette::muted(cx), left: palette::line_strong(cx), thumb: palette::strong(cx) });
        let subtle = match self.variant {
            SliderVariant::Primary => false,
            SliderVariant::Subtle => true,
        };
        feedback::slider_live(self.id, self.value, subtle, inks, self.step, change, self.on_value_commit, window, cx)
    }
}
