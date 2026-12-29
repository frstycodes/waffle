// Waffle's context menus (design/menus.html, design/css/overlays.css `.menu`, `.mi`): a 248px overlay
// card, 34px rows with a muted leading icon, a faint line under the label for what the row says
// about itself, checkboxes on the right, radio rows that take a fill instead of a dot, one accent row
// and red danger rows that fill solid on hover, and submenus that fly out beside their row. Every
// right-click in Waffle opens one of these.
use std::{cell::RefCell, rc::Rc, time::Duration};

use gpui_kit::{
    AnyElement, App, Bounds, Context, Div, Entity, FocusHandle, Focusable, FontWeight, Hsla, MouseButton, Pixels, Point, ScrollHandle, SharedString, Stateful, Window,
    component::{
        input::{Input, InputState},
    },
    div, img, point, prelude::*, px, size,
};

use crate::ui::Icon;
use crate::{
    Waffle,
    discord::{Emoji, Status},
    icons::Glyph,
    palette,
    ui::{self, RADIUS_SM, SURFACE_INSET, Squircle},
};

pub type Act = Rc<dyn Fn(&mut Waffle, &mut Window, &mut Context<Waffle>)>;
pub(crate) mod dialog;
mod keys;
mod width;
pub use dialog::Dialog;

type Build = Rc<dyn Fn(&Waffle, &App) -> Vec<Entry>>;
type OnConfirm = Rc<dyn Fn(&mut Waffle, String, &mut Window, &mut Context<Waffle>)>;
type SetValue = Rc<dyn Fn(&mut Waffle, f32, &mut Context<Waffle>)>;

pub(crate) const WIDTH: f32 = 248.;
const SUB_WIDTH: f32 = 208.;
// A submenu holding checkbox rows widens so their labels fit beside the box.
const SUB_WIDE: f32 = 236.;
// Rows are 34px: 6px padding around a 14px label on its 20px line; a sub-line adds 16.
const ROW: f32 = 34.;
const HINT_ROW: f32 = 48.;
const SEPARATOR: f32 = 9.;
const SLIDER_ROW: f32 = 68.;
// A quick reaction's cell in a message menu, and the warning mark that leads a dialog's title.
const QUICK_CELL: f32 = 38.;
const WARN_MARK: f32 = 22.;
const EMOJI_ROW: f32 = 44.;
const HEADER: f32 = 52.;
// The search field's 40px and the 4px under it.
const SEARCH_ROW: f32 = 44.;
const LABEL: f32 = 26.;
// Rows sit 1px apart.
const GAP: f32 = 1.;
const LEAD: f32 = 18.;
// A radio button in a row, the checkbox's size.
const MENU_RADIO: f32 = 18.;
// Submenus open on hover after a short intent delay, then fade in on the pop duration.
const SUB_DELAY: Duration = Duration::from_millis(80);

#[derive(Clone)]
pub enum Entry {
    Item(Item),
    Separator,
    // The target the menu is about: an avatar, server or channel tile, its name and one line.
    Header { lead: HeadLead, title: SharedString, subtitle: Option<SharedString> },
    // Quick reactions on top of the message menu: recent emoji, one click each, then the full picker.
    Emojis { quick: Vec<(Emoji, Act)>, more: Act },
    // `scale` is the value at the track's end: 2.0 reads 0 to 200%, 4.0 reads 0 to 400%.
    Slider { label: SharedString, key: SharedString, value: f32, scale: f32, on_set: SetValue },
    // A field atop the rows that filters them as you type; it holds the keyboard while the menu is open.
    Search(Entity<InputState>),
    // A group's name over its rows (Sort & View's "Sort by").
    Label(SharedString),
    // The same, led by whose they are: a service's bundled logo.
    Brand { picture: &'static str, name: SharedString },
}

#[derive(Clone)]
pub enum HeadLead {
    Avatar { url: String, status: Option<crate::discord::Mark> },
    Server { icon: Option<String>, name: String },
    Tile(Glyph),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tone {
    Plain,
    // The one action the menu exists to offer (Invite people).
    Accent,
    Danger,
}

#[derive(Clone, Copy)]
enum Mark {
    Check(bool),
    // One of a group: the chosen row takes a fill a step above hover, no dot.
    Radio(bool),
    // One of a group, with its radio button: for a card holding several groups, whose filled rows would
    // read as one multiple choice.
    RadioButton(bool),
}

#[derive(Clone)]
enum Lead {
    Glyph(Glyph),
    Emoji(Emoji),
    Status(Status),
    // A role's colour as a 12px dot.
    Dot(u32),
    Server { icon: Option<String>, name: String },
}

#[derive(Clone)]
pub struct Item {
    label: SharedString,
    hint: Option<SharedString>,
    tone: Tone,
    mark: Option<Mark>,
    lead: Option<Lead>,
    sub: Vec<Entry>,
    act: Option<Act>,
    disabled: bool,
    // A key combo in saved-keybind form, drawn as key caps at the row's end.
    shortcut: Option<&'static str>,
    // A quiet value at the row's end (how much room an account has).
    end: Option<SharedString>,
}

pub fn item(label: impl Into<SharedString>, act: impl Fn(&mut Waffle, &mut Window, &mut Context<Waffle>) + 'static) -> Item {
    Item { label: label.into(), hint: None, tone: Tone::Plain, mark: None, lead: None, sub: Vec::new(), act: Some(Rc::new(act)), disabled: false, shortcut: None, end: None }
}

pub fn submenu(label: impl Into<SharedString>, entries: Vec<Entry>) -> Item {
    Item { label: label.into(), hint: None, tone: Tone::Plain, mark: None, lead: None, sub: entries, act: None, disabled: false, shortcut: None, end: None }
}

pub fn slider(label: impl Into<SharedString>, key: impl Into<SharedString>, value: f32, on_set: impl Fn(&mut Waffle, f32, &mut Context<Waffle>) + 'static) -> Entry {
    slider_scaled(label, key, value, 2., on_set)
}

pub fn slider_scaled(label: impl Into<SharedString>, key: impl Into<SharedString>, value: f32, scale: f32, on_set: impl Fn(&mut Waffle, f32, &mut Context<Waffle>) + 'static) -> Entry {
    Entry::Slider { label: label.into(), key: key.into(), value, scale, on_set: Rc::new(on_set) }
}

pub fn label(text: impl Into<SharedString>) -> Entry {
    Entry::Label(text.into())
}

pub fn header(lead: HeadLead, title: impl Into<SharedString>, subtitle: Option<SharedString>) -> Entry {
    Entry::Header { lead, title: title.into(), subtitle }
}

impl Item {
    pub fn shortcut(mut self, combo: &'static str) -> Self {
        self.shortcut = Some(combo);
        self
    }

