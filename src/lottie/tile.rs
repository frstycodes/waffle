// One Lottie where the app shows it: its first frame while still, looping while `moving`.
//
// Each is a small view of its own, drawn cached, so a new frame redraws the tile and nothing around it. It
// lives as an element's state: scrolled out of a list or closed with its popover, it is dropped and its loop
// ends. It holds still while its window is unfocused or it's covered or clipped away. Frames are drawn off the
// main thread, a few at a time, and kept in one cache with a byte cap, shared by every place that shows them.
//
// The budget: a loop plays by itself only once room for all its frames is set aside in LOOP_BYTES of that
// cache, so each is drawn once and replayed. One that doesn't fit stays on its still and plays while pointed
// at. Only a sticker in chat (`live`), too large to keep, may be drawn as it plays: MOST_LIVE at a time.
use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, VecDeque},
    rc::Rc,
    sync::{Arc, LazyLock, Mutex},
    time::{Duration, Instant},
};

use futures::{
    FutureExt,
    future::{BoxFuture, Shared},
};
use gpui_kit::{AnyElement, App, Bounds, Context, Entity, ImageSource, IntoElement, ObjectFit, Pixels, Render, RenderImage, SharedString, StyleRefinement, Task, Window, canvas, div, img, prelude::*, px};
use tokio::sync::Semaphore;

use super::{
    Pace,
    model::{Animation, MOST_BYTES},
    picture,
};

// Drawn at twice its size, so it stays sharp on Retina.
const SHARP: f32 = 2.;
const CACHE_BYTES: usize = 32 << 20;
// The rest of the cache is for stills.
const LOOP_BYTES: usize = 24 << 20;
// A `live` loop past this is drawn as it plays, leaving the room to smaller ones.
const KEPT_LOOP_BYTES: usize = 8 << 20;
const MOST_LIVE: usize = 3;
// Files kept read, beyond the ones playing.
const KEPT_FILES: usize = 32;
const KEPT_BYTES: usize = 32 << 20;
const FETCH_TIMEOUT: Duration = Duration::from_secs(30);
// How often one that may not play now looks again.
const LOOK_AGAIN: Duration = Duration::from_millis(250);
// Frames drawn at once, across every tile.
static DRAWING: Semaphore = Semaphore::const_new(3);
// A heavy file plays slower instead of taking a core: its drawing rests this many times as long as it took.
const REST: u32 = 3;
// One that failed is asked for again after this long, then twice that, and then left.
const RETRY_AFTER: Duration = Duration::from_secs(15);
const TRIES: u32 = 3;

type Missing = Rc<dyn Fn(&App) -> AnyElement>;

/// A Lottie at `url`, contained in a square of `size`; `missing` stands in for one that can't be read or drawn.
#[derive(IntoElement)]
pub(crate) struct Lottie {
    url: SharedString,
    size: f32,
    moving: bool,
    live: bool,
    missing: Missing,
}

impl Lottie {
    pub(crate) fn new(url: impl Into<SharedString>, size: f32, missing: impl Fn(&App) -> AnyElement + 'static) -> Self {
        Self { url: url.into(), size, moving: false, live: false, missing: Rc::new(missing) }
    }

    pub(crate) fn moving(mut self, moving: bool) -> Self {
        self.moving = moving;
        self
    }

    /// May be drawn as it plays when it's too large to keep; for places that show a few at a time.
    pub(crate) fn live(mut self) -> Self {
        self.live = true;
        self
    }
}

// What the view around a tile keeps of it. Never the tile's own state: reading that would redraw the view on
// every frame.
struct Slot {
    tile: Entity<Tile>,
    moving: Cell<bool>,
}

