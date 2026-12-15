// Where Waffle P2P keeps things: this install's key, and the cache. Every file in the cache is ciphertext: the
// sender's encrypted copy, downloads in progress and done, and pieces held to help share. Each file is
// `<id>.bin`, its piece list `<id>.hashes`, and `<id>.json` saying what it is.
use std::path::{Path, PathBuf};

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use iroh::SecretKey;
use serde::{Deserialize, Serialize};

use super::{cache, manifest::Manifest};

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
    std::fs::write(&path, key.to_bytes())?;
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
        let _ = std::fs::write(path, json);
    }
}

pub fn records() -> Vec<Record> {
    let Some(Ok(entries)) = dir().map(std::fs::read_dir) else { return Vec::new() };
    entries
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .filter_map(|e| serde_json::from_slice(&std::fs::read(e.path()).ok()?).ok())
        .collect()
}

/// What the cache holds, for eviction and the settings bar.
pub fn usage(downloading: &[[u8; 32]]) -> Vec<cache::Entry> {
    records()
        .into_iter()
        .filter_map(|r| {
            let bin = store(&r.manifest.root)?;
            let bytes = std::fs::metadata(&bin).map(|m| m.len()).unwrap_or(0);
            Some(cache::Entry { id: id(&r.manifest.root), bytes, last_used: r.last_used, downloading: downloading.contains(&r.manifest.root) })
        })
        .collect()
}

pub fn remove(id: &str) {
    let Some(dir) = dir() else { return };
    for ext in ["bin", "hashes", "json"] {
        let _ = std::fs::remove_file(dir.join(format!("{id}.{ext}")));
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

/// A path in Downloads for `name` that doesn't overwrite anything: "clip.mp4", then "clip (1).mp4".
pub fn downloads_path(name: &str) -> PathBuf {
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from).unwrap_or_default();
    free_name(&home.join("Downloads"), name)
}

fn free_name(dir: &Path, name: &str) -> PathBuf {
    let path = Path::new(name);
    let (stem, ext) = (path.file_stem().and_then(|s| s.to_str()).unwrap_or("file"), path.extension().and_then(|s| s.to_str()));
    (0..)
        .map(|n| {
            let numbered = if n == 0 { stem.to_owned() } else { format!("{stem} ({n})") };
            dir.join(ext.map_or(numbered.clone(), |ext| format!("{numbered}.{ext}")))
        })
        .find(|p| !p.exists())
        .expect("some numbered name is free")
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
        assert_eq!(free_name(&dir, "clip.mp4"), dir.join("clip.mp4"));
        std::fs::write(dir.join("clip.mp4"), b"").unwrap();
        std::fs::write(dir.join("clip (1).mp4"), b"").unwrap();
        assert_eq!(free_name(&dir, "clip.mp4"), dir.join("clip (2).mp4"));
        assert_eq!(free_name(&dir, "README"), dir.join("README"));
        let _ = std::fs::remove_dir_all(dir);
    }
}
