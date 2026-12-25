// How Waffle reaches Discord: the one file that names the HTTP and websocket library. The rest of the app
// goes through `Client` (client.rs) or the functions here, so swapping the library is this file and
// Cargo.toml, as long as the replacement keeps reqwest's builder shape.
//
// The handshake is wreq's own, not a browser profile's: since 2026-12-23 Discord answers wreq's Chrome
// profiles over HTTP/2 with 403 "internal network error" (code 40333) on REST calls.
// CDN images, fonts and the updater stay on reqwest: they carry no account.
use std::sync::OnceLock;

use tokio::io::{AsyncRead, AsyncWrite};
use tokio_tungstenite::{WebSocketStream, tungstenite::protocol::{Role, WebSocketConfig}};
pub use wreq::{Body, Method, Response, StatusCode, header, multipart};

use super::{identity, read_only, unmade};

const CONNECT_WAIT: std::time::Duration = std::time::Duration::from_secs(15);
const UPGRADE_WAIT: std::time::Duration = std::time::Duration::from_secs(20);
// READY arrives as one frame, and an account in many large servers can pass tungstenite's 16 MiB default.
const MAX_MESSAGE: usize = 64 << 20;

// One client for the run, so connections and Discord's cookies carry over between requests, as a tab's do.
fn http() -> &'static wreq::Client {
    static HTTP: OnceLock<wreq::Client> = OnceLock::new();
    HTTP.get_or_init(|| {
        wreq::Client::builder().cookie_store(true).connect_timeout(CONNECT_WAIT).build().expect("the default TLS setup builds a client")
    })
}

