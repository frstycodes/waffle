// The channel list: categories, channel rows, threads and the drag between them.
use std::collections::HashMap;

use crate::ui::Icon;
use super::*;
use super::windowed::keyed;
use super::list_nav::{CATEGORY_LIST, DmSpots, FRIENDS, REQUESTS, category_key};
use super::unread_bars::Mark;
use crate::discord::{VIEW_CHANNEL, perm};

// CHANNEL LIST

pub(super) const THREAD_HEIGHT: f32 = 28.;
// A category's label.
pub(super) const HEAD_HEIGHT: f32 = 28.;

// A muted category's label.
const MUTED_HEAD: f32 = 0.5;

// How a category stands in the list: the gap over it when it isn't first, and faint when muted.
struct SectionLook<'a> {
    keys: &'a ui::Roving,
    spaced: bool,
    muted: bool,
}

// A row and whether it stays in view while its category is folded.
pub(super) struct ChannelRow {
    pub(super) keep: bool,
    pub(super) element: AnyElement,
}

// A category's fold as it moves: how opaque its rows are, and its chevron's angle in degrees.
pub(super) struct Fold {
    folded: bool,
    alpha: f32,
    chevron: f32,
}

impl Fold {
    // Folded all the way: only the rows that stay in view are left.
    pub(super) fn gone(&self) -> bool {
        self.folded && self.alpha <= 0.05
    }
}

#[derive(Clone, Copy)]
pub(crate) struct RowState {
    pub selected: bool,
    pub unread: bool,
    pub muted: bool,
    // Full ink without the unread pill (the voice channel you're in).
    pub strong: bool,
}

// A sidebar row (.ch): muted ink at rest; selected takes the coat's tint, unread is bold with the pill on the
// list's edge, muted is faint. `group` names the row for its hover-revealed actions.
pub(crate) fn channel_row(id: SharedString, group: SharedString, state: RowState, cx: &App) -> Stateful<Div> {
    let RowState { selected, unread, muted, strong } = state;
    let (hover, text) = (palette::hover(cx), palette::text(cx));
    let ink = match (unread || strong, muted) {
        _ if selected => palette::accent_ink(cx),
        (true, _) => palette::strong(cx),
        (false, true) => palette::faint(cx),
        (false, false) => palette::muted(cx),
    };
    // lint-allow(custom-button): ui::Item::new has fixed heights (36/48/60) and no unread pill; a channel row follows UI density.
    ui::row()
        .id(id)
        .group(group)
        .relative()
        .h(px(row_height()))
        .w_full()
        .flex_none()
        .px_2()
        .gap_2()
        .squircle(ui::RADIUS_SM)
        .cursor_pointer()
        .font_weight(match (selected, unread) {
            (true, _) => FontWeight::SEMIBOLD,
            (false, true) => FontWeight::MEDIUM,
            (false, false) => FontWeight::NORMAL,
        })
        .text_color(ink)
        .when(selected, |r| r.bg(palette::accent_soft(cx)))
        .when(!selected, |r| r.hover(move |s| s.bg(hover).text_color(text)))
        // Pinned to the name line's centre: a two-line row (a voice status under the name) would drop it to the top.
        .when(unread && !selected, |r| r.child(div().absolute().left_neg_2().top(px((row_height() - 8.) / 2.)).w_1().h_2().rounded_r_sm().bg(palette::strong(cx))))
}

// A category's header row (.cathead): the label, a button that folds the category unless `static_`,
// and room on its right for the add button. `group` names the row so the add can show on hover.
pub(crate) fn category_head(group: SharedString, label: Stateful<Div>, static_: bool, cx: &App) -> Div {
    let (hover, strong) = (palette::hover(cx), palette::strong(cx));
    ui::row().group(group).relative().child(
        label
            .flex_1()
            .min_w_0()
            .h(px(HEAD_HEIGHT))
            .px_1p5()
            .squircle(ui::RADIUS_SM)
            .flex()
            .items_center()
            .gap_1()
            .whitespace_nowrap()
            .text_size(ui::TEXT_XS)
            .font_weight(FontWeight::MEDIUM)
            .text_color(palette::faint(cx))
            .when(!static_, |l| l.cursor_pointer().hover(move |s| s.bg(hover).text_color(strong))),
    )
}

// The + at a category's end: creates a channel there (or, on Direct messages, opens the New Message picker).
// With `reveal_on`, it shows only while that header group is hovered.
pub(super) fn cat_add(id: impl Into<gpui_kit::ElementId>, reveal_on: Option<SharedString>, tooltip: &'static str) -> ui::Button {
    category_action(id, Icon::new(Glyph::Plus), reveal_on, tooltip)
}

// A category head's trailing action: a 24px target with a 14px glyph, so every head's action is one size.
pub(crate) fn category_action(id: impl Into<gpui_kit::ElementId>, icon: Icon, reveal_on: Option<SharedString>, tooltip: &'static str) -> ui::Button {
    // lint-allow(custom-mark): ui::badged marks a face's corner; this action sits at the end of a category head's row
    ui::Button::new(id)
        .variant(ui::ButtonVariant::Plain)
        .size(ui::ButtonSize::IconXs)
        .tooltip_text(tooltip)
        .absolute()
        .right_0p5()
        .when_some(reveal_on, |add, group| add.opacity(0.).group_hover(group, |s| s.opacity(1.)))
        .child(icon.size(ui::ICON_SM))
}

// A 24px action inside a row (.ch .acts button).
pub(super) fn row_action(id: SharedString, icon: Icon, tooltip: &'static str) -> ui::Button {
    ui::Button::new(id).variant(ui::ButtonVariant::Plain).size(ui::ButtonSize::IconXs).tooltip_text(tooltip).child(icon.size(ui::ICON_MD))
}

