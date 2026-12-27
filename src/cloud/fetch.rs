//! Downloading a file from its public link, as anyone who has it can: no account, no rclone. A download that breaks off
//! carries on from where it was.
use std::{
    path::Path,
    sync::{Arc, atomic::{AtomicBool, AtomicU64, Ordering::Relaxed}},
    time::Duration,
};

use reqwest::{Client, Response, StatusCode, header};
use tokio::io::AsyncWriteExt;

use super::{saving, shared::{Place, SharedFile}};

const CONNECT: Duration = Duration::from_secs(20);
// With nothing coming for this long, the connection is taken for dead.
const STALL: Duration = Duration::from_secs(30);
// Tries in a row that bring nothing before it gives up.
const TRIES: u32 = 5;
// OneDrive's own site asks for a visitor's pass with this app id before it shows a shared file. Microsoft documents
// neither, so this may stop working; the link then still opens in a browser.
const ONEDRIVE_VISITOR: &str = "5cbed6ac-a083-4e14-b191-b4ba07653de2";
const GONE: &str = "It isn't there any more, or it isn't shared.";

/// How a download is going, read by its card.
#[derive(Default)]
pub struct Progress {
    pub done: AtomicU64,
    // 0 until the storage says.
    pub total: AtomicU64,
    pub waiting: AtomicBool,
}

#[derive(Debug)]
pub(super) struct Stop {
    pub why: String,
    // Worth another try by itself.
    pub again: bool,
}

impl Stop {
    pub fn end(why: impl Into<String>) -> Self {
        Self { why: why.into(), again: false }
    }

    pub fn broken() -> Self {
        Self { why: "The connection broke off.".into(), again: true }
    }
}

impl From<reqwest::Error> for Stop {
    fn from(_: reqwest::Error) -> Self {
        Self::broken()
    }
}

impl From<std::io::Error> for Stop {
    fn from(e: std::io::Error) -> Self {
        Self::end(format!("Couldn't save it: {}", saving::why(&e.into())))
    }
}

pub(super) fn client() -> Result<Client, String> {
    let client = Client::builder().user_agent(concat!("Waffle/", env!("CARGO_PKG_VERSION"))).connect_timeout(CONNECT).read_timeout(STALL);
    client.build().map_err(|e| e.to_string())
}

/// Downloads `file` into `part`, after whatever an earlier try left there.
pub async fn fetch(file: &SharedFile, part: &Path, progress: &Arc<Progress>) -> Result<(), String> {
    let client = client()?;
    let mut tries = 0;
    loop {
        let before = progress.done.load(Relaxed);
        let stop = match pass(&client, file, part, progress).await {
            Ok(()) => return Ok(()),
            Err(stop) => stop,
        };
        tries = if progress.done.load(Relaxed) > before { 1 } else { tries + 1 };
        if !stop.again || tries >= TRIES {
            return Err(stop.why);
        }
        progress.waiting.store(true, Relaxed);
        tokio::time::sleep(Duration::from_secs(1 << tries)).await;
    }
}

// One connection's worth.
async fn pass(client: &Client, file: &SharedFile, part: &Path, progress: &Progress) -> Result<(), Stop> {
    let mut out = tokio::fs::File::options().append(true).create(true).open(part).await?;
    let mut have = out.metadata().await?.len();
    let mut response = ask(client, &file.place, &locate(client, file).await?, Some(have).filter(|have| *have > 0)).await?;
    if response.status() == StatusCode::RANGE_NOT_SATISFIABLE {
        // Nothing is left to get, or it isn't the same file any more.
        let whole = ranged(&response).is_some_and(|total| total == have);
        if !whole {
            out.set_len(0).await?;
        }
        return if whole { Ok(()) } else { Err(Stop { why: "The file changed while it downloaded.".into(), again: true }) };
    }
    if have > 0 && response.status() != StatusCode::PARTIAL_CONTENT {
        out.set_len(0).await?;
        have = 0;
    }
    let total = ranged(&response).or_else(|| response.content_length().map(|rest| have + rest));
    progress.total.store(total.unwrap_or(0), Relaxed);
    progress.done.store(have, Relaxed);
    progress.waiting.store(false, Relaxed);
    while let Some(bytes) = response.chunk().await? {
        out.write_all(&bytes).await?;
        have += bytes.len() as u64;
        progress.done.store(have, Relaxed);
    }
    out.flush().await?;
    match total.is_none_or(|total| have == total) {
        true => Ok(()),
        false => Err(Stop::broken()),
    }
}

