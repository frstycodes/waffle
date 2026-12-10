// Waffle's Connect device plays through macOS's FairPlay, as Safari plays Spotify's web player: librespot's own
// audio keys are refused for newer accounts (librespot#1649). Spotify's CBCS file is described to AVPlayer as a
// one-file HLS playlist over the CDN's byte ranges, and its key comes from Spotify's FairPlay license server.
// Spirc drives it through the vendored `Playback` seam and hears back through librespot's own player events.
mod avf;

use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicU16, AtomicU32, AtomicU64, Ordering},
};

use librespot_connect::Playback;
use librespot_core::{Error, Session, SpotifyUri};
use librespot_metadata::audio::AudioItem;
use librespot_protocol::connect::Cluster;
use librespot_playback::{
    mixer::{Mixer, MixerConfig},
    player::{PlayerEvent, PlayerEventChannel},
};
use reqwest::Method;
use serde_json::Value;
use tokio::sync::{OnceCell, mpsc};

// The CBCS manifest the web player asks for in Safari; format 15 is 256 kbps, 14 is 128 kbps.
const MANIFEST: &str = "file_ids_mp4_cbcs";
const SEEKTABLES: &str = "https://seektables.spotifycdn.com/v1/seektable";
// How often the main thread reads AVPlayer's state while a track is loaded.
const POLL: std::time::Duration = std::time::Duration::from_millis(250);
// Resolved sources kept for a skip, a step back or a hovered row, and how long: a source's CDN address expires.
const SOURCES_KEPT: usize = 24;
const SOURCE_FRESH: std::time::Duration = std::time::Duration::from_secs(20 * 60);
// How long after Waffle starts a track Spirc's load of it takes it over rather than starting it again.
const TAKE_OVER: std::time::Duration = std::time::Duration::from_secs(8);

// The player and its volume, as Spirc takes them.
pub fn engine(session: Session, cluster: super::link::Seed) -> (Arc<dyn Playback>, Arc<dyn Mixer>) {
    let shared = Arc::new(Shared {
        session,
        cluster,
        listeners: Mutex::default(),
        request: AtomicU64::new(0),
        playing: AtomicBool::new(false),
        position_ms: AtomicU32::new(0),
        volume: AtomicU16::new(u16::MAX),
        loaded: AtomicBool::new(false),
        polling: AtomicBool::new(false),
        cert: OnceCell::new(),
        sources: Mutex::default(),
        started: Mutex::default(),
    });
    (Arc::new(FairPlay(shared.clone())), Arc::new(Volume(shared)))
}

pub(super) struct Shared {
    session: Session,
    // Where Spotify's answers to Spirc's state reports go: Waffle's view of the cluster.
    cluster: super::link::Seed,
    listeners: Mutex<Vec<mpsc::UnboundedSender<PlayerEvent>>>,
    // The newest load; an older one still resolving drops its result.
    request: AtomicU64,
    // What Spirc last asked for, kept so a play, pause or seek while the track resolves isn't lost.
    playing: AtomicBool,
    position_ms: AtomicU32,
    volume: AtomicU16,
    loaded: AtomicBool,
    polling: AtomicBool,
    cert: OnceCell<Vec<u8>>,
    // Tracks resolved lately, the next one included, newest last.
    sources: Mutex<Vec<(SpotifyUri, std::time::Instant, Source)>>,
    // The last track started, from where and when.
    started: Mutex<Option<Started>>,
}

struct Started {
    track: SpotifyUri,
    position_ms: u32,
    at: std::time::Instant,
}

impl Shared {
    fn emit(&self, event: PlayerEvent) {
        let Ok(mut listeners) = self.listeners.lock() else { return };
        listeners.retain(|l| l.send(event.clone()).is_ok());
    }

    fn current(&self, request: u64) -> bool {
        self.request.load(Ordering::SeqCst) == request
    }

    // The newest request, while the start at `at` is still the one playing; a later start makes it stale.
    pub(super) fn still(&self, at: std::time::Instant) -> Option<u64> {
        let started = self.started.lock().ok()?;
        (started.as_ref()?.at == at).then(|| self.request.load(Ordering::SeqCst))
    }

