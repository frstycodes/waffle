//! A linked storage: which one, how to reach it, and sending it a file for a link.
//!
//! What isn't secret sits in settings.json per account (kept.rs). The secret is kept where sign-ins are: an S3
//! storage's secret key, or the password of the encrypted file rclone keeps any other sign-in in.
use std::{
    path::PathBuf,
    process::Command,
    sync::{Arc, atomic::AtomicU64},
    time::Duration,
};

use base64::{Engine, prelude::BASE64_URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize};

use super::{Bucket, rclone::{self, Failed, Why}};
use crate::{auth, discord};

// The storage's name in rclone's settings.
pub(super) const REMOTE: &str = "waffle";
const PIECES: u64 = 16;
// Microsoft takes pieces in steps of 320 KiB.
const ONEDRIVE_PIECE: u64 = (4 * 320) << 10;
// The longest S3 lets a signed link work.
const SIGNED_FOR: Duration = Duration::from_secs(7 * 24 * 60 * 60);
// TODO: Waffle's own Google sign-in (client ID and secret), from a Google Cloud project. Without one, sign-ins go
// through rclone's shared one, which Google Drive stops accepting during 2026.
const GOOGLE_CLIENT: Option<(&str, &str)> = None;
// Someone is watching the check, so a wrong S3 address fails soon. Google and Microsoft turn requests away when
// they're busy, so sign-ins keep rclone's own patience, as every upload does.
const CHECK_PATIENCE: [&str; 6] = ["--retries", "1", "--low-level-retries", "1", "--contimeout", "8s"];
const LOST: &str = "Your sign-in to this storage is gone. Sign in again in Settings.";
const CHECK_NAME: &str = "waffle-check.txt";
const CHECK_TEXT: &str = "Waffle put this here to check that your storage works. It's safe to delete.";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Provider {
    GoogleDrive,
    OneDrive,
    PCloud,
    S3,
}

impl Provider {
    pub const ALL: [Provider; 4] = [Provider::GoogleDrive, Provider::OneDrive, Provider::PCloud, Provider::S3];

    pub fn label(self) -> &'static str {
        match self {
            Provider::GoogleDrive => "Google Drive",
            Provider::OneDrive => "OneDrive",
            Provider::PCloud => "pCloud",
            Provider::S3 => "S3 storage",
        }
    }

    /// Who runs it, and signs you in. A bucket is anyone's.
    pub fn company(self) -> &'static str {
        match self {
            Provider::GoogleDrive => "Google",
            Provider::OneDrive => "Microsoft",
            Provider::PCloud => "pCloud",
            Provider::S3 => "Your storage",
        }
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum Linked {
    // `config` names the file its sign-in is kept in, in the account's folder.
    GoogleDrive { config: String },
    OneDrive { config: String },
    PCloud { config: String },
    S3(Bucket),
}

impl Linked {
    pub fn provider(&self) -> Provider {
        match self {
            Linked::GoogleDrive { .. } => Provider::GoogleDrive,
            Linked::OneDrive { .. } => Provider::OneDrive,
            Linked::PCloud { .. } => Provider::PCloud,
            Linked::S3(_) => Provider::S3,
        }
    }

    fn config(&self) -> Option<&str> {
        match self {
            Linked::GoogleDrive { config } | Linked::OneDrive { config } | Linked::PCloud { config } => Some(config),
            Linked::S3(_) => None,
        }
    }
}

/// The name a storage's secret is kept under, beside its account's sign-in.
pub fn secret_name(account: &str, id: &str) -> String {
    format!("{}{account}-{id}", auth::CLOUD)
}

fn config_path(account: &str, config: &str) -> Option<PathBuf> {
    Some(crate::store::account_dir(account)?.join("cloud").join(config))
}

/// Forgets a linked storage's secret and sign-in file. What was uploaded stays there.
pub fn forget(account: &str, id: &str, linked: &Linked) {
    auth::forget_token(&secret_name(account, id));
    discard_sign_in(account, linked);
}