impl RenderOnce for Lottie {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self { url, size, moving, live, missing } = self;
        let key = SharedString::from(format!("lottie-{size}-{url}"));
        let slot = window.use_keyed_state(key, cx, |_, cx| {
            // lint-allow(render-work): made once per place, when it first shows
            let tile = cx.new(|cx| Tile::new(url, (size * SHARP).round() as u32, moving, live, missing, cx));
            Slot { tile, moving: Cell::new(moving) }
        });
        let slot = slot.read(cx);
        let tile = slot.tile.clone();
        if slot.moving.replace(moving) != moving {
            let tile = tile.clone();
            cx.defer(move |cx| tile.update(cx, |tile, cx| tile.set_moving(moving, cx)));
        }
        tile.cached(StyleRefinement::default().size(px(size)).flex_none())
    }
}

struct Tile {
    url: SharedString,
    side: u32,
    moving: bool,
    live: bool,
    pointed: bool,
    seat: Option<Seat>,
    missing: Missing,
    shown: Option<(u32, Frame)>,
    animation: Option<Arc<Animation>>,
    failure: Option<Failure>,
    clock: Clock,
    // What of it showed when it was last painted.
    visible: Rc<Cell<Option<Bounds<Pixels>>>>,
    // The loop that keeps it on its frame; None once there's nothing left to do.
    playing: Option<Task<()>>,
}

struct Failure {
    at: Instant,
    tries: u32,
}

impl Failure {
    fn wait(&self) -> Duration {
        (RETRY_AFTER * self.tries).saturating_sub(self.at.elapsed())
    }
}

// Time spent playing.
#[derive(Default)]
struct Clock {
    held: Duration,
    since: Option<Instant>,
}

impl Clock {
    fn elapsed(&self) -> Duration {
        self.held + self.since.map_or(Duration::ZERO, |at| at.elapsed())
    }

    fn run(&mut self, on: bool) {
        match (on, self.since) {
            (true, None) => self.since = Some(on_the_beat(Instant::now())),
            (false, Some(_)) => {
                self.held = self.elapsed();
                self.since = None;
            }
            _ => {}
        }
    }
}

// Tiles start on one shared beat, so a picker full of them redraws together and not each in its turn.
fn on_the_beat(now: Instant) -> Instant {
    static FIRST: LazyLock<Instant> = LazyLock::new(Instant::now);
    let beat = Duration::from_secs_f32(1. / super::MOST_FPS);
    let into = now.saturating_duration_since(*FIRST).as_nanos() % beat.as_nanos();
    now.checked_sub(Duration::from_nanos(into as u64)).unwrap_or(now)
}

enum Step {
    Again,
    Load,
    Draw(u32),
    Wait(Duration),
    Done,
}

impl Tile {
    fn new(url: SharedString, side: u32, moving: bool, live: bool, missing: Missing, cx: &mut Context<Self>) -> Self {
        LIVE.with(|live| live.set(live.get() + 1));
        cx.on_release(|this, cx| {
            this.stand();
            if let Some((_, image)) = this.shown.take() {
                let_go(image, cx);
            }
            let left = LIVE.with(|live| live.replace(live.get().saturating_sub(1))).saturating_sub(1);
            if left == 0 {
                FRAMES.with_borrow_mut(Frames::clear).into_iter().for_each(|image| let_go(image, cx));
                if let Ok(mut files) = FILES.lock() {
                    files.clear();
                }
            }
        })
        .detach(); // lint-allow(detached-task): a release hook, gone with the tile
        Self { url, side, moving, live, pointed: false, seat: None, missing, shown: None, animation: None, failure: None, clock: Clock::default(), visible: Rc::default(), playing: None }
    }

    fn set_moving(&mut self, moving: bool, cx: &mut Context<Self>) {
        if self.moving == moving {
            return;
        }
        self.moving = moving;
        self.play(cx);
    }

    // Whether it may loop now: it has room for its frames, or the pointer is on it.
    fn sits(&mut self, pace: Pace) -> bool {
        if self.seat.is_none() {
            let frame = self.shown.as_ref().and_then(|(_, image)| image.as_bytes(0)).map_or(0, <[u8]>::len);
            if frame > 0 {
                let whole = frame.saturating_mul(pace.count as usize);
                self.seat = ROOM.with_borrow_mut(|room| room.take((self.url.clone(), self.side), whole, self.live));
            }
        }
        self.seat.is_some() || self.pointed
    }