    // Spirc loading the track Waffle started moments ago, from the same place: Waffle starts it ahead of Spirc's
    // fetch of the whole context, and Spirc's load then takes it over instead of starting it again.
    fn ahead(&self, track: &SpotifyUri, position_ms: u32) -> Option<std::time::Instant> {
        let started = self.started.lock().ok()?;
        started.as_ref().filter(|s| s.track == *track && s.position_ms == position_ms && s.at.elapsed() < TAKE_OVER).map(|s| s.at)
    }

    // Reads AVPlayer on the main thread every POLL while a track is loaded; ends once nothing is.
    fn watch(self: &Arc<Self>) {
        if self.polling.swap(true, Ordering::SeqCst) {
            return;
        }
        let shared = self.clone();
        crate::discord::runtime().spawn(async move {
            while shared.loaded.load(Ordering::SeqCst) {
                tokio::time::sleep(POLL).await;
                let polled = shared.clone();
                dispatch2::DispatchQueue::main().exec_async(move || avf::poll(&polled));
            }
            shared.polling.store(false, Ordering::SeqCst);
        });
    }
}

struct FairPlay(Arc<Shared>);

impl Playback for FairPlay {
    fn load(&self, track_id: SpotifyUri, start_playing: bool, position_ms: u32) {
        let shared = self.0.clone();
        let request = shared.request.fetch_add(1, Ordering::SeqCst) + 1;
        shared.playing.store(start_playing, Ordering::SeqCst);
        if let Some(at) = shared.ahead(&track_id, position_ms) {
            shared.emit(PlayerEvent::PlayRequestIdChanged { play_request_id: request });
            shared.emit(PlayerEvent::Loading { play_request_id: request, track_id, position_ms });
            dispatch2::DispatchQueue::main().exec_async(move || avf::take_over(at, request, start_playing));
            return;
        }
        let at = std::time::Instant::now();
        if let Ok(mut started) = shared.started.lock() {
            *started = Some(Started { track: track_id.clone(), position_ms, at });
        }
        shared.position_ms.store(position_ms, Ordering::SeqCst);
        // The track before stops at once rather than playing on while this one resolves.
        dispatch2::DispatchQueue::main().exec_async(|| avf::with_any(|p| p.pause()));
        shared.emit(PlayerEvent::PlayRequestIdChanged { play_request_id: request });
        shared.emit(PlayerEvent::Loading { play_request_id: request, track_id: track_id.clone(), position_ms });
        // The track's details reach Spirc when they come; playing doesn't wait for them.
        let told = shared.clone();
        let described = track_id.clone();
        crate::discord::runtime().spawn(async move {
            if let Ok(item) = AudioItem::get_file(&told.session, described).await
                && told.still(at).is_some()
            {
                told.emit(PlayerEvent::TrackChanged { audio_item: Box::new(item) });
            }
        });
        crate::discord::runtime().spawn(async move {
            let source = source(&shared, &track_id).await;
            // Spirc may have taken the track over meanwhile, under a newer request.
            let Some(request) = shared.still(at) else { return };
            let source = match source {
                Ok(source) => source,
                Err(why) => {
                    eprintln!("spotify: can't play {track_id:?}: {why}");
                    return shared.emit(PlayerEvent::Unavailable { play_request_id: request, track_id });
                }
            };
            shared.loaded.store(true, Ordering::SeqCst);
            shared.watch();
            let opened = shared.clone();
            dispatch2::DispatchQueue::main().exec_async(move || avf::open(&opened, source, at, track_id));
        });
    }

    fn preload(&self, track_id: SpotifyUri) {
        let shared = self.0.clone();
        // Already resolved, and its key asked for then.
        if kept(&shared, &track_id).is_some() {
            return;
        }
        crate::discord::runtime().spawn(async move {
            match source(&shared, &track_id).await {
                Ok(source) => {
                    let keyed = shared.clone();
                    dispatch2::DispatchQueue::main().exec_async(move || avf::fetch_key(&keyed, &source));
                }
                Err(why) => eprintln!("spotify: can't preload {track_id:?}: {why}"),
            }
        });
    }

    fn play(&self) {
        self.0.playing.store(true, Ordering::SeqCst);
        let shared = self.0.clone();
        dispatch2::DispatchQueue::main().exec_async(move || avf::with(&shared, |p| p.play()));
    }

