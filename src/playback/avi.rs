// AVI: chunks named by stream, found through the index at the file's end, OpenDML's for files past 1 GB, or
// by walking the media when it has neither.
use super::{
    demux::{
        Audio, AudioCodec, Color, Demuxer, Info, Kind, Micros, Packet, Pcm, Track, Video,
        VideoCodec,
    },
    mkv_entry::ratio,
    source::{Fault, Read_, Reader, bad},
};

const MAX_HEADER: u64 = 4 << 20;
const MAX_INDEX: u64 = 64 << 20;
const MAX_CHUNKS: usize = 8_000_000;
const MAX_STREAMS: usize = 32;

#[derive(Clone, Copy)]
struct Chunk {
    at: u64,
    size: u32,
    // How many units (pictures, or samples of sound) come before it.
    before: u64,
    key: bool,
}

#[derive(Default)]
struct Line {
    // A unit lasts `scale / rate` seconds.
    scale: u64,
    rate: u64,
    // Bytes to a unit, for sound at an even rate; 0 when each chunk is one.
    unit: u32,
    start: u64,
    // lint-allow(unbounded-growth): the index is read once, up to the demuxer's cap on entries
    chunks: Vec<Chunk>,
    units: u64,
    next: usize,
    // OpenDML's index of indexes: where each is and how long.
    supers: Vec<(u64, u32)>,
}

impl Line {
    fn time(&self, units: u64) -> Micros {
        (u128::from(self.start + units) * u128::from(self.scale) * 1_000_000
            / u128::from(self.rate))
        .min(i64::MAX as u128 / 4) as Micros
    }

    fn add(&mut self, at: u64, size: u32, key: bool) {
        if self.chunks.len() < MAX_CHUNKS {
            self.chunks.push(Chunk {
                at,
                size,
                before: self.units,
                key,
            });
            self.units += size.checked_div(self.unit).map_or(1, u64::from);
        }
    }
}

pub struct Avi {
    reader: Reader,
    info: Info,
    lines: Vec<Line>,
    wanted: Vec<bool>,
    lead: usize,
}

fn le16(data: &[u8], at: usize) -> u16 {
    data.get(at..at + 2)
        .map_or(0, |b| u16::from_le_bytes([b[0], b[1]]))
}

fn le32(data: &[u8], at: usize) -> u32 {
    data.get(at..at + 4)
        .map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

fn le64(data: &[u8], at: usize) -> u64 {
    u64::from(le32(data, at)) | u64::from(le32(data, at + 4)) << 32
}

// The chunks in a list already read.
struct Chunks<'a>(&'a [u8]);