// The pencil on a row whose channel holds an unsent draft.
pub(super) fn draft_mark() -> Icon {
    Icon::new(Glyph::Pen).size(ui::ICON_SM)
}

// The type glyph a channel leads with (Discord's raw types: 5 announcement, 13 stage, 16 media); an age-restricted
// channel's carries a warning in its corner, a private one's a padlock.
pub(crate) fn channel_glyph(channel: &Channel) -> Icon {
    Icon::new(channel_mark(channel))
}

pub(crate) fn channel_mark(channel: &Channel) -> Glyph {
    if channel.props.nsfw && channel.raw_type != super::STAGE {
        return match (channel.kind, channel.raw_type) {
            (_, 5) => Glyph::AnnouncementAlert,
            (_, 16) => Glyph::MediaAlert,
            (ChannelKind::Voice, _) => Glyph::VoiceAlert,
            (ChannelKind::Forum, _) => Glyph::ForumAlert,
            _ => Glyph::TextAlert,
        };
    }
    if crate::age_gate::is_spoiler(channel) && channel.raw_type != super::STAGE {
        return match (channel.kind, channel.raw_type) {
            (_, 5) => Glyph::AnnouncementSpoiler,
            (_, 16) => Glyph::MediaSpoiler,
            (ChannelKind::Voice, _) => Glyph::VoiceSpoiler,
            (ChannelKind::Forum, _) => Glyph::ForumSpoiler,
            _ => Glyph::TextSpoiler,
        };
    }
    if channel.private {
        return match (channel.kind, channel.raw_type) {
            (_, 5) => Glyph::AnnouncementLocked,
            (_, 13) => Glyph::StageLocked,
            (_, 16) => Glyph::MediaLocked,
            (ChannelKind::Voice, _) => Glyph::VoiceLocked,
            (ChannelKind::Forum, _) => Glyph::ForumLocked,
            _ => Glyph::TextLocked,
        };
    }
    match (channel.kind, channel.raw_type) {
        (_, 5) => Glyph::Megaphone,
        (_, 13) => Glyph::Stage,
        (_, 16) => Glyph::Gallery,
        (ChannelKind::Voice, _) => Glyph::VolumeHigh,
        (ChannelKind::Forum, _) => Glyph::Forum,
        _ => Glyph::Hashtag,
    }
}

// The channel's name; a live stage's topic is its second line, as Discord's.
pub(super) fn channel_label(channel: &Channel, topic: Option<String>, toggle: Option<AnyElement>, cx: &App) -> AnyElement {
    let name = ui::truncating(format!("channel-name-{}", channel.id), channel.name.clone());
    // The threads' chevron sits right after the name, the rest of the row stays the name's.
    let name = ui::row().flex_1().gap_0p5().child(name).children(toggle);
    let Some(topic) = topic else { return name.into_any_element() };
    let topic = ui::line(topic).text_size(ui::TEXT_XS).line_height(ui::LINE_XS).font_weight(FontWeight::NORMAL).text_color(palette::muted(cx));
    ui::col().min_h_0().flex_1().child(name).child(topic).into_any_element()
}

// The DM list's header: a field-shaped button that opens the quick switcher.
pub(super) fn dm_find(cx: &App) -> Stateful<Div> {
    ui::InputGroup::search_button("dm-find", "Find or start a conversation", cx).occlude()
}

// The channels a list shows that we may open, worked out once: asking per category rescans every role each time.
fn visible_channels<'a>(guild: &'a Guild, me: &'a str) -> Vec<&'a Channel> {
    guild.viewable(me, guild.channels.iter().filter(|c| matches!(c.kind, ChannelKind::Text | ChannelKind::Voice | ChannelKind::Forum))).collect()
}

// Every channel we can see, by category (uncategorised first), with no pins, opt-in or Active Now: what
// the server guide, Browse Channels and the shortcuts list from.
pub(crate) fn channel_groups(guild: &Guild, me: &str) -> Vec<(Option<Channel>, Vec<Channel>)> {
    let visible = visible_channels(guild, me);
    let under = |parent: Option<&String>| -> Vec<Channel> { visible.iter().filter(|c| c.parent_id.as_ref() == parent).map(|c| (*c).clone()).collect() };
    let mut groups = vec![(None, under(None))];
    for category in guild.channels.iter().filter(|c| c.kind == ChannelKind::Category) {
        groups.push((Some(category.clone()), under(Some(&category.id))));
    }
    groups.retain(|(_, channels)| !channels.is_empty());
    groups
}

pub(crate) enum Section {
    Pinned,
    Uncategorised,
    Category(Box<Channel>),
    ActiveNow,
}