    // What clicking a row that also opens a submenu does.
    pub fn run(mut self, act: impl Fn(&mut Waffle, &mut Window, &mut Context<Waffle>) + 'static) -> Self {
        self.act = Some(Rc::new(act));
        self
    }

    pub fn hint(mut self, hint: impl Into<SharedString>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    pub fn end(mut self, end: impl Into<SharedString>) -> Self {
        self.end = Some(end.into());
        self
    }

    pub fn danger(mut self) -> Self {
        self.tone = Tone::Danger;
        self
    }

    pub fn checked(mut self, on: bool) -> Self {
        self.mark = Some(Mark::Check(on));
        self
    }

    pub fn radio(mut self, on: bool) -> Self {
        self.mark = Some(Mark::Radio(on));
        self
    }

    pub fn radio_button(mut self, on: bool) -> Self {
        self.mark = Some(Mark::RadioButton(on));
        self
    }

    pub fn brand(mut self) -> Self {
        self.tone = Tone::Accent;
        self
    }

    pub fn disabled(mut self) -> Self {
        self.disabled = true;
        self
    }

    pub fn icon(mut self, glyph: Glyph) -> Self {
        self.lead = Some(Lead::Glyph(glyph));
        self
    }

    pub fn emoji(mut self, emoji: Emoji) -> Self {
        self.lead = Some(Lead::Emoji(emoji));
        self
    }

    pub fn status(mut self, status: Status) -> Self {
        self.lead = Some(Lead::Status(status));
        self
    }

    // A role row's colour; a role without one keeps the slot empty.
    pub fn dot(mut self, color: Option<u32>) -> Self {
        self.lead = color.map(Lead::Dot);
        self
    }

    pub fn server(mut self, icon: Option<String>, name: String) -> Self {
        self.lead = Some(Lead::Server { icon, name });
        self
    }

    pub fn entry(self) -> Entry {
        Entry::Item(self)
    }

    fn height(&self) -> f32 {
        if self.hint.is_some() { HINT_ROW } else { ROW }
    }

    fn chosen(&self) -> bool {
        matches!(self.mark, Some(Mark::Radio(true)))
    }
}

impl Entry {
    pub fn is_copy_id(&self) -> bool {
        matches!(self, Entry::Item(item) if item.label.starts_with("Copy ") && item.label.ends_with(" ID"))
    }

    fn height(&self) -> f32 {
        match self {
            Entry::Item(item) => item.height(),
            Entry::Separator => SEPARATOR,
            Entry::Header { .. } => HEADER,
            Entry::Slider { .. } => SLIDER_ROW,
            Entry::Emojis { .. } => EMOJI_ROW,
            Entry::Label(_) | Entry::Brand { .. } => LABEL,
            Entry::Search(_) => SEARCH_ROW,
        }
    }

    fn search(&self) -> Option<&Entity<InputState>> {
        match self {
            Entry::Search(input) => Some(input),
            _ => None,
        }
    }

    fn has_lead(&self) -> bool {
        matches!(self, Entry::Item(Item { lead: Some(_), .. }))
    }

