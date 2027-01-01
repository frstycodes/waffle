// The quick switcher, the bars over the channel list and folded categories.
use super::*;

pub(super) fn nav_scenes(waffle: &mut Waffle, scene: &str, window: &mut Window, cx: &mut Context<Waffle>) {
    match scene {
        // Nothing typed: where you've been, a draft, a mention and what's unread.
        "switcher-home" => {
            for id in ["media", "lounge", "dm", "general"] {
                waffle.places.visit(id, Some("1"));
            }
            waffle.drafts.set("long", Draft::new(&InputContent::new("half a thought"), None));
            waffle.last_message.extend([("staff".to_owned(), 300), ("media".to_owned(), 300)]);
            waffle.open_switcher(window, cx);
        }
        // A name typed; one kind of place behind its symbol; nothing by that name.
        "switcher-search" => switcher(waffle, "ge", window, cx),
        "switcher-people" => switcher(waffle, "@", window, cx),
        "switcher-voice" => switcher(waffle, "!", window, cx),
        "switcher-servers" => switcher(waffle, "*", window, cx),
        // An invite pasted; a game by name; games among everything else.
        "switcher-invite" => switcher(waffle, "discord.gg/waffle", window, cx),
        "switcher-games" | "switcher-games-beside" => {
            let typed = if scene == "switcher-games" { "$celeste" } else { "ge" };
            switcher(waffle, typed, window, cx);
            let game = |id: &str, name: &str, platforms: &[&'static str]| crate::discord::GameInfo { id: id.into(), name: name.into(), platforms: platforms.to_vec(), ..Default::default() };
            waffle.learn_games(vec![game("g1", "Celeste", &["Desktop", "Nintendo Switch"]), game("g2", "The Incredibly Long-Winded Adventures of a Very Small Fox", &["Desktop", "Xbox", "PlayStation"])]);
            waffle.show_switcher_games(typed.trim_start_matches('$').to_owned(), vec!["g1".into(), "g2".into()], cx);
        }
        "switcher-none" => switcher(waffle, "zzzz", window, cx),
        "favorites-picker" => waffle.open_favorite_picker(0, window, cx),
        // A long list with a mention far below the view, then one above it.
        "unread-below" | "unread-above" => {
            let last = scene == "unread-below";
            if let Some(guild) = waffle.guilds.iter_mut().find(|g| g.id == "1") {
                guild.channels.extend((0..60).map(|n| channel(&format!("nav-{n}"), &format!("room-{n}"), ChannelKind::Text, Some("c0"))));
            }
            waffle.read_states.remove("staff");
            // No bar shows while an unread row is in view.
            waffle.last_message.insert("media".into(), 0);
            waffle.last_message.insert("nav-55".into(), 300);
            waffle.read_states.insert("nav-55".into(), ReadState { last_read: 100, mentions: if last { 3 } else { 0 } });
            if !last {
                waffle.last_message.insert("nav-55".into(), 0);
                waffle.last_message.insert("nav-1".into(), 300);
                waffle.read_states.insert("nav-1".into(), ReadState { last_read: 100, mentions: 0 });
                let (list, app) = (waffle.channels_scroll.clone(), cx.weak_entity());
                window.on_next_frame(move |_, cx| {
                    list.set_offset(demo_at(0., -900.));
                    app.update(cx, |waffle, cx| waffle.redraw(crate::part::Column::Nav, cx)).ok();
                });
            }
        }
        // DM rows: muted, blocked, ignored, Discord's own, and a new friend to wave at (its row under the pointer).
        "dm-rows" => {
            let now = crate::system_message::snowflake_at(chrono::Utc::now().timestamp_millis() - 60_000).to_string();
            let people = [("dm-muted", "30000001", "Juniper"), ("dm-blocked", "30000002", "Basil"), ("dm-ignored", "30000003", "Sorrel"), ("dm-official", "30000004", "Discord"), (now.as_str(), "30000005", "Clover")];
            for (id, person, name) in people {
                let mut dm = channel(id, name, ChannelKind::Dm, None);
                dm.recipient = Some(crate::discord::User { official: id == "dm-official", ..user(person, name) });
                waffle.dms.push(dm);
            }
            waffle.ignored.insert("30000003".into());
            for (person, name, kind) in [("30000002", "Basil", Relation::Blocked), ("30000005", "Clover", Relation::Friend)] {
                waffle.relationships.push(Relationship { user: user(person, name), kind, ..Default::default() });
            }
            let settings = waffle.guild_settings.entry("@me".into()).or_default();
            settings.channels.insert("dm-muted".into(), crate::discord::ChannelSettings { muted: true, ..Default::default() });
            waffle.hovered_row = Some(now);
            waffle.guild_id = None;
            waffle.channel = None;
        }
        // The notice over a channel its server marked as holding spoilers.
        "spoiler-channel" => {
            if let Some(channel) = waffle.channel.as_mut() {
                channel.props.flags |= 1 << 21;
            }
        }
        // Folded, a category shows who's in its voice channels.
        "category-folded" => _ = waffle.folded.insert("c1".into()),
        // Moving a channel into a category with other permissions.
        "channel-sync" => {
            if let Some(guild) = waffle.guilds.iter_mut().find(|g| g.id == "1") {
                for channel in guild.channels.iter_mut().filter(|c| c.id == "c1") {
                    channel.overwrites = vec![crate::discord::Overwrite { id: "1".into(), deny: crate::discord::VIEW_CHANNEL, ..Default::default() }];
                }
            }
            let target = waffle.guilds.iter().flat_map(|g| &g.channels).find(|c| c.id == "c1").cloned();
            if let Some(target) = target {
                waffle.drop_channel(&crate::drag::ChannelDrag { channel_id: "media".into(), guild_id: "1".into() }, &target, crate::sortable::Place::Into, cx);
            }
        }
        // A server with its banner, mark and "Discoverable" over the channel list.
        "server-banner" | "server-banner-zoomed" | "server-banner-wide" | "server-banner-closing" | "server-banner-closed" => {
            if let Some(guild) = night_owls(waffle) {
                guild.banner = Some("demo/banner.png".into());
                guild.features.extend(["VERIFIED", "DISCOVERABLE", "COMMUNITY"].map(String::from));
                guild.channels.extend((0..30).map(|n| channel(&format!("banner-{n}"), &format!("room-{n}"), ChannelKind::Text, Some("c0"))));
            }
            // Zoomed out, where the traffic lights reach past the rail.
            if scene == "server-banner-zoomed" {
                crate::layout::apply_zoom(window, 0.9, cx);
            }
            // The column at its widest, past where the banner stops growing taller.
            if scene == "server-banner-wide" {
                waffle.channels_width = crate::layout::CHANNELS_RANGE.1;
            }
            // Scrolled a little, its banner half closed; then far, closed behind the name.
            let down = match scene {
                "server-banner-closing" => 50.,
                "server-banner-closed" => 300.,
                _ => return,
            };
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(std::time::Duration::from_millis(500)).await;
                this.update(cx, |this, cx| {
                    this.channels_scroll.set_offset(demo_at(0., -down));
                    this.redraw(crate::part::Column::Nav, cx);
                })
                .ok();
            })
            .detach(); // lint-allow(detached-task): scrolls the scene once it's laid out, then ends
        }
        // A public server you're only looking around in: the bar over it, its locked composer, its tile over the others.
        "preview-server" => {
            waffle.join.previewing = Some("1".into());
            if let Some(guild) = night_owls(waffle) {
                guild.previewing = true;
            }
        }
        // Icons that say what sets a channel apart: rules, age-restricted, active threads, one you can't join, one with a camera on.
        "channel-icons" => {
            if let Some(guild) = night_owls(waffle) {
                let mut kinds: Vec<Channel> = [("icon-rules", "rules", ChannelKind::Text), ("icon-nsfw", "after-dark", ChannelKind::Text), ("icon-threads", "projects", ChannelKind::Text), ("icon-shut", "Staff room", ChannelKind::Voice), ("icon-video", "Studio", ChannelKind::Voice)]
                    .map(|(id, name, kind)| channel(id, name, kind, None))
                    .into();
                kinds[1].props.nsfw = true;
                kinds[3].overwrites = vec![crate::discord::Overwrite { id: "1".into(), deny: crate::discord::perm::CONNECT, ..Default::default() }];
                guild.channels.extend(kinds);
                guild.rules_channel_id = Some("icon-rules".into());
                guild.owner_id = Some("30000009".into());
                guild.roles.iter_mut().filter(|role| role.id == "1").for_each(|role| role.permissions = crate::discord::VIEW_CHANNEL | crate::discord::perm::CONNECT);
                let mut thread = channel("icon-thread", "bread oven build", ChannelKind::Thread, Some("icon-threads"));
                thread.thread = Some(crate::discord::ThreadMeta::default());
                guild.threads.push(thread);
                guild.voice_states.push(crate::discord::VoiceState { user_id: "30000001".into(), user: Some(user("30000001", "Juniper")), channel_id: Some("icon-video".into()), camera: true, ..Default::default() });
            }
        }
        // A live stage nobody made an event for: its card over the channel list.
        "stage-card" => {
            if let Some(guild) = night_owls(waffle) {
                guild.channels.push(Channel { raw_type: 13, ..channel("card-stage", "Town hall", ChannelKind::Voice, None) });
                guild.stage_instances.push(crate::discord::StageInstance { id: "card".into(), channel_id: "card-stage".into(), topic: "What we're baking this spring".into(), ..Default::default() });
                let on = |id: &str, name: &str, suppress: bool| crate::discord::VoiceState { user_id: id.into(), user: Some(user(id, name)), channel_id: Some("card-stage".into()), suppress, ..Default::default() };
                guild.voice_states.extend([on("30000001", "Juniper", false), on("30000002", "Basil", false), on("30000003", "Sorrel", true)]);
            }
        }
        // Its notice: nearly full, for someone who may do something about it.
        "server-notice" => {
            let me = waffle.my_id().to_owned();
            if let Some(guild) = night_owls(waffle) {
                guild.owner_id = Some(me);
                guild.max_members = 1_000;
                guild.member_count = 995;
            }
        }
        // Active Now with the empty voice channels under it.
        "voice-show-all" => {
            waffle.prefs.voice_shown = vec!["1".into()];
            waffle.guild_settings.entry("1".into()).or_default().flags |= crate::discord::guild_flag::OPT_IN_CHANNELS_ON;
        }
        // Applications to join servers: the clock tile over the servers, its menu open.
        "applications" => {
            for (guild, name, status) in [("91", "Pixel Kitchen", "APPROVED"), ("92", "Trail Notes", "REJECTED"), ("93", "The Long Bake: a very long community name", "SUBMITTED"), ("94", "Tiny Synths", "STARTED")] {
                let request = serde_json::json!({ "guild_id": guild, "application_status": status, "rejection_reason": (status == "REJECTED").then_some("We're full until spring.") });
                waffle.join.requests.places.insert(guild.into(), (name.into(), None));
                if let Some(request) = crate::joining::requests::JoinRequest::parse(&request) {
                    waffle.join.requests.set(request);
                }
            }
            waffle.open_applications(demo_at(70., 200.), cx);
        }
        // Counts with no real mention in them, grey on a channel, its server and a folder, beside a red one.
        "mentions-quiet" => {
            if let Some(guild) = waffle.guilds.iter_mut().find(|g| g.id == "3") {
                guild.channels.push(channel("quiet-far", "general", ChannelKind::Text, None));
            }
            waffle.read_states.remove("staff");
            waffle.quiet_mentions.seed(crate::quiet_mentions::MENTION_ON_ALL, ["media", "long", "quiet-far"].map(String::from).into());
            for (id, mentions) in [("media", 3), ("long", 120), ("quiet-far", 7)] {
                waffle.last_message.insert(id.into(), 300);
                waffle.read_states.insert(id.into(), ReadState { last_read: 100, mentions });
            }
        }
        // The same with one real mention: its row, its server's tile turn red.
        "mentions-mixed" => {
            nav_scenes(waffle, "mentions-quiet", window, cx);
            waffle.last_message.insert("staff".into(), 300);
            waffle.read_states.insert("staff".into(), ReadState { last_read: 100, mentions: 1 });
        }
        _ => {}
    }
}

fn night_owls(waffle: &mut Waffle) -> Option<&mut crate::discord::Guild> {
    waffle.guilds.iter_mut().find(|g| g.id == "1")
}

fn switcher(waffle: &mut Waffle, typed: &'static str, window: &mut Window, cx: &mut Context<Waffle>) {
    waffle.open_switcher(window, cx);
    waffle.switcher_input.update(cx, |state, cx| state.set_value(typed, window, cx));
    waffle.refresh_switcher(cx);
}
