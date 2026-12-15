// Files waiting in the composer: what each is, whether Discord will take it, and what a paste holds.

use std::{
    path::{Path, PathBuf},
    sync::{Arc, atomic::AtomicU64},
};

use gpui_kit::{ClipboardEntry, ClipboardItem, ImageFormat};

use crate::discord::{MAX_FILES, Upload};

pub mod fit;
#[cfg(target_os = "macos")]
pub mod transcode;
pub mod watch;

#[derive(Clone, Debug, PartialEq)]
pub struct PendingFile {
    pub path: PathBuf,
    // What the message names it; Modify Attachment can change it before sending.
    pub name: String,
    pub size: u64,
    pub spoiler: bool,
    // Alt text, for pictures and videos.
    pub description: Option<String>,
    pub fit: Fit,
    // The file as it was added: compressing and clipping always start from it, never from an earlier copy.
    pub source: PathBuf,
}

// A picture or video over the upload limit is compressed to fit before it can be sent; a video can also be
// clipped to a part of itself.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Fit {
    #[default]
    Original,
    // `done` in percent; pictures don't count theirs.
    Compressing { done: u8 },
    // `from` is the original's size, for the tray's "24.1 MB → 9.6 MB"; a video also says how it looks.
    Compressed { from: u64, look: Option<Look> },
    // A video no compression can fit: it waits to be clipped.
    TooLong,
    // Too big to upload and nothing can shrink it: it goes from this computer with Waffle P2P.
    P2p,
}

// How watchable a compressed video came out: its tier and the short side of its frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub tier: watch::Tier,
    pub short_side: u32,
}

impl Fit {
    pub fn compressing(self) -> bool {
        matches!(self, Fit::Compressing { .. })
    }
}

impl PendingFile {
    /// None for anything that isn't a readable file (a folder, a dead path).
    pub fn new(path: PathBuf) -> Option<Self> {
        let meta = std::fs::metadata(&path).ok().filter(|m| m.is_file())?;
        let name = path.file_name()?.to_string_lossy().into_owned();
        Some(Self { source: path.clone(), path, name, size: meta.len(), spoiler: false, description: None, fit: Fit::Original })
    }

    pub fn kind(&self) -> FileKind {
        FileKind::of(&self.path)
    }

