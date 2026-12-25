use std::cell::Cell;

use gpui_kit::{AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, IntoElement, LayoutId, Pixels, Window};

thread_local! {
    static INSIDE: Cell<bool> = const { Cell::new(false) };
}

/// Whether what's being built now is inside a dark part of a light app: `palette` answers with the dark theme there.
// Keywords: dark surface, scope, theme, media, ink
pub fn inside_dark() -> bool {
    INSIDE.get()
}

fn within<R>(dark: bool, build: impl FnOnce() -> R) -> R {
    let before = INSIDE.replace(dark || INSIDE.get());
    let built = build();
    INSIDE.set(before);
    built
}

/// Draws one part of the app (a sidebar) in the dark theme whatever the app's own is; off, it changes nothing.
// Keywords: dark sidebar, theme scope, invert, nested theme, local theme
pub struct DarkScope {
    dark: bool,
    child: AnyElement,
}

impl DarkScope {
    pub fn new(dark: bool, child: impl IntoElement) -> Self {
        Self { dark, child: child.into_any_element() }
    }
}

// Rows and nested views are built while laying out and painting too, so every step runs inside the scope.
impl Element for DarkScope {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        (within(self.dark, || self.child.request_layout(window, cx)), ())
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, (): &mut (), window: &mut Window, cx: &mut App) {
        within(self.dark, || _ = self.child.prepaint(window, cx));
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, (): &mut (), (): &mut (), window: &mut Window, cx: &mut App) {
        within(self.dark, || self.child.paint(window, cx));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_scope_ends_with_what_it_wraps() {
        assert!(!inside_dark());
        let nested = within(true, || (inside_dark(), within(false, inside_dark)));
        assert_eq!(nested, (true, true), "a part inside a dark one stays dark");
        assert!(!within(false, inside_dark) && !inside_dark());
    }
}