/// Deletes the file a sign-in is kept in, once another took its place.
pub fn discard_sign_in(account: &str, linked: &Linked) {
    if let Some(path) = linked.config().and_then(|config| config_path(account, config)) {
        std::fs::remove_file(path).ok();
    }
}

/// A file's link, and when it stops working (Unix seconds) if it does.
#[derive(Clone, Debug, PartialEq)]
pub struct Shared {
    pub url: String,
    pub until: Option<i64>,
}

/// A file that arrived: where it is in the storage, and its link.
#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    pub path: String,
    pub shared: Shared,
}

/// A linked storage with its secret in hand.
pub struct Storage {
    account: String,
    pub(super) linked: Linked,
    secret: String,
    // A sign-in nobody kept yet, whose file goes with it.
    unkept: bool,
}

impl Drop for Storage {
    fn drop(&mut self) {
        if self.unkept {
            discard_sign_in(&self.account, &self.linked);
        }
    }
}

impl Storage {
    pub fn new(account: String, linked: Linked, secret: String) -> Self {
        Self { account, linked, secret, unkept: false }
    }

    /// Reads the secret from where sign-ins are kept. Blocking.
    pub fn open(account: String, id: &str, linked: Linked) -> Result<Self, Failed> {
        let secret = auth::stored_token(&secret_name(&account, id)).map_err(|_| "Couldn't read your storage's key. Unlock your keychain and try again.")?;
        let lost = || Failed { why: Why::SignedOut, said: LOST.into() };
        Ok(Self { secret: secret.ok_or_else(lost)?, account, linked, unkept: false })
    }

    /// Saves the secret under the storage's id. Blocking; false when the keychain wouldn't take it.
    pub fn save(&self, id: &str) -> bool {
        let name = secret_name(&self.account, id);
        auth::store_token(&name, &self.secret);
        auth::stored_token(&name).is_ok_and(|kept| kept.as_deref() == Some(&self.secret))
    }

    /// Signs in to anything but a bucket in the browser, and resolves once that's done there. The sign-in is
    /// encrypted from the start: rclone's settings file gets its password while it's still empty.
    pub async fn sign_in(account: String, provider: Provider) -> Result<Self, Failed> {
        let secret: String = random_hex();
        let config = format!("{}.conf", crate::nonce());
        let (kind, linked) = match provider {
            Provider::GoogleDrive => ("drive", Linked::GoogleDrive { config }),
            Provider::OneDrive => ("onedrive", Linked::OneDrive { config }),
            Provider::PCloud => ("pcloud", Linked::PCloud { config }),
            Provider::S3 => return Err("S3 storage has no sign-in.".into()),
        };
        let storage = Self { account, linked, secret, unkept: true };
        storage.fill(kind).await?;
        Ok(storage)
    }

    async fn fill(&self, kind: &str) -> Result<(), Failed> {
        let path = self.linked.config().and_then(|config| config_path(&self.account, config)).ok_or("Waffle has nowhere to keep this sign-in.")?;
        let kept = |e: std::io::Error| format!("Couldn't save the sign-in: {e}");
        std::fs::create_dir_all(path.parent().unwrap_or(&path)).map_err(kept)?;
        std::fs::write(&path, "").map_err(kept)?;
        let mut lock = self.rclone()?;
        // The password comes from the variable `rclone` already carries, never from a command line others can see.
        let echo = if cfg!(windows) { "cmd /c echo %RCLONE_CONFIG_PASS%" } else { "printenv RCLONE_CONFIG_PASS" };
        lock.args(["config", "encryption", "set", "--password-command", echo]);
        rclone::run(lock, None).await?;
        if !std::fs::read_to_string(&path).map_err(kept)?.contains("RCLONE_ENCRYPT") {
            return Err("Couldn't encrypt the sign-in, so Waffle didn't start it.".into());
        }
        let mut create = self.rclone()?;
        create.args(["config", "create", REMOTE, kind, "--no-output"]);
        if kind == "drive" {
            create.arg("scope=drive.file");
            match GOOGLE_CLIENT {
                Some((id, secret)) => create.arg(format!("client_id={id}")).arg(format!("client_secret={secret}")),
                None => create.arg("config_shared_client_id=true"),
            };
        }
        rclone::run(create, None).await.map(|_| ())
    }

