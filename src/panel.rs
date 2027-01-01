// The side panel (design/css/panels.css .panel): one right-hand frame for the member list and search
// results, with a fixed head and a scrolling body.
use std::collections::HashSet;

use gpui_kit::{
    AnyElement, App, Context, Div, FontWeight, SharedString, Window, linear_color_stop, linear_gradient, relative,
    component::ActiveTheme,
    div, prelude::*, px,
};

use crate::ui::Icon;
use crate::{
    Waffle, Edge,
    discord::{ActivityKind, ListItem, Mark, Member, Presence, Status},
    icons::Glyph,
    layout::{decorated_avatar, nameplate_art, nameplate_tint, playing_avatar},
    palette,
    sidebar::{activity_glyph, channel_glyph},
    ui::{self, Squircle},
};

mod browser;
mod group;
mod keys;
mod lists;
mod remembered;
mod server_threads;
mod thread_people;
pub(crate) mod thread;
pub(crate) mod thread_new;
pub(crate) use browser::ThreadsBrowser;
pub(crate) use lists::has_threads;
pub(crate) use remembered::OpenThreads;
pub(crate) use thread::ThreadPane;

pub(crate) enum RightPanel {
    Members,
    Pins,
    Threads(Box<ThreadsBrowser>),
    Thread(Box<ThreadPane>),
    Search(Box<crate::search_results::Results>),
    ModView(Box<crate::mod_view::ModView>),
}

// The least the chat keeps beside a widened pins or threads panel.
const CHAT_ROOM: f32 = 360.;
// Narrower than this beside the panel, the chat keeps its width and the panel floats over its right edge.
const CHAT_DOCKS_FROM: f32 = 480.;

// The pins' and the threads' widths, each remembered while the panel shows the other or the members.
pub(crate) struct SideWidths {
    pub pins: f32,
    pub threads: f32,
    pub thread: f32,
}

impl Default for SideWidths {
    fn default() -> Self {
        Self { pins: crate::overlays::PINS_PANEL_WIDTH, threads: THREADS_WIDTH, thread: THREADS_WIDTH }
    }
}

// Discord's thread view opens at 400px; its list takes the same.
const THREADS_WIDTH: f32 = 400.;

impl Waffle {
    // Whether the side panel is on screen: a server's (unless hidden), or search results anywhere.
    pub(crate) fn panel_shown(&self) -> bool {
        if !self.panel_open {
            return false;
        }
        match self.right_panel {
            RightPanel::Search(_) | RightPanel::ModView(_) | RightPanel::Pins | RightPanel::Thread(_) => true,
            RightPanel::Threads(_) => self.guild_id.is_some(),
            RightPanel::Members => self.guild_id.is_some() || self.open_group().is_some() || self.dm_recipient().is_some(),
        }
    }

    // The side panel's width while it shows. A 1:1 DM's "members" are its person's profile.
    pub fn panel_column_width(&self) -> Option<f32> {
        self.panel_shown().then(|| self.panel_content_width())
    }

    // The width of what the panel shows, open or not: a closing panel slides out at the width it had.
    fn panel_content_width(&self) -> f32 {
        match &self.right_panel {
            RightPanel::Members => self.panel_width,
            RightPanel::Pins => self.side_widths.pins,
            RightPanel::Threads(_) => self.side_widths.threads,
            RightPanel::Thread(_) => self.side_widths.thread,
            RightPanel::Search(_) => crate::search_results::PANEL_WIDTH,
            RightPanel::ModView(_) => self.panel_width.max(crate::mod_view::PANEL_WIDTH),
        }
    }

    // A panel button: the one for what the panel shows closes it; any other opens it on that.
    pub(crate) fn toggle_members_panel(&mut self, cx: &mut Context<Self>) {
        if self.panel_open && matches!(self.right_panel, RightPanel::Members) {
            return self.close_panel(cx);
        }
        self.show_panel(RightPanel::Members, cx);
    }

    pub(crate) fn show_panel(&mut self, content: RightPanel, cx: &mut Context<Self>) {
        self.forget_side_thread();
        self.right_panel = content;
        self.panel_open = true;
        self.remember_side_thread();
        self.save_columns();
        cx.notify(); // lint-allow(global-notify): opening the side panel resizes the main column beside it
    }

    // Closed, it keeps what it showed: the panel slides out drawing that, and its button opens it again there.
    pub(crate) fn close_panel(&mut self, cx: &mut Context<Self>) {
        self.panel_open = false;
        self.forget_side_thread();
        self.save_columns();
        cx.notify(); // lint-allow(global-notify): closing the side panel resizes the main column beside it
    }

    // Whether the panel is open on this content, for its button's lit state.
    pub(crate) fn panel_showing(&self, content: impl Fn(&RightPanel) -> bool) -> bool {
        self.panel_open && content(&self.right_panel)
    }

    // The panel's width as drawn: it glides between the members', the pins' and the threads' widths, and follows
    // the pointer at once while its edge is dragged.
    fn panel_width_now(&self, window: &mut Window, cx: &mut App) -> f32 {
        let target = self.panel_content_width();
        let dragging = self.drag.as_ref().is_some_and(|d| d.edge == Edge::Panel);
        gpui_kit::base::spring("panel-width", target, gpui_kit::base::Spring::new(ui::DUR_PANEL).with_travel(!dragging), window, cx)
    }

