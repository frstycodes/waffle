pub mod password;

use std::time::Duration;

use base64::{
    Engine as _,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};
use futures::{SinkExt, StreamExt, channel::mpsc};
use rsa::{Oaep, RsaPrivateKey, pkcs8::EncodePublicKey};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use crate::discord::Method;
use tokio_tungstenite::tungstenite::Message as WsMessage;

use crate::{
    captcha,
    discord::{self, User, transport},
};

// Discord's QR sign-in ("remote auth"). Undocumented; the op names below are what the official
// clients use as of v2 of the protocol. Not verified against a live server in this repo yet.
const REMOTE_AUTH: &str = "wss://remote-auth-gateway.discord.gg/?v=2";
// Release builds only: debug builds keep tokens in files (see `stored_token`).
#[cfg(not(debug_assertions))]
const KEYRING_SERVICE: &str = "waffle";
const KEYRING_USER: &str = "discord-token";
// Leads the user id, and the storage's own, for the secret of one of that account's cloud storages, kept and handed over as its sign-in is.
pub const CLOUD: &str = "cloud-";

pub enum AuthEvent {
    Qr(String),
    Scanned(Box<User>),
    /// Discord wants a captcha, on this page.
    Captcha(captcha::Page),
    SignedIn(String),
    /// The account exists, but Discord won't let it be used.
    Blocked(discord::Blocked),
    Failed(String),
}

// Release builds keep each account's token in the Keychain, one entry per user id. Debug builds use
// files readable only by the user (0600): every rebuild changes the binary's signature, so the
// Keychain would ask for the password on each run. Testing convenience only: tokens sit on disk in
// plain text.
//
// Ok(None) is an account with no token; Err is a store that didn't answer (a locked Keychain), which says
// nothing about the token, so nothing is ever forgotten over it.
pub fn stored_token(user_id: &str) -> Result<Option<String>, String> {
    slot(user_id).map_or(Ok(None), |slot| read(&slot))
}

pub fn store_token(user_id: &str, token: &str) {
    if let Some(slot) = slot(user_id) {
        write(&slot, token);
    }
}

// Saves the token as this build's own, over an entry another build saved, and says whether it reads back. That entry
// is deleted unread: only the build that saved it may read it, and trying shows the password prompt.
pub fn replace_token(user_id: &str, token: &str) -> bool {
    #[cfg(all(target_os = "macos", not(debug_assertions)))]
    if let Some(slot) = slot(user_id) {
        let _ = security_framework::passwords::delete_generic_password(KEYRING_SERVICE, &slot);
    }
    store_token(user_id, token);
    own_token(user_id).as_deref() == Some(token)
}

// The token, if the Keychain lets this build read it. Debug builds' files and other systems have nothing to hand over.
pub fn own_token(user_id: &str) -> Option<String> {
    #[cfg(all(target_os = "macos", not(debug_assertions)))]
    return keyring::Entry::new(KEYRING_SERVICE, &slot(user_id)?).ok()?.get_password().ok();
    #[cfg(not(all(target_os = "macos", not(debug_assertions))))]
    return slot(user_id).and(None);
}

// Runs `work` with the Keychain refusing where it would have shown its password prompt.
pub fn without_prompts<T>(work: impl FnOnce() -> T) -> T {
    #[cfg(target_os = "macos")]
    let _quiet = security_framework::os::macos::keychain::SecKeychain::disable_user_interaction();
    work()
}

pub fn forget_token(user_id: &str) {
    if let Some(slot) = slot(user_id) {
        delete(&slot);
    }
}

// Ids are snowflakes; anything else never names a Keychain entry or a file.
fn slot(user_id: &str) -> Option<String> {
    let snowflake = |id: &str| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit());
    let named = match user_id.strip_prefix(CLOUD) {
        Some(rest) => rest.split_once('-').is_some_and(|(account, storage)| snowflake(account) && snowflake(storage)),
        None => snowflake(user_id),
    };
    named.then(|| format!("{KEYRING_USER}-{user_id}"))
}

