// The in-game overlay (design/game-overlay.html): a transparent window over the running game. Locked, it
// shows only what you pinned (the voice roster, the last lines of chat) and toasts, and the pointer passes
// through to the game. The Toggle Overlay keybind opens it: the game dims, a toolbar drops in, and the voice
// and chat widgets take the pointer and keyboard until Esc, the keybind, or a click on the game closes it.
//
// It shares the GPU with a game running flat out, so it draws as rarely as it can: its view keeps a snapshot
// of what it shows and redraws only when that snapshot changes, never on the app's own redraws.
mod chat;
mod hud;
mod native;
pub mod notices;
mod place;
mod text;
mod video;
mod widget_menu;
mod widgets;

use std::{sync::Arc, time::Duration};

use gpui_kit::{
    AnyElement, App, AppContext, Bounds, Context, Entity, InteractiveElement, IntoElement, KeyDownEvent, MouseButton, ParentElement, Pixels, Point, Render, SharedString, Styled, Subscription,
    ListState, ScrollHandle, Task, WeakEntity, Window, WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions,
    component::input::{InputEvent, InputState},
    div, image_cache,
};
use serde::{Deserialize, Serialize};

use crate::{Waffle, images::Images};

// Message toasts leave after this; a call's stays until it's answered or stops ringing.
const TOAST_FOR: Duration = Duration::from_secs(5);
// At most this many toasts stack in the corner; older ones leave first.
const MAX_TOASTS: usize = 3;
// How often the overlay checks it still covers the game, is on top, and that the game isn't in exclusive full screen.
const TOP_CHECK_EVERY: Duration = Duration::from_secs(2);
// Lines of chat a pinned chat keeps over the game, and how many are read for it while the overlay is locked.
const PINNED_LINES: usize = 3;
const LOCKED_LINES: usize = 10;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OverlayPrefs {
    pub enabled: bool,
    // Discord's "Show text chat notifications": messages that would notify you also toast over the game.
    pub chat_toasts: bool,
    pub stream_toasts: bool,
    pub playing_toasts: bool,
    // The same for other games you've played, while the one above is on.
    pub other_games_toasts: bool,
    // As the overlay opens: that the game can be streamed, and who else plays it.
    pub go_live_toasts: bool,
    pub activity_toasts: bool,
    // The toast that says the overlay is on, each time it opens.
    pub welcome: bool,
    pub corner: Corner,
    pub roster: RosterView,
    // Only who's talking shows while playing; everyone else is counted.
    pub only_talking: bool,
    // How big the pinned roster draws, VOICE_SCALE_MIN to VOICE_SCALE_MAX; the rest of the overlay keeps its size.
    pub voice_scale: f32,
    // How many people the roster lists, talkers first past it; 0 lists everyone.
    pub max_users: u8,
    pub pin_voice: bool,
    pub pin_chat: bool,
    pub pin_video: bool,
    // Games the overlay stays off for, by application id (or path, for an added program).
    pub off: Vec<String>,
    // Where you left each widget, [x, y, width, height] in the overlay's pixels; None until moved.
    pub voice_at: Option<[f32; 4]>,
    pub chat_at: Option<[f32; 4]>,
    pub video_at: Option<[f32; 4]>,
}

impl Default for OverlayPrefs {
    fn default() -> Self {
        Self { enabled: true, chat_toasts: true, stream_toasts: true, playing_toasts: true, other_games_toasts: true, go_live_toasts: true, activity_toasts: true, welcome: true, corner: Corner::TopRight, roster: RosterView::Both, only_talking: false, voice_scale: 1., max_users: 8, pin_voice: true, pin_chat: false, pin_video: false, off: Vec::new(), voice_at: None, chat_at: None, video_at: None }
    }
}

pub const VOICE_SCALE_MIN: f32 = 0.5;
pub const VOICE_SCALE_MAX: f32 = 2.;

// Where toasts land over the game.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl Corner {
    pub const ALL: [Corner; 4] = [Corner::TopLeft, Corner::TopRight, Corner::BottomLeft, Corner::BottomRight];
}

// What the roster shows of each person while you play.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RosterView {
    Both,
    Avatars,
    Names,
    // Everyone's avatar, and the name of whoever's talking.
    NamesTalking,
}

impl RosterView {
    pub const ALL: [RosterView; 4] = [RosterView::Both, RosterView::Avatars, RosterView::Names, RosterView::NamesTalking];
}

