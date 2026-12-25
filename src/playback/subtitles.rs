// Subtitles as plain lines: what every format says, without its looks. ASS's drawings and styling are left out.
use super::demux::{Micros, TextCodec};

// Shown at once, and kept for a whole track: more than any real file has.
const MAX_CUES: usize = 50_000;
const MAX_TEXT: usize = 2_000;

#[derive(Clone, Debug, PartialEq)]
pub struct Cue {
    pub from: Micros,
    pub to: Micros,
    pub text: String,
}

// One track's cues, in the order they start, gathered as the file is read.
#[derive(Debug, Default)]
pub struct Cues(Vec<Cue>);

impl Cues {
    // Seeking back reads the same ones again; each is kept once.
    pub fn add(&mut self, cue: Cue) {
        let at = self.0.partition_point(|held| {
            (held.from, held.to, &held.text) < (cue.from, cue.to, &cue.text)
        });
        if self.0.get(at) != Some(&cue) && self.0.len() < MAX_CUES {
            self.0.insert(at, cue);
        }
    }

    // Everything to show at a time, one under the other.
    pub fn at(&self, now: Micros) -> Option<String> {
        let started = self.0.partition_point(|cue| cue.from <= now);
        // Lines overlap by a few at most, so there's no need to look back through a whole film.
        let recent = &self.0[started.saturating_sub(16)..started];
        let lines: Vec<&str> = recent
            .iter()
            .filter(|cue| cue.to > now)
            .map(|cue| cue.text.as_str())
            .collect();
        (!lines.is_empty()).then(|| lines.join("\n"))
    }
}

// A packet's words, or None when it holds none.
pub fn text(codec: TextCodec, head: &[u8], data: &[u8]) -> Option<String> {
    let text = match codec {
        TextCodec::Srt | TextCodec::WebVtt => untagged(&String::from_utf8_lossy(data)),
        TextCodec::Ass => {
            // Matroska keeps a line's order and layer ahead of the columns the header names, and its times apart.
            let line = String::from_utf8_lossy(data);
            let before = text_column(head).unwrap_or(8);
            plain_ass(line.splitn(before + 1, ',').nth(before)?)
        }
        TextCodec::Timed => {
            let length = usize::from(u16::from_be_bytes([*data.first()?, *data.get(1)?]));
            let text = data.get(2..)?;
            let text = text.get(..length).unwrap_or(text);
            match text {
                [0xFE, 0xFF, wide @ ..] => String::from_utf16_lossy(
                    &wide
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .map(|b| u16::from_be_bytes(*b))
                        .collect::<Vec<_>>(),
                ),
                text => String::from_utf8_lossy(text).into_owned(),
            }
        }
    };
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    let text: String = lines.join("\n").chars().take(MAX_TEXT).collect();
    (!text.is_empty()).then_some(text)
}

// How many columns come before the words in Matroska's form of an ASS line: the header's `Format`, with its two times
// gone and the reading order put first.
fn text_column(head: &[u8]) -> Option<usize> {
    let head = String::from_utf8_lossy(head);
    let events = head.split_once("[Events]")?.1;
    let format = events
        .lines()
        .find_map(|line| line.trim().strip_prefix("Format:"))?;
    let columns: Vec<&str> = format
        .split(',')
        .map(str::trim)
        .filter(|column| !matches!(*column, "Start" | "End"))
        .collect();
    columns
        .iter()
        .position(|column| *column == "Text")
        .map(|at| at + 1)
}

fn plain_ass(line: &str) -> String {
    let mut out = String::new();
    let mut rest = line;
    let mut drawing = false;
    while let Some(at) = rest.find('{') {
        let Some(end) = rest[at..].find('}') else {
            break;
        };
        if !drawing {
            out.push_str(&rest[..at]);
        }
        let tags = &rest[at + 1..at + end];
        // `\p1` starts a drawing whose commands would read as words; `\p0` ends it.
        for (n, _) in tags.match_indices("\\p") {
            if let Some(digit) = tags[n + 2..].chars().next().filter(char::is_ascii_digit) {
                drawing = digit != '0';
            }
        }
        rest = &rest[at + end + 1..];
    }
    if !drawing {
        out.push_str(rest);
    }
    out.replace("\\N", "\n")
        .replace("\\n", "\n")
        .replace("\\h", " ")
}

