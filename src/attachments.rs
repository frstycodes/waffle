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
    // Which linked storage it goes to when it's too big to upload.
    pub cloud: crate::cloud::choice::Pick,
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
    #[cfg(feature = "p2p")]
    P2p,
    // Too big to upload: it goes to your own cloud storage, and the message carries a link.
    Cloud,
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

    /// Reaches people as a link or a card of its own instead of an attachment, so it has no alt text or spoiler.
    pub fn elsewhere(self) -> bool {
        #[cfg(feature = "p2p")]
        if self == Fit::P2p {
            return true;
        }
        self == Fit::Cloud
    }
}

impl PendingFile {
    /// A file that couldn't be sent, waiting in the box again.
    pub fn again(upload: Upload) -> Self {
        Self { source: upload.path.clone(), path: upload.path, name: upload.name, size: upload.size, spoiler: upload.spoiler, description: upload.description, fit: Fit::Original, cloud: Default::default() }
    }

    /// None for anything that isn't a readable file (a folder, a dead path).
    pub fn new(path: PathBuf) -> Option<Self> {
        let meta = std::fs::metadata(&path).ok().filter(|m| m.is_file())?;
        let name = path.file_name()?.to_string_lossy().into_owned();
        Some(Self { source: path.clone(), path, name, size: meta.len(), spoiler: false, description: None, fit: Fit::Original, cloud: Default::default() })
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

/// Why a file was left out.
#[derive(Debug, PartialEq)]
pub enum Refused {
    TooMany,
    Empty,
    TooBig { name: String, limit: u64 },
}

impl Refused {
    /// Discord's dialog for it: its title and its line.
    pub fn dialog(&self) -> (&'static str, String) {
        match self {
            Refused::TooMany => ("Too many uploads!", format!("You can only upload {MAX_FILES} files at a time!")),
            Refused::Empty => ("Upload Failed", "File cannot be empty".to_owned()),
            Refused::TooBig { name, limit } => ("Your files are too powerful", format!("{name} is over your {} upload limit.", crate::chat::format_size(*limit))),
        }
    }
}

/// As `admit`, for a form or a slash command, which take a file only as it is: one over `limit` is refused.
pub fn admit_whole(pending: &mut Vec<PendingFile>, new: Vec<PendingFile>, limit: u64) -> Option<Refused> {
    let before = pending.len();
    let full = admit(pending, new, limit, false);
    let mut too_big = None;
    let mut at = 0;
    pending.retain(|file| {
        at += 1;
        let keep = at <= before || file.fit == Fit::Original;
        if !keep {
            too_big = Some(Refused::TooBig { name: file.name.clone(), limit });
        }
        keep
    });
    too_big.or(full)
}

/// Adds `new` to `pending` within Discord's cap of MAX_FILES a message. A file over `limit` that can be
/// compressed comes in as compressing; one that can't goes to your storage with `cloud`, else is `past_limit`. Returns why any were left out.
pub fn admit(pending: &mut Vec<PendingFile>, new: Vec<PendingFile>, limit: u64, cloud: bool) -> Option<Refused> {
    let (mut full, mut empty, mut refused) = (false, false, None);
    for file in new {
        if file.size == 0 {
            empty = true;
            continue;
        }
        if pending.iter().any(|p| p.source == file.source) {
            continue;
        }
        if pending.len() >= MAX_FILES {
            full = true;
            continue;
        }
        let fit = match (file.size > limit, compressible(&file)) {
            (false, _) => Fit::Original,
            (true, true) => Fit::Compressing { done: 0 },
            (true, false) if cloud => Fit::Cloud,
            (true, false) => match past_limit(&file, limit) {
                Ok(fit) => fit,
                Err(why) => {
                    refused = Some(why);
                    continue;
                }
            },
        };
        pending.push(PendingFile { fit, ..file });
    }
    match (full, empty) {
        (true, _) => Some(Refused::TooMany),
        (false, true) => Some(Refused::Empty),
        (false, false) => refused,
    }
}

// What becomes of a file over the limit that nothing can shrink.
#[cfg(feature = "p2p")]
fn past_limit(_: &PendingFile, _: u64) -> Result<Fit, Refused> {
    Ok(Fit::P2p)
}

#[cfg(not(feature = "p2p"))]
fn past_limit(file: &PendingFile, limit: u64) -> Result<Fit, Refused> {
    Err(Refused::TooBig { name: file.name.clone(), limit })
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

pub fn is_long(text: &str) -> bool {
    text.encode_utf16().count() > LONG_PASTE
}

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
            Some(text) if is_long(&text) => Pasted::LongText(text),
            _ => Pasted::Text,
        },
    }
}

