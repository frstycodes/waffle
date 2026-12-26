// Moving about the channel list: which rows are unread and where, bringing the open channel into view, the arrow
// keys, a file held over a row, and who's in voice under a folded category.
use std::time::Duration;

use gpui_kit::{DragMoveEvent, ExternalPaths, Task};

use super::unread_bars::Mark;
use super::windowed::Plan;
use super::*;
use crate::discord::User;

// How long a file rests on a row before the row opens to take it.
const FILE_DWELL: Duration = Duration::from_millis(600);
// Home's key among the rail's tiles.
pub(super) const HOME: &str = "dms";
pub(super) const FRIENDS: &str = "friends";
pub(super) const REQUESTS: &str = "requests";

enum DmStop {
    Friends,
    Requests,
    Dm(Box<Channel>),
}

impl DmStop {
    fn key(&self) -> &str {
        match self {
            Self::Friends => FRIENDS,
            Self::Requests => REQUESTS,
            Self::Dm(channel) => &channel.id,
        }
    }
}

// Where each section's rows start among the list's children, and how many are pinned.
#[derive(Clone, Copy, Default)]
pub(super) struct DmSpots {
    pub(super) pins_at: usize,
    pub(super) pinned: usize,
    pub(super) rest_at: usize,
}

impl DmSpots {
    // The section conversation `dm` is in, by its first child, and how far under that child its row starts.
    fn place(self, dm: usize) -> (usize, f32) {
        let (section, row) = if dm < self.pinned { (self.pins_at, dm) } else { (self.rest_at, dm - self.pinned) };
        (section, row as f32 * (super::dm_row::dm_row_height() + row_gap()))
    }
}

// Where the rail's `row`th tile starts: `above` tiles (Home, Favorites, your DMs) sit over the separator, then the
// servers and folders, an open folder's servers a row each under it.
pub(super) fn rail_top(row: usize, above: usize) -> f32 {
    let past = if row < above { 0. } else { super::rail::SEPARATOR + rail_gap() };
    row as f32 * (TILE + rail_gap()) + past
}

// Only the rows in view are built, so where another one sits is worked out from its section's first child.
fn bring_dm(scroll: &gpui_kit::ScrollHandle, dm: usize, spots: DmSpots) {
    let (section, down) = spots.place(dm);
    let Some(first) = scroll.bounds_for_item(section) else { return };
    let height = super::dm_row::dm_row_height();
    let top = f32::from(first.top() - scroll.bounds().top()) + down;
    let at = scroll.offset();
    if let Some(to) = reveal_offset(top, height, -f32::from(at.y), f32::from(scroll.bounds().size.height)) {
        // lint-allow(raw-px): the offset is where the row sits in the list
        scroll.set_offset(point(at.x, px(-to)));
    }
}

const WEEK_MS: i64 = 7 * 24 * 60 * 60 * 1000;

// A channel made this week, after you joined, that you haven't read or opened.
fn made_lately(channel: &str, last_read: Option<u64>, joined: Option<i64>, now: i64) -> bool {
    let Ok(id) = channel.parse::<u64>() else { return false };
    let (Some(joined), true) = (joined, last_read.is_none_or(|read| read < id)) else { return false };
    id > crate::system_message::snowflake_at(joined.max(now - WEEK_MS))
}

// Places under a folded category: six faces, then a seventh or "+N".
const SUMMARY_FACES: usize = 7;
// The room left around a row brought into view.
const REVEAL_PAD: f32 = 32.;

// The row a dragged file rests on, and the wait before it opens.
pub(crate) struct FileHover {
    row: String,
    _wait: Task<()>,
}

// The offset that brings a row into a view `shown` tall and scrolled `from` down, or None when it's in it.
pub(crate) fn reveal_offset(top: f32, height: f32, from: f32, shown: f32) -> Option<f32> {
    if top < from {
        return Some((top - REVEAL_PAD).max(0.));
    }
    (top + height > from + shown).then(|| (top + height + REVEAL_PAD - shown).max(0.))
}

