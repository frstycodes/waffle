// The `website` scene: the evening the site's screenshots show (site/README.md), a small server planning a Saturday at a
// lake. Its pictures are the site's own, drawn in site/public/pics and rasterised to assets/demo/website.
use super::*;

const ME: &str = "300";
const HERE: &str = "general";
const NIGHT: &str = "1";
// Read up to Mira's message, so the new-messages line stands above Jun's.
const LAST_READ: u64 = 201;
const NEWEST: u64 = 220;

// Wide enough to leave a 1200-point window a phone-shaped conversation, which is all the site shows a phone.
const NARROW_CHANNELS: f32 = 660.;

const FOLDER: &str = "/assets/demo/website/";
const HOST: &str = "https://cdn.discordapp.com/attachments/demo/website/";

pub(super) fn picture(url: &str) -> Option<bytes::Bytes> {
    // Pictures in the feed are asked of Discord's image proxy, on another host.
    let name = url.split("/attachments/demo/website/").nth(1)?.split('?').next()?;
    std::fs::read(format!("{}{FOLDER}{name}", env!("CARGO_MANIFEST_DIR"))).ok().map(Into::into)
}

fn drawn(name: &str) -> String {
    format!("{HOST}{name}.png")
}

fn person(id: &str, name: &str) -> User {
    User { id: id.into(), name: name.into(), avatar: drawn(&name.to_lowercase()), ..Default::default() }
}

fn people() -> [User; 7] {
    [person(ME, "You"), person("301", "Mira"), person("302", "Jun"), person("303", "Sol"), person("304", "Tam"), person("305", "Ode"), person("306", "Pilar")]
}

fn website_ready() -> Ready {
    let [you, mira, _, _, tam, ode, pilar] = people();
    let mut general = channel(HERE, "general", ChannelKind::Text, Some("text"));
    general.topic = Some("Plans, dinners and whoever is up late".into());
    let unread = |id: &str, name: &str| Channel { last_message_id: Some("900".into()), ..channel(id, name, ChannelKind::Text, Some("text")) };
    let in_kitchen = |user: User| VoiceState { guild_id: Some(NIGHT.into()), channel_id: Some("kitchen".into()), user_id: user.id.clone(), user: Some(user), ..Default::default() };
    let everyone = Role { id: NIGHT.into(), name: "@everyone".into(), color: 0, position: 0, permissions: 0, ..Default::default() };
    let guild = |id: &str, name: &str, icon: &str, channels: Vec<Channel>| Guild {
        id: id.into(),
        name: name.into(),
        icon: Some(drawn(icon)),
        channels,
        roles: vec![everyone.clone()],
        owner_id: Some(ME.into()),
        ..Default::default()
    };
    let text = |id: &str| vec![Channel { last_message_id: Some("900".into()), ..channel(id, "general", ChannelKind::Text, None) }];
    let mut night = guild(
        NIGHT,
        "Night Shift",
        "berries",
        vec![
            channel("text", "Text", ChannelKind::Category, None),
            general,
            unread("clips", "clips"),
            unread("books", "book-club"),
            channel("voice", "Voice", ChannelKind::Category, None),
            channel("kitchen", "Kitchen", ChannelKind::Voice, Some("voice")),
            channel("late", "Late lobby", ChannelKind::Voice, Some("voice")),
        ],
    );
    night.voice_states = [mira.clone(), ode.clone(), tam.clone(), you.clone(), pilar].map(in_kitchen).into();
    let mut read_states: Vec<(String, ReadState)> = [("clips", 0), ("books", 2), ("trail", 3), ("synth", 0), ("nook", 1)].map(|(id, mentions)| (id.into(), ReadState { last_read: 100, mentions })).into();
    read_states.push((HERE.into(), ReadState { last_read: LAST_READ, mentions: 0 }));
    Ready {
        status: Presence_::Online,
        folders: [NIGHT, "2", "3", "4", "5"].map(|id| Folder { id: String::new(), name: None, color: None, guild_ids: vec![id.into()] }).into(),
        dms: Vec::new(),
        presences: Vec::new(),
        guilds: vec![
            night,
            guild("2", "Trail Club", "hills", text("trail")),
            guild("3", "Synth Repair", "radio", text("synth")),
            guild("4", "Book Nook", "books", text("nook")),
            guild("5", "Film Dev", "camera", vec![channel("film", "general", ChannelKind::Text, None)]),
        ],
        read_states,
        relationships: [mira, tam, ode].map(|user| Relationship { user, kind: Relation::Friend, ..Default::default() }).into(),
        ..ready(you)
    }
}

fn website_messages() -> Vec<Message> {
    let [_, mira, jun, sol, ..] = people();
    // Said yesterday evening, so the feed's times read as the clock's alone would.
    let evening = chrono::Local::now().date_naive().pred_opt().unwrap_or_default();
    let said = |id: u64, author: &User, (hour, minute): (u32, u32), content: &str| {
        let at = evening.and_hms_opt(hour, minute, 0).and_then(|at| at.and_local_timezone(chrono::Local).earliest()).unwrap_or_else(chrono::Local::now);
        Message { id: id.to_string(), channel_id: HERE.into(), guild_id: Some(NIGHT.into()), author: author.clone(), timestamp: at.to_rfc3339(), content: content.into(), ..Default::default() }
    };
    let mut lake = said(201, &mira, (21, 15), "Found the lake we were talking about. Forty minutes by train, and you can swim from the far side. Saturday?");
    lake.media = vec![Media { url: drawn("lake"), width: 840., height: 420., kind: MediaKind::Image, ..Default::default() }];
    lake.reactions = vec![Reaction { emoji: Emoji::unicode("🏊"), count: 4, me: true, burst_count: 0 }, Reaction { emoji: Emoji::unicode("🌅"), count: 2, me: false, burst_count: 0 }];
    vec![
        lake,
        said(218, &jun, (22, 31), "Saturday works. I can bring the big blanket"),
        said(219, &sol, (22, 31), "is there shade"),
        said(NEWEST, &jun, (22, 32), "one tree. it is a good tree"),
    ]
}