    /// It's linked now: its sign-in stays.
    pub fn keep(&mut self) {
        self.unkept = false;
    }

    pub(super) fn rclone(&self) -> Result<Command, Failed> {
        let mut command = rclone::command()?;
        match &self.linked {
            Linked::GoogleDrive { config } | Linked::OneDrive { config } | Linked::PCloud { config } => {
                let path = config_path(&self.account, config).ok_or(LOST)?;
                command.arg("--config").arg(path).env("RCLONE_CONFIG_PASS", &self.secret);
            }
            Linked::S3(bucket) => {
                // Settings only this run sees, and no file at all.
                command.args(["--config", ""]);
                let set = [("TYPE", "s3"), ("PROVIDER", bucket.provider()), ("ACCESS_KEY_ID", &bucket.access_key), ("SECRET_ACCESS_KEY", &self.secret), ("ENDPOINT", &bucket.endpoint), ("REGION", &bucket.region), ("NO_CHECK_BUCKET", "true"), ("CHUNK_SIZE", "16Mi")];
                command.envs(set.map(|(name, value)| (format!("RCLONE_CONFIG_{}_{name}", REMOTE.to_uppercase()), value)));
            }
        }
        Ok(command)
    }

    fn at(&self, path: &str) -> String {
        match &self.linked {
            Linked::S3(bucket) => format!("{REMOTE}:{}/{path}", bucket.name),
            _ => format!("{REMOTE}:{path}"),
        }
    }

    /// Uploads `file` into a folder of its own, so no name ever replaces another file and nobody can guess the
    /// address, and makes its link.
    pub async fn send(&self, file: &discord::Upload) -> Result<Placed, Failed> {
        let path = self.path_for(&file.name);
        self.copy(&file.path, &path, file.sent.clone(), &[]).await?;
        match self.link(&path).await {
            Ok(shared) => Ok(Placed { path, shared }),
            Err(why) => {
                self.delete(&path).await.ok();
                Err(why)
            }
        }
    }

    /// Deletes a file Waffle put there, and the folder made for it. One that's gone already is fine.
    pub async fn delete(&self, path: &str) -> Result<(), Failed> {
        self.remove(path, &[]).await
    }

    async fn remove(&self, path: &str, patience: &[&str]) -> Result<(), Failed> {
        let run = |verb: &str, what: &str| {
            let mut tidy = self.rclone()?;
            tidy.args([verb, &self.at(what)]).args(patience);
            if matches!(self.linked, Linked::GoogleDrive { .. }) {
                // Its link still opens a file in the trash, which takes up room too.
                tidy.arg("--drive-use-trash=false");
            }
            Ok::<_, Failed>(rclone::run(tidy, None))
        };
        match run("deletefile", path)?.await {
            Err(failed) if failed.why != Why::Missing => return Err(failed),
            _ => {}
        }
        if let Some((folder, _)) = path.rsplit_once('/') {
            run("rmdir", folder)?.await.ok();
        }
        Ok(())
    }

    fn path_for(&self, name: &str) -> String {
        let root = if matches!(self.linked, Linked::S3(_)) { "waffle" } else { "Waffle" };
        format!("{root}/{}/{}", random_hex(), file_name(name))
    }

    async fn copy(&self, from: &std::path::Path, path: &str, sent: Arc<AtomicU64>, flags: &[&str]) -> Result<(), Failed> {
        let mut copy = self.rclone()?;
        copy.arg("copyto").arg(from).arg(self.at(path)).args(flags);
        let size = std::fs::metadata(from).map_or(0, |file| file.len());
        match self.linked {
            Linked::GoogleDrive { .. } => _ = copy.arg("--drive-chunk-size").arg(piece(size, 1 << 20, 64 << 20).to_string() + "B"),
            Linked::OneDrive { .. } => _ = copy.arg("--onedrive-chunk-size").arg(piece(size, ONEDRIVE_PIECE, 8 * ONEDRIVE_PIECE).to_string() + "B"),
            Linked::PCloud { .. } | Linked::S3(_) => {}
        }
        rclone::run(copy, Some(sent)).await.map(|_| ())
    }