#[cfg(not(debug_assertions))]
fn read(slot: &str) -> Result<Option<String>, String> {
    match keyring::Entry::new(KEYRING_SERVICE, slot).and_then(|entry| entry.get_password()) {
        Ok(token) => Ok(Some(token)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(error) => {
            eprintln!("auth: couldn't read the stored token: {error}");
            Err(error.to_string())
        }
    }
}

#[cfg(not(debug_assertions))]
fn write(slot: &str, token: &str) {
    if let Ok(entry) = keyring::Entry::new(KEYRING_SERVICE, slot) {
        let _ = entry.set_password(token);
    }
}

#[cfg(not(debug_assertions))]
fn delete(slot: &str) {
    if let Ok(entry) = keyring::Entry::new(KEYRING_SERVICE, slot) {
        let _ = entry.delete_credential();
    }
}

#[cfg(debug_assertions)]
fn token_file(slot: &str) -> Option<std::path::PathBuf> {
    Some(crate::data_dir()?.join(slot.replace(KEYRING_USER, "dev-token")))
}

#[cfg(debug_assertions)]
fn read(slot: &str) -> Result<Option<String>, String> {
    token_file(slot).map_or(Ok(None), |path| read_file(&path))
}

#[cfg(debug_assertions)]
fn read_file(path: &std::path::Path) -> Result<Option<String>, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(text.trim().to_owned()).filter(|t| !t.is_empty())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.to_string()),
    }
}

#[cfg(debug_assertions)]
fn write(slot: &str, token: &str) {
    use std::io::Write;
    let Some(path) = token_file(slot) else { return };
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    // Owner-only on Unix. On Windows the file sits in the user's own %APPDATA%, which other users can't read.
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    if let Ok(mut file) = options.open(&path) {
        let _ = file.write_all(token.as_bytes());
    }
}

#[cfg(debug_assertions)]
fn delete(slot: &str) {
    if let Some(path) = token_file(slot) {
        let _ = std::fs::remove_file(path);
    }
}

// Keeps offering fresh QR codes (each expires after ~2 minutes, or when the phone cancels)
// until one is approved. Dropping the receiver stops it.
pub fn sign_in() -> mpsc::UnboundedReceiver<AuthEvent> {
    let (tx, rx) = mpsc::unbounded();
    discord::runtime().spawn(async move {
        let mut early = 0;
        loop {
            let began = std::time::Instant::now();
            let event = match qr_session(&tx).await {
                Ok(token) => AuthEvent::SignedIn(token),
                Err(Outcome::Expired) if !tx.is_closed() => {
                    early = if began.elapsed() < FULL_SESSION { early + 1 } else { 0 };
                    tokio::time::sleep(before_next_code(early)).await;
                    continue;
                }
                Err(Outcome::Expired) => return,
                Err(Outcome::Blocked(why)) => AuthEvent::Blocked(why),
                Err(Outcome::Failed(error)) => {
                    eprintln!("auth: {error}");
                    AuthEvent::Failed(error)
                }
            };
            let _ = tx.unbounded_send(event);
            return;
        }
    });
    rx
}

// A code lives about two minutes; a session gone sooner than this was refused, cancelled or dropped.
const FULL_SESSION: Duration = Duration::from_secs(30);
const LONGEST_WAIT: Duration = Duration::from_secs(60);

// How long to wait for the next code after `early` sessions in a row ended early.
fn before_next_code(early: u32) -> Duration {
    match early {
        0 => Duration::ZERO,
        n => Duration::from_secs(1 << (n - 1).min(6)).min(LONGEST_WAIT),
    }
}

enum Outcome {
    Expired,
    Blocked(discord::Blocked),
    Failed(String),
}

