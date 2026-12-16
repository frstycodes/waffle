// The in-game overlay (design/game-overlay.html): a transparent window over the running game. Locked, it
// shows only what you pinned (the voice roster, the last lines of chat) and toasts, and the pointer passes
// through to the game. The Toggle Overlay keybind opens it: the game dims, a toolbar drops in, and the voice
// and chat widgets take the pointer and keyboard until Esc, the keybind, or a click on the game closes it.
//
// It shares the GPU with a game running flat out, so it draws as rarely as it can: its view keeps a snapshot
// of what it shows and redraws only when that snapshot changes, never on the app's own redraws.
mod hud;
mod native;
mod widgets;

use std::time::Duration;

use gpui_kit::{
    AnyElement, App, AppContext, Bounds, Context, Entity, InteractiveElement, IntoElement, KeyDownEvent, MouseButton, ParentElement, Pixels, Point, Render, SharedString, Styled, Subscription,
    ScrollHandle, Task, WeakEntity, Window, WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions,
    component::input::{InputEvent, InputState},
    div, image_cache,
};
use serde::{Deserialize, Serialize};

use crate::{Waffle, images::Images};

// Message toasts leave after this; a call's stays until it's answered or stops ringing.
const TOAST_FOR: Duration = Duration::from_secs(5);
// At most this many toasts stack in the corner; older ones leave first.
const MAX_TOASTS: usize = 3;
// How often, on Windows, the overlay checks it's still on top and that the game isn't in exclusive full screen.
const TOP_CHECK_EVERY: Duration = Duration::from_secs(2);
// Lines of chat a pinned chat keeps over the game, and the open chat widget shows.
const PINNED_LINES: usize = 3;
const CHAT_LINES: usize = 30;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OverlayPrefs {
    pub enabled: bool,
    // Discord's "Show text chat notifications": messages that would notify you also toast over the game.
    pub chat_toasts: bool,
    pub corner: Corner,
    pub roster: RosterView,
    // Only who's talking shows while playing; everyone else is counted.
    pub only_talking: bool,
    // How big the pinned roster draws, VOICE_SCALE_MIN to VOICE_SCALE_MAX; the rest of the overlay keeps its size.
    pub voice_scale: f32,
    pub pin_voice: bool,
    pub pin_chat: bool,
    // Games the overlay stays off for, by application id (or path, for an added program).
    pub off: Vec<String>,
    // Where you left each widget, [x, y, width, height] in the overlay's pixels; None until moved.
    pub voice_at: Option<[f32; 4]>,
    pub chat_at: Option<[f32; 4]>,
}

impl Default for OverlayPrefs {
    fn default() -> Self {
        Self { enabled: true, chat_toasts: true, corner: Corner::TopRight, roster: RosterView::Both, only_talking: false, voice_scale: 1., pin_voice: true, pin_chat: false, off: Vec::new(), voice_at: None, chat_at: None }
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
}

impl RosterView {
    pub const ALL: [RosterView; 3] = [RosterView::Both, RosterView::Avatars, RosterView::Names];
}

// Everything the overlay draws, read from the app. Compared on every app change; only a difference redraws.
#[derive(Clone, Debug, Default, PartialEq)]
struct Snapshot {
    game: Option<SharedString>,
    voice: Option<Voice>,
    chat: Vec<Line>,
    ringing: Option<Ringing>,
    prefs: OverlayPrefs,
    keys: SharedString,
}

#[derive(Clone, Debug, PartialEq)]
struct Voice {
    channel: SharedString,
    place: Option<SharedString>,
    members: Vec<Member>,
    muted: bool,
    deafened: bool,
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
    Message { id: String, author: SharedString, avatar: SharedString, line: SharedString },
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Widget {
    Voice,
    Chat,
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
    toasts: Vec<(Toast, std::time::Instant)>,
    input: Entity<InputState>,
    drag: Option<Drag>,
    // A widget's rect while it's dragged; committed to prefs on release.
    live: Option<(Widget, [f32; 4])>,
    images: Entity<Images>,
    voice_scroll: ScrollHandle,
    expiry: Option<Task<()>>,
    // Windows only: keeps the overlay on top and notices exclusive full screen; ends with the overlay.
    on_top: Option<Task<()>>,
    _observe: Subscription,
    _input: Subscription,
}

impl Waffle {
    // Opens the overlay window when a game it's on for is running, and closes it when the game stops.
    pub(crate) fn sync_game_overlay(&mut self, cx: &mut Context<Self>) {
        let prefs = &self.prefs.game_overlay;
        let want = prefs.enabled && self.games.mine.as_ref().is_some_and(|g| !prefs.off.contains(&g.app_id));
        match (want, self.games.overlay) {
            (true, None) => self.open_game_overlay(cx),
            (false, Some(handle)) => {
                self.games.overlay = None;
                cx.defer(move |cx| _ = handle.update(cx, |_, window, _| window.remove_window()));
            }
            _ => {}
        }
    }