// The channel list in order: Pinned channels (server order, voice after text), the uncategorised
// channels, each category, then Active Now. Pinned channels leave their category and always show.
// With opt-in on, the rest show only when they or their category are in our list, `keep` holds them,
// or a joined active thread under them is `noticed`. Voice channels we haven't added that have
// people in them leave their category for Active Now (Discord's `voiceChannelsCategory`, #791513).
pub(crate) fn channel_sections(guild: &Guild, me: &str, settings: Option<&GuildSettings>, keep: impl Fn(&Channel) -> bool, noticed: impl Fn(&Channel) -> bool) -> Vec<(Section, Vec<Channel>)> {
    let visible = visible_channels(guild, me);
    let pinned = |c: &Channel| settings.is_some_and(|s| s.pinned(&c.id));
    let opt_in = settings.filter(|s| s.opt_in());
    let added = |c: &Channel| opt_in.is_none_or(|s| s.opted_in(&c.id) || c.parent_id.as_ref().is_some_and(|p| s.opted_in(p)));
    let active_now = |c: &Channel| opt_in.is_some() && c.kind == ChannelKind::Voice && !added(c) && guild.voice_states.iter().any(|v| v.channel_id.as_ref() == Some(&c.id));
    let listed = |c: &Channel| added(c) || keep(c) || has_noticed_thread(guild, c, &noticed);
    let shown: Vec<&Channel> = visible.iter().copied().filter(|c| !pinned(c) && !active_now(c) && listed(c)).collect();
    let under = |parent: Option<&String>| -> Vec<Channel> { shown.iter().filter(|c| c.parent_id.as_ref() == parent).map(|c| (*c).clone()).collect() };
    let mut pins: Vec<Channel> = visible.iter().filter(|c| pinned(c)).map(|c| (*c).clone()).collect();
    pins.sort_by_key(|c| (c.kind == ChannelKind::Voice, c.position));
    let mut sections = vec![(Section::Pinned, pins), (Section::Uncategorised, under(None))];
    for category in guild.channels.iter().filter(|c| c.kind == ChannelKind::Category) {
        sections.push((Section::Category(Box::new(category.clone())), under(Some(&category.id))));
    }
    let mut voice: Vec<Channel> = visible.iter().filter(|c| !pinned(c) && active_now(c)).map(|c| (*c).clone()).collect();
    let category_position = |c: &Channel| c.parent_id.as_ref().and_then(|p| guild.channels.iter().find(|x| &x.id == p)).map_or(-1, |p| p.position);
    voice.sort_by_key(|c| (category_position(c), c.position));
    sections.push((Section::ActiveNow, voice));
    // Whoever can fill an empty category sees it.
    let fills = |c: &Channel| opt_in.is_none() && guild.channel_permissions(me, c) & (perm::MANAGE_CHANNELS | VIEW_CHANNEL) == perm::MANAGE_CHANNELS | VIEW_CHANNEL;
    sections.retain(|(section, channels)| !channels.is_empty() || matches!(section, Section::Category(c) if fills(c)));
    sections
}

// The empty voice channels an opt-in server leaves out: neither added, pinned nor with anyone in them.
pub(super) fn idle_voice(guild: &Guild, me: &str, settings: Option<&GuildSettings>) -> Vec<Channel> {
    let Some(opt_in) = settings.filter(|s| s.opt_in()) else { return Vec::new() };
    let added = |c: &Channel| opt_in.pinned(&c.id) || opt_in.opted_in(&c.id) || c.parent_id.as_ref().is_some_and(|p| opt_in.opted_in(p));
    let busy = |c: &Channel| guild.voice_states.iter().any(|v| v.channel_id.as_ref() == Some(&c.id));
    visible_channels(guild, me).into_iter().filter(|c| c.kind == ChannelKind::Voice && !added(c) && !busy(c)).cloned().collect()
}

// Discord's `eN` (#791513): a joined, unarchived thread under the channel that is `noticed`.
pub(super) fn has_noticed_thread(guild: &Guild, channel: &Channel, noticed: impl Fn(&Channel) -> bool) -> bool {
    guild
        .threads
        .iter()
        .filter(|t| t.parent_id.as_ref() == Some(&channel.id))
        .any(|t| t.thread.as_ref().is_some_and(|m| m.joined && !m.archived) && noticed(t))
}

// Stable, so each group keeps the recency order it came in.
pub(super) fn split_pinned(dms: &[Channel], pinned: impl Fn(&str) -> bool) -> (Vec<Channel>, Vec<Channel>) {
    dms.iter().cloned().partition(|c| pinned(&c.id))
}

pub(super) fn channel_board(waffle: &mut Waffle) -> &mut Board {
    &mut waffle.channel_board
}

// A category's sortable list; channels outside any category share one.
pub(crate) fn channel_list(category: Option<&Channel>) -> SharedString {
    category.map_or_else(|| "channels".into(), |c| format!("category-{}", c.id).into())
}