    fn has_check(&self) -> bool {
        matches!(self, Entry::Item(Item { mark: Some(Mark::Check(_)), .. }))
    }
}

// Rows above entry `i`, with the gaps between them: where its top sits below the card's first row.
fn offset(entries: &[Entry], i: usize) -> f32 {
    entries[..i].iter().map(|e| e.height() + GAP).sum()
}

fn card_height(entries: &[Entry]) -> f32 {
    offset(entries, entries.len()) - GAP + 2. * SURFACE_INSET
}

// The entries of the card a submenu path opens; the top level when the path no longer fits.
fn level_at<'a>(top: &'a [Entry], path: &[usize]) -> &'a [Entry] {
    let mut level = top;
    for &i in path {
        match level.get(i) {
            Some(Entry::Item(item)) if !item.sub.is_empty() => level = &item.sub,
            _ => return top,
        }
    }
    level
}

// The next row the keyboard can land on, wrapping; disabled rows and non-rows are skipped.
fn step(entries: &[Entry], from: Option<usize>, down: bool) -> Option<usize> {
    let rows: Vec<usize> = entries.iter().enumerate().filter(|(_, e)| matches!(e, Entry::Slider { .. }) || matches!(e, Entry::Item(item) if !item.disabled)).map(|(i, _)| i).collect();
    let at = from.and_then(|f| rows.iter().position(|&r| r == f));
    let n = rows.len();
    if n == 0 {
        return None;
    }
    let next = match (at, down) {
        (None, true) => 0,
        (None, false) => n - 1,
        (Some(at), true) => (at + 1) % n,
        (Some(at), false) => (at + n - 1) % n,
    };
    Some(rows[next])
}

// The rows named in `labels` run only once `first` says they may: a settings window that has to close before them.
pub fn gated(entries: Vec<Entry>, labels: &[&str], first: fn(&mut Waffle, &mut Context<Waffle>) -> bool) -> Vec<Entry> {
    entries
        .into_iter()
        .map(|entry| match entry {
            Entry::Item(mut row) if labels.contains(&row.label.as_ref()) => {
                row.act = row.act.map(|act| -> Act {
                    Rc::new(move |this, window, cx| {
                        if first(this, cx) {
                            act(this, window, cx);
                        }
                    })
                });
                Entry::Item(row)
            }
            entry => entry,
        })
        .collect()
}

// Drops separators that would sit at the top, bottom or next to another, so menus can be built
// from optional groups without stray lines.
pub fn tidy(entries: Vec<Entry>) -> Vec<Entry> {
    let mut out: Vec<Entry> = Vec::new();
    for entry in entries {
        let after_separator = matches!(out.last(), None | Some(Entry::Separator) | Some(Entry::Header { .. }));
        if matches!(entry, Entry::Separator) && after_separator {
            continue;
        }
        out.push(entry);
    }
    if matches!(out.last(), Some(Entry::Separator)) {
        out.pop();
    }
    out
}

// An open menu rebuilds its entries from current state every frame, so checkboxes, sliders and
// labels stay true after each click.
pub struct OpenMenu {
    at: Point<Pixels>,
    build: Build,
    // The open submenu at each level, as indexes from the top-level entries down.
    sub: Vec<usize>,
    // The keyboard's row in the deepest open card; the pointer clears it.
    cursor: Option<usize>,
    focus: FocusHandle,
    // Whatever had the keyboard before the menu took it, to hand it back on close.
    restore: RefCell<Option<FocusHandle>>,
    // Each open card's bounds, top level first, as last drawn.
    cards: RefCell<Vec<Bounds<Pixels>>>,
    // Each open card's scroll, by the path that opened it.
    scrolls: RefCell<Vec<(Vec<usize>, ScrollHandle)>>,
    tunnel: ui::Tunnel,
    // A sibling's submenu path, held back while the pointer tunnels toward the open submenu's card
    // (an index into `cards`).
    pending: Option<(usize, Vec<usize>)>,
    // The top card's width when it isn't the standard one (a select's menu spans its field).
    width: Option<f32>,
    // What the second press of a double click where it opened does instead.
    twice: Option<Twice>,
}

type Twice = Rc<dyn Fn(&mut Waffle, &mut Window, &mut Context<Waffle>)>;
// How far apart the two presses can be.
const TWICE_SLACK: Pixels = ui::ICON_XS;

impl Waffle {
    pub(crate) fn open_menu(&mut self, at: Point<Pixels>, entries: Vec<Entry>, cx: &mut Context<Self>) {
        self.open_live_menu(at, move |_, _| entries.clone(), cx);
    }

    // A menu built from state each time it's drawn, e.g. one whose checkboxes change.
    pub(crate) fn open_live_menu(&mut self, at: Point<Pixels>, build: impl Fn(&Waffle, &App) -> Vec<Entry> + 'static, cx: &mut Context<Self>) {
        self.menu = Some(OpenMenu { at, build: Rc::new(move |this, cx| tidy(build(this, cx))), sub: Vec::new(), cursor: None, focus: cx.focus_handle(), restore: RefCell::new(None), cards: RefCell::default(), scrolls: RefCell::default(), tunnel: ui::Tunnel::default(), pending: None, width: None, twice: None });
        cx.notify(); // lint-allow(global-notify): the menu and its dialogs are drawn by the root, over the columns
    }

    /// Where the open menu dropped from. A row and the list around it both hear a right-click; the row's menu, opened
    /// there first, tells the list to leave it.
    pub(crate) fn menu_at(&self) -> Option<Point<Pixels>> {
        self.menu.as_ref().map(|m| m.at)
    }