impl<'a> Iterator for Chunks<'a> {
    type Item = ([u8; 4], &'a [u8]);

    fn next(&mut self) -> Option<Self::Item> {
        let name = self.0.get(..4)?.try_into().expect("4 bytes");
        let size = le32(self.0.get(..8)?, 4) as usize;
        let body = self.0.get(8..8usize.checked_add(size)?)?;
        self.0 = self.0.get(8 + size + size % 2..).unwrap_or_default();
        Some((name, body))
    }
}

// The stream a media chunk belongs to: `01wb` is the second's sound.
fn stream(name: &[u8]) -> Option<usize> {
    let (tens, ones) = (
        name.first()?.checked_sub(b'0')?,
        name.get(1)?.checked_sub(b'0')?,
    );
    (tens < 10 && ones < 10).then_some(usize::from(tens) * 10 + usize::from(ones))
}

impl Avi {
    pub fn open(mut reader: Reader) -> Read_<Self> {
        reader.seek(12);
        let (mut header, mut movies, mut old_index) = (Vec::new(), Vec::new(), None);
        while reader.left() >= 8 {
            let head: [u8; 8] = reader.array()?;
            let (name, size, body) = (&head[..4], u64::from(le32(&head, 4)), reader.pos());
            match name {
                b"LIST" => match &reader.array::<4>()? {
                    b"hdrl" if size <= MAX_HEADER => {
                        header = reader.bytes(size.saturating_sub(4))?
                    }
                    b"movi" => movies.push((body, body.saturating_add(size).min(reader.len()))),
                    _ => {}
                },
                b"idx1" if size <= MAX_INDEX => {
                    old_index = Some(reader.bytes(size.min(reader.left()))?)
                }
                // OpenDML's further parts, each a file of its own shape.
                b"RIFF" => {
                    reader.seek(body + 4);
                    continue;
                }
                _ => {}
            }
            reader.seek(body.saturating_add(size + size % 2));
        }
        let mut this = Self {
            reader,
            info: Info::default(),
            lines: Vec::new(),
            wanted: Vec::new(),
            lead: 0,
        };
        for (_, list) in Chunks(&header)
            .filter(|(name, body)| name == b"LIST" && body.starts_with(b"strl"))
            .take(MAX_STREAMS)
        {
            let (line, track) = track(&list[4..]);
            this.lines.push(line);
            this.info.tracks.push(track);
        }
        if this.lines.is_empty() || movies.is_empty() {
            return bad("this AVI file, which is damaged");
        }
        if this.lines.iter().any(|line| !line.supers.is_empty()) {
            this.read_supers()?;
        } else if let Some(index) = &old_index {
            this.read_old(index, movies[0].0);
        }
        if this.lines.iter().all(|line| line.chunks.is_empty()) {
            for (from, to) in movies {
                this.walk(from + 4, to)?;
            }
        }
        this.lead = this
            .info
            .tracks
            .iter()
            .position(|track| matches!(track.kind, Kind::Video(_)))
            .unwrap_or(0);
        this.wanted = vec![true; this.lines.len()];
        this.info.end = this
            .lines
            .iter()
            .map(|line| line.time(line.units))
            .max()
            .unwrap_or(0);
        Ok(this)
    }

    fn read_old(&mut self, index: &[u8], movie: u64) {
        let rows = index.as_chunks::<16>().0;
        // Places count from the list's name in most files and from the file's start in some.
        let from_start = rows
            .first()
            .is_some_and(|row| u64::from(le32(row, 8)) >= movie);
        let base = if from_start { 0 } else { movie };
        for row in rows {
            if let Some(line) = stream(row).and_then(|n| self.lines.get_mut(n)) {
                line.add(
                    base + u64::from(le32(row, 8)) + 8,
                    le32(row, 12),
                    le32(row, 4) & 0x10 != 0,
                );
            }
        }
    }

    fn read_supers(&mut self) -> Read_<()> {
        for index in 0..self.lines.len() {
            for (at, size) in std::mem::take(&mut self.lines[index].supers) {
                self.reader.seek(at + 8);
                let body = match self
                    .reader
                    .bytes(u64::from(size).saturating_sub(8).min(MAX_INDEX))
                {
                    Ok(body) => body,
                    Err(Fault::End) => break,
                    Err(other) => return Err(other),
                };
                let base = le64(&body, 12);
                for row in body
                    .get(24..)
                    .unwrap_or_default()
                    .as_chunks::<8>()
                    .0
                    .iter()
                    .take(le32(&body, 4) as usize)
                {
                    let size = le32(row, 4);
                    self.lines[index].add(
                        base.saturating_add(u64::from(le32(row, 0))),
                        size & 0x7FFF_FFFF,
                        size >> 31 == 0,
                    );
                }
            }
        }
        Ok(())
    }