    fn stand(&mut self) {
        if let Some(seat) = self.seat.take() {
            ROOM.with_borrow_mut(|room| room.give_back(seat));
        }
    }

    fn play(&mut self, cx: &mut Context<Self>) {
        if self.playing.is_some() {
            return;
        }
        self.playing = Some(cx.spawn(async move |this, cx| {
            loop {
                let Ok(step) = this.update(cx, |this, cx| this.step(cx)) else { return };
                match step {
                    Step::Again => {}
                    Step::Wait(time) => cx.background_executor().timer(time).await,
                    Step::Load | Step::Draw(_) => {
                        let Ok((url, side, known)) = this.update(cx, |this, _| (this.url.clone(), this.side, this.animation.clone())) else { return };
                        let animation = match known {
                            Some(animation) => Some(animation),
                            None => load(&url).await,
                        };
                        let started = Instant::now();
                        let drawn = match (&animation, &step) {
                            (Some(animation), Step::Draw(index)) => draw(animation.clone(), *index, side).await.map(|image| (*index, image)),
                            _ => None,
                        };
                        let took = started.elapsed();
                        let failed = animation.is_none() || (drawn.is_none() && matches!(step, Step::Draw(_)));
                        let updated = this.update(cx, |this, cx| {
                            this.animation = animation;
                            this.failure = failed.then(|| Failure { at: Instant::now(), tries: this.failure.as_ref().map_or(1, |f| f.tries + 1) });
                            match drawn {
                                Some((index, image)) => this.keep(index, Rc::new(image), cx),
                                None if failed => cx.notify(),
                                None => {}
                            }
                        });
                        if updated.is_err() {
                            return;
                        }
                        cx.background_executor().timer(took * REST).await;
                    }
                    Step::Done => return,
                }
            }
        }));
    }

    fn step(&mut self, cx: &mut Context<Self>) -> Step {
        // Painted on screen again, it starts over from here.
        if !self.on_screen() || self.failure.as_ref().is_some_and(|f| f.tries >= TRIES) {
            self.clock.run(false);
            self.stand();
            self.playing_ended();
            return Step::Done;
        }
        if let Some(wait) = self.failure.as_ref().map(Failure::wait).filter(|wait| !wait.is_zero()) {
            return Step::Wait(wait);
        }
        let pace = self.animation.as_deref().map(Pace::of);
        let loops = self.moving && pace.is_some_and(|pace| self.sits(pace));
        if !loops {
            self.stand();
            self.clock = Clock::default();
        }
        let plays = loops && self.may_play();
        self.clock.run(plays);
        let (index, next) = match pace {
            Some(pace) if loops => pace.at(self.clock.elapsed().as_secs_f32()),
            _ => (0, 0.),
        };
        if self.shown.as_ref().is_none_or(|(shown, _)| *shown != index) {
            let kept = FRAMES.with_borrow_mut(|frames| frames.get(&(self.url.clone(), self.side, index)));
            return match kept {
                Some(image) => {
                    self.show(index, image, cx);
                    Step::Again
                }
                None => Step::Draw(index),
            };
        }
        match pace {
            _ if !self.moving => {
                self.animation = None;
                self.playing_ended();
                Step::Done
            }
            None => Step::Load,
            Some(Pace { count: 1, .. }) => {
                self.playing_ended();
                Step::Done
            }
            Some(_) if !plays => Step::Wait(LOOK_AGAIN),
            Some(_) => Step::Wait(Duration::from_secs_f32(next.max(0.001))),
        }
    }

    // The loop is ending itself: detached, not dropped, since it's the one running this.
    fn playing_ended(&mut self) {
        if let Some(task) = self.playing.take() {
            task.detach(); // lint-allow(detached-task): it returns as soon as this step does
        }
    }