    // A dragged panel edge: the members stay within their range; the pins and threads grow as far as the chat
    // beside them keeps its room.
    pub(crate) fn resize_panel(&mut self, wanted: f32, window: &Window) {
        let (min, max) = crate::layout::PANEL_RANGE;
        let room = f32::from(window.viewport_size().width) - crate::layout::RAIL_WIDTH - self.channels_width - CHAT_ROOM;
        match self.right_panel {
            RightPanel::Pins => self.side_widths.pins = wanted.min(room).max(min),
            RightPanel::Threads(_) => self.side_widths.threads = wanted.min(room).max(min),
            RightPanel::Thread(_) => self.side_widths.thread = wanted.min(room).max(min),
            _ => self.panel_width = wanted.clamp(min, max),
        }
    }

    // 0 hidden to 1 shown: the panel's width rides one critically damped spring, the call chat's, so a toggle
    // mid-slide reverses from where it is and reduced motion lands at once.
    pub(crate) fn panel_reveal(&self, window: &mut Window, cx: &mut App) -> f32 {
        let target = if self.panel_shown() { 1. } else { 0. };
        gpui_kit::base::spring("panel-reveal", target, gpui_kit::base::Spring::new(ui::DUR_PANEL), window, cx)
    }

    // Whether the panel floats over the chat's right edge rather than taking its width: beside it, the chat would
    // drop below CHAT_DOCKS_FROM.
    fn panel_floats(&self, width: f32, window: &Window) -> bool {
        let room = f32::from(window.viewport_size().width) - crate::layout::RAIL_WIDTH - self.channels_width;
        room - width < CHAT_DOCKS_FROM
    }

    // How far the panel stands beside the chat, for its edge margin (`ui::SidebarInset::beside_sliding`): none while it floats.
    pub(crate) fn panel_beside(&self, window: &mut Window, cx: &mut App) -> f32 {
        let width = self.panel_content_width();
        if self.panel_floats(width, window) { 0. } else { self.panel_reveal(window, cx) }
    }