// Files Waffle writes itself (a paste, a compressed copy) sit alone in a folder of their own, named by these.
const MADE: [&str; 3] = ["waffle-paste-", "waffle-fit-", "waffle-voice-"];
// Another Waffle may be running: the launch sweep leaves what's younger than this.
const SWEEP_AFTER: std::time::Duration = std::time::Duration::from_secs(60 * 60);

fn made_folder(path: &Path) -> Option<&Path> {
    let dir = path.parent()?;
    let name = dir.file_name()?.to_str()?;
    (dir.parent()? == std::env::temp_dir() && MADE.iter().any(|lead| name.starts_with(lead))).then_some(dir)
}

/// Deletes a file Waffle made, with its folder; anyone else's is left alone.
pub fn discard(path: &Path) {
    if let Some(dir) = made_folder(path) {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// Deletes what an earlier run left in the temp folder. Blocking.
pub fn sweep() {
    for entry in std::fs::read_dir(std::env::temp_dir()).into_iter().flatten().flatten() {
        let old = entry.metadata().and_then(|m| m.modified()).is_ok_and(|at| at.elapsed().is_ok_and(|age| age > SWEEP_AFTER));
        if old {
            discard(&entry.path().join("file"));
        }
    }
}

/// Text too long for a message, as the `message.txt` Discord's client sends it as.
pub fn save_message_text(text: &str) -> Result<PathBuf, String> {
    save_text("message.txt", text)
}

/// `text` as a file of its own called `name`.
pub fn save_text(name: &str, text: &str) -> Result<PathBuf, String> {
    save_made(name, text.as_bytes())
}

pub fn save_made(name: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    let dir = std::env::temp_dir().join(format!("waffle-paste-{}", crate::nonce()));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join(name);
    std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
    Ok(path)
}

/// A pasted picture as a file to upload, named `image.png` like Discord's own paste. Formats Discord
/// doesn't show inline (TIFF, BMP, SVG) are re-encoded as PNG.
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
        PendingFile { path: PathBuf::from(format!("/tmp/{name}")), source: PathBuf::from(format!("/tmp/{name}")), name: name.into(), size, spoiler: false, description: None, fit: Fit::Original, cloud: Default::default() }
    }

    #[test]
    fn a_refused_file_comes_back_as_it_was_set() {
        let sent = Upload { path: "/tmp/a.png".into(), name: "b.png".into(), size: 7, spoiler: true, description: Some("a cat".into()), sent: Default::default() };
        let again = PendingFile::again(sent);
        assert_eq!((again.name.as_str(), again.size, again.spoiler, again.description.as_deref()), ("b.png", 7, true, Some("a cat")));
        assert_eq!(again.source, again.path);
    }

    #[test]
    fn admits_up_to_ten_files() {
        let mut pending = Vec::new();
        let note = admit(&mut pending, (0..12).map(|i| file(&format!("{i}.txt"), 1)).collect(), 10 << 20, false);
        assert_eq!(pending.len(), MAX_FILES);
        assert_eq!(note.map(|why| why.dialog()), Some(("Too many uploads!", "You can only upload 10 files at a time!".to_owned())));
    }

    #[test]
    fn what_nothing_can_shrink_goes_to_a_linked_storage() {
        let mut pending = Vec::new();
        assert_eq!(admit(&mut pending, vec![file("huge.zip", 11 << 20), file("photo.jpg", 24 << 20)], 10 << 20, true), None);
        assert_eq!(pending.iter().map(|f| f.fit).collect::<Vec<_>>(), [Fit::Cloud, Fit::Compressing { done: 0 }]);
    }

    #[cfg(not(feature = "p2p"))]
    #[test]
    fn what_nothing_can_shrink_is_refused() {
        let mut pending = Vec::new();
        let note = admit(&mut pending, vec![file("small.png", 1 << 20), file("huge.zip", 11 << 20), file("photo.jpg", 24 << 20)], 10 << 20, false);
        assert_eq!(note, Some(Refused::TooBig { name: "huge.zip".into(), limit: 10 << 20 }));
        let fits: Vec<(&str, Fit)> = pending.iter().map(|f| (f.name.as_str(), f.fit)).collect();
        assert_eq!(fits, vec![("small.png", Fit::Original), ("photo.jpg", Fit::Compressing { done: 0 })]);
    }

    #[cfg(feature = "p2p")]
    #[test]
    fn what_nothing_can_shrink_goes_with_waffle_p2p() {
        let mut pending = Vec::new();
        let note = admit(&mut pending, vec![file("small.png", 1 << 20), file("huge.zip", 11 << 20)], 10 << 20, false);
        assert_eq!(note, None);
        let fits: Vec<(&str, Fit)> = pending.iter().map(|f| (f.name.as_str(), f.fit)).collect();
        assert_eq!(fits, vec![("small.png", Fit::Original), ("huge.zip", Fit::P2p)]);
    }

    #[cfg(feature = "p2p")]
    #[test]
    fn a_picture_over_the_limit_comes_in_to_be_compressed() {
        let mut pending = Vec::new();
        let note = admit(&mut pending, vec![file("photo.jpg", 24 << 20), file("anim.gif", 24 << 20), file("clip.mov", 24 << 20), file("clip.webm", 24 << 20)], 10 << 20, false);
        assert_eq!(note, None);
        let fits: Vec<(&str, Fit)> = pending.iter().map(|f| (f.name.as_str(), f.fit)).collect();
        let squeeze = Fit::Compressing { done: 0 };
        let mov = if cfg!(target_os = "macos") { squeeze } else { Fit::P2p };
        assert_eq!(fits, vec![("photo.jpg", squeeze), ("anim.gif", Fit::P2p), ("clip.mov", mov), ("clip.webm", Fit::P2p)]);
    }

    #[test]
    fn a_file_exactly_at_the_limit_goes() {
        let mut pending = Vec::new();
        assert_eq!(admit(&mut pending, vec![file("edge.bin", 10 << 20)], 10 << 20, false), None);
        assert_eq!(pending.len(), 1);
    }

    #[test]
    fn an_empty_file_is_left_out() {
        let mut pending = Vec::new();
        assert_eq!(admit(&mut pending, vec![file("nothing.txt", 0), file("some.txt", 5)], 10 << 20, false), Some(Refused::Empty));
        assert_eq!(pending.len(), 1);
    }

    #[test]
    fn the_same_file_twice_is_added_once() {
        let mut pending = vec![file("a.txt", 1)];
        assert_eq!(admit(&mut pending, vec![file("a.txt", 1)], 10 << 20, false), None);
        assert_eq!(pending.len(), 1);
    }

    #[test]
    fn a_file_compressed_meanwhile_is_still_the_same_file() {
        let fitted = PendingFile { path: "/tmp/waffle-fit-1/a.jpg".into(), fit: Fit::Compressed { from: 20 << 20, look: None }, ..file("a.png", 1) };
        let mut pending = vec![fitted];
        assert_eq!(admit(&mut pending, vec![file("a.png", 20 << 20)], 10 << 20, false), None);
        assert_eq!(pending.len(), 1);
    }

    #[test]
    fn a_form_refuses_what_it_cannot_send_whole() {
        let mut pending = Vec::new();
        let why = admit_whole(&mut pending, vec![file("a.txt", 1), file("photo.png", 20 << 20), file("huge.zip", 20 << 20)], 10 << 20);
        assert_eq!(pending.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["a.txt"]);
        assert!(matches!(why, Some(Refused::TooBig { .. })));
    }

    #[test]
    fn only_files_waffle_made_are_deleted() {
        let made = save_message_text("hi").unwrap();
        discard(&made);
        assert!(!made.parent().unwrap().exists());
        let own = std::env::temp_dir().join(format!("someone-{}", crate::nonce()));
        std::fs::create_dir_all(&own).unwrap();
        std::fs::write(own.join("a.txt"), "x").unwrap();
        discard(&own.join("a.txt"));
        assert!(own.join("a.txt").exists());
        let _ = std::fs::remove_dir_all(own);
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
