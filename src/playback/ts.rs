// MPEG transport streams, as cameras, Blu-rays and broadcast recordings have them: 188-byte packets, each a slice of
// one stream. There's no index, so seeking halves the file until it finds the time.
use std::collections::VecDeque;

use super::{
    demux::{
        Audio, AudioCodec, Color, Demuxer, Info, Kind, Micros, Packet, SECOND, Track, Video,
        VideoCodec,
    },
    nal::{Family, Framing, units},
    source::{Fault, Read_, Reader, bad},
};

const MAX_UNIT: usize = 32 << 20;
// How far in to look for the tables and the first picture's size.
const PROBE: u64 = 8 << 20;
const TAIL: u64 = 2 << 20;
// Times are 33 bits of a 90 kHz clock, and go round once a day.
const TURN: i64 = 1 << 33;
const MAX_LINES: usize = 32;

struct Line {
    pid: u16,
    body: Vec<u8>,
    pts: Option<i64>,
    key: bool,
    // The unit's own length when it gives one; video needn't.
    length: Option<usize>,
    counter: Option<u8>,
    // A piece went missing: what's collected can't be trusted.
    broken: bool,
}

pub struct Ts {
    reader: Reader,
    info: Info,
    lines: Vec<Line>,
    wanted: Vec<bool>,
    stride: u64,
    first: u64,
    programme: Option<u16>,
    tables: bool,
    // The first time seen, which the clock's turns are counted from.
    zero: Option<i64>,
    ready: VecDeque<Packet>,
    lead: usize,
}

impl Ts {
    pub fn open(reader: Reader, stride: usize, first: usize) -> Read_<Self> {
        let mut this = Self {
            reader,
            info: Info::default(),
            lines: Vec::new(),
            wanted: Vec::new(),
            stride: stride as u64,
            first: first as u64,
            programme: None,
            tables: false,
            zero: None,
            ready: VecDeque::new(),
            lead: 0,
        };
        while !this.tables && this.reader.pos() < PROBE && this.step()? {}
        if this.info.tracks.is_empty() {
            return bad("this transport stream, which names no tracks");
        }
        this.wanted = vec![true; this.lines.len()];
        this.lead = this
            .info
            .tracks
            .iter()
            .position(|track| matches!(track.kind, Kind::Video(_)))
            .unwrap_or(0);
        this.reader.seek(0);
        this.measure()?;
        this.info.end = this.last_time()?.max(this.info.start);
        this.restart(0);
        Ok(this)
    }

    // The first picture's size and time.
    fn measure(&mut self) -> Read_<()> {
        let mut start = Micros::MAX;
        while self.reader.pos() < PROBE {
            let Some(packet) = self.next()? else { break };
            start = start.min(packet.pts);
            let Kind::Video(video) = &mut self.info.tracks[packet.track].kind else {
                continue;
            };
            let Some(family) = family(&video.codec) else {
                break;
            };
            let sequence = units(&packet.data, Framing::StartCodes)
                .into_iter()
                .filter(|unit| family.is_sequence(unit))
                .find_map(|unit| family.sequence(unit));
            if let Some(sequence) = sequence {
                (video.width, video.height, video.pixel, video.color) = (
                    sequence.width,
                    sequence.height,
                    sequence.pixel,
                    sequence.color,
                );
                break;
            }
        }
        self.info.start = if start == Micros::MAX { 0 } else { start };
        Ok(())
    }

    fn last_time(&mut self) -> Read_<Micros> {
        let mut last = 0;
        self.restart(self.reader.len().saturating_sub(TAIL));
        while let Some(packet) = self.next()? {
            last = last.max(packet.pts + packet.lasts);
        }
        Ok(last)
    }

    // Goes to the packet boundary at or after `at` and forgets what was half read.
    fn restart(&mut self, at: u64) {
        self.reader.seek(at.div_ceil(self.stride) * self.stride);
        self.ready.clear();
        for line in &mut self.lines {
            line.body.clear();
            (line.pts, line.counter, line.broken, line.length) = (None, None, true, None);
        }
    }