    fn walk(&mut self, mut at: u64, end: u64) -> Read_<()> {
        while at + 8 <= end {
            self.reader.seek(at);
            let head: [u8; 8] = self.reader.array()?;
            if &head[..4] == b"LIST" {
                at += 12;
                continue;
            }
            let size = le32(&head, 4);
            if let Some(line) = stream(&head).and_then(|n| self.lines.get_mut(n))
                && &head[2..4] != b"ix"
            {
                // Without an index nothing says which pictures stand alone; the decoder finds out.
                line.add(at + 8, size, true);
            }
            at += 8 + u64::from(size) + u64::from(size % 2);
        }
        Ok(())
    }
}

fn track(list: &[u8]) -> (Line, Track) {
    let find = |name: &[u8; 4]| {
        Chunks(list)
            .find(|(found, _)| found == name)
            .map(|(_, body)| body)
            .unwrap_or_default()
    };
    let (header, format) = (find(b"strh"), find(b"strf"));
    let mut line = Line {
        scale: u64::from(le32(header, 20)).max(1),
        rate: u64::from(le32(header, 24)).max(1),
        start: u64::from(le32(header, 28)),
        ..Default::default()
    };
    let index = find(b"indx");
    if index.get(3) == Some(&0) {
        line.supers = index
            .get(24..)
            .unwrap_or_default()
            .as_chunks::<16>()
            .0
            .iter()
            .take(le32(index, 4) as usize)
            .map(|row| (le64(row, 0), le32(row, 8)))
            .collect();
    }
    let kind = match header.get(..4) {
        Some(b"vids") => {
            let letters: [u8; 4] = format
                .get(16..20)
                .and_then(|l| l.try_into().ok())
                .unwrap_or_default();
            let (width, height) = (le32(format, 4), (le32(format, 8) as i32).unsigned_abs());
            // OpenDML's own picture shape, as two numbers of a ratio.
            let shape = find(b"vprp").get(20..24).map_or(0, |b| le32(b, 0));
            let pixel = if shape == 0 {
                (1, 1)
            } else {
                ratio(
                    u64::from(shape >> 16) * u64::from(height),
                    u64::from(shape & 0xFFFF) * u64::from(width),
                )
            };
            let setup = format.get(40..).unwrap_or_default().to_vec();
            Kind::Video(Video {
                codec: codec(letters),
                width,
                height,
                pixel,
                rotation: 0,
                color: Color::default(),
                setup,
                stored_order: true,
            })
        }
        Some(b"auds") => {
            let (channels, rate) = (le16(format, 2), le32(format, 4));
            line.unit = le32(header, 44);
            let mut tag = le16(format, 0);
            // The extensible form names its codec further on.
            if tag == 0xFFFE {
                tag = le16(format, 24);
            }
            let setup = format.get(18..).unwrap_or_default().to_vec();
            Kind::Audio(Audio {
                codec: sound_codec(tag, le16(format, 14)),
                rate: rate.max(1),
                channels: channels.clamp(1, 32),
                setup,
            })
        }
        _ => Kind::Ignored,
    };
    let name = String::from_utf8_lossy(find(b"strn"))
        .trim_end_matches('\0')
        .trim()
        .to_owned();
    (
        line,
        Track {
            kind,
            default: true,
            forced: false,
            title: Some(name).filter(|name| !name.is_empty()),
            language: None,
        },
    )
}

// A codec by its four letters, as AVI and Matroska's Windows tracks name it.
pub fn codec(letters: [u8; 4]) -> VideoCodec {
    match &letters.map(|b| b.to_ascii_uppercase()) {
        b"H264" | b"X264" | b"AVC1" | b"DAVC" | b"VSSH" => VideoCodec::H264,
        b"HEVC" | b"H265" | b"X265" | b"HVC1" | b"HEV1" => VideoCodec::Hevc,
        b"XVID" | b"DIVX" | b"DX50" | b"MP4V" | b"FMP4" | b"M4S2" | b"MP4S" | b"3IV2" => {
            VideoCodec::Mpeg4
        }
        b"MJPG" | b"JPEG" | b"DMB1" | b"IJPG" => VideoCodec::Mjpeg,
        b"MPG2" | b"MPEG" | b"MPG1" | b"DVR " => VideoCodec::Mpeg2,
        b"VP80" => VideoCodec::Vp8,
        b"VP90" => VideoCodec::Vp9,
        b"AV01" => VideoCodec::Av1,
        b"DIV3" | b"MP43" | b"DIV4" | b"MP42" => VideoCodec::Other("DivX 3".into()),
        [0, 0, 0, 0] => VideoCodec::Other("uncompressed video".into()),
        other => VideoCodec::Other(String::from_utf8_lossy(other).trim().to_owned()),
    }
}

// Windows' numbers for sound.
pub fn sound_codec(tag: u16, depth: u16) -> AudioCodec {
    let bytes = (depth / 8).clamp(1, 8) as u8;
    match tag {
        1 if bytes == 1 => AudioCodec::Pcm(Pcm::U8),
        1 => AudioCodec::Pcm(Pcm::Int(bytes, false)),
        3 => AudioCodec::Pcm(Pcm::Float(bytes, false)),
        6 => AudioCodec::Pcm(Pcm::ALaw),
        7 => AudioCodec::Pcm(Pcm::MuLaw),
        0x50 => AudioCodec::Mp2,
        0x55 => AudioCodec::Mp3,
        0xFF | 0x1600 | 0x706D => AudioCodec::Aac,
        0x2000 => AudioCodec::Ac3,
        0x2001 => AudioCodec::Other("DTS".into()),
        0x160..=0x162 => AudioCodec::Other("Windows Media Audio".into()),
        2 | 0x11 => AudioCodec::Other("ADPCM".into()),
        other => AudioCodec::Other(format!("audio format {other:#x}")),
    }
}

impl Demuxer for Avi {
    fn info(&self) -> &Info {
        &self.info
    }