async fn qr_session(tx: &mpsc::UnboundedSender<AuthEvent>) -> Result<String, Outcome> {
    let failed = |e: &dyn std::fmt::Display| Outcome::Failed(e.to_string());
    crate::discord::load_build_number().await;
    let key = tokio::task::spawn_blocking(|| RsaPrivateKey::new(&mut rand::thread_rng(), 2048))
        .await
        .map_err(|e| failed(&e))?
        .map_err(|e| failed(&e))?;
    let public_key = key.to_public_key().to_public_key_der().map_err(|e| failed(&e))?;

    // The gateway refuses (403) a connection without Discord's own origin, which transport sends.
    let ws = crate::discord::transport::websocket(REMOTE_AUTH).await.map_err(|e| Outcome::Failed(format!("QR gateway: {e}")))?;
    let (mut sink, mut stream) = ws.split();
    let mut heartbeat = tokio::time::interval(Duration::from_secs(3600));
    heartbeat.tick().await;
    let mut unanswered = false;
    let send = |payload: Value| WsMessage::Text(payload.to_string());

    loop {
        tokio::select! {
            _ = heartbeat.tick() => {
                // The last beat got no answer: the socket is dead (the computer slept), and so is its code.
                if std::mem::replace(&mut unanswered, true) {
                    return Err(Outcome::Expired);
                }
                sink.send(send(json!({ "op": "heartbeat" }))).await.map_err(|e| failed(&e))?;
            }
            frame = stream.next() => {
                let text = match frame {
                    Some(Ok(WsMessage::Text(text))) => text,
                    Some(Ok(WsMessage::Close(_))) | None => return Err(Outcome::Expired),
                    Some(Ok(_)) => continue,
                    Some(Err(e)) => return Err(failed(&e)),
                };
                let msg: Value = serde_json::from_str(&text).map_err(|e| failed(&e))?;
                match msg["op"].as_str().unwrap_or_default() {
                    "heartbeat_ack" => unanswered = false,
                    "hello" => {
                        let ms = msg["heartbeat_interval"].as_u64().unwrap_or(41_250);
                        heartbeat = tokio::time::interval(Duration::from_millis(ms));
                        heartbeat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
                        heartbeat.tick().await;
                        let init = json!({ "op": "init", "encoded_public_key": STANDARD.encode(public_key.as_bytes()) });
                        sink.send(send(init)).await.map_err(|e| failed(&e))?;
                    }
                    "nonce_proof" => {
                        let nonce = decrypt(&key, &msg["encrypted_nonce"])?;
                        let proof = URL_SAFE_NO_PAD.encode(Sha256::digest(&nonce));
                        sink.send(send(json!({ "op": "nonce_proof", "proof": proof }))).await.map_err(|e| failed(&e))?;
                    }
                    "pending_remote_init" => {
                        let fingerprint = msg["fingerprint"].as_str().unwrap_or_default();
                        let _ = tx.unbounded_send(AuthEvent::Qr(format!("https://discord.com/ra/{fingerprint}")));
                    }
                    "pending_ticket" | "pending_finish" => {
                        let payload = String::from_utf8(decrypt(&key, &msg["encrypted_user_payload"])?).map_err(|e| failed(&e))?;
                        if let Some(user) = parse_user_payload(&payload) {
                            let _ = tx.unbounded_send(AuthEvent::Scanned(Box::new(user)));
                        }
                    }
                    "pending_login" => {
                        // The exchange can wait on a captcha for minutes. The gateway session must stay alive
                        // meanwhile: one that misses its heartbeats is closed, and its ticket stops working.
                        let ticket = msg["ticket"].as_str().unwrap_or_default().to_owned();
                        let exchange = exchange_ticket(tx, &key, &ticket);
                        tokio::pin!(exchange);
                        let mut open = true;
                        loop {
                            tokio::select! {
                                result = &mut exchange => return result,
                                _ = heartbeat.tick(), if open => {
                                    // A failed beat means the socket is gone; the exchange may still succeed.
                                    open = sink.send(send(json!({ "op": "heartbeat" }))).await.is_ok();
                                }
                                frame = stream.next(), if open => match frame {
                                    Some(Ok(WsMessage::Close(close))) => {
                                        eprintln!("auth: QR gateway closed during the ticket exchange: {close:?}");
                                        open = false;
                                    }
                                    Some(Err(e)) => {
                                        eprintln!("auth: QR gateway error during the ticket exchange: {e}");
                                        open = false;
                                    }
                                    None => open = false,
                                    Some(Ok(_)) => {}
                                },
                            }
                        }
                    }
                    // Protocol v1 sends the token directly.
                    "finish" => return String::from_utf8(decrypt(&key, &msg["encrypted_token"])?).map_err(|e| failed(&e)),
                    "cancel" => return Err(Outcome::Expired),
                    _ => {}
                }
            }
        }
    }
}

// The ticket exchange goes where Discord's web client sends it, as that client: one cookie jar for
// every attempt (a solved captcha is bound to the session that was asked), and the fingerprint,
// locale and timezone the web client sends.
const LOGIN_API: &str = "https://discord.com/api/v9";

async fn exchange_ticket(tx: &mpsc::UnboundedSender<AuthEvent>, key: &RsaPrivateKey, ticket: &str) -> Result<String, Outcome> {
    let fingerprint = web_fingerprint().await;
    let asked = |page| drop(tx.unbounded_send(AuthEvent::Captcha(page)));
    let body = post_as_web(fingerprint.as_deref(), "users/@me/remote-auth/login", &json!({ "ticket": ticket }), asked)
        .await
        .map_err(|e| discord::Blocked::of(&e.body).map_or_else(|| Outcome::Failed(format!("Ticket exchange: {}", e.message)), Outcome::Blocked))?;
    String::from_utf8(decrypt(key, &body["encrypted_token"])?).map_err(|e| Outcome::Failed(e.to_string()))
}

struct Refused {
    message: String,
    body: Value,
}

