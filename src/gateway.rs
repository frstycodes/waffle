//! Signing in and handling gateway events.

use crate::*;
pub(crate) use member_list::Lists as MemberLists;
use servers::seed_read_states;

mod leaving;
mod list_ops;
mod member_list;
mod people;
mod reconcile;
mod rejected;
mod redraw;
mod servers;
mod threads;

impl Waffle {
    pub(crate) fn connect(&mut self, token: String, cx: &mut Context<Self>) {
        self.splash_stage("Signing in…", cx);
        let (client, mut events) = discord::connect(token.clone());
        self.token = Some(token);
        self.client = Some(client);
        self.notices.signed_out = None;
        self.watch_games(cx);
        self.watch_spotify(cx);
        self.watch_challenges(cx);
        self.status = Status::Connecting;
        self._session = Some(cx.spawn(async move |this, cx| {
            while let Some(event) = events.next().await {
                if this.update(cx, |this, cx| this.on_event(event, cx)).is_err() {
                    break;
                }
            }
        }));
        // lint-allow(global-notify): connecting changes the status every column and the splash draw
        cx.notify();
    }
    // Lets go of the account that was connected, before the sign-in window takes over.
    pub(crate) fn clear_session(&mut self, cx: &mut Context<Self>) {
        // Signing in happens in the main window, so the splash steps aside.
        self.finish_splash(cx);
        self.connection_restored(cx);
        self.notices = notice_bar::Notices { signed_out: self.notices.signed_out.take(), ..Default::default() };
        self.client = None;
        self.token = None;
        self.me = None;
        self.channel = None;
        self.guilds.clear();
        self.dms.clear();
        self.dm_requests.clear();
        self.feeds.clear();
        self.settings = None;
        self.desk.cloud_clearing = None;
        self.close_account_views();
    }
    pub(crate) fn sign_in(&mut self, cx: &mut Context<Self>) {
        self.first_launch_came_back(cx);
        self.clear_session(cx);
        self.status = Status::SignedOut(Login::Preparing);
        let mut events = auth::sign_in();
        // Replacing the task drops the gateway's receiver, which stops the old session.
        self._session = Some(cx.spawn(async move |this, cx| {
            while let Some(event) = events.next().await {
                if this.update(cx, |this, cx| this.on_auth(event, cx)).is_err() {
                    break;
                }
            }
        }));
        // lint-allow(global-notify): starting a sign-in swaps the whole window to the login screen
        cx.notify();
    }
    fn signed_in(&mut self, token: String, cx: &mut Context<Self>) {
        self.first_launch_signed_in(cx);
        self.connect(token, cx)
    }
    // The other way in: Discord's code stops being fetched, and the form takes its place.
    pub(crate) fn sign_in_with_password(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self._session = None;
        self.settle_first_launch();
        let (captchas, words) = (self.captcha_opener(cx), self.sign_in_words());
        let form = cx.new(|cx| login::Form::new(captchas, words, window, cx));
        cx.subscribe(&form, |this, _, event: &login::FormEvent, cx| match event {
            login::FormEvent::SignedIn(token) => this.signed_in(token.clone(), cx),
            login::FormEvent::UsePhone => this.sign_in(cx),
            // lint-allow(global-notify, waffle-notify): the dog beside the form is drawn by the sign-in screen, which is the whole window
            login::FormEvent::LookAway => cx.notify(),
        })
        // lint-allow(detached-task): the subscription ends with the form, which leaves with the sign-in screen
        .detach();
        self.status = Status::SignedOut(Login::Password(form));
        // lint-allow(global-notify): the form replaces the sign-in screen's phone half, which replaces every column
        cx.notify();
    }
    pub(crate) fn on_auth(&mut self, event: auth::AuthEvent, cx: &mut Context<Self>) {
        let login = match event {
            auth::AuthEvent::SignedIn(token) => return self.signed_in(token, cx),
            auth::AuthEvent::Qr(url) => Login::qr(&url),
            auth::AuthEvent::Scanned(user) => Login::Scanned(user),
            auth::AuthEvent::Captcha(page) => {
                _ = self.captcha_opener(cx).unbounded_send(page);
                Login::Checking
            }
            auth::AuthEvent::Blocked(why) => return self.show_blocked(why, None, cx),
            auth::AuthEvent::Failed(error) => {
                // A failed sign-in may be ours to fix, and a build that can't sign in can't be updated from inside:
                // look for a newer Waffle now and fetch it straight away, whatever the automatic-download setting.
                // Download checks first when nothing is known; one already on its way or ready isn't fetched again.
                use crate::updater::{Command, Status as Update};
                if let Some(updater) = &self.updates.updater
                    && !matches!(self.updates.status, Update::Checking | Update::Downloading { .. } | Update::Ready(_))
                {
                    updater.send(Command::Download);
                }
                Login::Failed(error.into())
            }
        };
        self.status = Status::SignedOut(login);
        // lint-allow(global-notify): a sign-in step changes the login screen, which replaces every column
        cx.notify();
    }
    pub fn on_event(&mut self, event: Event, cx: &mut Context<Self>) {
        // A presence redraws, through its own store, only what shows presences: the rest of the app is unchanged.
        if let Event::Presence { user_id, presence } = event {
            self.notify_friend_online(&user_id, presence.status, cx);
            self.overlay_presence(&user_id, &presence, cx);
            return self.presences.update(cx, |p, cx| p.set(user_id, presence, cx));
        }
        if let Event::MyPresence(presence) = event {
            let Some(me) = self.me.as_ref().map(|m| m.id.clone()) else { return };
            return self.presences.update(cx, |p, cx| p.set(me, presence, cx));
        }
        // Member list updates, many a second in a busy server, go to the members store, which redraws what shows
        // members; only what copied a member (an author's name in a feed, a voice row) is redrawn besides.
        if let Event::MemberList { .. } | Event::MembersChunk { .. } = &event {
            self.apply_event(event, cx);
            return self.after_member_change(cx);
        }
        let spots = self.spots(&event);
        crate::perf::timed("gateway apply", || self.apply_event(event, cx));
        match spots {
            Some(spots) => {
                self.update_badge();
                self.redraw_spots(spots, cx);
            }
            None => crate::perf::timed("gateway full redraw", || self.after_events(cx)),
        }
    }
    // One event's change to the app's state. A batch applies all of its events before the catch-up and the redraw
    // run once, in after_events.
    fn apply_event(&mut self, event: Event, cx: &mut Context<Self>) {
        match event {
            Event::SettingsProto { proto, partial } => self.apply_settings_proto(&proto, partial, cx),
            Event::Favorites { proto, partial } => self.favorites_changed(&proto, partial, cx),
            Event::UserSettings(changed) => {
                self.account_settings.apply(&changed);
                self.status_updated(&changed, cx);
                self.set_developer_mode(self.account_settings.developer_mode);
                // lint-allow(global-notify): account settings (developer mode and the rest) change menus and rows in every column
                cx.notify();
            }
            Event::Ready(ready) => {
                let ready = *ready;
                self.connection_restored(cx);
                self.notices.outages = ready.outages.into_iter().map(|id| (id, None)).collect();
                self.notices.required = ready.required_action;
                self.channel_info_requested.clear();
                self.command_picker.mark_indexes_stale();
                self.fail_lost_interactions();
                self.auth_retried = false;
                // Demo scenes set their own place; the last channel a real session saved would override it.
                if self.me.is_none() && std::env::var_os("WAFFLE_DEMO").is_none() {
                    self.restore = home::load_last_channel(&ready.me.id);
                }
                self.my_status = ready.status;
                self.remember_account(&ready.me);
                self.gateway_session = ready.session_id.clone();
                self.auth_session_hash = ready.auth_session_hash.clone();
                self.fetch_saved_ids(cx);
                self.fetch_reminders(cx);
                self.age_gate = crate::age_gate::AgeGate::load(&ready.me.id);
                self.places = crate::switcher::Places::load(&ready.me.id);
                self.load_emoji_frecency(cx);
                self.me = Some(ready.me);
                self.clear_cloud(cx);
                #[cfg(feature = "p2p")]
                self.p2p_restore(cx);
                self.custom_status = ready.custom_status;
                self.expire_custom_status_later(cx);
                // The identify named no status and no activities.
                self.publish_presence();
                self.watch_idle(cx);
                self.check_maintenance(cx);
                self.fetch_bad_domains(cx);
                for channel in ready.guilds.iter().flat_map(|g| &g.channels).chain(&ready.dms) {
                    if let Some(id) = channel.last_message_id.as_deref().and_then(|id| id.parse().ok()) {
                        self.last_message.insert(channel.id.clone(), id);
                    }
                }
                if cfg!(debug_assertions) && std::env::var_os("WAFFLE_STREAM_DEBUG").is_some() {
                    for guild in &ready.guilds {
                        let (voice, live) = (guild.voice_states.len(), guild.voice_states.iter().filter(|v| v.streaming).count());
                        if voice > 0 {
                            eprintln!("ready guild {}: {voice} in voice, {live} streaming", guild.id);
                        }
                    }
                }
                // Streams already live when we connect: their start is unknown, so count from now.
                for guild in &ready.guilds {
                    for state in guild.voice_states.iter().filter(|v| v.streaming) {
                        if let Some(channel) = &state.channel_id {
                            self.stream_live_since.entry(format!("guild:{}:{channel}:{}", guild.id, state.user_id)).or_insert_with(Instant::now);
                        }
                    }
                }
                self.guilds = ready.guilds;
                self.join.previewing = None;
                self.folders = ready.folders;
                self.join.requests.mine = ready.join_requests;
                self.fetch_suggestions(cx);
                (self.dm_requests, self.dms) = ready.dms.into_iter().partition(Channel::is_request);
                self.dms.sort_by_key(|c| std::cmp::Reverse(self.last_message.get(&c.id).copied().filter(|id| *id > 0).or_else(|| c.id.parse().ok()).unwrap_or(0)));
                self.read_states = ready.read_states.into_iter().collect();
                self.quiet_mentions.seed(ready.notification_flags, ready.quiet_mentions);
                self.pin_reads.seed(ready.pins);
                self.event_reads = ready.event_reads.into_iter().collect();
                self.join.question_reads = ready.question_reads.into_iter().collect();
                self.seed_game_friends(ready.game_friends, cx);
                self.relationships = ready.relationships;
                self.name_dms(&[]);
                self.set_developer_mode(ready.developer_mode);
                self.account_settings = ready.account_settings;
                self.my_account = ready.my_account;
                self.apply_two_factor();
                self.guild_settings = ready.guild_settings.into_iter().collect();
                self.folds_from_settings(None);
                for guild in &self.guilds {
                    seed_read_states(&mut self.read_states, guild);
                }
                self.ignored = ready.ignored.into_iter().collect();
                self.presences.update(cx, |p, cx| p.reset(ready.presences, cx));
                self.status = Status::Online;
                self.splash_ready(cx);
                self.first_launch_ready(cx);
                self.rejoin_after_restart(cx);
                self.load_channel_favorites(cx);
                self.reconcile_ready(cx);
                self.load_activity_feed(cx);
                self.catch_up_after_ready(cx);
            }
            Event::Batch(events) => {
                for event in events {
                    self.apply_event(event, cx);
                }
            }
            Event::ChannelUpsert { guild_id, channel } => self.channel_upsert(&guild_id, channel, cx),
            Event::ScheduledEvent(event) => self.on_scheduled_event(event),
            Event::ScheduledEventStarting { event, host_id } => self.on_event_starting(&event, host_id.as_deref(), cx),
            Event::PinsUpdate { channel_id, newest } => self.on_pins_update(channel_id, newest, cx),
            Event::NotificationFlags(flags) => self.quiet_mentions.counts_all = flags & crate::quiet_mentions::MENTION_ON_ALL != 0,
            Event::PinsAck { channel_id, seen } => self.on_pins_ack(channel_id, seen, cx),
            Event::GuildEventsAck { guild_id, event_id } => {
                self.event_reads.insert(guild_id, ReadState { last_read: event_id, mentions: 0 });
            }
            Event::ScheduledEventDelete { guild_id, id } => {
                if let Some(guild) = self.guilds.iter_mut().find(|g| g.id == guild_id) {
                    guild.events.retain(|e| e.id != id);
                }
            }
            Event::ScheduledEventException { guild_id, event_id, id, exception } => {
                let event = self.guilds.iter_mut().filter(|g| g.id == guild_id).flat_map(|g| g.events.iter_mut()).find(|e| e.id == event_id);
                if let Some(event) = event {
                    event.exceptions.retain(|x| x.id != id);
                    event.exceptions.extend(exception);
                }
            }
            Event::ScheduledEventUser(answer) => self.on_event_answer(&answer),
            Event::ForumUnreads { forum_id, counts } => self.on_forum_unreads(&forum_id, counts),
            Event::ForumPostCreated { forum_id, post_id, owner_id } => self.on_forum_post_created(&forum_id, post_id, &owner_id, cx),
            Event::ChannelDelete { guild_id, id } => {
                self.forget_post(&id);
                if let Some(guild) = self.guilds.iter_mut().find(|g| g.id == guild_id) {
                    guild.channels.retain(|c| c.id != id);
                    guild.threads.retain(|c| c.id != id);
                }
                self.leave_lost(&guild_id, Some(&id), cx);
                self.close_views_of_channel(&id, cx);
            }
            Event::MemberUpdate { guild_id, user, roles, timed_out_until, membership } => {
                self.profile_changed(&user.id);
                if self.me.as_ref().is_some_and(|me| me.id == user.id)
                    && let Some(guild) = self.guilds.iter_mut().find(|g| g.id == guild_id)
                {
                    guild.my_roles = roles.clone();
                    guild.timed_out_until = timed_out_until;
                    let joined_at = guild.me.joined_at.take();
                    guild.me = membership;
                    guild.me.joined_at = guild.me.joined_at.take().or(joined_at);
                    self.leave_lost(&guild_id, None, cx);
                }
                crate::members::Members::write(&self.members, cx, |m| {
                    m.roles.entry(guild_id.clone()).or_default().insert(user.id.clone(), roles);
                    m.set_timeout(&guild_id, &user.id, timed_out_until);
                    m.by_guild.entry(guild_id.clone()).or_default().insert(user.id.clone(), user);
                });
                self.apply_members(&guild_id, cx);
            }
            Event::RelationshipChange { user_id, relationship } => {
                self.notify_relationship(&user_id, relationship.as_ref());
                self.relationship_changed(&user_id, relationship);
            }
            Event::Push(push) => self.notify_push(&push),
            Event::AccountListChanged(list) => self.account_list_changed(list, cx),
            Event::RelationshipPatch(patch) => self.relationship_patched(&patch),
            Event::NoteUpdate { user_id, note } => self.note_changed(&user_id, note),
            Event::MentionDelete { message_id } => self.mention_gone(&message_id),
            Event::DmUpsert(dm) => self.upsert_dm(dm, cx),
            Event::DmDelete(id) => {
                self.dms.retain(|d| d.id != id);
                self.dm_requests.retain(|d| d.id != id);
                if self.channel.as_ref().is_some_and(|c| c.id == id) {
                    self.open_home(cx);
                }
            }
            Event::RecipientChange { channel_id, user, added } => {
                if !added && self.me.as_ref().is_some_and(|me| me.id == user.id) {
                    return self.apply_event(Event::DmDelete(channel_id), cx);
                }
                self.recipient_changed(&channel_id, &user, added);
            }
            Event::ThreadJoined { id, joined } => {
                for thread in self.guilds.iter_mut().flat_map(|g| g.threads.iter_mut()).filter(|t| t.id == id) {
                    if let Some(meta) = thread.thread.as_mut() {
                        meta.joined = joined;
                    }
                }
            }
            Event::GuildSettings((key, settings)) => {
                self.guild_settings.insert(key.clone(), settings);
                self.folds_from_settings(Some(&key));
            }
            Event::GuildCreate(guild) => self.guild_created(guild, cx),
            Event::GuildDelete(id) => self.guild_removed(&id, cx),
            Event::GuildChange { guild_id, change } => self.guild_changed(&guild_id, change, cx),
            Event::GuildOutage(id) => self.guild_outage(id, cx),
            Event::MeUpdate(user) => self.me_updated(&user),
            Event::MemberJoined { guild_id, user, roles } => self.member_joined(&guild_id, user, roles, cx),
            Event::MemberLeft { guild_id, user_id } => self.member_left(&guild_id, &user_id, cx),
            Event::Ban { guild_id, user, added } => self.ban_changed(&guild_id, user, added, cx),
            Event::GuildAdmin { guild_id, kind, data } => self.server_admin_event(&guild_id, &kind, &data, cx),
            Event::CommandsChanged => self.command_picker.mark_indexes_stale(),
            Event::ActivityStart { user_id, game } => self.notify_activity_start(&user_id, &game, cx),
            Event::GameFriend { friend, user_id, app_id } => self.game_friend_changed(friend, &user_id, &app_id, cx),
            Event::SavedMessage { data, gone } => self.saved_elsewhere(&data, gone, cx),
            Event::GuildQuestionsAck { guild_id, question_id } => _ = self.join.question_reads.insert(guild_id, question_id),
            Event::FriendSuggestion { added, removed } => self.on_friend_suggestion(added.as_ref(), removed.as_deref(), cx),
            Event::JoinRequest { guild_id, user_id, request } => self.on_join_request(&guild_id, user_id.as_deref(), request, cx),
            Event::RequiredAction(action) => self.notices.required = action,
            Event::MentionRaid { guild_id, raid } => match raid {
                Some(raid) => _ = self.notices.raids.insert(guild_id, raid),
                None => _ = self.notices.raids.remove(&guild_id),
            },
            Event::ThreadMember(ours) => self.thread_member(&ours),
            Event::ThreadMembers(change) => self.thread_members_changed(*change, cx),
            Event::ThreadMemberList { guild_id, thread_id, members } => self.thread_member_list(&guild_id, &thread_id, members, cx),
            Event::ThreadSync(sync) => self.thread_sync(*sync, cx),
            Event::ReactionsCleared { channel_id, message_id, emoji } => self.reactions_cleared(&channel_id, &message_id, emoji.as_ref()),
            Event::MessageCreate(message) => {
                self.watch_deferred(&message.id, message.flags, cx);
                self.offer_publish_bump(&message);
                let names_someone = message.content.contains("<@");
                self.on_message(*message, cx);
                if names_someone {
                    self.look_up_mentions(cx);
                }
            }
            Event::MessageUpdate(patch) => {
                let (channel_id, id) = (patch["channel_id"].as_str().unwrap_or_default(), patch["id"].as_str().unwrap_or_default());
                if let Some(m) = self.message_mut(channel_id, id) {
                    discord::apply_update(m, &patch);
                }
                self.change_preview(channel_id, id, |m| discord::apply_update(m, &patch));
                self.search_hit_changed(id, |m| discord::apply_update(m, &patch), cx);
                if let Some(flags) = self.message_mut(channel_id, id).map(|m| m.flags) {
                    self.watch_deferred(id, flags, cx);
                }
            }
            Event::MessageDelete { channel_id, id } => {
                self.preview_deleted(&channel_id, &id);
                self.thread_line_deleted(&channel_id, &id, cx);
                self.cloud_message_deleted(&id, cx);
                self.message_deleted(&channel_id, &id, cx)
            }
            Event::Reaction { channel_id, message_id, user_id, emoji, added } => {
                let mine = self.me.as_ref().is_some_and(|me| me.id == user_id);
                // Our own echo while our requests for it are still going: what we last clicked stands.
                if !(mine && self.reaction_syncing(&message_id, &emoji)) {
                    self.reactors_changed(&message_id, &emoji, &user_id, added);
                    if let Some(m) = self.message_mut(&channel_id, &message_id) {
                        adjust_reaction(m, &emoji, added, mine, true);
                    }
                    self.change_preview(&channel_id, &message_id, |m| adjust_reaction(m, &emoji, added, mine, true));
                    self.search_hit_changed(&message_id, |m| adjust_reaction(m, &emoji, added, mine, true), cx);
                }
                if added && !mine {
                    self.notify_reaction(&channel_id, &message_id, &user_id, &emoji, cx);
                }
            }
            Event::PollVote { channel_id, message_id, user_id, answer_id, added } => {
                let mine = self.me.as_ref().is_some_and(|me| me.id == user_id);
                if let Some(poll) = self.message_mut(&channel_id, &message_id).and_then(|m| m.poll.as_mut()) {
                    poll::apply_vote(poll, answer_id, added, mine);
                }
                self.forget_voters(&message_id, cx);
            }
            Event::Typing { channel_id, user_id, name } => self.on_typing(channel_id, user_id, name, cx),
            Event::Presence { user_id, presence } => self.presences.update(cx, |p, cx| p.set(user_id, presence, cx)),
            // Taken at the top of on_event, before anything redraws.
            Event::MyPresence(_) => {}
            Event::MemberList { guild_id, id, groups, ops } => {
                // Only the presences these ops carry: the rest of the list holds older copies, which would undo
                // any PRESENCE_UPDATE that landed since.
                let written: Vec<discord::Member> = ops.iter().flat_map(list_op_items).filter_map(|i| if let ListItem::Member(m) = i { Some(m.clone()) } else { None }).collect();
                let fresh: Vec<(String, discord::Presence)> = written.iter().map(|m| (m.user.id.clone(), m.presence.clone())).collect();
                crate::members::Members::write(&self.members, cx, |store| {
                    store.apply_list(&guild_id, &id, groups, ops);
                    let roles = store.roles.entry(guild_id.clone()).or_default();
                    let known = store.by_guild.entry(guild_id.clone()).or_default();
                    for m in written {
                        roles.insert(m.user.id.clone(), m.roles);
                        known.insert(m.user.id.clone(), m.user);
                    }
                });
                if !fresh.is_empty() {
                    self.presences.update(cx, |p, cx| p.extend(fresh, cx));
                }
                self.apply_members(&guild_id, cx);
            }
            Event::MembersChunk { guild_id, members, facts } => {
                crate::members::Members::write(&self.members, cx, |store| {
                    facts.iter().for_each(|f| store.set_timeout(&guild_id, &f.user_id, f.timed_out_until));
                    facts.iter().for_each(|f| store.set_newcomer(&guild_id, f));
                    let roles = store.roles.entry(guild_id.clone()).or_default();
                    let known = store.by_guild.entry(guild_id.clone()).or_default();
                    for (user, member_roles) in members {
                        roles.insert(user.id.clone(), member_roles);
                        known.insert(user.id.clone(), user);
                    }
                });
                self.apply_members(&guild_id, cx);
                self.members_arrived(cx);
                self.mod_view_members(&guild_id, facts);
            }
            Event::Ack { channel_id, message_id, manual: Some(mentions) } => {
                if self.channel.as_ref().is_some_and(|c| c.id == channel_id) {
                    self.unread_marker = Some(message_id);
                }
                self.read_states.insert(channel_id, ReadState { last_read: message_id, mentions });
            }
            Event::Ack { channel_id, message_id, manual: None } => {
                self.quiet_mentions.forget(&channel_id);
                let read = self.read_states.entry(channel_id).or_default();
                read.last_read = read.last_read.max(message_id);
                read.mentions = 0;
            }
            Event::VoiceState(state, session) => {
                self.activity_voice_state(&state, cx);
                let ours = self.call.as_ref().map(|c| c.channel.id.clone());
                let me = self.me.as_ref().map(|m| m.id.clone());
                if Some(&state.user_id) == me.as_ref() && state.channel_id.is_some() && session.is_some_and(|s| s != self.gateway_session) {
                    self.taken_elsewhere(state.guild_id.as_deref());
                }
                // Someone answering our ring joins the DM call: the ringtone stops.
                if state.channel_id.is_some() && state.channel_id == self.ringing_out && Some(&state.user_id) != me.as_ref() {
                    self.stop_ringing_out();
                }
                let mine = Some(&state.user_id) == me.as_ref();
                // Answered on another device: this one stops ringing too.
                if mine && state.channel_id.is_some() && state.channel_id == self.ringing_in {
                    self.stop_ringing_in();
                }
                let states = match &state.guild_id {
                    Some(id) => match self.guilds.iter_mut().find(|g| &g.id == id) {
                        Some(guild) => &mut guild.voice_states,
                        None => return,
                    },
                    None => &mut self.dm_voice,
                };
                let was_here = states.iter().any(|v| v.user_id == state.user_id && v.channel_id == ours);
                let is_here = ours.is_some() && state.channel_id == ours;
                let was_live = states.iter().any(|v| v.user_id == state.user_id && v.channel_id == ours && v.streaming);
                let is_live = is_here && state.streaming;
                // Stages make no join or leave sounds, and Discord's stop past 25 people in the channel.
                let crowded = states.iter().filter(|v| v.channel_id == ours).count() > sounds::CUES_UP_TO;
                let silent = crowded || self.call.as_ref().is_some_and(|c| c.channel.raw_type == 13);
                if let Some(cue) = sounds::member_cue(mine, was_here, is_here).filter(|_| !silent) {
                    sounds::play(cue);
                } else if !mine && !was_live && is_live {
                    sounds::play(sounds::Cue::StreamStarted);
                }
                let live_key = state.channel_id.as_ref().filter(|_| state.streaming).map(|c| match &state.guild_id {
                    Some(guild) => format!("guild:{guild}:{c}:{}", state.user_id),
                    None => format!("call:{c}:{}", state.user_id),
                });
                let ended = |key: &String| stream_ended(key, &state.user_id, live_key.as_deref());
                self.stream_live_since.retain(|key, _| !ended(key));
                self.stream_paused.retain(|key| !ended(key));
                self.stream_viewers.retain(|key, _| !ended(key));
                if let Some(key) = live_key {
                    self.stream_live_since.entry(key).or_insert_with(Instant::now);
                }
                let started = (!mine && !was_live && is_live).then(|| state.user_id.clone());
                let (before, now) = (states.iter().find(|v| v.user_id == state.user_id).cloned(), state.clone());
                upsert_voice_state(states, state);
                self.on_voice_state_changed(before.as_ref(), &now, cx);
                if let Some(streamer) = started {
                    self.overlay_stream_started(&streamer, cx);
                    self.watch_if_asked(&streamer, cx);
                    self.auto_watch(streamer, cx);
                }
            }
            Event::Call { channel_id, ringing, region } => {
                self.stage_ui.calls_out.remove(&channel_id);
                self.stage_ui.call_regions.insert(channel_id.clone(), region);
                self.on_dm_call(channel_id, ringing, cx);
            }
            Event::CallEnded { channel_id, unavailable } => self.on_dm_call_ended(&channel_id, unavailable, cx),
            Event::VoiceServer(_) => {}
            Event::ActivityInstance(instance) => self.on_activity_instance(instance, cx),
            Event::VoiceEffect(effect) => self.on_voice_effect(effect, cx),
            Event::SoundboardSounds { guild_id, sounds, all } => self.soundboard.store_sounds(guild_id, sounds, all),
            Event::SoundboardSoundDelete { guild_id, sound_id } => self.soundboard.remove_sound(&guild_id, &sound_id),
            Event::StageInstance { guild_id, channel_id, instance } => {
                self.on_stage_started(&guild_id, instance.as_ref(), cx);
                if let Some(guild) = self.guilds.iter_mut().find(|g| g.id == guild_id) {
                    guild.stage_instances.retain(|s| s.channel_id != channel_id);
                    guild.stage_instances.extend(instance);
                }
            }
            Event::VoiceStartTimes { guild_id, times, all } => {
                if all
                    && let Some(guild) = self.guilds.iter().find(|g| g.id == guild_id)
                {
                    for channel in &guild.channels {
                        self.voice_start.remove(&channel.id);
                    }
                }
                for (channel, start) in times {
                    match start {
                        Some(start) => self.voice_start.insert(channel, start),
                        None => self.voice_start.remove(&channel),
                    };
                }
            }
            Event::VoiceStatuses { guild_id, statuses, all } => self.on_voice_statuses(&guild_id, statuses, all, cx),
            Event::StreamUpdate { key, viewers, paused } => {
                match paused {
                    true => self.stream_paused.insert(key.clone()),
                    false => self.stream_paused.remove(&key),
                };
                let before = self.stream_viewers.get(&key).map_or(0, Vec::len);
                if self.in_stream(&key)
                    && let Some(cue) = sounds::viewer_cue(before, viewers.len())
                {
                    sounds::play(cue);
                }
                self.stream_viewers.insert(key, viewers);
            }
            Event::StreamDelete { key } => {
                self.stream_viewers.remove(&key);
                self.stream_paused.remove(&key);
            }
            Event::Disconnected(_) => {
                self.splash_stage("Reconnecting…", cx);
                self.status = Status::Reconnecting;
                self.connection_lost(cx);
            }
            Event::Stopped(reason) => {
                self.status = Status::Stopped;
                self.connection_stopped(reason, cx);
            }
            Event::Resumed => {
                self.status = Status::Online;
                self.connection_restored(cx);
                self.command_picker.mark_indexes_stale();
                self.resubscribe();
                self.publish_presence();
            }
            Event::AuthFailed => self.verify_rejected_token(cx),
            Event::InteractionCreate { nonce, id } => self.on_interaction_create(nonce, id, cx),
            Event::InteractionSuccess { nonce } => self.on_interaction_success(nonce, cx),
            Event::InteractionFailure { nonce, reason_code } => {
                self.autocomplete_failed(&nonce, cx);
                self.on_interaction_failed(&nonce, reason_code.unwrap_or(0), cx);
                self.interaction_failed(&nonce, reason_code, cx);
            }
            Event::ModalCreate(modal) => self.open_app_modal(modal, cx),
            Event::Autocomplete { nonce, choices } => self.on_autocomplete(nonce, choices, cx),
        }
    }
    fn after_events(&mut self, cx: &mut Context<Self>) {
        self.resolve_voice_users(cx);
        self.refresh_ringing(cx);
        self.refresh_stream_previews(cx);
        self.refresh_avatar_colors(cx);
        self.update_badge();
        // lint-allow(global-notify): a gateway event can change the servers, channels, feed, members and calls that every column draws
        cx.notify();
    }
    // READY's voice states carry only user ids: fill them from members we know, and ask the
    // gateway once for the rest so every voice row and tile shows the real name and avatar. Says whether any
    // voice state gained its user.
    pub(crate) fn resolve_voice_users(&mut self, cx: &mut Context<Self>) -> bool {
        let unresolved = |this: &Self| this.dm_voice.iter().chain(this.guilds.iter().flat_map(|g| &g.voice_states)).filter(|v| v.user.is_none()).count();
        let before = unresolved(self);
        // Copying every known user is the costly part; most events leave no DM voice state without its user.
        let known: Vec<User> = match self.dm_voice.iter().any(|v| v.user.is_none()) {
            true => self.known_users(cx).into_iter().chain(self.me.clone()).collect(),
            false => Vec::new(),
        };
        for state in self.dm_voice.iter_mut().filter(|v| v.user.is_none()) {
            state.user = known.iter().find(|u| u.id == state.user_id).cloned();
        }
        let mut missing: Vec<(String, String)> = Vec::new();
        for guild in &mut self.guilds {
            let known = self.members.read(cx).by_guild.get(&guild.id);
            for state in guild.voice_states.iter_mut().filter(|v| v.user.is_none()) {
                match known.and_then(|k| k.get(&state.user_id)) {
                    Some(user) => state.user = Some(user.clone()),
                    None if self.requested_members.insert((guild.id.clone(), state.user_id.clone())) => missing.push((guild.id.clone(), state.user_id.clone())),
                    None => {}
                }
            }
        }
        let resolved = unresolved(self) < before;
        let Some(client) = &self.client else { return resolved };
        let mut by_guild: HashMap<String, Vec<String>> = HashMap::new();
        for (guild_id, user_id) in missing {
            by_guild.entry(guild_id).or_default().push(user_id);
        }
        for (guild_id, ids) in by_guild {
            for chunk in ids.chunks(100) {
                client.request_members(&guild_id, chunk.to_vec());
            }
        }
        resolved
    }
    // Names copied into the feeds redraw through the members store, which the feed reads (feed_tables). Voice rows
    // and tiles show in several columns, and a voice state gaining its user is rare: then the whole app redraws.
    fn after_member_change(&mut self, cx: &mut Context<Self>) {
        if self.resolve_voice_users(cx) {
            // lint-allow(global-notify): voice rows and call tiles draw in the sidebar, the main column and the call window
            cx.notify();
        }
    }
    pub(crate) fn on_message(&mut self, message: Message, cx: &mut Context<Self>) {
        self.note_message_sent(&message, cx);
        self.on_post_message(&message);
        self.note_thread_line(&message, cx);
        let channel_id = message.channel_id.clone();
        let mine = self.me.as_ref().is_some_and(|me| me.id == message.author.id);
        let is_open = self.channel.as_ref().is_some_and(|c| c.id == channel_id);
        if let Ok(id) = message.id.parse() {
            self.last_message.insert(channel_id.clone(), id);
            // Sending reads the channel up to our message, as Discord's server does; without it our own
            // message would mark the DM unread and raise its tile in the rail.
            if mine {
                self.read_states.entry(channel_id.clone()).or_default().last_read = id;
                // Posting reads the channel, and the NEW line goes, as in Discord.
                if is_open {
                    self.unread_marker = None;
                }
            }
        }
        if let (Some(guild_id), Some(roles)) = (&message.guild_id, &message.roles)
            && self.members.read(cx).roles.get(guild_id).and_then(|r| r.get(&message.author.id)) != Some(roles)
        {
            crate::members::Members::write(&self.members, cx, |m| {
                m.roles.entry(guild_id.clone()).or_default().insert(message.author.id.clone(), roles.clone());
            });
        }
        if let Some(typers) = self.typing.get_mut(&channel_id) {
            typers.retain(|t| t.user_id != message.author.id);
        }
        let own_send = self.feeds.get(&channel_id).is_some_and(|f| f.messages.iter().any(|m| m.state != SendState::Sent && m.nonce.is_some() && m.nonce == message.nonce));
        let is_dm = self.dms.iter().any(|d| d.id == channel_id);
        let hidden = self.hidden_author(&message.author.id).is_some();
        if !hidden {
            self.note_call_message(&message, own_send, cx);
        }
        // Open but scrolled up, or behind another window, isn't read.
        let reading = is_open && self.window_active && !self.scrolled_up;
        if !reading && !hidden {
            self.count_message(&message, cx);
        }
        self.speak_tts(&message, is_open, mine, cx);
        let kind = self.notify_kind(&message, is_open && self.window_active, cx);
        if is_open && self.window_active && self.prefs.message_here_sound && self.notify_kind(&message, false, cx) != notify::Notify::None {
            sounds::play(sounds::Cue::MessageHere);
        }
        if kind != notify::Notify::None {
            self.overlay_message(&message, cx);
            self.message_cue(is_dm, &channel_id);
            if !self.window_active || !is_open {
                self.notify(&message, cx);
            }
        }
        if let Some(pos) = self.dms.iter().position(|d| d.id == channel_id) {
            let dm = self.dms.remove(pos);
            self.dms.insert(0, dm);
        }
        // An app's reply to our command takes its "is thinking…" stand-in's place.
        let nonce = self.interaction_reply_nonce(&message).or_else(|| message.nonce.clone());
        let on_screen = self.feed_on_screen(&channel_id);
        let Some(feed) = self.feeds.get_mut(&channel_id) else { return };
        // Our own optimistic copy, sent with this nonce: swap in the real one in place.
        if let Some(pending) = Arc::make_mut(&mut feed.messages).iter_mut().find(|m| m.state != SendState::Sent && m.nonce.is_some() && m.nonce == nonce) {
            *pending = message;
            return;
        }
        if feed.messages.iter().any(|m| m.id == message.id) || feed.held_back(&message) {
            return;
        }
        let at = feed.messages.len();
        Arc::make_mut(&mut feed.messages).push(message.clone());
        if !on_screen {
            trim_unseen(feed);
        }
        if is_open {
            self.arrivals.borrow_mut().fresh.insert(crate::chat::row_motion::arrival_key(&message).to_owned());
            self.list.splice(at..at, 1);
            self.ack_open(cx);
        }
    }
    pub(crate) fn on_typing(&mut self, channel_id: String, user_id: String, name: Option<String>, cx: &mut Context<Self>) {
        if self.me.as_ref().is_some_and(|me| me.id == user_id) {
            return;
        }
        let name = name.unwrap_or_else(|| self.user_name(&user_id, cx));
        let typers = self.typing.entry(channel_id.clone()).or_default();
        typers.retain(|t| t.user_id != user_id);
        typers.push(Typer { user_id, name, until: Instant::now() + TYPING_TTL });
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(TYPING_TTL).await;
            this.update(cx, |this, cx| this.redraw_spots(this.typing_spots(&channel_id), cx)).ok();
        })
        // lint-allow(detached-task): one TYPING_TTL timer, then it ends
        .detach();
    }
}

