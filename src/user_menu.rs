// Discord's user context menus, built item-for-item from its own menu code (docs/discord-menus-user-
// message.md, read from Discord web 2026-11-14). Each item carries Discord's show-condition; items
// for features Waffle doesn't have (activities, apps, E2EE codes) are left out.
use gpui_kit::{Context, Pixels, Point, Window};
use crate::discord::Method;
use serde_json::json;

use crate::{
    Waffle,
    discord::{ChannelKind, Guild, OnStage, Relation, User, VoiceState, channel_flag, perm},
    stage::STAGE,
    icons::Glyph,
    menu::{Entry, HeadLead, header, item, slider_scaled, submenu},
};

pub(crate) mod game_friends;
mod overflow;
mod person;
pub(crate) mod relations;

// Where the menu was opened, which decides Discord's variant and its flags.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Surface {
    // Server chat: author name or avatar, member list (`chat`).
    ServerChat,
    // Server voice row or call tile (`media`).
    ServerVoice,
    // A 1:1 DM: the DM list row or a DM author.
    Dm,
    // The open group DM: its member list or an author in it.
    Group,
    // No channel: the Friends list.
    Generic,
}

pub(crate) use crate::moderation::TIMEOUTS;

impl Waffle {
    pub(crate) fn open_user_menu(&mut self, user: User, guild_id: Option<String>, surface: Surface, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.want_menu_commands(cx);
        // A member we haven't met has no roles here yet, so nothing says whether we may act on them.
        if !user.webhook
            && let (Some(guild), Some(client)) = (guild_id.as_deref().filter(|_| matches!(surface, Surface::ServerChat | Surface::ServerVoice)), &self.client)
            && !self.members.read(cx).roles.get(guild).is_some_and(|r| r.contains_key(&user.id))
        {
            client.request_members(guild, vec![user.id.clone()]);
        }
        self.open_live_menu(at, move |this, cx| this.user_menu(&user, guild_id.as_deref(), surface, cx), cx);
    }

    // Discord's DM row menu: read state, the DM user's items, then Close DM and the channel's ID.
    pub(crate) fn open_dm_menu(&mut self, channel: crate::discord::Channel, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.open_live_menu(at, move |this, cx| this.dm_menu(&channel, cx), cx);
    }

    fn dm_menu(&self, channel: &crate::discord::Channel, cx: &gpui_kit::App) -> Vec<Entry> {
        let mut entries = Vec::new();
        let unread = self.unread(&channel.id);
        let id = channel.id.clone();
        let last = self.feeds.get(&channel.id).and_then(|f| f.messages.iter().rev().find(|m| m.author.id != self.my_id())).cloned();
        entries.push(match last {
            _ if unread => item("Mark As Read", move |this, _, cx| this.mark_channel_read(&id, cx)).icon(Glyph::Checks).entry(),
            Some(last) => item("Mark Unread", move |this, _, cx| this.mark_unread(&last, cx)).icon(Glyph::ChatRound).entry(),
            None => item("Mark As Read", |_, _, _| {}).icon(Glyph::Checks).disabled().entry(),
        });
        entries.push(Entry::Separator);
        entries.push(self.pin_dm_entry(&channel.id));
        entries.extend(self.favorite_add_entry(channel));
        entries.push(Entry::Separator);
        let id = channel.id.clone();
        if channel.raw_type == 3 {
            let edit = id.clone();
            entries.push(item("Edit Group", move |this, window, cx| this.open_edit_group(edit.clone(), window, cx)).icon(Glyph::Pen).entry());
            if self.group_owner_is_me(channel) {
                let invites = id.clone();
                entries.push(item("Invites", move |this, _, cx| this.open_group_invites(invites.clone(), cx)).icon(Glyph::Link).entry());
            }
            entries.push(Entry::Separator);
            entries.push(item("Leave Group", move |this, _, cx| this.ask_leave_group(id.clone(), cx)).danger().icon(Glyph::DoorExit).entry());
        } else if let Some(user) = channel.recipient.clone() {
            let close = item("Close DM", move |this, _, cx| this.close_dm(&id, cx)).icon(Glyph::X).entry();
            entries.extend(self.person_menu(&user, None, Surface::Dm, Some(close), cx).into_iter().filter(|e| !e.is_copy_id()));
        }
        entries.push(Entry::Separator);
        entries.push(self.dm_mute_entry(channel));
        entries.push(Entry::Separator);
        entries.extend(self.favorite_remove_entry(channel));
        entries.push(Entry::Separator);
        if self.developer_mode {
            if let Some(user) = &channel.recipient {
                let uid = user.id.clone();
                entries.push(item("Copy User ID", move |this, _, cx| this.copy_text(uid.clone(), cx)).icon(Glyph::Id).entry());
            }
            let cid = channel.id.clone();
            entries.push(item("Copy Channel ID", move |this, _, cx| this.copy_text(cid.clone(), cx)).icon(Glyph::Id).entry());
        }
        entries
    }

