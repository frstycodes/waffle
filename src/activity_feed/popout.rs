// A feed card's popout, as Discord's member list opens it: 100ms after the pointer settles on a card, kept open
// while the pointer is on either, pinned by a click until a click elsewhere. It answers the entry in a DM:
// a quick reaction, or a reply typed under it.
use std::time::Duration;

use gpui_kit::{
    AnyElement, Bounds, Context, Entity, Focusable, Pixels, SharedString, Window,
    component::input::{Input, InputEvent, InputState},
    div, point,
    prelude::*,
    px,
};

use super::card::{self, Now};
use crate::{
    Waffle,
    discord::{Channel, FeedEntry, FeedKind, RichPresence, User},
    icons::Glyph,
    part::Column,
    ui,
};

// Discord's hover delays, both ways.
const OPEN_DELAY: Duration = Duration::from_millis(100);
const CLOSE_DELAY: Duration = Duration::from_millis(100);
// Between the popout and the card it opens beside.
const GAP: f32 = 8.;
const EDGE: f32 = 8.;
// Discord's row: your five most used emoji.
const REACTIONS: usize = 5;

// An entry's popout art, fetched when it first opens: the game's cover, and the colour the hero takes from the art.
#[derive(Clone, Default)]
pub(crate) struct Art {
    cover: Option<String>,
    tint: Option<gpui_kit::Hsla>,
}

pub(crate) struct OpenPopout {
    pub(crate) entry_id: String,
    // The card's bounds, which the popout opens to the left of.
    at: Bounds<Pixels>,
    pinned: bool,
    hovered: bool,
    reply: Option<Entity<InputState>>,
}

impl OpenPopout {
    pub(super) fn replying(&self) -> bool {
        self.reply.is_some()
    }
}

// What the rail knows of an entry's author right now.
pub(crate) struct Author<'a> {
    pub user: User,
    pub activity: Option<RichPresence>,
    // The voice channel they're in here, and whether they're live in it.
    pub voice: Option<(&'a Channel, bool)>,
    pub art: Option<String>,
}

