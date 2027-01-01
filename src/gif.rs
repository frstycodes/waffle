// Discord's GIFs (Tenor, Klipy, Giphy) arrive as silent looping MP4s, which Discord plays inline. Real .gif files
// (uploads, the picker's results) play here too: gpui's own player keeps every picture of one decoded, and shows
// only the first of any that would take over 64 MB.
//
// Drawing: each place a GIF is shown is a small view of its own (`GifTile`), drawn cached at the size its
// caller laid it out at. A new frame notifies that view alone, and gpui-fast draws it again inside the
// views around it from their last frame, so a playing GIF costs its own tile, not the chat. Painted in the
// app's own pass, it sits under whatever the app draws over it: fades, shadows, toolbars and popovers.
//
// Playing: a tile on screen gets a player whose decoder thread runs a few pictures ahead of the clock and
// loops the clip (short clips are decoded once and replayed). Players stop and free their pictures when
// their tile scrolls away, is covered by another window, or the window loses focus. The downloaded clips
// (small, compressed) sit in a shared cache with a size cap.
use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, VecDeque},
    io::Cursor,
    ops::ControlFlow,
    rc::Rc,
    sync::{Arc, Mutex, mpsc},
    time::{Duration, Instant},
};

use gpui_kit::{
    AnyElement, App, Bounds, Context, Entity, ImageSource, ObjectFit, Pixels, Render, RenderImage, StyleRefinement, Window, canvas, div, img,
    prelude::*,
};

use image::{
    AnimationDecoder as _,
    codecs::{gif::GifDecoder, webp::WebPDecoder},
};

use crate::h264::{Track, bgra};

// Wider clips are scaled down as they're decoded. Discord's GIF clips are usually 498 px and drawn at
// up to 400 px, which the GPU scales for free, so they're left alone: scaling on the CPU costs more
// than the decode itself.
const MAX_WIDTH: u32 = 640;
// Pictures decoded ahead of the clock: enough to ride out a slow one.
const AHEAD: usize = 4;
const TICK: Duration = Duration::from_millis(15);
// Downloaded clips kept for scrolling back (compressed MP4s, typically 0.2–3 MB each).
const CLIP_CACHE_BYTES: usize = 48 << 20;
// A clip whose pictures fit in this much is decoded once and replayed from memory while it's on
// screen (most GIFs: a few seconds at ~500 px); longer ones are decoded again each loop.
const REPLAY_BYTES: usize = 12 << 20;
// The fastest a GIF animates; most GIFs are 10-15 fps, and each frame still costs a redraw.
const MIN_FRAME: Duration = Duration::from_millis(66);
// A .gif's own pace, up to what the format can hold and browsers play.
const MIN_PICTURE_FRAME: Duration = Duration::from_millis(20);
// What browsers make of a .gif frame that asks for 10 ms or less.
const UNPACED_FRAME: Duration = Duration::from_millis(100);
// A broken clip that reports no length would otherwise loop as fast as it decodes.
const MIN_LOOP: Duration = Duration::from_millis(100);
// A tile is drawn again at least this often while it plays, so where it is (scrolled away or not) stays known
// when its clip has a long frame; one not drawn for `GONE` has left the screen.
const HEARTBEAT: Duration = Duration::from_millis(250);
const GONE: Duration = Duration::from_secs(1);

// WAFFLE_GIF_FORCE=1 (debugging): GIFs play and the window draws even when unfocused or covered.
pub fn forced() -> bool {
    std::env::var_os("WAFFLE_GIF_FORCE").is_some()
}

// What a place's tile was last drawn with, kept beside the tile so the view drawing it never reads the tile:
// a read would redraw that view on every frame the GIF plays.
struct Placed {
    tile: Entity<GifTile>,
    props: Props,
    ticking: Rc<Cell<bool>>,
}

#[derive(Clone, PartialEq)]
struct Props {
    url: String,
    // Empty for a clip with no still of its own.
    poster: String,
    // Off holds the still: GIF autoplay is off and the GIF isn't hovered.
    moving: bool,
}

thread_local! {
    // lint-allow(unbounded-growth): one tile per place a GIF was drawn this session, a few hundred at most; a stopped tile holds only its URLs
    static TILES: RefCell<HashMap<String, Placed>> = RefCell::default();
}