    /// Makes a link to a file already there.
    pub async fn link(&self, path: &str) -> Result<Shared, Failed> {
        if let Linked::S3(bucket) = &self.linked
            && let Some(url) = bucket.public_link(path)
        {
            return Ok(Shared { url, until: None });
        }
        let signed = matches!(self.linked, Linked::S3(_));
        let mut link = self.rclone()?;
        link.arg("link").arg(self.at(path));
        if signed {
            link.arg("--expire").arg(format!("{}s", SIGNED_FOR.as_secs()));
        }
        let until = signed.then(|| chrono::Utc::now().timestamp() + SIGNED_FOR.as_secs() as i64);
        let said = rclone::run(link, None).await?;
        let url = said.lines().rev().map(str::trim).find(|line| line.starts_with("http")).ok_or("Your storage didn't give a link for the file.")?;
        Ok(Shared { url: shared_page(url).unwrap_or_else(|| url.to_owned()), until })
    }

    /// Sends a small file the whole way, opens an S3 link as anyone would, and deletes the file again.
    pub async fn check(&self) -> Result<(), Failed> {
        let from = crate::attachments::save_text(CHECK_NAME, CHECK_TEXT)?;
        let path = self.path_for(CHECK_NAME);
        let patience: &[&str] = if matches!(self.linked, Linked::S3(_)) { &CHECK_PATIENCE } else { &[] };
        let sent = self.copy(&from, &path, Arc::default(), patience).await;
        crate::attachments::discard(&from);
        sent?;
        let result = self.check_link(&path).await;
        // Best effort: a key that may only add files leaves this one behind.
        self.remove(&path, &CHECK_PATIENCE).await.ok();
        result
    }

    async fn check_link(&self, path: &str) -> Result<(), Failed> {
        let shared = self.link(path).await?;
        let Linked::S3(bucket) = &self.linked else { return Ok(()) };
        let opened = discord::runtime().spawn(async move { reqwest::get(shared.url).await?.error_for_status()?.text().await }).await;
        match opened {
            Ok(Ok(text)) if text == CHECK_TEXT => Ok(()),
            _ if bucket.public.is_some() => Err("The upload worked, but the file didn't open at the public address. Check that it's this bucket's, and that the bucket is public.".into()),
            _ => Err("The upload worked, but its link didn't open.".into()),
        }
    }
}

// How much goes up at a time: rclone counts a piece as sent once it's read, so a file has to be a good few of them for
// its progress to move, while big ones make a big file faster.
fn piece(size: u64, least: u64, most: u64) -> u64 {
    let mut piece = least;
    while piece < most && piece * 2 * PIECES <= size {
        piece *= 2;
    }
    piece
}

/// The page OneDrive shares a file by. rclone turns it into an address that Microsoft now asks everyone to sign in for.
pub fn shared_page(url: &str) -> Option<String> {
    let encoded = url.strip_prefix("https://api.onedrive.com/v1.0/shares/u!")?.split('/').next()?;
    let page = String::from_utf8(BASE64_URL_SAFE_NO_PAD.decode(encoded).ok()?).ok()?;
    page.starts_with("https://").then_some(page)
}

fn random_hex() -> String {
    rand::random::<[u8; 16]>().iter().map(|b| format!("{b:02x}")).collect()
}

