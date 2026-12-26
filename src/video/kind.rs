// Which attachments are videos, whatever Discord makes of them: it leaves an .mkv without a size or a still frame, and calls
// some `application/octet-stream`.

const EXTENSIONS: [&str; 12] = [
    "mp4", "m4v", "mov", "qt", "webm", "mkv", "mk3d", "avi", "m2ts", "mts", "3gp", "3g2",
];
const TYPES: [&str; 11] = [
    "video/mp4",
    "video/x-m4v",
    "video/quicktime",
    "video/webm",
    "video/x-matroska",
    "video/matroska",
    "video/avi",
    "video/x-msvideo",
    "video/3gpp",
    "video/3gpp2",
    "video/vnd.avi",
];
// Discord goes by the name, so a TypeScript file is `video/mp2t` too. No source file is this big.
const LEAST_TS: u64 = 2 << 20;

// Whether a file is a video Waffle has a player for.
pub fn is_video(name: &str, content_type: &str, size: u64) -> bool {
    let extension = name
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase())
        .unwrap_or_default();
    let content_type = content_type.split(';').next().unwrap_or_default().trim();
    if extension == "ts" {
        return content_type == "video/mp2t" && size >= LEAST_TS;
    }
    EXTENSIONS.contains(&extension.as_str()) || TYPES.contains(&content_type)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_video_is_known_by_its_name_or_its_type() {
        assert!(is_video("Clip.MKV", "application/octet-stream", 10));
        assert!(is_video("clip", "video/x-matroska", 10));
        assert!(is_video("clip.webm", "", 10));
        assert!(is_video("clip", "video/webm; codecs=vp9", 10));
        assert!(!is_video("notes.txt", "text/plain; charset=utf-8", 10));
        assert!(!is_video("old.wmv", "video/x-ms-wmv", 10));
        assert!(!is_video("mkv", "", 10));
    }

    #[test]
    fn typescript_is_not_television() {
        assert!(!is_video("index.ts", "video/mp2t", 40_000));
        assert!(!is_video("index.ts", "application/octet-stream", 40 << 20));
        assert!(is_video("recording.ts", "video/mp2t", 40 << 20));
        assert!(is_video("recording.m2ts", "", 10));
    }
}