// The GIF for `url` where the app shows it: the still (`poster`) until a frame is in, playing while `moving`.
// `key` must be unique to where it's shown; `cell` is the size the caller laid it out at.
// lint-allow(custom-component): ui::media rounds an image, but this is a playing clip's own view; there is nothing to wrap
pub fn tile(key: String, url: &str, poster: &str, cell: gpui_kit::Size<Pixels>, moving: bool, cx: &mut App) -> AnyElement {
    placed(key, url, poster, moving, cx).cached(StyleRefinement::default().w(cell.width).h(cell.height)).into_any_element()
}

// A GIF known only by its file (a .gif upload, a picker's result), filling the box it's put in. It is its own still,
// unless it's a video.
// lint-allow(custom-component): ui::media rounds an image, but this is a playing clip's own view; there is nothing to wrap
pub fn picture(key: String, url: &str, cx: &mut App) -> AnyElement {
    placed(key, url, if is_clip(url) { "" } else { url }, true, cx).cached(StyleRefinement::default().size_full()).into_any_element()
}

fn placed(key: String, url: &str, poster: &str, moving: bool, cx: &mut App) -> Entity<GifTile> {
    let props = Props { url: url.to_owned(), poster: poster.to_owned(), moving };
    TILES.with(|tiles| {
        let mut tiles = tiles.borrow_mut();
        let placed = tiles.entry(key).or_insert_with(|| {
            let ticking = Rc::new(Cell::new(false));
            // lint-allow(render-work): made once per place a GIF is drawn, then taken from TILES
            let tile = cx.new(|_| GifTile::new(props.clone(), ticking.clone()));
            Placed { tile, props: props.clone(), ticking }
        });
        let changed = placed.props != props;
        placed.props = props.clone();
        let wake = props.moving && !placed.ticking.get();
        let tile = placed.tile.clone();
        if changed || wake {
            let tile = tile.clone();
            cx.defer(move |cx| tile.update(cx, |tile, cx| tile.set(props, cx)));
        }
        tile
    })
}

// Whether `url` is a clip this plays rather than a picture `img` draws: what the account keeps for a favorite from
// Tenor or Klipy.
pub fn is_clip(url: &str) -> bool {
    // Tenor's old links end in `/mp4`.
    url.split(['?', '#']).next().is_some_and(|path| [".mp4", "/mp4"].iter().any(|end| path.to_ascii_lowercase().ends_with(end)))
}

// A clip with no still of its own, playing for as long as it's drawn. It holds its last picture while the window is
// away, and is freed with the element drawing it.
// lint-allow(custom-component): ui::media rounds an image, but this is a playing clip's own view; there is nothing to wrap
pub fn clip_tile(key: impl Into<gpui_kit::ElementId>, url: &str, cell: gpui_kit::Size<Pixels>, window: &mut Window, cx: &mut App) -> AnyElement {
    let props = Props { url: url.to_owned(), poster: String::new(), moving: true };
    // Held inside a state of its own, so a frame redraws the tile and not the view that drew it.
    let first = props.clone();
    let holder = window.use_keyed_state(key, cx, move |_, cx| {
        let ticking = Rc::new(Cell::new(false));
        // lint-allow(render-work): built once per tile, then kept in the state it is made in
        let tile = cx.new(|cx: &mut Context<GifTile>| {
            cx.on_release(|tile, cx| tile.free(cx)).detach(); // lint-allow(detached-task): runs once, as the tile goes
            GifTile::new(first, ticking.clone())
        });
        (tile, ticking, None::<Props>)
    });
    let (tile, ticking, drawn) = holder.read(cx).clone();
    if drawn.as_ref() != Some(&props) || !ticking.get() {
        let (holder, tile) = (holder.downgrade(), tile.clone());
        cx.defer(move |cx| {
            _ = holder.update(cx, |holder, _| holder.2 = Some(props.clone()));
            tile.update(cx, |tile, cx| tile.set(props, cx));
        });
    }
    tile.cached(StyleRefinement::default().w(cell.width).h(cell.height)).into_any_element()
}

