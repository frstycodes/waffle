// The Spotify player as a view of its own: the disc in the window's corner, the queue it opens and the full player.
// It holds what Spotify reported and what was fetched for it, and redraws only itself, so a running clock or a
// spinning disc never redraws the app.
use std::{collections::VecDeque, time::Duration};

use gpui_kit::{
    AppContext, Context, Entity, ScrollHandle, Subscription, Task, Window,
    component::input::{InputEvent, InputState},
};

use super::{
    Track,
    api::{Api, Command},
    glow,
    sync::{self, Syncing},
    catalog::{self, Filter, LibraryItem, Order},
    model::{Device, PlayerState, Repeat, Shuffle},
    nav::{Browse, Page},
};

// Tracks remembered as played before the current one: Spotify's token can't read your history.
const HISTORY: usize = 20;
// The clock under the scrubber moves a second at a time.
const TICK: Duration = Duration::from_secs(1);
// A search waits for typing to pause; a seek for the drag to settle.
// How long a view of your library counts as current; your own changes mark it stale at once.
const LIBRARY_FRESH: Duration = Duration::from_secs(60);
const SEARCH_AFTER: Duration = Duration::from_millis(300);
// How long a dragged volume level outranks Spotify's reports, if one never matches it.
const VOLUME_HOLD_MS: i64 = 3000;
const SEEK_AFTER: Duration = Duration::from_millis(150);
// A row the pointer rests on readies its sound; one passing under it while the list scrolls doesn't ask.
const WARM_AFTER: Duration = Duration::from_millis(120);
// Where unmuting lands when nothing was muted from here.
const UNMUTED: u8 = 50;

// Something fetched: not yet, here, or refused (with Spotify's words).
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Loaded<T> {
    #[default]
    Loading,
    Ready(T),
    Failed(String),
}

// Presses of the keys that play a one-shot animation; each counts up, and the glyph runs from the last count to it.
#[derive(Clone, Copy, Default)]
pub struct Presses {
    pub next: u32,
    pub previous: u32,
    pub shuffle: u32,
}

