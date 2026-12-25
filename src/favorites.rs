// Discord's Favorites pseudo-server (docs/discord-navigation-re.md §4): channels and DMs gathered from
// anywhere, with your own nicknames and categories, synced in settings-proto field 15.
use base64::Engine;
use gpui_kit::{AnyElement, Context, FontWeight, MouseButton, MouseDownEvent, Pixels, Point, Radians, SharedString, Window, div, point, prelude::*, px};
use crate::ui::Icon;
use crate::discord::Method;
use serde_json::json;

use crate::{
    Waffle,
    discord::{Channel, ChannelKind, Guild},
    drag::{Look, RowDrag, hole, pick_up},
    icons::Glyph,
    menu::{Entry, HeadLead, header, item, submenu},
    palette,
    quiet_mentions::Tally,
    sidebar::{RowState, row_gap, row_height, category_head, channel_glyph, channel_row},
    sortable::{Board, Finished, Place},
    ui,
};

mod menus;
mod model;
pub(crate) mod wire;

pub use model::{FavoriteChannel, Favorites, Reach, Slot};

// Discord's id for the pseudo-guild; also the key Waffle remembers its last channel under.
pub(crate) const GUILD_ID: &str = "373";
pub(crate) const RAIL_KEY: &str = "favorites";
pub(crate) const SETTINGS_PATH: &str = "/users/@me/settings-proto/1";
// The sortable list of categories; each group of channels is `group_list(parent)`.
const CATEGORY_LIST: &str = "fav-categories";
const CATEGORY_HEAD_HEIGHT: f32 = 28.;

// A favourite channel carried in the Favorites list; a category is a `FavoriteCategoryDrag`, so each only
// aims at its own kind's rows.
#[derive(Clone)]
pub struct FavoriteDrag;

#[derive(Clone)]
pub struct FavoriteCategoryDrag;

impl Waffle {
    pub(crate) fn in_favorites(&self) -> bool {
        let Some(opened) = &self.favorites_open else { return false };
        self.guild_id.as_deref() == Some(GUILD_ID) || self.channel.as_ref().is_some_and(|c| &c.id == opened)
    }

    pub(crate) fn is_favorite_channel(&self, channel_id: &str) -> bool {
        channel_id.parse().is_ok_and(|id| self.favorites.channels.get(&id).is_some_and(|e| !e.is_category()))
    }

    // A favourite's channel and its server (None for a DM).
    fn favorite_channel(&self, id: u64) -> Option<(Channel, Option<&Guild>)> {
        let id = id.to_string();
        if let Some((guild, channel)) = self.guilds.iter().find_map(|g| Some((g, g.channel(&id)?))) {
            return Some((channel.clone(), Some(guild)));
        }
        self.dms.iter().find(|d| d.id == id).map(|d| (d.clone(), None))
    }

    fn reach(&self, id: u64) -> Reach {
        match self.favorite_channel(id) {
            None => Reach::Gone,
            Some((_, None)) => Reach::Viewable,
            Some((channel, Some(guild))) if channel.kind == ChannelKind::Thread || guild.can_view(self.my_id(), &channel) => Reach::Viewable,
            Some(_) => Reach::Hidden,
        }
    }

    // The rail tile's badge: mentions summed across favourites; muted Favorites drops the unread pill.
    pub(crate) fn favorites_badge(&self) -> (bool, Tally) {
        let channels = self.favorites.channels.iter().filter(|(_, e)| !e.is_category()).map(|(id, _)| id.to_string());
        let (unread, mentions) = channels.fold((false, Tally::default()), |(unread, mentions), id| (unread || self.unread(&id), mentions + self.mentions(&id)));
        (unread && !self.favorites.muted, mentions)
    }

    pub(crate) fn open_favorites(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let remembered = self.last_channel.get(&Some(GUILD_ID.to_owned())).and_then(|id| id.parse::<u64>().ok());
        let first = self.favorites.sections().into_iter().flat_map(|(_, ids)| ids).find(|&id| self.favorite_channel(id).is_some_and(|(c, _)| c.kind != ChannelKind::Voice));
        let target = remembered.filter(|&id| self.is_favorite_channel(&id.to_string())).or(first).and_then(|id| self.favorite_channel(id)).map(|(c, g)| (c, g.map(|g| g.id.clone())));
        if let Some((channel, guild_id)) = target {
            return self.open_favorite(channel, guild_id, window, cx);
        }
        self.favorites_open = Some(String::new());
        self.guild_id = Some(GUILD_ID.to_owned());
        self.channel = None;
        cx.notify(); // lint-allow(global-notify): opening Favorites changes the rail's selection, the channel list and the main column
    }