// The media viewer's GIF: always playing.
// lint-allow(custom-component): ui::media rounds an image, but this is a playing clip's own view; there is nothing to wrap
pub fn top_tile(key: String, url: &str, poster: &str, cell: gpui_kit::Size<Pixels>, cx: &mut App) -> AnyElement {
    tile(key, url, poster, cell, true, cx)
}

// When a tile was painted, and the part of it on screen then.
type Painted = (Instant, Bounds<Pixels>);

pub struct GifTile {
    props: Props,
    player: Option<Player>,
    // The picture it stopped on, for a clip with no still.
    held: Option<Arc<RenderImage>>,
    // When it was last painted, and the part of it on screen then (what gpui clipped it to).
    painted: Rc<Cell<Option<Painted>>>,
    // When the view drawing it last asked it to play; a paint older than that says nothing about where it is now.
    woke_at: Instant,
    ticking: Rc<Cell<bool>>,
}

impl GifTile {
    fn new(props: Props, ticking: Rc<Cell<bool>>) -> Self {
        Self { props, player: None, held: None, painted: Rc::default(), woke_at: Instant::now(), ticking }
    }

    fn set(&mut self, props: Props, cx: &mut Context<Self>) {
        if self.props != props {
            if self.props.url != props.url {
                self.free(cx);
            }
            self.props = props;
            cx.notify();
        }
        let failed = match self.player.as_ref().map(|p| &p.state) {
            Some(State::Failed(at)) if at.elapsed() < RETRY_AFTER => true,
            Some(State::Failed(_)) => {
                if let Some(player) = self.player.take() {
                    player.stop(cx);
                }
                false
            }
            _ => false,
        };
        if !self.ticking.get() && self.props.moving && !failed {
            // A stopped tile is replayed, not painted, so where it is now is learned by drawing it once.
            self.woke_at = Instant::now();
            cx.notify();
        }
        if !failed {
            self.ensure_ticking(cx);
        }
    }

    fn free(&mut self, cx: &mut App) {
        if let Some(player) = self.player.take() {
            player.stop(cx);
        }
        if let Some(held) = self.held.take() {
            cx.drop_image(held, None);
        }
    }

    fn ensure_ticking(&mut self, cx: &mut Context<Self>) {
        if self.ticking.get() || !self.props.moving {
            return;
        }
        self.ticking.set(true);
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                let Ok(true) = this.update(cx, |this, cx| this.tick(cx)) else { break };
            }
        })
        .detach(); // lint-allow(detached-task): the tick loop ends when tick says stop or the tile is dropped
    }

    // Starts the player while the tile should move, stops it when it shouldn't, and advances it. Returns
    // whether to keep ticking.
    fn tick(&mut self, cx: &mut Context<Self>) -> bool {
        let keep = self.tick_once(cx);
        self.ticking.set(keep);
        keep
    }

    fn tick_once(&mut self, cx: &mut Context<Self>) -> bool {
        // Loading: where it is gets checked once its clip is in and it draws again.
        if matches!(self.player.as_ref().map(|p| &p.state), Some(State::Loading)) {
            return true;
        }
        let Some(plays) = self.plays() else { return self.woke_at.elapsed() < GONE };
        if !plays {
            if let Some(player) = self.player.take() {
                // Scrolled away it isn't seen, so its picture is freed with the rest.
                if self.props.poster.is_empty() && self.on_screen() && player.frame.is_some() {
                    self.held = player.frame.clone();
                }
                player.stop(cx);
                cx.notify();
            }
            return false;
        }
        let player = match &mut self.player {
            Some(player) => player,
            None => self.player.insert(start(self.props.url.clone(), cx)),
        };
        if matches!(player.state, State::Failed(_)) {
            return false;
        }
        let painted_ago = self.painted.get().map_or(Duration::MAX, |(at, _)| at.elapsed());
        let advanced = player.advance(cx);
        if advanced && let Some(held) = self.held.take() {
            cx.drop_image(held, None);
        }
        if advanced || painted_ago > HEARTBEAT {
            cx.notify();
        }
        true
    }

    fn on_screen(&self) -> bool {
        self.painted.get().is_some_and(|(at, visible)| at.elapsed() < GONE && visible.size.width > Pixels::ZERO && visible.size.height > Pixels::ZERO)
    }

    // Whether it should be moving: allowed to, its window focused, and drawn lately with some of it on screen.
    // None until it has been painted since it was last asked to play.
    fn plays(&self) -> Option<bool> {
        let (_, visible) = self.painted.get().filter(|(at, _)| *at >= self.woke_at)?;
        let on_screen = self.on_screen();
        if forced() {
            return Some(self.props.moving && on_screen);
        }
        Some(self.props.moving && on_screen && crate::presence::may_animate() && crate::presence::is_visible(visible))
    }
}