    fn open_game_overlay(&mut self, cx: &mut Context<Self>) {
        // GAP: the overlay covers the primary display; the game's own display isn't known from its process.
        let Some(bounds) = cx.primary_display().map(|d| d.bounds()) else { return };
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
            let opened = cx.open_window(options, |window, cx| {
                native::pass_pointer(window, true);
                cx.new(|cx| {
                    let observe = cx.observe(&waffle, |this: &mut GameOverlay, waffle, cx| {
                        let snap = waffle.read(cx).overlay_snapshot(cx);
                        if snap != this.snap {
                            this.snap = snap;
                            cx.notify(); // lint-allow(global-notify): this cx is the overlay window's view (GameOverlay), not Waffle, and only when its snapshot changed
                        }
                    });
                    GameOverlay::new(waffle.downgrade(), waffle.read(cx).overlay_snapshot(cx), observe, window, cx)
                })
            });
            if let Ok(handle) = opened {
                waffle.update(cx, |this, _| this.games.overlay = Some(handle));
            }
        });
    }

    pub(crate) fn toggle_game_overlay(&mut self, cx: &mut Context<Self>) {
        let Some(handle) = self.games.overlay else { return };
        cx.defer(move |cx| _ = handle.update(cx, |view, window, cx| view.set_open(!view.open, window, cx)));
    }

    // A message that notifies you also toasts over the game, while that's on.
    pub(crate) fn overlay_message(&self, message: &crate::discord::Message, cx: &mut Context<Self>) {
        let Some(handle) = self.games.overlay.filter(|_| self.prefs.game_overlay.chat_toasts) else { return };
        let place = self.channel_label(&message.channel_id);
        let text = match crate::p2p::app::summary(message) {
            Some(summary) => format!("Shared {summary}"),
            None if message.content.is_empty() => "Sent an attachment".to_owned(),
            None => message.content.clone(),
        };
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

    fn overlay_snapshot(&self, cx: &gpui_kit::App) -> Snapshot {
        let me = self.me.as_ref().map(|m| m.id.as_str());
        let voice = self.call.as_ref().map(|call| Voice {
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
                        mic_off: if is_me { self.muted || self.deafened } else { v.muted || v.server_muted },
                        ears_off: if is_me { self.deafened } else { v.deafened || v.server_deafened },
                        name: user.as_ref().map(|u| self.member_name(u, cx)).unwrap_or_else(|| self.user_name(&v.user_id, cx)).into(),
                        avatar: user.map(|u| u.avatar).unwrap_or_else(|| self.user_avatar(&v.user_id, cx)).into(),
                        id: v.user_id,
                    }
                })
                .collect(),
            muted: self.muted,
            deafened: self.deafened,
        });
        // A voice channel's chat is the channel itself.
        let chat = self.call.as_ref().and_then(|c| self.feeds.get(&c.channel.id)).map(|feed| {
            let start = feed.messages.len().saturating_sub(CHAT_LINES);
            feed.messages[start..]
                .iter()
                .map(|m| Line { id: m.id.clone(), author: self.member_name(&m.author, cx).into(), avatar: m.author.avatar.clone().into(), text: crate::p2p::app::summary(m).map_or_else(|| m.content.clone(), |summary| format!("Shared {summary}")).into() })
                .collect()
        });
        let ringing = self.ringing_in.as_ref().map(|id| Ringing { channel_id: id.clone(), caller: self.dm_caller(id, cx).into() });
        let keys = self.prefs.keybinds.iter().find(|k| k.action == crate::hotkeys::Action::ToggleGameOverlay).and_then(|k| k.keys.as_deref()).map(crate::hotkeys::display);
        Snapshot {
            game: self.games.mine.as_ref().map(|g| g.name.clone().into()),
            voice,
            chat: chat.unwrap_or_default(),
            ringing,
            prefs: self.prefs.game_overlay.clone(),
            keys: keys.unwrap_or_default().into(),
        }
    }
}

