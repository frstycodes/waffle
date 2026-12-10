// Waffle's own Spotify session, through librespot: you sign in on Spotify's page in your browser, the session
// is kept like an account's token, and a Connect device named Waffle plays through the app's audio output.
use std::{sync::Arc, time::Duration};
#[cfg(not(target_os = "macos"))]
use std::{num::NonZero, thread};

use librespot_connect::{ConnectConfig, Playback, Spirc};
use futures::StreamExt;
use librespot_core::{Session, SessionConfig, SpotifyUri, authentication::Credentials, config::DeviceType, dealer::protocol::Message};
use librespot_oauth::OAuthClientBuilder;
use librespot_playback::mixer::Mixer;
#[cfg(not(target_os = "macos"))]
use librespot_playback::{
    NUM_CHANNELS, SAMPLE_RATE,
    audio_backend::{Sink, SinkError, SinkResult},
    config::PlayerConfig,
    convert::Converter,
    decoder::AudioPacket,
    mixer::{MixerConfig, softmixer::SoftMixer},
    player::Player,
};
use librespot_protocol::{
    authentication::AuthenticationType,
    connect::{Capabilities, Cluster, ClusterUpdate, Device as ConnectDevice, DeviceInfo, MemberType, PutStateReason, PutStateRequest},
};
use serde::{Deserialize, Serialize};
use protobuf::Message as _;
use reqwest::{Method, header::HeaderMap};
use tokio::sync::watch;

// Spotify sends its sign-in page back here; it's the port librespot registers with Spotify's desktop client.
const REDIRECT: &str = "http://127.0.0.1:5588/login";
// What Spotify's desktop app asks for; some only come with its client id.
const SCOPES: &[&str] = &[
    "app-remote-control",
    "playlist-modify",
    "playlist-modify-private",
    "playlist-modify-public",
    "playlist-read",
    "playlist-read-collaborative",
    "playlist-read-private",
    "streaming",
    "ugc-image-upload",
    "user-follow-modify",
    "user-follow-read",
    "user-library-modify",
    "user-library-read",
    "user-modify",
    "user-modify-playback-state",
    "user-modify-private",
    "user-personalized",
    "user-read-birthdate",
    "user-read-currently-playing",
    "user-read-email",
    "user-read-play-history",
    "user-read-playback-position",
    "user-read-playback-state",
    "user-read-private",
    "user-read-recently-played",
    "user-top-read",
];
const DEVICE_NAME: &str = "Waffle";
// The keychain entry holding the session.
const SECRET: &str = "spotify";
// About half a second of audio queued ahead (librespot's chunks run ~1600 samples).
#[cfg(not(target_os = "macos"))]
const AHEAD: usize = 26;
const DRAIN: Duration = Duration::from_millis(10);
const CONNECTION_WAIT: Duration = Duration::from_secs(15);

// A signed-in session and the device it runs. Dropping it leaves the device running until `shutdown`.
#[derive(Clone)]
pub struct Link {
    pub session: Session,
    pub spirc: Arc<Spirc>,
    // Spirc's own player and volume, which a press on Waffle drives at once: Spirc queues commands behind its reports
    // to Spotify, up to a second each.
    pub player: Arc<dyn Playback>,
    pub mixer: Arc<dyn Mixer>,
    // Spotify Connect's latest picture of the account: every device, which one plays, and its state and queue.
    pub cluster: watch::Receiver<Shared>,
    // Waffle's own playback, known here at once, where the cluster says so only after Spotify's round trip.
    pub local: super::local::Shared,
    // When Waffle last took playback over, until Spotify confirms it in the cluster.
    pub transferred: Arc<std::sync::Mutex<Option<std::time::Instant>>>,
}

impl Link {
    // A token for Spotify's Web API and its own services, refreshed by the session.
    pub async fn token(&self) -> Result<String, String> {
        // login5, as Spotify's own clients now do: the keymaster token (token_provider) answers 403.
        self.session.login5().auth_token().await.map(|t| t.access_token).map_err(|e| e.to_string())
    }

    // Signs out: the device leaves Connect and the saved session is forgotten.
    pub fn sign_out(&self) {
        let _ = self.spirc.shutdown();
        crate::auth::forget_secret(SECRET);
    }
}

