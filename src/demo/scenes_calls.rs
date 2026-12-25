use super::*;

pub(super) fn call_scenes(waffle: &mut Waffle, scene: &str, window: &mut Window, cx: &mut Context<Waffle>) {
    match scene {
        s if OVERLAY_SCENES.contains(&s) => demo_overlay_scene(waffle, s, window, cx),
        s if SOCIAL_SCENES.contains(&s) => demo_social(waffle, s, window, cx),
        s if super::scenes_parity::PARITY_SCENES.contains(&s) => super::scenes_parity::demo_parity(waffle, s, window, cx),
        "active-now" | "active-now-empty" => demo_active_now(waffle, scene == "active-now-empty", cx),
        // The illustrated empty states (docs/illustrations.md), one scene each.
        "friends-empty" | "friends-all-empty" | "friends-pending-empty" | "friends-blocked-empty" => {
            match scene {
                "friends-empty" => waffle.presences.update(cx, |p, cx| p.reset([], cx)),
                _ => waffle.relationships.clear(),
            }
            waffle.restore = None;
            waffle.open_home(cx);
            waffle.friends_tab = match scene {
                "friends-all-empty" => crate::home::FriendsTab::All,
                "friends-pending-empty" => crate::home::FriendsTab::Pending,
                "friends-blocked-empty" => crate::home::FriendsTab::Blocked,
                _ => crate::home::FriendsTab::Online,
            };
        }
        "pins-empty" => waffle.pins = Some(Some(Ok(Vec::new()))),
        "search-indexing" | "search-failed" => waffle.right_panel = crate::RightPanel::Search(Box::new(crate::search_results::Results::demo_waiting(scene == "search-failed"))),
        "search-empty" => waffle.right_panel = crate::RightPanel::Search(Box::new(crate::search_results::Results::demo(Vec::new(), 0, 0))),
        "inbox-empty" | "inbox-unreads-empty" => {
            waffle.inbox = Some(Some(Ok(Vec::new())));
            waffle.inbox_tab = if scene == "inbox-empty" { crate::inbox::InboxTab::Mentions } else { crate::inbox::InboxTab::Unreads };
            waffle.inbox_open = true;
        }
        "forum-empty" => {
            let forum = channel("forum", "ideas", ChannelKind::Forum, Some("c0"));
            waffle.forums.insert(forum.id.clone(), crate::forum::ForumState::default());
            waffle.channel = Some(forum);
        }
        "load-failed" => {
            waffle.feeds.insert("general".into(), Feed { error: Some("Discord didn't answer in time. Check your connection and try again.".into()), ..Default::default() });
        }
        // The DM list with its first two conversations pinned into their own section.
        "home-pinned" => {
            waffle.restore = None;
            let pins = waffle.dms.iter().take(2).map(|c| (c.id.clone(), crate::discord::ChannelSettings { flags: crate::discord::channel_flag::FAVORITED, ..Default::default() })).collect();
            waffle.guild_settings.insert("@me".into(), crate::discord::GuildSettings { channels: pins, ..Default::default() });
            waffle.open_home(cx);
        }
        // Lounge's join screen, not in the call, with moss lantern live and a preview fetched.
        "voice-join" => {
            waffle.restore = None;
            let Some(lounge) = waffle.guild().and_then(|g| g.channels.iter().find(|c| c.id == "lounge").cloned()) else { return };
            waffle.stream_previews.insert("12582912".into(), (crate::illustration::Illustration::FriendsOnline.path().into(), std::time::Instant::now() + std::time::Duration::from_secs(3600), 0));
            waffle.stage_ui.join = Some(lounge);
            waffle.call_view = true;
        }
        // Offline: the connecting screen after the grace period, the trouble line from 10s; `reconnected`
        // comes back after 4s and fades to the app.
        "reconnecting" | "reconnected" => {
            waffle.on_event(Event::Disconnected("demo".into()), cx);
            if scene == "reconnected" {
                cx.spawn(async |this, cx| {
                    cx.background_executor().timer(std::time::Duration::from_secs(4)).await;
                    this.update(cx, |this, cx| this.on_event(Event::Resumed, cx)).ok();
                })
                // lint-allow(detached-task): one demo timer, then it ends
                .detach();
            }
        }
        // On lounge's join screen, then Server Guide: the guide takes the main column.
        "voice-join-guide" => {
            let Some(lounge) = waffle.guild().and_then(|g| g.channels.iter().find(|c| c.id == "lounge").cloned()) else { return };
            waffle.stage_ui.join = Some(lounge);
            waffle.call_view = true;
            waffle.open_guild_page(crate::joining::GuildPage::Guide, cx);
        }
        "home" | "add-friend" => {
            waffle.restore = None;
            waffle.open_home(cx);
            if scene == "add-friend" {
                waffle.friends_tab = crate::home::FriendsTab::AddFriend;
            }
        }
        // One DM per presence, so each status mark shows its cutout on the sidebar.
        // "presence-morph" walks juniper through every status, so each mark morphs into the next.
        "home-presence" | "presence-morph" => {
            let people = [("12582912", "moss lantern", Presence_::Idle, false), ("16777216", "toma reed", Presence_::Dnd, false), ("25165824", "ferris", Presence_::Offline, false), ("33554432", "pip", Presence_::Online, true), ("41943040", "juniper", Presence_::Online, false)];
            for (id, name, status, streaming) in people {
                let mut dm = waffle.dms[0].clone();
                dm.id = format!("dm-{id}");
                dm.name = name.into();
                dm.recipient = Some(user(id, name));
                waffle.dms.push(dm);
                waffle.presences.update(cx, |p, cx| p.set(id.into(), Presence { status, streaming, ..Default::default() }, cx));
            }
            // Every presence mark the DM list draws, typing included.
            let until = std::time::Instant::now() + std::time::Duration::from_secs(3600);
            waffle.typing.insert("dm-41943040".into(), vec![crate::Typer { user_id: "41943040".into(), name: "juniper".into(), until }]);
            if scene == "presence-morph" {
                demo_presence_morph(window, cx);
            }
            waffle.restore = None;
            waffle.open_home(cx);
        }
        "activity" | "activity-all" => {
            use crate::discord::{FeedEntry, FeedKind, Traits};
            let now = chrono::Utc::now().timestamp_millis();
            let entry = |id: &str, author: &str, kind, title: &str, hours: i64, traits| FeedEntry { id: id.into(), author_id: author.into(), participants: vec![author.into()], kind, title: title.into(), made: now - hours * 3_600_000, traits, ..Default::default() };
            let game = |id, author, (name, app_id): (&str, &str), hours, traits| FeedEntry { app_id: Some(app_id.into()), ..entry(id, author, FeedKind::PlayedGame, name, hours, traits) };
            demo_games(waffle, cx);
            waffle.activity_feed.entries = vec![
                // Live: the timer counts up from the status Apex's player set.
                game("a1", "12582912", APEX, 0, Traits { live: true, ..Default::default() }),
                game("a2", "8388608", HADES, 26, Traits { streak_days: Some(6), first_time: true, ..Default::default() }),
                FeedEntry { image: Some("demo/banner.png".into()), episode: Some("Season 1, Episode 12".into()), ..entry("a3", "4194304", FeedKind::WatchedMedia, "Frieren: Beyond Journey's End", 3, Traits::default()) },
                game("a4", "25165824", FACTORIO, 2, Traits { marathon: true, duration_secs: Some(6 * 3600), trending: true, ..Default::default() }),
                // No application: the card keeps its placeholder art.
                entry("a5", "16777216", FeedKind::PlayedGame, "The Legend of Heroes: Trails through Daybreak II", 30, Traits::default()),
            ];
            waffle.activity_feed.expanded = scene == "activity-all";
        }
        // Unread DMs stack under Home on the rail: Wren with one message, a group-less second with 12.
        "rail-dms" => {
            let mut ani = waffle.dms[0].clone();
            ani.id = "dm2".into();
            ani.recipient = Some(user("16777216", "toma reed"));
            waffle.dms.push(ani);
            for (id, mentions) in [("dm", 1), ("dm2", 12)] {
                waffle.last_message.insert(id.into(), 200);
                waffle.read_states.insert(id.into(), ReadState { last_read: 100, mentions });
            }
        }
        "folder" => {
            waffle.open_folders.insert("9".into());
        }
        "rail-dms-live" => {
            let mut ani = waffle.dms[0].clone();
            ani.id = "dm2".into();
            ani.recipient = Some(user("16777216", "toma reed"));
            waffle.dms.push(ani);
            cx.spawn_in(window, async move |this, cx| loop {
                for (id, last_read, mentions) in [("dm", 100, 1), ("dm2", 100, 3), ("dm", 200, 0), ("dm2", 200, 0)] {
                    cx.background_executor().timer(std::time::Duration::from_millis(1500)).await;
                    let alive = this.update(cx, |this, cx| {
                        this.last_message.insert(id.into(), 200);
                        this.read_states.insert(id.into(), ReadState { last_read, mentions });
                        cx.notify(); // lint-allow(hot-notify): one step per 1.5 s, and each step changes a rail unread badge
                    });
                    if alive.is_err() {
                        return;
                    }
                }
            })
            .detach(); // lint-allow(detached-task): the loop returns once the view is gone and the update fails
        }
        // Wren calls: the strip rings in her DM; "call-banner" takes the call while #general is open.
        // "call-dm": we're in Wren's call, its window floating over the DM; "call-dm-camera" with her camera on.
        "call-incoming" | "call-banner" | "call-joinable" | "call-dm" | "call-dm-camera" => demo_dm_call(waffle, scene, window, cx),
        // The foot of the sidebar stacked full (an update over the voice panel, then its disconnected
        // state), with the channel list scrolled so rows run under the header's blur.
        // The channel list resized back and forth, as if its edge were being dragged: the traffic lights
        // must hold still.
        "sidebar-resize" => {
            cx.spawn(async move |this, cx| {
                for step in 0.. {
                    cx.background_executor().timer(std::time::Duration::from_millis(16)).await;
                    let width = 240. + 80. * ((step as f32) / 30.).sin().abs();
                    if this.update(cx, |this, cx| {
                        this.channels_width = width;
                        cx.notify();
                    })
                    .is_err()
                    {
                        return;
                    }
                }
            })
            .detach(); // lint-allow(detached-task): the loop returns once the view is gone and the update fails
        }
        // Another client of ours took the call: the notice bar over the chat, with Reconnect.
        "voice-elsewhere" => {
            let channel = waffle.guilds.iter().flat_map(|g| &g.channels).find(|c| c.kind == crate::discord::ChannelKind::Voice).cloned();
            waffle.voice_notice = channel.map(|channel| crate::VoiceNotice { guild_id: Some("1".into()), channel, at: std::time::Instant::now(), why: crate::NoticeWhy::Elsewhere });
        }
        "sidebar-voice" | "sidebar-voice-error" | "sidebar-voice-solid" | "sidebar-voice-fullscreen" => {
            waffle.prefs.native_sidebar = scene != "sidebar-voice-solid";
            waffle.updates.status = crate::updater::Status::Ready(crate::updater::Staged::demo("0.8.0"));
            match scene {
                "sidebar-voice" | "sidebar-voice-solid" | "sidebar-voice-fullscreen" => demo_call(waffle),
                _ => waffle.voice_error = Some("Moved to a voice channel Waffle can't show".into()),
            }
            demo_games(waffle, cx);
            if let Some(guild) = waffle.guilds.iter_mut().find(|g| g.id == "1") {
                guild.channels.extend((1..=16).map(|n| channel(&format!("filler-{n}"), &format!("filler-{n}"), ChannelKind::Text, Some("c0"))));
            }
            // After the first layout: before it there is nothing to scroll, and the offset clamps to 0.
            if scene == "sidebar-voice-fullscreen" {
                window.toggle_fullscreen();
            }
            let list = waffle.channels_scroll.clone();
            window.on_next_frame(move |window, _| {
                list.set_offset(demo_at(0., -40.));
                window.refresh();
            });
        }
        // In hangout: both voice channels with a status (a custom emoji in study-hall's), the call header too.
        // `-set`: in hangout without one, so its row offers "Set a channel status".
        "voice-status" | "voice-status-set" => {
            demo_call(waffle);
            if scene == "voice-status" {
                let statuses = vec![("lounge".into(), "🎮 ranked grind, come through".into()), ("hub".into(), "finals week <:ferris:1> quiet please, cameras optional, snacks encouraged".into())];
                waffle.on_event(Event::VoiceStatuses { guild_id: "1".into(), statuses, all: true }, cx);
            }
        }
        // The status dialog empty, and `-long` with 480 characters typed: the counter showing 20 left.
        "voice-status-dialog" | "voice-status-dialog-long" => {
            demo_call(waffle);
            let Some(lounge) = waffle.guild().and_then(|g| g.channels.iter().find(|c| c.id == "lounge").cloned()) else { return };
            waffle.open_voice_status(&lounge, window, cx);
            if let Some(dialog) = waffle.voice_status_dialog.as_ref().filter(|_| scene == "voice-status-dialog-long") {
                let long = "lofi and bug fixing, drop in whenever ".repeat(13);
                dialog.input.update(cx, |state, cx| state.set_value(&long[..480], window, cx));
            }
        }
        "dm-empty" | "group-empty" | "group-start" | "group-mention" => demo_dm_start(waffle, scene, window, cx),
        "guard-slowmode" | "guard-slowmode-counting" | "guard-slowmode-queued" | "guard-immune" | "guard-no-permission" | "guard-timeout" | "guard-blocked-dm" => demo_guard(waffle, scene, window, cx),
        "requests" | "requests-spam" | "requests-empty" | "request-open" | "request-panel" | "request-panel-spam" => demo_requests(waffle, scene, window, cx),
        "group-dm" | "group-notices" | "group-picker" | "group-edit" | "group-leave" => demo_group(waffle, scene, window, cx),
        "stream-card" => {
            let key = "guild:1:lounge:12582912".to_owned();
            let blender = Activity { kind: ActivityKind::Playing, text: "Blender".into(), rest: Vec::new() };
            waffle.presences.update(cx, |p, cx| p.set("12582912".into(), Presence { status: Presence_::Online, custom: None, activity: Some(blender), ..Default::default() }, cx));
            let since = std::time::Instant::now().checked_sub(std::time::Duration::from_secs(24 * 60)).unwrap_or_else(std::time::Instant::now);
            waffle.stream_live_since.insert(key.clone(), since);
            waffle.on_event(Event::StreamUpdate { key, viewers: vec!["8388608".into(), "16777216".into(), "20971520".into(), "4194304".into()], paused: false }, cx);
            waffle.stream_card_hover = Some("stream-12582912".into());
        }
        "mod-view" => demo_mod_view(waffle, cx),
        "ban" => waffle.ask_ban("1".into(), "8388608".into(), "Wren".into(), window, cx),
        "ban-bulk" => crate::ban::demo_bulk(waffle, window, cx),
        "mod-view-loading" => demo_mod_view_loading(waffle, cx),
        "user-menu" => {
            demo_call(waffle);
            waffle.call_view = false;
            waffle.voice_user_menu("8388608", None, demo_at(300., 160.), cx);
        }
        "server-menu" => waffle.open_server_menu("1".into(), demo_at(60., 130.), false, cx),
        // Move server is entry 14 (the header and separators count); Folder is its first child.
        "server-menu-nested" => {
            waffle.open_server_menu("1".into(), demo_at(60., 130.), false, cx);
            waffle.open_submenus(vec![14, 0]);
        }
        s if ["invite-splash", "invite-plain", "invite-invalid", "invite-friend", "invite-group", "apply", "linked-role", "onboarding", "rules", "roles", "guide", "discovery"].iter().any(|p| s.starts_with(p)) => crate::joining::demo(waffle, scene, window, cx),
        // A Lottie sticker's row, one whose file is damaged, and an APNG one.
        "server-settings-stickers" => {
            let _ = crate::discord::DEMO_MEDIA.set(demo_media);
            crate::server_settings::demo::open(waffle, scene, window, cx);
        }
        "server-settings" | "server-settings-discovery" | "server-settings-audit-actions" | "server-settings-integration-bot" | "server-settings-public-profile" | "server-settings-transfer" | "server-settings-engagement" | "server-settings-roles" | "server-settings-role" | "server-settings-role-perms" | "server-settings-audit" | "server-settings-bans" | "server-settings-automod" | "server-settings-automod-edit" | "server-settings-welcome" | "server-settings-community" | "server-settings-community-setup" | "server-settings-invites" | "server-settings-dirty" | "server-settings-community-on" | "server-settings-template" | "server-settings-prune" | "server-settings-automod-words" | "server-settings-safety" | "server-settings-widget" | "server-settings-applications" | "server-settings-applications-new" | "server-settings-application" | "server-settings-integrations" | "server-settings-integration" | "server-settings-command-permissions" => crate::server_settings::demo::open(waffle, scene, window, cx),
        "server-settings-refused" | "server-settings-role-templates" | "server-settings-role-open-to-all" | "server-settings-ban-card" | "server-settings-engagement-large" | "server-settings-emoji-name" | "server-settings-sticker-upload" | "server-settings-sound-trim" => crate::server_settings::demo_more::open(waffle, scene, window, cx),
        "server-settings-role-members" | "server-settings-role-links" | "server-settings-role-link-add" | "server-settings-expressions" | "server-settings-view-as" => crate::server_settings::roles::demo(waffle, scene, window, cx),
        "server-settings-members" | "server-settings-members-new" | "server-settings-members-bulk" | "server-settings-members-filter" => demo_server_settings_members(waffle, scene, window, cx),
        "channel-settings" | "channel-settings-search" | "channel-settings-perms" | "channel-settings-voice" | "channel-settings-voice-perms" | "channel-settings-invites" | "channel-settings-dirty" | "channel-settings-forum" | "channel-settings-forum-tag" | "channel-settings-forum-tag-edit" | "channel-settings-member-add" | "channel-settings-private" | "channel-settings-effective" | "channel-settings-webhooks" => demo_channel_settings(waffle, scene, window, cx),
        "nav-pins" => demo_pins(waffle, window, cx),
        "crop" => waffle.crop_picture("assets/demo/banner.png".into(), crate::ui::CropMask::Circle, (1024, 1024), |_, _, _| {}, cx),
        "crop-banner" => waffle.crop_picture("assets/demo/banner.png".into(), crate::ui::CropMask::Ratio(16. / 9.), (960, 540), |_, _, _| {}, cx),
        "forum" | "forum-gallery" | "forum-search" | "forum-sort" | "forum-new-post" | "forum-new-post-tags" | "forum-post" => crate::forum::demo::open(waffle, scene, window, cx),
        "channel-menu" => {
            let general = waffle.guild().and_then(|g| g.channels.iter().find(|c| c.id == "general").cloned());
            if let Some(channel) = general {
                waffle.open_channel_menu(channel, "1".into(), demo_at(200., 170.), cx);
            }
        }
        // Age-restricted #general: the gate, then the same for an account Discord marked under 18.
        // Asked once the last Security Actions pause is lifted.
        "add-app" | "add-app-grant" => waffle.demo_add_app(scene == "add-app-grant", cx),
        "security-resolve" => waffle.open_resolve("1".into(), cx),
        "age-gate" | "age-gate-underage" | "age-gate-server" => {
            if let Some(channel) = waffle.guilds.iter_mut().find(|g| g.id == "1").and_then(|g| g.channels.iter_mut().find(|c| c.id == "general")) {
                channel.props.nsfw = true;
                let channel = channel.clone();
                waffle.my_account.nsfw_allowed = (scene == "age-gate-underage").then_some(false);
                if let Some(guild) = waffle.guilds.iter_mut().find(|g| g.id == "1" && scene == "age-gate-server") {
                    guild.nsfw_level = 3;
                }
                waffle.open_channel(channel, window, cx);
            }
        }
        "message-menu" => {
            let message = waffle.feeds.get("general").and_then(|f| f.messages.iter().find(|m| m.author.id == "8388608").cloned());
            if let Some(message) = message {
                waffle.open_message_menu(message, demo_at(700., 260.), cx);
            }
        }
        // Fixture sources rather than the real listing, which would ask for Screen Recording access.
        // share-window remembers a closed Figma window, so a sibling is preselected.
        "share" | "share-window" | "share-notify" => {
            demo_call(waffle);
            if let Some(guild) = waffle.guilds.iter_mut().find(|g| scene == "share-notify" && g.id == "1") {
                guild.member_count = 40;
            }
            if scene == "share-window" {
                waffle.prefs.last_share = Some(crate::go_live::LastShare::Window { id: 99, pid: 501, app_name: "Figma".into() });
            }
            let window = |id, pid, app: &str, title: &str| crate::voice::ShareableWindow { id, title: title.into(), app_name: app.into(), pid };
            let windows = vec![
                window(1, 500, "Safari", "Waffle: a Discord client in Rust with gpui, the full and very long window title of a pull request"),
                window(2, 501, "Figma", "Go Live picker"),
                window(3, 502, "Terminal", "zsh"),
                window(4, 503, "Notes", "N"),
            ];
            let screen = |id, name: &str| crate::voice::ShareableScreen { id, name: name.into(), width: 1512, height: 982 };
            waffle.empty_share_picker(cx);
            waffle.list_shareables(Ok(windows), Ok(vec![screen(1, "Screen 1"), screen(2, "Screen 2")]), cx);
        }
        // Three streams (one watched at 4:3, so focus letterboxes it; one unopened; our own) and two
        // cameras: the grid's order, chips and Watch, focus and full screen. Ended adds two ended
        // streams' cards: one streamer still in the call, one who left.
        "call-streams" | "call-streams-ended" | "call-streams-focus" | "call-streams-strip" | "call-streams-full" | "call-streams-failed" | "call-streams-reconnecting" | "call-streams-issues" | "call-streams-hidden" | "call-streams-paused" => {
            demo_call(waffle);
            waffle.call_pointer_inside = true;
            if let Some(guild) = waffle.guilds.iter_mut().find(|g| g.id == "1") {
                for state in guild.voice_states.iter_mut() {
                    match state.user_id.as_str() {
                        "16777216" | "4194304" => state.streaming = true,
                        "20971520" | "8388608" => state.camera = true,
                        _ => {}
                    }
                }
            }
            if let Some(call) = waffle.call.as_mut() {
                call.watching.push(crate::Watching::new("12582912".into(), Some(demo_frame(1440, 1080, 40)), None));
                call.self_view = Some((demo_frame(1280, 720, 200), std::time::Instant::now()));
                call.cameras.insert("20971520".into(), demo_frame(640, 480, 120));
                call.cameras.insert("8388608".into(), demo_frame(640, 360, 230));
                if scene == "call-streams-ended" {
                    call.ended = vec!["20971520".into(), "99".into()];
                }
                // The watched stream's states, and every issue a tile can carry: ours (4194304) and our camera
                // (shown here on Wren's tile key, as a viewer would see a 2012 on a camera that never arrived).
                use crate::voice::issues::*;
                match scene {
                    "call-streams-failed" => call.watching[0].state = crate::WatchState::Failed(crate::STREAM_FAILED_TO_START),
                    "call-streams-reconnecting" => {
                        call.watching[0].state = crate::WatchState::Reconnecting;
                        call.watching[0].frame = None;
                    }
                    "call-streams-issues" => {
                        call.watching[0].state = crate::WatchState::Active;
                        let now = std::time::Instant::now();
                        call.watching[0].arrivals = (0..60).map(|i| now - std::time::Duration::from_millis(i * 33)).rev().collect();
                        for code in [STREAM_SEND_NETWORK_QUALITY, SOUNDSHARE_FAILED] {
                            call.issues.insert(("4194304".into(), code));
                        }
                        call.issues.insert(("12582912".into(), STREAM_VIEW_HIGH_PACKET_LOSS));
                        call.issues.insert(("camera:8388608".into(), RECEIVER_READY_TIMEOUT));
                    }
                    _ => {}
                }
            }
            // Both sides of a paused Go Live: the stream we watch and our own.
            if scene == "call-streams-paused" {
                waffle.stream_paused.extend(["guild:1:lounge:12582912".to_owned(), "guild:1:lounge:4194304".to_owned()]);
            }
            if scene == "call-streams-hidden" {
                waffle.prefs.hidden_self_streams.push("lounge".into());
            }
            if !matches!(scene, "call-streams" | "call-streams-ended" | "call-streams-failed" | "call-streams-reconnecting" | "call-streams-issues" | "call-streams-hidden" | "call-streams-paused") {
                waffle.call_focus = Some("stream:12582912".into());
                // Holds the chrome up for the first half minute, as if the pointer had just moved.
                waffle.call_pointer_at = std::time::Instant::now() + std::time::Duration::from_secs(30);
            }
            waffle.stage_ui.strip_hidden = scene != "call-streams-strip";
            if scene == "call-streams-full" {
                waffle.set_call_fullscreen(true, window, cx);
            }
        }
        // Discord's camera preview before the camera turns on.
        "camera-preview" => {
            demo_call(waffle);
            waffle.demo_preview_camera(cx);
        }
        // A game on the call's stage, for checking what draws over it and how it resizes: a WebGL scene that
        // answers every pointer move, as a game does.
        "call-activity" => {
            demo_call(waffle);
            waffle.demo_activity("https://threejs.org/examples/webgl_animation_keyframes.html", window, cx);
        }
        // Text chat in the voice channel we're in: the sidebar's rows, the stage's message previews (with a
        // mention, or unread only) and the chat open beside the call.
        "sidebar-voice-chat" | "call-previews" | "call-previews-unread" | "call-chat" => demo_voice_chat(waffle, scene, window, cx),
        "call" | "call-info" | "call-noise" | "call-devices" | "call-watch" | "call-focus" | "call-popout" | "call-person" | "call-alone" | "call-join" | "call-muted" | "call-idle" | "call-silent" | "call-leave-menu" | "call-limit" | "call-stream-menu" | "pip" | "pip-own" | "pip-stack" => {
            demo_call(waffle);
            // As if the pointer just moved on the stage, so its chrome shows for the first half minute.
            waffle.call_pointer_inside = scene != "call-idle";
            if scene != "call-idle" {
                waffle.call_pointer_at = std::time::Instant::now() + std::time::Duration::from_secs(30);
            }
            match scene {
                // Wren and Bao on camera, Wren focused over the strip.
                "call-person" => {
                    if let Some(call) = waffle.call.as_mut() {
                        call.cameras.insert("8388608".into(), demo_frame(640, 360, 230));
                        call.cameras.insert("20971520".into(), demo_frame(640, 480, 120));
                    }
                    waffle.call_focus = Some("user:8388608".into());
                }
                // Everyone else gone: the entry tile offers Invite to Voice and Choose Activity.
                "call-alone" => {
                    if let Some(guild) = waffle.guilds.iter_mut().find(|g| g.id == "1") {
                        guild.voice_states.retain(|v| v.channel_id.as_deref() != Some("lounge") || v.user_id == "4194304");
                    }
                }
                // Left the call while looking at it: the channel's join screen.
                "call-join" => {
                    waffle.end_call(cx);
                }
                "call-muted" => waffle.muted = true,
                // The mic sends nothing and its warning was clicked: "We can't hear you!".
                "call-silent" => waffle.press_voice_warning(crate::call::SILENT_MIC, window, cx),
                // Disconnect right-clicked in the voice panel.
                "call-leave-menu" => waffle.open_leave_menu(demo_at(260., 700.), cx),
                // Lounge takes five: its row says how full it is.
                "call-limit" => {
                    for channel in waffle.guilds.iter_mut().flat_map(|g| &mut g.channels).filter(|c| c.id == "lounge") {
                        channel.props.user_limit = 5;
                    }
                }
                // The stream menu while watching moss lantern: mute, attenuation, pop out.
                "call-stream-menu" => {
                    if let Some(call) = waffle.call.as_mut() {
                        call.watching.push(crate::Watching::new("12582912".into(), demo_stream_picture(), None));
                    }
                    waffle.open_stream_menu(demo_at(400., 500.), cx);
                }
                "call-info" => waffle.voice_popover = Some(crate::call::VoicePopover::Connection),
                "call-noise" => waffle.voice_popover = Some(crate::call::VoicePopover::Noise),
                // Watching moss lantern's Go Live: the stream over the filmstrip.
                // The focused stream's stage popped out into its own window (the header's Pop Out).
                "call-popout" => {
                    if let Some(call) = waffle.call.as_mut() {
                        call.watching.push(crate::Watching::new("12582912".into(), demo_stream_picture(), None));
                    }
                    waffle.call_focus = Some("stream:12582912".into());
                    waffle.toggle_call_popout(cx);
                }
                "call-watch" | "call-focus" | "pip" => {
                    if let Some(call) = waffle.call.as_mut() {
                        // The PiP plays a 4:3 picture, to show it letterboxed inside its 16:9 frame; the stage plays a
                        // real capture.
                        let frame = match scene {
                            "pip" => Some(demo_frame(1440, 1080, 40)),
                            _ => demo_stream_picture(),
                        };
                        call.watching.push(crate::Watching::new("12582912".into(), frame, None));
                    }
                    // Reading #general meanwhile: the stream floats as a picture-in-picture.
                    waffle.call_view = scene != "pip";
                    // The stream clicked: it fills the stage over a strip of everyone else.
                    if scene == "call-focus" {
                        waffle.call_focus = Some("stream:12582912".into());
                    }
                }
                // Our own Go Live floating while we read #general, seven watching: three faces and a "+4".
                "pip-own" => {
                    if let Some(call) = waffle.call.as_mut() {
                        call.sharing = Some(crate::voice::GoLive::demo());
                        call.share_face = Some(crate::go_live::ShareFace { label: "Entire Screen".into(), icon: None, before: None });
                        call.self_view = Some((demo_frame(1280, 720, 200), std::time::Instant::now()));
                    }
                    let viewers = ["8388608", "16777216", "20971520", "12582912", "25165824", "33554432", "41943040"].map(String::from).to_vec();
                    waffle.on_event(Event::StreamUpdate { key: "guild:1:lounge:4194304".into(), viewers, paused: false }, cx);
                    waffle.call_view = false;
                }
                // Reading #general with our camera on and two Go Lives watched: the PiP stacks all three.
                "pip-stack" => {
                    if let Some(call) = waffle.call.as_mut() {
                        call.watching.push(crate::Watching::new("12582912".into(), Some(demo_frame(1440, 1080, 40)), None));
                        call.watching.push(crate::Watching::new("16777216".into(), Some(demo_frame(1280, 720, 90)), None));
                        call.camera_on = true;
                        call.cameras.insert("4194304".into(), demo_frame(640, 360, 200));
                    }
                    waffle.call_view = false;
                }
                "call-devices" => waffle.open_device_menu(crate::call::DeviceKind::Input, demo_at(260., 760.), cx),
                _ => {}
            }
        }
        // The soundboard over the call: favorites, frequently used, Night Owls' sounds, gpui's locked without
        // Nitro, Discord's own, quack playing. "soundboard-effect": Wren's quack rising on her tile.
        "soundboard" | "soundboard-effect" => {
            demo_call(waffle);
            waffle.call_pointer_inside = true;
            crate::soundboard::demo(waffle, scene == "soundboard", window, cx);
        }
        _ if scene.starts_with("stage") => demo_stage(waffle, scene, window, cx),
        _ => {}
    }
}