// Everything the overlay draws, read from the app. Compared on every app change; only a difference redraws.
#[derive(Clone, Debug, Default, PartialEq)]
struct Snapshot {
    game: Option<SharedString>,
    voice: Option<Voice>,
    chat: Arc<Vec<Line>>,
    pictures: Vec<video::Picture>,
    ringing: Option<Ringing>,
    prefs: OverlayPrefs,
    keys: SharedString,
}

#[derive(Clone, Debug, PartialEq)]
struct Voice {
    channel_id: String,
    channel: SharedString,
    place: Option<SharedString>,
    members: Vec<Member>,
    muted: bool,
    deafened: bool,
    // What the server holds, as its button's tooltip.
    mic_held: Option<&'static str>,
    ears_held: Option<&'static str>,
}

#[derive(Clone, Debug, PartialEq)]
struct Member {
    id: String,
    name: SharedString,
    avatar: SharedString,
    talking: bool,
    mic_off: bool,
    ears_off: bool,
}

#[derive(Clone, Debug, PartialEq)]
struct Line {
    id: String,
    author: SharedString,
    avatar: SharedString,
    text: SharedString,
}

#[derive(Clone, Debug, PartialEq)]
struct Ringing {
    channel_id: String,
    caller: SharedString,
}

#[derive(Clone, Debug, PartialEq)]
enum Toast {
    Ready,
    SendFailed,
    Message { id: String, author: SharedString, avatar: SharedString, line: SharedString },
    Stream { id: String, name: SharedString },
    Playing { id: String, name: SharedString, game: SharedString },
    GoLive(SharedString),
    AlsoPlay(SharedString),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Widget {
    Voice,
    Chat,
    Video,
}

#[derive(Clone, Copy, Debug)]
struct Drag {
    widget: Widget,
    resize: bool,
    from: Point<Pixels>,
    start: [f32; 4],
}

pub struct GameOverlay {
    waffle: WeakEntity<Waffle>,
    snap: Snapshot,
    open: bool,
    show_voice: bool,
    show_chat: bool,
    show_video: bool,
    // The picture picked for the video widget, and whether its select is down.
    video: Option<String>,
    choosing_video: bool,
    // Where the voice widget was right-clicked, while its menu is up.
    menu: Option<Point<Pixels>>,
    chat_list: ListState,
    toasts: Vec<(Toast, std::time::Instant)>,
    input: Entity<InputState>,
    drag: Option<Drag>,
    // A widget's rect while it's dragged; committed to prefs on release.
    live: Option<(Widget, [f32; 4])>,
    images: Entity<Images>,
    voice_scroll: ScrollHandle,
    expiry: Option<Task<()>>,
    // Keeps the overlay over the game's window and on top, and notices exclusive full screen; ends with the overlay.
    _over_game: Task<()>,
    _observe: Subscription,
    _input: Subscription,
}

impl Waffle {
    // Opens the overlay window when a game it's on for is running, and closes it when the game stops.
    pub(crate) fn sync_game_overlay(&mut self, cx: &mut Context<Self>) {
        let prefs = &self.prefs.game_overlay;
        let want = prefs.enabled && !crate::streamer_mode::hides(crate::streamer_mode::Hide::Overlay) && self.games.mine.as_ref().is_some_and(|g| !prefs.off.contains(&g.app_id));
        match (want, self.games.overlay) {
            (true, None) if !self.games.overlay_opening => self.open_game_overlay(cx),
            (false, Some(handle)) => {
                (self.games.overlay, self.games.overlay_video) = (None, None);
                cx.defer(move |cx| _ = handle.update(cx, |_, window, _| window.remove_window()));
            }
            _ => {}
        }
    }