impl Waffle {
    pub(crate) fn feed_author<'a>(&'a self, entry: &FeedEntry, cx: &mut Context<Self>) -> Option<Author<'a>> {
        let guild = self.guild()?;
        let user = self.members.read(cx).by_guild.get(&guild.id)?.get(&entry.author_id)?.clone();
        let activity = self.presences.read(cx).get(&entry.author_id).and_then(|p| card::matching(entry, &p.activities)).cloned();
        let voice = guild.voice_states.iter().find(|v| v.user_id == entry.author_id).and_then(|v| {
            let channel = guild.channels.iter().find(|c| Some(&c.id) == v.channel_id.as_ref())?;
            guild.can_view(&self.me.as_ref()?.id, channel).then_some((channel, v.streaming))
        });
        let art = activity.as_ref().and_then(|a| a.image.clone()).or_else(|| entry.image.clone()).or_else(|| self.app_icon(entry.app_id.as_deref()?, cx));
        Some(Author { user, activity, voice, art })
    }

    // The pointer settling on a card or leaving it.
    pub(crate) fn hover_feed_card(&mut self, entry_id: String, at: Bounds<Pixels>, hovered: bool, cx: &mut Context<Self>) {
        let open = self.activity_feed.popout.as_ref();
        if open.is_some_and(|p| p.pinned) {
            return;
        }
        if !hovered {
            return self.close_feed_popout_soon(cx);
        }
        if open.is_some_and(|p| p.entry_id == entry_id) {
            self.activity_feed.popout_timer = None;
            return;
        }
        self.activity_feed.popout_timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(OPEN_DELAY).await;
            this.update(cx, |this, cx| this.open_feed_popout(entry_id, at, false, cx)).ok();
        }));
    }

    // A click pins the card's popout open, or closes it when it's already pinned.
    pub(crate) fn click_feed_card(&mut self, entry_id: String, at: Bounds<Pixels>, cx: &mut Context<Self>) {
        if self.activity_feed.popout.as_ref().is_some_and(|p| p.pinned && p.entry_id == entry_id) {
            self.dismiss_feed_popout(cx);
            return;
        }
        self.open_feed_popout(entry_id, at, true, cx);
    }

    fn open_feed_popout(&mut self, entry_id: String, at: Bounds<Pixels>, pinned: bool, cx: &mut Context<Self>) {
        self.activity_feed.popout_timer = None;
        match self.activity_feed.popout.as_mut().filter(|p| p.entry_id == entry_id) {
            Some(open) if open.pinned == pinned => return,
            Some(open) => open.pinned = pinned,
            None => {
                self.fetch_feed_art(&entry_id, cx);
                self.activity_feed.popout = Some(OpenPopout { entry_id, at, pinned, hovered: false, reply: None });
            }
        }
        self.redraw_overlays(cx);
        self.redraw(Column::Panel, cx);
    }

    // The game's cover, then the colour of whichever art the popout shows, once per entry.
    fn fetch_feed_art(&mut self, entry_id: &str, cx: &mut Context<Self>) {
        if self.activity_feed.art.contains_key(entry_id) {
            return;
        }
        let Some(entry) = self.activity_feed.entries.iter().find(|e| e.id == entry_id).cloned() else { return };
        let (Some(client), Some(author)) = (self.client.clone(), self.feed_author(&entry, cx)) else { return };
        let own = author.activity.as_ref().and_then(|a| a.image.clone()).or_else(|| entry.image.clone());
        let icon = author.art.clone();
        self.activity_feed.art.insert(entry.id.clone(), Art::default());
        cx.spawn(async move |this, cx| {
            let cover = match (&own, entry.app_id.clone()) {
                (None, Some(app)) => crate::discord::runtime().spawn({
                    let client = client.clone();
                    async move { client.game_cover(&app).await.ok().flatten() }
                })
                .await
                .ok()
                .flatten(),
                _ => None,
            };
            let shown = own.or_else(|| cover.clone()).or(icon);
            let tint = match shown {
                Some(url) => crate::discord::runtime().spawn(async move { crate::call::avatar_color(&url).await }).await.ok().flatten(),
                None => None,
            };
            this.update(cx, |this, cx| {
                this.activity_feed.art.insert(entry.id.clone(), Art { cover, tint });
                this.redraw_overlays(cx);
            })
            .ok();
        })
        // lint-allow(detached-task): two requests that end when they return, holding only a WeakEntity.
        .detach();
    }

    fn close_feed_popout_soon(&mut self, cx: &mut Context<Self>) {
        self.activity_feed.popout_timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(CLOSE_DELAY).await;
            this.update(cx, |this, cx| {
                if this.activity_feed.popout.as_ref().is_some_and(|p| !p.pinned && !p.hovered) {
                    this.dismiss_feed_popout(cx);
                }
            })
            .ok();
        }));
    }

    fn hover_feed_popout(&mut self, hovered: bool, cx: &mut Context<Self>) {
        let Some(open) = self.activity_feed.popout.as_mut() else { return };
        open.hovered = hovered;
        if hovered {
            self.activity_feed.popout_timer = None;
        } else if !open.pinned && open.reply.is_none() {
            self.close_feed_popout_soon(cx);
        }
    }

    // Closes the popout; whether one was open.
    pub(crate) fn dismiss_feed_popout(&mut self, cx: &mut Context<Self>) -> bool {
        self.activity_feed.popout_timer = None;
        if self.activity_feed.popout.take().is_none() {
            return false;
        }
        self.redraw_overlays(cx);
        self.redraw(Column::Panel, cx);
        true
    }

    pub(crate) fn feed_popout_overlay(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let open = self.activity_feed.popout.as_ref()?;
        let (at, pinned, reply) = (open.at, open.pinned, open.reply.clone());
        let entry = self.activity_feed.entries.iter().find(|e| e.id == open.entry_id)?.clone();
        let popout = self.feed_popout(&entry, reply, window, cx)?;
        let corner = point(at.left() - px(GAP + ui::FEED_POPOUT_WIDTH), at.top());
        let key = SharedString::from(format!("feed-popout-{}", entry.id));
        // lint-allow(raw-floating): placed beside the card, inside the pinned backdrop when there is one; floating_at can't take the backdrop.
        let placed = gpui_kit::anchored().position(corner).snap_to_window_with_margin(px(EDGE)).child(ui::rise(div().child(popout), key, Duration::ZERO));
        Some(match pinned {
            true => crate::overlays::popout_backdrop("feed-popout-backdrop", cx).child(placed).into_any_element(),
            false => placed.into_any_element(),
        })
    }

    fn feed_popout(&self, entry: &FeedEntry, reply: Option<Entity<InputState>>, window: &mut Window, cx: &mut Context<Self>) -> Option<ui::FeedPopout> {
        let author = self.feed_author(entry, cx)?;
        let user = author.user.clone();
        let now = Now { activity: author.activity.as_ref(), voice: author.voice.map(|(c, live)| (c.name.clone(), live)), at: chrono::Utc::now().timestamp_millis() };
        let meta = card::metas(entry, &now, &format!("feed-popout-{}", entry.id), window, cx)?;
        let known = self.guild().and_then(|g| self.members.read(cx).by_guild.get(&g.id));
        let others: Vec<&str> = entry.participants.iter().skip(1).filter_map(|id| known?.get(id)).map(|u| u.name.as_str()).collect();
        let (headline, strong) = headline(&user.name, &others, entry.participants.len().saturating_sub(1), verb(entry));
        let faces = entry.participants.iter().filter_map(|id| known?.get(id)).map(|u| ui::Avatar::new(u.avatar.clone(), ui::AVATAR_SM).into_any_element()).collect::<Vec<_>>();
        let (title, subtitle) = titles(entry, author.activity.as_ref());
        let actions = self.feed_actions(entry, &author, cx);
        let mark = entry.spotify.then(|| crate::icons::brand_mark("spotify")).flatten();
        // Discord's order: the status's own picture, the entry's, the game's cover, then its icon.
        let fetched = self.activity_feed.art.get(&entry.id).cloned().unwrap_or_default();
        let own = author.activity.as_ref().and_then(|a| a.image.clone()).or_else(|| entry.image.clone());
        let cover = own.is_none() && fetched.cover.is_some();
        let art = own.or(fetched.cover).or_else(|| author.art.clone());
        let emoji = self.prefs.frequent_emojis(REACTIONS, &crate::message_menu::QUICK_PAD);
        let faces_of_emoji = emoji.iter().map(|e| crate::menu::emoji_face(e, ui::FEED_REACTION)).collect();
        let reply_field = self.feed_reply_field(&user, reply, cx);
        let (entry_id, profile_user, react_id) = (entry.id.clone(), user.clone(), entry.id.clone());
        let this = cx.entity().downgrade();
        let (hover_this, react_this) = (this.clone(), this.clone());
        let popout = ui::FeedPopout::new(SharedString::from(format!("feed-popout-{entry_id}")), title)
            .faces(faces)
            .headline(headline, strong)
            .on_headline_click(move |window, cx| {
                let user = profile_user.clone();
                this.update(cx, |this, cx| {
                    let at = window.mouse_position();
                    this.dismiss_feed_popout(cx);
                    this.open_profile(user, crate::panel::beside_panel(at), cx);
                })
                .ok();
            })
            .subtitle(subtitle)
            .meta(meta)
            .art(art, card::fallback(entry.kind))
            .mark(mark)
            .cover(cover)
            .tint(fetched.tint)
            .actions(actions)
            .reactions(faces_of_emoji, move |i, _, cx| {
                let Some(text) = emoji.get(i).map(message_text) else { return };
                react_this.update(cx, |this, cx| this.send_feed_reply(react_id.clone(), text, |_, _, _| {}, cx)).ok();
            })
            .reply(reply_field)
            .on_hover(move |hovered, _, cx| {
                hover_this.update(cx, |this, cx| this.hover_feed_popout(*hovered, cx)).ok();
            });
        Some(popout)
    }

    // Join the voice channel they're live in, or play the track on Spotify.
    fn feed_actions(&self, entry: &FeedEntry, author: &Author, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let button = |id: &str, glyph: Glyph, label: String| {
            ui::Button::new(SharedString::from(format!("feed-popout-{id}-{}", entry.id))).scope(ui::ButtonScope::Art).flex_1().min_w_0().icon(glyph).child(ui::line(label))
        };
        let mut out = Vec::new();
        if let Some((channel, _)) = author.voice.filter(|_| entry.traits.live) {
            let channel = channel.clone();
            // GAP: Discord offers Watch when they're live; Waffle joins the channel, where the stream shows.
            out.push(button("join", Glyph::VolumeHigh, format!("Join {}", channel.name)).on_click(cx.listener(move |this, _, _, cx| this.join_voice(channel.clone(), cx))).into_any_element());
        }
        if let Some(track) = author.activity.as_ref().filter(|_| entry.kind == FeedKind::ListenedSession).and_then(|a| a.sync_id.clone()) {
            out.push(button("spotify", Glyph::Play, "Play on Spotify".into()).on_click(move |_, _, cx| cx.open_url(&format!("https://open.spotify.com/track/{track}"))).into_any_element());
        }
        out
    }

    // "Message @name": a real field once clicked; Enter sends it to your DM with them, about this entry.
    fn feed_reply_field(&self, user: &User, reply: Option<Entity<InputState>>, cx: &mut Context<Self>) -> AnyElement {
        let placeholder = format!("Message @{}", user.name);
        match reply {
            Some(input) => {
                let focus = input.read(cx).focus_handle(cx);
                ui::Input::new("feed-popout-reply", Input::new(&input).appearance(false), &focus).into_any_element()
            }
            None => ui::Button::new("feed-popout-reply")
                .variant(ui::ButtonVariant::Secondary)
                .w_full()
                .justify_start()
                .child(ui::line(placeholder))
                .on_click(cx.listener(|this, _, window, cx| this.start_feed_reply(window, cx)))
                .into_any_element(),
        }
    }

    fn start_feed_reply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = self.activity_feed.popout.as_ref() else { return };
        let entry_id = open.entry_id.clone();
        let Some(author_id) = self.activity_feed.entries.iter().find(|e| e.id == entry_id).map(|e| e.author_id.clone()) else { return };
        let name = self.guild().and_then(|g| self.members.read(cx).by_guild.get(&g.id)?.get(&author_id)).map(|u| u.name.clone()).unwrap_or_default();
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(format!("Message @{name}")));
        let sending = std::rc::Rc::new(std::cell::Cell::new(false));
        cx.subscribe_in(&input, window, move |this, input, event: &InputEvent, window, cx| {
            if !matches!(event, InputEvent::PressEnter { shift: false, .. }) {
                return;
            }
            let text = input.read(cx).value().trim().to_owned();
            if text.is_empty() {
                return;
            }
            if sending.replace(true) {
                return;
            }
            // Discord's popout opens the conversation once it has sent. Refused, what was typed stays.
            let (sending, field, author, handle) = (sending.clone(), input.entity_id(), author_id.clone(), window.window_handle());
            this.send_feed_reply(entry_id.clone(), text, move |this, sent, cx| {
                sending.set(false);
                let open = this.activity_feed.popout.as_ref().and_then(|p| p.reply.as_ref()).is_some_and(|r| r.entity_id() == field);
                if !sent || !open {
                    return;
                }
                this.dismiss_feed_popout(cx);
                let waffle = cx.weak_entity();
                cx.defer(move |cx| {
                    handle.update(cx, |_, window, cx| waffle.update(cx, |this, cx| this.message_user(author, window, cx)).ok()).ok();
                });
            }, cx);
        })
        // lint-allow(detached-task): the subscription lives as long as the field, dropped with the popout.
        .detach();
        input.update(cx, |state, cx| state.focus(window, cx));
        if let Some(open) = self.activity_feed.popout.as_mut() {
            open.pinned = true;
            open.reply = Some(input);
        }
        self.redraw_overlays(cx);
    }

    // Sends `text` to the DM with the entry's author, opening it first if there's none, with the entry attached.
    fn send_feed_reply(&mut self, entry_id: String, text: String, then: impl FnOnce(&mut Waffle, bool, &mut Context<Waffle>) + 'static, cx: &mut Context<Self>) {
        let (Some(client), Some(entry)) = (self.client.clone(), self.activity_feed.entries.iter().find(|e| e.id == entry_id).cloned()) else { return };
        let known = self.dms.iter().find(|d| d.recipient.as_ref().is_some_and(|r| r.id == entry.author_id)).map(|d| d.id.clone());
        cx.spawn(async move |this, cx| {
            let opened = match known {
                Some(id) => Ok(id),
                None => client.open_dm(&entry.author_id).await.map(|dm| {
                    let id = dm.id.clone();
                    this.update(cx, |this, cx| if !this.dms.iter().any(|d| d.id == dm.id) { this.upsert_dm(dm, cx) }).ok();
                    id
                }),
            };
            let sent = match opened {
                Ok(channel) => client.feed_reply(&channel, &text, &crate::nonce(), &entry.raw).await.map(|_| ()),
                Err(error) => Err(error),
            };
            this.update(cx, |this, cx| {
                let ok = sent.is_ok();
                match sent {
                    Ok(()) => this.show_toast("Sent", cx),
                    Err(error) => this.show_failure(error, cx),
                }
                then(this, ok, cx);
            })
            .ok();
        })
        // lint-allow(detached-task): ends when the send returns, and holds only a WeakEntity.
        .detach();
    }
}