// Every 1.2s juniper's mark steps to the next status (typing, online, idle, dnd, offline, mobile, streaming).
fn demo_presence_morph(window: &mut Window, cx: &mut Context<Waffle>) {
    let steps = [(None, Presence_::Online, false, false), (None, Presence_::Idle, false, false), (None, Presence_::Dnd, false, false), (None, Presence_::Offline, false, false), (None, Presence_::Online, true, false), (None, Presence_::Online, false, true), (Some(()), Presence_::Online, false, false)];
    cx.spawn_in(window, async move |this, cx| loop {
        for (typing, status, mobile_only, streaming) in steps {
            cx.background_executor().timer(std::time::Duration::from_millis(1200)).await;
            let alive = this.update(cx, |this, cx| {
                let until = std::time::Instant::now() + std::time::Duration::from_secs(if typing.is_some() { 3600 } else { 0 });
                this.typing.insert("dm-41943040".into(), vec![crate::Typer { user_id: "41943040".into(), name: "juniper".into(), until }]);
                this.presences.update(cx, |p, cx| p.set("41943040".into(), Presence { status, mobile_only, streaming, ..Default::default() }, cx));
                this.redraw(crate::part::Column::Nav, cx);
            });
            if alive.is_err() {
                return;
            }
        }
    })
    .detach(); // lint-allow(detached-task): the loop returns once the view is gone and the update fails
}