impl Render for GifTile {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("GifTile");
        let frame = self.player.as_ref().and_then(|p| p.frame.clone()).or_else(|| self.held.clone());
        let source = match frame {
            Some(frame) => Some(img(ImageSource::Render(frame))),
            None if self.props.poster.is_empty() => None,
            None => Some(crate::chat::or_broken(img(self.props.poster.clone()), crate::palette::muted(cx))),
        };
        let painted = self.painted.clone();
        div()
            .relative()
            .size_full()
            .children(source.map(|source| source.size_full().object_fit(ObjectFit::Cover)))
            // Where it landed and what of it shows, recorded as it paints, where positions are final.
            .child(
                canvas(|_, _, _| {}, move |bounds, _, window, _| painted.set(Some((Instant::now(), window.content_mask().bounds.intersect(&bounds)))))
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
            )
    }
}

// How long a GIF that failed to load stays a still before it's asked for again.
const RETRY_AFTER: Duration = Duration::from_secs(15);

struct Player {
    state: State,
    frame: Option<Arc<RenderImage>>,
}

enum State {
    Loading,
    Playing(Run),
    // Can't be played: the still stays, and it's tried again after RETRY_AFTER.
    Failed(Instant),
}

struct Run {
    pictures: mpsc::Receiver<Picture>,
    next: Option<Picture>,
    started: Instant,
    shown_at: Option<Instant>,
    min_frame: Duration,
    // Pictures of a replayed clip: they stay on the GPU while it plays, so later loops don't upload
    // them again, and are freed when it stops.
    kept: Vec<Arc<RenderImage>>,
}

struct Picture {
    at: Duration,
    image: Arc<RenderImage>,
    // Part of a replayed clip (see `Run::kept`).
    kept: bool,
}

fn start(url: String, cx: &mut Context<GifTile>) -> Player {
    if let Some(clip) = cached_clip(&url) {
        return Player::playing(clip);
    }
    cx.spawn(async move |this, cx| {
        let fetch_url = url.clone();
        let fetch = crate::discord::runtime().spawn(async move {
            // The demo's own clip.
            #[cfg(debug_assertions)]
            if fetch_url.starts_with("testdata/") {
                // lint-allow(main-thread-io): inside the download's own task off the main thread, and only for the demo's files
                return std::fs::read(&fetch_url).ok().map(Into::into);
            }
            let res = reqwest::get(&fetch_url).await.ok()?;
            res.status().is_success().then_some(())?;
            res.bytes().await.ok()
        });
        let fetched = fetch.await.ok().flatten().map(|bytes| Arc::<[u8]>::from(bytes.as_ref()));
        if let Some(clip) = &fetched {
            cache_clip(url.clone(), clip.clone());
        }
        this.update(cx, |this, cx| {
            let Some(player) = this.player.as_mut().filter(|p| matches!(p.state, State::Loading)) else { return };
            *player = match fetched {
                Some(clip) if this.props.url == url => Player::playing(clip),
                _ => Player { state: State::Failed(Instant::now()), frame: None },
            };
            // Drawn again so it learns where it is before the tick decides whether it plays.
            cx.notify();
        })
        .ok();
    })
    .detach(); // lint-allow(detached-task): one fetch: ends when the request returns, or when the tile is dropped
    Player { state: State::Loading, frame: None }
}