    // The panel column inside a clip at the window's right edge: it sits against the clip's right side, so it slides
    // in with the edge, and keeps its full width while the clip grows, so its rows never reflow. Closing keeps drawing
    // the members it was showing until it's gone. With too little room it floats as a card over the chat instead.
    pub(crate) fn slid_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let reveal = self.panel_reveal(window, cx);
        if reveal <= 0.001 {
            return None;
        }
        let width = self.panel_width_now(window, cx);
        let part = self.part(crate::part::Column::Panel, gpui_kit::StyleRefinement::default().w(px(width)).h_full().flex_none(), cx);
        if self.panel_floats(width, window) {
            return Some(floating_panel(part, width, reveal, cx));
        }
        // The slot widens as the chat gives way; the whole card rides its left edge in from the window's edge,
        // fading and growing from 96%, rather than being uncovered from under the chat.
        let card = div().absolute().top_0().left_0().h_full().w(px(width)).opacity(reveal).child(part);
        // Untransformed once settled, so the resting list stays pixel-snapped and crisp.
        let card = card.when(reveal < 1., |c| c.transform_origin(gpui_kit::point(gpui_kit::relative(1.), gpui_kit::relative(0.5))).scale(0.96 + 0.04 * reveal));
        Some(ui::row().relative().w(px(width * reveal)).h_full().flex_none().child(card).into_any_element())
    }

    pub fn render_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.close_mod_view_if_barred();
        self.ensure_threads_search(window, cx);
        // A closing panel keeps drawing what it showed while it slides out.
        if matches!(self.right_panel, RightPanel::Members) && self.dm_recipient().is_some() {
            return self.dm_profile(window, cx);
        }
        // The members need no header: the channel header spans the panel. The search keeps its query with a way
        // back to the members, and Mod View its own head.
        let thread_composer = matches!(self.right_panel, RightPanel::Thread(_)).then(|| self.draw_composer(true, window, cx));
        let (head, body, foot): (Option<Div>, AnyElement, Option<AnyElement>) = match &self.right_panel {
            RightPanel::Members if self.guild_id.is_none() => (None, self.group_member_list(cx), self.group_invite_foot(cx)),
            RightPanel::Members => (None, self.member_list(window, cx), self.private_thread_foot(cx)),
            RightPanel::Search(results) => {
                let head = self.panel_frame(cx).child(self.search_head(results, self.back_button(cx), cx));
                (Some(head), self.search_body(results, cx), self.search_pager(results, cx))
            }
            RightPanel::ModView(view) => (Some(self.mod_view_head(view, cx)), self.mod_view_body(view, cx), None),
            RightPanel::Pins => (self.side_list_head(cx), self.pins_body(cx), None),
            RightPanel::Threads(browser) => (self.threads_head(cx), self.threads_body(browser, cx), None),
            RightPanel::Thread(pane) => (Some(self.thread_pane_head(pane, cx)), self.thread_pane_body(pane, window, cx), thread_composer),
        };
        // The pins are a list that scrolls itself, laying out only the cards in view.
        let thread_open = matches!(self.right_panel, RightPanel::Thread(_));
        let own_scroll = thread_open || matches!(&self.right_panel, RightPanel::Threads(browser) if browser.server().is_some()) || (matches!(self.right_panel, RightPanel::Pins) && matches!(self.pins, Some(Some(Ok(ref list))) if !list.is_empty()));
        let line = palette::line(cx);
        // Lists (members, pins, search) sit on the chrome under the conversation's header. A thread is a
        // conversation of its own, so it's a frame like the chat's, with the chrome showing around it.
        let column = match thread_open {
            true => ui::SidebarInset::new(cx).overflow_hidden(),
            false => ui::col().relative().w_full().h_full().flex_none().bg(crate::material::sidebar_fill(cx)).overflow_hidden(),
        };
        let column = column
                .text_color(palette::text(cx))
                .text_size(ui::TEXT_SM)
                // The list fades out under the head.
                .children(head.map(|head| ui::list_header().child(head)))
                .child(match own_scroll {
                    true => div().flex_1().min_h_0().px_2().child(body).into_any_element(),
                    false => ui::ScrollArea::new(ui::col().id("right-panel").size_full().pt_2().px_2().pb_2().gap_0p5().child(body), &self.panel_scroll).flex_1().min_h_0().into_any_element(),
                })
                .children(foot.map(|foot| match thread_open {
                    // The reply box sits on the column like the channel's composer, with no rule above it.
                    true => div().flex_none().relative().child(foot),
                    false => div().flex_none().py_2().border_t_1().border_color(line).child(foot),
                }));
        // Fills the slot `slid_panel` sizes, whose width glides as the panel switches.
        let slot = match thread_open {
            true => ui::row().relative().size_full().items_stretch().pl_2().pr_2().child(column),
            false => column,
        };
        Some(slot.child(self.resize_handle(Edge::Panel, cx)).into_any_element())
    }

    // The column's header row, under the channel header (which drags the window and clears its caption
    // buttons): an optional leading control, the title, the panel's own tools, and with `close` the way back
    // to the members.
    pub(crate) fn panel_head(&self, title: SharedString, lead: Option<ui::Button>, tools: Vec<ui::Button>, close: bool, cx: &mut Context<Self>) -> Div {
        let close = close.then(|| self.back_button(cx));
        self.panel_frame(cx)
            .children(lead)
            .child(ui::line(title).flex_1().text_size(ui::TEXT_MD).font_weight(FontWeight::SEMIBOLD))
            .children(tools)
            .children(close)
    }

    pub(crate) fn panel_frame(&self, cx: &App) -> Div {
        ui::row()
            .h(px(crate::layout::HEADER_HEIGHT))
            .pl_4()
            .pr(px(PANEL_END_INSET))
            .gap_2()
            .text_color(palette::strong(cx))
    }

    fn back_button(&self, cx: &mut Context<Self>) -> ui::Button {
        ui::Button::new("close-panel").variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::IconSm).icon(Glyph::X).tooltip_text("Back to members").occlude().on_click(cx.listener(|this, _, _, cx| {
            this.right_panel = RightPanel::Members;
            cx.notify(); // lint-allow(global-notify): the panel's width and header follow which panel is open
        }))
    }

    // Where the side panel's member rows sit: its width less the list's inset, on the sidebar tone.
    fn side_spot(&self, cx: &App) -> RowSpot {
        RowSpot { width: self.panel_width - MEMBER_LIST_INSET, surface: palette::surface(palette::Level::Sidebar, cx), profile_x: None }
    }

    // Who is here, grouped by top role, then online and offline (navigation.css .members).
    fn member_list(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let activity = self.activity_section(window, cx);
        let Some(guild) = self.guild() else { return div().into_any_element() };
        let spot = self.side_spot(cx);
        let store = self.members.read(cx);
        let thread = self.thread_listing_members();
        let of = thread.map_or_else(|| guild.id.clone(), |t| t.id.clone());
        if let Some(thread) = thread.filter(|_| store.lists.get(&of).is_some_and(|l| l.is_empty())) {
            return self.no_thread_members(thread, cx);
        }
        let Some(list) = store.lists.get(&of).filter(|l| !l.is_empty()) else { return members_loading(cx).into_any_element() };
        let shut_out = self.shut_out(list);
        let mut first = activity.is_none();
        // Each entry with its height: a group's label (12px more after the first), or a member's row, by its
        // index in the list (the list lives in the members store, which the rows below can't hold a borrow of).
        let entries: Vec<(f32, Entry)> = list
            .iter()
            .enumerate()
            .filter_map(|(i, item)| match item {
                ListItem::Group { id, count } => {
                    let count = store.groups.get(&of).and_then(|g| g.get(id)).copied().unwrap_or(*count);
                    let name = match id.as_str() {
                        "online" => "Online".to_string(),
                        "offline" => "Offline".to_string(),
                        "" => return None,
                        role => guild.roles.iter().find(|r| r.id == role).map(|r| r.name.clone()).unwrap_or_else(|| "Members".into()),
                    };
                    let spaced = !std::mem::take(&mut first);
                    Some((GROUP_LABEL + if spaced { GROUP_SPACE } else { 0. }, Entry::Group { label: format!("{name} · {count}"), icon: guild.roles.iter().find(|r| r.id == *id).and_then(|r| r.icon.clone()), spaced }))
                }
                ListItem::Member(_) => Some((member_row_height(), Entry::Member(i))),
            })
            .collect();
        // A server's list runs to thousands: only the entries in view are built (see `ui::visible_rows`). Where
        // the block starts under the activity cards is read as it paints, so the next frame knows.
        let gap = ui::density_pad(2.);
        let top = window.use_keyed_state("member-rows-top", cx, |_, _| None::<f32>);
        let scroll = self.panel_scroll.clone();
        let heights: Vec<f32> = entries.iter().map(|(height, _)| *height).collect();
        let (range, before, after) = match *top.read(cx) {
            Some(at) => ui::visible_rows(&heights, gap, at, -f32::from(scroll.offset().y), f32::from(scroll.bounds().size.height), ROWS_OVERSCAN),
            None => ui::visible_rows(&heights, gap, 0., 0., ROWS_FIRST_PAINT, 0.),
        };
        let start = top.clone();
        let measure = gpui_kit::canvas(|_, _, _| {}, move |bounds, _, _, cx| {
            // Painted where it scrolled to; the content's own position takes the offset back out.
            let at = f32::from(bounds.top() - scroll.bounds().top() - scroll.offset().y);
            top.update(cx, |top, _| *top = Some(at));
        });
        let spacer = |height: f32| (height > 0.).then(|| div().flex_none().h(px(height)));
        let typing = self.typing_ids();
        let keys = self.member_keys(&entries, &of, gap, start, window, cx);
        let rows = entries[range].iter().map(|(_, entry)| match entry {
            Entry::Group { label, icon, spaced } => div().when(*spaced, |d| d.pt_3()).child(group_heading(label.clone(), icon.clone(), cx)).into_any_element(),
            Entry::Member(i) => match self.members.read(cx).lists.get(&of).and_then(|l| l.get(*i)).cloned() {
                Some(ListItem::Member(member)) => {
                    let row = crate::sidebar::keyed(&keys, &member.user.id, self.member_row(&member, spot, &typing, cx)).into_any_element();
                    if shut_out.contains(&member.user.id) { thread_people::faded(&member.user.id, row) } else { row }
                }
                _ => div().into_any_element(),
            },
        });
        let block = ui::col().id("member-rows").relative().gap(px(gap)).child(measure.absolute().size_0()).children(spacer(before)).children(rows.collect::<Vec<_>>()).children(spacer(after));
        ui::col().gap(px(gap)).children(activity).child(keys.clone().list(block)).into_any_element()
    }

    // A member (.mem): avatar with status, the name in their top role's colour, one line of activity.
    // Offline dims the avatar and drops the name to faint; the open profile's member keeps the fill.
    // `typing`: who is typing in the open channel (`typing_ids`), read once for the whole list.
    pub(crate) fn member_row(&self, member: &Member, spot: RowSpot, typing: &HashSet<String>, cx: &mut Context<Self>) -> AnyElement {
        let dark = cx.theme().is_dark();
        // The live presence, as the DM list reads it: the list's copy lags, since an activity change (a new song,
        // a game started) arrives as PRESENCE_UPDATE and doesn't rewrite the member list.
        let presence = match self.guild_id.is_some() {
            true => self.presences.read(cx).get(&member.user.id).cloned().unwrap_or_else(|| member.presence.clone()),
            false => self.group_presence(&member.user.id, cx),
        };
        let offline = presence.status == Status::Offline;
        let (strong, hover) = (palette::strong(cx), palette::hover(cx));
        let (role_ink, dot) = crate::chat::role_marks(self.prefs.role_style, self.role_color(self.guild_id.as_ref(), &member.user.id, Some(&member.roles), dark, cx));
        let stops = self.role_gradient(self.guild_id.as_ref(), &member.user.id, Some(&member.roles), dark, cx);
        let role_mark = self.guild().and_then(|g| crate::chat::role_mark(g, &member.roles));
        // Offline keeps its role colour; the whole row fades instead, as Discord's does.
        let name_ink = role_ink.unwrap_or(strong);
        let name_style = member.user.name_style.as_ref().filter(|_| self.prefs.display_name_styles);
        let surface = spot.surface;
        let owner = match self.guild() {
            Some(guild) => guild.owner_id.as_ref() == Some(&member.user.id),
            None => self.open_group().is_some_and(|g| g.props.owner_id.as_ref() == Some(&member.user.id)),
        };
        let owner_tip = if self.guild_id.is_some() { "Server Owner" } else { "Group Owner" };
        let selected = self.profile_card.as_ref().is_some_and(|p| !p.panel && p.user.id == member.user.id);
        let crown = palette::warning_ink(cx);
        let boost = palette::boost_ink(cx);
        let boosting = member.boosting_since.as_deref().and_then(boost_date);
        let this = cx.weak_entity();
        // Discord's: the effects show outside servers, and play under the pointer.
        let effects = name_style.filter(|_| self.guild_id.is_none());
        let plays = self.member_hover.as_deref() == Some(member.user.id.as_str()) && crate::presence::may_animate();
        let name_line = |key: String| {
            let (tag, badge_key) = (member.user.tag.as_ref().map(|tag| crate::profile::tag_chip(tag, &key, this.clone())), key.clone());
            // Discord's order and spacing: the name, then its tag, APP, crown and gem 4px apart.
            ui::row()
                .gap_1()
                .child(crate::name_fonts::styled(match effects {
                    Some(style) => {
                        let show = if plays { crate::profile::NameShow::Playing(format!("{key}-effect").into()) } else { crate::profile::NameShow::Still };
                        let shown = crate::streamer_mode::display_name(&member.user.name, &member.user.username).into_owned();
                        crate::profile::styled_name_truncating(key, &shown, Some(style), surface, show).text_color(name_ink)
                    }
                    None => self.member_name_text(key, member, &stops, name_ink, cx),
                }.text_size(ui::TEXT_MD).line_height(ui::LINE_SM).font_weight(FontWeight::MEDIUM), name_style))
                .children(dot.map(|dot| crate::chat::role_dot(if stops.is_empty() { std::slice::from_ref(&dot) } else { &stops })))
                .children(role_mark.as_ref().map(|role| crate::chat::role_badge(&badge_key, role, this.clone())))
                .children(tag)
                .children(crate::chat::account_tag(&member.user, &format!("member-{}", member.user.id)))
                .when(owner, |r| {
                    let id = SharedString::from(format!("member-owner-{}", member.user.id));
                    r.child(div().id(id).flex_none().child(Icon::new(Glyph::Crown).size(ui::ICON_SM).text_color(crown)).tooltip(ui::Tooltip::text(owner_tip)))
                })
                .children(boosting.clone().map(|since| {
                    div()
                        .id(SharedString::from(format!("member-boost-{}", member.user.id)))
                        .flex_none()
                        .child(Icon::new(Glyph::Gem).size(ui::ICON_SM).text_color(boost))
                        .tooltip(move |window, cx| ui::Tooltip::new(format!("Server boosting since {since}")).build(window, cx))
                }))
        };
        let status = self.member_status(member, &presence);
        let names = |key: String| ui::col().child(name_line(key)).children(status.clone().map(|s| s.line(cx)));
        // The row's fill in each state, laid solid over the panel, for the nameplate's mask to wash in.
        let fill = |wash: gpui_kit::Hsla| ui::over(surface, wash);
        let fills = match selected {
            true => (fill(palette::selected(cx)), None),
            false => (surface, Some(fill(hover))),
        };
        // Discord animates the avatar, decoration and nameplate while the row is hovered or its profile is open.
        let hovered = self.member_hover.as_deref() == Some(member.user.id.as_str());
        let animate = (selected || hovered) && crate::presence::may_animate();
        let face_surface = match (selected, hovered) {
            (true, _) => fills.0,
            (false, true) => fills.1.unwrap_or(surface),
            (false, false) => surface,
        };
        let row = PlateRow { group: MEMBER_ROW_GROUP.into(), height: member_row_height(), width: spot.width, fills, selected, animate, dark };
        let plate = member.user.nameplate.as_ref().map(|plate| row_nameplate(plate, names(format!("member-name-mask-{}", member.user.id)), row));
        let plated = plate.is_some();
        let hover_id = member.user.id.clone();
        // lint-allow(custom-button): ui::Item::new is a flat 48px row; a member row also carries a nameplate, its fade and a per-row hover plate.
        ui::row()
            .id(SharedString::from(format!("member-{}", member.user.id)))
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                let next = hovered.then(|| hover_id.clone());
                if this.member_hover != next && (*hovered || this.member_hover.as_deref() == Some(hover_id.as_str())) {
                    this.member_hover = next;
                    this.redraw(crate::part::Column::Panel, cx);
                }
            }))
            .relative()
            .h(px(member_row_height()))
            .flex_none()
            .px_2()
            // Discord's room for the art: names stop 32px short of a nameplated row's end.
            .when(plated, |r| r.pr(px(NAMEPLATE_END)))
            .gap_3()
            .squircle(ui::RADIUS_SM)
            // Offline members fade to 30% until hovered (in the hover style below), as Discord's do.
            .when(offline && !selected, |r| r.opacity(0.3))
            .group(MEMBER_ROW_GROUP)
            .cursor_pointer()
            .when(selected, |r| r.bg(palette::selected(cx)))
            .when(!selected, |r| r.hover(move |s| if offline { s.bg(hover).opacity(1.) } else { s.bg(hover) }))
            .children(plate)
            .child(member_face(member, avatar_mark(Some(&presence), typing.contains(&member.user.id)), animate, face_surface))
            .child(names(format!("member-name-{}", member.user.id)).relative().flex_1())
            .on_click({
                let user = member.user.clone();
                cx.listener(move |this, event: &gpui_kit::ClickEvent, window, cx| {
                    if event.modifiers().shift {
                        return this.mention_user(&user, window, cx);
                    }
                    let at = event.position();
                    let at = spot.profile_x.map_or_else(|| beside_panel(at), |x| gpui_kit::point(x, at.y));
                    this.open_profile(user.clone(), at, cx)
                })
            })
            .on_mouse_down(gpui_kit::MouseButton::Right, {
                let (user, guild_id) = (member.user.clone(), self.guild_id.clone());
                let surface = if guild_id.is_some() { crate::user_menu::Surface::ServerChat } else { crate::user_menu::Surface::Group };
                cx.listener(move |this, e: &gpui_kit::MouseDownEvent, _, cx| this.open_user_menu(user.clone(), guild_id.clone(), surface, e.position, cx))
            })
            .into_any_element()
    }
}

