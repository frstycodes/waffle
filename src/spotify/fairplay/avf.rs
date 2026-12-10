// AVFoundation's half of the FairPlay player. AVPlayer is main-thread only, so everything here runs on the main
// queue; the key session and the playlist loader answer on queues of their own.
use std::{
    cell::RefCell,
    sync::{Arc, atomic::Ordering},
};

use block2::RcBlock;
use dispatch2::{DispatchQueue, DispatchRetained};
use librespot_core::{Session, SpotifyUri};
use librespot_playback::player::PlayerEvent;
use objc2::{AnyThread, DefinedClass, MainThreadMarker, Message, define_class, msg_send, rc::Retained, runtime::{NSObject, NSObjectProtocol, ProtocolObject}};
use objc2_av_foundation::{
    AVAssetResourceLoader, AVAssetResourceLoaderDelegate, AVAssetResourceLoadingRequest, AVContentKeyRequest, AVContentKeyResponse, AVContentKeySession, AVContentKeySessionDelegate,
    AVContentKeySystemFairPlayStreaming, AVPlayer, AVPlayerItem, AVPlayerItemStatus, AVPlayerTimeControlStatus, AVURLAsset,
};
use objc2_core_media::{CMTime, kCMTimeZero};
use objc2_foundation::{NSData, NSError, NSString, NSURL, ns_string};

use super::{Shared, Source, level};

// AVFoundation hands the playlist URL to our loader only for a scheme it can't fetch itself.
const SCHEME: &str = "waffle-fairplay";
const MILLIS: i32 = 1000;
// How close to the end a stopped player counts as finished.
const END_SLACK: f64 = 0.5;

thread_local! {
    // The track AVPlayer holds, on the main thread.
    static NOW: RefCell<Option<Loaded>> = const { RefCell::new(None) };
    // One key session for every track, so a key asked for while the track preloads is there when it plays.
    static KEYS: RefCell<Option<KeySession>> = const { RefCell::new(None) };
}

struct KeySession {
    session: Retained<AVContentKeySession>,
    // AVFoundation holds its delegate weakly.
    _delegate: Retained<KeyDelegate>,
    _queue: DispatchRetained<DispatchQueue>,
}

// The key session, made on first use. Main thread only.
fn with_keys<R>(shared: &Shared, cert: &[u8], f: impl FnOnce(&AVContentKeySession) -> R) -> R {
    KEYS.with(|keys| {
        let mut keys = keys.borrow_mut();
        let keys = keys.get_or_insert_with(|| {
            // SAFETY: a FairPlay key session with its delegate on a queue of its own; the delegate lives beside it.
            unsafe {
                let session = AVContentKeySession::contentKeySessionWithKeySystem(AVContentKeySystemFairPlayStreaming);
                let delegate = KeyDelegate::new(Keys { session: shared.session.clone(), cert: cert.to_vec() });
                let queue = DispatchQueue::new("waffle-spotify-keys", None);
                session.setDelegate_queue(Some(ProtocolObject::from_ref(&*delegate)), Some(&queue));
                KeySession { session, _delegate: delegate, _queue: queue }
            }
        });
        f(&keys.session)
    })
}

// Asks for a track's key ahead of playing it. Main thread only.
pub(super) fn fetch_key(shared: &Shared, source: &Source) {
    let id = NSString::from_str(&format!("skd://{}", source.file));
    // SAFETY: an identifier of the shape the playlist's key URI carries; no init data or options.
    with_keys(shared, &source.cert, |keys| unsafe { keys.processContentKeyRequestWithIdentifier_initializationData_options(Some(&id), None, None) });
}

#[derive(Clone, Copy, PartialEq)]
enum Told {
    Loading,
    Playing,
    Paused,
    Ended,
}

pub(super) struct Loaded {
    player: Retained<AVPlayer>,
    item: Retained<AVPlayerItem>,
    request: u64,
    // The load it opened for, which Spirc may take over.
    started: std::time::Instant,
    track_id: SpotifyUri,
    told: Told,
    // Whether Spirc was asked for the next track yet.
    preloading: bool,
    asset: Retained<AVURLAsset>,
    _loader: (Retained<PlaylistLoader>, DispatchRetained<DispatchQueue>),
}