// Messages a feed nobody is looking at keeps: two of Discord's pages. Without a cap a loaded feed in a busy
// channel grows by every message for the whole session; trimmed, scrolling back fetches the history again.
const KEEP_UNSEEN: usize = 100;

// The same for a channel being left, with where it was scrolled to and some above it kept.
pub(crate) fn trim_left(feed: &mut Feed, anchor: Option<&str>) {
    let at = anchor.and_then(|id| feed.messages.iter().position(|m| m.id == id));
    let below = at.map_or(0, |at| feed.messages.len() - at + KEEP_UNSEEN / 2);
    trim_to(feed, below.max(KEEP_UNSEEN));
}

fn trim_unseen(feed: &mut Feed) {
    trim_to(feed, KEEP_UNSEEN);
}

fn trim_to(feed: &mut Feed, keep: usize) {
    let excess = feed.messages.len().saturating_sub(keep);
    if excess == 0 {
        return;
    }
    Arc::make_mut(&mut feed.messages).drain(..excess);
    feed.has_more = true;
}

// Whether `key` is one of `user_id`'s streams other than `live`, the one they're still streaming (if any).
fn stream_ended(key: &str, user_id: &str, live: Option<&str>) -> bool {
    key.rsplit(':').next() == Some(user_id) && Some(key) != live
}