// The setup at one of its steps, or on its last screen with all, one or none of the places to offer.
pub(super) fn setup_scene(waffle: &mut Waffle, scene: &str, cx: &mut Context<Waffle>) {
    let _ = crate::discord::DEMO_MEDIA.set(demo_media);
    let mut ready = website_ready();
    let [_, mira, _, _, tam, ode, _] = people();
    ready.dms = vec![
        Channel { recipient: Some(mira.clone()), recipients: vec![mira], ..channel("dm-mira", "Mira", ChannelKind::Text, None) },
        Channel { recipients: vec![tam, ode], ..channel("dm-group", "Tam, Ode and everyone from the lake", ChannelKind::Text, None) },
    ];
    match scene {
        "setup-dive-one" => {
            ready.guilds.truncate(1);
            ready.dms.clear();
        }
        "setup-dive-none" => {
            ready.guilds.clear();
            ready.dms.clear();
        }
        _ => {}
    }
    ready.me.name = "kiwi".into();
    waffle.on_event(Event::Ready(Box::new(ready)), cx);
    match scene.strip_prefix("setup-").and_then(|step| step.parse::<usize>().ok()) {
        Some(step) => waffle.demo_first_run(step.saturating_sub(1)),
        None => {
            waffle.demo_first_run(usize::MAX);
            waffle.end_first_run(cx);
        }
    }
}

// `first-launch` is the intro itself (WAFFLE_INTRO_AT holds a moment of it) over three accounts; the rest are the page
// after it, `-going` while Discord hasn't answered and `-in` all the way into the setup.
pub(super) fn first_launch_scene(waffle: &mut Waffle, scene: &str, cx: &mut Context<Waffle>) {
    let _ = crate::discord::DEMO_MEDIA.set(demo_media);
    let named = |id: &str, name: &str, face: &str| super::account(&User { id: id.into(), name: name.into(), avatar: drawn(face), ..Default::default() }, Presence_::Online);
    let mut accounts = vec![named(ME, "kiwi", "you"), named("302", "Harbour Print Co-operative Newcastle", "camera"), named("305", "not kiwi", "ode"), named("306", "Night Shift radio", "radio"), named("307", "test account", "jun")];
    accounts.truncate(match scene {
        "first-launch-new" => 0,
        "first-launch-one" => 1,
        "first-launch-five" => 5,
        _ => 3,
    });
    waffle.prefs.account = accounts.first().map(|account| account.id.clone());
    waffle.prefs.accounts = accounts;
    let signed_out = if scene == "first-launch-expired" { vec!["305".into()] } else { Vec::new() };
    waffle.demo_first_launch(scene == "first-launch", signed_out, cx);
    if waffle.prefs.accounts.is_empty() {
        waffle.status = crate::Status::SignedOut(crate::Login::qr("https://discord.com/ra/demo-fingerprint-0123456789abcdef"));
    }
    if let Some(slow) = match scene {
        "first-launch-going" => Some(true),
        "first-launch-in" => Some(false),
        _ => None,
    } {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(900)).await;
            this.update(cx, |this, cx| {
                if !slow {
                    let mut ready = website_ready();
                    ready.me.name = "kiwi".into();
                    this.on_event(Event::Ready(Box::new(ready)), cx);
                }
                this.demo_go_in(!slow, cx);
            })
            .ok();
        })
        // lint-allow(detached-task): one timer, then it ends
        .detach();
    }
}

pub(super) fn website_scene(waffle: &mut Waffle, narrow: bool, window: &mut Window, cx: &mut Context<Waffle>) {
    let _ = crate::discord::DEMO_MEDIA.set(demo_media);
    waffle.on_event(Event::Ready(Box::new(website_ready())), cx);
    waffle.guild_id = Some(NIGHT.into());
    waffle.panel_open = false;
    if narrow {
        waffle.channels_width = NARROW_CHANNELS;
    }
    // As the app looks the rest of the year, whatever today's date.
    crate::winter::set_on(false);
    waffle.prefs.winter_look = false;
    waffle.prefs.chat_wallpaper = crate::wallpaper::Wallpaper::Dogs;
    waffle.feeds.insert(HERE.into(), Feed { messages: std::sync::Arc::new(website_messages()), loaded: true, ..Default::default() });
    waffle.last_message.insert(HERE.into(), NEWEST);
    demo_call_in(waffle, "kitchen");
    if let Some(call) = &mut waffle.call {
        call.speaking = ["305".to_owned()].into();
    }
    waffle.call_view = false;
    if let Some(general) = waffle.guild().and_then(|g| g.channels.iter().find(|c| c.id == HERE).cloned()) {
        waffle.open_channel(general, window, cx);
    }
    // Reached, so the bar over the feed has gone and the new-messages line stays.
    waffle.read_states.insert(HERE.into(), ReadState { last_read: NEWEST, mentions: 0 });
    waffle.on_event(Event::Typing { channel_id: HERE.into(), user_id: "304".into(), name: Some("Tam".into()) }, cx);
}