impl Waffle {
    // Where the list's unread and mentioned rows sit.
    pub(super) fn channel_marks(&self, plans: &[Plan], guild: &Guild) -> Vec<Mark> {
        let mut marks = Vec::new();
        for (channel, top, height) in plans.iter().flat_map(Plan::placed) {
            let threads = guild.threads.iter().filter(|t| t.parent_id.as_ref() == Some(&channel.id) && self.thread_listed(t));
            let (mut mentions, mut unread) = (self.mentions(&channel.id), self.unread(&channel.id) && !self.row_muted(channel, guild) && channel.kind != ChannelKind::Voice);
            for thread in threads {
                mentions = mentions + self.mentions(&thread.id);
                unread |= self.unread(&thread.id) && !thread.thread.as_ref().is_some_and(|m| m.is_muted());
            }
            if unread || mentions.total() > 0 {
                marks.push(Mark { top, height, mentions });
            }
        }
        marks
    }

    // Scrolls to the open channel when it's out of view; true when it did.
    pub(super) fn reveal_channel(&self, plans: &[Plan]) -> bool {
        // An open thread sits in its channel's block.
        let open = self.channel.as_ref();
        let holds = |c: &Channel| match &self.reveal_row {
            Some(row) => c.id == *row,
            None => open.is_some_and(|open| c.id == open.id || open.parent_id.as_ref() == Some(&c.id) && open.kind == ChannelKind::Thread),
        };
        let Some((_, top, height)) = plans.iter().flat_map(Plan::placed).find(|(c, ..)| holds(c)) else { return false };
        self.reveal_spot(top, height)
    }

    fn reveal_spot(&self, top: f32, height: f32) -> bool {
        let shown = f32::from(self.channels_scroll.bounds().size.height);
        let at = self.channels_scroll.offset();
        let Some(to) = reveal_offset(top, height, -f32::from(at.y), shown).filter(|_| shown > 0.) else { return false };
        // lint-allow(raw-px): the offset is where the row sits in the list
        self.channels_scroll.set_offset(point(at.x, px(-to)));
        true
    }

    // The arrow keys through a server's channels.
    pub(super) fn channel_roving(&self, plans: &[Plan], guild: &Guild, window: &mut Window, cx: &mut Context<Self>) -> ui::Roving {
        let rows: Vec<(Channel, f32, f32)> = plans.iter().flat_map(Plan::stops).map(|(c, top, height)| (c.clone(), top, height)).collect();
        let keys = rows.iter().map(|(c, ..)| c.id.clone().into()).collect();
        let open = rows.iter().position(|(c, ..)| self.channel.as_ref().is_some_and(|o| o.id == c.id));
        let channels: std::rc::Rc<[(Channel, f32, f32)]> = rows.into();
        let (this, that, there, here) = (cx.weak_entity(), cx.weak_entity(), cx.weak_entity(), cx.weak_entity());
        let (opened, revealed, pressed) = (channels.clone(), channels.clone(), channels.clone());
        let guild_id = guild.id.clone();
        ui::Roving::new("channel-keys", keys, window, cx)
            .starting_at(open)
            .on_key(move |i, event, _, cx| pressed.get(i).is_some_and(|(c, ..)| here.update(cx, |this, cx| this.channel_key(&c.id, event, cx)).unwrap_or(false)))
            .on_reveal(move |i, _, cx| {
                let Some(&(_, top, height)) = revealed.get(i) else { return };
                this.update(cx, |this, cx| {
                    this.reveal_spot(top, height);
                    this.redraw(crate::part::Column::Nav, cx);
                })
                .ok();
            })
            .on_open(move |i, window, cx| {
                let Some((channel, ..)) = opened.get(i).cloned() else { return };
                that.update(cx, |this, cx| this.press_channel(channel, window, cx)).ok();
            })
            .on_menu(move |i, at, _, cx| {
                let Some((channel, ..)) = channels.get(i).cloned() else { return };
                let guild_id = guild_id.clone();
                there.update(cx, |this, cx| this.open_channel_menu(channel, guild_id, at, cx)).ok();
            })
    }

