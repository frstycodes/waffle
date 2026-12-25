// The menus of Favorites: a favourite's, a category's, the header's, and the entries other menus take from here.
use super::*;

// Not verified: how Discord mints a new favourites category's id; a snowflake for now keeps it unique.
const DISCORD_EPOCH_MS: u64 = 1_420_070_400_000;

fn new_category_id() -> u64 {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    now.saturating_sub(DISCORD_EPOCH_MS) << 22
}

impl Waffle {
    /// "Add to Favorites" in a channel, thread or DM menu: a submenu of your categories once you have some.
    pub(crate) fn favorite_add_entry(&self, channel: &Channel) -> Option<Entry> {
        let is_self = channel.recipient.as_ref().is_some_and(|u| u.id == self.my_id());
        if channel.kind == ChannelKind::Category || is_self || self.is_favorite_channel(&channel.id) {
            return None;
        }
        let id: u64 = channel.id.parse().ok()?;
        let kind = u64::from(channel.raw_type);
        let add = move |parent: u64| move |this: &mut Waffle, _: &mut Window, cx: &mut Context<Waffle>| this.add_favorite(id, kind, parent, cx);
        let categories = self.favorites.categories();
        if categories.is_empty() {
            return Some(item("Add to Favorites", add(0)).icon(Glyph::Star).entry());
        }
        let mut rows = vec![item("Favorites", add(0)).icon(Glyph::Star).entry(), Entry::Separator];
        rows.extend(categories.into_iter().map(|(category, name)| item(name, add(category)).icon(Glyph::Folder).entry()));
        Some(submenu("Add to Favorites", rows).icon(Glyph::Star).entry())
    }

    pub(crate) fn favorite_remove_entry(&self, channel: &Channel) -> Option<Entry> {
        if !self.is_favorite_channel(&channel.id) {
            return None;
        }
        let id: u64 = channel.id.parse().ok()?;
        Some(item("Remove from Favorites", move |this, _, cx| this.remove_favorite(id, cx)).danger().icon(Glyph::Star).entry())
    }

    pub(super) fn open_favorite_menu(&mut self, id: u64, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.open_live_menu(at, move |this, _| this.favorite_menu(id), cx);
    }

    // A channel's menu inside Favorites.
    fn favorite_menu(&self, id: u64) -> Vec<Entry> {
        let (Some((channel, guild)), Some(entry)) = (self.favorite_channel(id), self.favorites.channels.get(&id)) else { return Vec::new() };
        let guild_id = guild.map(|g| g.id.clone());
        let glyph = match channel.kind {
            ChannelKind::Voice => Glyph::VolumeHigh,
            ChannelKind::Dm => Glyph::ChatRound,
            _ => Glyph::Hashtag,
        };
        let mut out = vec![header(HeadLead::Tile(glyph), favorite_name(&channel, entry), guild.map(|g| SharedString::from(g.name.clone())))];

        let cid = channel.id.clone();
        let read = item("Mark As Read", move |this, _, cx| this.mark_channel_read(&cid, cx)).icon(Glyph::Checks);
        out.push(if self.unread(&channel.id) { read } else { read.disabled() }.entry());
        out.push(Entry::Separator);

        let current = entry.nickname.clone();
        out.push(item("Change Nickname", move |this, window, cx| this.rename_favorite(id, "Change Nickname", "Shown in Favorites instead of the channel's name.", &current, window, cx)).icon(Glyph::Pen).entry());
        out.push(self.favorite_move_entry(id, entry.parent_id));
        if let Some(gid) = guild_id.clone() {
            let open = channel.clone();
            out.push(item("Go to Server", move |this, window, cx| {
                this.open_guild(Some(gid.clone()), window, cx);
                this.open_channel(open.clone(), window, cx);
            })
            .icon(Glyph::Open)
            .entry());
        }
        out.push(Entry::Separator);

        out.extend(self.channel_notify_entries(&channel, guild_id.as_deref().unwrap_or("@me")).into_iter().next());
        out.push(Entry::Separator);

        out.extend(self.favorite_remove_entry(&channel));
        if self.developer_mode {
            let cid = channel.id.clone();
            out.push(Entry::Separator);
            out.push(item("Copy Channel ID", move |this, _, cx| this.copy_text(cid.clone(), cx)).icon(Glyph::Id).entry());
        }
        out
    }

    fn favorite_move_entry(&self, id: u64, parent_id: u64) -> Entry {
        let move_to = move |parent: u64| move |this: &mut Waffle, _: &mut Window, cx: &mut Context<Waffle>| this.edit_favorite(id, move |e| e.parent_id = parent, cx);
        let none = item("No Category", move_to(0)).icon(Glyph::Minus);
        let mut rows = vec![if parent_id == 0 { none.disabled() } else { none }.entry(), Entry::Separator];
        rows.extend(self.favorites.categories().into_iter().map(|(category, name)| {
            let row = item(name, move_to(category)).icon(Glyph::Folder);
            if parent_id == category { row.disabled() } else { row }.entry()
        }));
        submenu("Move to...", rows).icon(Glyph::MoveTo).entry()
    }