    // The real channel opens in its own server, for its messages and permissions, while the list stays on Favorites.
    fn open_favorite(&mut self, channel: Channel, guild_id: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.guild_id = guild_id;
        self.favorites_open = Some(channel.id.clone());
        self.last_channel.insert(Some(GUILD_ID.to_owned()), channel.id.clone());
        self.open_channel(channel, window, cx);
    }

    // Every favourite that can be opened, in the list's order.
    pub(crate) fn favorite_channels(&self) -> Vec<Channel> {
        self.favorites.sections().into_iter().flat_map(|(_, ids)| ids).filter(|&id| self.reach(id) == Reach::Viewable).filter_map(|id| Some(self.favorite_channel(id)?.0)).collect()
    }

    pub(crate) fn open_favorite_channel(&mut self, channel_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some((channel, guild)) = channel_id.parse().ok().and_then(|id| self.favorite_channel(id)) else { return };
        let guild_id = guild.map(|g| g.id.clone());
        self.open_favorite(channel, guild_id, window, cx);
    }

    // LOAD AND SAVE

    // Not verified: whether READY carries `user_settings_proto` with `capabilities: 0`; Waffle fetches it instead.
    pub(crate) fn load_channel_favorites(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        cx.spawn(async move |this, cx| {
            let result = client.call(Method::GET, SETTINGS_PATH.to_owned(), None).await;
            let Ok(body) = result else { return };
            this.update(cx, |this, cx| this.apply_settings_proto(body["settings"].as_str().unwrap_or_default(), false, cx)).ok();
        })
        // lint-allow(detached-task): ends when the settings request returns, and holds only a WeakEntity.
        .detach();
    }

    pub(crate) fn apply_settings_proto(&mut self, proto: &str, partial: bool, cx: &mut Context<Self>) {
        self.account_settings_synced(proto, partial, cx);
        let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(proto) else { return };
        let mut changed = self.apply_folders(&bytes);
        match Favorites::from_settings(&bytes) {
            Some(Some(favorites)) => (self.favorites, changed) = (favorites, true),
            Some(None) if !partial => (self.favorites, changed) = (Favorites::none(), true),
            _ => {}
        }
        if changed {
            cx.notify(); // lint-allow(global-notify): favorites and folders show in the rail, the channel list and the menus
        }
    }

    // Runs `change` on the favourites and saves them whole, as Discord's client does. Until the saved list has loaded
    // a save would replace it, so it's fetched first, and nothing is written if that fails.
    // Not verified: that the server replaces the favorite_channels map wholesale (removals rely on it).
    pub(super) fn change_favorites(&mut self, change: impl FnOnce(&mut Favorites) + 'static, done: Option<&'static str>, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone().filter(|_| !self.favorites.loaded()) else { return self.save_favorites(change, done, cx) };
        cx.spawn(async move |this, cx| {
            let result = client.call(Method::GET, SETTINGS_PATH.to_owned(), None).await;
            this.update(cx, |this, cx| {
                if let Ok(body) = &result {
                    this.apply_settings_proto(body["settings"].as_str().unwrap_or_default(), false, cx);
                }
                match this.favorites.loaded() {
                    true => this.save_favorites(change, done, cx),
                    false => this.show_failure("Couldn't load your favorites, so nothing was changed. Try again in a moment.", cx),
                }
            })
            .ok();
        })
        // lint-allow(detached-task): ends when the settings request returns, and holds only a WeakEntity.
        .detach();
    }