#[derive(Serialize, Deserialize)]
struct Saved {
    username: String,
    // The session's reusable credentials, base64 by librespot's own serde.
    credentials: Credentials,
    // Waffle stays the same device in Connect across restarts.
    device_id: String,
}

// Opens Spotify's sign-in page in the browser and waits for it to come back, then connects.
pub async fn sign_in() -> Result<Link, String> {
    let client = OAuthClientBuilder::new(&SessionConfig::default().client_id, REDIRECT, SCOPES.to_vec())
        .open_in_browser()
        .with_custom_message("You're signed in to Spotify. You can go back to Waffle.")
        .build()
        .map_err(|e| e.to_string())?;
    let token = client.get_access_token_async().await.map_err(|e| e.to_string())?;
    connect(Credentials::with_access_token(token.access_token), SessionConfig::default().device_id).await
}

// The session kept from last time; None when you never signed in.
pub async fn resume() -> Option<Result<Link, String>> {
    let saved: Saved = serde_json::from_str(&crate::auth::stored_secret(SECRET)?).ok()?;
    Some(connect(saved.credentials, saved.device_id).await)
}

// The kept session alone, with no Connect device: for tests that talk to your own account.
#[cfg(test)]
pub(super) async fn bare_session() -> Option<Session> {
    let saved: Saved = serde_json::from_str(&crate::auth::stored_secret(SECRET)?).ok()?;
    let session = Session::new(SessionConfig::default(), None);
    session.connect(saved.credentials, false).await.ok()?;
    Some(session)
}

async fn connect(credentials: Credentials, device_id: String) -> Result<Link, String> {
    let session = Session::new(SessionConfig { device_id: device_id.clone(), ..SessionConfig::default() }, None);
    // The dealer takes listeners only before Spirc starts it.
    let (seed, cluster) = watch_cluster(&session)?;
    let (player, mixer) = engine(&session, &seed)?;
    let local = super::local::watch(&player);
    let device = ConnectConfig { name: DEVICE_NAME.into(), device_type: DeviceType::Computer, ..ConnectConfig::default() };
    // Connects the session too.
    let (spirc, task) = Spirc::new(device, session.clone(), credentials, player.clone(), mixer.clone()).await.map_err(|e| e.to_string())?;
    // Ends when the device shuts down (sign-out) or the session drops.
    tokio::spawn(task);
    // The dealer pushes only changes; the account as it stands comes back from registering as an observer.
    let observer = session.clone();
    let warm = player.clone();
    // Ends once registered, or after CONNECTION_WAIT without the dealer's connection.
    tokio::spawn(async move {
        match observe(&observer).await {
            Ok(now) => {
                // The track Spotify was last on resolves now, so a play picks it up without the wait.
                let last = now.player_state.as_ref().and_then(|s| s.track.as_ref()).and_then(|t| SpotifyUri::from_uri(&t.uri).ok());
                if let Some(last) = last {
                    warm.preload(last);
                }
                seed.send_replace(Some(Arc::new(now)));
            }
            Err(why) => eprintln!("spotify: connect-state: {why}"),
        }
    });
    let saved = Saved {
        username: session.username(),
        credentials: Credentials { username: Some(session.username()), auth_type: AuthenticationType::AUTHENTICATION_STORED_SPOTIFY_CREDENTIALS, auth_data: session.auth_data() },
        device_id,
    };
    if let Ok(saved) = serde_json::to_string(&saved) {
        crate::auth::store_secret(SECRET, &saved);
    }
    Ok(Link { session, spirc: Arc::new(spirc), player, mixer, cluster, local, transferred: Arc::default() })
}

// The latest cluster, None until Connect first answers.
pub(super) type Shared = Option<Arc<Cluster>>;
pub(super) type Seed = Arc<watch::Sender<Shared>>;