impl Waffle {
    pub fn render_channels(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.keep_list_scroll();
        self.watch_thread_expiry(cx);
        let open = self.channel.as_ref().map(|c| c.id.clone());
        let reveal = (self.reveal_row.is_some() || open.is_some() && open != self.list_revealed) && self.channel_board.dragged().is_none();
        let (mut marks, mut keys) = (Vec::new(), None);
        let mut rows: Vec<AnyElement> = Vec::new();
        let has_guild = self.guild().is_some();
        let connecting = matches!(self.status, Status::Connecting) && self.guild().map_or(self.dms.is_empty(), |g| g.channels.is_empty());
        match has_guild {
            // Until the gateway's first READY: the list's shape, shimmering.
            _ if connecting || self.outage_open().is_some() => rows.extend((0..8).map(|i| list_skeleton(i, has_guild, cx))),
            _ if self.in_favorites() => rows.extend(self.favorite_rows(window, cx)),
            true => {
                // Beside the carried channel: "Move to Archive" while it's aimed into another category.
                // Only a channel drag owns the tag: a person carried over a voice channel sets their own.
                if let Some(moved) = self.channel_board.dragged() {
                    let tag = self.channel_board.hint().and_then(|hint| self.category_move(moved, hint.target.as_deref()?));
                    self.drag_motion.set_tag(tag, cx);
                }
                let folds = self.category_folds(window, cx);
                let (built, unread, roving) = self.guild_rows(&folds, reveal, window, cx);
                rows.extend(built);
                (marks, keys) = (unread, roving);
                self.list_revealed = open;
                self.reveal_row = None;
            }
            false => {
                rows.push(div().pb_2().child(dm_find(cx).on_click(cx.listener(|this, _, window, cx| this.open_switcher(window, cx)))).into_any_element());
                let tops = [Some((FRIENDS, self.friends_row(cx))), self.requests_row(cx).map(|row| (REQUESTS, row))];
                let (pinned, rest) = self.dm_sections();
                self.dm_drag_tag(cx);
                let roving = self.dm_roving(pinned.iter().chain(&rest).cloned().collect(), window, cx);
                rows.extend(tops.into_iter().flatten().map(|(key, row)| keyed(&roving, key, row).into_any_element()));
                let mut spots = DmSpots { pinned: pinned.len(), ..Default::default() };
                let (pinned_list, rest_list) = self.dm_lists(&pinned, &rest, window, cx);
                let shift = self.dm_rest_shift(&pinned, window, cx);
                let slide = |el: AnyElement| div().relative().top(px(shift)).child(el).into_any_element();
                match pinned.is_empty() {
                    true => rows.extend(self.pin_drop_zone(cx)),
                    false => {
                        let head = div().pt(px(ui::density_pad(SECTION_GAP))).child(category_head("dm-pinned-head".into(), div().id("dm-pinned-head").child("Pinned"), true, cx));
                        rows.push(self.pinned_head(head, cx).into_any_element());
                        spots.pins_at = rows.len();
                        rows.extend(self.dm_rows(&pinned, &pinned_list, &roving, rows.len(), cx));
                    }
                }
                let start = cat_add("dm-start", None, "Create Message").on_click(cx.listener(|this, _, window, cx| this.open_group_picker(None, window, cx)));
                let head = div().pt(px(ui::density_pad(SECTION_GAP))).child(category_head("dm-head".into(), div().id("dm-head").child("Direct Messages"), true, cx).child(start));
                rows.push(slide(self.unpin_target(head, cx).into_any_element()));
                spots.rest_at = rows.len();
                match self.dms.is_empty() {
                    true => rows.push(muted_line("No direct messages yet", cx)),
                    false => rows.extend(self.dm_rows(&rest, &rest_list, &roving, rows.len(), cx).into_iter().map(slide)),
                }
                let at = pinned.iter().chain(&rest).position(|c| open.as_ref() == Some(&c.id));
                if reveal {
                    self.reveal_open_dm(at, spots, window, cx);
                }
                self.list_revealed = open;
                keys = Some(self.reveal_dms(roving, spots));
            }
        }
        if let Some(keys) = &keys {
            self.put_back(keys, if has_guild { channel_board } else { super::dm_drag::dm_board }, window, cx);
        }
        // The header row: 8px in, like the list below, so the name lines up with the channel rows; below
        // 100% zoom the traffic lights outgrow the rail and push it further in.
        let header = ui::row()
            .h(px(crate::layout::HEADER_HEIGHT))
            .px_2()
            .pl(px(HEADER_PAD + crate::layout::traffic_lights_overhang(window)))
            .window_control_area(gpui_kit::WindowControlArea::Drag)
            .child(self.channel_list_head(cx))
            .map(|bar| ui::drag_through(bar, None));
        ui::col()
            .relative()
            .w(px(self.channels_width))
            .h_full()
            .flex_none()
            .bg(crate::material::sidebar_fill(cx))
            .children(self.header_art(cx))
            .text_color(palette::muted(cx))
            .text_size(ui::TEXT_SM)
            // The list stops under the header, a hard edge (ui::hard_edge).
            .child(ui::hard_edge().child(header))
            .child({
                let list = ui::col()
                    .id("channels")
                    .pt_2()
                    .px_2()
                    .pb_2()
                    .gap(px(row_gap()))
                    .children(rows)
                    // A person let go of in the gap beside a voice channel's rows lands on the channel those rows hold.
                    .on_drop(cx.listener(|this, drag: &crate::drag::VoiceDrag, _, cx| this.drop_on_held_voice(drag, cx)));
                let list = match keys {
                    Some(keys) => keys.list(list),
                    None => list,
                };
                let scroll = self.channels_scroll.clone();
                let list = ui::ScrollArea::new(list, &scroll)
            .on_mouse_down(gpui_kit::MouseButton::Right, cx.listener(|this, e: &gpui_kit::MouseDownEvent, _, cx| {
                // A row under the pointer has opened its own.
                if this.menu_at() == Some(e.position) {
                    return;
                }
                if this.in_favorites() {
                    return this.open_favorites_list_menu(e.position, cx);
                }
                let Some(guild_id) = this.guild().map(|g| g.id.clone()) else { return };
                this.open_list_menu(guild_id, e.position, cx);
            }));
                super::unread_bars::over(list, &marks, false, &scroll, cx)
            })
            .child(div().flex_none().h(self.user_panel_clearance()))
            .child(self.resize_handle(Edge::Channels, cx))
    }

    // Every category's fold this frame. Stepping them needs the app mutably, so it comes before the rows, which
    // borrow the server rather than copying it each render.
    fn category_folds(&mut self, window: &mut Window, cx: &mut Context<Self>) -> HashMap<String, Fold> {
        let ids: Vec<String> = self.guild().map(|g| g.channels.iter().filter(|c| c.kind == ChannelKind::Category).map(|c| c.id.clone()).collect()).unwrap_or_default();
        let fold = |id: String| {
            let folded = self.folded.contains(&id);
            let [fold, chevron] = self.motions.frame(
                [
                    (Part::Fold(id.clone()), Motion::new(Target::default().opacity(if folded { 0. } else { 1. })).transition(motion::fold())),
                    // The chevron's angle in degrees rides the x channel; it is read back, never applied as an offset.
                    (Part::Chevron(id.clone()), Motion::new(Target::default().x(if folded { -90. } else { 0. })).transition(hover_ease())),
                ],
                window,
                cx,
            );
            (id, Fold { folded, alpha: fold.target().alpha(), chevron: chevron.target().x_px() })
        };
        ids.into_iter().map(fold).collect()
    }