impl Waffle {
    // A member's name; a gradient role's colours run over it, moving while the row is hovered.
    fn member_name_text(&self, key: String, member: &Member, stops: &[gpui_kit::Hsla], ink: gpui_kit::Hsla, cx: &App) -> gpui_kit::Stateful<Div> {
        let shown = crate::streamer_mode::display_name(&member.user.name, &member.user.username).into_owned();
        let name = ui::truncating(key.clone(), shown.clone());
        if stops.is_empty() || self.prefs.role_style != crate::settings::RoleStyle::InNames {
            return name.text_color(ink);
        }
        let moving = self.member_hover.as_deref() == Some(member.user.id.as_str());
        let colours = crate::chat::gradient_name(format!("{key}-sheen").into(), shown.into(), stops.into(), moving, cx);
        // lint-allow(raw-truncate): ui::line takes plain text; this is the same name drawn in its gradient over it
        name.text_color(gpui_kit::transparent_black()).child(div().absolute().inset_0().truncate().child(colours))
    }

    // Who is typing in the open channel, for the typing mark on its member rows.
    pub(crate) fn typing_ids(&self) -> HashSet<String> {
        // The open channel's, never a thread's whose composer happens to be in use.
        self.channel.as_ref().map(|c| self.typers_in(&c.id)).unwrap_or_default().into_iter().map(|t| t.user_id).collect()
    }