    fn on_screen(&self) -> bool {
        self.visible.get().is_some_and(shows)
    }

    fn may_play(&self) -> bool {
        self.visible.get().is_some_and(|visible| crate::gif::forced() || (crate::presence::may_animate() && crate::presence::is_visible(visible)))
    }

    fn keep(&mut self, index: u32, image: Frame, cx: &mut Context<Self>) {
        let bytes = image.as_bytes(0).map_or(0, <[u8]>::len);
        if index == 0 || matches!(self.seat, Some(Seat::Kept(_))) {
            let evicted = FRAMES.with_borrow_mut(|frames| frames.put((self.url.clone(), self.side, index), image.clone(), bytes));
            evicted.into_iter().for_each(|image| let_go(image, cx));
        }
        self.show(index, image, cx);
    }

    fn show(&mut self, index: u32, image: Frame, cx: &mut Context<Self>) {
        if let Some((_, old)) = self.shown.replace((index, image)) {
            let_go(old, cx);
        }
        cx.notify();
    }
}

impl Render for Tile {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("Lottie");
        let (visible, tile) = (self.visible.clone(), cx.weak_entity());
        let frame = self.shown.as_ref().map(|(_, image)| img(ImageSource::Render(Arc::clone(image))).size_full().object_fit(ObjectFit::Contain).into_any_element());
        div()
            .id("lottie")
            .relative()
            .size_full()
            .on_hover(cx.listener(|this, on: &bool, _, cx| {
                this.pointed = *on;
                this.play(cx);
            }))
            .children(frame.or_else(|| self.failure.is_some().then(|| (self.missing)(cx))))
            // What of it shows, recorded as it paints, where positions are final.
            .child(
                canvas(|_, _, _| {}, move |bounds, _, window, cx| {
                    let now = window.content_mask().bounds.intersect(&bounds);
                    let appeared = shows(now) && !visible.replace(Some(now)).is_some_and(shows);
                    if appeared {
                        cx.defer(move |cx| _ = tile.update(cx, |tile, cx| tile.play(cx)));
                    }
                })
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
            )
    }
}

fn shows(visible: Bounds<Pixels>) -> bool {
    visible.size.width > Pixels::ZERO && visible.size.height > Pixels::ZERO
}

// A drawn frame as tiles and the cache hold it. What gpui holds of the picture isn't counted, so the last of them
// to let go knows it is.
type Frame = Rc<Arc<RenderImage>>;

fn let_go(frame: Frame, cx: &mut App) {
    // Deferred: `drop_image` misses a window that is drawing, which gpui takes out of `App` meanwhile.
    cx.defer(move |cx| {
        if let Ok(image) = Rc::try_unwrap(frame) {
            cx.drop_image(image, None);
        }
    });
}

async fn draw(animation: Arc<Animation>, index: u32, side: u32) -> Option<Arc<RenderImage>> {
    let _turn = DRAWING.acquire().await.ok()?;
    let drawn = crate::discord::runtime().spawn_blocking(move || picture(&animation, index, side)).await.ok()??;
    Some(Arc::new(RenderImage::new([image::Frame::new(drawn)])))
}

thread_local! {
    static LIVE: Cell<usize> = const { Cell::new(0) };
    static FRAMES: RefCell<Frames> = RefCell::default();
    static ROOM: RefCell<Room> = RefCell::default();
}

type LoopKey = (SharedString, u32);

// A loop's leave to play by itself.
#[derive(Debug, PartialEq)]
enum Seat {
    // Its frames have room in the cache.
    Kept(LoopKey),
    // Drawn as it plays.
    Live,
}

// The loops playing by themselves: the bytes set aside for each kept one and how many tiles play it.
#[derive(Default)]
struct Room {
    kept: HashMap<LoopKey, (usize, usize)>, // lint-allow(unbounded-growth): capped by LOOP_BYTES, and a loop leaves with its last tile
    live: usize,
}