    fn guild_rows(&self, folds: &HashMap<String, Fold>, reveal: bool, window: &mut Window, cx: &mut Context<Self>) -> (Vec<AnyElement>, Vec<Mark>, Option<ui::Roving>) {
        let Some(guild) = self.guild() else { return (Vec::new(), Vec::new(), None) };
        let (mut rows, lead) = self.header_rows(guild, cx);
        let headed = rows.len();
        rows.extend(self.event_rows(guild, cx).into_iter().chain(self.guild_entry_rows(guild, window, cx)));
        let above = lead + (rows.len() - headed) as f32 * (row_height() + row_gap());
        let (mut plans, mut view) = self.channel_plan(guild, above, folds, window, cx);
        if reveal && self.reveal_channel(&plans) {
            (plans, view) = self.channel_plan(guild, above, folds, window, cx);
        }
        let keys = self.channel_roving(&plans, guild, window, cx);
        let marks = self.channel_marks(&plans, guild);
        let order = plans.iter().filter_map(|p| if let Section::Category(c) = &p.section { Some(c.id.clone()) } else { None }).collect();
        let categories = self.channel_board.list(CATEGORY_LIST, order, window, cx);
        for (i, plan) in plans.iter().enumerate() {
            let category = match &plan.section {
                Section::Pinned => {
                    rows.push(self.static_section("pinned-head", "Pinned Channels", &plan.channels, guild, window, cx).into_any_element());
                    continue;
                }
                Section::ActiveNow => {
                    let section = self.static_section("active-now-head", "Active Now", &plan.channels, guild, window, cx);
                    rows.push(section.when(i > 0, |s| s.pt_4()).children(self.voice_shown_button(guild, cx)).into_any_element());
                    continue;
                }
                Section::Uncategorised => None,
                Section::Category(category) => Some(&**category),
            };
            let order: Vec<String> = plan.channels.iter().map(|c| c.id.clone()).collect();
            let list = self.channel_board.list(channel_list(category), order, window, cx);
            let channel_rows = self.plan_rows(plan, &list, &keys, view, guild, window, cx);
            match category.and_then(|c| Some((c, folds.get(&c.id)?))) {
                Some((category, fold)) => {
                    let people = fold.gone().then(|| self.folded_voice(category, &plan.channels, guild, cx)).flatten();
                    let muted = self.guild_settings.get(&guild.id).is_some_and(|s| s.channel_muted(&category.id));
                    let section = self.section(category, fold, channel_rows, people, SectionLook { keys: &keys, spaced: i > 0, muted }, cx);
                    let section = Board::target(section, channel_board, CATEGORY_LIST, category.id.clone(), |_: &crate::drag::CategoryDrag| false, cx);
                    rows.push(categories.item(&category.id, section));
                }
                None => {
                    // Below Pinned channels, spaced like a category.
                    if i > 0 {
                        rows.push(div().h(px(SECTION_GAP - row_gap())).into_any_element());
                    }
                    rows.extend(channel_rows.into_iter().map(|row| row.element));
                }
            }
        }
        (rows, marks, Some(keys))
    }

    // A category folds from its label: height and fade together on the fold curve, the chevron turns.
    // Folded, its unread and selected channels stay in view.
    fn section(&self, category: &Channel, fold: &Fold, rows: Vec<ChannelRow>, people: Option<AnyElement>, look: SectionLook<'_>, cx: &mut Context<Self>) -> Div {
        let degrees = fold.chevron;
        let target_ink = palette::accent_ink(cx);
        let id = category.id.clone();
        let label = div()
            .id(SharedString::from(format!("section-{}", category.id)))
            .relative()
            .when(look.muted, |l| l.opacity(MUTED_HEAD))
            .children(self.drag_motion.spot(&category_key(&category.id)))
            .child(Icon::new(Glyph::ChevronDown).size(px(CARET_SIZE)).rotate(Radians(degrees.to_radians())))
            .child(ui::truncating(format!("category-name-{}", category.id), category.name.clone()))
            .on_click(cx.listener(move |this, _, _, cx| this.toggle_category(&id, cx)))
            .drag_over::<crate::drag::ChannelDrag>(move |s, _, _, _| s.text_color(target_ink))
            .on_mouse_down(gpui_kit::MouseButton::Right, {
                let category = category.clone();
                cx.listener(move |this, e: &gpui_kit::MouseDownEvent, _, cx| {
                    let Some(guild_id) = this.guild_id.clone() else { return };
                    this.open_channel_menu(category.clone(), guild_id, e.position, cx);
                })
            });
        let label = self.category_draggable(label, category, cx);
        let label = Board::head::<_, crate::drag::ChannelDrag, _>(label, channel_board, channel_list(Some(category)), cx);
        let can_add = self.guild_id.as_ref().is_some_and(|g| self.can_arrange_channels(g));
        let group: SharedString = format!("cathead-{}", category.id).into();
        let head = category_head(group.clone(), label, false, cx).when(can_add, |head| {
            let category = category.clone();
            head.child(cat_add(SharedString::from(format!("section-add-{}", category.id)), Some(group), "Create Channel").on_mouse_down(
                gpui_kit::MouseButton::Left,
                cx.listener(move |this, _, window, cx| {
                    let Some(guild_id) = this.guild_id.clone() else { return };
                    cx.stop_propagation();
                    this.open_create_channel(guild_id, 0, Some(category.id.clone()), window, cx);
                }),
            ))
        });
        let (alpha, gone) = (fold.alpha, fold.gone());
        let rows = rows.into_iter().filter(|row| !gone || row.keep).map(|row| match row.keep {
            true => row.element,
            false => div().opacity(alpha).child(row.element).into_any_element(),
        });
        ui::col().when(look.spaced, |g| g.pt(px(ui::density_pad(SECTION_GAP)))).gap(px(row_gap())).child(keyed(look.keys, &category.id, head.into_any_element())).children(people).children(rows)
    }