    /// A double click on what opened the menu does `run`: the menu's backdrop is over it by the second press.
    pub(crate) fn set_menu_twice(&mut self, run: impl Fn(&mut Waffle, &mut Window, &mut Context<Waffle>) + 'static) {
        if let Some(menu) = &mut self.menu {
            menu.twice = Some(Rc::new(run));
        }
    }

    fn on_menu_twice(&mut self, e: &gpui_kit::MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = self.menu.as_ref().filter(|_| e.button == MouseButton::Left && e.click_count == 2) else { return };
        let away = e.position - menu.at;
        let near = away.x.abs() <= TWICE_SLACK && away.y.abs() <= TWICE_SLACK;
        let Some(run) = menu.twice.clone().filter(|_| near) else { return };
        cx.stop_propagation();
        self.shut_menu(window, cx);
        run(self, window, cx);
    }

    // The open menu's top card at `width` instead of the standard 248px.
    pub(crate) fn set_menu_width(&mut self, width: f32) {
        if let Some(menu) = &mut self.menu {
            menu.width = Some(width);
        }
    }

    // Demo scenes open a submenu chain without hovering.
    #[cfg(debug_assertions)]
    pub(crate) fn open_submenus(&mut self, path: Vec<usize>) {
        if let Some(menu) = &mut self.menu {
            menu.sub = path;
        }
    }

    // Demo scenes open a top-level submenu by its label.
    #[cfg(debug_assertions)]
    pub(crate) fn open_submenu_named(&mut self, label: &str, cx: &App) {
        let Some(build) = self.menu.as_ref().map(|m| m.build.clone()) else { return };
        let index = build(self, cx).iter().position(|e| matches!(e, Entry::Item(item) if item.label == label));
        if let (Some(menu), Some(index)) = (&mut self.menu, index) {
            menu.sub = vec![index];
        }
    }