    // Discord's line under a member (its ActivityStatus): one primary item, a Go Live first, then the first
    // activity, then being in voice in this server; "+N" when more than one applies; the custom status after
    // it. Hovering it lists every item. Nothing while offline.
    fn member_status(&self, member: &Member, presence: &Presence) -> Option<MemberStatus> {
        let voice = self.guild().and_then(|g| {
            let state = g.voice_states.iter().find(|v| v.user_id == member.user.id)?;
            let channel = g.channels.iter().find(|c| Some(&c.id) == state.channel_id.as_ref())?;
            Some((state.streaming, channel.clone()))
        });
        activity_status(&member.user, presence, voice)
    }
}

// The same line for anyone: `voice` is the channel they're in and whether they're live in it. The user
// panel draws yours with it.
pub(crate) fn activity_status(user: &crate::discord::User, presence: &Presence, voice: Option<(bool, crate::discord::Channel)>) -> Option<MemberStatus> {
    if presence.status == Status::Offline {
        return None;
    }
    // A server's emoji stands before the words, or alone.
    let emoji = presence.custom_emoji.clone();
    let custom = presence.custom.clone().or_else(|| emoji.as_ref().map(|_| String::new()));
    let activities: Vec<(ActivityKind, String)> = presence.activity.iter().flat_map(|a| std::iter::once((a.kind, a.text.clone())).chain(a.rest.iter().cloned())).collect();
    // The hover list, in Discord's order: the stream, each activity, then voice (when not streaming).
    let stream = voice.as_ref().filter(|(streaming, _)| *streaming).map(|(_, channel)| StatusItem { icon: StatusIcon::Screen, text: "Sharing their screen".into(), channel: Some(channel.clone()) });
    let in_voice = voice.as_ref().filter(|(streaming, _)| !*streaming).map(|(_, channel)| StatusItem { icon: StatusIcon::Channel(Box::new(channel.clone())), text: voice_word(channel).into(), channel: Some(channel.clone()) });
    let items: Vec<StatusItem> = stream
        .into_iter()
        .chain(activities.iter().map(|(kind, text)| StatusItem { icon: StatusIcon::Activity(*kind), text: text.clone(), channel: None }))
        .chain(in_voice)
        .filter(|_| !user.bot)
        .collect();
    let (icon, text, sources) = match (&voice, activities.first()) {
        // Live: what they're playing names the stream, and isn't counted again.
        (Some((true, _)), first) => {
            let game = first.filter(|(kind, _)| *kind == ActivityKind::Playing).map(|(_, text)| text.clone());
            let sources = 1 + activities.len() - usize::from(game.is_some());
            (StatusIcon::Screen, game.unwrap_or_else(|| "Sharing their screen".into()), sources)
        }
        (_, Some((kind, text))) => (StatusIcon::Activity(*kind), text.clone(), items.len()),
        (Some((false, channel)), None) => (StatusIcon::Channel(Box::new(channel.clone())), voice_word(channel).to_owned(), 1),
        (None, None) => return custom.map(|custom| MemberStatus { id: user.id.clone(), icon: None, text: None, more: 0, custom: Some(custom), emoji, items: Vec::new() }),
    };
    // Bots show no activity icon.
    let icon = (!user.bot).then_some(icon);
    Some(MemberStatus { id: user.id.clone(), icon, text: Some(text), more: sources.saturating_sub(1), custom, emoji, items })
}