    fn open_game_overlay(&mut self, cx: &mut Context<Self>) {
        // The primary display until the game's own window is found (`keep_over_game`).
        let Some(bounds) = cx.primary_display().map(|d| d.bounds()) else { return };
        self.games.overlay_opening = true;
        let waffle = cx.entity();
        cx.defer(move |cx| {
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds { origin: bounds.origin, size: bounds.size })),
                titlebar: None,
                kind: WindowKind::PopUp,
                focus: false,
                is_movable: false,
                is_resizable: false,
                is_minimizable: false,
                window_background: WindowBackgroundAppearance::Transparent,
                ..Default::default()
            };
            let view_waffle = waffle.clone();
            let opened = cx.open_window(options, move |window, cx| {
                native::pass_pointer(window, true);
                cx.new(|cx| {
                    let observe = cx.observe(&view_waffle, |this: &mut GameOverlay, waffle, cx| {
                        let snap = waffle.read(cx).overlay_snapshot(this.open, cx);
                        this.take(snap, cx);
                    });
                    GameOverlay::new(view_waffle.downgrade(), view_waffle.read(cx).overlay_snapshot(false, cx), observe, window, cx)
                })
            });
            cx.spawn(async move |cx| {
                let opened = opened.await;
                waffle.update(cx, |this, cx| {
                    this.games.overlay_opening = false;
                    let Ok(handle) = opened else { return };
                    this.games.overlay = Some(handle);
                    this.overlay_opened(cx);
                    // The game can have stopped while its overlay opened.
                    this.sync_game_overlay(cx);
                });
            })
            // lint-allow(detached-task): ends once the window is open
            .detach();
        });
    }

    pub(crate) fn toggle_game_overlay(&mut self, cx: &mut Context<Self>) {
        let Some(handle) = self.games.overlay else { return };
        cx.defer(move |cx| _ = handle.update(cx, |view, window, cx| view.set_open(!view.open, window, cx)));
    }

    pub(crate) fn open_overlay_chat(&mut self, cx: &mut Context<Self>) {
        let Some(handle) = self.games.overlay else { return };
        cx.defer(move |cx| {
            _ = handle.update(cx, |view, window, cx| {
                view.show_chat = true;
                view.set_open(true, window, cx);
            })
        });
    }

    // A message that notifies you also toasts over the game, while that's on.
    pub(crate) fn overlay_message(&self, message: &crate::discord::Message, cx: &mut Context<Self>) {
        let Some(handle) = self.games.overlay.filter(|_| self.prefs.game_overlay.chat_toasts && !crate::streamer_mode::hides(crate::streamer_mode::Hide::Notifications)) else { return };
        let place = self.channel_label(&message.channel_id);
        let text = self.notice_body(message, cx);
        let toast = Toast::Message { id: message.id.clone(), author: message.author.name.clone().into(), avatar: message.author.avatar.clone().into(), line: format!("{place}: {text}").into() };
        cx.defer(move |cx| _ = handle.update(cx, |view, _, cx| view.push(toast, cx)));
    }

    fn channel_label(&self, channel_id: &str) -> String {
        if let Some(dm) = self.dms.iter().find(|d| d.id == channel_id) {
            return dm.recipient.as_ref().map(|r| r.name.clone()).unwrap_or_else(|| dm.name.clone());
        }
        let channel = self.guilds.iter().flat_map(|g| g.channels.iter()).find(|c| c.id == channel_id);
        channel.map(|c| format!("#{}", c.name)).unwrap_or_default()
    }

    // The call chat's history grew without an app-wide redraw, which is what the overlay follows.
    pub(crate) fn refresh_game_overlay(&self, cx: &mut Context<Self>) {
        let Some(handle) = self.games.overlay else { return };
        cx.defer(move |cx| _ = handle.update(cx, |view, _, cx| view.reread(cx)));
    }

    // Everything loaded of the chat while the overlay is `open`; only its last lines while it's locked.
    fn overlay_snapshot(&self, open: bool, cx: &gpui_kit::App) -> Snapshot {
        let me = self.me.as_ref().map(|m| m.id.as_str());
        let voice = self.call.as_ref().map(|call| Voice {
            channel_id: call.channel.id.clone(),
            channel: call.channel.name.clone().into(),
            place: call.guild_id.as_ref().and_then(|id| self.guilds.iter().find(|g| &g.id == id)).map(|g| g.name.clone().into()),
            members: self
                .participants()
                .into_iter()
                .map(|v| {
                    let user = v.user.clone();
                    let is_me = Some(v.user_id.as_str()) == me;
                    Member {
                        talking: self.speaking(&v.user_id),
                        mic_off: if is_me { self.muted || self.deafened || v.server_muted } else { v.muted || v.server_muted },
                        ears_off: if is_me { self.deafened || v.server_deafened } else { v.deafened || v.server_deafened },
                        name: user.as_ref().map(|u| self.member_name(u, cx)).unwrap_or_else(|| self.user_name(&v.user_id, cx)).into(),
                        avatar: user.map(|u| u.avatar).unwrap_or_else(|| self.user_avatar(&v.user_id, cx)).into(),
                        id: v.user_id,
                    }
                })
                .collect(),
            muted: self.muted || self.deafened,
            deafened: self.deafened,
            mic_held: self.mic_held(),
            ears_held: self.ears_held(),
        });
        // A voice channel's chat is the channel itself.
        let chat: Option<Vec<Line>> = self.call.as_ref().and_then(|c| self.feeds.get(&c.channel.id)).map(|feed| {
            let start = if open { 0 } else { feed.messages.len().saturating_sub(LOCKED_LINES) };
            feed.messages[start..]
                .iter()
                .filter(|m| self.hidden_author(&m.author.id).is_none())
                .map(|m| Line { id: m.id.clone(), author: self.member_name(&m.author, cx).into(), avatar: m.author.avatar.clone().into(), text: crate::p2p::app::summary(m).map_or_else(|| self.overlay_text(&m.content, cx), |summary| format!("Shared {summary}")).into() })
                .collect()
        });
        let ringing = self.ringing_in.as_ref().map(|id| Ringing { channel_id: id.clone(), caller: self.dm_caller(id, cx).into() });
        let keys = self.prefs.keybinds.iter().find(|k| k.enabled && k.action == crate::hotkeys::Action::ToggleGameOverlay).and_then(|k| k.keys.as_deref()).map(crate::hotkeys::display);
        Snapshot {
            game: self.games.mine.as_ref().map(|g| g.name.clone().into()),
            voice,
            chat: Arc::new(chat.unwrap_or_default()),
            pictures: self.overlay_pictures(cx),
            ringing,
            prefs: self.prefs.game_overlay.clone(),
            keys: keys.unwrap_or_default().into(),
        }
    }
}

