// The window's columns (the sidebar, the main column, the side panel), each a cached view of its own, so a
// list scrolling or an animation running in one column rebuilds and lays out that column alone: gpui
// notifies the view being drawn, and replays the cached views beside it (see the patch in gpui's view.rs).
//
// A part re-renders whenever the app notifies, so it never shows older state than the rest of the window.
// Each loads its images through a cache stamped by its own renders: a shared cache stamped by the app's
// would evict a replaying column's images while they are still on screen.
use gpui_kit::{AnyElement, AnyView, Context, Entity, IntoElement, Render, StyleRefinement, Subscription, WeakEntity, Window, div, image_cache, prelude::*};

use crate::{Waffle, images::Images};

type RenderFn = fn(&mut Waffle, &mut Window, &mut Context<Waffle>) -> AnyElement;

pub struct Part {
    waffle: WeakEntity<Waffle>,
    render: RenderFn,
    // Which column, for the render counters (perf.rs).
    name: &'static str,
    images: Entity<Images>,
    _observe: Subscription,
}

impl Render for Part {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe(self.name);
        crate::winter::forget(self.name, cx);
        self.images.update(cx, |images, cx| images.next_frame(cx));
        let render = self.render;
        // `query`, not `update`: drawing from Waffle isn't a change to it. Counted as one, it rebuilt the app view
        // and the overlays a frame after any column drew.
        let content = self.waffle.upgrade().map_or_else(|| div().into_any_element(), |waffle| waffle.query(cx, |waffle, cx| render(waffle, window, cx)));
        image_cache(self.images.clone()).size_full().child(content)
    }
}

// The app's parts, made on first draw.
#[derive(Default)]
pub struct Parts {
    nav: Option<Entity<Part>>,
    rail: Option<Entity<Part>>,
    main: Option<Entity<Part>>,
    panel: Option<Entity<Part>>,
    overlays: Option<Entity<Overlays>>,
    dialogs: Option<Entity<Overlays>>,
    pub(crate) connection: Option<Entity<crate::connection_notice::ConnectionNotice>>,
    winter: Option<Entity<crate::winter::Winter>>,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Column {
    Nav,
    // The server rail, inside the Nav column: its own cached view, so scrolling the channel list beside it
    // doesn't rebuild every server tile.
    Rail,
    Main,
    Panel,
}

impl Waffle {
    // `column` as a cached view laid out by `style`; its own content can't size it.
    pub fn part(&mut self, column: Column, style: StyleRefinement, cx: &mut Context<Self>) -> AnyElement {
        let (slot, render, name): (&mut Option<Entity<Part>>, RenderFn, &'static str) = match column {
            Column::Nav => (&mut self.parts.nav, |w, window, cx| w.render_nav(window, cx).into_any_element(), "Nav column"),
            Column::Rail => (&mut self.parts.rail, |w, window, cx| w.render_rail_column(window, cx).into_any_element(), "Rail column"),
            Column::Main => (&mut self.parts.main, Waffle::render_main, "Main column"),
            Column::Panel => (&mut self.parts.panel, |w, window, cx| w.render_panel(window, cx).unwrap_or_else(|| div().into_any_element()), "Panel column"),
        };
        let waffle = cx.entity();
        let part = slot.get_or_insert_with(|| {
            // lint-allow(render-work): made once, on the column's first draw (get_or_insert_with), then kept.
            cx.new(|cx: &mut Context<Part>| Part {
                waffle: waffle.downgrade(),
                render,
                name,
                images: crate::images::new_cache(cx),
                // lint-allow(render-work, global-notify): subscribed once with the part, which notifies itself, following the app.
                _observe: cx.observe(&waffle, |_, _, cx| cx.notify()),
            })
        });
        AnyView::from(part.clone()).cached(style).into_any_element()
    }

    // Re-renders `column` alone, for state only it draws (a hover): notifying the app re-renders every
    // column, since each part observes it.
    pub fn redraw(&mut self, column: Column, cx: &mut Context<Self>) {
        self.table_cache.invalidate();
        self.redraw_hover(column, cx);
    }