pub struct SpotifyPlayer {
    pub(super) api: Api,
    pub(super) state: Option<PlayerState>,
    // None until Spotify says; controls stay on meanwhile, as a refused command says why.
    pub(super) premium: Option<bool>,
    // Whether the client is on screen (the rail's tile is open), and its queue panel beside the page.
    pub(super) shown: bool,
    pub(super) queue_open: bool,
    // The now-playing view beside the page, and the playing song's artist for its About card.
    pub(super) now_open: bool,
    pub(super) side: super::side::Side,
    // Your Library narrowed to its art, as Spotify's collapse does.
    pub(crate) library_collapsed: bool,
    pub(super) np_artist: Option<(String, Loaded<super::catalog::Artist>)>,
    // The artist whose About dialog is open (about.rs).
    pub(super) about: Option<super::catalog::Artist>,
    pub(super) queue: Loaded<Vec<Track>>,
    // Played before the current track while Waffle was open, oldest first.
    pub(super) history: VecDeque<Track>,
    // Your library as the column lists it, and how it's filtered and sorted.
    pub(super) library: Loaded<Vec<LibraryItem>>,
    // Each filter, sort and folder's list as last read, shown at once while it's read again.
    pub(super) library_seen: crate::query::Query<Vec<LibraryItem>>,
    pub(super) filter: Filter,
    pub(super) order: Order,
    // The folder of your library open in the column, and its name.
    pub(super) folder: Option<(String, String)>,
    pub(super) browse: Browse,
    // What the open menu learned from Spotify about what it's on, and the Save to picker.
    pub(super) menu: Option<super::menu::Facts>,
    // The app, for the dialogs a page opens itself (Edit details from a playlist's title).
    pub(super) waffle: Option<gpui_kit::WeakEntity<crate::Waffle>>,
    // The search an empty playlist of yours offers (fill.rs).
    pub(super) fill: super::fill::Fill,
    pub(super) picker: Option<super::saveto::Picker>,
    // The last Save to change, for its toast's Undo.
    pub(super) undo: Option<super::saveto::Change>,
    // The open page's art as light, keyed by the picture it came from.
    pub(super) glow: Option<(String, glow::Glow)>,
    pub(super) search: Option<Entity<InputState>>,
    // Search in the open list, and in your library.
    pub(super) find: Option<Entity<InputState>>,
    pub(super) library_find: Option<Entity<InputState>>,
    // The small popup open over a control, and which surface's control it belongs to ("queue", "dock").
    pub(super) popup: Option<(&'static str, Popup)>,
    pub(super) devices: Loaded<Vec<Device>>,
    // The client's width as last drawn; None before the first frame.
    pub(super) width: Option<f32>,
    // The level to come back to when unmuting.
    unmuted: u8,
    pub(super) presses: Presses,
    pub(super) queue_scroll: ScrollHandle,
    pub(super) page_scroll: ScrollHandle,
    // The queue opens scrolled to what plays; set on opening, spent by the first draw after the queue loads.
    pub(super) scroll_to_current: bool,
    // The last command Spotify refused, shown until the next one goes through.
    pub(super) refused: Option<String>,
    shuffle_sync: Option<Syncing<Shuffle>>,
    repeat_sync: Option<Syncing<Repeat>>,
    // The level last dragged to and when: Spotify's reports of the level before it are ignored until it lands.
    volume_hold: Option<(u8, i64)>,
    tick: Option<Task<()>>,
    loads: Vec<Task<()>>,
    pending_seek: Option<Task<()>>,
    // The track under the pointer, about to be readied.
    warming: Option<(String, Task<()>)>,
    pending_search: Option<Task<()>>,
    _search_events: Vec<Subscription>,
}

impl SpotifyPlayer {
    pub fn new(api: Api, cx: &mut Context<Self>) -> Self {
        let premium = api.clone();
        let check = cx.spawn(async move |this, cx| {
            let premium = premium.premium().await;
            this.update(cx, |this, cx| {
                this.premium = premium;
                cx.notify();
            })
            .ok();
        });
        Self {
            api,
            state: None,
            premium: None,
            shown: false,
            queue_open: false,
            now_open: false,
            side: Default::default(),
            library_collapsed: false,
            np_artist: None,
            about: None,
            queue: Loaded::Loading,
            history: VecDeque::new(),
            library: Loaded::Loading,
            library_seen: super::nav::query("spotify-library", LIBRARY_FRESH),
            filter: Filter::default(),
            order: Order::default(),
            folder: None,
            waffle: None,
            fill: super::fill::Fill::default(),
            browse: Browse::default(),
            menu: None,
            picker: None,
            undo: None,
            glow: None,
            search: None,
            find: None,
            library_find: None,
            popup: None,
            devices: Loaded::Loading,
            width: None,
            unmuted: UNMUTED,
            presses: Presses::default(),
            queue_scroll: ScrollHandle::new(),
            page_scroll: ScrollHandle::new(),
            scroll_to_current: false,
            refused: None,
            shuffle_sync: None,
            repeat_sync: None,
            volume_hold: None,
            tick: None,
            loads: vec![check],
            pending_seek: None,
            warming: None,
            pending_search: None,
            _search_events: Vec::new(),
        }
    }

    // A new session (signed in or out): everything Spotify sent is dropped and, while on screen, loads again.
    pub(super) fn relink(&mut self, api: Api, cx: &mut Context<Self>) {
        let fresh = Self::new(api, cx);
        let kept = std::mem::replace(self, fresh);
        (self.shown, self.queue_open, self.now_open, self.side, self.library_collapsed, self.width, self.search, self.find, self.library_find, self._search_events) = (kept.shown, kept.queue_open, kept.now_open, kept.side, kept.library_collapsed, kept.width, kept.search, kept.find, kept.library_find, kept._search_events);
        if self.shown {
            self.load_library(cx);
            self.open_page(cx);
            if self.queue_open {
                self.load_queue(cx);
            }
            self.keep_time(cx);
        }
        cx.notify();
    }

    // Whether your own Spotify session runs the player (link.rs), rather than Discord's token.
    pub(super) fn signed_in(&self) -> bool {
        self.api.linked.get().is_some()
    }

    pub(super) fn toast(&mut self, text: String, cx: &mut Context<Self>) {
        cx.emit(PlayerEvent::Toast(text));
    }