// The entries a member list op writes; a delete writes none.
fn list_op_items(op: &ListOp) -> &[ListItem] {
    match op {
        ListOp::Sync { items, .. } => items,
        ListOp::Insert { item, .. } | ListOp::Update { item, .. } => std::slice::from_ref(item),
        ListOp::Delete { .. } => &[],
    }
}

#[cfg(test)]
mod list_op_tests {
    use super::list_op_items;
    use crate::discord::{ListItem, ListOp};

    #[test]
    fn list_ops_yield_only_what_they_write() {
        let group = || ListItem::Group { id: "online".into(), count: 1 };
        assert_eq!(list_op_items(&ListOp::Sync { start: 0, items: vec![group(), group()] }).len(), 2);
        assert_eq!(list_op_items(&ListOp::Update { index: 3, item: group() }).len(), 1);
        assert!(list_op_items(&ListOp::Delete { index: 0 }).is_empty());
    }
}

#[cfg(test)]
mod stream_tests {
    use std::collections::HashMap;

    use super::stream_ended;

    #[test]
    fn ended_streams_forget_their_viewers() {
        let mut viewers = HashMap::from([
            ("guild:g:yesterday:me".to_owned(), vec!["old".to_owned()]),
            ("guild:g:lobby:me".to_owned(), vec!["new".to_owned()]),
            ("guild:g:lobby:someone".to_owned(), vec!["them".to_owned()]),
        ]);
        viewers.retain(|key, _| !stream_ended(key, "me", Some("guild:g:lobby:me")));
        assert_eq!(viewers.get("guild:g:yesterday:me"), None, "a stream that ended keeps no viewers");
        assert!(viewers.contains_key("guild:g:lobby:me") && viewers.contains_key("guild:g:lobby:someone"));
        viewers.retain(|key, _| !stream_ended(key, "me", None));
        assert_eq!(viewers.len(), 1);
        // A user id that's only the tail of another doesn't match.
        assert!(!stream_ended("guild:g:lobby:12me", "me", None));
    }
}

