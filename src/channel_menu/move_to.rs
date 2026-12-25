//! "Move to..." in the channel, category, server and folder menus: into another category or folder, or to either end
//! of the list it's in.
use super::*;
use crate::{drag::ChannelDrag, sortable::Place};

type Act = Box<dyn Fn(&mut Waffle, &mut Context<Waffle>)>;

// First and last of a list, each off at its own end. `shown` counts the list's items, `at` is where ours sits.
fn ends(list: &str, at: usize, shown: usize, first: Act, last: Act) -> [Entry; 2] {
    let first = item(format!("First in {list}"), move |this, _, cx| first(this, cx)).icon(Glyph::ArrowLineUp);
    let last = item(format!("Last in {list}"), move |this, _, cx| last(this, cx)).icon(Glyph::ArrowLineDown);
    [if at == 0 { first.disabled() } else { first }.entry(), if at + 1 >= shown { last.disabled() } else { last }.entry()]
}

impl Waffle {
    // None for a category that is the only one.
    pub(super) fn move_channel_entry(&self, channel: &Channel, guild_id: &str) -> Option<Entry> {
        let guild = self.guilds.iter().find(|g| g.id == guild_id)?;
        let is_category = channel.kind == ChannelKind::Category;
        let siblings = siblings(&guild.channels, channel);
        let at = siblings.iter().position(|c| c.id == channel.id).unwrap_or(0);
        let to = |target: Option<&&Channel>, place: Place| -> Act {
            let (target, drag) = (target.map(|c| (**c).clone()), ChannelDrag { channel_id: channel.id.clone(), guild_id: guild_id.to_owned() });
            Box::new(move |this, cx| {
                if let Some(target) = &target {
                    this.drop_channel(&drag, target, place, cx);
                }
            })
        };
        let list = if channel.parent_id.is_some() { "Category" } else { "List" };
        let ends = ends(list, at, siblings.len(), to(siblings.first(), Place::Before), to(siblings.last(), Place::After));
        let mut rows = Vec::new();
        if is_category {
            if siblings.len() < 2 {
                return None;
            }
        } else {
            rows.push(submenu("Category", self.category_rows(channel, guild)).icon(Glyph::Folder).entry());
            rows.push(Entry::Separator);
        }
        rows.extend(ends);
        Some(submenu("Move to...", rows).icon(Glyph::MoveTo).entry())
    }

    fn category_rows(&self, channel: &Channel, guild: &crate::discord::Guild) -> Vec<Entry> {
        let row = |label: String, glyph: Glyph, parent: Option<String>| {
            let (id, here) = (channel.id.clone(), channel.parent_id == parent);
            let row = item(label, move |this, _, cx| {
                let next = parent.clone();
                this.channel_optimistic(&id, Method::PATCH, json!({ "parent_id": parent }), move |c| c.parent_id = next.clone(), cx)
            })
            .icon(glyph);
            if here { row.disabled() } else { row }.entry()
        };
        let categories = guild.channels.iter().filter(|c| c.kind == ChannelKind::Category).map(|c| row(c.name.clone(), Glyph::Folder, Some(c.id.clone())));
        [row("No Category".to_owned(), Glyph::Minus, None), Entry::Separator].into_iter().chain(categories).collect()
    }

    // Shown once there's somewhere to go: a folder, or another server beside it.
    pub(super) fn move_server_entry(&self, guild_id: &str) -> Option<Entry> {
        let folders: Vec<_> = self.folders.iter().filter(|f| !f.id.is_empty() && f.id != "0").collect();
        let home = folders.iter().find(|f| f.guild_ids.iter().any(|g| g == guild_id));
        let (keys, list): (Vec<String>, _) = match home {
            Some(folder) => (folder.guild_ids.iter().filter(|g| self.guilds.iter().any(|x| x.id == **g)).cloned().collect(), "Folder"),
            None => (self.rail_keys(), "List"),
        };
        if folders.is_empty() && keys.len() < 2 {
            return None;
        }
        let mut rows = Vec::new();
        if !folders.is_empty() {
            let (gid, out_of) = (guild_id.to_owned(), home.map(|f| format!("folder-{}", f.id)));
            let none = item("No Folder", move |this, _, cx| {
                if let Some(folder) = &out_of {
                    this.drop_on_rail(&gid, folder, Place::After, cx);
                }
            })
            .icon(Glyph::Minus);
            let into = folders.iter().map(|f| {
                let (gid, target) = (guild_id.to_owned(), format!("folder-{}", f.id));
                let row = item(f.name.clone().unwrap_or_else(|| "Folder".into()), move |this, _, cx| this.drop_on_rail(&gid, &target, Place::Into, cx)).icon(Glyph::Folder);
                if home.is_some_and(|h| h.id == f.id) { row.disabled() } else { row }.entry()
            });
            let folder_rows = [if home.is_none() { none.disabled() } else { none }.entry()].into_iter().chain(into).collect();
            rows.push(submenu("Folder", folder_rows).icon(Glyph::Folder).entry());
            rows.push(Entry::Separator);
        }
        rows.extend(self.rail_ends(list, guild_id, keys));
        Some(submenu("Move to...", rows).icon(Glyph::MoveTo).entry())
    }

    // None when the folder is all there is on the rail.
    pub(super) fn move_folder_entry(&self, folder_id: &str) -> Option<Entry> {
        let keys = self.rail_keys();
        (keys.len() > 1).then(|| submenu("Move to...", self.rail_ends("List", &format!("folder-{folder_id}"), keys).into()).icon(Glyph::MoveTo).entry())
    }

    fn rail_keys(&self) -> Vec<String> {
        self.rail_entries().iter().map(|e| rail_key(e, &self.guilds)).collect()
    }

    fn rail_ends(&self, list: &str, moved: &str, keys: Vec<String>) -> [Entry; 2] {
        let at = keys.iter().position(|k| k == moved).unwrap_or(0);
        let to = |target: Option<&String>, place: Place| -> Act {
            let (moved, target) = (moved.to_owned(), target.cloned());
            Box::new(move |this, cx| {
                if let Some(target) = &target {
                    this.drop_on_rail(&moved, target, place, cx);
                }
            })
        };
        ends(list, at, keys.len(), to(keys.first(), Place::Before), to(keys.last(), Place::After))
    }
}

// The channels ours is listed among, in order: the category's own, text apart from voice as the list keeps them.
fn siblings<'a>(channels: &'a [Channel], channel: &Channel) -> Vec<&'a Channel> {
    let group = |c: &Channel| (c.kind == ChannelKind::Category, c.kind == ChannelKind::Voice);
    let mut out: Vec<&Channel> = channels.iter().filter(|c| c.parent_id == channel.parent_id && group(c) == group(channel)).collect();
    out.sort_by_key(|c| c.position);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn channel(id: &str, kind: u8, parent: Option<&str>, position: i64) -> Channel {
        crate::discord::parse_channel(&json!({ "id": id, "type": kind, "parent_id": parent, "position": position }), "g").expect("a channel")
    }

    #[test]
    fn siblings_are_the_categorys_own_kind_in_order() {
        let channels = [channel("c", 4, None, 0), channel("b", 0, Some("c"), 2), channel("a", 5, Some("c"), 1), channel("v", 2, Some("c"), 0), channel("loose", 0, None, 0)];
        let ids = |of: &Channel| siblings(&channels, of).iter().map(|c| c.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(&channels[1]), ["a", "b"]);
        assert_eq!(ids(&channels[3]), ["v"]);
        assert_eq!(ids(&channels[0]), ["c"]);
        assert_eq!(ids(&channels[4]), ["loose"]);
    }
}