impl Room {
    fn take(&mut self, key: LoopKey, bytes: usize, live: bool) -> Option<Seat> {
        if let Some((_, tiles)) = self.kept.get_mut(&key) {
            *tiles += 1;
            return Some(Seat::Kept(key));
        }
        if live && bytes > KEPT_LOOP_BYTES {
            let free = self.live < MOST_LIVE;
            self.live += usize::from(free);
            return free.then_some(Seat::Live);
        }
        let taken: usize = self.kept.values().map(|(bytes, _)| bytes).sum();
        if bytes > LOOP_BYTES - taken {
            return None;
        }
        self.kept.insert(key.clone(), (bytes, 1));
        Some(Seat::Kept(key))
    }

    fn give_back(&mut self, seat: Seat) {
        match seat {
            Seat::Live => self.live -= 1,
            Seat::Kept(key) => {
                if let Some((_, tiles)) = self.kept.get_mut(&key) {
                    *tiles -= 1;
                    if *tiles == 0 {
                        self.kept.remove(&key);
                    }
                }
            }
        }
    }
}

type FrameKey = (SharedString, u32, u32);

struct Kept {
    image: Frame,
    bytes: usize,
    used: u64,
}

// Drawn frames by file, size and place in the loop, the least recently shown given up first.
#[derive(Default)]
struct Frames {
    kept: HashMap<FrameKey, Kept>,
    bytes: usize,
    clock: u64,
}

impl Frames {
    fn get(&mut self, key: &FrameKey) -> Option<Frame> {
        self.clock += 1;
        let kept = self.kept.get_mut(key)?;
        kept.used = self.clock;
        Some(kept.image.clone())
    }

    // Returns what made room for it.
    fn put(&mut self, key: FrameKey, image: Frame, bytes: usize) -> Vec<Frame> {
        self.clock += 1;
        let mut gone = Vec::new();
        self.bytes += bytes;
        if let Some(old) = self.kept.insert(key, Kept { image, bytes, used: self.clock }) {
            self.bytes -= old.bytes;
            gone.push(old.image);
        }
        while self.bytes > CACHE_BYTES {
            let Some(oldest) = self.kept.iter().min_by_key(|(_, kept)| kept.used).map(|(key, _)| key.clone()) else { break };
            if let Some(old) = self.kept.remove(&oldest) {
                self.bytes -= old.bytes;
                gone.push(old.image);
            }
        }
        gone
    }

    fn clear(&mut self) -> Vec<Frame> {
        self.bytes = 0;
        std::mem::take(&mut self.kept).into_values().map(|kept| kept.image).collect()
    }
}

type Load = Shared<BoxFuture<'static, Option<Arc<Animation>>>>;

// Files read lately and the ones on their way, so the places that show one sticker fetch it once.
static FILES: Mutex<VecDeque<(SharedString, Load)>> = Mutex::new(VecDeque::new());

async fn load(url: &SharedString) -> Option<Arc<Animation>> {
    let load = {
        let mut files = FILES.lock().ok()?;
        let found = files.iter().position(|(known, _)| known == url).and_then(|i| files.remove(i));
        let file = found.unwrap_or_else(|| (url.clone(), fetch(url.to_string()).boxed().shared()));
        let load = file.1.clone();
        files.push_back(file);
        let weight = |(_, load): &(SharedString, Load)| load.peek().and_then(Option::as_ref).map_or(0, |animation| animation.weight);
        let mut weighs: usize = files.iter().map(weight).sum();
        while files.len() > 1 && (files.len() > KEPT_FILES || weighs > KEPT_BYTES) {
            weighs -= files.pop_front().as_ref().map_or(0, weight);
        }
        load
    };
    let animation = load.await;
    if animation.is_none()
        && let Ok(mut files) = FILES.lock()
    {
        // Asked for again the next time it shows.
        files.retain(|(known, _)| known != url);
    }
    animation
}