    // A redraw for hover state alone, which changes no data: the feed keeps its lookup tables.
    pub fn redraw_hover(&mut self, column: Column, cx: &mut Context<Self>) {
        // The Nav column holds the rail, so its redraws reach the rail too; only the rail's own state and the framework's
        // scroll notifications (which name the view being drawn) stay apart.
        if matches!(column, Column::Nav)
            && let Some(rail) = self.parts.rail.clone()
        {
            rail.update(cx, |_, cx| cx.notify()); // lint-allow(global-notify): notifies the rail part alone
        }
        // The stage draws in the main column, or in its own window while popped out: that window redraws with it.
        if matches!(column, Column::Main) {
            self.redraw_call_popout(cx);
        }
        let part = match column {
            Column::Nav => &self.parts.nav,
            Column::Rail => &self.parts.rail,
            Column::Main => &self.parts.main,
            Column::Panel => &self.parts.panel,
        };
        match part.clone() {
            Some(part) => part.update(cx, |_, cx| cx.notify()), // lint-allow(global-notify): notifies the part alone
            // Not drawn yet: nothing to keep, so the app's redraw draws it.
            None => cx.notify(), // lint-allow(global-notify): the part doesn't exist yet
        }
    }

    // Re-renders what draws over the columns, not the columns: the popovers and pickers, the dialogs, and the root
    // (the menu, the toasts). Notifying an overlay view marks the views above it dirty, the root among them, while
    // the cached columns replay.
    pub fn redraw_overlays(&mut self, cx: &mut Context<Self>) {
        self.table_cache.invalidate();
        let views: Vec<Entity<Overlays>> = self.parts.overlays.iter().chain(&self.parts.dialogs).cloned().collect();
        if views.is_empty() {
            // Not drawn yet: nothing to keep, so the app's redraw draws them.
            return cx.notify(); // lint-allow(global-notify): no overlay view exists yet
        }
        for view in views {
            view.update(cx, |_, cx| cx.notify()); // lint-allow(global-notify): notifies an overlay view alone
        }
    }

    // The popovers (overlays.rs) as a view of their own, so a list scrolling or a hover style in one
    // notifies this view rather than the app.
    pub fn overlays(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let waffle = cx.entity().downgrade();
        // lint-allow(render-work): made once, on the first draw (get_or_insert_with), then kept.
        self.parts.overlays.get_or_insert_with(|| cx.new(|_| Overlays { waffle, render: Waffle::render_overlays, name: "Overlays" })).clone().into_any_element()
    }

    // Waffle winter's snow and decorations, over the columns: a cached view of its own, so its frames redraw it alone.
    pub fn winter_layer(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !crate::winter::active() || self.settings_open() {
            return None;
        }
        // lint-allow(render-work): made once, on the first draw (get_or_insert_with), then kept.
        let layer = self.parts.winter.get_or_insert_with(|| cx.new(crate::winter::Winter::new)).clone();
        Some(AnyView::from(layer).cached(StyleRefinement::default().absolute().inset_0()).into_any_element())
    }

    // The open dialog as a view of its own, for the same reason: built by the app's render, its hover fades asked
    // the app for frames, and every column redrew with them. None while no dialog is open, so the layer above the
    // columns stays empty and isn't deferred.
    pub fn dialogs(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.dialog_open() {
            return None;
        }
        let waffle = cx.entity().downgrade();
        // lint-allow(render-work): made once, on the first draw (get_or_insert_with), then kept.
        Some(self.parts.dialogs.get_or_insert_with(|| cx.new(|_| Overlays { waffle, render: Waffle::render_dialogs, name: "Dialogs" })).clone().into_any_element())
    }
}

// Not cached: it renders whenever the app does, so it's never staler than the app, and on its own when
// something inside it notifies.
pub struct Overlays {
    waffle: WeakEntity<Waffle>,
    render: fn(&mut Waffle, &mut Window, &mut Context<Waffle>) -> Vec<AnyElement>,
    // Which layer, for the render counters (perf.rs).
    name: &'static str,
}

impl Render for Overlays {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe(self.name);
        let render = self.render;
        let overlays = self.waffle.upgrade().map(|waffle| waffle.query(cx, |waffle, cx| render(waffle, window, cx))).unwrap_or_default();
        div().absolute().inset_0().children(overlays)
    }
}