impl Loaded {
    pub(super) fn play(&self) {
        // SAFETY: AVPlayer on the main thread, where `with` runs.
        unsafe { self.player.playImmediatelyAtRate(1.0) };
    }

    pub(super) fn pause(&self) {
        // SAFETY: as in `play`.
        unsafe { self.player.pause() };
    }

    pub(super) fn set_volume(&self, level: f32) {
        // SAFETY: as in `play`.
        unsafe { self.player.setVolume(level) };
    }

    fn position_ms(&self) -> u32 {
        // SAFETY: as in `play`.
        let seconds = unsafe { self.player.currentTime().seconds() };
        (seconds.max(0.0) * 1000.0) as u32
    }
}

// Runs `f` on the loaded track if it's the one Spirc last loaded. Main thread only.
pub(super) fn with(shared: &Shared, f: impl FnOnce(&Loaded)) {
    with_any(|loaded| {
        if shared.current(loaded.request) {
            f(loaded);
        }
    });
}

// Runs `f` on whatever track AVPlayer holds. Main thread only.
pub(super) fn with_any(f: impl FnOnce(&Loaded)) {
    NOW.with(|now| {
        if let Some(loaded) = now.borrow().as_ref() {
            f(loaded);
        }
    });
}

pub(super) fn open(shared: &Arc<Shared>, source: Source, started: std::time::Instant, track_id: SpotifyUri) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    // The newest request for this start: Spirc may have taken it over since it resolved.
    let Some(request) = shared.still(started) else { return };
    // What Spirc asked for since the load began, a play, pause or seek included.
    let position_ms = shared.position_ms.load(Ordering::SeqCst);
    let playing = shared.playing.load(Ordering::SeqCst);
    let Some(url) = NSURL::URLWithString(&NSString::from_str(&format!("{SCHEME}://track/{}.m3u8", source.file))) else { return };
    // SAFETY: AVFoundation objects made and wired here on the main thread; the delegates outlive them in `Loaded`.
    let loaded = unsafe {
        let asset = AVURLAsset::URLAssetWithURL_options(&url, None);
        let loader = PlaylistLoader::new(source.playlist);
        let loader_queue = DispatchQueue::new("waffle-spotify-playlist", None);
        asset.resourceLoader().setDelegate_queue(Some(ProtocolObject::from_ref(&*loader)), Some(&loader_queue));
        with_keys(shared, &source.cert, |keys| keys.addContentKeyRecipient(ProtocolObject::from_ref(&*asset)));
        let item = AVPlayerItem::playerItemWithAsset(&asset, mtm);
        let player = AVPlayer::playerWithPlayerItem(Some(&item), mtm);
        player.setVolume(level(shared.volume.load(Ordering::SeqCst)));
        if position_ms > 0 {
            seek_exactly(&player, position_ms);
        }
        if playing {
            // Starts on the first data instead of a buffer's worth; a stall later still waits and resumes by itself.
            player.playImmediatelyAtRate(1.0);
        }
        Loaded { player, item, asset, request, started, track_id, told: Told::Loading, preloading: false, _loader: (loader, loader_queue) }
    };
    NOW.with(|now| {
        if let Some(old) = now.borrow_mut().replace(loaded) {
            retire(&old);
        }
    });
}

// A track AVPlayer no longer plays: it stops, and the key session lets its asset go.
fn retire(old: &Loaded) {
    // SAFETY: as in `Loaded::play`; the asset was added as a recipient when it opened.
    unsafe {
        old.player.pause();
        KEYS.with(|keys| {
            if let Some(keys) = keys.borrow().as_ref() {
                keys.session.removeContentKeyRecipient(ProtocolObject::from_ref(&*old.asset));
            }
        });
    }
}