impl Player {
    fn playing(clip: Arc<[u8]>) -> Self {
        PLAYING.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let min_frame = Kind::of(&clip).min_frame();
        let run = Run { min_frame, pictures: decode_looping(clip), next: None, started: Instant::now(), shown_at: None, kept: Vec::new() };
        Self { state: State::Playing(run), frame: None }
    }
    // Shows the picture that's due, if any; returns whether the frame changed.
    fn advance(&mut self, cx: &mut App) -> bool {
        let State::Playing(run) = &mut self.state else { return false };
        if run.shown_at.is_some_and(|at| at.elapsed() < run.min_frame) {
            return false;
        }
        let now = run.started.elapsed();
        let mut ended = false;
        let mut due: Option<Picture> = None;
        loop {
            let picture = match run.next.take() {
                Some(picture) => picture,
                None => match run.pictures.try_recv() {
                    Ok(picture) => picture,
                    Err(error) => {
                        ended = error == mpsc::TryRecvError::Disconnected;
                        break;
                    }
                },
            };
            if picture.at > now {
                run.next = Some(picture);
                break;
            }
            if picture.kept && !run.kept.iter().any(|k| Arc::ptr_eq(k, &picture.image)) {
                run.kept.push(picture.image.clone());
            } else if !picture.kept && !run.kept.is_empty() {
                // The clip turned out too long to replay: it streams, so nothing stays kept.
                for image in run.kept.drain(..) {
                    if !self.frame.as_ref().is_some_and(|f| Arc::ptr_eq(f, &image)) {
                        cx.drop_image(image, None);
                    }
                }
            }
            // A picture the clock has already passed never reached the GPU; dropping it is enough.
            due = Some(picture);
        }
        if ended && run.next.is_none() && due.is_none() {
            // The decoder gave up (a clip it can't read): keep the last picture, or the still.
            PLAYING.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
            self.state = State::Failed(Instant::now());
            return false;
        }
        let Some(picture) = due else { return false };
        run.shown_at = Some(Instant::now());
        if let Some(old) = self.frame.replace(picture.image)
            && !run.kept.iter().any(|k| Arc::ptr_eq(k, &old))
        {
            // Each picture is its own GPU texture; the old one must be freed or the atlas grows for good.
            cx.drop_image(old, None);
        }
        true
    }

    // Drops the decoder (its thread ends at its next send) and frees every picture.
    fn stop(self, cx: &mut App) {
        if let State::Playing(run) = self.state {
            PLAYING.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
            drop(run.pictures);
            if let Some(next) = run.next {
                cx.drop_image(next.image, None);
            }
            for image in run.kept {
                cx.drop_image(image, None);
            }
        }
        if let Some(frame) = self.frame {
            // Harmless if it was a kept picture already freed above.
            cx.drop_image(frame, None);
        }
    }
}

// What a clip's bytes are, whatever its address says.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Gif,
    WebP,
    Mp4,
}