// Discord's words for being in voice: a DM's is a call, a stage channel's a stage.
fn voice_word(channel: &crate::discord::Channel) -> &'static str {
    voice_word_for(channel.kind, channel.raw_type)
}

fn voice_word_for(kind: crate::discord::ChannelKind, raw_type: u8) -> &'static str {
    match kind {
        crate::discord::ChannelKind::Dm => "In a call",
        _ if raw_type == crate::discord::STAGE_TYPE => "In a stage",
        _ => "In voice",
    }
}

#[derive(Clone)]
pub(crate) struct MemberStatus {
    id: String,
    icon: Option<StatusIcon>,
    text: Option<String>,
    more: usize,
    custom: Option<String>,
    emoji: Option<crate::discord::Emoji>,
    // Everything they're doing, for the hover list.
    items: Vec<StatusItem>,
}

#[derive(Clone)]
struct StatusItem {
    icon: StatusIcon,
    text: String,
    // Being in voice names the channel after the text: "In voice (🔊 lounge)".
    channel: Option<crate::discord::Channel>,
}

#[derive(Clone)]
enum StatusIcon {
    Activity(ActivityKind),
    Screen,
    Channel(Box<crate::discord::Channel>),
}

impl StatusIcon {
    // As Discord's: every item's icon is 12px in the online green. A stream is our share glyph rather than
    // Discord's TV.
    fn icon(&self, green: gpui_kit::Hsla) -> Option<Icon> {
        let icon = match self {
            StatusIcon::Activity(kind) => activity_glyph(*kind)?,
            StatusIcon::Screen => Icon::new(Glyph::ShareScreen),
            // A DM's call: the phone the DM list's call line uses.
            StatusIcon::Channel(channel) if channel.kind == crate::discord::ChannelKind::Dm => Icon::new(Glyph::Phone),
            StatusIcon::Channel(channel) => channel_glyph(channel),
        };
        Some(icon.size(ui::ICON_XS).flex_none().text_color(green))
    }
}

impl MemberStatus {
    // Beside a custom status the primary item is its icon alone, as Discord's member list draws it.
    pub(crate) fn line(self, cx: &App) -> gpui_kit::Stateful<Div> {
        let beside_custom = self.custom.is_some();
        let primary = self.icon.is_some() || (self.text.is_some() && !beside_custom);
        let green = palette::positive_ink(cx);
        let items = self.items.clone();
        ui::row()
            .id(SharedString::from(format!("member-status-{}", self.id)))
            .gap_1()
            .text_size(ui::TEXT_XS)
            .text_color(palette::faint(cx))
            .children(self.icon.and_then(|icon| icon.icon(green)).map(|icon| {
                let tip = div().id(SharedString::from(format!("member-status-icon-{}", self.id))).flex_none().child(icon);
                tip.when(!items.is_empty(), |d| d.tooltip(move |_, cx| cx.new(|_| ActivityTip(items.clone())).into()))
            }))
            .children(self.text.filter(|_| !beside_custom).map(ui::line))
            // Beside a custom status the count takes the green, as Discord's does.
            .when(self.more > 0, |d| d.child(div().flex_none().when(beside_custom, |c| c.text_color(green)).child(format!("+{}", self.more))))
            .when(primary && beside_custom, |d| d.child(div().flex_none().child("•")))
            .children(self.emoji.map(|emoji| div().flex_none().child(crate::menu::emoji_face(&emoji, f32::from(ui::ICON_XS)))))
            .children(self.custom.filter(|text| !text.is_empty()).map(ui::line))
    }
}