    // Hovering a row opens its submenu and closes any deeper one from a sibling, unless the pointer is
    // tunnelling across the sibling toward the open submenu: then the switch waits for the grace.
    fn hover_menu_row(&mut self, row: &[usize], next: Vec<usize>, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(menu) = &mut self.menu else { return };
        let depth = row.len();
        let leaves_open_sub = menu.sub.len() >= depth && menu.sub[..depth] != *row && menu.sub[..depth - 1] == row[..depth - 1];
        let open_card = menu.cards.borrow().get(depth).copied();
        if leaves_open_sub && open_card.is_some_and(|card| menu.tunnel.heading_to(at, card)) {
            menu.pending = Some((depth, next.clone()));
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(ui::TUNNEL_GRACE).await;
                this.update(cx, |this, cx| {
                    if this.menu.as_ref().is_some_and(|m| m.pending.as_ref().is_some_and(|(_, p)| *p == next)) {
                        this.apply_menu_sub(next, cx);
                    }
                })
                .ok();
            })
            // lint-allow(detached-task): ends itself after the one grace timer, and holds only a WeakEntity.
            .detach();
            return;
        }
        self.apply_menu_sub(next, cx);
    }

    fn apply_menu_sub(&mut self, next: Vec<usize>, cx: &mut Context<Self>) {
        let Some(menu) = &mut self.menu else { return };
        menu.pending = None;
        if menu.sub != next || menu.cursor.is_some() {
            menu.sub = next;
            menu.cursor = None;
            cx.notify(); // lint-allow(global-notify): the menu and its dialogs are drawn by the root, over the columns
        }
    }

    // A held-back switch lands as soon as the pointer stops heading for the open submenu.
    fn track_menu_pointer(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(menu) = &mut self.menu else { return };
        menu.tunnel.track(at);
        let Some((depth, next)) = menu.pending.clone() else { return };
        let open_card = menu.cards.borrow().get(depth).copied();
        if !open_card.is_some_and(|card| menu.tunnel.heading_to(at, card)) {
            self.apply_menu_sub(next, cx);
        }
    }

    // Closes the menu and gives the keyboard back to what had it.
    fn shut_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = self.menu.take() else { return };
        if let Some(previous) = menu.restore.take() {
            window.focus(&previous, cx);
        }
        cx.notify(); // lint-allow(global-notify): the menu and its dialogs are drawn by the root, over the columns
    }

    fn run_menu_item(&mut self, path: &[usize], window: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = &self.menu else { return };
        let top = (menu.build)(self, cx);
        let mut entries = &top;
        let mut found: Option<&Item> = None;
        for &i in path {
            let Some(Entry::Item(item)) = entries.get(i) else { return };
            found = Some(item);
            entries = &item.sub;
        }
        let Some(item) = found else { return };
        let Some(act) = item.act.clone().filter(|_| !item.disabled) else { return };
        // Checkbox and radio rows stay open so several can be flipped.
        let keep_open = item.mark.is_some();
        if !keep_open {
            self.shut_menu(window, cx);
        }
        act(self, window, cx);
        cx.notify(); // lint-allow(global-notify): a menu row can run any action, which changes what any column draws
    }

    pub(crate) fn render_menu(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let menu = self.menu.as_ref()?;
        let entries = (menu.build)(self, cx);
        // What it acted on is gone, e.g. a call that ended while its menu was open.
        if entries.is_empty() {
            let waffle = cx.weak_entity();
            window.defer(cx, move |window, cx| {
                _ = waffle.update(cx, |this, cx| {
                    if this.menu.as_ref().is_some_and(|m| (m.build)(this, cx).is_empty()) {
                        this.shut_menu(window, cx);
                    }
                });
            });
            return None;
        }
        // The menu takes the keyboard while it's open, into its search field when it has one.
        let target = level_at(&entries, &menu.sub).iter().find_map(Entry::search).or_else(|| entries.iter().find_map(Entry::search)).map_or_else(|| menu.focus.clone(), |input| input.read(cx).focus_handle(cx));
        if !target.is_focused(window) {
            if !menu.focus.contains_focused(window, cx) {
                *menu.restore.borrow_mut() = window.focused(cx);
            }
            window.focus(&target, cx);
        }
        let viewport = window.viewport_size();
        let (vw, vh) = (f32::from(viewport.width), f32::from(viewport.height));
        // Opens toward the side with room, rising from the corner at the pointer (overlays.html's live menu).
        let (at_x, at_y, height) = (f32::from(menu.at.x), f32::from(menu.at.y), card_height(&entries));
        let width = menu.width.unwrap_or_else(|| width::fitting(&entries, WIDTH, window, cx));
        let (flip_x, flip_y) = (at_x + width > vw - 8., at_y + height > vh - 8.);
        // Never over the window's title line, where the traffic lights and Windows' caption buttons sit.
        let floor = f32::from(ui::FLOAT_EDGES.top);
        let x = if flip_x { at_x - width } else { at_x }.max(8.);
        let y = if flip_y { (at_y - height).max(floor) } else { at_y.max(floor) };
        // Keyed by where it opened, so a fresh right-click replays the rise.
        let open_key = format!("{at_x:.0}-{at_y:.0}");
        // A card taller than the window stops at its edges and scrolls.
        let room = vh - floor - 8.;
        let mut bounds = vec![Bounds::new(point(px(x), px(y)), size(px(width), px(height.min(room))))];
        let top = self.menu_card(&entries, &[], menu.sub.first().copied(), menu.cursor.filter(|_| menu.sub.is_empty()), width, cx).left(px(x)).top(px(y)).max_h(px(room));
        let mut cards = vec![ui::rise(top.transform_origin(ui::corner(flip_x, flip_y)), SharedString::from(format!("menu-rise-{open_key}")), Duration::ZERO).into_any_element()];
        // One flyout per open level beside its parent row, its first row level with that row; it
        // flips to the left at the window's edge.
        let (mut level, mut card_x, mut card_y, mut card_w) = (&entries, x, y, width);
        for (depth, &i) in menu.sub.iter().enumerate() {
            let Some(Entry::Item(item)) = level.get(i) else { break };
            if item.sub.is_empty() {
                break;
            }
            let sub_w = width::fitting(&item.sub, if item.sub.iter().any(Entry::has_check) { SUB_WIDE } else { SUB_WIDTH }, window, cx);
            let flip = card_x + card_w + 4. + sub_w >= vw;
            card_x = if flip { card_x - sub_w - 4. } else { card_x + card_w + 4. };
            let sub_h = card_height(&item.sub).min(room);
            let row_y = card_y + offset(level, i) + f32::from(menu.scroll(&menu.sub[..depth]).offset().y);
            card_y = row_y.min(vh - sub_h - 8.).max(floor);
            card_w = sub_w;
            bounds.push(Bounds::new(point(px(card_x), px(card_y)), size(px(sub_w), px(sub_h))));
            let path = &menu.sub[..=depth];
            let cursor = menu.cursor.filter(|_| depth + 1 == menu.sub.len());
            let card = self.menu_card(&item.sub, path, menu.sub.get(depth + 1).copied(), cursor, sub_w, cx).left(px(card_x)).top(px(card_y)).max_h(px(room));
            cards.push(ui::rise(card.transform_origin(ui::corner(flip, false)), SharedString::from(format!("menu-rise-{open_key}-{path:?}")), SUB_DELAY).into_any_element());
            level = &item.sub;
        }
        *menu.cards.borrow_mut() = bounds;
        Some(
            div()
                .id("menu-backdrop")
                .absolute()
                .inset_0()
                .occlude()
                .track_focus(&menu.focus)
                .on_key_down(cx.listener(Self::on_menu_key))
                // Before a focused search field's own Escape, which may keep the key for itself.
                .capture_action(cx.listener(|this, _: &gpui_kit::component::input::Escape, window, cx| this.on_menu_escape(window, cx)))
                .on_mouse_move(cx.listener(|this, e: &gpui_kit::MouseMoveEvent, _, cx| this.track_menu_pointer(e.position, cx)))
                .capture_any_mouse_down(cx.listener(Self::on_menu_twice))
                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| this.shut_menu(window, cx)))
                .on_mouse_down(MouseButton::Right, cx.listener(|this, _, window, cx| this.shut_menu(window, cx)))
                .children(cards)
                .into_any_element(),
        )
    }

    fn menu_card(&self, entries: &[Entry], path: &[usize], open_sub: Option<usize>, cursor: Option<usize>, width: f32, cx: &mut Context<Self>) -> ui::Springy<Stateful<Div>> {
        // Rows line their labels up: when any row has a leading icon, the others keep its slot.
        let lead_slot = entries.iter().any(Entry::has_lead);
        let rows: Vec<AnyElement> = entries
            .iter()
            .enumerate()
            .map(|(i, entry)| match entry {
                Entry::Separator => separator().into_any_element(),
                Entry::Header { lead, title, subtitle } => menu_header(lead, title.clone(), subtitle.clone(), cx).into_any_element(),
                Entry::Slider { label, key, value, scale, on_set } => {
                    let ring = ui::shadow(palette::accent_ink(cx), 0., 0., 0., 2., true);
                    self.menu_range(label.clone(), key.clone(), *value, *scale, on_set.clone(), cx).when(cursor == Some(i), |d| d.squircle(RADIUS_SM).shadow(vec![ring])).into_any_element()
                }
                Entry::Emojis { quick, more } => quick_reactions(quick, more.clone(), cx).into_any_element(),
                Entry::Label(text) => menu_label(text.clone(), cx).into_any_element(),
                Entry::Brand { picture, name } => menu_label(SharedString::default(), cx).flex().items_center().gap_2().child(img(*picture).size(ui::ICON_SM).flex_none().object_fit(gpui_kit::ObjectFit::Contain)).child(ui::line(name.clone())).into_any_element(),
                Entry::Search(input) => div().h(px(SEARCH_ROW)).pb_1().child(ui::InputGroup::search(SharedString::from(format!("menu-search-{path:?}")), input, cx)).into_any_element(),
                Entry::Item(item) => {
                    let mut item_path = path.to_vec();
                    item_path.push(i);
                    self.menu_row(item, item_path, open_sub == Some(i), cursor == Some(i), lead_slot, cx).into_any_element()
                }
            })
            .collect();
        let scroll = self.menu.as_ref().map(|menu| menu.scroll(path)).unwrap_or_default();
        // lint-allow(raw-scroll): the menu card scrolls itself only when it is taller than the window; ui::ScrollArea::fading would wrap the card whose own bounds place the flyouts
        ui::PopoverContent::new(cx).w(px(width)).id(SharedString::from(format!("menu-{path:?}"))).absolute().overflow_y_scroll().scroll_fade(ui::SCROLL_FADE).track_scroll(&scroll).on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()).children(rows)
    }

    fn menu_range(&self, label: SharedString, key: SharedString, value: f32, scale: f32, on_set: SetValue, cx: &mut Context<Self>) -> Div {
        ui::col()
            .h(px(SLIDER_ROW))
            .pt_1p5()
            .pb_2p5()
            .px_2p5()
            .gap_2()
            .child(
                ui::row().items_stretch()
                    .justify_between()
                    .text_size(ui::TEXT_SM)
                    .line_height(ui::LINE_SM)
                    .font_weight(FontWeight::NORMAL)
                    .text_color(palette::text(cx))
                    .child(label)
                    .child(div().text_color(palette::muted(cx)).child(format!("{:.0}%", value * scale * 100.))),
            )
            .child(self.range(key, value, None, move |this, f, cx| on_set(this, f, cx), cx))
    }

    fn menu_row(&self, item: &Item, path: Vec<usize>, sub_open: bool, keyboard: bool, lead_slot: bool, cx: &mut Context<Self>) -> ui::Control {
        let has_sub = !item.sub.is_empty();
        let run_path = path.clone();
        // Keyboard focus: the hover fill and a 2px accent ring inside the row.
        let ring = ui::shadow(palette::accent_ink(cx), 0., 0., 0., 2., true);
        menu_item_row(SharedString::from(format!("menu-item-{path:?}")), item, sub_open || keyboard, lead_slot, cx)
            .when(keyboard, |row| row.shadow(vec![ring]))
            // Hovering a row opens its submenu and closes any deeper one from a sibling.
            .on_hover(cx.listener(move |this, hovered: &bool, window, cx| {
                if *hovered {
                    let next = if has_sub { path.clone() } else { path[..path.len() - 1].to_vec() };
                    this.hover_menu_row(&path, next, window.mouse_position(), cx);
                }
            }))
            .on_click(cx.listener(move |this, _, window, cx| this.run_menu_item(&run_path, window, cx)))
    }

}