    fn pause(&self) {
        self.0.playing.store(false, Ordering::SeqCst);
        let shared = self.0.clone();
        dispatch2::DispatchQueue::main().exec_async(move || avf::with(&shared, |p| p.pause()));
    }

    fn stop(&self) {
        self.0.loaded.store(false, Ordering::SeqCst);
        self.0.playing.store(false, Ordering::SeqCst);
        let shared = self.0.clone();
        dispatch2::DispatchQueue::main().exec_async(move || avf::stop(&shared));
    }

    fn seek(&self, position_ms: u32) {
        self.0.position_ms.store(position_ms, Ordering::SeqCst);
        let shared = self.0.clone();
        dispatch2::DispatchQueue::main().exec_async(move || avf::seek(&shared, position_ms));
    }

    fn connect_state_changed(&self, cluster: &Cluster) {
        self.0.cluster.send_replace(Some(Arc::new(cluster.clone())));
    }

    fn get_player_event_channel(&self) -> PlayerEventChannel {
        let (send, receive) = mpsc::unbounded_channel();
        if let Ok(mut listeners) = self.0.listeners.lock() {
            listeners.push(send);
        }
        receive
    }
}

// Connect's volume, applied to AVPlayer.
struct Volume(Arc<Shared>);

impl Mixer for Volume {
    fn open(_: MixerConfig) -> Result<Self, Error> {
        Err(Error::unimplemented("the FairPlay volume comes from `engine`"))
    }

    fn volume(&self) -> u16 {
        self.0.volume.load(Ordering::SeqCst)
    }

    fn set_volume(&self, volume: u16) {
        self.0.volume.store(volume, Ordering::SeqCst);
        dispatch2::DispatchQueue::main().exec_async(move || avf::with_any(|p| p.set_volume(level(volume))));
    }
}

fn level(volume: u16) -> f32 {
    f32::from(volume) / f32::from(u16::MAX)
}

// A track ready for AVPlayer: its playlist, the file id its key is asked by, and the app certificate.
#[derive(Clone)]
pub(super) struct Source {
    file: String,
    playlist: String,
    cert: Vec<u8>,
}

// A source resolved lately, or one resolved now and kept.
async fn source(shared: &Shared, track: &SpotifyUri) -> Result<Source, String> {
    if let Some(source) = kept(shared, track) {
        return Ok(source);
    }
    let source = resolve(shared, track).await?;
    if let Ok(mut sources) = shared.sources.lock() {
        sources.retain(|(uri, at, _)| uri != track && at.elapsed() < SOURCE_FRESH);
        sources.push((track.clone(), std::time::Instant::now(), source.clone()));
        let over = sources.len().saturating_sub(SOURCES_KEPT);
        sources.drain(..over);
    }
    Ok(source)
}

fn kept(shared: &Shared, track: &SpotifyUri) -> Option<Source> {
    let sources = shared.sources.lock().ok()?;
    sources.iter().rev().find(|(uri, at, _)| uri == track && at.elapsed() < SOURCE_FRESH).map(|(_, _, source)| source.clone())
}

async fn resolve(shared: &Shared, track: &SpotifyUri) -> Result<Source, String> {
    let spclient = shared.session.spclient();
    let uri = track.to_uri().map_err(|e| e.to_string())?;
    let media = spclient.request(&Method::GET, &format!("/track-playback/v1/media/{uri}?manifestFileFormat={MANIFEST}"), None, None).await.map_err(|e| e.to_string())?;
    let media: Value = serde_json::from_slice(&media).map_err(|e| e.to_string())?;
    let (format, file) = pick_file(&media, &uri).ok_or("Spotify has no FairPlay file for this track")?;
    let storage = async {
        let body = spclient.request(&Method::GET, &format!("/storage-resolve/v2/files/audio/interactive/{format}/{file}?alt=json"), None, None).await.map_err(|e| e.to_string())?;
        serde_json::from_slice::<Value>(&body).map_err(|e| e.to_string())
    };
    let table = async { super::internal::HTTP.get(format!("{SEEKTABLES}/{file}")).send().await.map_err(|e| e.to_string())?.json::<Value>().await.map_err(|e| e.to_string()) };
    let cert = async { shared.cert.get_or_try_init(|| async { spclient.request(&Method::GET, "/fairplay-license/v1/application-certificate", None, None).await.map(|b| b.to_vec()) }).await.map_err(|e| e.to_string()) };
    let (storage, table, cert) = tokio::try_join!(storage, table, cert)?;
    let cdn = storage["cdnurl"].get(0).and_then(Value::as_str).ok_or("no CDN address for the file")?;
    let playlist = playlist(cdn, &file, &table).ok_or("the file's seektable is unreadable")?;
    Ok(Source { file, playlist, cert: cert.clone() })
}