// An emoji as message text: a custom one's `<:name:id>`, a standard one itself.
fn message_text(emoji: &crate::discord::Emoji) -> String {
    match &emoji.id {
        Some(id) => format!("<{}:{}:{id}>", if emoji.animated { "a" } else { "" }, emoji.name),
        None => emoji.name.clone(),
    }
}

// Discord's header verb, by kind and whether it's happening now: "is playing", "watched", "listened to".
fn verb(entry: &FeedEntry) -> (&'static str, &'static str) {
    let live = entry.traits.live;
    match entry.kind {
        FeedKind::PlayedGame | FeedKind::LaunchedActivity if live => ("is playing", "are playing"),
        FeedKind::PlayedGame | FeedKind::LaunchedActivity | FeedKind::TopGame => ("played", "played"),
        FeedKind::WatchedMedia if live => ("is watching", "are watching"),
        FeedKind::WatchedMedia => ("watched", "watched"),
        FeedKind::ListenedSession if live => ("is listening to", "are listening to"),
        FeedKind::ListenedSession | FeedKind::TopArtist => ("listened to", "listened to"),
    }
}

// "juniper played", "juniper and Mira played", "juniper, Mira and 3 others played", with the names' byte ranges.
fn headline(name: &str, others: &[&str], count: usize, (one, many): (&str, &str)) -> (String, Vec<std::ops::Range<usize>>) {
    let mut text = String::new();
    let mut strong = Vec::new();
    let mut push = |text: &mut String, part: &str, bold: bool| {
        if bold {
            strong.push(text.len()..text.len() + part.len());
        }
        text.push_str(part);
    };
    push(&mut text, name, true);
    let second = others.first().copied().unwrap_or("1 other");
    match count {
        0 => push(&mut text, &format!(" {one}"), false),
        1 => {
            push(&mut text, " and ", false);
            push(&mut text, second, true);
            push(&mut text, &format!(" {many}"), false);
        }
        n => {
            push(&mut text, ", ", false);
            push(&mut text, second, true);
            push(&mut text, " and ", false);
            push(&mut text, &if n == 2 { "1 other".to_owned() } else { format!("{} others", n - 1) }, true);
            push(&mut text, &format!(" {many}"), false);
        }
    }
    (text, strong)
}