    fn save_favorites(&mut self, change: impl FnOnce(&mut Favorites), done: Option<&'static str>, cx: &mut Context<Self>) {
        let before = self.favorites.clone();
        let mut favorites = std::mem::take(&mut self.favorites);
        change(&mut favorites);
        // Channels of a server that's out look deleted: they stay until it's back.
        if self.every_server_loaded() {
            favorites.prune(|id| self.reach(id));
        }
        self.favorites = favorites.clone();
        if favorites == before {
            return;
        }
        if let Some(done) = done {
            self.show_toast(done, cx);
        }
        cx.notify(); // lint-allow(global-notify): favorites show in the rail's tile, the channel list and the feed
        let Some(client) = self.client.clone() else { return };
        let settings = base64::engine::general_purpose::STANDARD.encode(favorites.to_settings());
        cx.spawn(async move |this, cx| {
            let Err(error) = client.call(Method::PATCH, SETTINGS_PATH.to_owned(), Some(json!({ "settings": settings }))).await else { return };
            this.update(cx, |this, cx| {
                // A later change stands: it carries this one, and saves or fails on its own.
                if this.favorites == favorites {
                    this.favorites = before;
                    cx.notify(); // lint-allow(global-notify): favorites show in the rail's tile, the channel list and the feed
                }
                this.show_failure(format!("Couldn't save your favorites: {error}"), cx);
            })
            .ok();
        })
        // lint-allow(detached-task): ends when Discord answers the save, and holds only a WeakEntity.
        .detach();
    }

    // Folders list every server you're in, the ones that are out included.
    fn every_server_loaded(&self) -> bool {
        self.folders.iter().flat_map(|f| &f.guild_ids).all(|id| self.guilds.iter().any(|g| &g.id == id))
    }

    pub(crate) fn add_favorite(&mut self, id: u64, channel_type: u64, parent_id: u64, cx: &mut Context<Self>) {
        if let Some(over) = self.favorites.over_limit(self.my_account.premium_type) {
            return self.alert("Oh no!", over, cx);
        }
        self.change_favorites(move |f| f.add_channel(id, channel_type, parent_id), Some("Added to Favorites!"), cx);
    }

    fn remove_favorite(&mut self, id: u64, cx: &mut Context<Self>) {
        self.change_favorites(move |f| f.remove(id), None, cx);
    }

    fn edit_favorite(&mut self, id: u64, change: impl FnOnce(&mut FavoriteChannel) + 'static, cx: &mut Context<Self>) {
        self.change_favorites(move |f| f.channels.get_mut(&id).map_or((), change), None, cx);
    }

    fn reset_favorites(&mut self, cx: &mut Context<Self>) {
        if self.in_favorites() {
            self.favorites_open = None;
            self.open_home(cx);
        }
        self.change_favorites(|f| *f = Favorites::none(), None, cx);
    }

    fn hide_favorites(&mut self, cx: &mut Context<Self>) {
        if self.in_favorites() {
            self.favorites_open = None;
            self.open_home(cx);
        }
        self.change_favorites(|f| f.guild_visible = Some(false), None, cx);
    }

    // A favourite let go of over the list: beside a row, or first in a category from its header.
    pub(crate) fn finish_favorite_sort(&mut self, done: Finished, cx: &mut Context<Self>) {
        let (Some(hint), Ok(moved)) = (done.hint, done.dragged.parse::<u64>()) else { return };
        let slot = match hint.target.map(|t| t.parse::<u64>()) {
            Some(Ok(target)) => Slot::Beside { target, after: hint.place == Place::After },
            Some(Err(_)) => return,
            None => match hint.list.strip_prefix("fav-group-").and_then(|p| p.parse().ok()) {
                Some(parent) => Slot::First { parent },
                None => return,
            },
        };
        self.change_favorites(move |f| _ = f.arrange(moved, slot), None, cx);
    }

    // Beside the carried channel: "Move to Work" while it's aimed beside a channel in another category.
    fn favorite_move_tag(&self) -> Option<SharedString> {
        let moved = self.favorites.channels.get(&self.favorite_board.dragged()?.parse().ok()?)?;
        let over = self.favorites.channels.get(&self.favorite_board.hint()?.target.as_deref()?.parse().ok()?)?;
        let to = self.favorites.group_of(over);
        if moved.is_category() || to == 0 || to == self.favorites.group_of(moved) {
            return None;
        }
        Some(format!("Move to {}", self.favorites.channels[&to].nickname).into())
    }

    fn carrying_favorite_channel(&self) -> bool {
        self.favorite_board.dragged().and_then(|d| self.favorites.channels.get(&d.parse().ok()?)).is_some_and(|e| !e.is_category())
    }

    // THE CHANNEL LIST