    // The name goes as typed: a spoiler travels as the message's `is_spoiler`, not a `SPOILER_` prefix.
    pub fn upload(&self) -> Upload {
        Upload { path: self.path.clone(), name: self.name.clone(), size: self.size, description: self.description.clone(), spoiler: self.spoiler, sent: Arc::new(AtomicU64::new(0)) }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FileKind {
    Image,
    Video,
    Other,
}

impl FileKind {
    pub fn of(path: &Path) -> Self {
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or_default().to_lowercase();
        match ext.as_str() {
            "png" | "jpg" | "jpeg" | "gif" | "webp" | "heic" | "heif" | "avif" | "bmp" | "tif" | "tiff" => Self::Image,
            "mp4" | "mov" | "m4v" | "webm" | "mkv" | "avi" => Self::Video,
            _ => Self::Other,
        }
    }
}

/// Whether a file over the limit can be made to fit: pictures the `image` crate reads, and on macOS videos
/// AVFoundation reads.
pub fn compressible(file: &PendingFile) -> bool {
    match file.kind() {
        FileKind::Image => fit::can_fit(&file.path),
        FileKind::Video => clippable(&file.path),
        FileKind::Other => false,
    }
}

/// Videos Waffle can re-encode: what AVFoundation opens, on macOS.
pub fn clippable(path: &Path) -> bool {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or_default().to_lowercase();
    cfg!(target_os = "macos") && matches!(ext.as_str(), "mp4" | "mov" | "m4v")
}

/// Adds `new` to `pending` within Discord's cap of MAX_FILES a message. A file over `limit` that can be
/// compressed comes in as compressing; one that can't goes with Waffle P2P. Returns why any were left out, in
/// Discord's words.
pub fn admit(pending: &mut Vec<PendingFile>, new: Vec<PendingFile>, limit: u64) -> Option<String> {
    let mut over_count = 0;
    for file in new {
        if pending.iter().any(|p| p.path == file.path) {
            continue;
        }
        if pending.len() >= MAX_FILES {
            over_count += 1;
            continue;
        }
        let fit = match (file.size > limit, compressible(&file)) {
            (false, _) => Fit::Original,
            (true, true) => Fit::Compressing { done: 0 },
            (true, false) => Fit::P2p,
        };
        pending.push(PendingFile { fit, ..file });
    }
    (over_count > 0).then(|| format!("You can only attach {MAX_FILES} files to a message."))
}

#[derive(Debug, PartialEq)]
pub enum Pasted {
    Files(Vec<PathBuf>),
    Image(gpui_kit::Image),
    // Over LONG_PASTE: becomes message.txt, as Discord's composer does.
    LongText(String),
    Text,
}

// Discord turns a paste longer than this (UTF-16 units, whatever your Nitro) into message.txt.
const LONG_PASTE: usize = 4000;

/// What a Cmd/Ctrl+V brings. Files copied in Finder or Explorer come with their names as text too; the
/// files win. Text stays the text field's own paste, unless it's long.
pub fn classify(item: &ClipboardItem) -> Pasted {
    let entries = item.entries();
    if let Some(paths) = entries.iter().find_map(|e| match e {
        ClipboardEntry::ExternalPaths(p) if !p.paths().is_empty() => Some(p.paths().to_vec()),
        _ => None,
    }) {
        return Pasted::Files(paths);
    }
    match entries.iter().find_map(|e| match e {
        ClipboardEntry::Image(image) => Some(image.clone()),
        _ => None,
    }) {
        Some(image) => Pasted::Image(image),
        None => match item.text() {
            Some(text) if text.encode_utf16().count() > LONG_PASTE => Pasted::LongText(text),
            _ => Pasted::Text,
        },
    }
}

/// A pasted picture as a file to upload, named `image.png` like Discord's own paste. Formats Discord
/// doesn't show inline (TIFF, BMP, SVG) are re-encoded as PNG.
/// Text too long for a message, as the `message.txt` Discord's client sends it as.
pub fn save_message_text(text: &str) -> Result<PathBuf, String> {
    let dir = std::env::temp_dir().join(format!("waffle-paste-{}", crate::nonce()));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join("message.txt");
    std::fs::write(&path, text).map_err(|e| e.to_string())?;
    Ok(path)
}

pub fn save_pasted_image(image: &gpui_kit::Image) -> Result<PathBuf, String> {
    let dir = std::env::temp_dir().join(format!("waffle-paste-{}", crate::nonce()));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let (ext, bytes) = match image.format {
        ImageFormat::Png => ("png", image.bytes.clone()),
        ImageFormat::Jpeg => ("jpg", image.bytes.clone()),
        ImageFormat::Gif => ("gif", image.bytes.clone()),
        ImageFormat::Webp => ("webp", image.bytes.clone()),
        _ => ("png", to_png(&image.bytes)?),
    };
    let path = dir.join(format!("image.{ext}"));
    std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
    Ok(path)
}

fn to_png(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let decoded = image::load_from_memory(bytes).map_err(|e| e.to_string())?;
    let mut out = std::io::Cursor::new(Vec::new());
    decoded.write_to(&mut out, image::ImageFormat::Png).map_err(|e| e.to_string())?;
    Ok(out.into_inner())
}

#[cfg(test)]
mod tests {
    use gpui_kit::{ClipboardString, ExternalPaths};

    use super::*;

    fn file(name: &str, size: u64) -> PendingFile {
        PendingFile { path: PathBuf::from(format!("/tmp/{name}")), source: PathBuf::from(format!("/tmp/{name}")), name: name.into(), size, spoiler: false, description: None, fit: Fit::Original }
    }

    #[test]
    fn admits_up_to_ten_files() {
        let mut pending = Vec::new();
        let note = admit(&mut pending, (0..12).map(|i| file(&format!("{i}.txt"), 1)).collect(), 10 << 20);
        assert_eq!(pending.len(), MAX_FILES);
        assert_eq!(note.as_deref(), Some("You can only attach 10 files to a message."));
    }

    #[test]
    fn what_nothing_can_shrink_goes_with_waffle_p2p() {
        let mut pending = Vec::new();
        let note = admit(&mut pending, vec![file("small.png", 1 << 20), file("huge.zip", 11 << 20)], 10 << 20);
        assert_eq!(note, None);
        let fits: Vec<(&str, Fit)> = pending.iter().map(|f| (f.name.as_str(), f.fit)).collect();
        assert_eq!(fits, vec![("small.png", Fit::Original), ("huge.zip", Fit::P2p)]);
    }

    #[test]
    fn a_picture_over_the_limit_comes_in_to_be_compressed() {
        let mut pending = Vec::new();
        let note = admit(&mut pending, vec![file("photo.jpg", 24 << 20), file("anim.gif", 24 << 20), file("clip.mov", 24 << 20), file("clip.webm", 24 << 20)], 10 << 20);
        assert_eq!(note, None);
        let fits: Vec<(&str, Fit)> = pending.iter().map(|f| (f.name.as_str(), f.fit)).collect();
        let squeeze = Fit::Compressing { done: 0 };
        let mov = if cfg!(target_os = "macos") { squeeze } else { Fit::P2p };
        assert_eq!(fits, vec![("photo.jpg", squeeze), ("anim.gif", Fit::P2p), ("clip.mov", mov), ("clip.webm", Fit::P2p)]);
    }

    #[test]
    fn a_file_exactly_at_the_limit_goes() {
        let mut pending = Vec::new();
        assert_eq!(admit(&mut pending, vec![file("edge.bin", 10 << 20)], 10 << 20), None);
        assert_eq!(pending.len(), 1);
    }

    #[test]
    fn the_same_file_twice_is_added_once() {
        let mut pending = vec![file("a.txt", 1)];
        assert_eq!(admit(&mut pending, vec![file("a.txt", 1)], 10 << 20), None);
        assert_eq!(pending.len(), 1);
    }

    #[test]
    fn copied_files_win_over_their_names_as_text() {
        let paths = vec![PathBuf::from("/tmp/a.pdf")];
        let item = ClipboardItem { entries: vec![ClipboardEntry::ExternalPaths(ExternalPaths(paths.clone().into())), ClipboardEntry::String(ClipboardString::from("a.pdf".to_owned()))] };
        assert_eq!(classify(&item), Pasted::Files(paths));
    }

    #[test]
    fn a_screenshot_pastes_as_an_image() {
        let image = gpui_kit::Image::from_bytes(ImageFormat::Png, vec![1, 2, 3]);
        let item = ClipboardItem { entries: vec![ClipboardEntry::Image(image.clone())] };
        assert_eq!(classify(&item), Pasted::Image(image));
    }

    #[test]
    fn text_stays_text() {
        assert_eq!(classify(&ClipboardItem::new_string("hello".into())), Pasted::Text);
        assert_eq!(classify(&ClipboardItem::new_string("x".repeat(LONG_PASTE))), Pasted::Text);
        let long = "x".repeat(LONG_PASTE + 1);
        assert_eq!(classify(&ClipboardItem::new_string(long.clone())), Pasted::LongText(long));
    }

    #[test]
    fn spoilers_keep_their_name() {
        let mut f = file("cat.png", 1);
        f.spoiler = true;
        let upload = f.upload();
        assert_eq!(upload.name, "cat.png");
        assert!(upload.spoiler);
    }

    #[test]
    fn kinds_by_extension() {
        assert_eq!(FileKind::of(Path::new("a.JPG")), FileKind::Image);
        assert_eq!(FileKind::of(Path::new("a.mov")), FileKind::Video);
        assert_eq!(FileKind::of(Path::new("a.zip")), FileKind::Other);
        assert_eq!(FileKind::of(Path::new("Makefile")), FileKind::Other);
    }
}