// A name every storage takes: no slashes, and none of what Windows and OneDrive refuse.
fn file_name(name: &str) -> String {
    let clean: String = name.chars().map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { '_' } else { c }).collect();
    match clean.trim().trim_end_matches('.') {
        "" => "file".into(),
        clean => clean.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_goes_up_in_enough_pieces_to_show_progress() {
        let google = |mb: u64| piece(mb << 20, 1 << 20, 64 << 20) >> 20;
        assert_eq!([1, 35, 200, 1024, 9000].map(google), [1, 2, 8, 64, 64]);
        assert_eq!(piece(9 << 30, ONEDRIVE_PIECE, 8 * ONEDRIVE_PIECE), 10 << 20);
    }

    #[test]
    fn a_onedrive_link_is_the_page_it_is_shared_by() {
        let page = "https://1drv.ms/u/c/0123/AbC-d_e";
        let direct = format!("https://api.onedrive.com/v1.0/shares/u!{}/root/content", BASE64_URL_SAFE_NO_PAD.encode(page));
        assert_eq!(shared_page(&direct).as_deref(), Some(page));
        assert_eq!(shared_page(page), None);
    }

    #[test]
    fn names_every_storage_takes() {
        assert_eq!(file_name("a/b:c?.zip"), "a_b_c_.zip");
        assert_eq!(file_name("..."), "file");
        assert_eq!(file_name("été 🧇.mp4"), "été 🧇.mp4");
    }

    // Run by hand, as it downloads rclone (into a throwaway HOME) and serves a bucket from this computer:
    //     HOME=$(mktemp -d) cargo test --bin waffle s3_end_to_end -- --ignored --nocapture
    #[cfg(unix)]
    #[test]
    #[ignore = "downloads rclone and starts a local S3 server"]
    fn s3_end_to_end() {
        assert!(std::env::var("HOME").is_ok_and(|home| home.contains("tmp") || home.contains("/var/folders/")), "run it with a throwaway HOME");
        let seen = Arc::new(AtomicU64::new(0));
        let tally = seen.clone();
        discord::runtime().block_on(rclone::install(move |done, _| tally.store(done, std::sync::atomic::Ordering::Relaxed))).unwrap();
        assert!(seen.load(std::sync::atomic::Ordering::Relaxed) > 20_000_000);
        let root = std::env::temp_dir().join(format!("waffle-s3-{}", random_hex()));
        std::fs::create_dir_all(root.join("clips")).unwrap();
        struct Server(std::process::Child);
        impl Drop for Server {
            fn drop(&mut self) {
                self.0.kill().ok();
            }
        }
        let mut serve = rclone::command().unwrap();
        serve.args(["--config", "", "serve", "s3", "--auth-key", "AKTEST,SKTEST", "--addr", "127.0.0.1:18998"]).arg(&root).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
        let _server = Server(serve.spawn().unwrap());
        std::thread::sleep(Duration::from_secs(2));

        let wait = futures::executor::block_on::<futures::future::BoxFuture<Result<Placed, Failed>>>;
        let storage = |bucket: &str, key: &str, secret: &str| Storage::new("1".into(), Linked::S3(Bucket::from_typed("http://127.0.0.1:18998", bucket, "", key, "").unwrap()), secret.into());
        let good = storage("clips", "AKTEST", "SKTEST");
        futures::executor::block_on(good.check()).unwrap();
        assert!(std::fs::read_dir(root.join("clips")).unwrap().flatten().all(|e| walk(&e.path()) == 0), "the check cleans up after itself");
        assert!(futures::executor::block_on(storage("clips", "AKTEST", "wrong").check()).unwrap_err().said.contains("Check both"));
        assert!(futures::executor::block_on(storage("nowhere", "AKTEST", "SKTEST").check()).unwrap_err().said.contains("no bucket"));

        let began = std::time::Instant::now();
        let nobody = Storage::new("1".into(), Linked::S3(Bucket::from_typed("http://10.255.255.1", "clips", "", "AKTEST", "").unwrap()), "SKTEST".into());
        assert!(futures::executor::block_on(nobody.check()).unwrap_err().said.contains("Couldn't reach"));
        println!("an address that never answers took {:?}", began.elapsed());

        // A bucket open to anyone, as an R2 public address is.
        let mut open = rclone::command().unwrap();
        open.args(["--config", "", "serve", "http", "--addr", "127.0.0.1:18996"]).arg(root.join("clips")).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
        let _open = Server(open.spawn().unwrap());
        std::thread::sleep(Duration::from_secs(2));
        let public = |at: &str| Storage::new("1".into(), Linked::S3(Bucket::from_typed("http://127.0.0.1:18998", "clips", "", "AKTEST", at).unwrap()), "SKTEST".into());
        futures::executor::block_on(public("http://127.0.0.1:18996").check()).unwrap();
        assert!(futures::executor::block_on(public("http://127.0.0.1:18996/elsewhere").check()).unwrap_err().said.contains("public address"));

        let bytes: Vec<u8> = (0..45_000_000u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8).collect();
        let path = root.join("big one (final).zip");
        std::fs::write(&path, &bytes).unwrap();
        let sent = Arc::new(AtomicU64::new(0));
        let file = discord::Upload { path, name: "big one (final).zip".into(), size: bytes.len() as u64, description: None, spoiler: false, sent: sent.clone() };
        let Placed { path: at, shared } = wait(Box::pin(good.send(&file))).unwrap();
        assert_eq!(sent.load(std::sync::atomic::Ordering::Relaxed), file.size, "progress reaches the end");
        assert!(shared.until.is_some());
        let got = discord::runtime().block_on(async { reqwest::get(&shared.url).await.unwrap().bytes().await.unwrap() });
        assert!(got[..] == bytes[..], "what comes back is what went up");
        assert!(wait(Box::pin(storage("clips", "AKTEST", "wrong").send(&file))).unwrap_err().why == Why::Refused);
        let again = futures::executor::block_on(good.link(&at)).unwrap();
        assert!(discord::runtime().block_on(async { reqwest::get(&again.url).await.unwrap().status().is_success() }), "a new link opens the same file");
        futures::executor::block_on(good.delete(&at)).unwrap();
        futures::executor::block_on(good.delete(&at)).unwrap();
        assert!(std::fs::read_dir(root.join("clips")).unwrap().flatten().all(|e| walk(&e.path()) == 0), "a deleted file is gone, twice over");
        assert!(!discord::runtime().block_on(async { reqwest::get(&again.url).await.unwrap().status().is_success() }), "and so is its link");
        std::fs::remove_dir_all(&root).ok();
    }

    // Run by hand after the one above, in the same HOME and with an `open` earlier on PATH that writes the address it's
    // given to $WAFFLE_OPENED, so no browser opens:
    //     cargo test --bin waffle sign_in_reaches_the_browser -- --ignored --nocapture
    #[cfg(unix)]
    #[test]
    #[ignore = "runs rclone and needs a stand-in for the browser"]
    fn sign_in_reaches_the_browser() {
        let opened = PathBuf::from(std::env::var("WAFFLE_OPENED").unwrap());
        assert!(rclone::program().is_some(), "run s3_end_to_end first, in the same HOME");
        for provider in [Provider::GoogleDrive, Provider::OneDrive, Provider::PCloud] {
            std::fs::remove_file(&opened).ok();
            let mut signing = Box::pin(Storage::sign_in("1".into(), provider));
            let began = std::time::Instant::now();
            while !opened.is_file() {
                if let Some(ended) = futures::FutureExt::now_or_never(&mut signing) {
                    panic!("{provider:?} ended early: {:?}", ended.err());
                }
                assert!(began.elapsed() < Duration::from_secs(40), "{provider:?} never opened the browser");
                std::thread::sleep(Duration::from_millis(100));
            }
            let url = std::fs::read_to_string(&opened).unwrap();
            assert!(url.contains("127.0.0.1:53682/auth"), "{url}");
            let folder = crate::store::account_dir("1").unwrap().join("cloud");
            let files: Vec<_> = std::fs::read_dir(&folder).unwrap().flatten().collect();
            assert_eq!(files.len(), 1);
            assert!(std::fs::read_to_string(files[0].path()).unwrap().contains("RCLONE_ENCRYPT"), "never in plain text");
            // Cancel: rclone stops, so the next sign-in finds its port free, and nothing stays behind.
            drop(signing);
            assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 0);
        }
    }

    #[cfg(unix)]
    fn walk(path: &std::path::Path) -> usize {
        std::fs::read_dir(path).map_or(1, |dir| dir.flatten().map(|e| walk(&e.path())).sum())
    }
}
