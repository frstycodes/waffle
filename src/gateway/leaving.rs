//! What's open going away under us: a channel or thread deleted or hidden from us, a server left or down.
use crate::*;

impl Waffle {
    /// Leaves the open channel, and closes the thread beside it, when `deleted` took it or we can't see it any more.
    pub(super) fn leave_lost(&mut self, guild_id: &str, deleted: Option<&str>, cx: &mut Context<Self>) {
        let me = self.my_id().to_owned();
        let Some(guild) = self.guilds.iter().find(|g| g.id == guild_id) else { return };
        let here = self.guild_id.as_deref() == Some(guild_id);
        let gone = |channel: &Channel| lost(guild, &me, channel, here, deleted);
        let pane = matches!(&self.right_panel, RightPanel::Thread(pane) if gone(&pane.thread));
        let next = self.channel.as_ref().filter(|c| gone(c)).map(|open| {
            let parent = open.parent_id.as_deref().filter(|_| open.thread.is_some());
            // lint-allow(per-item-permission): the one channel a thread sat in, looked up by id
            parent.and_then(|id| guild.channels.iter().find(|c| c.id == id)).filter(|c| guild.can_view(&me, c)).cloned()
        });
        if pane {
            self.right_panel = RightPanel::Members;
        }
        if let Some(parent) = next {
            self.open_instead(guild_id.to_owned(), parent, cx);
        }
    }

    // The parent of a lost thread, else the server's first channel.
    fn open_instead(&mut self, guild_id: String, parent: Option<Channel>, cx: &mut Context<Self>) {
        self.call_view &= self.call.is_some();
        self.last_channel.remove(&Some(guild_id.clone()));
        self.channel = None;
        let (this, main) = (cx.weak_entity(), self.main_window);
        // The main window's root is this view, so it can only be borrowed once this update ends.
        cx.defer(move |cx| {
            main.update(cx, |_, window, cx| {
                this.update(cx, |this, cx| match parent {
                    // Unless something else opened meanwhile.
                    _ if this.channel.is_some() || this.guild_id.as_ref() != Some(&guild_id) => {}
                    Some(parent) => this.open_channel(parent, window, cx),
                    None => this.open_guild(Some(guild_id), window, cx),
                })
            })
            .ok();
        });
    }

    pub(crate) fn guild_removed(&mut self, id: &str, cx: &mut Context<Self>) {
        // Left while Discord couldn't reach it, the server is the one put aside then.
        let out = self.notices.outages.remove(id).flatten();
        if let Some(guild) = out.as_ref().or_else(|| self.guilds.iter().find(|g| g.id == id)) {
            forget_reads(&mut self.read_states, guild);
        }
        self.guilds.retain(|g| g.id != id);
        self.join.requests.drop_server(id);
        self.history.forget(id);
        self.leave_guild_view(id, cx);
    }

    /// Discord can't reach the server: it steps out of the rail until its GUILD_CREATE, its unread marks, drafts and
    /// folder kept.
    pub(super) fn guild_outage(&mut self, id: String, cx: &mut Context<Self>) {
        let open = self.guild_id.as_ref() == Some(&id);
        let guild = self.guilds.iter().position(|g| g.id == id).map(|at| self.guilds.remove(at));
        self.leave_guild_view(&id, cx);
        self.notices.outages.insert(id.clone(), guild);
        // Its place stays open, waiting, and it comes back by itself.
        if open {
            self.show_no_channel(Some(id), cx);
        }
    }

    // The windows and dialogs over a server go with it.
    fn leave_guild_view(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.server_settings.as_ref().is_some_and(|s| s.guild_id == id) {
            self.close_server_settings(true, cx);
        }
        if self.channel_settings.as_ref().is_some_and(|s| s.guild_id == id) {
            self.close_channel_settings(true, cx);
        }
        if self.invite.as_ref().is_some_and(|i| i.guild_id == id) {
            self.invite = None;
        }
        if self.guild_id.as_deref() == Some(id) {
            self.menu = None;
            self.dialog = None;
            self.admin_dialog = None;
            self.right_panel = RightPanel::Members;
            self.show_no_channel(None, cx);
        }
    }
}

// A server left for good takes its unread marks along: its mentions would go on counting with nowhere to read them.
fn forget_reads(read: &mut HashMap<String, ReadState>, guild: &Guild) {
    for channel in guild.channels.iter().chain(&guild.threads) {
        read.remove(&channel.id);
    }
}

// `here`: the channel is one of `guild`'s, so its permissions are the ones to ask.
fn lost(guild: &Guild, me: &str, channel: &Channel, here: bool, deleted: Option<&str>) -> bool {
    let taken = deleted.is_some_and(|id| channel.id == id || (channel.thread.is_some() && channel.parent_id.as_deref() == Some(id)));
    // lint-allow(per-item-permission): asked of the open channel and the thread beside it, not of a list
    taken || (here && !guild.can_view(me, channel))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::discord::{Overwrite, Role, VIEW_CHANNEL, parse_channel, parse_thread};

    #[test]
    fn leaving_a_server_forgets_only_its_own_unread_marks() {
        let channel = |id: &str| parse_channel(&serde_json::json!({ "id": id, "type": 0 }), "g").expect("a channel");
        let thread = parse_thread(&serde_json::json!({ "id": "2", "type": 11, "parent_id": "1", "thread_metadata": {} }), "g").expect("a thread");
        let guild = Guild { id: "g".into(), channels: vec![channel("1")], threads: vec![thread], ..Default::default() };
        let mut read: HashMap<String, ReadState> = ["1", "2", "9"].map(|id| (id.to_owned(), ReadState::default())).into();
        forget_reads(&mut read, &guild);
        assert_eq!(read.keys().collect::<Vec<_>>(), ["9"]);
    }

    #[test]
    fn a_channel_is_lost_when_deleted_or_hidden() {
        let everyone = Role { id: "g".into(), permissions: VIEW_CHANNEL, ..Default::default() };
        let channel = parse_channel(&serde_json::json!({ "id": "1", "type": 0 }), "g").expect("a channel");
        let thread = parse_thread(&serde_json::json!({ "id": "2", "type": 11, "parent_id": "1", "thread_metadata": {} }), "g").expect("a thread");
        let mut guild = Guild { id: "g".into(), roles: vec![everyone], channels: vec![channel.clone()], ..Default::default() };
        assert!(!lost(&guild, "me", &channel, true, Some("9")));
        assert!(lost(&guild, "me", &channel, true, Some("1")));
        assert!(lost(&guild, "me", &thread, true, Some("1")), "a thread goes with its channel");
        assert!(!lost(&guild, "me", &thread, true, None));
        guild.channels[0].overwrites = vec![Overwrite { id: "g".into(), allow: 0, deny: VIEW_CHANNEL, member: false }];
        assert!(lost(&guild, "me", &guild.channels[0].clone(), true, None));
        assert!(lost(&guild, "me", &thread, true, None), "and is hidden with it");
        assert!(!lost(&guild, "me", &guild.channels[0].clone(), false, None), "another server's roles say nothing about it");
    }
}
