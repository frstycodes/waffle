// Feed card: the member list's Activity cards, built through the app's own per-kind mapping so every kind, fact
// and edge here is exactly what the rail draws.
use super::*;
use crate::ui::Icon;
use crate::{
    activity_feed::card::{Byline, Now, feed_card},
    discord::{ActivityKind, FeedEntry, FeedKind, RichPresence, Traits},
};

// The member list's width less its 8px gutters, as Discord sizes its cards.
const CARD_WIDTH: f32 = 248.;
const POSTER: &str = "demo/banner.png";
const HOUR: i64 = 3_600_000;
const LONG_NAME: &str = "Bartholomew Featherstonehaugh-Worthington";
const LONG_TITLE: &str = "The Legend of Heroes: Trails through Daybreak II, Deluxe Edition";

fn frame(kind: Kind, title: &'static str, lede_text: &'static str, content: Div, cx: &App) -> Frame {
    (kind, section(title, lede_text, cx).child(board(cx).child(content)).into_any_element())
}

pub(super) fn feed_card_frames(window: &mut Window, cx: &mut App) -> Vec<Frame> {
    let at = chrono::Utc::now().timestamp_millis();
    let countdowns = row().gap_6().child(ui::Countdown::keyed("ds-countdown-hours", at + 5 * HOUR, window, cx)).child(ui::Countdown::keyed("ds-countdown-days", at + 75 * HOUR, window, cx)).child(ui::Countdown::keyed("ds-countdown-done", at, window, cx));
    let card = |id: &'static str, caption: &'static str, sample: Sample, window: &mut Window, cx: &mut App| sample.render(id, caption, at, window, cx);
    let kinds = row()
        .gap_6()
        .child(card("ds-feed-played", "Played game · a game's icon, or its tile", Sample::game(Traits::default()), window, cx))
        .child(card("ds-feed-watched", "Watched media · poster and episode", Sample { kind: FeedKind::WatchedMedia, title: "Frieren: Beyond Journey's End", art: Some(POSTER), episode: Some("Season 1, Episode 12"), ..Sample::game(Traits::default()) }, window, cx))
        .child(card("ds-feed-top-game", "Top game · this week only", Sample { kind: FeedKind::TopGame, ..Sample::game(Traits { weekly: true, duration_secs: Some(12 * 3600), ..Default::default() }) }, window, cx))
        .child(card("ds-feed-top-artist", "Top artist · this week only", Sample { kind: FeedKind::TopArtist, title: "Mitski", art: Some(POSTER), ..Sample::game(Traits { weekly: true, count: Some(31), ..Default::default() }) }, window, cx))
        .child(card("ds-feed-session", "Listening session · only while they listen", Sample::listening(), window, cx))
        .child(card("ds-feed-launched", "Launched activity · an Activity's glyph", Sample { kind: FeedKind::LaunchedActivity, title: "Watch Together", ..Sample::game(Traits::default()) }, window, cx));
    let facts = row()
        .gap_6()
        .child(card("ds-feed-live", "Live · the clock counts up in green", Sample::live(None), window, cx))
        .child(card("ds-feed-streaming", "Live and streaming · screen glyph", Sample { voice: Some(("Lounge", true)), ..Sample::live(None) }, window, cx))
        .child(card("ds-feed-party", "Party · state and size", Sample::live(Some(("Ranked", (3, 5)))), window, cx))
        .child(card("ds-feed-voice", "In voice here · the channel", Sample { voice: Some(("Lounge", false)), ..Sample::live(None) }, window, cx))
        .child(card("ds-feed-new-player", "New Player · first time", Sample::game(Traits { first_time: true, ..Default::default() }), window, cx))
        .child(card("ds-feed-streak", "Streak · from 3 days, under 48h old; hover", Sample::game(Traits { streak_days: Some(6), ..Default::default() }), window, cx))
        .child(card("ds-feed-trending", "Trending", Sample::game(Traits { trending: true, ..Default::default() }), window, cx))
        .child(card("ds-feed-returning", "Returning · hover for how long", Sample::game(Traits { resurrected: Some(at - 70 * 24 * HOUR), ..Default::default() }), window, cx))
        .child(card("ds-feed-marathon", "Marathon · hover for the hours", Sample::game(Traits { marathon: true, duration_secs: Some(6 * 3600), ..Default::default() }), window, cx))
        .child(card("ds-feed-new-release", "New Release · app under a week old", Sample { app_id: Some(fresh_app_id(at)), ..Sample::game(Traits::default()) }, window, cx));
    let states = row()
        .gap_6()
        .child(card("ds-feed-rest", "Rest · hover it", Sample::game(Traits::default()), window, cx))
        .child(card("ds-feed-selected", "Selected · their profile is open", Sample { selected: true, ..Sample::game(Traits::default()) }, window, cx))
        .child(card("ds-feed-role", "Name in its role's colour", Sample { ink: Some(palette::accent_ink(cx)), ..Sample::game(Traits::default()) }, window, cx));
    let all = Traits { first_time: true, streak_days: Some(9), trending: true, marathon: true, duration_secs: Some(8 * 3600), ..Default::default() };
    let edges = row()
        .gap_6()
        .child(card("ds-feed-long", "Long name and title · both cut", Sample { name: LONG_NAME, title: LONG_TITLE, ..Sample::game(Traits::default()) }, window, cx))
        .child(card("ds-feed-group", "Played together · three faces and +N", Sample { others: 11, ..Sample::game(Traits::default()) }, window, cx))
        .child(card("ds-feed-many", "Every fact · the rest fold into +N; hover it", Sample::game(all), window, cx))
        .child(card("ds-feed-old", "Months old", Sample { age: 70 * 24 * HOUR, ..Sample::game(Traits::default()) }, window, cx));
    let popouts = row().gap_6().items_start().child(popout_sample(PopoutSample::Listening, window, cx)).child(popout_sample(PopoutSample::Game, window, cx)).child(popout_sample(PopoutSample::Long, window, cx));
    vec![
        frame(Kind::Variants, "Feed popout", "ui::FeedPopout: a card opened. Faces and who did it, a hero washed in the art's colour (dark in both themes) with the art (a game's cover 3:4), title (three lines, clear of the brand mark), subtitle and facts, the white action, then your five most used emoji and the reply field.", popouts, cx),
        frame(Kind::Variants, "Feed card / Kind", "ui::FeedCard through the app's mapping: who (faces, then the name in their role's colour), what, a row of facts and 56px art inset 4px, its corner concentric with the card's. One card per Discord entry type; listened media, custom statuses and leaderboards never show.", kinds, cx),
        frame(Kind::Variants, "Feed card / Fact", "Each fact a played game can carry, in Discord's order after the time: party, voice, New Release, New Player, streak, Trending, Returning, Marathon.", facts, cx),
        frame(Kind::States, "Feed card / State", "The page fill and hairline, deepening under the pointer; the open profile's card keeps the selected fill.", states, cx),
        frame(Kind::Edges, "Feed card / Worst case", "Nothing pushes the art off: names and titles cut, facts past the art fold into +N, faces cap at three and +N names the others.", edges, cx),
        frame(Kind::Variants, "Countdown / Length", "What's left, one second at a time: under a day, over a day, and done. An invite's Expires column.", countdowns, cx),
    ]
}

