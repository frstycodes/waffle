// Where Waffle P2P keeps things: this install's key, and the cache. Every file in the cache is ciphertext: the
// sender's encrypted copy, downloads in progress and done, and pieces held to help share. Each file is
// `<id>.bin`, its piece list `<id>.hashes`, and `<id>.json` saying what it is.
use std::path::{Path, PathBuf};

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use iroh::SecretKey;
use serde::{Deserialize, Serialize};

use super::{
    cache,
    manifest::Manifest,
    transfer::{Own, Place},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Role {
    Sending,
    Receiving,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Record {
    pub manifest: Manifest,
    pub role: Role,
    pub last_used: u64,
    // Where the decrypted file was saved once complete.
    pub saved_to: Option<PathBuf>,
    // Fetched only to share on (Contribute): nothing goes to Downloads when it completes.
    #[serde(default)]
    pub share_only: bool,
    // Every piece is here: a restart skips re-hashing it.
    #[serde(default)]
    pub complete: bool,
    // Your own share's endpoint key; None for downloads and for shares from before each had its own.
    #[serde(default)]
    pub secret: Option<[u8; 32]>,
    // The channel it was posted in: empty for records from before this was kept.
    #[serde(default)]
    pub channel: String,
    #[serde(default)]
    pub place: Place,
    #[serde(default)]
    pub own: Own,
    // Your own share, stopped: it stays stopped across a restart until Share Again.
    #[serde(default)]
    pub stopped: bool,
    // A download you cancelled: auto-download leaves it alone.
    #[serde(default)]
    pub declined: bool,
    // Whose account fetched it; empty for records from before this was kept.
    #[serde(default)]
    pub account: String,
}

impl Record {
    /// Whether it still says something once its encrypted copy goes: your own share, a saved file, a refusal.
    pub fn outlives_copy(&self) -> bool {
        self.role == Role::Sending || self.saved_to.is_some() || self.declined
    }
}

pub fn dir() -> Option<PathBuf> {
    crate::store::data_dir().map(|d| d.join("p2p"))
}

/// This install's key, made on first use. Kept across launches so links posted earlier still reach this sender.
pub fn identity() -> anyhow::Result<SecretKey> {
    let dir = dir().ok_or_else(|| anyhow::anyhow!("no data folder"))?;
    let path = dir.join("identity");
    if let Ok(bytes) = std::fs::read(&path)
        && let Ok(bytes) = <[u8; 32]>::try_from(bytes.as_slice())
    {
        return Ok(SecretKey::from_bytes(&bytes));
    }
    std::fs::create_dir_all(&dir)?;
    let key = SecretKey::generate();
    write_private(&path, &key.to_bytes())?;
    Ok(key)
}

pub fn id(root: &[u8; 32]) -> String {
    URL_SAFE_NO_PAD.encode(root)
}

pub fn store(root: &[u8; 32]) -> Option<PathBuf> {
    Some(dir()?.join(format!("{}.bin", id(root))))
}

pub fn save(record: &Record) {
    let Some(path) = store(&record.manifest.root).map(|p| p.with_extension("json")) else { return };
    if let Ok(json) = serde_json::to_vec(record) {
        let _ = write_private(&path, &json);
    }
}

// Writes a file only this user can read: records hold a file's key, and a share's endpoint key.
fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut options = std::fs::File::options();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)?.write_all(bytes)
}

pub fn records() -> Vec<Record> {
    let Some(Ok(entries)) = dir().map(std::fs::read_dir) else { return Vec::new() };
    entries
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .filter_map(|e| serde_json::from_slice(&std::fs::read(e.path()).ok()?).ok())
        .collect()
}

/// Every record, and whether its encrypted copy is still on disk.
pub fn records_cached() -> Vec<(Record, bool)> {
    records().into_iter().map(|r| {
        let cached = store(&r.manifest.root).is_some_and(|p| p.exists());
        (r, cached)
    }).collect()
}

/// What the cache holds, for eviction and the settings bar. Your own running shares and the roots in `keep`
/// (downloads in progress) are never evicted: dropping your own would silently kill its link.
pub fn usage(keep: &[[u8; 32]]) -> Vec<cache::Entry> {
    records()
        .into_iter()
        .filter_map(|r| {
            let bin = store(&r.manifest.root)?;
            let bytes = std::fs::metadata(&bin).map(|m| m.len()).unwrap_or(0);
            let kept = (r.role == Role::Sending && !r.stopped) || keep.contains(&r.manifest.root);
            Some(cache::Entry { id: id(&r.manifest.root), bytes, last_used: r.last_used, kept })
        })
        .collect()
}

pub fn remove(id: &str) {
    let Some(dir) = dir() else { return };
    for ext in ["bin", "hashes", "json"] {
        let _ = std::fs::remove_file(dir.join(format!("{id}.{ext}")));
    }
}

