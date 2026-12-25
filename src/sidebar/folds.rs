// Which categories you've folded away, kept in your server settings so they stay folded after a restart and on your
// other devices, and which rail folders are open, kept on this device.
use std::{collections::HashSet, time::Duration};

use gpui_kit::{Context, Task};
use serde_json::{Map, Value, json};

use crate::{
    Waffle,
    discord::{ChannelKind, ChannelSettings, Guild, GuildSettings, Method},
};

// Folding is often several clicks in a row; they go out as one request.
const SAVE_AFTER: Duration = Duration::from_secs(5);
// Rail folders remembered as open, across every account used here.
const FOLDERS_KEPT: usize = 200;

// The save waiting to go out.
#[derive(Default)]
pub(crate) struct FoldSave(Option<Task<()>>);

impl Waffle {
    /// Call after changing `folded`.
    pub(crate) fn folds_changed(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        self.fold_save = FoldSave(Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SAVE_AFTER).await;
            let Ok(changes) = this.update(cx, |this, _| fold_changes(&this.guilds, &this.folded, |g| this.guild_settings.get(g))) else { return };
            let sent = match changes.is_empty() {
                true => Ok(Value::Null),
                false => client.call(Method::PATCH, "/users/@me/guilds/settings".into(), Some(json!({ "guilds": changes }))).await,
            };
            this.update(cx, |this, cx| {
                this.fold_save = FoldSave::default();
                match sent {
                    Ok(_) => this.keep_folds(&changes),
                    // They stay folded here, and go out again with the next change.
                    Err(error) => this.show_toast(format!("Couldn't save your collapsed categories: {error}"), cx),
                }
            })
            .ok();
        })));
    }

    fn keep_folds(&mut self, changes: &Map<String, Value>) {
        for (guild, change) in changes {
            let settings = self.guild_settings.entry(guild.clone()).or_default();
            for (id, change) in change["channel_overrides"].as_object().into_iter().flatten() {
                let channel = settings.channels.entry(id.clone()).or_insert_with(|| ChannelSettings { notifications: 3, ..Default::default() });
                channel.collapsed = change["collapsed"].as_bool().unwrap_or(false);
            }
        }
    }

    /// Your settings for a server (or, None, for all of them) came in: its categories fold as they say, unless a fold
    /// made here is still on its way out.
    pub(crate) fn folds_from_settings(&mut self, guild: Option<&str>) {
        if self.fold_save.0.is_some() {
            return;
        }
        let settings = self.guild_settings.iter().filter(|(id, _)| guild.is_none_or(|g| g == *id));
        for (id, channel) in settings.flat_map(|(_, s)| &s.channels) {
            match channel.collapsed {
                true => _ = self.folded.insert(id.clone()),
                false => _ = self.folded.remove(id),
            }
        }
    }

    /// Call after changing `open_folders`.
    pub(crate) fn open_folders_changed(&mut self, cx: &mut Context<Self>) {
        let mut open: Vec<String> = self.open_folders.iter().take(FOLDERS_KEPT).cloned().collect();
        open.sort_unstable();
        if self.prefs.open_folders != open {
            self.update_prefs(cx, |p| p.open_folders = open);
        }
    }
}

// Every category folded or opened here since your settings last said, by server, as the request's body wants them.
fn fold_changes<'a>(guilds: &[Guild], folded: &HashSet<String>, settings: impl Fn(&str) -> Option<&'a GuildSettings>) -> Map<String, Value> {
    let mut out = Map::new();
    for guild in guilds {
        let saved = settings(&guild.id);
        let categories = guild.channels.iter().filter(|c| c.kind == ChannelKind::Category);
        let changed: Map<String, Value> = categories
            .filter(|c| saved.and_then(|s| s.channels.get(&c.id)).is_some_and(|s| s.collapsed) != folded.contains(&c.id))
            .map(|c| (c.id.clone(), json!({ "collapsed": folded.contains(&c.id) })))
            .collect();
        if !changed.is_empty() {
            out.insert(guild.id.clone(), json!({ "channel_overrides": changed }));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_changed_is_sent() {
        let category = |id: &str| crate::discord::parse_channel(&json!({ "id": id, "type": 4, "name": id }), "1").expect("a channel");
        let guild = |id: &str, categories: &[&str]| Guild { id: id.into(), channels: categories.iter().map(|c| category(c)).collect(), ..Default::default() };
        let guilds = [guild("1", &["a", "b", "c"]), guild("2", &["d"])];
        let mut settings = GuildSettings::default();
        for id in ["a", "b"] {
            settings.channels.insert(id.into(), ChannelSettings { collapsed: true, ..Default::default() });
        }
        let folded = HashSet::from(["a".to_owned(), "c".to_owned()]);
        let sent = fold_changes(&guilds, &folded, |g| (g == "1").then_some(&settings));
        assert_eq!(Value::Object(sent), json!({ "1": { "channel_overrides": { "b": { "collapsed": false }, "c": { "collapsed": true } } } }));
    }
}