// Where a member row is drawn: its width and the surface under it, which a nameplate's mask paints, and
// the x its profile opens at (None: left of the click, clear of the side panel).
#[derive(Clone, Copy)]
pub(crate) struct RowSpot {
    pub width: f32,
    pub surface: gpui_kit::Hsla,
    pub profile_x: Option<gpui_kit::Pixels>,
}

// The hover list over a member's activity line, as Discord's: each thing they're doing on its own line.
struct ActivityTip(Vec<StatusItem>);

impl Render for ActivityTip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("ActivityTip");
        let green = palette::positive_ink_inverted(cx);
        let rows = self.0.iter().map(|item| {
            let channel = item.channel.as_ref().map(|channel| {
                ui::row().gap_0p5().child("(").child(channel_glyph(channel).size_3p5().flex_none()).child(ui::line(channel.name.clone())).child(")")
            });
            ui::row().gap_1p5().children(item.icon.icon(green)).child(div().flex_none().child(item.text.clone())).children(channel)
        });
        // lint-allow(custom-badge): ui::Tooltip is one line of text; this tip lists each thing someone is doing, with its icon.
        ui::col()
            .max_w(px(ACTIVITY_TIP_WIDTH))
            .px_2p5()
            .py_2()
            .gap_1p5()
            .squircle(ui::RADIUS_SM)
            .bg(palette::strong(cx))
            .text_color(palette::surface(palette::Level::Page, cx))
            .text_size(ui::TEXT_XS)
            .font_weight(FontWeight::MEDIUM)
            .children(rows)
    }
}

// A 32px avatar plus padding that follows UI density: 44px at Default.
// A group's label, and the space above every label after the first (`mt_3`).
const GROUP_LABEL: f32 = 28.;
// The side panel's gap past its header controls, and how far its profile card opens beside it.
const PANEL_END_INSET: f32 = 8.;
// The hover list over a member's activity, a nameplate's fade at its end, and the avatar's slot before the names.
const ACTIVITY_TIP_WIDTH: f32 = 280.;
const NAMEPLATE_FADE: f32 = 50.;
const NAMEPLATE_LEAD: f32 = 42.;
const GROUP_SPACE: f32 = 12.;
// How far past the view's edges member rows are built, and how much is built before the list's place is known.
const ROWS_OVERSCAN: f32 = 400.;
const ROWS_FIRST_PAINT: f32 = 1200.;

// An entry of the member list, built only while near the view.
enum Entry {
    Group { label: String, icon: Option<String>, spaced: bool },
    Member(usize),
}

pub(crate) fn member_row_height() -> f32 {
    32. + ui::density_pad(12.)
}

const MEMBER_ROW_GROUP: &str = "member-row";
const NAMEPLATE_END: f32 = 32.;
// The member list's padding on both sides: a row is the panel's width less this.
const MEMBER_LIST_INSET: f32 = 16.;

// The row a nameplate is drawn behind: its hover group, size, fills at rest and hovered (laid solid, for
// the mask to wash in), and whether it's selected and playing.
pub(crate) struct PlateRow {
    pub group: SharedString,
    pub height: f32,
    pub width: f32,
    pub fills: (gpui_kit::Hsla, Option<gpui_kit::Hsla>),
    pub selected: bool,
    pub animate: bool,
    pub dark: bool,
}

// A nameplate behind a member or DM row, as Discord draws it there: the palette colour fading in from nothing
// (8% from a fifth of the way to halfway, 20% at the end), and over it the art pinned right at 60% (90%
// while selected), masked to 30% up to 2px past the names (name line and activity, whichever is wider)
// and rising to full over the next 50px. gpui has no masks, so the mask is laid over the art instead: the
// row as it looks without art (its fill, `fills`: at rest and on hover, under the tint) at 70% to the
// names' end, fading out over 50px.
pub(crate) fn row_nameplate(plate: &crate::discord::Nameplate, names: Div, row: PlateRow) -> AnyElement {
    let PlateRow { group, height, width: row_width, fills, selected, animate, dark } = row;
    let tint = nameplate_tint(plate, dark);
    // gpui gradients take two stops, so the four-stop tint is three pieces side by side.
    let piece = |width: f32, from: f32, to: f32| div().h_full().w(relative(width)).bg(linear_gradient(90., linear_color_stop(tint.opacity(from), 0.), linear_color_stop(tint.opacity(to), 1.)));
    let tint_layer = || {
        ui::row().items_stretch()
            .absolute()
            .top_0()
            .bottom_0()
            .left_0()
            .child(piece(0.2, 0., 0.08))
            .child(piece(0.3, 0.08, 0.08))
            .child(piece(0.5, 0.08, 0.2))
    };
    let (rest, hovered) = fills;
    // Past the names the tint sits near its flat 8%, so the fade's colour is the fill under that.
    let under = |fill: gpui_kit::Hsla| ui::mix(fill, tint, 0.08);
    let fade = move |fill: gpui_kit::Hsla| linear_gradient(90., linear_color_stop(under(fill).opacity(0.7), 0.), linear_color_stop(under(fill).opacity(0.), 1.));
    let ramp = div()
        .absolute()
        .top_0()
        .bottom_0()
        .left(relative(1.))
        .w(px(NAMEPLATE_FADE))
        .bg(fade(rest))
        .when_some(hovered, |d, h| d.group_hover(group.clone(), move |s| s.bg(fade(h))));
    // The mask ends where the names do: an invisible copy of them, laid out as the row lays out the real
    // ones (and stopping as short of the end), sizes the held part, which shows the row's own fill and
    // tint at the row's width, clipped to that part.
    let backdrop = tint_layer().w(px(row_width)).bg(rest).when_some(hovered, |d, h| d.group_hover(group, move |s| s.bg(h)));
    let held = ui::row()
        .relative()
        .overflow_hidden()
        .opacity(0.7)
        .pl_2()
        .child(backdrop)
        // The avatar and the gap after it.
        .child(div().w(px(NAMEPLATE_LEAD)).flex_none())
        .child(names.opacity(0.))
        .child(div().w_0p5().flex_none());
    // lint-allow(custom-mark): ui::badged marks a face's corner; this is the whole row's backdrop, clipped to the row's shape
    div()
        .absolute()
        .inset_0()
        .squircle(ui::RADIUS_SM)
        .overflow_hidden()
        .child(tint_layer().right_0())
        .child(nameplate_art(plate, height, animate).opacity(if selected { 0.9 } else { 0.6 }))
        // Clipped to the row: on a long name the fade runs past its end.
        .child(ui::row().items_stretch().absolute().inset_0().overflow_hidden().pr(px(NAMEPLATE_END - 2.)).child(ui::row().items_stretch().relative().child(held).child(ramp)))
        .into_any_element()
}