/// Drops a file's encrypted copy but keeps its record: your own stopped share can be sealed again from the
/// original, and a saved download still reads as saved.
pub fn drop_copy(id: &str) {
    let Some(dir) = dir() else { return };
    for ext in ["bin", "hashes"] {
        let _ = std::fs::remove_file(dir.join(format!("{id}.{ext}")));
    }
}

const SEALING: &str = "sealing-";

/// Where a file is sealed before its id is known. Both halves are deleted when this drops unless they've been
/// renamed into place, so a share that fails leaves nothing behind.
pub struct Sealing(pub PathBuf);

impl Sealing {
    pub fn new(dir: &Path) -> Self {
        // What an earlier run left goes first. Every caller waits for that, so it never meets a file being sealed.
        sweep_once(dir);
        Self(dir.join(format!("{SEALING}{:x}.bin", rand::random::<u64>())))
    }
}

impl Drop for Sealing {
    fn drop(&mut self) {
        for ext in ["bin", "hashes"] {
            let _ = std::fs::remove_file(self.0.with_extension(ext));
        }
    }
}

/// Deletes the half-sealed files a quit mid-share left in the cache folder, once per run.
pub fn sweep_once(dir: &Path) {
    static SWEPT: std::sync::Once = std::sync::Once::new();
    SWEPT.call_once(|| sweep(dir));
}

fn sweep(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        if entry.file_name().to_str().is_some_and(|n| n.starts_with(SEALING)) && entry.file_type().is_ok_and(|t| t.is_file()) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

pub fn is_full(e: &std::io::Error) -> bool {
    matches!(e.kind(), std::io::ErrorKind::StorageFull | std::io::ErrorKind::QuotaExceeded)
}

/// `e` for the end of a sentence: "Couldn't save it: your disk is full".
pub fn why(e: &anyhow::Error) -> String {
    match e.downcast_ref::<std::io::Error>() {
        Some(io) if is_full(io) => "your disk is full".into(),
        _ => e.to_string(),
    }
}

/// Everything but this install's key.
pub fn clear() {
    let Some(Ok(entries)) = dir().map(std::fs::read_dir) else { return };
    for entry in entries.flatten() {
        if entry.file_name() != "identity" {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Claims a path in Downloads for `name` that doesn't overwrite anything ("clip.mp4", then "clip (1).mp4") by
/// creating it empty, so two saves can't pick the same one.
pub fn reserve_download(name: &str) -> anyhow::Result<PathBuf> {
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from).unwrap_or_default();
    let dir = home.join("Downloads");
    std::fs::create_dir_all(&dir)?;
    reserve(&dir, &safe_name(name))
}

fn reserve(dir: &Path, name: &str) -> anyhow::Result<PathBuf> {
    let path = Path::new(name);
    let (stem, ext) = (path.file_stem().and_then(|s| s.to_str()).unwrap_or("file"), path.extension().and_then(|s| s.to_str()));
    for n in 0..10_000 {
        let numbered = if n == 0 { stem.to_owned() } else { format!("{stem} ({n})") };
        let candidate = dir.join(ext.map_or(numbered.clone(), |ext| format!("{numbered}.{ext}")));
        match std::fs::File::options().write(true).create_new(true).open(&candidate) {
            Ok(_) => return Ok(candidate),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.into()),
        }
    }
    anyhow::bail!("no free name for {name} in Downloads")
}

/// Where a save is written before it's renamed into place.
pub fn part_path(to: &Path) -> PathBuf {
    let mut name = to.file_name().unwrap_or_default().to_os_string();
    name.push(".part");
    to.with_file_name(name)
}

// File systems stop at 255 bytes; this leaves room for " (9999)" and ".part".
const NAME_MAX: usize = 240;
// Anything longer after the last dot is part of the name, not its type.
const EXT_MAX: usize = 32;

// Cuts `name` to NAME_MAX bytes from the end of its stem, so the file keeps its type.
fn shortened(name: &str) -> String {
    if name.len() <= NAME_MAX {
        return name.into();
    }
    let ext = name.rfind('.').map(|at| &name[at..]).filter(|ext| ext.len() <= EXT_MAX).unwrap_or_default();
    let mut end = NAME_MAX - ext.len();
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}{ext}", name[..end].trim_end())
}

// The sender's file name made safe to save under: one path component short enough to save, no characters Windows
// refuses, no bidi controls that make "exe.mp4" read as an mp4, no reserved device name.
fn safe_name(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let cleaned: String = last.chars().map(|c| if c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{200e}' | '\u{200f}') { '_' } else { c }).collect();
    let short = shortened(cleaned.trim_matches(|c: char| c == '.' || c.is_whitespace()));
    let trimmed = short.trim_end_matches('.');
    let stem = trimmed.split('.').next().unwrap_or_default().to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL") || (stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")) && stem.ends_with(|c: char| c.is_ascii_digit()));
    match (trimmed.is_empty(), reserved) {
        (true, _) => "file".into(),
        (false, true) => format!("_{trimmed}"),
        (false, false) => trimmed.into(),
    }
}