// POSTs to the login API as the web client, solving any captcha Discord asks for on the way: `asked` gets the page
// that shows it. What was sent and what came back are never printed, only the status and Discord's error code.
async fn post_as_web(fingerprint: Option<&str>, path: &str, sent: &Value, asked: impl Fn(captcha::Page)) -> Result<Value, Refused> {
    let failed = |message: String| Refused { message, body: Value::Null };
    let mut solved: Option<(captcha::Challenge, String)> = None;
    // Discord may ask for a captcha, and occasionally asks again after one is solved.
    for attempt in 1..=3 {
        let mut req = transport::request(Method::POST, format!("{LOGIN_API}/{path}")).header("Referer", "https://discord.com/login").json(sent);
        if let Some(fingerprint) = fingerprint {
            req = req.header("X-Fingerprint", fingerprint);
        }
        if let Some((challenge, answer)) = &solved {
            for (name, value) in challenge.headers(answer) {
                req = req.header(name, value);
            }
        }
        let res = req.send().await.map_err(|e| failed(e.to_string()))?;
        let status = res.status();
        let body: Value = res.json().await.unwrap_or(Value::Null);
        if status.is_success() {
            return Ok(body);
        }
        let Some(challenge) = captcha::Challenge::from_response(&body) else {
            eprintln!("http: {status} {path} (attempt {attempt}, after captcha: {}): code {}", solved.is_some(), body["code"]);
            return Err(Refused { message: body["message"].as_str().map(str::to_owned).unwrap_or_else(|| status.to_string()), body });
        };
        eprintln!("auth: {path} asked for a captcha (attempt {attempt})");
        let (page, pending) = captcha::serve(&challenge).await.map_err(failed)?;
        asked(page);
        let answer = pending.solved().await.map_err(failed)?;
        solved = Some((challenge, answer));
    }
    Err(failed("Discord kept asking for a captcha".into()))
}

// The fingerprint Discord hands a signed-out web client (and the cookies set with it, kept by transport's client).
async fn web_fingerprint() -> Option<String> {
    let res = transport::request(Method::GET, format!("{LOGIN_API}/experiments")).send().await.ok()?;
    let body: Value = res.json().await.ok()?;
    body["fingerprint"].as_str().map(str::to_owned)
}

fn decrypt(key: &RsaPrivateKey, encoded: &Value) -> Result<Vec<u8>, Outcome> {
    let failed = |e: &dyn std::fmt::Display| Outcome::Failed(e.to_string());
    let bytes = STANDARD.decode(encoded.as_str().unwrap_or_default()).map_err(|e| failed(&e))?;
    key.decrypt(Oaep::new::<Sha256>(), &bytes).map_err(|e| failed(&e))
}

// "id:discriminator:avatar_hash:username"
fn parse_user_payload(payload: &str) -> Option<User> {
    let mut parts = payload.splitn(4, ':');
    let (id, _discriminator, avatar, name) = (parts.next()?, parts.next()?, parts.next()?, parts.next()?);
    Some(User { id: id.to_owned(), name: name.to_owned(), avatar: discord::avatar_url(id, Some(avatar)), ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use rsa::RsaPublicKey;

    #[test]
    fn only_snowflakes_name_slots() {
        assert_eq!(slot("80351110224678912").as_deref(), Some("discord-token-80351110224678912"));
        assert!(slot("").is_none());
        assert!(slot("../dev-token").is_none());
        assert_eq!(slot("cloud-80351110224678912-1300").as_deref(), Some("discord-token-cloud-80351110224678912-1300"));
        for wrong in ["cloud-80351110224678912", "cloud--1", "cloud-1-", "cloud-1-../x", "cloud-1-2-3"] {
            assert!(slot(wrong).is_none(), "{wrong}");
        }
    }

    #[test]
    fn codes_that_end_early_are_spaced_out() {
        let waits: Vec<u64> = (0..9).map(|n| before_next_code(n).as_secs()).collect();
        assert_eq!(waits, [0, 1, 2, 4, 8, 16, 32, 60, 60]);
    }

    #[cfg(debug_assertions)]
    #[test]
    fn a_token_that_cannot_be_read_is_not_a_missing_one() {
        let dir = std::env::temp_dir();
        assert_eq!(read_file(&dir.join("waffle-no-such-token")), Ok(None));
        assert!(read_file(&dir).is_err());
    }

    #[test]
    fn parses_scanned_user() {
        let user = parse_user_payload("9:0:abc:ferris").unwrap();
        assert_eq!(user.name, "ferris");
        assert!(user.avatar.ends_with("/avatars/9/abc.png?size=128"));
        assert!(parse_user_payload("9:0").is_none());
    }

    #[test]
    fn decrypts_oaep_sha256() {
        let key = RsaPrivateKey::new(&mut rand::thread_rng(), 1024).unwrap();
        let sealed = RsaPublicKey::from(&key).encrypt(&mut rand::thread_rng(), Oaep::new::<Sha256>(), b"nonce").unwrap();
        let plain = decrypt(&key, &Value::String(STANDARD.encode(sealed))).ok().unwrap();
        assert_eq!(plain, b"nonce");
    }
}