// Without `<i>` and friends, SRT's borrowed `{\an8}`, or the entities WebVTT writes.
fn untagged(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(['<', '{']) {
        let (before, tag) = rest.split_at(at);
        out.push_str(before);
        let inside = tag[1..].chars().next();
        let close = if tag.starts_with('<') { '>' } else { '}' };
        let is_tag = if close == '>' {
            inside.is_some_and(|c| c.is_ascii_alphanumeric() || c == '/')
        } else {
            inside == Some('\\')
        };
        match tag.find(close).filter(|_| is_tag) {
            Some(end) => rest = &tag[end + 1..],
            None => {
                out.push_str(&tag[..1]);
                rest = &tag[1..];
            }
        }
    }
    out.push_str(rest);
    [
        ("&lt;", "<"),
        ("&gt;", ">"),
        ("&nbsp;", " "),
        ("&lrm;", ""),
        ("&rlm;", ""),
        ("&amp;", "&"),
    ]
    .into_iter()
    .fold(out, |out, (from, to)| {
        if out.contains('&') {
            out.replace(from, to)
        } else {
            out
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cue(from: Micros, to: Micros, text: &str) -> Cue {
        Cue {
            from,
            to,
            text: text.into(),
        }
    }

    #[test]
    fn srt_loses_its_tags_and_keeps_its_signs() {
        let read = |s: &str| text(TextCodec::Srt, &[], s.as_bytes());
        assert_eq!(
            read("<i>Hello</i> <font color=\"#fff\">there</font>\r\n{\\an8}you").as_deref(),
            Some("Hello there\nyou")
        );
        assert_eq!(
            read("1 < 2 & 3 > 2 {so}").as_deref(),
            Some("1 < 2 & 3 > 2 {so}")
        );
        assert_eq!(read("cut <i").as_deref(), Some("cut <i"));
        assert_eq!(read("  \n<b></b>"), None);
        assert_eq!(
            text(TextCodec::WebVtt, &[], b"<v Ann>a &lt;b&gt;").as_deref(),
            Some("a <b>")
        );
    }

    #[test]
    fn ass_reads_the_text_column_without_overrides_or_drawings() {
        let head = b"[Script Info]\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n";
        let read = |s: &str| text(TextCodec::Ass, head, s.as_bytes());
        assert_eq!(
            read("0,0,Default,,0,0,0,,{\\an8\\b1}Well, then\\Nyes{\\b0}!").as_deref(),
            Some("Well, then\nyes!")
        );
        assert_eq!(read("0,0,Default,,0,0,0,,{\\p1}m 0 0 l 10 10{\\p0}"), None);
        assert_eq!(read("0,0"), None);
        assert_eq!(
            text(TextCodec::Ass, &[], b"0,0,Default,,0,0,0,,no header").as_deref(),
            Some("no header")
        );
    }

    #[test]
    fn timed_text_goes_by_its_length() {
        assert_eq!(
            text(TextCodec::Timed, &[], b"\0\x02hi\0\0\0\x0Cstyl").as_deref(),
            Some("hi")
        );
        assert_eq!(text(TextCodec::Timed, &[], b"\0\0"), None);
        assert_eq!(text(TextCodec::Timed, &[], &[0]), None);
    }

    #[test]
    fn cues_show_between_their_times_once_each() {
        let mut cues = Cues::default();
        cues.add(cue(20, 30, "b"));
        cues.add(cue(0, 25, "a"));
        cues.add(cue(20, 30, "b"));
        assert_eq!(cues.at(10).as_deref(), Some("a"));
        assert_eq!(cues.at(20).as_deref(), Some("a\nb"));
        assert_eq!(cues.at(25).as_deref(), Some("b"));
        assert_eq!(cues.at(30), None);
    }
}