    // Discord's MuteChannel for a DM ("Mute @name") or group ("Mute Conversation"), kept under "@me".
    fn dm_mute_entry(&self, channel: &crate::discord::Channel) -> Entry {
        let settings = self.settings_for("@me");
        let end = settings.channels.get(&channel.id).and_then(|o| o.mute_end.clone());
        let (mute, unmute) = match &channel.recipient {
            Some(user) if channel.raw_type != 3 => (format!("Mute @{}", self.friend_name(user)), format!("Unmute @{}", self.friend_name(user))),
            _ => ("Mute Conversation".to_owned(), "Unmute Conversation".to_owned()),
        };
        let cid = channel.id.clone();
        self.mute_entry(&mute, &unmute, settings.channel_muted(&channel.id), end.as_deref(), move |this, mut body, cx| {
            body["channel_id"] = json!(cid);
            this.patch_channel_override("@me".into(), &cid, body, cx);
        })
    }

    // Muted until turned back on, or not at all: the one button over a bot's DM.
    pub(crate) fn toggle_dm_mute(&mut self, channel: &crate::discord::Channel, cx: &mut Context<Self>) {
        let muted = self.settings_for("@me").channel_muted(&channel.id);
        self.patch_channel_override("@me".into(), &channel.id, json!({ "muted": !muted, "mute_config": null, "channel_id": channel.id }), cx);
        if let Some(user) = &channel.recipient {
            self.show_toast(format!("{} {}", self.friend_name(user), if muted { "unmuted" } else { "muted" }), cx);
        }
    }

    // Discord's pin-dm, for DMs and group DMs: the DM override's FAVORITED bit under "@me".
    fn pin_dm_entry(&self, channel_id: &str) -> Entry {
        let flags = self.guild_settings.get("@me").map_or(0, |s| s.channel_flags(channel_id));
        let pinned = flags & channel_flag::FAVORITED != 0;
        let id = channel_id.to_owned();
        let next = flags ^ channel_flag::FAVORITED;
        item(if pinned { "Unpin" } else { "Pin" }, move |this, _, cx| this.set_channel_flags("@me".into(), &id, next, cx)).icon(if pinned { Glyph::PinSlash } else { Glyph::Pin }).entry()
    }