impl GameOverlay {
    fn new(waffle: WeakEntity<Waffle>, snap: Snapshot, _observe: Subscription, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx));
        let _input = cx.subscribe_in(&input, window, |this, input, event: &InputEvent, window, cx| {
            if let InputEvent::PressEnter { .. } = event {
                this.send(input.clone(), window, cx);
            }
        });
        let mut overlay = Self {
            waffle,
            snap,
            open: false,
            show_voice: true,
            show_chat: true,
            toasts: Vec::new(),
            input,
            drag: None,
            live: None,
            images: crate::images::new_cache(cx),
            voice_scroll: ScrollHandle::new(),
            expiry: None,
            on_top: None,
            _observe,
            _input,
        };
        overlay.push(Toast::Ready, cx);
        if cfg!(target_os = "windows") {
            overlay.on_top = Some(Self::keep_on_top(window, cx));
        }
        overlay
    }

    // Re-raises the overlay every few seconds, and says once, as a desktop notification, when the game is in
    // exclusive full screen, where nothing can draw over it (as Discord asks for borderless).
    // GAP: polled; a foreground-change hook would re-raise the moment the game takes focus.
    fn keep_on_top(window: &mut Window, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn_in(window, async move |this, cx| {
            let mut warned = false;
            loop {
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
        self.drag = None;
        native::pass_pointer(window, !open);
        match open {
            true => {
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
        _ = self.waffle.update(cx, |waffle, cx| waffle.send_overlay_message(text, cx));
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.open && event.keystroke.key == "escape" {
            self.set_open(false, window, cx);
        }
    }

    fn with_waffle(&self, cx: &mut App, f: impl FnOnce(&mut Waffle, &mut Context<Waffle>)) {
        _ = self.waffle.update(cx, f);
    }
}

impl Waffle {
    // GAP: a failed send is dropped, as the profile popout's quick message is; the call chat shows what went out.
    fn send_overlay_message(&mut self, text: String, cx: &mut Context<Self>) {
        let (Some(client), Some(channel)) = (self.client.clone(), self.call.as_ref().map(|c| c.channel.id.clone())) else { return };
        cx.spawn(async move |_, _| {
            let _ = client.send_message(&channel, &text, &crate::nonce(), None, false, Default::default()).await;
        })
        // lint-allow(detached-task): ends when the send returns, and holds no entity.
        .detach();
    }
}

impl Render for GameOverlay {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("GameOverlay");
        self.images.update(cx, |images, cx| images.next_frame(cx));
        let layers: Vec<AnyElement> = match self.open {
            true => self.open_layers(window, cx),
            false => self.locked_layers(cx),
        };
        let root = div().id("game-overlay").size_full().relative().on_key_down(cx.listener(Self::on_key)).children(layers).child(self.toasts_layer(cx));
        let root = match self.open {
            true => root.on_mouse_move(cx.listener(Self::on_drag_move)).on_mouse_up(MouseButton::Left, cx.listener(Self::on_drag_end)),
            false => root,
        };
        image_cache(self.images.clone()).size_full().child(root)
    }
}
