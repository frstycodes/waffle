//! rclone, the program that uploads to a storage: fetching it, running it, and what its log says.
use std::{
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
};

use futures::channel::oneshot;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;

const VERSION: &str = "v1.76.1";
// Each build's name in rclone's downloads and its SHA-256, from the release's signed SHA256SUMS.
const BUILD: Option<(&str, &str)> = if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
    Some(("osx-arm64", "f8a11796fca19cf93e8f2ea9975c63ce976b48975af3f3ccf734441479eac292"))
} else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
    Some(("osx-amd64", "e87e6578a46f1f4fc6c47f06cc998b738c6ef4499ead8409f1a85fef63386213"))
} else if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
    Some(("windows-amd64", "dd427474e0cdb8bf1461c742340c893f153ec7bede92e5c1c80659248ec1dfa8"))
} else {
    None
};
const PROGRAM: &str = if cfg!(windows) { "rclone.exe" } else { "rclone" };
// How often a running upload says how far it is.
const STATS: [&str; 5] = ["--use-json-log", "--stats", "500ms", "--stats-log-level", "NOTICE"];
// The end of the log is what says why it failed.
const LOG_KEPT: usize = 40;
const LONGEST_REASON: usize = 220;

/// What kind of failure it was, which decides what happens next.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Why {
    Full,
    Busy,
    SignedOut,
    Unreachable,
    // The keys or the bucket aren't right.
    Refused,
    // What it was asked about isn't there.
    Missing,
    Other,
}

/// Why rclone failed, and that in words someone can act on.
#[derive(Clone, PartialEq, Debug)]
pub struct Failed {
    pub why: Why,
    pub said: String,
}

impl<T: Into<String>> From<T> for Failed {
    fn from(said: T) -> Self {
        Self { why: Why::Other, said: said.into() }
    }
}

/// Whether rclone has a build for this computer.
pub fn supported() -> bool {
    BUILD.is_some()
}

fn home() -> Option<PathBuf> {
    Some(crate::data_dir()?.join("tools").join(format!("rclone-{VERSION}")))
}

pub fn program() -> Option<PathBuf> {
    home().map(|dir| dir.join(PROGRAM)).filter(|path| path.is_file())
}

/// Downloads rclone unless it's here, telling `progress` the bytes so far and in all. Runs on tokio.
pub async fn install(progress: impl Fn(u64, u64)) -> Result<(), String> {
    if program().is_some() {
        return Ok(());
    }
    let ((build, hash), dir) = (BUILD.ok_or("Cloud storage isn't available on this computer.")?, home().ok_or("Waffle has nowhere to keep rclone.")?);
    let name = format!("rclone-{VERSION}-{build}");
    let failed = |e: reqwest::Error| format!("Couldn't download rclone. Check your connection and try again. ({})", e.without_url());
    let mut response = reqwest::get(format!("https://downloads.rclone.org/{VERSION}/{name}.zip")).await.and_then(|r| r.error_for_status()).map_err(failed)?;
    let total = response.content_length().unwrap_or(0);
    let unpacking = dir.with_file_name(format!("rclone-{}", crate::nonce()));
    let kept = |e: std::io::Error| format!("Couldn't save rclone: {e}");
    tokio::fs::create_dir_all(&unpacking).await.map_err(kept)?;
    let zip = unpacking.join("rclone.zip");
    let result = async {
        let (mut file, mut sum, mut done) = (tokio::fs::File::create(&zip).await.map_err(kept)?, Sha256::new(), 0);
        while let Some(chunk) = response.chunk().await.map_err(failed)? {
            sum.update(&chunk);
            file.write_all(&chunk).await.map_err(kept)?;
            done += chunk.len() as u64;
            progress(done, total);
        }
        file.flush().await.map_err(kept)?;
        drop(file);
        if sum.finalize().iter().map(|b| format!("{b:02x}")).collect::<String>() != hash {
            return Err("The rclone download didn't match its checksum, so Waffle threw it away. Try again.".to_owned());
        }
        let (from, to, place) = (zip.clone(), unpacking.clone(), dir.clone());
        tokio::task::spawn_blocking(move || put_in_place(&from, &to, &name, &place)).await.map_err(|e| e.to_string())?
    }
    .await;
    tokio::fs::remove_dir_all(&unpacking).await.ok();
    result
}