fn watch_cluster(session: &Session) -> Result<(Seed, watch::Receiver<Shared>), String> {
    let mut updates = session.dealer().listen_for("hm://connect-state/v1/cluster", Message::from_raw::<ClusterUpdate>).map_err(|e| e.to_string())?;
    let (send, cluster) = watch::channel(None);
    let send = Arc::new(send);
    let seed = send.clone();
    // Ends when the session's dealer closes or every receiver (each Link) is gone.
    tokio::spawn(async move {
        while let Some(update) = updates.next().await {
            let Ok(update) = update else { continue };
            let Some(next) = update.cluster.into_option() else { continue };
            if send.send(Some(Arc::new(next))).is_err() {
                break;
            }
        }
    });
    Ok((seed, cluster))
}

// A hidden observer beside Waffle's own device, as Spotify's web player keeps: its registration answers with the
// whole cluster, and it never shows in anyone's device list.
async fn observe(session: &Session) -> Result<Cluster, String> {
    let capabilities = Capabilities { can_be_player: false, hidden: true, needs_full_player_state: true, ..Capabilities::default() };
    let id = format!("hobs_{}", session.device_id());
    let info = DeviceInfo { name: DEVICE_NAME.into(), device_id: id.clone(), client_id: session.client_id(), capabilities: Some(capabilities).into(), ..DeviceInfo::default() };
    let device = ConnectDevice { device_info: Some(info).into(), ..ConnectDevice::default() };
    let request = PutStateRequest { member_type: MemberType::CONNECT_STATE.into(), put_state_reason: PutStateReason::NEW_DEVICE.into(), device: Some(device).into(), ..PutStateRequest::default() };
    // Spirc's task learns the dealer's connection id after `Spirc::new` returns; registering needs it.
    let waited = std::time::Instant::now();
    while session.connection_id().is_empty() {
        if waited.elapsed() > CONNECTION_WAIT {
            return Err("the dealer never connected".into());
        }
        tokio::time::sleep(DRAIN).await;
    }
    let mut headers = HeaderMap::new();
    headers.insert("X-Spotify-Connection-Id", session.connection_id().parse().map_err(|_| "no connection id")?);
    let path = format!("/connect-state/v1/devices/{id}");
    let body = session.spclient().request_with_protobuf(&Method::PUT, &path, Some(headers), &request).await.map_err(|e| e.to_string())?;
    Cluster::parse_from_bytes(&body).map_err(|e| e.to_string())
}

// The player Spirc drives and its volume.
type Engine = (Arc<dyn Playback>, Arc<dyn Mixer>);

// macOS plays through FairPlay: librespot's audio keys are refused for newer accounts (librespot#1649).
#[cfg(target_os = "macos")]
fn engine(session: &Session, seed: &Seed) -> Result<Engine, String> {
    Ok(super::fairplay::engine(session.clone(), seed.clone()))
}

// GAP: librespot's own player drops Spirc's answered cluster, so off macOS Waffle sees its own changes only once
// Spotify pushes them.
#[cfg(not(target_os = "macos"))]
fn engine(session: &Session, _seed: &Seed) -> Result<Engine, String> {
    let mixer: Arc<dyn Mixer> = Arc::new(SoftMixer::open(MixerConfig::default()).map_err(|e| e.to_string())?);
    let player = Player::new(PlayerConfig::default(), session.clone(), mixer.get_soft_volume(), || Box::new(Output::new()));
    Ok((player, mixer))
}

// librespot's decoded audio into Waffle's own output, so the app has one audio stack.
#[cfg(not(target_os = "macos"))]
struct Output {
    player: Option<rodio::Player>,
}

#[cfg(not(target_os = "macos"))]
impl Output {
    fn new() -> Self {
        Self { player: crate::playback::mixer().map(|mixer| rodio::Player::connect_new(&mixer)) }
    }
}

#[cfg(not(target_os = "macos"))]
impl Sink for Output {
    fn start(&mut self) -> SinkResult<()> {
        let player = self.player.as_ref().ok_or_else(|| SinkError::NotConnected("no audio output".into()))?;
        player.play();
        Ok(())
    }

    // librespot stops feeding on pause; what's queued plays out first, as its own rodio output does.
    fn stop(&mut self) -> SinkResult<()> {
        if let Some(player) = &self.player {
            player.sleep_until_end();
            player.pause();
        }
        Ok(())
    }