    pub(super) fn row_muted(&self, channel: &Channel, guild: &Guild) -> bool {
        self.guild_settings.get(&guild.id).is_some_and(|s| s.channel_muted(&channel.id) || channel.parent_id.as_ref().is_some_and(|p| s.channel_muted(p)))
    }

    // Discord's "Hide Muted Channels" keeps the open channel, pinned ones, and any that mention us or list a thread.
    pub(super) fn muted_away(&self, channel: &Channel, guild: &Guild) -> bool {
        let selected = [self.channel.as_ref(), self.call.as_ref().map(|c| &c.channel)].into_iter().flatten().any(|c| c.id == channel.id);
        !selected
            && self.guild_settings.get(&guild.id).is_some_and(|s| s.hide_muted && !s.pinned(&channel.id))
            && self.row_muted(channel, guild)
            && self.mention_count(&channel.id) == 0
            && self.listed_threads(channel, guild).is_empty()
    }

    pub(super) fn channel_rows(&self, channel: &Channel, guild: &Guild, window: &mut Window, cx: &mut Context<Self>) -> Vec<ChannelRow> {
        let selected = self.channel.as_ref().is_some_and(|c| c.id == channel.id);
        if self.muted_away(channel, guild) {
            return Vec::new();
        }
        let muted = self.row_muted(channel, guild);
        let is_voice = channel.kind == ChannelKind::Voice;
        let in_call = self.call.as_ref().is_some_and(|c| c.channel.id == channel.id);
        // A voice channel's chat marks it unread only while you're in it; mentions show always, as Discord's.
        let unread = self.unread(&channel.id) && !muted && (!is_voice || in_call);
        let tally = self.mentions(&channel.id);
        let mentions = tally.total();
        let hovered = self.hovered_row.as_deref() == Some(channel.id.as_str());
        // A voice channel you can't join answers nothing: no buttons, and its row dims.
        let shut = is_voice && !in_call && !self.can_in(&channel.id, perm::CONNECT);
        let actions_shown = !shut && (hovered || in_call || (selected && !is_voice));
        let state = RowState { selected, unread, muted, strong: in_call };
        let elapsed = self.call.as_ref().filter(|c| !hovered && c.channel.id == channel.id && c.connected).and_then(|_| self.voice_elapsed(&channel.id)).map(|secs| {
            div().flex_none().text_size(ui::TEXT_XS).font_weight(FontWeight::NORMAL).text_color(palette::positive_ink(cx)).child(crate::call::clock(secs))
        });
        let group: SharedString = format!("ch-{}", channel.id).into();
        // An unsent draft outranks the muted bell in the meta slot.
        let meta = match self.drafts.has(&channel.id) {
            true => Some(draft_mark()),
            false => muted.then(|| Icon::new(Glyph::BellSlash).size_4()),
        };
        let faint = palette::faint(cx);
        let topic = guild.stage(&channel.id).map(|s| s.topic.clone());
        let carried = self.drag_motion.row(&channel.id);
        let welcomes = channel.kind == ChannelKind::Voice && self.welcomes_voice_drop(channel, guild);
        let row = channel_row(SharedString::from(channel.id.clone()), group.clone(), state, cx).when(shut, |r| r.opacity(MUTED_HEAD)).children(self.drag_motion.spot(&channel.id));
        // A voice channel's status (or the way to set one) is a second line inside the row's fill and hit area.
        let status_line = self.voice_row_status(channel, cx);
        let row = match carried {
            RowDrag::Hole => hole(row.bg(gpui_kit::transparent_black()), cx),
            _ => {
                let line = ui::row()
                    .w_full()
                    .gap_2()
                    .child(self.typed_glyph(channel, guild, match (welcomes, selected) {
                        (true, _) => palette::accent_ink(cx),
                        (false, true) => palette::muted(cx),
                        (false, false) => faint,
                    }))
                    .child(channel_label(channel, topic.clone(), self.threads_toggle(channel, guild, cx), cx))
                    .children(elapsed)
                    .children(self.forum_tally(channel, guild, muted, cx).filter(|_| !actions_shown && mentions == 0))
                    .children(self.voice_capacity(channel, guild, cx).filter(|_| !actions_shown && !shut && !selected))
                    .children(meta.filter(|_| !actions_shown).map(|icon| ui::row().items_stretch().flex_none().text_color(faint).child(icon)))
                    .when(actions_shown, |r| r.child(self.row_actions(channel, guild, cx)))
                    .when(mentions == 0 && !actions_shown && self.newly_made(channel, guild), |r| r.child(ui::Badge::new("New").variant(ui::BadgeVariant::Accent)))
                    .children(tally.badge());
                let row = row.when(carried == RowDrag::Hidden, |r| r.invisible()).when(welcomes, |r| r.text_color(palette::strong(cx)));
                match status_line {
                    Some(status) => row.h_auto().py(px((row_height() - 20.) / 2.)).flex_col().items_stretch().gap_0p5().child(line.min_h_5()).child(status),
                    None => row.when(topic.is_some(), |r| r.h(px(STAGE_ROW_HEIGHT))).child(line.h_full()),
                }
            }
        };
        let row = self.more_threads_on_hover(row, channel, guild, cx);
        let row = self.opens_for_files(row, channel, cx);
        let row = self.track_row_hover(self.channel_draggable(row, channel, guild, cx), &channel.id, cx);
        let keep = selected || unread || mentions > 0;
        let icons = SharedString::from(format!("ch-icons-{}", channel.id));
        if !is_voice {
            let open = channel.clone();
            let row = row
                .on_click(cx.listener(move |this, _, window, cx| this.open_channel(open.clone(), window, cx)))
                .on_mouse_down(gpui_kit::MouseButton::Right, {
                    let (channel, guild_id) = (channel.clone(), guild.id.clone());
                    cx.listener(move |this, e: &gpui_kit::MouseDownEvent, _, cx| this.open_channel_menu(channel.clone(), guild_id.clone(), e.position, cx))
                });
            let mut rows = vec![ChannelRow { keep, element: ui::icon_area(icons, row).into_any_element() }];
            rows.extend(self.thread_rows(channel, guild, cx));
            return rows;
        }
        let press = channel.clone();
        let row = self
            .voice_drop_zone(row, channel.id.clone().into(), channel, cx)
            .when(crate::voice_gate::channel_full(guild, self.my_id(), channel), |r| r.tooltip(ui::Tooltip::text("This channel is full.")).tooltip_placement(gpui_kit::TooltipPlacement::Side))
            .on_click(cx.listener(move |this, _, window, cx| this.press_channel(press.clone(), window, cx)))
            .on_mouse_down(gpui_kit::MouseButton::Right, {
                let (channel, guild_id) = (channel.clone(), guild.id.clone());
                cx.listener(move |this, e: &gpui_kit::MouseDownEvent, _, cx| this.open_channel_menu(channel.clone(), guild_id.clone(), e.position, cx))
            });
        let row = ui::icon_area(icons, row);
        // A carried channel takes its people along in the ghost.
        let people = match carried {
            RowDrag::Rest => self.voice_rows(channel, guild, in_call, window, cx),
            _ => Vec::new(),
        };
        // Held over by someone being moved, the channel and everyone in it light up as one place to drop.
        if welcomes {
            let block = ui::col().gap(px(row_gap())).squircle(ui::RADIUS_SM).bg(palette::accent_soft(cx)).child(row).children(people);
            return vec![ChannelRow { keep: keep || in_call, element: block.into_any_element() }];
        }
        let mut rows = vec![ChannelRow { keep: keep || in_call, element: row.into_any_element() }];
        rows.extend(people.into_iter().map(|element| ChannelRow { keep: in_call, element }));
        rows
    }