fn put_in_place(zip: &Path, unpacking: &Path, name: &str, dir: &Path) -> Result<(), String> {
    // Both systems' own bsdtar reads zips; by full path, as a GNU tar earlier on PATH can't.
    let tar = match std::env::var_os("SystemRoot").filter(|_| cfg!(windows)) {
        Some(root) => PathBuf::from(root).join("System32\\tar.exe"),
        None => PathBuf::from("/usr/bin/tar"),
    };
    let status = quiet(&mut Command::new(tar)).arg("-xf").arg(zip).arg("-C").arg(unpacking).status().map_err(|e| format!("Couldn't unpack rclone: {e}"))?;
    if !status.success() {
        return Err("Couldn't unpack rclone.".into());
    }
    std::fs::create_dir_all(dir).map_err(|e| format!("Couldn't save rclone: {e}"))?;
    std::fs::rename(unpacking.join(name).join(PROGRAM), dir.join(PROGRAM)).map_err(|e| format!("Couldn't save rclone: {e}"))
}

// Keeps a console from flashing up on Windows.
fn quiet(command: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::os::windows::process::CommandExt::creation_flags(command, CREATE_NO_WINDOW);
    }
    command
}

/// rclone ready for its arguments, seeing none of the person's own rclone settings and never asking on a terminal.
pub fn command() -> Result<Command, String> {
    let mut command = Command::new(program().ok_or("rclone is missing. Set up your cloud storage again in Settings.")?);
    for (name, _) in std::env::vars_os().filter(|(name, _)| name.to_string_lossy().starts_with("RCLONE_")) {
        command.env_remove(name);
    }
    quiet(&mut command).arg("--ask-password=false").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    Ok(command)
}

// Stops the program when whoever waits for it is gone: a cancelled upload, a closed dialog.
struct Running(Arc<Mutex<Child>>);

impl Drop for Running {
    fn drop(&mut self) {
        if let Ok(mut child) = self.0.lock() {
            child.kill().ok();
        }
    }
}

/// Runs `command` to its end and gives back what it printed, or why it failed; `sent` follows the bytes uploaded.
/// Dropping the future stops the program.
pub async fn run(mut command: Command, sent: Option<Arc<AtomicU64>>) -> Result<String, Failed> {
    if sent.is_some() {
        command.args(STATS);
    }
    let mut child = command.spawn().map_err(|e| format!("Couldn't start rclone: {e}"))?;
    let (Some(mut out), Some(err)) = (child.stdout.take(), child.stderr.take()) else { return Err("Couldn't read from rclone.".into()) };
    let running = Running(Arc::new(Mutex::new(child)));
    let (child, (tx, rx)) = (running.0.clone(), oneshot::channel());
    std::thread::spawn(move || {
        let mut log = std::collections::VecDeque::new();
        for line in BufReader::new(err).split(b'\n').map_while(Result::ok) {
            let line = String::from_utf8_lossy(&line).into_owned();
            match (bytes_sent(&line), &sent) {
                (Some(bytes), Some(sent)) => _ = sent.fetch_max(bytes, Ordering::Relaxed),
                (Some(_), None) => {}
                (None, _) => {
                    log.push_back(line);
                    if log.len() > LOG_KEPT {
                        log.pop_front();
                    }
                }
            }
        }
        // What rclone prints here is a link at most, far less than a pipe holds, so it can wait for the log's end.
        let mut said = String::new();
        out.read_to_string(&mut said).ok();
        let ok = child.lock().ok().and_then(|mut child| child.wait().ok()).is_some_and(|status| status.success());
        tx.send(if ok { Ok(said) } else { Err(reason(log.make_contiguous())) }).ok();
    });
    let result = rx.await.unwrap_or_else(|_| Err("rclone stopped before it was done.".into()));
    drop(running);
    result
}

fn bytes_sent(line: &str) -> Option<u64> {
    serde_json::from_str::<serde_json::Value>(line).ok()?["stats"]["bytes"].as_u64()
}