// The popout's title and the line under it: a session names its track over the artist, a show its episode, a
// live game or activity what its status says.
fn titles(entry: &FeedEntry, activity: Option<&RichPresence>) -> (String, Option<String>) {
    let details = activity.and_then(|a| a.details.clone());
    match entry.kind {
        FeedKind::ListenedSession => match details {
            Some(track) => (track, activity.and_then(|a| a.state.as_deref()).map(|s| s.replace("; ", ", "))),
            None => (entry.title.clone(), None),
        },
        FeedKind::WatchedMedia => (entry.title.clone(), entry.episode.clone()),
        FeedKind::PlayedGame | FeedKind::LaunchedActivity => (entry.title.clone(), details),
        FeedKind::TopGame | FeedKind::TopArtist => (entry.title.clone(), None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_headline_names_up_to_two_then_counts() {
        let verb = ("played", "played");
        let (text, strong) = headline("juniper", &[], 0, verb);
        assert_eq!((text.as_str(), strong.as_slice()), ("juniper played", std::slice::from_ref(&(0..7))));
        assert_eq!(headline("juniper", &["Mira"], 1, verb).0, "juniper and Mira played");
        let (text, strong) = headline("juniper", &["Mira"], 4, verb);
        assert_eq!(headline("juniper", &["Mira"], 2, verb).0, "juniper, Mira and 1 other played");
        assert_eq!(text, "juniper, Mira and 3 others played");
        assert_eq!(strong.iter().map(|r| &text[r.clone()]).collect::<Vec<_>>(), ["juniper", "Mira", "3 others"]);
    }
}