#[cfg(test)]
mod trim_tests {
    use std::sync::Arc;

    use super::{Feed, KEEP_UNSEEN, trim_left, trim_unseen};
    use crate::discord::Message;

    #[test]
    fn an_unseen_feed_keeps_its_newest_two_pages() {
        let message = |id: usize| Message { id: id.to_string(), ..Default::default() };
        let mut feed = Feed { messages: Arc::new((0..KEEP_UNSEEN + 7).map(message).collect()), loaded: true, ..Default::default() };
        trim_unseen(&mut feed);
        assert_eq!(feed.messages.len(), KEEP_UNSEEN);
        assert_eq!(feed.messages[0].id, "7", "the oldest go");
        assert!(feed.has_more, "scrolling back fetches them again");
        let mut left = Feed { messages: Arc::new((0..500).map(message).collect()), loaded: true, ..Default::default() };
        trim_left(&mut left, Some("300"));
        assert_eq!(left.messages[0].id, "250", "what was on screen stays");
        trim_left(&mut left, None);
        assert_eq!(left.messages.len(), KEEP_UNSEEN);
        let mut short = Feed { messages: Arc::new((0..3).map(message).collect()), ..Default::default() };
        trim_unseen(&mut short);
        assert!(short.messages.len() == 3 && !short.has_more, "a short feed is left alone");
    }
}
