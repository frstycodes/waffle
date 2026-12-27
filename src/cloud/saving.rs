//! Saving a file someone sent into Downloads: under a safe name, over nothing that's there, and marked as downloaded.
use std::path::{Path, PathBuf};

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
pub fn safe_name(name: &str) -> String {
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
        let flag = format!("0081;{:x};Waffle;", chrono::Utc::now().timestamp());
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_saved_file_never_overwrites_another() {
        let dir = std::env::temp_dir().join(format!("waffle-saving-names-{:x}", rand::random::<u64>()));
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
        let dir = std::env::temp_dir().join(format!("waffle-saving-long-{:x}", rand::random::<u64>()));
        std::fs::create_dir_all(&dir).unwrap();
        for _ in 0..2 {
            reserve(&dir, &long).unwrap();
            reserve(&dir, &safe_name(&format!("{long}.part"))).unwrap();
        }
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
    }
}
