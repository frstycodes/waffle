// Discord's live activity card: the header with its brand mark and menu, the art, three lines, the party and
// timer badges or a track's progress, then the buttons the activity offers.
use gpui_kit::{FontWeight, Hsla, Stateful, component::ActiveTheme};

use super::activity::{Fit, art, card_button, head, shell};
use super::activity_text as text;
use super::*;
use crate::{game_invites::{Joining, joining}, spotify::Part, ui::Icon};
use crate::discord::{ActivityKind, RichPresence};

impl Waffle {
    pub(super) fn activity_card(&self, card: &ProfileCard, at: usize, rich: &RichPresence, fit: Fit, ink: Ink, cx: &mut Context<Self>) -> Div {
        let (user, menu_rich) = (card.user.clone(), rich.clone());
        let more = (!card.user.bot && !self.activity_menu(&card.user, rich).is_empty()).then(|| {
            ui::Button::new(("profile-activity-more", at)).variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::IconXs).scope(ui::ButtonScope::Themed { rest: gpui_kit::transparent_black(), hover: ink.tile, ink: ink.muted, ink_hover: ink.strong }).icon(Glyph::More).tooltip_text("More")
                .on_mouse_down(gpui_kit::MouseButton::Right, cx.listener({
                    let (user, rich) = (user.clone(), menu_rich.clone());
                    move |this, event: &gpui_kit::MouseDownEvent, _, cx| this.open_activity_menu(user.clone(), rich.clone(), event.position, cx)
                }))
                .on_click(cx.listener(move |this, event: &gpui_kit::ClickEvent, _, cx| this.open_activity_menu(user.clone(), menu_rich.clone(), event.position(), cx)))
        });
        let toolbar = self.interaction_toolbar(card, Source::Activity(rich.name.clone()), ACTIVITY_GROUP, ink, cx);
        let menu = ui::row().flex_none().gap_1().children(toolbar).children(more).into_any_element();
        let large = rich.image.clone().or_else(|| rich.app_id.as_deref().and_then(|id| self.app_icon(id, cx)));
        let actions = self.activity_actions(card, at, rich, fit, ink, cx);
        let details = self.details(card, at, rich, fit, ink, cx);
        let (details, foot) = match fit {
            Fit::Wide => (details.children(actions), None),
            Fit::Compact => (details, actions),
        };
        let body = ui::row().map(|r| if fit == Fit::Wide { r.items_start().gap_3() } else { r.gap_2() }).child(self.linked_art(card, at, rich, large, fit, ink, cx)).child(details);
        shell(fit, ink).group(ACTIVITY_GROUP).child(head(text::header(rich), text::platform(rich), None, Some(menu), ink)).child(body).children(foot)
    }

    // What the activity lets you do: Spotify's Play and Listen Along, a stream's Watch, the activity's own
    // link buttons, and Join or Ask to Join. Nothing on your own card.
    fn activity_actions(&self, card: &ProfileCard, at: usize, rich: &RichPresence, fit: Fit, ink: Ink, cx: &mut Context<Self>) -> Option<Div> {
        if self.me.as_ref().is_some_and(|me| me.id == card.user.id) {
            return None;
        }
        let mut buttons: Vec<AnyElement> = Vec::new();
        let link = |id: SharedString, label: String, url: Option<String>, cx: &mut Context<Self>| {
            let missing = url.is_none();
            card_button(id, ink, cx)
                .flex_1()
                .justify_center()
                .disabled(missing)
                .child(ui::line(label))
                .when(missing, |b| b.tooltip(ui::Tooltip::text("Discord didn't share this link")))
                .on_click(move |_, _, cx| {
                    if let Some(url) = &url {
                        crate::link_preview::open_web(url, cx);
                    }
                })
                .into_any_element()
        };
        if text::is_spotify(rich) {
            buttons.extend(rich.sync_id.clone().map(|track| self.spotify_play(at, track, ink, cx)));
            if rich.sync_id.is_some() {
                let user = card.user.id.clone();
                let on = self.listening_along(&user);
                let blocked = self.listen_along_blocked().filter(|_| !on);
                buttons.push(card_button(("profile-listen-along", at), ink, cx).child(Icon::new(if on { Glyph::Stop } else { Glyph::Headphones }).size(ui::ICON_MD)).disabled(blocked.is_some()).tooltip(ui::Tooltip::text(blocked.unwrap_or(if on { "Stop Listening Along" } else { "Listen Along" }))).on_click(cx.listener(move |this, _, _, cx| this.toggle_listen_along(user.clone(), cx))).into_any_element());
            }
        } else if rich.kind == ActivityKind::Streaming && rich.url.is_some() {
            buttons.push(link(format!("profile-watch-{at}").into(), "Watch".into(), rich.url.clone(), cx));
        } else {
            for (i, label) in rich.buttons.iter().enumerate() {
                buttons.push(link(format!("profile-link-{at}-{i}").into(), label.clone(), rich.button_urls.get(i).cloned(), cx));
            }
        }
        match self.activity_join_button(&card.user.id, rich, cx) {
            Some(join) => buttons.push(join),
            None if rich.joinable && rich.kind == ActivityKind::Playing => buttons.extend(self.join_button(at, &card.user, rich, ink, cx)),
            None => {}
        }
        if buttons.is_empty() {
            return None;
        }
        let row = ui::row().flex_wrap().gap_2().children(buttons);
        Some(if fit == Fit::Compact { row.w_full().pt_1() } else { row.pt_1() })
    }

    fn spotify_play(&self, at: usize, track: String, ink: Ink, cx: &mut Context<Self>) -> AnyElement {
        let unlinked = self.spotify_unlinked();
        let mark = crate::icons::brand_mark("spotify").map(|path| gpui_kit::svg().path(path).size(ui::ICON_MD).flex_none().text_color(ink.strong));
        card_button(("profile-spotify-play", at), ink, cx)
            .flex_1()
            .justify_center()
            .gap_1()
            .children(mark)
            .child(if unlinked { "Connect Spotify" } else { "Play on Spotify" })
            .on_click(cx.listener(move |this, _, window, cx| match unlinked {
                true => this.open_settings(crate::settings::Page::Connections, window, cx),
                false => this.open_song(&track, cx),
            }))
            .into_any_element()
    }
}

