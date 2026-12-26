//! Signing in and handling gateway events.

use crate::*;
use servers::seed_read_states;

mod reconcile;
mod redraw;
mod servers;

impl Waffle {
    pub(crate) fn connect(&mut self, token: String, cx: &mut Context<Self>) {
        self.splash_stage("Signing in…", cx);
        let (client, mut events) = discord::connect(token.clone());
        self.token = Some(token);
        self.client = Some(client);
        self.watch_games(cx);
        self.watch_spotify(cx);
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
    // The gateway closed with 4004. Only a token the REST API also refuses is forgotten (that sends you to
    // sign in); anything else, a network error included, reconnects with the same token.
    pub(crate) fn verify_rejected_token(&mut self, cx: &mut Context<Self>) {
        let (Some(client), Some(token)) = (self.client.clone(), self.token.clone()) else { return self.sign_in(cx) };
        // A second 4004 before any READY: the token reads fine over REST but the gateway still refuses it.
        if std::mem::replace(&mut self.auth_retried, true) {
            return self.token_refused(cx);
        }
        self.status = Status::Reconnecting;
        cx.spawn(async move |this, cx| {
            let refused = client.call(crate::discord::Method::GET, "/users/@me".into(), None).await.err().is_some_and(|e| crate::discord::is_unauthorized(&e));
            this.update(cx, |this, cx| match refused {
                true => {
                    eprintln!("gateway: token refused (4004 and REST 401), signing out");
                    this.token_refused(cx);
                }
                false => {
                    eprintln!("gateway: 4004 but the token still works, reconnecting");
                    this.connect(token, cx);
                }
            })
            .ok();
        })
        // lint-allow(detached-task): one REST check of the token, then it ends
        .detach();
    }
    // The first launch keeps the account and asks to sign it in again; anywhere else it's forgotten.
    fn token_refused(&mut self, cx: &mut Context<Self>) {
        if !self.first_launch_refused(cx) {
            self.forget_rejected_account();
            self.sign_in(cx);
        }
    }
    pub(crate) fn sign_in(&mut self, cx: &mut Context<Self>) {
        self.first_launch_came_back(cx);
        // Signing in happens in the main window, so the splash steps aside.
        self.finish_splash(cx);
        self.client = None;
        self.token = None;
        self.me = None;
        self.channel = None;
        self.guilds.clear();
        self.dms.clear();
        self.dm_requests.clear();
        self.feeds.clear();
        self.settings = None;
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
            Event::UserSettings(changed) => {
                self.account_settings.apply(&changed);
                self.set_developer_mode(self.account_settings.developer_mode);
                // lint-allow(global-notify): account settings (developer mode and the rest) change menus and rows in every column
                cx.notify();
            }
            Event::Ready(ready) => {
                let ready = *ready;
                self.connection_restored(cx);
                self.channel_info_requested.clear();
                self.command_picker.mark_indexes_stale();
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
                self.load_reaction_frecency(cx);
                self.me = Some(ready.me);
                self.p2p_restore(cx);
                self.custom_status = ready.custom_status;
                self.expire_custom_status_later(cx);
                // The identify named no status and no activities.
                self.publish_presence();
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
                self.folders = ready.folders;
                (self.dm_requests, self.dms) = ready.dms.into_iter().partition(Channel::is_request);
                self.dms.sort_by_key(|c| std::cmp::Reverse(self.last_message.get(&c.id).copied().unwrap_or(0)));
                self.read_states = ready.read_states.into_iter().collect();
                self.relationships = ready.relationships;
                self.set_developer_mode(ready.developer_mode);
                self.account_settings = ready.account_settings;
                self.my_account = ready.my_account;
                self.guild_settings = ready.guild_settings.into_iter().collect();
                for guild in &self.guilds {
                    seed_read_states(&mut self.read_states, guild);
                }
                self.ignored = ready.ignored.into_iter().collect();
                self.presences.update(cx, |p, cx| p.reset(ready.presences, cx));
                self.status = Status::Online;
                self.load_activity_feed(cx);
                self.splash_ready(cx);
                self.first_launch_ready(cx);
                self.rejoin_after_restart(cx);
                self.load_favorites(cx);
                self.reconcile_ready(cx);
                self.catch_up_after_ready(cx);
            }
            Event::Batch(events) => {
                for event in events {
                    self.apply_event(event, cx);
                }
            }
            Event::ChannelUpsert { guild_id, channel } => self.channel_upsert(&guild_id, channel, cx),
            Event::ScheduledEvent(event) => {
                let Some(guild) = self.guilds.iter_mut().find(|g| g.id == event.guild_id) else { return };
                match guild.events.iter_mut().find(|e| e.id == event.id) {
                    // Updates carry neither the counts nor our own Interested: keep what we know.
                    Some(existing) => *existing = discord::ScheduledEvent { interested: existing.interested, me_interested: existing.me_interested, creator: event.creator.clone().or(existing.creator.take()), ..event },
                    None => guild.events.push(event),
                }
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
            Event::ScheduledEventUser { guild_id, event_id, user_id, added } => {
                let mine = self.me.as_ref().is_some_and(|me| me.id == user_id);
                // Our own Interested echoes back after the optimistic toggle already counted it.
                let echo = |e: &discord::ScheduledEvent| mine && e.me_interested == added;
                if let Some(event) = self.guilds.iter_mut().filter(|g| g.id == guild_id).flat_map(|g| g.events.iter_mut()).find(|e| e.id == event_id && !echo(e)) {
                    event.interested = if added { event.interested + 1 } else { event.interested.saturating_sub(1) };
                    if mine {
                        event.me_interested = added;
                    }
                }
            }
            Event::ForumUnreads { forum_id, counts } => self.on_forum_unreads(&forum_id, counts),
            Event::ForumPostCreated { forum_id, post_id, owner_id } => self.on_forum_post_created(&forum_id, post_id, &owner_id),
            Event::ChannelDelete { guild_id, id } => {
                if let Some(guild) = self.guilds.iter_mut().find(|g| g.id == guild_id) {
                    guild.channels.retain(|c| c.id != id);
                    guild.threads.retain(|c| c.id != id);
                }
                if self.channel.as_ref().is_some_and(|c| c.id == id) {
                    self.channel = None;
                }
            }
            Event::MemberUpdate { guild_id, user, roles, timed_out_until, membership } => {
                self.profile_changed(&user.id);
                if self.me.as_ref().is_some_and(|me| me.id == user.id)
                    && let Some(guild) = self.guilds.iter_mut().find(|g| g.id == guild_id)
                {
                    guild.my_roles = roles.clone();
                    guild.timed_out_until = timed_out_until;
                    guild.me = membership;
                }
                crate::members::Members::write(&self.members, cx, |m| {
                    m.roles.entry(guild_id.clone()).or_default().insert(user.id.clone(), roles);
                    m.by_guild.entry(guild_id.clone()).or_default().insert(user.id.clone(), user);
                });
                self.apply_members(&guild_id, cx);
            }
            Event::RelationshipChange { user_id, relationship } => {
                // An update may arrive without the user object; keep the one we have.
                let known = self.relationships.iter().find(|r| r.user.id == user_id).map(|r| r.user.clone());
                self.relationships.retain(|r| r.user.id != user_id);
                if let Some(mut relationship) = relationship {
                    if relationship.user.name.is_empty()
                        && let Some(user) = known
                    {
                        relationship.user = user;
                    }
                    self.relationships.push(relationship);
                }
            }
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
                let open = self.channel.as_mut().filter(|c| c.id == channel_id);
                for dm in self.dms.iter_mut().filter(|d| d.id == channel_id).chain(open) {
                    dm.recipients.retain(|r| r.id != user.id);
                    if added {
                        dm.recipients.push(user.clone());
                    }
                }
            }
            Event::ThreadJoined { id, joined } => {
                for thread in self.guilds.iter_mut().flat_map(|g| g.threads.iter_mut()).filter(|t| t.id == id) {
                    if let Some(meta) = thread.thread.as_mut() {
                        meta.joined = joined;
                    }
                }
            }
            Event::GuildSettings((key, settings)) => {
                self.guild_settings.insert(key, settings);
            }
            Event::GuildCreate(guild) => self.guild_created(guild, cx),
            Event::GuildDelete(id) => self.guild_removed(&id, cx),
            Event::GuildChange { guild_id, change } => self.guild_changed(&guild_id, change),
            Event::MeUpdate(user) => self.me = Some(user),
            Event::ThreadMember { id, muted, flags } => self.thread_member(&id, muted, flags),
            Event::ReactionsCleared { channel_id, message_id, emoji } => self.reactions_cleared(&channel_id, &message_id, emoji.as_ref()),
            Event::MessageCreate(message) => {
                self.watch_deferred(&message.id, message.flags, cx);
                self.offer_publish_bump(&message);
                self.on_message(*message, cx);
            }
            Event::MessageUpdate(patch) => {
                let (channel_id, id) = (patch["channel_id"].as_str().unwrap_or_default(), patch["id"].as_str().unwrap_or_default());
                if let Some(m) = self.message_mut(channel_id, id) {
                    discord::apply_update(m, &patch);
                }
                if let Some(flags) = self.message_mut(channel_id, id).map(|m| m.flags) {
                    self.watch_deferred(id, flags, cx);
                }
            }
            Event::MessageDelete { channel_id, id } => self.message_deleted(&channel_id, &id, cx),
            Event::Reaction { channel_id, message_id, user_id, emoji, added } => {
                let mine = self.me.as_ref().is_some_and(|me| me.id == user_id);
                // Our own echo while our requests for it are still going: what we last clicked stands.
                if !(mine && self.reaction_syncing(&message_id, &emoji)) {
                    self.reactors_changed(&message_id, &emoji, &user_id, added);
                    if let Some(m) = self.message_mut(&channel_id, &message_id) {
                        adjust_reaction(m, &emoji, added, mine, true);
                    }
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
            }
            Event::Typing { channel_id, user_id, name } => self.on_typing(channel_id, user_id, name, cx),
            Event::Presence { user_id, presence } => self.presences.update(cx, |p, cx| p.set(user_id, presence, cx)),
            // Taken at the top of on_event, before anything redraws.
            Event::MyPresence(_) => {}
            Event::MemberList { guild_id, groups, ops } => {
                // Only the presences these ops carry: the rest of the list holds older copies, which would undo
                // any PRESENCE_UPDATE that landed since.
                let written: Vec<discord::Member> = ops.iter().flat_map(list_op_items).filter_map(|i| if let ListItem::Member(m) = i { Some(m.clone()) } else { None }).collect();
                let fresh: Vec<(String, discord::Presence)> = written.iter().map(|m| (m.user.id.clone(), m.presence.clone())).collect();
                crate::members::Members::write(&self.members, cx, |store| {
                    if !groups.is_empty() {
                        store.groups.insert(guild_id.clone(), groups.into_iter().collect());
                    }
                    let list = store.lists.entry(guild_id.clone()).or_default();
                    for op in ops {
                        apply_list_op(list, op);
                    }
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
                    let roles = store.roles.entry(guild_id.clone()).or_default();
                    let known = store.by_guild.entry(guild_id.clone()).or_default();
                    for (user, member_roles) in members {
                        roles.insert(user.id.clone(), member_roles);
                        known.insert(user.id.clone(), user);
                    }
                });
                self.apply_members(&guild_id, cx);
                self.mod_view_members(&guild_id, facts);
            }
            Event::Ack { channel_id, message_id, manual: Some(mentions) } => {
                if self.channel.as_ref().is_some_and(|c| c.id == channel_id) {
                    self.unread_marker = Some(message_id);
                }
                self.read_states.insert(channel_id, ReadState { last_read: message_id, mentions });
            }
            Event::Ack { channel_id, message_id, manual: None } => {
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
                } else if was_live && !is_live && self.call.as_ref().is_some_and(|c| c.watched(&state.user_id).is_some()) {
                    sounds::play(sounds::Cue::StreamEnded);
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
                upsert_voice_state(states, state);
                if let Some(streamer) = started {
                    self.auto_watch(streamer, cx);
                }
            }
            Event::Call { channel_id, ringing } => self.on_dm_call(channel_id, ringing, cx),
            Event::CallEnded { channel_id } => self.on_dm_call_ended(&channel_id),
            Event::VoiceServer(_) => {}
            Event::ActivityInstance(instance) => self.on_activity_instance(instance, cx),
            Event::VoiceEffect(effect) => self.on_voice_effect(effect, cx),
            Event::SoundboardSounds { guild_id, sounds, all } => self.soundboard.store_sounds(guild_id, sounds, all),
            Event::SoundboardSoundDelete { guild_id, sound_id } => self.soundboard.remove_sound(&guild_id, &sound_id),
            Event::StageInstance { guild_id, channel_id, instance } => {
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
            Event::Resumed => {
                self.status = Status::Online;
                self.connection_restored(cx);
                self.command_picker.mark_indexes_stale();
                self.resubscribe();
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
        self.note_call_message(&message, own_send, cx);
        let is_dm = self.dms.iter().any(|d| d.id == channel_id);
        let hidden = self.hidden_author(&message.author.id).is_some();
        // Open but scrolled up, or behind another window, isn't read.
        let reading = is_open && self.window_active && !self.scrolled_up;
        if !reading && !hidden && self.counts_as_mention(&message, cx) {
            self.read_states.entry(channel_id.clone()).or_default().mentions += 1;
        }
        self.speak_tts(&message, is_open, mine, cx);
        let kind = self.notify_kind(&message, is_open && self.window_active, cx);
        if kind != notify::Notify::None {
            self.overlay_message(&message, cx);
            sounds::play(if is_dm { sounds::Cue::Message } else { sounds::Cue::Mention });
            if !self.window_active || !is_open {
                self.notify(&message);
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
        if feed.messages.iter().any(|m| m.id == message.id) {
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
