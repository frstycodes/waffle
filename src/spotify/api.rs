// The player's calls to Spotify: through your own session once you sign in (internal.rs), else to the Web API on
// the token Discord hands out for your linked account. Commands answer 403 unless the account is Premium.
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use super::{
    link::Link,
    internal,
    model::{self, Device, Repeat, Shuffle},
};
use crate::{
    discord::{self, Method},
    spotify::Track,
};

/// The token the socket last got, shared with the player's own requests.
#[derive(Clone, Default)]
pub struct Token(Arc<Mutex<Option<String>>>);

impl Token {
    pub fn set(&self, token: Option<String>) {
        if let Ok(mut held) = self.0.lock() {
            *held = token;
        }
    }

    fn get(&self) -> Option<String> {
        self.0.lock().ok()?.clone()
    }
}

/// Your own Spotify session once you sign in, shared by the socket and the player.
#[derive(Clone, Default)]
pub struct Linked(Arc<Mutex<Option<Link>>>);

impl Linked {
    pub fn set(&self, link: Option<Link>) {
        if let Ok(mut held) = self.0.lock() {
            *held = link;
        }
    }

    pub fn get(&self) -> Option<Link> {
        self.0.lock().ok()?.clone()
    }
}

// A token for Spotify: your session's when you've signed in, else Discord's for your linked account.
pub async fn fresh_token(client: &discord::Client, linked: &Linked) -> Result<Option<String>, String> {
    match linked.get() {
        Some(link) => on_session(async move { link.token().await }).await.map(Some),
        None => client.spotify_token().await,
    }
}

#[derive(Clone)]
pub struct Api {
    client: discord::Client,
    token: Token,
    pub linked: Linked,
}

/// Something the player asks Spotify to do.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Resume,
    Pause,
    Next,
    Previous,
    Seek(i64),
    Volume(u8),
    Shuffle(Shuffle),
    Repeat(Repeat),
    // A track inside a playlist or album, so what follows it comes from there.
    PlayIn { context: String, uri: String },
    // A track alone (a search result, a queued track).
    PlayTrack(String),
    // Moves playback to another device, playing there if it was playing here.
    Transfer { device: String, play: bool },
    // Puts a track next in the queue, after what's queued already.
    Queue(String),
}

impl Command {
    fn request(&self) -> (Method, String, Option<Value>) {
        match self {
            Self::Resume => (Method::PUT, "/me/player/play".into(), None),
            Self::Pause => (Method::PUT, "/me/player/pause".into(), None),
            Self::Next => (Method::POST, "/me/player/next".into(), None),
            Self::Previous => (Method::POST, "/me/player/previous".into(), None),
            Self::Seek(ms) => (Method::PUT, format!("/me/player/seek?position_ms={}", ms.max(&0)), None),
            Self::Volume(v) => (Method::PUT, format!("/me/player/volume?volume_percent={}", v.min(&100)), None),
            Self::Shuffle(mode) => (Method::PUT, format!("/me/player/shuffle?state={}", *mode != Shuffle::Off), None),
            Self::Repeat(r) => (Method::PUT, format!("/me/player/repeat?state={}", r.key()), None),
            Self::PlayIn { context, uri } => (Method::PUT, "/me/player/play".into(), Some(json!({ "context_uri": context, "offset": { "uri": uri } }))),
            Self::PlayTrack(uri) => (Method::PUT, "/me/player/play".into(), Some(json!({ "uris": [uri] }))),
            Self::Transfer { device, play } => (Method::PUT, "/me/player".into(), Some(json!({ "device_ids": [device], "play": play }))),
            Self::Queue(uri) => (Method::POST, format!("/me/player/queue?uri={}", percent_encoding::utf8_percent_encode(uri, percent_encoding::NON_ALPHANUMERIC)), None),
        }
    }
}

impl Api {
    pub fn new(client: discord::Client, token: Token, linked: Linked) -> Self {
        Self { client, token, linked }
    }