impl Waffle {
    // Ask to Join, or Joined once you share their party.
    // lint-allow(custom-component): built on ui::Button through card_button, which takes the profile's own ink
    fn join_button(&self, at: usize, user: &User, rich: &RichPresence, ink: Ink, cx: &mut Context<Self>) -> Option<AnyElement> {
        let state = joining(rich, &self.activities_of(self.my_id(), cx)).filter(|_| user.id != self.my_id())?;
        let (id, asked) = (user.id.clone(), rich.clone());
        Some(
            card_button(("profile-ask-to-join", at), ink, cx)
                .flex_1()
                .justify_center()
                .gap_1()
                .disabled(state == Joining::Joined)
                .child(Icon::new(Glyph::Game).size(ui::ICON_MD))
                .child(if state == Joining::Joined { "Joined" } else { "Ask to Join" })
                .on_click(cx.listener(move |this, _, window, cx| this.ask_to_join(id.clone(), &asked, window, cx)))
                .into_any_element(),
        )
    }

    // A song's cover is a way to its album, a game's art to its page.
    #[allow(clippy::too_many_arguments)]
    fn linked_art(&self, card: &ProfileCard, at: usize, rich: &RichPresence, large: Option<String>, fit: Fit, ink: Ink, cx: &mut Context<Self>) -> AnyElement {
        let art = art(at, rich, large, fit, ink);
        let (user, rich) = (card.user.id.clone(), rich.clone());
        let pressed = div().id(("activity-art", at)).flex_none().child(art);
        match (text::is_spotify(&rich) && rich.session_id.is_some(), game_of(&rich)) {
            (true, _) => pressed.cursor_pointer().on_click(cx.listener(move |this, _, _, cx| this.open_song_part(&user, &rich, Part::Album, cx))).into_any_element(),
            (false, Some((id, name))) => pressed.cursor_pointer().on_click(cx.listener(move |this, _, _, cx| this.open_game_profile(id.clone(), name.clone(), cx))).into_any_element(),
            (false, None) => pressed.into_any_element(),
        }
    }