// The best-sounding CBCS file: its format number and id.
fn pick_file(media: &Value, uri: &str) -> Option<(u64, String)> {
    let files = media["media"][uri]["item"]["manifest"][MANIFEST].as_array()?;
    let best = files.iter().max_by_key(|f| f["bitrate"].as_u64().unwrap_or(0))?;
    Some((best["format"].as_u64().or_else(|| best["format"].as_str()?.parse().ok())?, best["file_id"].as_str()?.to_owned()))
}

// Spotify's seektable as an HLS media playlist: the init segment, then each segment's byte range of the one file.
// The key's URI carries the file id, which the license server takes as the content id.
fn playlist(cdn: &str, file: &str, table: &Value) -> Option<String> {
    let scale = table["timescale"].as_f64()?;
    let init = table["offset"].as_u64()?;
    let segments = table["segments"].as_array()?;
    let mut at = init;
    let mut longest = 1.0_f64;
    let mut body = String::new();
    for segment in segments {
        let size = segment["size"].as_u64()?;
        let seconds = segment["duration"].as_f64()? / scale;
        longest = longest.max(seconds);
        body.push_str(&format!("#EXTINF:{seconds:.5},\n#EXT-X-BYTERANGE:{size}@{at}\n{cdn}\n"));
        at += size;
    }
    let key = format!("#EXT-X-KEY:METHOD=SAMPLE-AES,URI=\"skd://{file}\",KEYFORMAT=\"com.apple.streamingkeydelivery\",KEYFORMATVERSIONS=\"1\"");
    let map = format!("#EXT-X-MAP:URI=\"{cdn}\",BYTERANGE=\"{init}@0\"");
    Some(format!("#EXTM3U\n#EXT-X-VERSION:7\n#EXT-X-TARGETDURATION:{}\n#EXT-X-PLAYLIST-TYPE:VOD\n{key}\n{map}\n{body}#EXT-X-ENDLIST\n", longest.ceil()))
}

// The key for one file: Spotify's license server answers AVFoundation's request (SPC) with the key (CKC).
async fn license(session: &Session, spc: &[u8]) -> Result<Vec<u8>, String> {
    let ckc = session.spclient().request(&Method::POST, "/fairplay-license/v1/audio/license?assetId=hex", None, Some(spc)).await.map_err(|e| e.to_string())?;
    Ok(ckc.to_vec())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_seektable_reads_as_an_hls_playlist() {
        let table = json!({ "offset": 1440, "timescale": 44100, "segments": [{ "size": 100, "duration": 441000 }, { "size": 50, "duration": 220500 }] });
        let text = playlist("https://cdn/f", "abc", &table).expect("playlist");
        assert!(text.contains("#EXT-X-TARGETDURATION:10\n"));
        assert!(text.contains("URI=\"skd://abc\""));
        assert!(text.contains("#EXT-X-MAP:URI=\"https://cdn/f\",BYTERANGE=\"1440@0\""));
        assert!(text.contains("#EXTINF:10.00000,\n#EXT-X-BYTERANGE:100@1440\nhttps://cdn/f\n#EXTINF:5.00000,\n#EXT-X-BYTERANGE:50@1540\n"));
        assert!(text.ends_with("#EXT-X-ENDLIST\n"));
        assert!(playlist("c", "f", &json!({ "offset": 1 })).is_none(), "no timescale, no playlist");
    }

    #[test]
    fn the_best_cbcs_file_is_picked() {
        let uri = "spotify:track:x";
        let media = json!({ "media": { uri: { "item": { "manifest": { MANIFEST: [
            { "format": 14, "file_id": "low", "bitrate": 128000 },
            { "format": "15", "file_id": "high", "bitrate": 256000 },
        ] } } } } });
        assert_eq!(pick_file(&media, uri), Some((15, "high".to_owned())));
        assert_eq!(pick_file(&json!({}), uri), None);
    }
}