/// Why a request never got an answer.
#[derive(Debug)]
pub enum Error {
    // It names something Discord doesn't have yet (unmade.rs), so it wasn't sent.
    Unmade,
    // A read-only run (read_only.rs) sends only reads.
    ReadOnly,
    Header,
    Wire(wreq::Error),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unmade => f.write_str(unmade::REFUSED),
            Self::ReadOnly => f.write_str(read_only::REFUSED),
            Self::Header => f.write_str("A header can't be sent as written"),
            Self::Wire(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for Error {}

impl From<wreq::Error> for Error {
    fn from(error: wreq::Error) -> Self {
        Self::Wire(error)
    }
}

/// A request being built: the library's own builder, but one that names a stand-in id (unmade.rs) in its address or
/// JSON is never sent. A multipart body can't be read back, so whoever writes one checks it (`Client::call_files`).
pub struct Request {
    method: Method,
    inner: wreq::RequestBuilder,
    stopped: Option<Stop>,
}

impl Request {
    pub fn method(&self) -> &Method {
        &self.method
    }

    pub fn header<K, V>(mut self, key: K, value: V) -> Self
    where
        header::HeaderName: TryFrom<K>,
        header::HeaderValue: TryFrom<V>,
    {
        match (header::HeaderName::try_from(key), header::HeaderValue::try_from(value)) {
            (Ok(key), Ok(value)) => self.inner = with_header(self.inner, key, value),
            _ => self.stopped = self.stopped.or(Some(Stop::Header)),
        }
        self
    }

    pub fn bearer_auth(self, token: impl std::fmt::Display) -> Self {
        Self { inner: self.inner.bearer_auth(token), ..self }
    }

    pub fn timeout(self, wait: std::time::Duration) -> Self {
        Self { inner: self.inner.timeout(wait), ..self }
    }

    pub fn query<T: serde::Serialize + ?Sized>(self, query: &T) -> Self {
        Self { inner: self.inner.query(query), ..self }
    }

    pub fn json<T: serde::Serialize + ?Sized>(self, body: &T) -> Self {
        let unmade = serde_json::to_string(body).is_ok_and(|sent| unmade::names_unmade(&sent));
        Self { inner: self.inner.json(body), stopped: self.stopped.or(unmade.then_some(Stop::Unmade)), ..self }
    }

    pub fn body(self, body: impl Into<Body>) -> Self {
        Self { inner: self.inner.body(body), ..self }
    }

    pub fn multipart(self, form: multipart::Form) -> Self {
        Self { inner: self.inner.multipart(form), ..self }
    }

    // None for a streamed body.
    pub fn try_clone(&self) -> Option<Self> {
        Some(Self { method: self.method.clone(), inner: self.inner.try_clone()?, stopped: self.stopped })
    }

    pub async fn send(self) -> Result<Response, Error> {
        match self.stopped {
            Some(Stop::Unmade) => return Err(Error::Unmade),
            Some(Stop::Header) => return Err(Error::Header),
            None => {}
        }
        let request = self.inner.build()?;
        if unmade::names_unmade(&request.uri().to_string()) {
            return Err(Error::Unmade);
        }
        if read_only::holds_request(&self.method, request.uri().path()) {
            return Err(Error::ReadOnly);
        }
        Ok(http().execute(request).await?)
    }
}

// Apart from `Request::header`, whose bounds would otherwise be the only conversions the compiler considers.
fn with_header(request: wreq::RequestBuilder, key: header::HeaderName, value: header::HeaderValue) -> wreq::RequestBuilder {
    request.header(key, value)
}

#[derive(Clone, Copy)]
enum Stop {
    Unmade,
    Header,
}

// A request with the web client's headers; the caller adds Authorization where Discord wants it.
pub fn request(method: Method, url: impl AsRef<str>) -> Request {
    identity().headers(plain(method, url))
}

// A request without Discord's headers, for URLs that aren't Discord's API (signed upload URLs, the login page).
pub fn plain(method: Method, url: impl AsRef<str>) -> Request {
    Request { method: method.clone(), inner: http().request(method, url.as_ref()), stopped: None }
}

// A websocket opened the way the web client opens one from discord.com: the gateway, voice servers and QR
// sign-in. The stream is tungstenite's, so the code on top doesn't know which library opened it.
// Over HTTP/1.1, as Chrome opens them, with Chrome's header case and order: Cloudflare refuses (403) a
// handshake that carries a browser's Origin in wreq's lowercase order.
pub async fn websocket(url: &str) -> Result<WebSocketStream<impl AsyncRead + AsyncWrite + Unpin + Send + 'static>, String> {
    let upgrade = http()
        .websocket(url)
        .version(wreq::Version::HTTP_11)
        .orig_headers(chrome_upgrade_order())
        .header(wreq::header::PRAGMA, "no-cache")
        .header(wreq::header::CACHE_CONTROL, "no-cache")
        .header(wreq::header::USER_AGENT, &identity().user_agent)
        .header(wreq::header::ORIGIN, "https://discord.com")
        .header(wreq::header::ACCEPT_ENCODING, "gzip, deflate, br, zstd")
        .header(wreq::header::ACCEPT_LANGUAGE, "en-US,en;q=0.9")
        .send();
    // `connect_timeout` ends with TCP and TLS; a server that takes the connection and never answers hangs here.
    let response = tokio::time::timeout(UPGRADE_WAIT, upgrade).await.map_err(|_| "The server didn't answer".to_owned())?.map_err(|e| e.to_string())?;
    let socket = response.into_websocket().await.map_err(|e| e.to_string())?;
    // Nothing has been read past the handshake yet, so the raw stream hands over without losing a frame.
    let config = WebSocketConfig { max_message_size: Some(MAX_MESSAGE), max_frame_size: Some(MAX_MESSAGE), ..Default::default() };
    Ok(WebSocketStream::from_raw_socket(socket.into_inner(), Role::Client, Some(config)).await)
}

// The order Chrome writes an upgrade's headers in. Not offered: permessage-deflate, which Chrome sends and
// tungstenite can't decode.
fn chrome_upgrade_order() -> wreq::header::OrigHeaderMap {
    let mut order = wreq::header::OrigHeaderMap::new();
    for name in ["Host", "Connection", "Pragma", "Cache-Control", "User-Agent", "Upgrade", "Origin", "Sec-WebSocket-Version", "Accept-Encoding", "Accept-Language", "Sec-WebSocket-Key"] {
        order.insert(name);
    }
    order
}

#[cfg(test)]
mod tests {
    use futures::StreamExt;

    use super::*;

    // Live, no token: Discord answers the web client's signed-out calls and the gateway says hello.
    #[test]
    #[ignore = "reaches discord.com"]
    fn live_discord_takes_the_chrome_client() {
        crate::discord::runtime().block_on(async {
            let res = request(Method::GET, "https://discord.com/api/v9/experiments").send().await.expect("request");
            assert!(res.status().is_success(), "{}", res.status());
            let mut ws = websocket("wss://gateway.discord.gg/?v=10&encoding=json").await.expect("websocket");
            let hello = ws.next().await.expect("a frame").expect("readable").into_text().expect("text");
            assert!(hello.contains("\"op\":10"), "{hello}");
            let mut qr = websocket("wss://remote-auth-gateway.discord.gg/?v=2").await.expect("QR sign-in websocket");
            let hello = qr.next().await.expect("a frame").expect("readable").into_text().expect("text");
            assert!(hello.contains("\"op\":\"hello\""), "{hello}");
        });
    }
}