impl Kind {
    fn of(clip: &[u8]) -> Self {
        match clip {
            [b'G', b'I', b'F', b'8', ..] => Self::Gif,
            [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Self::WebP,
            _ => Self::Mp4,
        }
    }

    fn min_frame(self) -> Duration {
        match self {
            Self::Gif | Self::WebP => MIN_PICTURE_FRAME,
            Self::Mp4 => MIN_FRAME,
        }
    }
}

// One picture of a clip, turned into one gpui draws only if it's going to be shown.
type Show<'a> = dyn FnMut(Duration, &mut dyn FnMut() -> Option<image::RgbaImage>) -> ControlFlow<()> + 'a;

// Decodes the clip from its start, handing `show` each picture with its time, and returns how long it runs; None for
// one that can't be read.
fn play_through(clip: &Arc<[u8]>, show: &mut Show) -> Option<Duration> {
    let frames = match Kind::of(clip) {
        Kind::Mp4 => {
            let mut track = Track::open(clip.clone()).ok()?;
            let _ = track.decode(0, |at, yuv| show(at, &mut || bgra(yuv, MAX_WIDTH)));
            return Some(track.duration());
        }
        Kind::Gif => GifDecoder::new(Cursor::new(clip.as_ref())).ok()?.into_frames(),
        Kind::WebP => WebPDecoder::new(Cursor::new(clip.as_ref())).ok()?.into_frames(),
    };
    let mut at = Duration::ZERO;
    // A file cut short plays as far as it goes.
    for frame in frames.map_while(Result::ok) {
        let pace = Duration::from(frame.delay());
        let mut picture = Some(frame.into_buffer());
        let mut drawn = || {
            let mut picture = picture.take()?;
            picture.pixels_mut().for_each(|p| p.0.swap(0, 2));
            Some(picture)
        };
        if show(at, &mut drawn).is_break() {
            break;
        }
        at += if pace <= Duration::from_millis(10) { UNPACED_FRAME } else { pace };
    }
    Some(at)
}

// Plays the clip in a loop on its own thread, each loop's times following on from the last, staying
// `AHEAD` pictures in front. The first loop is decoded; if its pictures fit in `REPLAY_BYTES` they're
// kept and replayed, so a short GIF costs no CPU after one loop. Ends when the receiver is dropped
// (taking any kept pictures with it) or the clip can't be decoded.
// A clip's pictures with their times, kept to play again (see `REPLAY_BYTES`).
type Replay = Vec<(Duration, Arc<RenderImage>)>;

fn decode_looping(clip: Arc<[u8]>) -> mpsc::Receiver<Picture> {
    let (send, receive) = mpsc::sync_channel(AHEAD);
    let min_frame = Kind::of(&clip).min_frame();
    let decode = move || {
        let mut offset = Duration::ZERO;
        let mut replay: Option<(Duration, Replay)> = None;
        // Only the first loop can turn out short enough to replay; after that every loop streams.
        let mut first_loop = true;
        loop {
            if let Some((length, pictures)) = &replay {
                for (at, image) in pictures {
                    if send.send(Picture { at: offset + *at, image: image.clone(), kept: true }).is_err() {
                        return;
                    }
                }
                offset += *length;
                continue;
            }
            let (mut shown, mut receiver_gone) = (0usize, false);
            let (mut kept, mut kept_bytes) = (first_loop.then(Vec::new), 0usize);
            first_loop = false;
            let mut last_sent: Option<Duration> = None;
            let length = play_through(&clip, &mut |at, drawn| {
                // Every picture has to be decoded (each builds on the last), but one shown sooner
                // than `min_frame` after the previous would be skipped by the player anyway: don't
                // pay for converting it.
                if last_sent.is_some_and(|last| at < last + min_frame) {
                    return ControlFlow::Continue(());
                }
                last_sent = Some(at);
                let Some(picture) = drawn() else { return ControlFlow::Continue(()) };
                kept_bytes += picture.as_raw().len();
                let image = Arc::new(RenderImage::new([image::Frame::new(picture)]));
                if kept_bytes > REPLAY_BYTES {
                    kept = None;
                }
                if let Some(kept) = &mut kept {
                    kept.push((at, image.clone()));
                }
                if send.send(Picture { at: offset + at, image, kept: kept.is_some() }).is_err() {
                    receiver_gone = true;
                    return ControlFlow::Break(());
                }
                shown += 1;
                ControlFlow::Continue(())
            });
            let Some(length) = length.map(|length| length.max(MIN_LOOP)) else { return };
            // A single picture is a still: shown once, it has nothing left to play.
            if receiver_gone || shown < 2 {
                return;
            }
            replay = kept.map(|pictures| (length, pictures));
            offset += length;
        }
    };
    let _ = std::thread::Builder::new().name("gif-decode".into()).spawn(decode);
    receive
}

// GIFs decoding right now (each holds up to `AHEAD` + 2 pictures), for the memory report.
static PLAYING: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

pub struct Stats {
    pub playing: usize,
    pub clip_cache_bytes: usize,
}

pub fn stats() -> Stats {
    let clip_cache_bytes = CLIPS.lock().map(|c| c.iter().map(|(_, clip)| clip.len()).sum()).unwrap_or(0);
    Stats { playing: PLAYING.load(std::sync::atomic::Ordering::Relaxed), clip_cache_bytes }
}

// Downloaded clips, least recently used first, within `CLIP_CACHE_BYTES`.
static CLIPS: Mutex<VecDeque<(String, Arc<[u8]>)>> = Mutex::new(VecDeque::new());

fn cached_clip(url: &str) -> Option<Arc<[u8]>> {
    let mut clips = CLIPS.lock().ok()?;
    let index = clips.iter().position(|(u, _)| u == url)?;
    let entry = clips.remove(index)?;
    let clip = entry.1.clone();
    clips.push_back(entry);
    Some(clip)
}

fn cache_clip(url: String, clip: Arc<[u8]>) {
    let Ok(mut clips) = CLIPS.lock() else { return };
    clips.retain(|(u, _)| *u != url);
    clips.push_back((url, clip));
    while clips.iter().map(|(_, c)| c.len()).sum::<usize>() > CLIP_CACHE_BYTES && clips.len() > 1 {
        clips.pop_front();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Collects the first `count` pictures the looping decoder produces.
    fn first(clip: &'static [u8], count: usize) -> Vec<Picture> {
        let pictures = decode_looping(Arc::from(clip));
        (0..count).map(|_| pictures.recv_timeout(Duration::from_secs(5)).expect("a picture")).collect()
    }

    #[test]
    fn a_favorites_clip_is_told_from_a_picture() {
        assert!(is_clip("https://media.tenor.com/abc/cat.mp4"));
        assert!(is_clip("https://cdn.discordapp.com/attachments/1/2/A.MP4?ex=1&is=2&hm=3"));
        assert!(is_clip("https://media.tenor.co/videos/abc/mp4"));
        assert!(!is_clip("https://media.tenor.com/abc/cat.gif"));
        assert!(!is_clip("https://example.com/cat.webp?from=cat.mp4"));
    }

    // A tile plays only once a paint after it was asked to says it is on screen.
    #[test]
    fn a_tile_plays_only_where_its_last_paint_shows_it() {
        let props = Props { url: "u".into(), poster: "p".into(), moving: true };
        let mut tile = GifTile::new(props, Rc::default());
        let shown = Bounds::new(Default::default(), gpui_kit::size(Pixels::from(10.), Pixels::from(10.)));
        assert_eq!(tile.plays(), None, "never painted: not known yet");
        tile.painted.set(Some((Instant::now(), shown)));
        assert_eq!(tile.plays(), Some(true));
        tile.woke_at = Instant::now() + Duration::from_millis(1);
        assert_eq!(tile.plays(), None, "painted before it was asked again: not known");
        tile.woke_at = Instant::now() - Duration::from_secs(5);
        tile.painted.set(Some((Instant::now(), Bounds::default())));
        assert_eq!(tile.plays(), Some(false), "clipped away entirely");
        tile.painted.set(Some((Instant::now() - GONE * 2, shown)));
        assert_eq!(tile.plays(), Some(false), "not painted lately: scrolled off");
        tile.props.moving = false;
        tile.painted.set(Some((Instant::now(), shown)));
        assert_eq!(tile.plays(), Some(false), "autoplay off and not hovered");
    }

    #[test]
    fn decodes_scaled_pictures_and_loops() {
        let pictures = first(include_bytes!("../testdata/gifv.mp4"), 31);
        let size = |p: &Picture| p.image.size(0);
        assert_eq!((size(&pictures[0]).width.0, size(&pictures[0]).height.0), (480, 270), "under MAX_WIDTH: kept at its own size");
        assert!(pictures.windows(2).all(|w| w[1].at > w[0].at), "times only move forward, across loops too");
        assert_eq!(pictures[15].at, Duration::from_secs(1), "the second loop starts where the first ended");
        assert!(pictures[30].at >= Duration::from_secs(2));
    }

    // `count` pictures 100 ms apart, each a shade lighter than the last.
    fn gif(count: u8, (width, height): (u32, u32)) -> Arc<[u8]> {
        let mut file = Vec::new();
        let mut encoder = image::codecs::gif::GifEncoder::new_with_speed(&mut file, 30);
        for shade in 0..count {
            let picture = image::RgbaImage::from_pixel(width, height, image::Rgba([shade * 2, 0, 0, 255]));
            let frame = image::Frame::from_parts(picture, 0, 0, image::Delay::from_numer_denom_ms(100, 1));
            encoder.encode_frame(frame).expect("encodes");
        }
        drop(encoder);
        file.into()
    }

    // gpui's player stops at the first picture of one this size: 70 of them come to over 64 MB.
    #[test]
    fn a_gif_too_large_to_keep_decoded_still_plays() {
        let pictures = decode_looping(gif(70, (500, 500)));
        let mut last = Duration::ZERO;
        for n in 1..75 {
            if n == 1 {
                pictures.recv_timeout(Duration::from_secs(5)).expect("the first picture");
            }
            let picture = pictures.recv_timeout(Duration::from_secs(5)).expect("a picture");
            assert_eq!(picture.at - last, Duration::from_millis(100), "picture {n}");
            last = picture.at;
        }
    }

    #[test]
    fn a_gif_of_one_picture_is_a_still() {
        let pictures = decode_looping(gif(1, (8, 8)));
        assert!(pictures.recv_timeout(Duration::from_secs(5)).is_ok());
        assert!(pictures.recv_timeout(Duration::from_secs(5)).is_err());
    }

    #[test]
    fn a_clip_is_told_by_its_bytes_and_its_still_by_its_address() {
        assert_eq!(Kind::of(&gif(1, (8, 8))), Kind::Gif);
        assert_eq!(Kind::of(b"RIFF\x10\0\0\0WEBPVP8X"), Kind::WebP);
        assert_eq!(Kind::of(include_bytes!("../testdata/gifv.mp4")), Kind::Mp4);
        assert!(is_clip("https://media.tenor.com/a/wave.MP4?x=1"));
        assert!(!is_clip("https://media.tenor.com/a/wave.gif"));
    }

    // Reordered B-frames used to make the decoder bail halfway; every frame still comes out, in order.
    #[test]
    fn b_frame_clips_play_every_frame() {
        let pictures = first(include_bytes!("../testdata/gifv-bframes.mp4"), 16);
        assert!(pictures.windows(2).all(|w| w[1].at > w[0].at));
        assert_eq!(pictures[15].at, Duration::from_secs(1));
    }

    // A short clip is decoded once: the second loop replays the same pictures.
    #[test]
    fn short_clips_replay_instead_of_decoding_again() {
        let pictures = first(include_bytes!("../testdata/gifv.mp4"), 30);
        assert!(Arc::ptr_eq(&pictures[0].image, &pictures[15].image), "loop two reuses loop one's pictures");
        assert_eq!(pictures[15].at, Duration::from_secs(1));
    }

    // Only the first loop's pictures can be marked for replay: later loops of a clip too long to
    // replay must not be, or the player would keep every one of them.
    #[test]
    fn only_the_first_loop_is_offered_for_replay() {
        let pictures = first(include_bytes!("../testdata/gifv.mp4"), 45);
        // This clip is short, so it replays: loops two and three are loop one's pictures again.
        assert!(pictures[15..].iter().all(|p| p.kept));
        assert!(Arc::ptr_eq(&pictures[30].image, &pictures[0].image));
    }

    // The decoder stays a few pictures ahead instead of decoding the whole clip.
    #[test]
    fn decoder_holds_only_a_few_pictures() {
        let pictures = decode_looping(Arc::from(&include_bytes!("../testdata/gifv.mp4")[..]));
        // A fixed wait from the start flaked in the full suite: time from the first picture, so
        // opening the clip and starting the decoder don't count, and wait far longer than four
        // pictures take, so a decoder the channel didn't stop would get through the clip.
        pictures.recv_timeout(Duration::from_secs(5)).expect("a picture");
        std::thread::sleep(Duration::from_secs(1));
        // Draining lets the decoder slip in one or two more; a whole loop would be 15.
        let held = pictures.try_iter().count();
        assert!((AHEAD..AHEAD + 3).contains(&held), "bounded by the channel, not the clip: {held}");
    }

    #[test]
    fn clip_cache_keeps_recent_clips_within_its_cap() {
        let big: Arc<[u8]> = Arc::from(vec![0u8; CLIP_CACHE_BYTES / 2 + 1]);
        cache_clip("test://a".into(), big.clone());
        cache_clip("test://b".into(), big.clone());
        assert!(cached_clip("test://a").is_none(), "the older clip made room");
        assert!(cached_clip("test://b").is_some());
    }
}