    pub(super) fn toast_undo(&mut self, text: String, cx: &mut Context<Self>) {
        cx.emit(PlayerEvent::Undoable(text));
    }

    // The client asks the app to open Spotify's sign-in; the app holds the session.
    pub(super) fn ask_sign_in(&mut self, cx: &mut Context<Self>) {
        cx.emit(PlayerEvent::SignIn);
    }

    pub(super) fn can_control(&self) -> bool {
        self.premium != Some(false)
    }

    pub(crate) fn set_state(&mut self, mut state: Option<PlayerState>, cx: &mut Context<Self>) {
        // While a click is on its way, Spotify's reports still carry the old value: keep showing the click.
        if let Some(s) = state.as_mut() {
            let now = chrono::Utc::now().timestamp_millis();
            sync::seen(&mut self.shuffle_sync, s.shuffle, now);
            sync::seen(&mut self.repeat_sync, s.repeat, now);
            if let Some(sync) = &self.shuffle_sync {
                s.shuffle = sync.want;
            }
            if let Some(sync) = &self.repeat_sync {
                s.repeat = sync.want;
            }
            if let (Some((want, since)), Some(device)) = (self.volume_hold, s.device.as_mut()) {
                let expired = chrono::Utc::now().timestamp_millis() - since > VOLUME_HOLD_MS;
                match device.volume == Some(want) || expired {
                    true => self.volume_hold = None,
                    false => device.volume = Some(want),
                }
            }
        }
        if state == self.state {
            return;
        }
        let was = self.state.as_ref().map(|s| s.track.clone());
        let moved_on = was.as_ref().is_some_and(|was| state.as_ref().is_none_or(|s| !same(&s.track, was)));
        if let (true, Some(was)) = (moved_on, was) {
            self.history.retain(|t| !same(t, &was));
            self.history.push_back(was);
            if self.history.len() > HISTORY {
                self.history.pop_front();
            }
            if self.queue_open || self.now_open {
                self.load_queue(cx);
            }
        }
        self.state = state;
        if moved_on && self.browse.page == Page::Lyrics {
            self.load_lyrics(cx);
        }
        if moved_on && self.now_open {
            self.load_np_artist(cx);
            self.fetch_lyrics(cx);
        }
        self.keep_time(cx);
        cx.notify();
    }

    pub(super) fn toggle_queue(&mut self, cx: &mut Context<Self>) {
        self.queue_open = !self.queue_open;
        self.popup = None;
        if self.queue_open {
            self.now_open = false;
            self.scroll_to_current = true;
            self.load_queue(cx);
        }
        cx.notify();
    }

    // The client comes on screen: its search, your playlists and the open page load.
    pub(crate) fn show(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.shown = true;
        self.popup = None;
        if self.search.is_none() {
            self.make_inputs(window, cx);
        }
        if !matches!(self.library, Loaded::Ready(_)) {
            self.load_library(cx);
        }
        self.open_page(cx);
        if self.queue_open {
            self.load_queue(cx);
        }
        self.keep_time(cx);
        cx.notify();
    }

    pub(crate) fn hide(&mut self, cx: &mut Context<Self>) {
        self.shown = false;
        self.popup = None;
        self.tick = None;
        cx.notify();
    }