    fn write(&mut self, packet: AudioPacket, converter: &mut Converter) -> SinkResult<()> {
        let player = self.player.as_ref().ok_or_else(|| SinkError::NotConnected("no audio output".into()))?;
        let samples = packet.samples().map_err(|e| SinkError::OnWrite(e.to_string()))?;
        let (Some(channels), Some(rate)) = (NonZero::new(u16::from(NUM_CHANNELS)), NonZero::new(SAMPLE_RATE)) else { return Ok(()) };
        player.append(rodio::buffer::SamplesBuffer::new(channels, rate, converter.f64_to_f32(samples)));
        // Blocks the decoder so it runs at playback's pace and a pause or seek takes effect within the buffer.
        while player.len() > AHEAD {
            thread::sleep(DRAIN);
        }
        Ok(())
    }
}

#[cfg(test)]
mod probe {
    use super::super::{catalog, internal, model};

    // Live check against your saved session: `cargo test --bin waffle spotify::link::probe -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn saved_session_reads_the_library_and_connect() {
        let rt = crate::discord::runtime();
        let link = rt.block_on(super::resume()).expect("signed in before").expect("session connects");
        let lists = rt.block_on(catalog::library(&link, catalog::Filter::Playlists, catalog::Order::Recents, None)).expect("library");
        println!("playlists: {}", lists.iter().take(3).map(|l| l.name.as_str()).collect::<Vec<_>>().join(", "));
        let first = lists.iter().find(|l| l.uri.starts_with("spotify:playlist:")).expect("a playlist");
        let (_, tracks, _) = rt.block_on(catalog::playlist(&link, &first.uri, 0, 3)).expect("playlist");
        let found = rt.block_on(catalog::search(&link, "daft punk")).expect("search").tracks;
        println!("{}: {} tracks; search: {}", first.name, tracks.len(), found.first().map_or("", |t| t.name.as_str()));
        let mut cluster = link.cluster.clone();
        let now = rt.block_on(async { tokio::time::timeout(std::time::Duration::from_secs(20), cluster.wait_for(|c| c.is_some())).await.ok().and_then(|r| r.ok().map(|c| c.clone())) }).flatten().expect("a cluster");
        let uri: Vec<String> = internal::playing_uri(&now, &link.local.borrow()).into_iter().collect();
        let item = rt.block_on(internal::tracks(&link, &uri)).into_iter().next().unwrap_or_default();
        let state = model::state(&internal::player(&now, link.session.device_id(), &link.local.borrow(), item, chrono::Utc::now().timestamp_millis()), 0);
        let devices = model::devices(&internal::devices(&now, link.session.device_id()));
        println!("state: {:?}", state.as_ref().map(|s| (&s.track.name, s.playing, s.shuffle, s.repeat)));
        println!("devices: {:?}", devices.iter().map(|d| (&d.name, &d.kind, d.volume)).collect::<Vec<_>>());
        assert!(!tracks.is_empty() && !found.is_empty() && !devices.is_empty());
    }

    // Moves playback to the device named $DEVICE_NAME over Connect, as the client does, and starts it.
    #[test]
    #[ignore]
    fn plays_on_a_named_device() {
        let rt = crate::discord::runtime();
        let link = rt.block_on(super::resume()).expect("signed in before").expect("session connects");
        let mut cluster = link.cluster.clone();
        rt.block_on(async { tokio::time::timeout(std::time::Duration::from_secs(20), cluster.wait_for(|c| c.is_some())).await.ok() });
        let name = std::env::var("DEVICE_NAME").expect("DEVICE_NAME");
        let devices = cluster.borrow().as_deref().map(|c| c.device.clone()).unwrap_or_default();
        println!("DEVICES {:?}", devices.iter().map(|(id, d)| (id.clone(), d.name.clone())).collect::<Vec<_>>());
        let device = devices.iter().find(|(id, d)| **id == name || d.name.contains(&name)).map(|(id, _)| id.clone()).expect("the named device");
        println!("TRANSFER {:?}", rt.block_on(internal::send(&link, super::super::api::Command::Transfer { device, play: true })));
        std::thread::sleep(std::time::Duration::from_secs(3));
    }
}