async fn fetch(url: String) -> Option<Arc<Animation>> {
    let runtime = crate::discord::runtime();
    runtime
        .spawn(async move {
            let key = url.clone();
            let stored = tokio::task::spawn_blocking(move || crate::discord::demo_media(&key).or_else(|| crate::downloads::get_or_read(&key))).await.ok()?;
            let known = stored.is_some();
            let bytes = match stored {
                Some(bytes) => bytes,
                None => tokio::time::timeout(FETCH_TIMEOUT, download(&url)).await.ok()??,
            };
            let file = bytes.clone();
            let animation = tokio::task::spawn_blocking(move || Animation::read(&file)).await.ok()?.ok()?;
            if !known {
                crate::downloads::put(url, bytes);
            }
            Some(Arc::new(animation))
        })
        .await
        .ok()?
}

async fn download(url: &str) -> Option<bytes::Bytes> {
    let mut response = reqwest::get(url).await.ok()?.error_for_status().ok()?;
    let mut file = bytes::BytesMut::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if file.len() + chunk.len() > MOST_BYTES {
            return None;
        }
        file.extend_from_slice(&chunk);
    }
    Some(file.freeze())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame() -> Frame {
        Rc::new(Arc::new(RenderImage::new([image::Frame::new(image::RgbaImage::new(1, 1))])))
    }

    #[test]
    fn frames_stay_within_their_cap_and_the_least_shown_goes_first() {
        let mut frames = Frames::default();
        let key = |index| (SharedString::from("a"), 320, index);
        let third = CACHE_BYTES / 3;
        assert!((0..3).all(|i| frames.put(key(i), frame(), third).is_empty()));
        assert!(frames.get(&key(0)).is_some());
        assert_eq!(frames.put(key(3), frame(), third).len(), 1);
        assert!(frames.get(&key(1)).is_none(), "the one shown longest ago made room");
        assert!(frames.get(&key(0)).is_some() && frames.bytes <= CACHE_BYTES);
        assert_eq!(frames.clear().len(), 3);
        assert_eq!(frames.bytes, 0);
    }

    #[test]
    fn a_loop_plays_by_itself_only_with_room_for_its_frames() {
        let mut room = Room::default();
        let key = |name: &str| (SharedString::from(name.to_owned()), 136);
        let half = LOOP_BYTES / 2;
        let first = room.take(key("a"), half, false).expect("room for it");
        assert_eq!(room.take(key("b"), half, false), Some(Seat::Kept(key("b"))));
        assert_eq!(room.take(key("c"), 1, false), None, "full");
        assert_eq!(room.take(key("a"), half, false), Some(Seat::Kept(key("a"))), "a second tile shares the frames");
        room.give_back(first);
        assert_eq!(room.take(key("c"), 1, false), None, "the second tile still plays it");
        room.give_back(Seat::Kept(key("a")));
        assert_eq!(room.take(key("c"), half, false), Some(Seat::Kept(key("c"))));
        assert_eq!(room.take(key("huge"), usize::MAX, false), None);

        let seats: Vec<_> = (0..=MOST_LIVE).map(|_| room.take(key("chat"), LOOP_BYTES, true)).collect();
        assert_eq!(seats.iter().flatten().count(), MOST_LIVE);
        room.give_back(Seat::Live);
        assert_eq!(room.take(key("chat"), LOOP_BYTES, true), Some(Seat::Live));
    }

    #[test]
    fn a_held_clock_keeps_its_place() {
        let mut clock = Clock { held: Duration::from_secs(3), since: None };
        assert_eq!(clock.elapsed(), Duration::from_secs(3));
        clock.run(true);
        assert!(clock.elapsed() >= Duration::from_secs(3));
        clock.run(false);
        let held = clock.elapsed();
        assert_eq!(clock.elapsed(), held);
    }
}