// Spirc took over the track Waffle started: its events go out under Spirc's request, and it plays as Spirc asked.
// Not open yet, `open` takes the newest request and the wanted state when it does.
pub(super) fn take_over(started: std::time::Instant, request: u64, playing: bool) {
    NOW.with(|now| {
        let mut now = now.borrow_mut();
        // The track before may still be the one open; it isn't Spirc's to take.
        let Some(loaded) = now.as_mut().filter(|l| l.started == started) else { return };
        loaded.request = request;
        loaded.told = Told::Loading;
        match playing {
            true => loaded.play(),
            false => loaded.pause(),
        }
    });
}

pub(super) fn stop(shared: &Shared) {
    let Some(old) = NOW.with(|now| now.borrow_mut().take()) else { return };
    retire(&old);
    shared.emit(PlayerEvent::Stopped { play_request_id: old.request, track_id: old.track_id });
}

pub(super) fn seek(shared: &Shared, position_ms: u32) {
    NOW.with(|now| {
        let mut now = now.borrow_mut();
        let Some(loaded) = now.as_mut().filter(|l| shared.current(l.request)) else { return };
        seek_exactly(&loaded.player, position_ms);
        // The next poll reports playing or paused again from the new position.
        loaded.told = Told::Loading;
        shared.emit(PlayerEvent::Seeked { play_request_id: loaded.request, track_id: loaded.track_id.clone(), position_ms });
    });
}

// Tells Spirc what AVPlayer is doing now, once per change.
pub(super) fn poll(shared: &Shared) {
    NOW.with(|now| {
        let mut now = now.borrow_mut();
        let Some(loaded) = now.as_mut() else { return };
        let (status, control, at, duration) =
            // SAFETY: as in `Loaded::play`.
            unsafe { (loaded.item.status(), loaded.player.timeControlStatus(), loaded.item.currentTime().seconds(), loaded.item.duration().seconds()) };
        let (request, track_id) = (loaded.request, loaded.track_id.clone());
        if status == AVPlayerItemStatus::Failed {
            // SAFETY: as in `Loaded::play`.
            let why = unsafe { loaded.item.error() }.map(|e| e.localizedDescription().to_string()).unwrap_or_default();
            eprintln!("spotify: AVPlayer failed: {why}");
            *now = None;
            shared.loaded.store(false, std::sync::atomic::Ordering::SeqCst);
            return shared.emit(PlayerEvent::Unavailable { play_request_id: request, track_id });
        }
        if status != AVPlayerItemStatus::ReadyToPlay {
            return;
        }
        let position_ms = loaded.position_ms();
        // The next track resolves as soon as this one plays, so a skip finds it ready.
        if !loaded.preloading && control == AVPlayerTimeControlStatus::Playing {
            loaded.preloading = true;
            shared.emit(PlayerEvent::TimeToPreloadNextTrack { play_request_id: request, track_id: track_id.clone() });
        }
        let ended = duration.is_finite() && at >= duration - END_SLACK && control == AVPlayerTimeControlStatus::Paused;
        let told = match () {
            _ if ended => Told::Ended,
            _ if control == AVPlayerTimeControlStatus::Playing => Told::Playing,
            _ if control == AVPlayerTimeControlStatus::Paused => Told::Paused,
            _ => return,
        };
        if told == loaded.told {
            return;
        }
        loaded.told = told;
        shared.emit(match told {
            Told::Ended => PlayerEvent::EndOfTrack { play_request_id: request, track_id },
            Told::Playing => PlayerEvent::Playing { play_request_id: request, track_id, position_ms },
            Told::Paused | Told::Loading => PlayerEvent::Paused { play_request_id: request, track_id, position_ms },
        });
    });
}