    // The search in the top bar, the find in a list and the one in your library, each acting as you type.
    fn make_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("What do you want to play?"));
        let find = cx.new(|cx| InputState::new(window, cx).placeholder("Search in list"));
        let library_find = cx.new(|cx| InputState::new(window, cx).placeholder("Search"));
        self._search_events = vec![
            cx.subscribe(&search, |this, input, event: &InputEvent, cx| {
                if let InputEvent::Change = event {
                    let query = input.read(cx).value().trim().to_owned();
                    this.search_later(query, cx);
                }
            }),
            cx.subscribe(&find, |this, input, event: &InputEvent, cx| {
                if let InputEvent::Change = event {
                    let text = input.read(cx).value().to_string();
                    this.find_in_list(text, cx);
                }
            }),
            cx.subscribe(&library_find, |_, _, event: &InputEvent, cx| {
                if let InputEvent::Change = event {
                    cx.notify();
                }
            }),
        ];
        (self.search, self.find, self.library_find) = (Some(search), Some(find), Some(library_find));
        self.fill = super::fill::Fill::new(window, cx);
        self.follow_rows(cx);
    }

    pub(super) fn toggle_popup(&mut self, surface: &'static str, popup: Popup, cx: &mut Context<Self>) {
        self.popup = if self.popup == Some((surface, popup)) { None } else { Some((surface, popup)) };
        if self.popup.is_some_and(|(_, p)| p == Popup::Devices) {
            self.load_devices(cx);
        }
        cx.notify();
    }

    pub(super) fn close_popup(&mut self, cx: &mut Context<Self>) {
        if self.popup.take().is_some() {
            cx.notify();
        }
    }

    // Mutes, remembering the level; unmutes back to it.
    pub(super) fn toggle_mute(&mut self, cx: &mut Context<Self>) {
        let Some(level) = self.state.as_ref().and_then(|s| s.device.as_ref()).and_then(|d| d.volume) else { return };
        match level {
            0 => self.set_volume(f32::from(self.unmuted) / 100., cx),
            level => {
                self.unmuted = level;
                self.set_volume(0., cx);
            }
        }
    }

    // Moves playback to `device`, showing it as where Spotify plays at once.
    pub(super) fn transfer(&mut self, device: Device, cx: &mut Context<Self>) {
        let Some(id) = device.id.clone() else { return };
        self.popup = None;
        let playing = self.state.as_ref().is_some_and(|s| s.playing);
        if let Some(s) = self.state.as_mut() {
            s.device = Some(device);
        }
        self.command(Command::Transfer { device: id, play: playing }, cx);
    }

    fn load_devices(&mut self, cx: &mut Context<Self>) {
        let api = self.api.clone();
        self.loads.retain(|t| !t.is_ready());
        self.loads.push(cx.spawn(async move |this, cx| {
            let devices = api.devices().await;
            this.update(cx, |this, cx| {
                this.devices = loaded(devices);
                cx.notify();
            })
            .ok();
        }));
    }

    // Asks Spotify, showing the change at once where the result is certain; a refusal says why under the keys.
    pub(super) fn command(&mut self, command: Command, cx: &mut Context<Self>) {
        self.refused = None;
        let now = chrono::Utc::now().timestamp_millis();
        if let Some(s) = self.state.as_mut() {
            match &command {
                Command::Resume | Command::Pause => {
                    s.progress_ms = s.position_ms(now);
                    s.read_at = now;
                    s.playing = command == Command::Resume;
                }
                Command::Seek(ms) => (s.progress_ms, s.read_at) = (*ms, now),
                Command::Shuffle(mode) => s.shuffle = *mode,
                Command::Repeat(r) => s.repeat = *r,
                Command::Volume(v) => {
                    if let Some(d) = s.device.as_mut() {
                        d.volume = Some(*v);
                    }
                }
                Command::Next => self.presses.next += 1,
                Command::Previous => self.presses.previous += 1,
                Command::PlayIn { .. } | Command::PlayTrack(_) | Command::Transfer { .. } | Command::Queue(_) => {}
            }
        }
        let api = self.api.clone();
        self.loads.push(cx.spawn(async move |this, cx| {
            let Err(why) = api.send(command).await else { return };
            this.update(cx, |this, cx| {
                this.refused = Some(refusal(&why));
                cx.notify();
            })
            .ok();
        }));
        self.keep_time(cx);
        cx.notify();
    }

    pub(super) fn toggle_play(&mut self, cx: &mut Context<Self>) {
        let playing = self.state.as_ref().is_some_and(|s| s.playing);
        self.command(if playing { Command::Pause } else { Command::Resume }, cx);
    }

    // Off, then on. Smart Shuffle can't be turned on from outside Spotify, so a click from it turns shuffle off.
    pub(super) fn cycle_shuffle(&mut self, cx: &mut Context<Self>) {
        let Some(s) = self.state.as_mut() else { return };
        let shown = s.shuffle;
        // Off and on: Connect's shuffle has no Smart Shuffle to set, so Smart (set in Spotify) clicks off.
        s.shuffle = match shown {
            Shuffle::Off => Shuffle::On,
            Shuffle::On | Shuffle::Smart => Shuffle::Off,
        };
        if s.shuffle == Shuffle::On {
            self.presses.shuffle += 1;
        }
        sync::want(&mut self.shuffle_sync, shown, s.shuffle);
        self.refused = None;
        self.send_setting(Setting::Shuffle, cx);
        cx.notify();
    }

    pub(super) fn cycle_repeat(&mut self, cx: &mut Context<Self>) {
        let Some(s) = self.state.as_mut() else { return };
        let shown = s.repeat;
        s.repeat = shown.next();
        sync::want(&mut self.repeat_sync, shown, s.repeat);
        self.refused = None;
        self.send_setting(Setting::Repeat, cx);
        cx.notify();
    }

    // Sends the setting's last click, unless a request for it is already out or Spotify already has it.
    fn send_setting(&mut self, setting: Setting, cx: &mut Context<Self>) {
        let command = match setting {
            Setting::Shuffle => sync::next(&mut self.shuffle_sync).map(Command::Shuffle),
            Setting::Repeat => sync::next(&mut self.repeat_sync).map(Command::Repeat),
        };
        let Some(command) = command else { return };
        let api = self.api.clone();
        self.loads.retain(|t| !t.is_ready());
        self.loads.push(cx.spawn(async move |this, cx| {
            let sent = api.send(command).await;
            this.update(cx, |this, cx| this.setting_sent(setting, sent, cx)).ok();
        }));
    }

    fn setting_sent(&mut self, setting: Setting, sent: Result<(), String>, cx: &mut Context<Self>) {
        let (ok, now) = (sent.is_ok(), chrono::Utc::now().timestamp_millis());
        let reverted = match setting {
            Setting::Shuffle => sync::landed(&mut self.shuffle_sync, ok, now).map(|v| self.state.as_mut().map(|s| s.shuffle = v)),
            Setting::Repeat => sync::landed(&mut self.repeat_sync, ok, now).map(|v| self.state.as_mut().map(|s| s.repeat = v)),
        };
        if let Err(why) = sent {
            self.refused = Some(refusal(&why));
        }
        match reverted {
            Some(_) => cx.notify(),
            None => self.send_setting(setting, cx),
        }
    }

    // A drag sends where it settles, not every point it passed.
    pub(super) fn seek_to(&mut self, fraction: f32, cx: &mut Context<Self>) {
        let Some(s) = self.state.as_mut() else { return };
        let ms = (fraction.clamp(0., 1.) * s.track.duration_ms as f32) as i64;
        (s.progress_ms, s.read_at) = (ms, chrono::Utc::now().timestamp_millis());
        cx.notify();
        self.pending_seek = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SEEK_AFTER).await;
            this.update(cx, |this, cx| this.command(Command::Seek(ms), cx)).ok();
        }));
    }

    pub(super) fn set_volume(&mut self, fraction: f32, cx: &mut Context<Self>) {
        let volume = (fraction.clamp(0., 1.) * 100.).round() as u8;
        self.volume_hold = Some((volume, chrono::Utc::now().timestamp_millis()));
        if let Some(d) = self.state.as_mut().and_then(|s| s.device.as_mut()) {
            d.volume = Some(volume);
        }
        cx.notify();
        self.pending_seek = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SEEK_AFTER).await;
            this.update(cx, |this, cx| this.command(Command::Volume(volume), cx)).ok();
        }));
    }

    // Plays `track` from the open page: inside its list or artist, so what follows comes from there.
    pub(super) fn play(&mut self, track: &Track, cx: &mut Context<Self>) {
        let Some(uri) = track.uri.clone() else { return };
        let context = self.page_context();
        let command = match context {
            Some(context) => Command::PlayIn { context, uri },
            None => Command::PlayTrack(uri),
        };
        self.command(command, cx);
    }

    // The pointer entered or left `track`'s row: a click on it then plays without looking the sound up first.
    pub(super) fn warm(&mut self, track: &Track, hovered: bool, cx: &mut Context<Self>) {
        let Some(uri) = track.uri.clone() else { return };
        if !hovered {
            self.warming.take_if(|(warming, _)| *warming == uri);
            return;
        }
        let (api, warmed) = (self.api.clone(), uri.clone());
        let task = cx.spawn(async move |_, cx| {
            cx.background_executor().timer(WARM_AFTER).await;
            api.preload(&warmed);
        });
        self.warming = Some((uri, task));
    }

    // What the open page plays as: its list or its artist.
    pub(super) fn page_context(&self) -> Option<String> {
        match &self.browse.page {
            Page::Listing(uri) | Page::Artist(uri) => Some(uri.clone()),
            Page::Home | Page::Search(_) | Page::Lyrics | Page::Browse | Page::Genre(_) => None,
        }
    }

    // Plays a whole list, album or artist from its start.
    pub(super) fn play_context(&mut self, uri: String, cx: &mut Context<Self>) {
        self.command(Command::PlayTrack(uri), cx);
    }

    // Whether `uri` is what's playing from.
    pub(super) fn is_playing_from(&self, uri: &str) -> bool {
        self.state.as_ref().and_then(|s| s.context_uri.as_deref()) == Some(uri)
    }

    // The open page plays, or pauses if it's already what plays.
    pub(super) fn play_page(&mut self, cx: &mut Context<Self>) {
        let Some(context) = self.page_context() else { return };
        match self.is_playing_from(&context) {
            true => self.toggle_play(cx),
            false => self.play_context(context, cx),
        }
    }

    pub(super) fn spawn_load(&mut self, cx: &mut Context<Self>, work: impl AsyncFnOnce(gpui_kit::WeakEntity<Self>, &mut gpui_kit::AsyncApp) + 'static) {
        self.loads.retain(|t| !t.is_ready());
        self.loads.push(cx.spawn(work));
    }

    pub(super) fn load_queue(&mut self, cx: &mut Context<Self>) {
        let api = self.api.clone();
        self.loads.push(cx.spawn(async move |this, cx| {
            let queue = api.queue().await;
            this.update(cx, |this, cx| {
                this.queue = loaded(queue);
                cx.notify();
            })
            .ok();
        }));
    }

    // Your library under the column's filter, sort and folder, as its cache key.
    pub(super) fn library_key(&self) -> String {
        format!("{:?}|{:?}|{}", self.filter, self.order, self.folder.as_ref().map_or("", |(uri, _)| uri.as_str()))
    }

    // The library as last read under its filter, sort and folder, read again when that's stale.
    pub(super) fn reload_library(&mut self, cx: &mut Context<Self>) {
        let key = self.library_key();
        self.library = self.library_seen.cached(&key).map_or(Loaded::Loading, Loaded::Ready);
        self.fetch_library(key, cx);
    }

    // Your library changed: every view of it reads again on next use, the open one now.
    pub(super) fn load_library(&mut self, cx: &mut Context<Self>) {
        self.library_seen.changed(|_| true);
        let key = self.library_key();
        if !matches!(self.library, Loaded::Ready(_)) {
            self.library = self.library_seen.cached(&key).map_or(Loaded::Loading, Loaded::Ready);
        }
        self.fetch_library(key, cx);
    }

    fn fetch_library(&mut self, key: String, cx: &mut Context<Self>) {
        if !self.library_seen.should_fetch(&key) {
            return;
        }
        let (api, filter, order) = (self.api.clone(), self.filter, self.order);
        let folder = self.folder.as_ref().map(|(uri, _)| uri.clone());
        self.spawn_load(cx, async move |this, cx| {
            let items = api.browse(async move |link| catalog::library(&link, filter, order, folder).await).await;
            this.update(cx, |this, cx| {
                match &items {
                    Ok(items) => this.library_seen.store(&key, items.clone()),
                    Err(_) => this.library_seen.failed(&key),
                }
                if this.library_key() != key {
                    return;
                }
                match items {
                    Err(_) if matches!(this.library, Loaded::Ready(_)) => {}
                    items => this.library = loaded(items),
                }
                cx.notify();
            })
            .ok();
        });
    }

    // Reads from the disk tier have landed: a page or library view still loading takes what it found.
    pub(crate) fn disk_landed(&mut self, cx: &mut Context<Self>) {
        let seen = &mut self.browse.seen;
        let any = [seen.home.drain(), seen.listings.drain(), seen.artists.drain(), seen.found.drain(), seen.genres.drain(), self.library_seen.drain()].contains(&true);
        if !any {
            return;
        }
        if matches!(self.library, Loaded::Loading)
            && let Some(items) = self.library_seen.peek(&self.library_key())
        {
            self.library = Loaded::Ready(items);
        }
        self.browse.landed_from_disk();
        self.listing_changed(cx);
        cx.notify();
    }

    pub(super) fn load_glow(&mut self, url: String, cx: &mut Context<Self>) {
        if self.glow.as_ref().is_some_and(|(from, _)| *from == url) {
            return;
        }
        self.loads.push(cx.spawn(async move |this, cx| {
            let Some(light) = glow::fetch(url.clone()).await else { return };
            this.update(cx, |this, cx| {
                this.glow = Some((url, light));
                cx.notify();
            })
            .ok();
        }));
    }

    fn search_later(&mut self, query: String, cx: &mut Context<Self>) {
        self.pending_search = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SEARCH_AFTER).await;
            this.update(cx, |this, cx| {
                match query.is_empty() {
                    true if matches!(this.browse.page, Page::Search(_)) => this.go(Page::Home, cx),
                    true => {}
                    false if matches!(this.browse.page, Page::Search(_)) => {
                        // Typing on refines the search in place, not a page per keystroke.
                        this.browse.page = Page::Search(query);
                        this.open_page(cx);
                    }
                    false => this.go(Page::Search(query), cx),
                }
            })
            .ok();
        }));
    }

    // While a scrubber shows a playing track, redraws once a second so its clock runs; stops when nothing needs it.
    fn keep_time(&mut self, cx: &mut Context<Self>) {
        let needed = self.shown && self.state.as_ref().is_some_and(|s| s.playing);
        if !needed {
            self.tick = None;
            return;
        }
        if self.tick.is_some() {
            return;
        }
        // Ends when `tick` is dropped (closed, paused) or the view is gone.
        self.tick = Some(cx.spawn(async move |this, cx| {
            let mut shown = -1;
            loop {
                cx.background_executor().timer(TICK).await;
                let alive = this.update(cx, |this, cx| {
                    let second = this.state.as_ref().map_or(0, |s| s.position_ms(chrono::Utc::now().timestamp_millis()) / 1000);
                    if second != shown {
                        shown = second;
                        cx.notify();
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        }));
    }
}

pub enum PlayerEvent {
    SignIn,
    SignOut,
    // A line for the app's toast; with Undo, it calls `undo` back.
    Toast(String),
    Undoable(String),
    // A menu for the app to open at a point, built from the player each time it's drawn; and that it changed.
    Menu(gpui_kit::Point<gpui_kit::Pixels>, super::menu::MenuBuild),
    MenuChanged,
}

impl gpui_kit::EventEmitter<PlayerEvent> for SpotifyPlayer {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Popup {
    Devices,
    // The sort menus over your library and over a list.
    LibrarySort,
    ListSort,
    Account,
    // The library header's Create menu (create.rs).
    Create,
}

#[derive(Clone, Copy)]
enum Setting {
    Shuffle,
    Repeat,
}

pub(super) fn loaded<T>(result: Result<T, String>) -> Loaded<T> {
    match result {
        Ok(value) => Loaded::Ready(value),
        Err(why) => Loaded::Failed(why),
    }
}

// The same song: by its URI, or by name and first artist for a local file.
pub(super) fn same(a: &Track, b: &Track) -> bool {
    match (&a.uri, &b.uri) {
        (Some(x), Some(y)) => x == y,
        _ => a.name == b.name && a.artists.first() == b.artists.first(),
    }
}

// Spotify's refusal as a line the player can show.
fn refusal(why: &str) -> String {
    match why {
        w if w.contains("403") || w.contains("Forbidden") => "That needs Spotify Premium.".into(),
        w if w.contains("404") || w.contains("Not Found") => "Open Spotify on a device first.".into(),
        _ => "Spotify didn't take that. Try again.".into(),
    }
}