// One menu row built on `ui::menu_row`, styled by the item's tone, mark and lead; callers add `.on_click`
// (and hover for submenus).
pub(crate) fn menu_item_row(id: SharedString, item: &Item, sub_open: bool, lead_slot: bool, cx: &App) -> ui::Control {
    let has_sub = !item.sub.is_empty();
    let chosen = item.chosen();
    let row = match item.tone {
        Tone::Danger => ui::DropdownMenuItem::new(id.clone(), cx).danger(cx),
        Tone::Accent => ui::DropdownMenuItem::new(id.clone(), cx).accent(cx),
        Tone::Plain => ui::DropdownMenuItem::new(id.clone(), cx).toggled(chosen, cx),
    };
    let lead = item.lead.as_ref().map(|lead| match lead {
        Lead::Glyph(glyph) => div().when_some(plain_icon(item, cx), |d, ink| d.text_color(ink)).child(Icon::new(*glyph).size(px(LEAD))).into_any_element(),
        Lead::Emoji(emoji) => emoji_face(emoji, LEAD).into_any_element(),
        // The 14px presence mark with no ring of its own.
        Lead::Status(status) => ui::status_mark(*status, 14.).into_any_element(),
        Lead::Dot(color) => div().size_3().rounded_full().bg(palette::data_color(*color)).into_any_element(),
        Lead::Server { icon, name } => ui::server_tile(icon.as_deref(), name, 20., cx),
    });
    let lead = lead.or_else(|| lead_slot.then(|| div().size(px(LEAD)).into_any_element()));
    let (hint, hint_hover) = hint_inks(item, cx);
    let quiet = if sub_open || chosen { hint_hover } else { palette::faint(cx) };
    let end_group = id.clone();
    row.group(id.clone())
        .min_h(px(item.height()))
        .line_height(ui::LINE_SM)
        .highlighted(sub_open)
        .disabled(item.disabled)
        .children(lead.map(|lead| ui::row().size(px(LEAD)).flex_none().justify_center().child(lead)))
        .child(
            ui::col().min_h_0()
                .flex_1()
                .child(ui::line(item.label.clone()))
                .children(item.hint.clone().map(|text| {
                    div()
                        .text_size(ui::TEXT_XS)
                        .line_height(ui::LINE_XS)
                        .font_weight(FontWeight::NORMAL)
                        .text_color(if sub_open { hint_hover } else { hint })
                        .group_hover(id.clone(), move |s| s.text_color(hint_hover))
                        .child(text)
                })),
        )
        .children(item.end.clone().map(|end| div().flex_none().text_size(ui::TEXT_XS).font_weight(FontWeight::NORMAL).text_color(quiet).group_hover(end_group, move |s| s.text_color(hint_hover)).child(end)))
        .when_some(item.shortcut, |d, combo| d.child(crate::settings::key_caps(&crate::feed_keys::platform_combo(combo))))
        .when_some(item.mark, |d, mark| match mark {
            Mark::Check(on) => d.child(ui::Checkbox::mark(if on { ui::Check::On } else { ui::Check::Off })),
            Mark::Radio(_) => d,
            Mark::RadioButton(on) => d.child(ui::RadioGroupItem::mark(on).scoped(MENU_RADIO, palette::line_strong(cx))),
        })
        .when(has_sub, |d| d.child(div().text_color(quiet).group_hover(id, move |s| s.text_color(hint_hover)).child(Icon::new(Glyph::ChevronRight).size(ui::ICON_SM))))
}