    // Takes in one packet; false at the end.
    fn step(&mut self) -> Read_<bool> {
        let at = self.reader.pos();
        if at + self.first + 188 > self.reader.len() {
            return Ok(false);
        }
        self.reader.seek(at + self.first);
        let packet: [u8; 188] = self.reader.array()?;
        self.reader.seek(at + self.stride);
        if packet[0] != 0x47 {
            // Bytes were lost: find where packets line up again.
            for skip in 1..self.stride {
                let mut lines_up = true;
                for n in 0..3 {
                    self.reader.seek(at + skip + self.first + n * self.stride);
                    lines_up &= self.reader.left() == 0 || self.reader.u8()? == 0x47;
                }
                if lines_up {
                    self.reader.seek(at + skip);
                    return Ok(true);
                }
            }
            self.reader.seek(at + self.stride);
            return Ok(true);
        }
        let starts = packet[1] & 0x40 != 0;
        let pid = u16::from_be_bytes([packet[1] & 0x1F, packet[2]]);
        let (adapts, carries) = (packet[3] & 0x20 != 0, packet[3] & 0x10 != 0);
        // Scrambled, damaged or empty.
        if packet[3] & 0xC0 != 0 || packet[1] & 0x80 != 0 || !carries {
            return Ok(true);
        }
        let from = if adapts {
            5 + usize::from(packet[4])
        } else {
            4
        };
        let random = adapts && packet[4] > 0 && packet[5] & 0x40 != 0;
        let Some(body) = packet.get(from..).filter(|body| !body.is_empty()) else {
            return Ok(true);
        };
        if pid == 0 || Some(pid) == self.programme {
            if starts && !self.tables {
                self.table(pid, body);
            }
            return Ok(true);
        }
        let Some(index) = self.lines.iter().position(|line| line.pid == pid) else {
            return Ok(true);
        };
        if !self.wanted.is_empty() && !self.wanted[index] {
            return Ok(true);
        }
        let counter = packet[3] & 15;
        let line = &mut self.lines[index];
        let expected = line.counter.replace(counter).map(|last| (last + 1) & 15);
        if expected.is_some_and(|expected| expected != counter) && !starts {
            if expected == Some((counter + 1) & 15) {
                return Ok(true);
            }
            line.broken = true;
        }
        if starts {
            self.finish(index);
            self.begin(index, body, random);
        } else if self.lines[index].body.len() + body.len() <= MAX_UNIT {
            self.lines[index].body.extend_from_slice(body);
        }
        if self.lines[index]
            .length
            .is_some_and(|length| self.lines[index].body.len() >= length)
        {
            self.finish(index);
        }
        Ok(true)
    }

    fn begin(&mut self, index: usize, body: &[u8], random: bool) {
        let line = &mut self.lines[index];
        line.broken = true;
        if body.len() < 9 || body[..3] != [0, 0, 1] {
            return;
        }
        let length = usize::from(u16::from_be_bytes([body[4], body[5]]));
        let head = 9 + usize::from(body[8]);
        if body.len() < head {
            return;
        }
        line.pts = (body[7] & 0x80 != 0)
            .then(|| body.get(9..14).map(stamp))
            .flatten();
        line.length = (length > 0).then(|| (length + 6).saturating_sub(head));
        line.key = random;
        line.broken = false;
        line.body = body[head..].to_vec();
    }

    fn finish(&mut self, index: usize) {
        let line = &mut self.lines[index];
        let (mut data, broken) = (
            std::mem::take(&mut line.body),
            std::mem::replace(&mut line.broken, true),
        );
        if let Some(length) = line.length.take() {
            data.truncate(length);
        }
        let (Some(pts), false, false) = (line.pts.take(), broken, data.is_empty()) else {
            return;
        };
        let zero = *self.zero.get_or_insert(pts);
        // The nearest turn of the clock to the first time.
        let since = (pts - zero + TURN / 2).rem_euclid(TURN) - TURN / 2;
        let pts = (zero + since) * 100 / 9;
        let key = match &self.info.tracks[index].kind {
            Kind::Video(video) => {
                self.lines[index].key
                    || family(&video.codec).is_none_or(|family| {
                        units(&data, Framing::StartCodes)
                            .iter()
                            .any(|unit| family.starts(unit))
                    })
            }
            _ => true,
        };
        self.ready.push_back(Packet {
            track: index,
            pts,
            lasts: 0,
            key,
            data,
        });
    }

    fn table(&mut self, pid: u16, body: &[u8]) {
        let Some(section) = body.get(1 + usize::from(body[0])..) else {
            return;
        };
        let Some(head) = section.get(..12) else {
            return;
        };
        let length = usize::from(u16::from_be_bytes([head[1] & 15, head[2]]));
        // The checksum's 4 bytes end it.
        let Some(section) = section.get(..(3 + length).saturating_sub(4)) else {
            return;
        };
        if pid == 0 {
            let programmes = section.get(8..).unwrap_or_default().as_chunks::<4>().0;
            self.programme = programmes
                .iter()
                .find(|row| row[..2] != [0, 0])
                .map(|row| u16::from_be_bytes([row[2] & 0x1F, row[3]]));
            return;
        }
        if head[0] != 2 {
            return;
        }
        let mut at = 12 + usize::from(u16::from_be_bytes([head[10] & 15, head[11]]));
        while let Some(row) = section.get(at..at + 5) {
            let size = usize::from(u16::from_be_bytes([row[3] & 15, row[4]]));
            let notes = section.get(at + 5..at + 5 + size).unwrap_or_default();
            at += 5 + size;
            let kind = kind(row[0], notes);
            if self.lines.len() < MAX_LINES {
                let pid = u16::from_be_bytes([row[1] & 0x1F, row[2]]);
                self.lines.push(Line {
                    pid,
                    body: Vec::new(),
                    pts: None,
                    key: false,
                    length: None,
                    counter: None,
                    broken: true,
                });
                let language = note(notes, 0x0A)
                    .and_then(|body| String::from_utf8(body.get(..3)?.to_vec()).ok())
                    .filter(|l| l != "und" && l.chars().all(|c| c.is_ascii_alphabetic()));
                self.info.tracks.push(Track {
                    kind,
                    default: true,
                    forced: false,
                    title: None,
                    language,
                });
            }
        }
        self.tables = !self.lines.is_empty();
    }