    // Uncategorised channels, then each category with its channels as one sortable item, so a carried
    // category takes its channels along.
    pub(crate) fn favorite_rows(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if self.favorites.channels.is_empty() {
            return vec![favorites_empty(cx)];
        }
        // Only a favorite's drag owns the tag.
        if self.favorite_board.dragged().is_some() {
            let tag = self.favorite_move_tag();
            self.drag_motion.set_tag(tag, cx);
        }
        let sections = self.favorites.sections();
        let category_order = sections.iter().filter_map(|(c, _)| c.map(|c| c.to_string())).collect();
        let categories = self.favorite_board.list(CATEGORY_LIST, category_order, window, cx);
        let mut rows = Vec::new();
        for (category, ids) in sections {
            let parent = category.unwrap_or(0);
            let collapsed = category.and_then(|c| self.favorites.channels.get(&c)).is_some_and(|e| e.collapsed);
            let shown: Vec<(String, AnyElement)> = ids.into_iter().filter_map(|id| Some((id.to_string(), self.favorite_row(id, parent, collapsed, cx)?))).collect();
            let list = self.favorite_board.list(group_list(parent), shown.iter().map(|(key, _)| key.clone()).collect(), window, cx);
            let channel_rows: Vec<AnyElement> = shown.into_iter().map(|(key, row)| list.item(&key, row)).collect();
            let Some(category) = category else {
                // With no uncategorised channels, a carried channel still needs somewhere to land at the top.
                let landing = channel_rows.is_empty() && self.carrying_favorite_channel();
                rows.extend(landing.then(|| Board::head::<_, FavoriteDrag, _>(div().h(px(row_height())), favorite_board, group_list(0), cx).into_any_element()));
                rows.extend(channel_rows);
                continue;
            };
            let key = category.to_string();
            let section = ui::col().gap(px(row_gap())).child(self.favorite_category_head(category, collapsed, cx)).children(channel_rows);
            let section = Board::target(section, favorite_board, CATEGORY_LIST, key.clone(), |_: &FavoriteCategoryDrag| false, cx);
            let spaced = !rows.is_empty();
            rows.push(div().when(spaced, |d| d.pt_3p5()).child(categories.item(&key, section)).into_any_element());
        }
        rows
    }

    // A category's header folds it on click and carries it (and its channels) when dragged; a channel
    // dropped on it goes first inside.
    fn favorite_category_head(&self, id: u64, collapsed: bool, cx: &mut Context<Self>) -> AnyElement {
        let name = self.favorites.channels.get(&id).map(|e| e.nickname.clone()).unwrap_or_default();
        let carry_key = format!("fav-cathead-{id}");
        let carried = self.drag_motion.row(&carry_key);
        let label = div().id(SharedString::from(format!("fav-cat-{id}"))).relative().children(self.drag_motion.spot(&carry_key));
        let label = match carried {
            RowDrag::Hole => hole(label, cx),
            _ => {
                let degrees: f32 = if collapsed { -90. } else { 0. };
                let target_ink = palette::accent_ink(cx);
                label
                    .when(carried == RowDrag::Hidden, |l| l.invisible())
                    .child(Icon::new(Glyph::ChevronDown).size(px(crate::sidebar::CARET_SIZE)).rotate(Radians(degrees.to_radians())))
                    .child(ui::truncating(format!("fav-cat-name-{id}"), name.clone()))
                    .on_click(cx.listener(move |this, _, _, cx| this.edit_favorite(id, |e| e.collapsed = !e.collapsed, cx)))
                    .drag_over::<FavoriteDrag>(move |s, _, _, _| s.text_color(target_ink))
                    .on_mouse_down(MouseButton::Right, cx.listener(move |this, e: &MouseDownEvent, _, cx| this.open_favorite_category_menu(id, e.position, cx)))
            }
        };
        let size = point(px(self.channels_width - 16.), px(CATEGORY_HEAD_HEIGHT));
        let ghost = pick_up(cx.weak_entity(), carry_key.into(), Look::Category(name.into()), size, 1.05, 0., true);
        let label = label.on_drag(FavoriteCategoryDrag, Board::lift(cx.weak_entity(), favorite_board, id.to_string(), ghost));
        let label = Board::head::<_, FavoriteDrag, _>(label, favorite_board, group_list(id), cx);
        category_head(format!("fav-cathead-{id}").into(), label, false, cx).into_any_element()
    }

