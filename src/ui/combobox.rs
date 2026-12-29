// shadcn/ui's Combobox: a select whose open list has its own search field.
use gpui_kit::{
    AnyElement, App, Entity, FocusHandle, Focusable, InteractiveElement, IntoElement, KeyDownEvent, ParentElement, RenderOnce, ScrollHandle, SharedString, Styled, Window,
    component::input::{InputState, MoveDown, MoveUp},
    div, px,
};

use super::{InputGroup, PopoverContent, ScrollArea, TEXT_SM, col, drop_layer::step};
use crate::palette;

// The tallest its rows grow before they scroll.
const LIST_MAX: f32 = 280.;

// A select's open list with a search field on top: `rows` (each a `DropdownMenuItem`) already filtered by what's
// typed, or `empty` when nothing matches. The trigger is a `Select` or a button, `top` px tall, in the same relative
// parent. The caller focuses `search` as it opens; the arrows go from it through the rows and back.
// Keywords: combobox, searchable select, autocomplete, filter list, picker with search, tag picker, command, shadcn
pub struct Combobox;

impl Combobox {
    pub fn list(id: impl Into<SharedString>, search: &Entity<InputState>, rows: Vec<AnyElement>, empty: &'static str, top: f32, on_dismiss: impl Fn(&mut Window, &mut App) + 'static) -> AnyElement {
        let id: SharedString = id.into();
        super::field::dropdown_bare(id.clone(), ComboPanel { id, search: search.clone(), rows, empty }, top, on_dismiss)
    }
}

#[derive(IntoElement)]
struct ComboPanel {
    id: SharedString,
    search: Entity<InputState>,
    rows: Vec<AnyElement>,
    empty: &'static str,
}

#[derive(Default)]
struct ComboRows {
    handles: Vec<FocusHandle>,
    scroll: ScrollHandle,
}

impl RenderOnce for ComboPanel {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id;
        let state = window.use_keyed_state(SharedString::from(format!("{id}-rows")), cx, |_, _| ComboRows::default());
        let count = self.rows.len();
        let (handles, scroll) = state.update(cx, |s, cx| {
            s.handles.resize_with(count, || cx.focus_handle());
            (s.handles.clone(), s.scroll.clone())
        });
        let body = match count {
            0 => col().child(div().px_2p5().py_2().text_size(TEXT_SM).text_color(palette::muted(cx)).child(self.empty)),
            _ => col().gap_px().children(self.rows.into_iter().zip(&handles).map(|(row, handle)| div().w_full().flex_none().track_focus(handle).child(row))),
        };
        let field = self.search.focus_handle(cx);
        let list = scroll.clone();
        let go = move |key: &str, window: &mut Window, cx: &mut App| {
            // Up from the first row goes back to typing.
            let back = key == "up" && handles.first().is_some_and(|first| first.contains_focused(window, cx));
            if back {
                window.focus(&field, cx);
            } else if !handles.is_empty()
                && let Some(row) = step(&handles, &field, 0, key, window, cx)
            {
                list.scroll_to_item(row);
            }
            cx.stop_propagation();
        };
        let (up, down) = (go.clone(), go.clone());
        let list = body.id(SharedString::from(format!("{id}-list"))).max_h(px(LIST_MAX));
        let mut panel = PopoverContent::new(cx);
        if super::glass_on() {
            panel.style().glass = None;
        }
        panel
            .id(SharedString::from(format!("{id}-panel")))
            .occlude()
            .gap_1()
            .capture_action(move |_: &MoveUp, window, cx| up("up", window, cx))
            .capture_action(move |_: &MoveDown, window, cx| down("down", window, cx))
            .on_key_down(move |e: &KeyDownEvent, window, cx| {
                if let key @ ("up" | "down") = e.keystroke.key.as_str() {
                    go(key, window, cx);
                }
            })
            .child(InputGroup::search(SharedString::from(format!("{id}-search")), &self.search, cx))
            .child(ScrollArea::faded(list, &scroll))
    }
}