    // The first video packet's time at or after a place.
    fn time_at(&mut self, at: u64) -> Read_<Option<Micros>> {
        self.restart(at);
        while self.reader.pos() < at + PROBE {
            match self.next()? {
                Some(packet) if packet.track == self.lead => return Ok(Some(packet.pts)),
                Some(_) => {}
                None => break,
            }
        }
        Ok(None)
    }
}

fn family(codec: &VideoCodec) -> Option<Family> {
    match codec {
        VideoCodec::H264 => Some(Family::H264),
        VideoCodec::Hevc => Some(Family::Hevc),
        _ => None,
    }
}

fn stamp(b: &[u8]) -> i64 {
    i64::from(b[0] >> 1 & 7) << 30
        | i64::from(b[1]) << 22
        | i64::from(b[2] >> 1) << 15
        | i64::from(b[3]) << 7
        | i64::from(b[4] >> 1)
}

fn note(notes: &[u8], tag: u8) -> Option<&[u8]> {
    let mut rest = notes;
    while let [found, size, after @ ..] = rest {
        let body = after.get(..usize::from(*size))?;
        if *found == tag {
            return Some(body);
        }
        rest = &after[body.len()..];
    }
    None
}

fn kind(number: u8, notes: &[u8]) -> Kind {
    let video = |codec| {
        Kind::Video(Video {
            codec,
            width: 0,
            height: 0,
            pixel: (1, 1),
            rotation: 0,
            color: Color::default(),
            setup: Vec::new(),
            stored_order: false,
        })
    };
    // The rate and channels are in every frame.
    let audio = |codec| {
        Kind::Audio(Audio {
            codec,
            rate: 48_000,
            channels: 2,
            setup: Vec::new(),
        })
    };
    match number {
        1 | 2 => video(VideoCodec::Mpeg2),
        0x10 => video(VideoCodec::Mpeg4),
        0x1B => video(VideoCodec::H264),
        0x24 => video(VideoCodec::Hevc),
        3 | 4 => audio(AudioCodec::Mp2),
        0x0F => audio(AudioCodec::Aac),
        0x81 | 0x87 | 0x84 => audio(AudioCodec::Ac3),
        0x82 | 0x85 | 0x86 => audio(AudioCodec::Other("DTS".into())),
        0x83 => audio(AudioCodec::Other("Dolby TrueHD".into())),
        0x80 => audio(AudioCodec::Other("Blu-ray PCM".into())),
        0x11 => audio(AudioCodec::Other("AAC in LATM".into())),
        6 if note(notes, 0x6A).or(note(notes, 0x7A)).is_some() => audio(AudioCodec::Ac3),
        6 if note(notes, 5) == Some(b"HEVC") => video(VideoCodec::Hevc),
        6 if note(notes, 0x7B).is_some() => audio(AudioCodec::Other("DTS".into())),
        _ => Kind::Ignored,
    }
}

impl Demuxer for Ts {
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
            if let Some(packet) = self.ready.pop_front() {
                return Ok(Some(packet));
            }
            match self.step() {
                Ok(true) => {}
                Ok(false) | Err(Fault::End) => {
                    (0..self.lines.len()).for_each(|index| self.finish(index));
                    if self.ready.is_empty() {
                        return Ok(None);
                    }
                }
                Err(other) => return Err(other),
            }
        }
    }

    fn seek(&mut self, at: Micros) -> Read_<()> {
        let len = self.reader.len();
        for early in [SECOND, 5 * SECOND, 20 * SECOND] {
            let aim = at - early;
            if aim <= self.info.start {
                break;
            }
            let (mut low, mut high) = (0, len);
            while high - low > 256 << 10 {
                let middle = low + (high - low) / 2;
                match self.time_at(middle)? {
                    Some(time) if time <= aim => low = middle,
                    _ => high = middle,
                }
            }
            // Only a place with a keyframe between it and the time will do.
            self.restart(low);
            loop {
                match self.next()? {
                    Some(packet) if packet.track == self.lead && packet.pts > at => break,
                    Some(packet) if packet.track == self.lead && packet.key => {
                        self.restart(low);
                        return Ok(());
                    }
                    Some(_) => {}
                    None => break,
                }
            }
        }
        self.restart(0);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stamps_unpack() {
        assert_eq!(stamp(&[0x21, 0, 5, 0xBF, 0x21]), 90_000);
    }

    #[test]
    fn notes_are_found_by_tag() {
        assert_eq!(
            note(&[5, 4, b'H', b'E', b'V', b'C', 0x6A, 0], 0x6A),
            Some(&[][..])
        );
        assert_eq!(note(&[5, 200, 1], 5), None);
    }
}