/// Marks a saved file as downloaded from the internet, as a browser does, so Gatekeeper and SmartScreen check it
/// before it runs.
pub fn mark_downloaded(path: &Path) {
    #[cfg(target_os = "macos")]
    {
        let flag = format!("0081;{:x};Waffle;", now());
        let _ = std::process::Command::new("xattr").arg("-w").arg("com.apple.quarantine").arg(flag).arg(path).output();
    }
    #[cfg(target_os = "windows")]
    {
        let mut stream = path.as_os_str().to_os_string();
        stream.push(":Zone.Identifier");
        let _ = std::fs::write(stream, "[ZoneTransfer]\r\nZoneId=3\r\n");
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let _ = path;
}

/// Whether a file of this name runs as a program or installer: never fetched without a click.
pub fn is_executable(name: &str) -> bool {
    const RUNS: [&str; 28] = [
        "app", "command", "sh", "pkg", "dmg", "mpkg", "terminal", "workflow", "scpt", "jar", "exe", "msi", "msix", "bat", "cmd", "com", "scr", "ps1", "vbs", "js", "jse", "wsf", "lnk", "dll", "reg", "hta",
        "cpl", "appimage",
    ];
    let ext = Path::new(&safe_name(name)).extension().and_then(|e| e.to_str()).map(str::to_lowercase).unwrap_or_default();
    RUNS.contains(&ext.as_str())
}

pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_saved_file_never_overwrites_another() {
        let dir = std::env::temp_dir().join(format!("waffle-p2p-names-{:x}", rand::random::<u64>()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(reserve(&dir, "clip.mp4").unwrap(), dir.join("clip.mp4"));
        std::fs::write(dir.join("clip (1).mp4"), b"").unwrap();
        assert_eq!(reserve(&dir, "clip.mp4").unwrap(), dir.join("clip (2).mp4"));
        assert_eq!(reserve(&dir, "README").unwrap(), dir.join("README"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_long_name_keeps_its_type_and_leaves_room_to_save() {
        let long = safe_name(&format!("{}.tar.zip", "é".repeat(200)));
        assert!(long.len() <= NAME_MAX && long.ends_with("é.zip"), "{long}");
        let no_ext = safe_name(&format!("a.{}", "b".repeat(400)));
        assert_eq!(no_ext.len(), NAME_MAX);
        assert!(is_executable(&format!("{}.exe", "x".repeat(400))));
        let dir = std::env::temp_dir().join(format!("waffle-p2p-long-{:x}", rand::random::<u64>()));
        std::fs::create_dir_all(&dir).unwrap();
        for _ in 0..2 {
            let to = reserve(&dir, &long).unwrap();
            std::fs::write(part_path(&to), b"").unwrap();
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn only_half_sealed_files_are_swept() {
        let dir = std::env::temp_dir().join(format!("waffle-p2p-sweep-{:x}", rand::random::<u64>()));
        std::fs::create_dir_all(dir.join("sealing-folder")).unwrap();
        for name in ["sealing-1f.bin", "sealing-1f.hashes", "identity", "abc.bin", "my-sealing-2.bin"] {
            std::fs::write(dir.join(name), b"x").unwrap();
        }
        sweep(&dir);
        let mut left: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name().into_string().unwrap()).collect();
        left.sort();
        assert_eq!(left, ["abc.bin", "identity", "my-sealing-2.bin", "sealing-folder"]);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_seal_that_fails_leaves_nothing_and_a_finished_one_stays() {
        let dir = std::env::temp_dir().join(format!("waffle-p2p-seal-{:x}", rand::random::<u64>()));
        std::fs::create_dir_all(&dir).unwrap();
        let temp = Sealing(dir.join("sealing-1.bin"));
        std::fs::write(&temp.0, b"x").unwrap();
        std::fs::write(temp.0.with_extension("hashes"), b"x").unwrap();
        std::fs::rename(&temp.0, dir.join("done.bin")).unwrap();
        drop(temp);
        let left: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name()).collect();
        assert_eq!(left, ["done.bin"]);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_sent_name_saves_as_one_plain_file() {
        assert_eq!(safe_name("../../.ssh/authorized_keys"), "authorized_keys");
        assert_eq!(safe_name(r"..\Windows\evil.dll"), "evil.dll");
        assert_eq!(safe_name("invoice\u{202e}4pm.exe"), "invoice_4pm.exe");
        assert_eq!(safe_name("con.txt"), "_con.txt");
        assert_eq!(safe_name("a:b?.mp4"), "a_b_.mp4");
        assert_eq!(safe_name("..."), "file");
        assert!(is_executable("game.EXE") && is_executable("Installer.app") && !is_executable("clip.mp4"));
    }
}
