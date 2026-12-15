use gpui_kit::{AnyElement, IntoElement};

// A group on a settings page, with the nav anchor (Voice, Camera, …) that scrolls to it.
pub(super) struct Section {
    pub(super) anchor: Option<&'static str>,
    // The registry group it holds, for a search jump to scroll to.
    pub(super) key: Option<&'static str>,
    pub(super) body: AnyElement,
}

impl Section {
    pub(super) fn new(body: impl IntoElement) -> Self {
        Self { anchor: None, key: None, body: body.into_any_element() }
    }

    pub(super) fn keyed(key: &'static str, body: impl IntoElement) -> Self {
        Self { anchor: None, key: Some(key), body: body.into_any_element() }
    }

    pub(super) fn with_anchor(anchor: &'static str, body: impl IntoElement) -> Self {
        Self { anchor: Some(anchor), key: Some(anchor), body: body.into_any_element() }
    }
}