    // What clicking a channel's row does.
    pub(crate) fn press_channel(&mut self, channel: Channel, window: &mut Window, cx: &mut Context<Self>) {
        match channel.kind {
            ChannelKind::Voice => {}
            ChannelKind::Category => return self.toggle_category(&channel.id, cx),
            _ => return self.open_channel(channel, window, cx),
        }
        // With mentions waiting, Discord joins and opens the chat.
        if self.mention_count(&channel.id) > 0 {
            self.show_call(channel.clone(), window, cx);
            return self.open_call_chat(channel, window, cx);
        }
        let in_call = self.call.as_ref().map(|c| c.channel.id.as_str());
        match voice_row_click(in_call, &channel.id) {
            VoiceRowClick::Join if self.preview_stage(&channel, cx) => {}
            VoiceRowClick::Join => self.join_voice(channel, cx),
            VoiceRowClick::OpenStage => self.show_call(channel, window, cx),
        }
    }

    // The arrow keys through Friends, Message Requests and your conversations.
    pub(super) fn dm_roving(&self, dms: Vec<Channel>, window: &mut Window, cx: &mut Context<Self>) -> ui::Roving {
        let mut stops = vec![DmStop::Friends];
        stops.extend((!self.dm_requests.is_empty()).then_some(DmStop::Requests));
        stops.extend(dms.into_iter().map(|c| DmStop::Dm(Box::new(c))));
        let keys = stops.iter().map(|s| SharedString::from(s.key().to_owned())).collect();
        let open = stops.iter().position(|s| match (&self.channel, s) {
            (Some(open), s) => s.key() == open.id,
            (None, DmStop::Requests) => self.requests_page.is_some(),
            (None, s) => matches!(s, DmStop::Friends) && self.requests_page.is_none(),
        });
        let stops: std::rc::Rc<[DmStop]> = stops.into();
        let (this, that, opened) = (cx.weak_entity(), cx.weak_entity(), stops.clone());
        let (here, pressed) = (cx.weak_entity(), stops.clone());
        ui::Roving::new("dm-keys", keys, window, cx)
            .starting_at(open)
            .on_key(move |i, event, _, cx| pressed.get(i).is_some_and(|s| here.update(cx, |this, cx| this.dm_key(s.key(), event, cx)).unwrap_or(false)))
            .on_open(move |i, window, cx| {
                this.update(cx, |this, cx| match opened.get(i) {
                    Some(DmStop::Friends) => this.open_home(cx),
                    Some(DmStop::Requests) => this.open_requests(crate::requests::RequestsTab::Requests, cx),
                    Some(DmStop::Dm(channel)) => this.open_channel((**channel).clone(), window, cx),
                    None => {}
                })
                .ok();
            })
            .on_menu(move |i, at, _, cx| {
                let Some(DmStop::Dm(channel)) = stops.get(i) else { return };
                that.update(cx, |this, cx| this.open_dm_menu((**channel).clone(), at, cx)).ok();
            })
    }

    // Brings the row the arrows land on into view.
    pub(super) fn reveal_dms(&self, keys: ui::Roving, spots: DmSpots) -> ui::Roving {
        let scroll = self.channels_scroll.clone();
        let tops = 1 + usize::from(!self.dm_requests.is_empty());
        keys.on_reveal(move |i, _, _| match i.checked_sub(tops) {
            Some(dm) => bring_dm(&scroll, dm, spots),
            None => scroll.scroll_to_item(0),
        })
    }