    fn want(&mut self, tracks: &[bool]) {
        self.wanted = (0..self.lines.len())
            .map(|i| tracks.get(i) == Some(&true))
            .collect();
    }

    fn next(&mut self) -> Read_<Option<Packet>> {
        loop {
            let lines = self
                .lines
                .iter()
                .enumerate()
                .filter(|(i, _)| self.wanted[*i]);
            let Some((pts, index)) = lines
                .filter_map(|(i, line)| Some((line.time(line.chunks.get(line.next)?.before), i)))
                .min()
            else {
                return Ok(None);
            };
            let line = &mut self.lines[index];
            let chunk = line.chunks[line.next];
            line.next += 1;
            let after = line
                .chunks
                .get(line.next)
                .map_or(line.units, |next| next.before);
            let lasts = line.time(after) - pts;
            // An empty chunk repeats the picture before it.
            if chunk.size == 0 {
                continue;
            }
            self.reader.seek(chunk.at);
            match self.reader.bytes(u64::from(chunk.size)) {
                Ok(data) => {
                    return Ok(Some(Packet {
                        track: index,
                        pts,
                        lasts,
                        key: chunk.key,
                        data,
                    }));
                }
                Err(Fault::End) => {}
                Err(other) => return Err(other),
            }
        }
    }

    fn seek(&mut self, at: Micros) -> Read_<()> {
        let find = |line: &Line, by: Micros| {
            let upto = line
                .chunks
                .partition_point(|chunk| line.time(chunk.before) <= by);
            line.chunks[..upto]
                .iter()
                .rposition(|chunk| chunk.key)
                .unwrap_or(0)
        };
        let mut from = at;
        if let Some(line) = self.lines.get_mut(self.lead) {
            line.next = find(line, at);
            from = line
                .chunks
                .get(line.next)
                .map_or(at, |chunk| line.time(chunk.before));
        }
        for (_, line) in self
            .lines
            .iter_mut()
            .enumerate()
            .filter(|(i, _)| *i != self.lead)
        {
            line.next = find(line, from);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunks_belong_to_the_stream_they_name() {
        assert_eq!(stream(b"01wb"), Some(1));
        assert_eq!(stream(b"12dc"), Some(12));
        assert_eq!(stream(b"ix00"), None);
        assert_eq!(stream(b""), None);
    }

    #[test]
    fn a_list_stops_at_a_chunk_that_overruns_it() {
        let list = [&b"strh\x02\0\0\0ab"[..], b"strf\xFF\0\0\0a"].concat();
        assert_eq!(Chunks(&list).collect::<Vec<_>>(), [(*b"strh", &b"ab"[..])]);
    }

    #[test]
    fn codecs_go_by_their_letters() {
        assert_eq!(codec(*b"xvid"), VideoCodec::Mpeg4);
        assert_eq!(codec(*b"h264"), VideoCodec::H264);
        assert_eq!(sound_codec(1, 24), AudioCodec::Pcm(Pcm::Int(3, false)));
        assert_eq!(sound_codec(0x55, 0), AudioCodec::Mp3);
    }
}