    // One call, with the shared token; a refused token is swapped for a fresh one and the call made again once.
    async fn call(&self, method: Method, path: &str, body: Option<Value>) -> Result<Value, String> {
        let token = match self.token.get() {
            Some(token) => token,
            None => self.refresh().await?,
        };
        match self.client.spotify_with(method.clone(), path, &token, body.clone()).await {
            Err(e) if discord::is_unauthorized(&e) => {
                let token = self.refresh().await?;
                self.client.spotify_with(method, path, &token, body).await
            }
            done => done,
        }
    }

    async fn refresh(&self) -> Result<String, String> {
        let token = fresh_token(&self.client, &self.linked).await?.ok_or("Spotify isn't linked")?;
        self.token.set(Some(token.clone()));
        Ok(token)
    }

    pub async fn send(&self, command: Command) -> Result<(), String> {
        if let Some(link) = self.linked.get() {
            return on_session(async move { internal::send(&link, command).await }).await;
        }
        let (method, path, body) = command.request();
        self.call(method, &path, body).await.map(|_| ())
    }

    // Readies a track's sound on Waffle, for a press that may come; only through your own session.
    pub fn preload(&self, uri: &str) {
        let Some(link) = self.linked.get() else { return };
        let Ok(track) = librespot_core::SpotifyUri::from_uri(uri) else { return };
        link.player.preload(track);
    }

    // Whether the account can be controlled; None when Spotify wouldn't say.
    pub async fn premium(&self) -> Option<bool> {
        if let Some(link) = self.linked.get() {
            return link.session.user_data().attributes.get("type").map(|t| t == "premium");
        }
        let me = self.call(Method::GET, "/me", None).await.ok()?;
        Some(me["product"].as_str()? == "premium")
    }

    pub async fn queue(&self) -> Result<Vec<Track>, String> {
        if let Some(link) = self.linked.get() {
            let next = link.cluster.borrow().as_deref().map(internal::next_uris).unwrap_or_default();
            let tracks = on_session(async move { Ok(internal::tracks(&link, &next).await) }).await?;
            return Ok(tracks.iter().filter_map(model::track).collect());
        }
        Ok(model::queue(&self.call(Method::GET, "/me/player/queue", None).await?))
    }

    pub async fn devices(&self) -> Result<Vec<Device>, String> {
        if let Some(link) = self.linked.get() {
            return link.cluster.borrow().as_deref().map(|c| model::devices(&internal::devices(c, link.session.device_id()))).ok_or_else(|| "Connect hasn't answered yet".to_owned());
        }
        Ok(model::devices(&self.call(Method::GET, "/me/player/devices", None).await?))
    }

    // Runs `work` on your own session: browsing, saving and lyrics need one.
    pub async fn browse<T, Fut>(&self, work: impl FnOnce(Link) -> Fut + Send + 'static) -> Result<T, String>
    where
        T: Send + 'static,
        Fut: Future<Output = Result<T, String>> + Send + 'static,
    {
        let link = self.linked.get().ok_or("Sign in to Spotify first.")?;
        on_session(async move { work(link).await }).await
    }
}

// librespot's requests need its tokio runtime; the player's tasks run on gpui's.
async fn on_session<T: Send + 'static>(work: impl Future<Output = Result<T, String>> + Send + 'static) -> Result<T, String> {
    discord::runtime().spawn(work).await.map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_ask_spotify_as_its_player_api_expects() {
        assert_eq!(Command::Seek(-5).request().1, "/me/player/seek?position_ms=0");
        assert_eq!(Command::Volume(140).request().1, "/me/player/volume?volume_percent=100");
        assert_eq!(Command::Repeat(Repeat::Context).request().1, "/me/player/repeat?state=context");
        let (method, path, body) = Command::PlayIn { context: "spotify:playlist:p".into(), uri: "spotify:track:t".into() }.request();
        assert_eq!((method, path.as_str()), (Method::PUT, "/me/player/play"));
        assert_eq!(body, Some(json!({ "context_uri": "spotify:playlist:p", "offset": { "uri": "spotify:track:t" } })));
        assert_eq!(Command::Next.request().0, Method::POST);
    }
}