// A plain row's icon stays muted under the pointer (strong on the chosen radio row, faint when disabled);
// danger and accent icons follow the row's ink.
fn plain_icon(item: &Item, cx: &App) -> Option<Hsla> {
    if item.disabled {
        return Some(palette::faint(cx));
    }
    match item.tone {
        Tone::Plain if item.chosen() => Some(palette::strong(cx)),
        Tone::Plain => Some(palette::muted(cx)),
        Tone::Danger | Tone::Accent => None,
    }
}

// A row's sub-line at rest and under the pointer: faint, white on a danger row's fill, muted when disabled.
fn hint_inks(item: &Item, cx: &App) -> (Hsla, Hsla) {
    let (muted, faint) = (palette::muted(cx), palette::faint(cx));
    if item.disabled {
        return (muted, muted);
    }
    match item.tone {
        Tone::Danger => (ui::mix(palette::danger_ink(cx), muted, 0.2), gpui_kit::white().opacity(0.88)),
        // The fill of a hovered or chosen row is firmer on glass, so what's faint on it steps up.
        Tone::Accent | Tone::Plain if ui::glass_on() => (if item.chosen() { palette::text(cx) } else { faint }, palette::text(cx)),
        Tone::Accent | Tone::Plain => (faint, faint),
    }
}

pub(crate) fn separator() -> Div {
    div().h(px(SEPARATOR)).flex_none().py_1().px_2().child(ui::Separator::new().w_full())
}

fn menu_label(text: SharedString, cx: &App) -> Div {
    div().h(px(LABEL)).flex_none().px_2p5().pt_2().text_size(ui::TEXT_XS).line_height(ui::LINE_XS).font_weight(FontWeight::SEMIBOLD).text_color(palette::faint(cx)).child(text)
}

fn menu_header(lead: &HeadLead, title: SharedString, subtitle: Option<SharedString>, cx: &App) -> Div {
    let overlay = ui::float_ground(cx);
    let lead = match lead {
        HeadLead::Avatar { url, status } => crate::layout::avatar_with_status(url, 32., *status, overlay),
        HeadLead::Server { icon, name } => ui::server_tile(icon.as_deref(), name, 32., cx),
        HeadLead::Tile(glyph) => ui::row().size_8().squircle(RADIUS_SM).bg(palette::selected(cx)).text_color(palette::strong(cx)).justify_center().child(Icon::new(*glyph).size(ui::ICON_LG)).into_any_element(),
    };
    ui::row()
        .h(px(HEADER))
        .flex_none()
        .pt_2()
        .pb_2p5()
        .px_2p5()
        .gap_2p5()
        .child(div().flex_none().child(lead))
        .child(
            ui::col().min_h_0()
                .flex_1()
                .child(ui::line(title).text_size(ui::TEXT_SM).line_height(ui::LINE_DETAIL).font_weight(FontWeight::MEDIUM).text_color(palette::strong(cx)))
                .children(subtitle.map(|s| ui::line(s).text_size(ui::TEXT_XS).line_height(ui::LINE_XS).text_color(palette::muted(cx)))),
        )
}