impl GameOverlay {
    fn new(waffle: WeakEntity<Waffle>, snap: Snapshot, _observe: Subscription, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Send a message"));
        let _input = cx.subscribe_in(&input, window, |this, input, event: &InputEvent, window, cx| {
            if let InputEvent::PressEnter { .. } = event {
                this.send(input.clone(), window, cx);
            }
        });
        let chat_list = chat::new_list(cx.weak_entity());
        chat::follow(&chat_list, &[], &snap.chat);
        let mut overlay = Self {
            waffle,
            snap,
            open: false,
            show_voice: true,
            show_chat: true,
            show_video: false,
            video: None,
            choosing_video: false,
            menu: None,
            chat_list,
            toasts: Vec::new(),
            input,
            drag: None,
            live: None,
            images: crate::images::new_cache(cx),
            voice_scroll: ScrollHandle::new(),
            expiry: None,
            _over_game: Self::keep_over_game(window, cx),
            _observe,
            _input,
        };
        overlay.publish_video(cx);
        if overlay.snap.prefs.welcome {
            overlay.push(Toast::Ready, cx);
        }
        overlay
    }

    // A new reading of the app: drawn only if something in it changed.
    fn take(&mut self, snap: Snapshot, cx: &mut Context<Self>) {
        if snap == self.snap {
            return;
        }
        chat::follow(&self.chat_list, &self.snap.chat, &snap.chat);
        self.snap = snap;
        self.publish_video(cx);
        cx.notify();
    }

    fn reread(&mut self, cx: &mut Context<Self>) {
        if let Some(waffle) = self.waffle.upgrade() {
            let snap = waffle.read(cx).overlay_snapshot(self.open, cx);
            self.take(snap, cx);
        }
    }