// A group heading (.cat): "Online · 4".
pub(crate) fn group_label(text: impl Into<SharedString>, cx: &App) -> Div {
    ui::row().h_7().flex_none().px_1p5().whitespace_nowrap().text_size(ui::TEXT_XS).font_weight(FontWeight::MEDIUM).text_color(palette::faint(cx)).child(text.into())
}

// A role's heading in the member list, its own icon first.
fn group_heading(text: String, icon: Option<String>, cx: &App) -> Div {
    let Some(icon) = icon else { return group_label(text, cx) };
    ui::row().h_7().flex_none().px_1p5().gap_1().text_size(ui::TEXT_XS).font_weight(FontWeight::MEDIUM).text_color(palette::faint(cx)).child(gpui_kit::img(icon).size(ui::ICON_MD).flex_none()).child(ui::line(text))
}

// The list before Discord sends it: the static label, no false count, rows shaped like the real ones.
fn members_loading(cx: &App) -> Div {
    let fill = palette::selected(cx);
    let bar = move |w: f32, h: f32| div().w(gpui_kit::relative(w)).h(px(h)).squircle(ui::RADIUS_XS).bg(fill);
    // GAP: the design sweeps one shimmer band across all skeletons; these hold still.
    let row = move |name: f32, line: Option<f32>| {
        ui::row().h_11().px_2().gap_2p5().child(div().size_8().flex_none().rounded_full().bg(fill)).child(ui::col().min_h_0().flex_1().gap_1p5().child(bar(name, 12.)).children(line.map(|w| bar(w, 8.))))
    };
    ui::col()
        .gap_0p5()
        .child(group_label("Online", cx))
        .child(row(0.7, Some(0.45)))
        .child(row(0.52, None))
        .child(row(0.8, Some(0.6)))
        .child(row(0.4, None))
}

// Discord's gem tooltip date, from `premium_since`.
// Where a profile opens for a click in the panel: its card's width to the left, so it sits beside the panel.
pub(crate) fn beside_panel(click: gpui_kit::Point<gpui_kit::Pixels>) -> gpui_kit::Point<gpui_kit::Pixels> {
    gpui_kit::point(click.x - px(crate::profile::WIDTH), click.y)
}

fn boost_date(iso: &str) -> Option<String> {
    let day = chrono::NaiveDate::parse_from_str(iso.get(..10)?, "%Y-%m-%d").ok()?;
    Some(crate::search::day_label(day))
}

// The mark on a person's avatar in a DM or member row: the typing pill while they type, else their status,
// offline's grey included.
pub(crate) fn avatar_mark(presence: Option<&Presence>, typing: bool) -> Option<Mark> {
    typing.then_some(Mark::Typing).or_else(|| presence.map(Presence::mark))
}

fn member_face(member: &Member, mark: Option<Mark>, animate: bool, surface: gpui_kit::Hsla) -> AnyElement {
    let (avatar, decoration) = (&member.user.avatar, member.user.decoration.as_deref());
    let face = match animate {
        true => playing_avatar(&format!("member-{}", member.user.id), avatar, decoration, 32., mark, surface),
        false => decorated_avatar(avatar, decoration, 32., mark, surface),
    };
    face.morph(format!("member-presence-{}", member.user.id)).into_any_element()
}

// The panel as a sheet over the chat's right edge, in a slot of no width at the chat's right so the chat keeps its own.
fn floating_panel(part: AnyElement, width: f32, reveal: f32, cx: &App) -> AnyElement {
    div().relative().w_0().h_full().flex_none().child(ui::Sheet::new("panel-float", part, width, reveal, cx).child(crate::winter::cover())).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::voice_word_for;
    use crate::discord::{ChannelKind, STAGE_TYPE};

    #[test]
    fn voice_word_names_calls_and_stages() {
        assert_eq!(voice_word_for(ChannelKind::Dm, 1), "In a call");
        assert_eq!(voice_word_for(ChannelKind::Voice, STAGE_TYPE), "In a stage");
        assert_eq!(voice_word_for(ChannelKind::Voice, 2), "In voice");
    }
}