fn quick_reactions(quick: &[(Emoji, Act)], more: Act, cx: &mut Context<Waffle>) -> Div {
    let (fill, press, muted, strong) = (palette::selected(cx), palette::press(cx), palette::muted(cx), palette::strong(cx));
    let cell = |id: SharedString, ink: Hsla| {
        ui::pressable(div().id(id), 0.97)
            .flex_1()
            .h(px(QUICK_CELL))
            .squircle(RADIUS_SM)
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .bg(fill)
            .text_color(muted)
            .hover(move |s| s.bg(press).text_color(ink))
    };
    let faces = quick.iter().enumerate().map(|(j, (emoji, act))| {
        let act = act.clone();
        cell(SharedString::from(format!("menu-emoji-{j}")), strong).child(emoji_face(emoji, 20.)).on_click(cx.listener(move |this, _, window, cx| {
            this.shut_menu(window, cx);
            act(this, window, cx);
        }))
    });
    let picker = cell("menu-emoji-more".into(), strong)
        .child(Icon::new(Glyph::Emoji).size(ui::ICON_LG))
        .on_click(cx.listener(move |this, _, window, cx| {
            this.shut_menu(window, cx);
            more(this, window, cx);
        }));
    ui::row().items_stretch().h(px(EMOJI_ROW)).flex_none().pt_0p5().px_0p5().pb_1().gap_1().children(faces).child(picker)
}

pub(crate) fn emoji_face(emoji: &Emoji, size: f32) -> AnyElement {
    match emoji.url() {
        // One that won't load leaves the smiley in its place, never a gap.
        Some(url) => img(url).size(px(size)).with_fallback(move || Icon::new(Glyph::Emoji).size(px(size)).into_any_element()).into_any_element(),
        None => div().text_size(px(size)).line_height(px(size)).child(emoji.name.clone()).into_any_element(),
    }
}

impl Waffle {
    // Runs a REST call in the background; a failure shows as a toast, success runs `then`.
    pub(crate) fn rest(
        &mut self,
        method: crate::discord::Method,
        path: String,
        body: Option<serde_json::Value>,
        then: impl FnOnce(&mut Waffle, &mut Context<Waffle>) + 'static,
        cx: &mut Context<Self>,
    ) {
        let Some(client) = self.client.clone() else { return };
        cx.spawn(async move |this, cx| {
            let result = client.call(method, path, body).await;
            this.update(cx, |this, cx| {
                match result {
                    Ok(_) => then(this, cx),
                    Err(error) => this.show_toast(error, cx),
                }
                cx.notify(); // lint-allow(global-notify): `then` can change what any column draws
            })
            .ok();
        })
        // lint-allow(detached-task): ends when the request returns, and holds only a WeakEntity.
        .detach();
    }

    // Discord's optimistic actions: `apply` changes what you see at once, the request goes out
    // in the background, and if Discord refuses, `revert` puts it back and a toast says why.
    pub(crate) fn rest_optimistic(
        &mut self,
        method: crate::discord::Method,
        path: String,
        body: Option<serde_json::Value>,
        apply: impl FnOnce(&mut Waffle, &mut Context<Self>),
        revert: impl FnOnce(&mut Waffle, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        apply(self, cx);
        cx.notify(); // lint-allow(global-notify): `apply` can change what any column draws
        let Some(client) = self.client.clone() else { return };
        cx.spawn(async move |this, cx| {
            let Err(error) = client.call(method, path, body).await else { return };
            this.update(cx, |this, cx| {
                revert(this, cx);
                this.show_toast(error, cx);
            })
            .ok();
        })
        // lint-allow(detached-task): ends when the request returns, and holds only a WeakEntity.
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyboard_steps_over_separators_and_disabled_rows_and_wraps() {
        let noop = |_: &mut Waffle, _: &mut Window, _: &mut Context<Waffle>| {};
        let entries = vec![item("a", noop).entry(), Entry::Separator, item("b", noop).disabled().entry(), item("c", noop).entry()];
        assert_eq!(step(&entries, None, true), Some(0));
        assert_eq!(step(&entries, Some(0), true), Some(3));
        assert_eq!(step(&entries, Some(3), true), Some(0));
        assert_eq!(step(&entries, None, false), Some(3));
        assert_eq!(step(&[Entry::Separator], None, true), None);
    }

    #[test]
    fn tidy_drops_stray_separators() {
        let noop = |_: &mut Waffle, _: &mut Window, _: &mut Context<Waffle>| {};
        let entries = vec![Entry::Separator, item("a", noop).entry(), Entry::Separator, Entry::Separator, item("b", noop).entry(), Entry::Separator];
        let kinds: Vec<bool> = tidy(entries).iter().map(|e| matches!(e, Entry::Separator)).collect();
        assert_eq!(kinds, [false, true, false]);
    }
}