    pub(super) fn open_favorite_category_menu(&mut self, id: u64, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.open_live_menu(at, move |this, _| this.favorite_category_menu(id), cx);
    }

    fn favorite_category_menu(&self, id: u64) -> Vec<Entry> {
        let Some(entry) = self.favorites.channels.get(&id) else { return Vec::new() };
        let current = entry.nickname.clone();
        let children: Vec<String> = self.favorites.channels.iter().filter(|(_, e)| !e.is_category() && self.favorites.group_of(e) == id).map(|(id, _)| id.to_string()).filter(|c| self.unread(c)).collect();
        let quiet = children.is_empty();
        let read = item("Mark As Read", move |this, _, cx| {
            for channel in &children {
                this.mark_channel_read(channel, cx);
            }
        })
        .icon(Glyph::Checks);
        let order = self.favorites.ordered_categories();
        let place = order.iter().position(|c| *c == id);
        let step = |label: &'static str, to: Option<u64>, before: bool| {
            let row = item(label, move |this, _, cx| {
                let Some(target) = to else { return };
                this.change_favorites(move |f| _ = f.arrange(id, Slot::Beside { target, after: !before }), None, cx);
            });
            if to.is_none() { row.disabled() } else { row }.entry()
        };
        let first = order.first().copied().filter(|_| place != Some(0));
        let last = order.last().copied().filter(|_| place.is_some_and(|p| p + 1 < order.len()));
        let mut out = vec![
            if quiet { read.disabled() } else { read }.entry(),
            Entry::Separator,
            item("Add to Category", move |this, window, cx| this.open_favorite_picker(id, window, cx)).icon(Glyph::Plus).entry(),
            item("Rename Category", move |this, window, cx| this.rename_favorite(id, "Rename Category", "Category name", &current, window, cx)).icon(Glyph::Pen).entry(),
            submenu("Move to...", vec![step("First in List", first, true), step("Last in List", last, false)]).icon(Glyph::ArrowUp).entry(),
            Entry::Separator,
            item("Remove Category", move |this, _, cx| {
                this.confirm("Remove Category", "Its channels will be uncategorized.", "Remove Category", move |this, _, cx| this.remove_favorite(id, cx), cx);
            })
            .hint("Channels will be uncategorized")
            .danger()
            .icon(Glyph::Trash)
            .entry(),
        ];
        if self.developer_mode {
            out.push(Entry::Separator);
            out.push(item("Copy Category ID", move |this, _, cx| this.copy_text(id.to_string(), cx)).icon(Glyph::Id).entry());
        }
        out
    }

    /// Right-clicking the empty part of the list.
    pub(crate) fn open_favorites_list_menu(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.open_live_menu(at, |_, _| {
            vec![
                item("Add to Favorites", |this, window, cx| this.open_favorite_picker(0, window, cx)).icon(Glyph::Plus).entry(),
                item("Create Category", |this, window, cx| this.create_favorite_category(window, cx)).icon(Glyph::FolderPlus).entry(),
            ]
        }, cx);
    }

    /// The Favorites header's dropdown.
    pub(crate) fn open_favorites_menu(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.open_live_menu(at, |this, _| {
            let mut out = vec![
                item("Add to Favorites", |this, window, cx| this.open_favorite_picker(0, window, cx)).icon(Glyph::Plus).entry(),
                item("Create Category", |this, window, cx| this.create_favorite_category(window, cx)).icon(Glyph::FolderPlus).entry(),
                Entry::Separator,
                item("Hide Favorites", |this, _, cx| this.hide_favorites(cx)).danger().icon(Glyph::EyeSlash).entry(),
            ];
            if this.developer_mode {
                out.push(item("Reset Favorites", |this, _, cx| this.ask_reset_favorites(cx)).danger().icon(Glyph::Trash).entry());
            }
            out
        }, cx);
    }

    fn ask_reset_favorites(&mut self, cx: &mut Context<Self>) {
        self.confirm("Reset Favorites", "Empties Favorites and restores its first-run state.", "Reset Favorites", |this, _, cx| this.reset_favorites(cx), cx);
    }

    fn create_favorite_category(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.prompt("Create Category", "Category name", "", "Create", |this, name, _, cx| {
            let name = name.trim();
            if name.is_empty() {
                return;
            }
            let name = name.to_owned();
            this.change_favorites(move |f| _ = f.add_category(&name, new_category_id()), None, cx);
        }, window, cx);
    }

    fn rename_favorite(&mut self, id: u64, title: &'static str, body: &'static str, current: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.prompt(title, body, current, "Save", move |this, name, _, cx| this.edit_favorite(id, move |e| e.nickname = name.trim().to_owned(), cx), window, cx);
    }
}