    // A favourite: its nickname or name, then its server's name muted at the end, or its mention count. Folded
    // away with its category unless it's open or has news.
    fn favorite_row(&self, id: u64, parent: u64, collapsed: bool, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (channel, guild) = self.favorite_channel(id)?;
        let entry = self.favorites.channels.get(&id)?;
        let selected = self.in_favorites() && self.channel.as_ref().is_some_and(|c| c.id == channel.id);
        let guild_id = guild.map(|g| g.id.clone());
        let muted = self.guild_settings.get(guild_id.as_deref().unwrap_or("@me")).is_some_and(|s| s.channel_muted(&channel.id));
        let tally = self.mentions(&channel.id);
        let mentions = tally.total();
        let unread = self.unread(&channel.id) && !muted;
        if collapsed && !(selected || unread || mentions > 0) {
            return None;
        }
        let origin = guild.map(|g| g.name.clone()).filter(|_| mentions == 0);
        let faint = palette::faint(cx);
        let name = favorite_name(&channel, entry);
        let carry_key = format!("fav-{}", channel.id);
        let carried = self.drag_motion.row(&carry_key);
        let row = channel_row(carry_key.clone().into(), format!("fav-row-{}", channel.id).into(), RowState { selected, unread, muted, strong: false }, cx).children(self.drag_motion.spot(&carry_key));
        let row = match carried {
            RowDrag::Hole => hole(row.bg(gpui_kit::transparent_black()), cx),
            _ => row
                .when(carried == RowDrag::Hidden, |r| r.invisible())
                .child(favorite_glyph(&channel).size(ui::ICON_LG).flex_none().text_color(if selected { palette::muted(cx) } else { faint }))
                .child(ui::truncating(format!("fav-name-{}", channel.id), name.clone()).flex_1())
                .children(origin.map(|o| ui::line(o).flex_none().max_w_24().text_size(ui::TEXT_XS).font_weight(FontWeight::NORMAL).text_color(faint)))
                .children(tally.badge()),
        };
        let size = point(px(self.channels_width - 16.), px(row_height()));
        let look = Look::Channel { channel: Box::new(Channel { name, ..channel.clone() }), people: Vec::new() };
        let ghost = pick_up(cx.weak_entity(), carry_key.into(), look, size, 1.05, 0., true);
        let row = row.on_drag(FavoriteDrag, Board::lift(cx.weak_entity(), favorite_board, id.to_string(), ghost));
        let row = Board::target(row, favorite_board, group_list(parent), id.to_string(), |_: &FavoriteDrag| false, cx);
        let row = row.on_mouse_down(MouseButton::Right, cx.listener(move |this, e: &MouseDownEvent, _, cx| this.open_favorite_menu(id, e.position, cx)));
        let row = match channel.kind {
            ChannelKind::Voice => row.on_click(cx.listener(move |this, _, _, cx| this.join_voice_in(guild_id.clone(), channel.clone(), cx))),
            _ => row.on_click(cx.listener(move |this, _, window, cx| this.open_favorite(channel.clone(), guild_id.clone(), window, cx))),
        };
        Some(ui::icon_area(SharedString::from(format!("fav-icons-{id}")), row).into_any_element())
    }
}

fn favorite_board(waffle: &mut Waffle) -> &mut Board {
    &mut waffle.favorite_board
}

fn group_list(parent: u64) -> SharedString {
    format!("fav-group-{parent}").into()
}

fn favorite_name(channel: &Channel, entry: &FavoriteChannel) -> String {
    if entry.nickname.is_empty() { channel.name.clone() } else { entry.nickname.clone() }
}

fn favorite_glyph(channel: &Channel) -> Icon {
    match channel.kind {
        ChannelKind::Dm => Icon::new(Glyph::ChatRound),
        _ => channel_glyph(channel),
    }
}

fn favorites_empty(cx: &mut Context<Waffle>) -> AnyElement {
    ui::col()
        .items_center()
        .gap_2()
        .py_8()
        .px_4()
        .text_center()
        .text_size(ui::TEXT_SM)
        .text_color(palette::muted(cx))
        .child(div().text_color(palette::faint(cx)).child(Icon::new(Glyph::Star).size_8()))
        .child(div().font_weight(FontWeight::SEMIBOLD).text_color(palette::strong(cx)).child("Favorites will show up here!"))
        .child("Right-click any channel and pick Add to Favorites.")
        .into_any_element()
}