// What went wrong, in words someone can act on; rclone's own last line for anything not known here.
fn reason(log: &[String]) -> Failed {
    const KNOWN: [(&[&str], Why, &str); 12] = [
        (&["SignatureDoesNotMatch"], Why::Refused, "The secret access key doesn't match the access key ID."),
        (&["InvalidAccessKeyId", "InvalidAccessKey"], Why::Refused, "That access key ID doesn't exist there."),
        (&["AuthorizationHeaderMalformed", "IllegalLocationConstraint", "PermanentRedirect"], Why::Refused, "The bucket is in another region. Fill in its region."),
        (&["NoSuchBucket"], Why::Refused, "There's no bucket with that name there."),
        (&["directory not found", "object not found"], Why::Missing, "There's no bucket with that name there."),
        (&["access_denied", "Error: Auth Error"], Why::Other, "The sign-in was cancelled in the browser."),
        (&["AccessDenied"], Why::Refused, "That key isn't allowed to upload to this bucket."),
        // S3 gives no reason to a request that only asks about a file, so this covers a wrong key too.
        (&["StatusCode: 403"], Why::Refused, "Your storage turned these keys down. Check both, and that they may upload to this bucket."),
        (&["storageQuotaExceeded", "quotaLimitReached", "QuotaExceeded", "over quota"], Why::Full, "Your storage is full."),
        (&["Quota exceeded for", "ateLimitExceeded", "activityLimitReached", "TooManyRequests"], Why::Busy, "Your storage is too busy right now. Wait a few minutes and try again."),
        (&["invalid_grant", "couldn't fetch token", "token expired", "empty token", "InvalidAuthenticationToken", "Invalid Credentials", "Invalid 'access_token'", "Log in required"], Why::SignedOut, "Your sign-in to this storage ran out. Sign in again in Settings."),
        (&["no such host", "connection refused", "dial tcp", "i/o timeout"], Why::Unreachable, "Couldn't reach your storage. Check the address and your connection."),
    ];
    if log.iter().any(|line| line.contains("address already in use")) {
        return "Another sign-in is still waiting. Close it and try again.".into();
    }
    if let Some((_, why, said)) = KNOWN.iter().find(|(marks, ..)| log.iter().any(|line| marks.iter().any(|mark| line.contains(mark)))) {
        return Failed { why: *why, said: (*said).into() };
    }
    let last = log.iter().rev().map(|line| message(line)).find(|line| !line.is_empty());
    last.map_or_else(|| "rclone failed without saying why.".into(), |line| line.chars().take(LONGEST_REASON).collect::<String>().into())
}

// A log line's words: its `msg` in the JSON log, else the line without its date and level.
fn message(line: &str) -> String {
    let json = serde_json::from_str::<serde_json::Value>(line).ok().and_then(|v| v["msg"].as_str().map(str::to_owned));
    let words = json.unwrap_or_else(|| line.split_once(": ").filter(|(lead, _)| lead.ends_with("NOTICE") || lead.ends_with("ERROR ")).map_or(line, |(_, words)| words).to_owned());
    words.trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stats_lines_carry_the_bytes_and_others_dont() {
        assert_eq!(bytes_sent(r#"{"level":"notice","msg":"x","stats":{"bytes":10547200,"totalBytes":60000000}}"#), Some(10_547_200));
        assert_eq!(bytes_sent(r#"{"level":"error","msg":"no"}"#), None);
        assert_eq!(bytes_sent("2026/12/27 05:12:38 ERROR : no"), None);
    }

    #[test]
    fn failures_are_said_in_plain_words() {
        let failed = |line: &str| reason(&[line.to_owned()]);
        let said = |line: &str| failed(line).said;
        assert!(said("api error SignatureDoesNotMatch: The request signature").starts_with("The secret access key"));
        assert!(said("https response error StatusCode: 403, api error AccessDenied").contains("isn't allowed"));
        assert!(said("HeadObject, https response error StatusCode: 403, api error Forbidden: Forbidden").contains("Check both"));
        assert!(said("ERROR : error listing: directory not found").contains("no bucket"));
        assert_eq!(said("2026/12/27 05:12:38 NOTICE: Something new"), "Something new");
        assert_eq!(said(r#"{"level":"error","msg":"Odd thing"}"#), "Odd thing");
        assert_eq!(reason(&[]).said, "rclone failed without saying why.");
    }

    #[test]
    fn every_service_s_refusals_are_told_apart() {
        let why = |line: &str| reason(&[line.to_owned()]).why;
        assert_eq!(why("googleapi: Error 403: Quota exceeded for quota metric 'Queries', rateLimitExceeded"), Why::Busy);
        assert_eq!(why("googleapi: Error 403: The user's Drive storage quota has been exceeded., storageQuotaExceeded"), Why::Full);
        assert_eq!(why("quotaLimitReached: Insufficient Space Available"), Why::Full);
        assert_eq!(why("pcloud error: User is over quota. (2008)"), Why::Full);
        assert_eq!(why("about call failed: pcloud error: Invalid 'access_token' provided. (2094)"), Why::SignedOut);
        assert_eq!(why("failed to get root: InvalidAuthenticationToken: Protocol 'Bearer' failed to validate"), Why::SignedOut);
        assert_eq!(why("googleapi: Error 401: Reason: authError, Message: Invalid Credentials"), Why::SignedOut);
        assert_eq!(why("dial tcp: lookup nowhere: no such host"), Why::Unreachable);
    }

    #[cfg(unix)]
    #[test]
    fn dropping_a_run_stops_the_program() {
        let mut sleep = Command::new("/bin/sleep");
        sleep.arg("30").stdout(Stdio::piped()).stderr(Stdio::piped());
        let began = std::time::Instant::now();
        let mut run = Box::pin(run(sleep, None));
        assert!(futures::FutureExt::now_or_never(&mut run).is_none());
        drop(run);
        assert!(began.elapsed() < std::time::Duration::from_secs(5));
    }
}