    // The conversation just opened, scrolled to once this frame has laid the list out.
    pub(super) fn reveal_open_dm(&self, at: Option<usize>, spots: DmSpots, window: &mut Window, cx: &mut Context<Self>) {
        let Some(at) = at else { return };
        let (scroll, this) = (self.channels_scroll.clone(), cx.weak_entity());
        window.on_next_frame(move |_, cx| {
            let before = scroll.offset();
            bring_dm(&scroll, at, spots);
            if scroll.offset() != before {
                this.update(cx, |this, cx| this.redraw(crate::part::Column::Nav, cx)).ok();
            }
        });
    }

    // The arrow keys down the rail: Home, then the servers and folders, an open folder's servers after it.
    pub(super) fn rail_roving(&self, entries: &[RailEntry], window: &mut Window, cx: &mut Context<Self>) -> ui::Roving {
        let mut keys = vec![HOME.to_owned()];
        for entry in entries {
            keys.push(crate::channel_menu::rail_key(entry, &self.guilds));
            if let RailEntry::Folder(folder, guilds) = entry
                && self.folder_shown_open(folder)
            {
                keys.extend(guilds.iter().map(|&g| self.guilds[g].id.clone()));
            }
        }
        let open = keys.iter().position(|k| match k.as_str() {
            HOME => self.rail_selected(None),
            id => self.rail_selected(Some(&id.to_owned())),
        });
        // Your DMs' tiles and Favorites sit between Home and the servers; the arrows pass them by.
        let above = self.rail_above();
        let (this, that, there, here) = (cx.weak_entity(), cx.weak_entity(), cx.weak_entity(), cx.weak_entity());
        let rows: std::rc::Rc<[String]> = keys.clone().into();
        let (menu, pressed) = (rows.clone(), rows.clone());
        ui::Roving::new("rail-keys", keys.into_iter().map(SharedString::from).collect(), window, cx)
            .starting_at(open)
            .on_key(move |i, event, _, cx| pressed.get(i).is_some_and(|key| here.update(cx, |this, cx| this.rail_key(key, event, cx)).unwrap_or(false)))
            .on_reveal(move |i, _, cx| {
                this.update(cx, |this, cx| {
                    let top = if i == 0 { 0. } else { rail_top(above + i - 1, above) };
                    let at = this.rail_scroll.offset();
                    if let Some(to) = reveal_offset(top, TILE, -f32::from(at.y), f32::from(this.rail_scroll.bounds().size.height)) {
                        // lint-allow(raw-px): the offset is where the tile sits on the rail
                        this.rail_scroll.set_offset(point(at.x, px(-to)));
                        this.redraw(crate::part::Column::Nav, cx);
                    }
                })
                .ok();
            })
            .on_open(move |i, window, cx| {
                let Some(key) = rows.get(i).cloned() else { return };
                that.update(cx, |this, cx| match key.strip_prefix("folder-") {
                    Some(folder) => this.toggle_folder(folder, cx),
                    None if key == HOME => this.open_guild(None, window, cx),
                    None => this.open_guild(Some(key), window, cx),
                })
                .ok();
            })
            .on_menu(move |i, at, _, cx| {
                let Some(key) = menu.get(i).cloned() else { return };
                there.update(cx, |this, cx| match key.strip_prefix("folder-") {
                    Some(folder) => this.open_folder_menu(folder.to_owned(), at, cx),
                    None if key == HOME => {}
                    None => this.open_server_menu(key, at, false, cx),
                })
                .ok();
            })
    }

    pub(super) fn toggle_folder(&mut self, id: &str, cx: &mut Context<Self>) {
        if !self.open_folders.remove(id) {
            self.open_folders.insert(id.to_owned());
        }
        self.open_folders_changed(cx);
        self.redraw(crate::part::Column::Nav, cx);
    }