    // The lines, then the badges or the track's bar. Compact cards keep each line to one; wide ones wrap. A song's title
    // opens it, each artist opens theirs, and a game's name opens its page.
    fn details(&self, card: &ProfileCard, at: usize, rich: &RichPresence, fit: Fit, ink: Ink, cx: &mut Context<Self>) -> Div {
        let [first, second, third] = text::lines(rich);
        let line = |text: String| match fit {
            Fit::Compact => ui::line(text),
            Fit::Wide => div().child(text),
        };
        let small = |d: Div| d.text_size(ui::TEXT_XS).line_height(ui::LINE_XS);
        let song = rich.sync_id.clone().filter(|_| text::is_spotify(rich));
        let title = first.map(|t| {
            let title = line(t).text_size(ui::TEXT_SM).line_height(ui::LINE_DETAIL).font_weight(FontWeight::SEMIBOLD).id(("activity-title", at));
            let link = |title: Stateful<Div>| title.cursor_pointer().hover(|s| s.underline());
            match (&song, game_of(rich)) {
                (Some(track), _) => {
                    let track = track.clone();
                    link(title).on_click(cx.listener(move |this, _, _, cx| this.open_song(&track, cx)))
                }
                (None, Some((id, name))) => link(title).on_click(cx.listener(move |this, _, _, cx| this.open_game_profile(id.clone(), name.clone(), cx))),
                (None, None) => title,
            }
        });
        let artists = (song.is_some() && rich.session_id.is_some()).then(|| rich.state.as_deref().map(|s| s.split("; ").map(str::to_owned).collect::<Vec<_>>())).flatten();
        let second = match artists {
            Some(names) => {
                let last = names.len().saturating_sub(1);
                let links = names.into_iter().enumerate().map(|(i, name)| {
                    let (user, rich) = (card.user.id.clone(), rich.clone());
                    let name = if i < last { format!("{name},") } else { name };
                    ui::pressable(div().id(SharedString::from(format!("activity-artist-{at}-{i}"))), 1.).min_w_0().child(ui::line(name)).cursor_pointer().hover(|s| s.underline()).on_click(cx.listener(move |this, _, _, cx| this.open_song_part(&user, &rich, Part::Artist(i), cx)))
                });
                Some(small(ui::row().gap_1().overflow_hidden().children(links.collect::<Vec<_>>())))
            }
            None => second.map(|t| small(line(t))),
        };
        let lines = ui::col().min_w_0().text_color(ink.text).children(title).children(second).children(third.map(|t| small(line(t))));
        ui::col().flex_1().min_w_0().gap_1().justify_center().child(lines).children(badges(rich, ink)).children(progress(rich, ink, cx))
    }
}

// The game an activity is, when Discord can say more about it.
pub(crate) fn game_of(rich: &RichPresence) -> Option<(String, String)> {
    Some((rich.app_id.clone().filter(|_| rich.kind == ActivityKind::Playing)?, rich.name.clone()))
}

// The party, the green clock, and a show's episode, in Discord's order for the kind.
fn badges(rich: &RichPresence, ink: Ink) -> Option<Div> {
    let party = text::party(rich).map(|t| fact(Icon::new(Glyph::Users), t, ink.muted));
    let timer = rich.started.filter(|_| text::has_timer(rich)).map(|start| {
        let icon = crate::sidebar::activity_glyph(rich.kind).unwrap_or_else(|| Icon::new(Glyph::Game));
        fact(icon, crate::call::clock(((chrono::Utc::now().timestamp_millis() - start).max(0) / 1000) as u64), timer_green(ink))
    });
    let episode = text::episode(rich).map(|t| fact(Icon::new(Glyph::Screen), t, ink.muted));
    let all: Vec<Div> = [party, timer, episode].into_iter().flatten().collect();
    (!all.is_empty()).then(|| ui::row().flex_wrap().gap_2().children(all))
}

fn fact(icon: Icon, text: String, color: Hsla) -> Div {
    ui::row().gap_1().text_size(ui::TEXT_XS).text_color(color).child(icon.size(ui::ICON_XS).flex_none()).child(ui::line(text))
}

// Status green is ~2:1 on a light card; a deeper green keeps it readable there.
fn timer_green(ink: Ink) -> Hsla {
    if luminance(ink.strong) < 0.5 { palette::online_on_light() } else { palette::status(crate::discord::Status::Online) }
}

// A track's bar with where it is and how long it runs at its ends, in the code font.
fn progress(rich: &RichPresence, ink: Ink, cx: &App) -> Option<Div> {
    let (elapsed, length) = text::track_position(rich, chrono::Utc::now().timestamp_millis()).filter(|_| text::has_progress(rich))?;
    let done = if length == 0 { 0. } else { elapsed as f32 / length as f32 };
    let mono = cx.theme().mono_font_family.clone();
    let time = |secs: u64| div().flex_none().font_family(mono.clone()).text_size(ui::TEXT_XS).text_color(ink.text).child(text::track_time(secs));
    let bar = div().flex_1().child(ui::Progress::new(done).fill(ink.strong).track(ink.strong.opacity(0.16)).thin());
    Some(ui::row().gap_2().child(time(elapsed)).child(bar).child(time(length)))
}