// A made-up entry and what its author is doing now.
#[derive(Clone)]
struct Sample {
    kind: FeedKind,
    name: &'static str,
    title: &'static str,
    art: Option<&'static str>,
    app_id: Option<String>,
    episode: Option<&'static str>,
    traits: Traits,
    age: i64,
    others: usize,
    party: Option<(&'static str, (u64, u64))>,
    listening: bool,
    voice: Option<(&'static str, bool)>,
    ink: Option<gpui_kit::Hsla>,
    selected: bool,
}

impl Sample {
    fn game(traits: Traits) -> Self {
        Sample { kind: FeedKind::PlayedGame, name: "juniper", title: "Hades II", art: None, app_id: None, episode: None, traits, age: 26 * HOUR, others: 0, party: None, listening: false, voice: None, ink: None, selected: false }
    }

    fn live(party: Option<(&'static str, (u64, u64))>) -> Self {
        Sample { party, age: 0, ..Sample::game(Traits { live: true, ..Default::default() }) }
    }

    fn listening() -> Self {
        Sample { kind: FeedKind::ListenedSession, title: "Alstroemeria", art: Some(POSTER), listening: true, age: 0, ..Sample::game(Traits { live: true, ..Default::default() }) }
    }

    fn render(self, id: &'static str, caption: &'static str, at: i64, window: &mut Window, cx: &mut App) -> Div {
        let participants: Vec<String> = (0..=self.others).map(|i| i.to_string()).collect();
        let entry = FeedEntry {
            id: id.into(),
            kind: self.kind,
            title: self.title.into(),
            app_id: self.app_id.clone(),
            participants,
            made: at - self.age,
            traits: self.traits.clone(),
            episode: self.episode.map(Into::into),
            spotify: self.listening,
            ..Default::default()
        };
        let status = (self.traits.live).then(|| RichPresence {
            kind: if self.listening { ActivityKind::Listening } else { ActivityKind::Playing },
            name: self.title.into(),
            state: self.party.map(|(state, _)| state.into()).or(self.listening.then(|| "Alstroemeria; ZUN".into())),
            party: self.party.map(|(_, size)| size),
            party_id: self.listening.then(|| "spotify:1".into()),
            started: Some(at - 47 * 60_000),
            ..Default::default()
        });
        let now = Now { activity: status.as_ref(), voice: self.voice.map(|(channel, live)| (channel.into(), live)), at };
        let faces = ["juniper", "Mira", "Theo", "Ana"].iter().take((self.others + 1).min(3)).map(|name| ui::AvatarFallback::new(name, ui::AVATAR_XS).into_any_element()).collect();
        let others = ["Mira", "Theo", "Ana"].iter().take(self.others).map(|n| n.to_string()).collect();
        let byline = Byline { name: self.name.into(), ink: self.ink, faces, others };
        let card = feed_card(id.into(), &entry, byline, &now, self.art.map(Into::into), window, cx).map(|c| c.width(px(CARD_WIDTH)).selected(self.selected).on_click(|_, _, _| {}));
        ui::col().w(px(CARD_WIDTH)).gap_2().children(card).child(note(caption, cx))
    }
}

// An application id minted two days ago, for New Release.
fn fresh_app_id(at: i64) -> String {
    (((at - 2 * 24 * HOUR - 1_420_070_400_000) as u64) << 22).to_string()
}

#[derive(Clone, Copy)]
enum PopoutSample {
    Listening,
    Game,
    Long,
}

// A popout as the rail opens one, with made-up people and the poster for art.
fn popout_sample(sample: PopoutSample, window: &mut Window, cx: &mut App) -> Div {
    let faces = |n: usize| ["juniper", "Mira", "Theo"].iter().take(n).map(|name| ui::AvatarFallback::new(name, ui::AVATAR_SM).into_any_element()).collect::<Vec<_>>();
    let clock = |id: &'static str, window: &mut Window, cx: &mut App| ui::FeedMeta::element(Icon::new(Glyph::Game), ui::Elapsed::keyed(id, chrono::Utc::now().timestamp_millis() - 47 * 60_000, window, cx), "47:00").positive(true);
    let action = |id: &'static str, glyph: Glyph, label: &'static str| ui::Button::new(id).scope(ui::ButtonScope::Art).flex_1().min_w_0().icon(glyph).child(ui::line(label)).into_any_element();
    let popout = match sample {
        PopoutSample::Listening => ui::FeedPopout::new("ds-feed-popout-listening", "Bad Apple!!")
            .faces(faces(1))
            .headline("juniper is listening to", std::iter::once(0..7).collect())
            .subtitle(Some("Alstroemeria Records, nomico"))
            .meta([clock("ds-feed-popout-clock-1", window, cx)])
            .art(Some(POSTER), Icon::new(Glyph::Music))
            .mark(crate::icons::brand_mark("spotify"))
            .actions([action("ds-feed-popout-spotify", Glyph::Play, "Play on Spotify")]),
        PopoutSample::Game => ui::FeedPopout::new("ds-feed-popout-game", "Hades II")
            .faces(faces(2))
            .headline("juniper and Mira are playing", vec![0..7, 12..16])
            .subtitle(Some("Ranked"))
            .meta([clock("ds-feed-popout-clock-2", window, cx), ui::FeedMeta::new(crate::ui::Icon::new(Glyph::Users), "Ranked (3 of 5)"), ui::FeedMeta::new(crate::ui::Icon::new(Glyph::Fire), "Trending")])
            .art(Some(POSTER), Icon::new(Glyph::Game))
            .cover(true)
            .tint(Some(palette::oklch(0.36, 0.06, 60.)))
            .actions([action("ds-feed-popout-join", Glyph::VolumeHigh, "Join Lounge")]),
        PopoutSample::Long => ui::FeedPopout::new("ds-feed-popout-long", LONG_TITLE)
            .faces(faces(3))
            .headline(format!("{LONG_NAME}, Mira and 9 others played"), vec![0..LONG_NAME.len(), LONG_NAME.len() + 2..LONG_NAME.len() + 6, LONG_NAME.len() + 11..LONG_NAME.len() + 19])
            .meta([ui::FeedMeta::new(Icon::new(Glyph::Game), "1d ago"), ui::FeedMeta::new(crate::ui::Icon::new(Glyph::Timer), "8h Marathon"), ui::FeedMeta::new(crate::ui::Icon::new(Glyph::Star), "New Release")])
            .art(Some(POSTER), Icon::new(Glyph::Game))
            .mark(crate::icons::brand_mark("spotify")),
    };
    let faces = ["💀", "👍", "😂", "🥺", "🔥"].iter().map(|e| crate::menu::emoji_face(&crate::discord::Emoji::unicode(e), ui::FEED_REACTION)).collect();
    let popout = popout.reactions(faces, |_, _, _| {}).reply(ui::Button::new(("ds-feed-popout-reply", sample as usize)).variant(ui::ButtonVariant::Secondary).w_full().justify_start().child(ui::line("Message @juniper")));
    div().child(popout)
}