    // Whether the row wears Discord's "New": Community servers only, and not for a channel you added yourself.
    pub(crate) fn newly_made(&self, channel: &Channel, guild: &Guild) -> bool {
        if !guild.has_feature("COMMUNITY") || self.places.knows(&channel.id) || self.channel.as_ref().is_some_and(|c| c.id == channel.id) {
            return false;
        }
        let added = self.guild_settings.get(&guild.id).is_some_and(|s| s.opted_in(&channel.id) || channel.parent_id.as_ref().is_some_and(|p| s.opted_in(p)));
        let joined = guild.me.joined_at.as_deref().and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok()).map(|t| t.timestamp_millis());
        !added && made_lately(&channel.id, self.read_states.get(&channel.id).map(|r| r.last_read), joined, chrono::Utc::now().timestamp_millis())
    }

    // A file carried from outside the app and held over a row opens it, so it can be dropped in that chat.
    pub(super) fn opens_for_files(&self, row: Stateful<Div>, channel: &Channel, cx: &mut Context<Self>) -> Stateful<Div> {
        let channel = channel.clone();
        row.on_drag_move::<ExternalPaths>(cx.listener(move |this, e: &DragMoveEvent<ExternalPaths>, window, cx| {
            let row = channel.id.clone();
            let waiting = this.file_hover.as_ref().is_some_and(|h| h.row == channel.id);
            let open = this.channel.as_ref().is_some_and(|c| c.id == channel.id);
            match (e.bounds.contains(&e.event.position), waiting) {
                (true, false) if !open => {
                    let channel = channel.clone();
                    let wait = cx.spawn_in(window, async move |this, cx| {
                        cx.background_executor().timer(FILE_DWELL).await;
                        this.update_in(cx, |this, window, cx| {
                            this.file_hover = None;
                            this.open_channel(channel, window, cx);
                        })
                        .ok();
                    });
                    this.file_hover = Some(FileHover { row, _wait: wait });
                }
                (false, true) => this.file_hover = None,
                _ => {}
            }
        }))
    }

    // Who's in voice under a category folded away: their faces on one row.
    pub(super) fn folded_voice(&self, category: &Channel, channels: &[Channel], guild: &Guild, cx: &mut Context<Self>) -> Option<AnyElement> {
        let in_call = self.call.as_ref().map(|c| c.channel.id.as_str());
        // The channel you're in keeps its own row and people.
        let folded = |id: &str| in_call != Some(id) && channels.iter().any(|c| c.kind == ChannelKind::Voice && c.id == id);
        let people: Vec<User> = guild
            .voice_states
            .iter()
            .filter(|v| v.channel_id.as_deref().is_some_and(folded))
            .map(|v| v.user.clone().unwrap_or_else(|| User { id: v.user_id.clone(), name: self.user_name(&v.user_id, cx), avatar: crate::discord::avatar_url(&v.user_id, None), ..Default::default() }))
            .collect();
        if people.is_empty() {
            return None;
        }
        let shown = if people.len() > SUMMARY_FACES { SUMMARY_FACES - 1 } else { people.len() };
        let name = |u: &User| SharedString::from(u.name.clone());
        // Two or more are left over whenever any are, so a cap of one leaves just their count.
        let rest = (shown < people.len()).then(|| {
            let others = people[shown..].iter().map(|u| ui::Entry::person(u.avatar.clone(), name(u))).collect();
            let id = SharedString::from(format!("folded-more-{}", category.id));
            ui::AvatarGroup::listed(id, "In voice", others, 1, VOICE_AVATAR, crate::material::sidebar_fill(cx), palette::selected(cx), palette::strong(cx)).into_any_element()
        });
        let face = |user: &User| {
            let open = user.clone();
            ui::pressable(div().id(SharedString::from(format!("folded-{}-{}", category.id, user.id))), 1.)
                .rounded_full()
                .cursor_pointer()
                .child(ui::Avatar::new(user.avatar.clone(), VOICE_AVATAR))
                .tooltip(ui::Tooltip::text(name(user)))
                .on_click(cx.listener(move |this, e: &gpui_kit::ClickEvent, _, cx| this.open_profile(open.clone(), e.position(), cx)))
                .into_any_element()
        };
        let faces: Vec<AnyElement> = people[..shown].iter().map(face).chain(rest).collect();
        let faces = ui::AvatarGroup::stacked(faces, VOICE_AVATAR, crate::material::sidebar_fill(cx));
        Some(ui::row().h(px(VOICE_ROW)).flex_none().pl_8().child(faces).into_any_element())
    }

    // Where a category's row and its channels sit while it's carried among the others.
    pub(super) fn category_draggable(&self, label: Stateful<Div>, category: &Channel, cx: &mut Context<Self>) -> Stateful<Div> {
        if !self.guild_id.as_ref().is_some_and(|g| self.can_arrange_channels(g)) {
            return label;
        }
        let size = point(px(self.channels_width - 16.), px(super::channels::HEAD_HEIGHT));
        let look = crate::drag::Look::Category(category.name.clone().into());
        let ghost = crate::drag::pick_up(cx.weak_entity(), category_key(&category.id).into(), look, size, 1.05, 0., true);
        label.on_drag(crate::drag::CategoryDrag, Board::lift(cx.weak_entity(), channel_board, category.id.clone(), ghost))
    }
}