// "bytes 0-99/1443490838"
pub(super) fn ranged(response: &Response) -> Option<u64> {
    response.headers().get(header::CONTENT_RANGE)?.to_str().ok()?.rsplit('/').next()?.parse().ok()
}

/// Where the file itself is now.
pub(super) async fn locate(client: &Client, file: &SharedFile) -> Result<String, Stop> {
    Ok(match &file.place {
        // `confirm` answers the page that says a big file wasn't checked for viruses.
        Place::Google { id } => {
            let mut at = reqwest::Url::parse("https://drive.usercontent.google.com/download?export=download&confirm=t").map_err(|e| Stop::end(e.to_string()))?;
            at.query_pairs_mut().append_pair("id", id);
            at.into()
        }
        Place::OneDrive { page } => onedrive(client, page).await?,
        Place::PCloud { code, europe } => pcloud(client, code, *europe).await?,
        Place::Web { .. } => file.url.clone(),
    })
}

/// Asks for the file at `at`: all of it, or from a byte on.
pub(super) async fn ask(client: &Client, place: &Place, at: &str, from: Option<u64>) -> Result<Response, Stop> {
    let mut ask = client.get(at);
    if let Some(from) = from {
        ask = ask.header(header::RANGE, format!("bytes={from}-"));
    }
    let response = ask.send().await?;
    let status = response.status();
    if matches!(place, Place::Google { .. }) && status.is_success() && !response.headers().contains_key(header::CONTENT_DISPOSITION) {
        // A page in place of the file.
        let page = response.text().await?;
        return Err(Stop::end(if page.contains("Quota exceeded") { "Too many people downloaded it today, so Google paused it. Try again tomorrow." } else { GONE }));
    }
    match status {
        _ if status.is_success() || status == StatusCode::RANGE_NOT_SATISFIABLE => Ok(response),
        StatusCode::TOO_MANY_REQUESTS => Err(Stop { why: "The storage is too busy right now.".into(), again: true }),
        _ if status.is_server_error() => Err(Stop { why: format!("The storage had a problem ({}).", status.as_u16()), again: true }),
        StatusCode::FORBIDDEN | StatusCode::NOT_FOUND | StatusCode::GONE | StatusCode::UNAUTHORIZED => Err(Stop::end(GONE)),
        _ => Err(Stop::end(format!("The storage refused it ({}).", status.as_u16()))),
    }
}

async fn onedrive(client: &Client, page: &str) -> Result<String, Stop> {
    use base64::{Engine, prelude::BASE64_URL_SAFE_NO_PAD};
    let pass: serde_json::Value = client.post("https://api-badgerp.svc.ms/v1.0/token").json(&serde_json::json!({ "appId": ONEDRIVE_VISITOR })).send().await?.json().await?;
    let pass = pass["token"].as_str().ok_or_else(|| Stop::end("OneDrive didn't let Waffle in. Open the link instead."))?;
    let item = client
        .post(format!("https://my.microsoftpersonalcontent.com/_api/v2.0/shares/u!{}/driveitem", BASE64_URL_SAFE_NO_PAD.encode(page)))
        .header(header::AUTHORIZATION, format!("Badger {pass}"))
        .header("Prefer", "autoredeem")
        .header(header::CONTENT_LENGTH, 0)
        .send()
        .await?;
    let status = item.status();
    let item: serde_json::Value = item.json().await.unwrap_or_default();
    match item["@content.downloadUrl"].as_str() {
        Some(at) => Ok(at.to_owned()),
        None if status == StatusCode::NOT_FOUND => Err(Stop::end(GONE)),
        None if status.is_server_error() => Err(Stop { why: "OneDrive had a problem.".into(), again: true }),
        None => Err(Stop::end("OneDrive didn't let Waffle in. Open the link instead.")),
    }
}