    // Rows show their hover-only controls from this, not from `group_hover`: gpui resolves group hover
    // only while painting, so a `display` toggled by it paints children that were never prepainted.
    pub(super) fn track_row_hover(&self, row: Stateful<Div>, id: &str, cx: &mut Context<Self>) -> Stateful<Div> {
        let id = id.to_owned();
        row.on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
            // Hover only shows the row's controls: like Discord's client, it fetches nothing.
            if !*hovered && this.hovered_row.as_deref() != Some(id.as_str()) {
                return;
            }
            this.hovered_row = hovered.then(|| id.clone());
            this.redraw(crate::part::Column::Nav, cx);
        }))
    }

    // Open Chat (voice channels you may join), invite and options, shown in the row's meta slot while
    // it's hovered or selected.
    pub(super) fn row_actions(&self, channel: &Channel, guild: &Guild, cx: &mut Context<Self>) -> Div {
        let can_chat = channel.kind == ChannelKind::Voice && self.can_in(&channel.id, crate::discord::perm::CONNECT);
        let open_chat = can_chat.then(|| {
            let open = channel.clone();
            row_action(SharedString::from(format!("open-chat-{}", channel.id)), Icon::new(Glyph::ChatRound), "Open Chat").on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.open_call_chat(open.clone(), window, cx);
            }))
        });
        let (gid, cid) = (guild.id.clone(), channel.id.clone());
        let (menu_channel, menu_guild) = (channel.clone(), guild.id.clone());
        let invite = row_action(SharedString::from(format!("invite-{}", channel.id)), Icon::new(Glyph::GroupPlus), if channel.kind == ChannelKind::Voice { "Invite to Voice" } else { "Invite to Channel" }).on_click(cx.listener(move |this, _, window, cx| {
            cx.stop_propagation();
            this.show_invite(gid.clone(), cid.clone(), window, cx)
        }));
        let options = row_action(SharedString::from(format!("options-{}", channel.id)), Icon::new(Glyph::Settings), "Edit Channel").on_mouse_down(
            gpui_kit::MouseButton::Left,
            cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.open_channel_settings(menu_channel.clone(), menu_guild.clone(), window, cx);
            }),
        );
        ui::row().items_stretch()
            .flex_none()
            .gap_0p5()
            .children(open_chat)
            .children(self.can_in(&channel.id, perm::CREATE_INSTANT_INVITE).then_some(invite))
            .children((!self.channel_setting_pages(&guild.id, channel).is_empty()).then_some(options))
    }

    // With Manage Channels, a channel can be dragged above or below another, or onto a category.
    pub(super) fn channel_draggable(&self, row: Stateful<Div>, channel: &Channel, guild: &Guild, cx: &mut Context<Self>) -> Stateful<Div> {
        if !self.can_arrange_channels(&guild.id) {
            return row;
        }
        if self.guild_settings.get(&guild.id).is_some_and(|s| s.pinned(&channel.id)) {
            let (this, guild_id, channel_id) = (cx.weak_entity(), guild.id.clone(), channel.id.clone());
            return row.on_drag(crate::drag::PinnedDrag, move |_, _, _, cx| {
                this.update(cx, |this, cx| this.ask_unpin(guild_id.clone(), channel_id.clone(), cx)).ok();
                cx.new(|_| crate::drag::NoGhost)
            });
        }
        let drag = crate::drag::ChannelDrag { channel_id: channel.id.clone(), guild_id: guild.id.clone() };
        let people = match channel.kind {
            ChannelKind::Voice => self.voice_people(channel, guild, cx),
            _ => Vec::new(),
        };
        // The ghost is the row and its people, 30px each under it 1px apart.
        let size = point(px(self.channels_width - 16.), px(row_height() + people.len() as f32 * 31.));
        let look = crate::drag::Look::Channel { channel: Box::new(channel.clone()), people };
        let ghost = crate::drag::pick_up(cx.weak_entity(), channel.id.clone().into(), look, size, 1.05, 0., true);
        let row = row.on_drag(drag, Board::lift(cx.weak_entity(), channel_board, channel.id.clone(), ghost));
        Board::target(row, channel_board, channel_list(self.guild().and_then(|g| g.channels.iter().find(|c| Some(&c.id) == channel.parent_id.as_ref()))), channel.id.clone(), |_: &crate::drag::ChannelDrag| false, cx)
    }

    // Discord's dialog for a drag on a pinned row: unpin it, or leave it.
    pub(super) fn ask_unpin(&mut self, guild_id: String, channel_id: String, cx: &mut Context<Self>) {
        let body = "Unpin this channel before reordering. Pinning is only for you, but channel order applies to everyone.";
        self.confirm("Trying to reorder a pinned channel?", body, "Unpin channel", move |this, _, cx| {
            let flags = this.settings_for(&guild_id).channel_flags(&channel_id) & !channel_flag::FAVORITED;
            this.set_channel_flags(guild_id.clone(), &channel_id, flags, cx);
        }, cx);
        if let Some(dialog) = &mut self.dialog {
            dialog.danger = false;
        }
    }

    // Pinned channels or Active Now under a static head: no fold, no add, not in any drag list.
    pub(super) fn static_section(&self, id: &'static str, title: &'static str, channels: &[Channel], guild: &Guild, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let head = category_head(id.into(), div().id(id).child(title), true, cx);
        let mut rows = Vec::new();
        for channel in channels {
            rows.extend(self.channel_rows(channel, guild, window, cx).into_iter().map(|row| row.element));
        }
        ui::col().gap(px(row_gap())).child(head).children(rows)
    }

    // The channel list's sections as drawn: what's open, in a call or mentioning us stays in view
    // under opt-in, and so does a channel whose joined thread is unread, mentions us or was read lately.
    pub(crate) fn sidebar_sections(&self, guild: &Guild) -> Vec<(Section, Vec<Channel>)> {
        let open = self.channel.as_ref().map(|c| c.id.as_str());
        let in_call = self.call.as_ref().map(|c| c.channel.id.as_str());
        let rules = guild.rules_channel_id.as_deref();
        let keep = |c: &Channel| open == Some(c.id.as_str()) || in_call == Some(c.id.as_str()) || rules == Some(c.id.as_str()) || self.mention_count(&c.id) > 0;
        let noticed = |t: &Channel| self.unread(&t.id) || self.mention_count(&t.id) > 0 || self.read_lately(&t.id);
        let mut sections = channel_sections(guild, self.my_id(), self.guild_settings.get(&guild.id), keep, noticed);
        if self.prefs.voice_shown.contains(&guild.id)
            && let Some((Section::ActiveNow, voice)) = sections.last_mut()
        {
            voice.extend(idle_voice(guild, self.my_id(), self.guild_settings.get(&guild.id)));
        }
        sections
    }

    // "Show All" under Active Now, listing the server's empty voice channels too.
    fn voice_shown_button(&self, guild: &Guild, cx: &mut Context<Self>) -> Option<ui::Button> {
        if idle_voice(guild, self.my_id(), self.guild_settings.get(&guild.id)).is_empty() {
            return None;
        }
        let (id, shown) = (guild.id.clone(), self.prefs.voice_shown.contains(&guild.id));
        let button = ui::Button::new("voice-shown").variant(ui::ButtonVariant::Secondary).icon(Glyph::VolumeHigh).child(if shown { "Hide Voice Channels" } else { "Show All" }).w_full();
        Some(button.on_click(cx.listener(move |this, _, _, cx| {
            let id = id.clone();
            this.update_prefs(cx, move |p| match shown {
                true => p.voice_shown.retain(|g| *g != id),
                false => p.voice_shown.push(id),
            });
        })))
    }

    // DMs as stepped through: the Pinned section, then the rest, each newest first.
    pub(crate) fn dm_order(&self) -> Vec<Channel> {
        let (pinned, rest) = self.dm_sections();
        pinned.into_iter().chain(rest).collect()
    }

    // The DM list's two sections: pinned conversations, then the rest.
    pub(crate) fn dm_sections(&self) -> (Vec<Channel>, Vec<Channel>) {
        let settings = self.guild_settings.get("@me");
        let (mut pinned, rest) = split_pinned(&self.dms, |id| settings.is_some_and(|s| s.pinned(id)));
        let order = &self.prefs.pinned_dm_order;
        pinned.sort_by_key(|c| order.iter().position(|id| *id == c.id).unwrap_or(usize::MAX));
        (pinned, rest)
    }

    // "Move to Archive": the tag a channel carries over a row in another category.
    pub(super) fn category_move(&self, moved: &str, over: &str) -> Option<SharedString> {
        let channels = &self.guild()?.channels;
        let parent_of = |id: &str| channels.iter().find(|c| c.id == id).and_then(|c| c.parent_id.clone());
        let to = parent_of(over)?;
        if parent_of(moved).as_ref() == Some(&to) {
            return None;
        }
        let name = &channels.iter().find(|c| c.id == to)?.name;
        Some(format!("Move to {name}").into())
    }
}