// The sortable list a server's categories form.
pub(super) const CATEGORY_LIST: &str = "categories";

pub(super) fn category_key(id: &str) -> String {
    format!("cathead-{id}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_out_of_view_comes_into_it_with_room_to_spare() {
        assert_eq!(reveal_offset(300., 32., 200., 400.), None);
        assert_eq!(reveal_offset(100., 32., 200., 400.), Some(68.));
        assert_eq!(reveal_offset(10., 32., 200., 400.), Some(0.));
        assert_eq!(reveal_offset(900., 32., 200., 400.), Some(564.));
    }

    #[test]
    fn the_arrows_find_a_conversation_in_either_section() {
        let step = super::super::dm_row::dm_row_height() + row_gap();
        // Find, Friends, the Pinned head, three pins, the Direct Messages head, the rest.
        let spots = DmSpots { pins_at: 3, pinned: 3, rest_at: 7 };
        assert_eq!(spots.place(0), (3, 0.));
        assert_eq!(spots.place(2), (3, 2. * step));
        assert_eq!(spots.place(3), (7, 0.), "the first unpinned one starts its own section");
        assert_eq!(spots.place(10), (7, 7. * step));
        assert_eq!(DmSpots { pins_at: 0, pinned: 0, rest_at: 4 }.place(1), (4, step), "nothing pinned");
    }

    #[test]
    fn the_arrows_find_a_tile_past_the_separator_and_an_open_folder() {
        let slot = TILE + rail_gap();
        let gap = super::super::rail::SEPARATOR + rail_gap();
        assert_eq!(rail_top(0, 3), 0., "Home");
        assert_eq!(rail_top(3, 3), 3. * slot + gap, "the first server, under Home and two DMs");
        // A server, an open folder of two, a server: rows 3, 4, 5 and 6, and 7.
        let laid = [slot, slot * 3., slot];
        assert_eq!(rail_top(7, 3), 3. * slot + gap + laid[0] + laid[1]);
        assert_eq!(rail_top(8, 3), 3. * slot + gap + laid.iter().sum::<f32>());
    }

    #[test]
    fn a_channel_is_new_for_a_week_until_you_read_it() {
        let day = WEEK_MS / 7;
        let now = 1_700_000_000_000;
        let made = |days: i64| crate::system_message::snowflake_at(now - days * day);
        let new = |days: i64, read: Option<u64>, joined: i64| made_lately(&made(days).to_string(), read, Some(now - joined * day), now);
        assert!(new(2, None, 30));
        assert!(new(2, Some(made(30)), 30));
        assert!(!new(2, Some(made(1)), 30));
        assert!(!new(8, None, 30));
        assert!(!new(2, None, 1));
    }
}