// AVPlayer's plain seek lands on the segment's start, up to ten seconds early.
fn seek_exactly(player: &AVPlayer, position_ms: u32) {
    // SAFETY: AVPlayer on the main thread, with times of the declared type.
    unsafe { player.seekToTime_toleranceBefore_toleranceAfter(CMTime::with_seconds(f64::from(position_ms) / 1000.0, MILLIS), kCMTimeZero, kCMTimeZero) };
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements, and PlaylistLoader doesn't implement Drop.
    #[unsafe(super(NSObject))]
    #[name = "WaffleSpotifyPlaylistLoader"]
    #[ivars = String]
    struct PlaylistLoader;

    unsafe impl NSObjectProtocol for PlaylistLoader {}

    unsafe impl AVAssetResourceLoaderDelegate for PlaylistLoader {
        // Serves the playlist for our scheme; AVPlayer fetches the segments from the CDN itself.
        #[unsafe(method(resourceLoader:shouldWaitForLoadingOfRequestedResource:))]
        fn should_wait(&self, _loader: &AVAssetResourceLoader, request: &AVAssetResourceLoadingRequest) -> bool {
            let data = NSData::with_bytes(self.ivars().as_bytes());
            // SAFETY: the loading request AVFoundation handed us, answered once.
            unsafe {
                if let Some(info) = request.contentInformationRequest() {
                    info.setContentType(Some(ns_string!("public.m3u-playlist")));
                    info.setContentLength(data.length() as i64);
                }
                if let Some(data_request) = request.dataRequest() {
                    data_request.respondWithData(&data);
                }
                request.finishLoading();
            }
            true
        }
    }
);

impl PlaylistLoader {
    fn new(playlist: String) -> Retained<Self> {
        let this = Self::alloc().set_ivars(playlist);
        // SAFETY: NSObject's init on a freshly allocated instance.
        unsafe { msg_send![super(this), init] }
    }
}

struct Keys {
    session: Session,
    cert: Vec<u8>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements, and KeyDelegate doesn't implement Drop.
    #[unsafe(super(NSObject))]
    #[name = "WaffleSpotifyKeyDelegate"]
    #[ivars = Keys]
    struct KeyDelegate;

    unsafe impl NSObjectProtocol for KeyDelegate {}

    unsafe impl AVContentKeySessionDelegate for KeyDelegate {
        #[unsafe(method(contentKeySession:didProvideContentKeyRequest:))]
        fn did_provide(&self, _session: &AVContentKeySession, request: &AVContentKeyRequest) {
            answer(self.ivars(), request);
        }
    }
);

impl KeyDelegate {
    fn new(keys: Keys) -> Retained<Self> {
        let this = Self::alloc().set_ivars(keys);
        // SAFETY: NSObject's init on a freshly allocated instance.
        unsafe { msg_send![super(this), init] }
    }
}

// Asks AVFoundation for the key request (SPC) under the file id in the key's URI, and answers with the license.
fn answer(keys: &Keys, request: &AVContentKeyRequest) {
    // SAFETY: the key request AVFoundation handed us; it's retained into the completion block.
    let file = unsafe { request.identifier() }.and_then(|id| id.downcast::<NSString>().ok()).map(|s| s.to_string().trim_start_matches("skd://").to_owned()).unwrap_or_default();
    let session = keys.session.clone();
    let pending = request.retain();
    let handler = RcBlock::new(move |spc: *mut NSData, _error: *mut NSError| {
        // SAFETY: AVFoundation passes a valid NSData or null.
        let spc = unsafe { spc.as_ref() }.map(|d| d.to_vec());
        // Runs on AVFoundation's queue, outside the tokio runtime, so blocking on it here is allowed.
        let ckc = match spc {
            Some(spc) => crate::discord::runtime().block_on(super::license(&session, &spc)),
            None => Err("AVFoundation made no key request".into()),
        };
        // SAFETY: the request is answered exactly once, with a response or an error.
        unsafe {
            match ckc {
                Ok(ckc) => pending.processContentKeyResponse(&AVContentKeyResponse::contentKeyResponseWithFairPlayStreamingKeyResponseData(&NSData::with_bytes(&ckc))),
                Err(why) => {
                    eprintln!("spotify: FairPlay license: {why}");
                    pending.processContentKeyResponseError(&NSError::new(1, ns_string!("WaffleSpotify")));
                }
            }
        }
    });
    // SAFETY: arguments of the declared types; the handler block lives as long as AVFoundation needs it.
    unsafe {
        request.makeStreamingContentKeyRequestDataForApp_contentIdentifier_options_completionHandler(&NSData::with_bytes(&keys.cert), Some(&NSData::with_bytes(file.as_bytes())), None, &handler);
    }
}