async fn pcloud(client: &Client, code: &str, europe: bool) -> Result<String, Stop> {
    let api = if europe { "eapi" } else { "api" };
    let said: serde_json::Value = client.get(format!("https://{api}.pcloud.com/getpublinkdownload")).query(&[("code", code)]).send().await?.json().await?;
    if let (Some(host), Some(path)) = (said["hosts"][0].as_str(), said["path"].as_str()) {
        return Ok(format!("https://{host}{path}"));
    }
    // https://docs.pcloud.com/methods/public_links/getpublinkdownload.html
    Err(Stop::end(match said["result"].as_u64() {
        Some(7001 | 7002 | 7004) => GONE.to_owned(),
        _ => said["error"].as_str().unwrap_or("pCloud didn't give the file.").to_owned(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{cloud::shared::split, discord::runtime};

    fn file(url: &str) -> SharedFile {
        split(&format!("**a.bin** (3.00 GB) [Download]({url})")).1.remove(0)
    }

    // A server that hangs up halfway through the first answer and honours ranges after.
    #[test]
    fn a_broken_download_carries_on_from_where_it_was() {
        use std::io::{BufRead, BufReader, Write};
        let body: Vec<u8> = (0..200_000u32).map(|i| (i % 251) as u8).collect();
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let (at, whole) = (server.local_addr().unwrap(), body.clone());
        let asked = std::thread::spawn(move || {
            let mut asked = Vec::new();
            for turn in 0..2 {
                let (mut stream, _) = server.accept().unwrap();
                let range = BufReader::new(stream.try_clone().unwrap()).lines().map_while(Result::ok).take_while(|line| !line.is_empty()).find_map(|line| line.to_lowercase().strip_prefix("range: bytes=").map(|r| r.trim_end_matches('-').parse::<usize>().unwrap()));
                let from = range.unwrap_or(0);
                let status = if range.is_some() { format!("206 Partial Content\r\nContent-Range: bytes {from}-{}/{}", whole.len() - 1, whole.len()) } else { "200 OK".into() };
                write!(stream, "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", whole.len() - from).unwrap();
                let until = if turn == 0 { whole.len() / 2 } else { whole.len() };
                stream.write_all(&whole[from..until]).unwrap();
                asked.push(range);
            }
            asked
        });
        let part = std::env::temp_dir().join(format!("waffle-fetch-{:x}.part", rand::random::<u64>()));
        let progress = Arc::new(Progress::default());
        runtime().block_on(fetch(&file(&format!("http://{at}/a.bin")), &part, &progress)).unwrap();
        assert!(std::fs::read(&part).unwrap() == body);
        assert_eq!((progress.done.load(Relaxed), progress.total.load(Relaxed)), (200_000, 200_000));
        let asked = asked.join().unwrap();
        assert!(asked[0].is_none() && asked[1].is_some_and(|from| from > 0), "{asked:?}");
        std::fs::remove_file(part).ok();
    }

    // Run by hand, with public links of any service: WAFFLE_LINKS="https://… https://…" cargo test --bin waffle public_links -- --ignored --nocapture
    #[test]
    #[ignore = "downloads from the internet"]
    fn public_links_download() {
        for link in std::env::var("WAFFLE_LINKS").unwrap().split_whitespace() {
            let (file, progress) = (file(link), Arc::new(Progress::default()));
            let part = std::env::temp_dir().join(format!("waffle-fetch-{:x}.part", rand::random::<u64>()));
            let result = runtime().block_on(async { tokio::time::timeout(Duration::from_secs(15), fetch(&file, &part, &progress)).await });
            println!("{} {:?} {} of {}", file.from(), result, progress.done.load(Relaxed), progress.total.load(Relaxed));
            std::fs::remove_file(part).ok();
        }
    }
}