    // Moves the overlay over the game's window and re-raises it every few seconds, and says once, as a desktop notification, when the game is in
    // exclusive full screen, where nothing can draw over it (as Discord asks for borderless).
    // GAP: polled; a foreground-change hook would re-raise the moment the game takes focus.
    fn keep_over_game(window: &mut Window, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn_in(window, async move |this, cx| {
            let mut warned = false;
            loop {
                let due = this.update_in(cx, |this, window, cx| {
                    // Left where it is while you're using it.
                    let pid = this.waffle.upgrade().and_then(|w| w.read(cx).games.mine.as_ref().map(|g| g.pid)).filter(|_| !this.open)?;
                    place::over_game(window, pid)
                });
                match due {
                    Ok(Some(due)) => due.go(),
                    Ok(None) => {}
                    Err(_) => break,
                }
                cx.background_executor().timer(TOP_CHECK_EVERY).await;
                let alive = this.update_in(cx, |this, window, _| {
                    native::raise(window);
                    if !warned && native::exclusive_fullscreen() {
                        warned = true;
                        let game = this.snap.game.clone().unwrap_or_else(|| "your game".into());
                        crate::notify::post("The overlay can't show over this game", &format!("{game} is in exclusive full screen. Switch it to borderless or windowed in its display settings to see the overlay."), String::new());
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        })
    }

    fn set_open(&mut self, open: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.open == open {
            return;
        }
        self.open = open;
        (self.drag, self.menu, self.choosing_video) = (None, None, false);
        self.reread(cx);
        self.publish_video(cx);
        native::pass_pointer(window, !open);
        match open {
            true => {
                native::note_keyboard();
                window.activate_window();
                self.input.update(cx, |state, cx| state.focus(window, cx));
            }
            false => native::release_keyboard(window),
        }
        cx.notify();
    }

    fn push(&mut self, toast: Toast, cx: &mut Context<Self>) {
        if self.toasts.iter().any(|(t, _)| *t == toast) {
            return;
        }
        self.toasts.insert(0, (toast, std::time::Instant::now()));
        self.toasts.truncate(MAX_TOASTS);
        self.arm_expiry(cx);
        cx.notify();
    }

    // One timer for the oldest toast; it re-arms itself while any are left.
    fn arm_expiry(&mut self, cx: &mut Context<Self>) {
        let Some(oldest) = self.toasts.iter().map(|(_, at)| *at).min() else { return };
        let wait = TOAST_FOR.saturating_sub(oldest.elapsed());
        self.expiry = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            _ = this.update(cx, |this, cx| {
                let before = this.toasts.len();
                this.toasts.retain(|(_, at)| at.elapsed() < TOAST_FOR);
                if this.toasts.len() != before {
                    cx.notify();
                }
                this.arm_expiry(cx);
            });
        }));
    }

    fn send(&mut self, input: Entity<InputState>, window: &mut Window, cx: &mut Context<Self>) {
        let text = input.read(cx).value().trim().to_owned();
        if text.is_empty() {
            return;
        }
        input.update(cx, |state, cx| state.set_value("", window, cx));
        let Ok(Some(sent)) = self.waffle.update(cx, |waffle, cx| waffle.send_overlay_message(text.clone(), cx)) else { return };
        cx.spawn_in(window, async move |this, cx| {
            if sent.await {
                return;
            }
            // Back in the field to try again, unless something new was typed meanwhile.
            _ = this.update_in(cx, |this, window, cx| {
                input.update(cx, |state, cx| {
                    if state.value().is_empty() {
                        state.set_value(text, window, cx);
                    }
                });
                this.push(Toast::SendFailed, cx);
            });
        })
        .detach(); // lint-allow(detached-task): ends when the send returns, holding a WeakEntity
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.open && event.keystroke.key == "escape" {
            if self.menu.take().is_some() {
                return cx.notify();
            }
            self.set_open(false, window, cx);
        }
    }

    fn with_waffle(&self, cx: &mut App, f: impl FnOnce(&mut Waffle, &mut Context<Waffle>)) {
        _ = self.waffle.update(cx, f);
    }
}

impl Waffle {
    // Sends to the call's chat; the task says whether Discord took it. None outside a call.
    fn send_overlay_message(&mut self, text: String, cx: &mut Context<Self>) -> Option<Task<bool>> {
        let (client, channel) = (self.client.clone()?, self.call.as_ref()?.channel.id.clone());
        Some(cx.spawn(async move |_, _| {
            let sent = client.send_message(&channel, &text, &crate::nonce(), None, false, Default::default()).await;
            if let Err(error) = &sent {
                eprintln!("overlay message: {error}");
            }
            sent.is_ok()
        }))
    }
}

impl Render for GameOverlay {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("GameOverlay");
        self.images.update(cx, |images, cx| images.next_frame(cx));
        let layers: Vec<AnyElement> = match self.open {
            true => self.open_layers(window, cx),
            false => self.locked_layers(window, cx),
        };
        let root = div().id("game-overlay").size_full().relative().on_key_down(cx.listener(Self::on_key)).children(layers).child(self.toasts_layer(cx));
        let root = match self.open {
            true => root.on_mouse_move(cx.listener(Self::on_drag_move)).on_mouse_up(MouseButton::Left, cx.listener(Self::on_drag_end)),
            false => root,
        };
        image_cache(self.images.clone()).size_full().child(root)
    }
}