    // Closes a DM (Discord's DELETE on the channel only hides it from the list for us).
    pub(crate) fn close_dm(&mut self, channel_id: &str, cx: &mut Context<Self>) {
        let id = channel_id.to_owned();
        let Some(at) = self.dms.iter().position(|d| d.id == id) else { return };
        let dm = self.dms.remove(at);
        if self.channel.as_ref().is_some_and(|c| c.id == id) {
            self.open_home(cx);
        }
        self.redraw(crate::part::Column::Nav, cx);
        let Some(client) = self.client.clone() else { return };
        cx.spawn(async move |this, cx| {
            let Err(error) = client.call(Method::DELETE, format!("/channels/{id}"), None).await else { return };
            this.update(cx, |this, cx| {
                this.put_dm_back(dm, at, cx);
                this.show_failure(error, cx);
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): one request, ended by its answer, holding a WeakEntity
    }

    // A DM or group that Discord wouldn't let go returns to its place in the list.
    pub(crate) fn put_dm_back(&mut self, dm: crate::discord::Channel, at: usize, cx: &mut Context<Self>) {
        if !self.dms.iter().any(|d| d.id == dm.id) {
            self.dms.insert(at.min(self.dms.len()), dm);
        }
        self.redraw(crate::part::Column::Nav, cx);
    }

    // An author's name or avatar in chat: the server menu in a server, the DM menu in a DM.
    pub(crate) fn open_author_menu(&mut self, user: User, at: Point<Pixels>, cx: &mut Context<Self>) {
        let surface = if self.guild_id.is_some() {
            Surface::ServerChat
        } else if self.open_group().is_some() {
            Surface::Group
        } else {
            Surface::Dm
        };
        let guild_id = self.guild_id.clone();
        self.open_user_menu(user, guild_id, surface, at, cx);
    }

    pub(crate) fn relation(&self, user_id: &str) -> Option<Relation> {
        self.relationships.iter().find(|r| r.user.id == user_id).map(|r| r.kind)
    }

    // Discord's canManageUser: the permission, and my highest role above theirs (or I own the server). Not while
    // their roles are unknown.
    pub(crate) fn can_manage(&self, guild_id: &str, target: &str, bit: u64, cx: &gpui_kit::App) -> bool {
        let (Some(guild), Some(me)) = (self.guilds.iter().find(|g| g.id == guild_id), self.me.as_ref()) else { return false };
        if !guild.can(&me.id, bit) || guild.owner_id.as_deref() == Some(target) {
            return false;
        }
        let Some(roles) = self.members.read(cx).roles.get(guild_id).and_then(|r| r.get(target)) else { return false };
        let theirs = guild.roles.iter().filter(|r| roles.contains(&r.id)).map(|r| r.position).max().unwrap_or(0);
        guild.top_position(&me.id) > theirs
    }

    // On a stage: a moderator moves others between audience and speakers; anyone on stage can step down,
    // and a moderator in the audience can step up.
    fn stage_items(&self, guild: &Guild, state: &VoiceState, is_me: bool, me: &str) -> Option<Entry> {
        let channel = guild.channel(state.channel_id.as_deref()?).filter(|c| c.raw_type == STAGE)?;
        let moderator = crate::stage_floor::Powers::of(guild, me, channel).seat;
        let speaker = state.on_stage() == OnStage::Speaker;
        let (gid, cid, uid) = (guild.id.clone(), channel.id.clone(), state.user_id.clone());
        let row = match (is_me, speaker) {
            (true, true) => item("Leave the Stage", move |this, _, cx| this.leave_the_stage(&gid, &cid, cx)).icon(Glyph::ArrowDown),
            (true, false) if moderator => item("Speak on Stage", move |this, _, cx| this.set_my_suppress(&gid, &cid, false, false, cx)).icon(Glyph::Stage),
            (false, true) if moderator => item("Move to Audience", move |this, _, cx| this.move_to_audience(&gid, &cid, &uid, cx)).icon(Glyph::ArrowDown),
            (false, false) if moderator => item("Invite to Speak", move |this, _, cx| this.invite_to_speak(&gid, &cid, &uid, cx)).icon(Glyph::Hand),
            _ => return None,
        };
        Some(row.entry())
    }

    pub(crate) fn user_menu(&self, user: &User, guild_id: Option<&str>, surface: Surface, cx: &gpui_kit::App) -> Vec<Entry> {
        self.person_menu(user, guild_id, surface, None, cx)
    }

    // `close` ends the first group: a DM row's Close DM.
    fn person_menu(&self, user: &User, guild_id: Option<&str>, surface: Surface, close: Option<Entry>, cx: &gpui_kit::App) -> Vec<Entry> {
        let Some(me) = self.me.clone() else { return Vec::new() };
        let target = user.id.clone();
        let is_me = target == me.id;
        let media = surface == Surface::ServerVoice;
        let in_server = matches!(surface, Surface::ServerChat | Surface::ServerVoice);
        let guild = guild_id.filter(|_| in_server).and_then(|id| self.guilds.iter().find(|g| g.id == id));
        let relation = self.relation(&target);
        let (friend, blocked) = (relation == Some(Relation::Friend), relation == Some(Relation::Blocked));
        let name = if guild.is_some() { user.name.clone() } else { self.friend_name(user).to_owned() };
        let mut out: Vec<Entry> = vec![self.user_header(user, guild, cx)];
        // A deleted account's profile, DM and friendship are gone, and a webhook never had them.
        if user.username.starts_with("deleted_user_") || user.webhook {
            out.extend(self.developer_mode.then(|| copy_id_entry(&target)));
            return out;
        }

        // On a stage, what a moderator does with them comes first.
        let voice = guild.and_then(|g| g.voice_states.iter().find(|v| v.user_id == target).map(|v| (g, v.clone())));
        if let Some((guild, state)) = &voice {
            out.extend(self.stage_items(guild, state, is_me, &me.id));
            out.push(Entry::Separator);
        }

        // G2: profile and social.
        let profile_user = user.clone();
        out.push(item("Profile", move |this, _, cx| this.open_full_profile(profile_user.clone(), crate::profile::FullTab::Activity, cx)).icon(Glyph::UserCircle).entry());
        // A DM's own row in the list is about the conversation, not a chat you are writing in.
        let writable = matches!(surface, Surface::ServerChat | Surface::Group) || surface == Surface::Dm && close.is_none() && self.channel.as_ref().is_some_and(|c| c.recipient.as_ref().is_some_and(|r| r.id == target || is_me));
        if writable && self.channel.as_ref().is_some_and(|c| self.can_write_in(c)) {
            let mention = user.clone();
            out.push(item("Mention", move |this, window, cx| this.mention_user(&mention, window, cx)).icon(Glyph::At).entry());
        }
        if !is_me && surface != Surface::Dm {
            let id = target.clone();
            out.push(item("Message", move |this, window, cx| this.message_user(id.clone(), window, cx)).icon(Glyph::ChatRound).entry());
        }
        let in_dm_call = self.call.as_ref().is_some_and(|c| c.channel.kind == ChannelKind::Dm && c.channel.recipient.as_ref().is_some_and(|r| r.id == target));
        if !is_me && !user.bot && !in_dm_call {
            let id = target.clone();
            let start = item("Start a Call", move |this, window, cx| this.ask_start_call(id.clone(), false, window, cx)).icon(Glyph::Phone);
            out.push(if blocked { start.disabled() } else { start }.entry());
        }
        out.extend(self.ring_entry(&target, friend, cx));
        if !is_me && !crate::streamer_mode::hides(crate::streamer_mode::Hide::Personal) {
            let noted = user.clone();
            let label = if self.known_note(&target, guild_id).flatten().is_some() { "Edit Note" } else { "Add Note" };
            out.push(item(label, move |this, _, cx| this.open_note(&noted, cx)).hint("Only visible to you").icon(Glyph::Note).entry());
        }
        if friend {
            let named = user.clone();
            let label = if self.friend_nickname(&target).is_some() { "Change Friend Nickname" } else { "Add Friend Nickname" };
            out.push(item(label, move |this, window, cx| this.edit_friend_nickname(&named, window, cx)).icon(Glyph::Tag).entry());
        }
        let stream = self.presences.read(cx).get(&target).and_then(|p| p.activities.iter().find_map(|a| a.url.clone().filter(|_| a.kind == crate::discord::ActivityKind::Streaming)));
        if let Some(url) = stream {
            out.push(item("Watch Stream", move |_, _, cx| cx.open_url(&url)).icon(Glyph::Stream).entry());
        } else if friend && let Some(channel) = self.live_in(&target) {
            out.push(self.watch_entry("Watch Stream", target.clone(), channel));
        }
        out.extend(close);
        out.push(Entry::Separator);

        // A group's owner over its other members.
        if let Some(group) = self.open_group().filter(|g| surface == Surface::Group && !is_me && self.group_owner_is_me(g) && g.recipients.iter().any(|r| r.id == target)) {
            let (gid, uid) = (group.id.clone(), target.clone());
            out.push(item("Remove From Group", move |this, _, cx| this.remove_from_group(gid.clone(), uid.clone(), cx)).danger().icon(Glyph::UserMinus).entry());
            let (gid, heir) = (group.id.clone(), user.clone());
            out.push(item("Make Group Owner", move |this, _, cx| this.ask_make_group_owner(gid.clone(), heir.clone(), cx)).danger().icon(Glyph::Crown).entry());
            out.push(Entry::Separator);
        }

        // G3: volume.
        if media && !is_me {
            let volume = self.prefs.user_volumes.get(&target).copied().unwrap_or(1.);
            let id = target.clone();
            out.push(slider_scaled("User Volume", format!("user-volume-{target}"), volume / 4., 4., move |this, f, cx| this.set_user_volume(&id, f * 4., cx)));
            out.push(Entry::Separator);
        }

        out.extend(self.play_entries(user, cx));
        out.push(Entry::Separator);

        // G5: media and social actions.
        if media && is_me {
            out.push(item("Mute", |this, _, cx| this.press_mic(cx)).checked(self.muted || self.deafened || self.mic_held().is_some()).icon(Glyph::MicOff).entry());
            out.push(item("Deafen", |this, _, cx| this.press_ears(cx)).checked(self.deafened || self.ears_held().is_some()).icon(Glyph::HeadphonesOff).entry());
        }
        if media && !is_me {
            let id = target.clone();
            out.push(item("Mute", move |this, _, cx| this.toggle_local_mute(&id, cx)).checked(self.prefs.local_mutes.contains(&target)).icon(Glyph::MicOff).entry());
            let id = target.clone();
            out.push(
                item("Mute Soundboard", move |this, _, cx| this.update_prefs(cx, |p| toggle(&mut p.soundboard_mutes, &id))).checked(self.prefs.soundboard_mutes.contains(&target)).icon(Glyph::SoundboardOff).entry(),
            );
            // Discord offers it only while their camera is on; kept while disabled so it can be undone.
            let disabled = self.prefs.hidden_video.contains(&target);
            let camera = self.participants().iter().any(|p| p.user_id == target && p.camera);
            if camera || disabled {
                let id = target.clone();
                out.push(item("Disable Video", move |this, _, cx| this.update_prefs(cx, |p| toggle(&mut p.hidden_video, &id))).checked(disabled).icon(Glyph::VideoOff).entry());
            }
        }
        out.extend(self.verification_entry(&target));
        out.extend(self.pop_out_entry(&target));
        // Focus This Person: their tile big on the stage, as Discord's call menu.
        if media && self.participants().iter().any(|p| p.user_id == target) {
            let key = format!("user:{target}");
            let focused = self.call_focus.as_deref() == Some(key.as_str());
            out.push(item(if focused { "Unfocus This Person" } else { "Focus This Person" }, move |this, _, cx| this.toggle_focus(key.clone(), cx)).icon(Glyph::Fullscreen).entry());
        }
        if let Some(guild) = guild {
            let gid = guild.id.clone();
            if is_me {
                out.push(item("Edit Per-server Profile", move |this, window, cx| this.edit_server_profile(gid.clone(), window, cx)).icon(Glyph::UserGear).entry());
            } else if self.can_manage(&guild.id, &target, perm::MANAGE_NICKNAMES, cx) {
                let (id, current) = (target.clone(), self.members.read(cx).by_guild.get(&gid).and_then(|m| m.get(&target)).map_or_else(|| name.clone(), |m| m.name.clone()));
                let account = self.account_name(user);
                out.push(item("Change Nickname", move |this, window, cx| this.edit_nickname(gid.clone(), id.clone(), current.clone(), account.clone(), window, cx)).icon(Glyph::Signature).entry());
            }
        }
        out.extend(self.person_apps_entry(user));
        out.extend(self.invite_person_entry(user, guild_id));
        out.extend(self.friend_entry(user));
        out.extend(self.game_friend_entries(user));
        out.extend(self.distance_entries(user, guild_id));
        out.push(Entry::Separator);

        // G6: roles and voice moves.
        if let Some(guild) = guild {
            let rows = self.role_entries(guild, &target, cx);
            if !rows.is_empty() {
                let label = if rows.len() == 1 { "Role" } else { "Roles" };
                let theirs = self.members.read(cx).roles.get(&guild.id).and_then(|r| r.get(&target)).cloned().unwrap_or_default();
                let mut held: Vec<_> = guild.roles.iter().filter(|r| theirs.contains(&r.id)).collect();
                held.sort_by_key(|r| std::cmp::Reverse(r.position));
                let names = held.iter().map(|r| r.name.as_str()).collect::<Vec<_>>().join(", ");
                let roles = submenu(label, rows).icon(Glyph::Shield);
                out.push(if names.is_empty() { roles } else { roles.hint(names) }.entry());
            }
        }
        if let Some((guild, state)) = &voice {
            let channels: Vec<Entry> = guild
                .channels
                .iter()
                .filter(|c| c.kind == ChannelKind::Voice && state.channel_id.as_ref() != Some(&c.id) && self.can_move_voice(&guild.id, &target, &c.id))
                .map(|c| {
                    let (gid, uid, channel) = (guild.id.clone(), target.clone(), c.clone());
                    item(c.name.clone(), move |this, _, cx| {
                        match is_me {
                            true => this.join_voice(channel.clone(), cx),
                            false => {
                                let drag = crate::drag::VoiceDrag { user_id: uid.clone(), guild_id: gid.clone(), name: Default::default(), avatar: String::new() };
                                this.drop_voice_user(&drag, channel.clone(), cx);
                            }
                        }
                    })
                    .icon(Glyph::VolumeHigh)
                    .entry()
                })
                .collect();
            if !channels.is_empty() {
                out.push(submenu("Move to", channels).icon(Glyph::MoveTo).entry());
            }
        }
        out.push(Entry::Separator);

        // G8: moderation.
        if let Some(guild) = guild.filter(|g| self.can_mod_view(&g.id)) {
            let (gid, uid) = (guild.id.clone(), target.clone());
            out.push(item("Open in Mod View", move |this, window, cx| this.open_mod_view(gid.clone(), uid.clone(), window, cx)).icon(Glyph::Shield).entry());
        }
        out.extend(guild.and_then(|g| self.verify_entry(g, user, cx)));
        if let Some((guild, state)) = &voice {
            let gid = guild.id.clone();
            // Voice moderation is per channel: overwrites on the channel they're in apply.
            let can = |bit| state.channel_id.as_ref().is_some_and(|c| self.can_in(c, bit));
            if can(perm::MUTE_MEMBERS) {
                let (gid, uid, on) = (gid.clone(), target.clone(), state.server_muted);
                out.push(item("Server Mute", move |this, _, cx| this.server_voice_optimistic(&gid, &uid, json!({ "mute": !on }), |v| v.server_muted = !v.server_muted, cx)).checked(on).hint(format!("Mutes {name} for everyone")).icon(Glyph::MicOff).entry());
            }
            if can(perm::DEAFEN_MEMBERS) {
                let (gid, uid, on) = (gid.clone(), target.clone(), state.server_deafened);
                out.push(item("Server Deafen", move |this, _, cx| this.server_voice_optimistic(&gid, &uid, json!({ "deaf": !on }), |v| v.server_deafened = !v.server_deafened, cx)).checked(on).icon(Glyph::HeadphonesOff).entry());
            }
            if !is_me && can(perm::MOVE_MEMBERS) {
                let (gid, uid) = (gid.clone(), target.clone());
                out.push(item("Disconnect", move |this, _, cx| this.server_voice_optimistic(&gid, &uid, json!({ "channel_id": null }), |v| v.channel_id = None, cx)).danger().icon(Glyph::PhoneDisconnect).entry());
            }
        }
        if let Some(guild) = guild.filter(|_| !is_me) {
            let whose = (guild.id.clone(), target.clone(), name.clone());
            if self.can_timeout(&guild.id, &target, cx) {
                let (gid, uid, who) = whose.clone();
                out.push(match self.timed_out_until(&guild.id, &target, cx) {
                    Some(until) => item(format!("Remove Timeout From {name}"), move |this, window, cx| this.ask_lift_timeout(gid.clone(), uid.clone(), who.clone(), until, window, cx)).icon(Glyph::Timer).entry(),
                    // With the command key it skips the dialog: a minute, at once.
                    None => item(format!("Timeout {name}"), move |this, window, cx| match window.modifiers().secondary(cx) {
                        true => this.time_out(&gid, &uid, Some(TIMEOUTS[0].1), None, format!("{who} Timed Out"), cx),
                        false => this.ask_timeout(gid.clone(), uid.clone(), who.clone(), window, cx),
                    })
                    .danger()
                    .icon(Glyph::Timer)
                    .entry(),
                });
            }
            out.extend(self.remove_from_thread_entry(user));
            let server = if self.channel.as_ref().is_some_and(|c| c.thread.is_some()) { " from Server" } else { "" };
            if self.can_manage(&guild.id, &target, perm::KICK_MEMBERS, cx) {
                let (gid, uid, who) = whose;
                out.push(item(format!("Kick {name}{server}"), move |this, window, cx| this.ask_kick(gid.clone(), uid.clone(), who.clone(), window, cx)).danger().icon(Glyph::DoorOpen).entry());
            }
            if !user.bot && self.can_manage(&guild.id, &target, perm::BAN_MEMBERS, cx) {
                let (gid, uid, who) = (guild.id.clone(), target.clone(), name.clone());
                out.push(item(format!("Ban {name}{server}"), move |this, window, cx| this.ask_ban(gid.clone(), uid.clone(), who.clone(), window, cx)).danger().icon(Glyph::Gavel).entry());
            }
            out.extend(self.transfer_entry(guild, user));
        }
        out.push(Entry::Separator);

        // G9: developer.
        if self.developer_mode {
            out.push(copy_id_entry(&target));
        }
        out
    }

    // The name an account goes by with no nickname over it: a member's `name` is the server's nickname for them.
    fn account_name(&self, user: &User) -> String {
        let known = self.relationships.iter().map(|r| &r.user).chain(self.dms.iter().filter_map(|d| d.recipient.as_ref())).chain(self.me.iter()).find(|u| u.id == user.id);
        known.map(|u| u.name.clone()).or_else(|| Some(user.username.clone()).filter(|u| !u.is_empty())).unwrap_or_else(|| user.name.clone())
    }

    // Settings, on that server's profile of yours.
    pub(crate) fn edit_server_profile(&mut self, guild_id: String, window: &mut Window, cx: &mut Context<Self>) {
        self.open_settings(crate::settings::Page::Profiles, window, cx);
        self.ensure_profile_editor(window, cx);
        self.choose_profile_server(guild_id, window, cx);
        self.switch_profile_tab(crate::settings::ProfileTab::Server, window, cx);
    }

    // Rings someone into the call we're in; only friends can be, and one who's in it already needn't be.
    fn ring_entry(&self, target: &str, friend: bool, _: &gpui_kit::App) -> Option<Entry> {
        let call = self.call.as_ref().filter(|c| c.connected)?;
        let dm = call.channel.kind == ChannelKind::Dm;
        let member = |c: &crate::discord::Channel| c.recipient.iter().chain(&c.recipients).any(|u| u.id == target);
        if target == self.my_id() || self.participants().iter().any(|p| p.user_id == target) || (dm && !member(&call.channel)) {
            return None;
        }
        let ringing = self.dm_calls.get(&call.channel.id).is_some_and(|r| r.iter().any(|id| id == target));
        let label = if ringing { "Stop Ringing" } else if dm { "Ring to Call" } else { "Ring to Voice" };
        let (channel, id) = (call.channel.id.clone(), target.to_owned());
        let row = item(label, move |this, _, cx| this.ring_person(channel.clone(), id.clone(), !ringing, cx)).icon(Glyph::BellRinging);
        Some(if friend || dm { row } else { row.disabled().hint("You can only ring Friends") }.entry())
    }

    pub(crate) fn ring_person(&mut self, channel_id: String, user_id: String, ring: bool, cx: &mut Context<Self>) {
        let act = if ring { "ring" } else { "stop-ringing" };
        self.rest(Method::POST, format!("/channels/{channel_id}/call/{act}"), Some(json!({ "recipients": [user_id] })), |_, _| {}, cx);
    }

    // Discord's role toggles: the roles they hold, and with Manage roles every role below ours to add.
    pub(crate) fn role_entries(&self, guild: &crate::discord::Guild, target: &str, cx: &gpui_kit::App) -> Vec<Entry> {
        let Some(me) = self.me.as_ref() else { return Vec::new() };
        let theirs = self.members.read(cx).roles.get(&guild.id).and_then(|r| r.get(target)).cloned().unwrap_or_default();
        let manage = guild.can(&me.id, perm::MANAGE_ROLES);
        let top = guild.top_position(&me.id);
        role_choices(guild)
            .into_iter()
            .filter(|r| theirs.contains(&r.id) || (manage && r.position < top))
            .map(|role| {
                let has = theirs.contains(&role.id);
                let dot = if role.color == 0 { None } else { Some(role.color) };
                if !manage {
                    return item(role.name.clone(), |_, _, _| {}).dot(dot).entry();
                }
                let (gid, uid, rid) = (guild.id.clone(), target.to_owned(), role.id.clone());
                let row = item(role.name.clone(), move |this, _, cx| {
                    let method = if has { Method::DELETE } else { Method::PUT };
                    let (g1, u1, r1, g2, u2, r2) = (gid.clone(), uid.clone(), rid.clone(), gid.clone(), uid.clone(), rid.clone());
                    this.rest_optimistic(
                        method,
                        format!("/guilds/{gid}/members/{uid}/roles/{rid}"),
                        None,
                        move |this, cx| this.set_role(&g1, &u1, &r1, !has, cx),
                        move |this, cx| this.set_role(&g2, &u2, &r2, has, cx),
                        cx,
                    );
                })
                .checked(has)
                .dot(dot);
                if role.position >= top { row.disabled().hint("Above your highest role") } else { row }.entry()
            })
            .collect()
    }

    // Who the menu is about: their avatar and presence, their name, and in a call where they are.
    fn user_header(&self, user: &User, guild: Option<&crate::discord::Guild>, cx: &gpui_kit::App) -> Entry {
        let status = self.presences.read(cx).get(&user.id).map(|p| p.mark()).or(self.my_mark().filter(|_| self.my_id() == user.id).map(Into::into));
        let voice = guild.and_then(|g| g.voice_states.iter().find(|v| v.user_id == user.id).and_then(|v| g.channels.iter().find(|c| v.channel_id.as_ref() == Some(&c.id))));
        let speaking = self.call.as_ref().is_some_and(|c| c.speaking.contains(&user.id));
        let subtitle = voice.map(|c| if speaking { format!("In {} · speaking", c.name) } else { format!("In {}", c.name) });
        header(HeadLead::Avatar { url: user.avatar.clone(), status }, if guild.is_some() { user.name.clone() } else { self.friend_name(user).to_owned() }, subtitle.map(Into::into))
    }

    pub(crate) fn set_role(&mut self, guild_id: &str, user_id: &str, role_id: &str, has: bool, cx: &mut Context<Self>) {
        let roles = crate::members::Members::write(&self.members, cx, |m| {
            let roles = m.roles.entry(guild_id.to_owned()).or_default().entry(user_id.to_owned()).or_default();
            roles.retain(|r| r != role_id);
            if has {
                roles.push(role_id.to_owned());
            }
            roles.clone()
        });
        if self.me.as_ref().is_some_and(|m| m.id == user_id)
            && let Some(guild) = self.guilds.iter_mut().find(|g| g.id == guild_id)
        {
            guild.my_roles = roles;
        }
    }

    // A moderator's change to someone's voice state (server mute, deafen, disconnect), shown at once.
    pub(crate) fn server_voice_optimistic(&mut self, guild_id: &str, user_id: &str, body: serde_json::Value, change: impl Fn(&mut crate::discord::VoiceState) + 'static, cx: &mut Context<Self>) {
        let before = self.guilds.iter().find(|g| g.id == guild_id).and_then(|g| g.voice_states.iter().find(|v| v.user_id == user_id)).cloned();
        let (g1, u1, g2, u2) = (guild_id.to_owned(), user_id.to_owned(), guild_id.to_owned(), user_id.to_owned());
        self.rest_optimistic(
            Method::PATCH,
            format!("/guilds/{guild_id}/members/{user_id}"),
            Some(body),
            move |this, _| {
                if let Some(state) = this.guilds.iter_mut().find(|g| g.id == g1).and_then(|g| g.voice_states.iter_mut().find(|v| v.user_id == u1)) {
                    change(state);
                }
            },
            move |this, _| {
                if let (Some(before), Some(state)) = (before, this.guilds.iter_mut().find(|g| g.id == g2).and_then(|g| g.voice_states.iter_mut().find(|v| v.user_id == u2))) {
                    *state = before;
                }
            },
            cx,
        );
    }

    // A nickname shows at once (member list, messages); `user_id` "@me" means us.
    pub(crate) fn nickname_optimistic(&mut self, guild_id: &str, user_id: &str, nick: Option<String>, cx: &mut Context<Self>) {
        let real_id = if user_id == "@me" { self.me.as_ref().map(|m| m.id.clone()).unwrap_or_default() } else { user_id.to_owned() };
        let account = self.relationships.iter().map(|r| &r.user).chain(self.me.iter()).find(|u| u.id == real_id).map(|u| u.name.clone());
        let before = self.members.read(cx).by_guild.get(guild_id).and_then(|m| m.get(&real_id)).cloned();
        let shown = nick.clone().or(account).or_else(|| before.as_ref().map(|u| u.name.clone())).unwrap_or_default();
        let (g1, u1, g2) = (guild_id.to_owned(), real_id.clone(), guild_id.to_owned());
        self.rest_optimistic(
            Method::PATCH,
            format!("/guilds/{guild_id}/members/{user_id}"),
            Some(json!({ "nick": nick })),
            move |this, cx| {
                crate::members::Members::write(&this.members, cx, |m| {
                    if let Some(member) = m.by_guild.get_mut(&g1).and_then(|m| m.get_mut(&u1)) {
                        member.name = shown;
                    }
                });
                this.apply_members(&g1, cx);
            },
            move |this, cx| {
                if let Some(before) = before {
                    crate::members::Members::write(&this.members, cx, |m| {
                        m.by_guild.entry(g2.clone()).or_default().insert(before.id.clone(), before);
                    });
                }
                this.apply_members(&g2, cx);
            },
            cx,
        );
    }
}

fn copy_id_entry(user_id: &str) -> Entry {
    let id = user_id.to_owned();
    item("Copy User ID", move |this, _, cx| this.copy_text(id.clone(), cx)).icon(Glyph::Id).entry()
}

// The roles a member can be given or lose, highest first: neither @everyone nor an integration's own.
pub(crate) fn role_choices(guild: &crate::discord::Guild) -> Vec<&crate::discord::Role> {
    let mut roles: Vec<_> = guild.roles.iter().filter(|r| r.id != guild.id && !r.managed).collect();
    roles.sort_by_key(|r| std::cmp::Reverse(r.position));
    roles
}

pub(crate) fn toggle(list: &mut Vec<String>, id: &str) {
    match list.iter().position(|x| x == id) {
        Some(i) => {
            list.remove(i);
        }
        None => list.push(id.to_owned()),
    }
}
