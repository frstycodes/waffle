// Matroska and WebM (RFC 9559): nested elements, each an id, a size and a body. Clusters are read flat, element by
// element, so files still being written (sizes left open, no index, no length) play too.
use std::collections::VecDeque;

use super::{
    demux::{Demuxer, Info, Kind, Micros, Packet, SECOND, TextCodec, Track},
    mkv_entry::{picture, sound},
    source::{Fault, Read_, Reader, bad},
};

const SEGMENT: u32 = 0x1853_8067;
const SEEK_HEAD: u32 = 0x114D_9B74;
const INFO: u32 = 0x1549_A966;
const TRACKS: u32 = 0x1654_AE6B;
const CUES: u32 = 0x1C53_BB6B;
const CLUSTER: u32 = 0x1F43_B675;
const TIMESTAMP: u32 = 0xE7;
const SIMPLE_BLOCK: u32 = 0xA3;
const BLOCK_GROUP: u32 = 0xA0;

// How far to look for the next cluster when there's no index or the file is damaged.
const SEARCH: u64 = 8 << 20;
const MAX_TRACKS: usize = 128;
const MAX_FRAME: usize = 64 << 20;

pub struct Matroska {
    reader: Reader,
    info: Info,
    lines: Vec<Line>,
    // The video track seeking goes by, if there is one.
    lead: Option<u64>,
    wanted: Vec<bool>,
    // Nanoseconds per timestamp tick.
    scale: u64,
    body: u64,
    end: u64,
    first_cluster: u64,
    // (time, cluster's place), sorted.
    cues: Vec<(Micros, u64)>,
    cluster_at: i64,
    ready: VecDeque<Packet>,
}

// What a track's packets need that players of it don't.
#[derive(Clone, Default)]
struct Line {
    number: u64,
    // Nanoseconds a packet lasts, when they're all alike.
    each: u64,
    // Opus's run-in, taken off every time.
    delay: u64,
    packing: Packing,
}

#[derive(Clone, Default)]
enum Packing {
    #[default]
    None,
    Zlib,
    // Bytes every frame starts with, stored once.
    Head(Vec<u8>),
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Element {
    id: u32,
    // None when the size is left open.
    size: Option<u64>,
}

fn element(reader: &mut Reader) -> Read_<Element> {
    let first = reader.u8()?;
    let id_len = first.leading_zeros() as usize + 1;
    if id_len > 4 {
        return bad("damaged Matroska file");
    }
    let mut id = u32::from(first);
    for _ in 1..id_len {
        id = id << 8 | u32::from(reader.u8()?);
    }
    let first = reader.u8()?;
    let len = first.leading_zeros() as usize + 1;
    if len > 8 {
        return bad("damaged Matroska file");
    }
    let mut size = u64::from(first) & ((1 << (8 - len)) - 1);
    let mut open = size == (1 << (8 - len)) - 1;
    for _ in 1..len {
        let byte = reader.u8()?;
        open &= byte == 0xFF;
        size = size << 8 | u64::from(byte);
    }
    Ok(Element {
        id,
        size: (!open).then_some(size),
    })
}

// An element's children, out of a body already read.
pub struct Children<'a>(pub &'a [u8]);

impl<'a> Iterator for Children<'a> {
    type Item = (u32, &'a [u8]);

    fn next(&mut self) -> Option<Self::Item> {
        let (id, id_len) = number(self.0, false, 4)?;
        let (size, size_len) = number(&self.0[id_len..], true, 8)?;
        let from = id_len + size_len;
        let body = self
            .0
            .get(from..from.checked_add(usize::try_from(size).ok()?)?)?;
        self.0 = &self.0[from + body.len()..];
        Some((id as u32, body))
    }
}

// A number whose first byte's leading zeros say its length, which `strip` takes off the value.
fn number(data: &[u8], strip: bool, max: usize) -> Option<(u64, usize)> {
    let first = *data.first()?;
    let len = first.leading_zeros() as usize + 1;
    if len > max || data.len() < len {
        return None;
    }
    let head = if strip {
        u64::from(first) & ((1 << (8 - len)) - 1)
    } else {
        u64::from(first)
    };
    Some((
        data[1..len]
            .iter()
            .fold(head, |n, b| n << 8 | u64::from(*b)),
        len,
    ))
}

pub fn unsigned(body: &[u8]) -> u64 {
    body.iter().take(8).fold(0, |n, b| n << 8 | u64::from(*b))
}

pub fn float(body: &[u8]) -> f64 {
    match body.len() {
        4 => f64::from(f32::from_be_bytes(body.try_into().expect("4 bytes"))),
        8 => f64::from_be_bytes(body.try_into().expect("8 bytes")),
        _ => 0.,
    }
}

fn text(body: &[u8]) -> String {
    String::from_utf8_lossy(body)
        .trim_end_matches('\0')
        .to_owned()
}

impl Matroska {
    pub fn open(mut reader: Reader) -> Read_<Self> {
        let ebml = element(&mut reader)?;
        reader.seek(reader.pos() + ebml.size.unwrap_or(0));
        let segment = loop {
            let found = element(&mut reader)?;
            if found.id == SEGMENT {
                break found;
            }
            let Some(size) = found.size else {
                return bad("damaged Matroska file");
            };
            reader.seek(reader.pos().saturating_add(size));
        };
        let body = reader.pos();
        let end = segment
            .size
            .map_or(reader.len(), |size| body.saturating_add(size))
            .min(reader.len());
        let mut this = Self {
            reader,
            info: Info::default(),
            lines: Vec::new(),
            lead: None,
            wanted: Vec::new(),
            scale: 1_000_000,
            body,
            end,
            first_cluster: end,
            cues: Vec::new(),
            cluster_at: 0,
            ready: VecDeque::new(),
        };
        let (mut elsewhere, mut length) = (Vec::new(), 0.);
        this.read_heads(&mut elsewhere, &mut length)?;
        for (id, at) in elsewhere {
            let missing = match id {
                TRACKS => this.lines.is_empty(),
                CUES => this.cues.is_empty(),
                _ => false,
            };
            if missing {
                this.reader.seek(at);
                // An index that can't be read only makes seeking slower.
                match element(&mut this.reader) {
                    Ok(Element {
                        id: found,
                        size: Some(size),
                    }) if found == id => {
                        if let Err(Fault::Stopped) = this.head(id, size, &mut Vec::new(), &mut length) {
                            return Err(Fault::Stopped);
                        }
                    }
                    Err(Fault::Stopped) => return Err(Fault::Stopped),
                    _ => {}
                }
            }
        }
        if this.lines.is_empty() {
            return bad("this Matroska file, which names no tracks");
        }
        this.cues.sort_unstable();
        this.wanted = vec![true; this.lines.len()];
        this.info.end = this.micros(length as i64);
        this.reader.seek(this.first_cluster);
        this.info.start = this.first_time()?;
        if this.info.end <= this.info.start {
            this.info.end = this.last_time()?;
        }
        this.seek(this.info.start)?;
        Ok(this)
    }

    // Everything ahead of the first cluster.
    fn read_heads(&mut self, elsewhere: &mut Vec<(u32, u64)>, length: &mut f64) -> Read_<()> {
        while self.reader.pos() < self.end {
            let at = self.reader.pos();
            let found = element(&mut self.reader)?;
            if found.id == CLUSTER {
                self.first_cluster = at;
                return Ok(());
            }
            let Some(size) = found.size else {
                return bad("damaged Matroska file");
            };
            self.head(found.id, size, elsewhere, length)?;
        }
        Ok(())
    }

    fn head(
        &mut self,
        id: u32,
        size: u64,
        elsewhere: &mut Vec<(u32, u64)>,
        length: &mut f64,
    ) -> Read_<()> {
        if ![SEEK_HEAD, INFO, TRACKS, CUES].contains(&id) {
            self.reader.seek(self.reader.pos().saturating_add(size));
            return Ok(());
        }
        let body = self.reader.bytes(size)?;
        match id {
            SEEK_HEAD => {
                for (_, seek) in Children(&body).filter(|(id, _)| *id == 0x4DBB).take(64) {
                    let (mut to, mut at) = (0, None);
                    for (id, body) in Children(seek) {
                        match id {
                            0x53AB => to = unsigned(body) as u32,
                            0x53AC => at = Some(unsigned(body)),
                            _ => {}
                        }
                    }
                    elsewhere.extend(at.map(|at| (to, self.body.saturating_add(at))));
                }
            }
            INFO => {
                for (id, body) in Children(&body) {
                    match id {
                        0x2AD7B1 => self.scale = unsigned(body).max(1),
                        0x4489 => *length = float(body).clamp(0., 1e15),
                        _ => {}
                    }
                }
            }
            TRACKS => {
                for (_, entry) in Children(&body)
                    .filter(|(id, _)| *id == 0xAE)
                    .take(MAX_TRACKS)
                {
                    let (line, track) = track(entry);
                    if self.lead.is_none() && matches!(track.kind, Kind::Video(_)) {
                        self.lead = Some(line.number);
                    }
                    self.lines.push(line);
                    self.info.tracks.push(track);
                }
            }
            _ => self.cues = self.read_cues(&body),
        }
        Ok(())
    }

    fn read_cues(&self, body: &[u8]) -> Vec<(Micros, u64)> {
        let mut out = Vec::new();
        for (_, point) in Children(body).filter(|(id, _)| *id == 0xBB) {
            let (mut time, mut places) = (0, Vec::new());
            for (id, body) in Children(point) {
                match id {
                    0xB3 => time = unsigned(body),
                    0xB7 => {
                        let (mut track, mut at) = (0, None);
                        for (id, body) in Children(body) {
                            match id {
                                0xF7 => track = unsigned(body),
                                0xF1 => at = Some(unsigned(body)),
                                _ => {}
                            }
                        }
                        places.extend(at.map(|at| (track, at)));
                    }
                    _ => {}
                }
            }
            let place = places
                .iter()
                .find(|(track, _)| Some(*track) == self.lead)
                .or(places.first().filter(|_| self.lead.is_none()));
            out.extend(
                place.map(|(_, at)| (self.micros(time as i64), self.body.saturating_add(*at))),
            );
        }
        out
    }

    fn micros(&self, ticks: i64) -> Micros {
        (i128::from(ticks) * i128::from(self.scale) / 1000).clamp(0, i128::from(i64::MAX / 4))
            as Micros
    }

    // The earliest time among the first cluster's opening packets.
    fn first_time(&mut self) -> Read_<Micros> {
        let mut first = Micros::MAX;
        for _ in 0..16 {
            match self.next() {
                Ok(Some(packet)) => first = first.min(packet.pts),
                Err(Fault::Stopped) => return Err(Fault::Stopped),
                _ => break,
            }
        }
        Ok(if first == Micros::MAX {
            0
        } else {
            first.max(0)
        })
    }

    // Where a file that doesn't say its length ends: the last packet near its end.
    fn last_time(&mut self) -> Read_<Micros> {
        let mut from = self.end.saturating_sub(SEARCH / 2).max(self.first_cluster);
        let mut last = self.info.start;
        while let Some(at) = self.cluster_from(from)? {
            self.reader.seek(at);
            self.ready.clear();
            loop {
                match self.next() {
                    Ok(Some(packet)) => last = last.max(packet.pts + packet.lasts),
                    Err(Fault::Stopped) => return Err(Fault::Stopped),
                    _ => break,
                }
            }
            from = self.reader.pos().max(at + 4);
        }
        Ok(last)
    }

    // The first cluster at or after `from`, found by its id, which hardly ever turns up by chance; one that does
    // lacks the timestamp every cluster opens with.
    fn cluster_from(&mut self, from: u64) -> Read_<Option<u64>> {
        let mut window: Vec<u8> = Vec::new();
        let mut at = from;
        while at < self.end && at < from.saturating_add(SEARCH) {
            self.reader.seek(at + window.len() as u64);
            let more = (64 << 10).min(self.end.saturating_sub(self.reader.pos()));
            window.extend(self.reader.bytes(more)?);
            for i in 0..window.len().saturating_sub(3) {
                if window[i..i + 4] == CLUSTER.to_be_bytes() {
                    self.reader.seek(at + i as u64);
                    if self.is_cluster()? {
                        return Ok(Some(at + i as u64));
                    }
                }
            }
            if more == 0 {
                break;
            }
            let keep = window.len().saturating_sub(3);
            window.drain(..keep);
            at += keep as u64;
        }
        Ok(None)
    }

    fn is_cluster(&mut self) -> Read_<bool> {
        let mut look = || -> Read_<bool> {
            element(&mut self.reader)?;
            // A CRC, or older files' own notes, may come before the timestamp.
            for _ in 0..4 {
                let child = element(&mut self.reader)?;
                match (child.id, child.size) {
                    (TIMESTAMP, Some(1..=8)) => return Ok(true),
                    (0xBF | 0xEC | 0x5854 | 0xA7 | 0xAB, Some(size)) => {
                        self.reader.seek(self.reader.pos().saturating_add(size))
                    }
                    _ => return Ok(false),
                }
            }
            Ok(false)
        };
        match look() {
            Err(Fault::Stopped) => Err(Fault::Stopped),
            found => Ok(found.unwrap_or(false)),
        }
    }

    // Without an index: halves the stretch the time could be in until a cluster just before it is found.
    fn hunt(&mut self, at: Micros) -> Read_<u64> {
        let (mut low, mut high) = (self.first_cluster, self.end);
        while high.saturating_sub(low) > 256 << 10 {
            let middle = low + (high - low) / 2;
            let Some(cluster) = self.cluster_from(middle)?.filter(|cluster| *cluster < high) else {
                high = middle;
                continue;
            };
            self.reader.seek(cluster);
            element(&mut self.reader)?;
            let mut time = 0;
            for _ in 0..4 {
                let child = element(&mut self.reader)?;
                let body = self.reader.bytes(child.size.unwrap_or(0).min(1 << 16))?;
                if child.id == TIMESTAMP {
                    time = unsigned(&body);
                    break;
                }
            }
            // A keyframe may be a cluster or two back, so aim a little early.
            if self.micros(time as i64) + 2 * SECOND <= at {
                low = cluster
            } else {
                high = middle
            }
        }
        Ok(low)
    }

    fn block(&mut self, body: &[u8], key: Option<bool>, lasts: Option<u64>) -> Option<()> {
        let (number, len) = number(body, true, 8)?;
        let index = self.lines.iter().position(|line| line.number == number)?;
        if !self.wanted[index] {
            return Some(());
        }
        let line = self.lines[index].clone();
        let head = body.get(len..len + 3)?;
        let ticks = i64::from(i16::from_be_bytes([head[0], head[1]]));
        let frames = frames(&body[len + 3..], head[2] >> 1 & 3)?;
        let key = key.unwrap_or(head[2] & 0x80 != 0);
        let start = i128::from(self.cluster_at.saturating_add(ticks)) * i128::from(self.scale)
            - i128::from(line.delay);
        let each = lasts.map_or(line.each, |ticks| {
            ticks.saturating_mul(self.scale) / frames.len().max(1) as u64
        });
        for (n, frame) in frames.into_iter().enumerate() {
            let pts = ((start + n as i128 * i128::from(each)) / 1000)
                .clamp(i128::from(i64::MIN / 4), i128::from(i64::MAX / 4))
                as Micros;
            let data = match &line.packing {
                Packing::None => frame.to_vec(),
                Packing::Zlib => {
                    miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(frame, MAX_FRAME)
                        .ok()?
                }
                Packing::Head(head) => [head, frame].concat(),
            };
            self.ready.push_back(Packet {
                track: index,
                pts,
                lasts: (each / 1000) as Micros,
                key,
                data,
            });
        }
        Some(())
    }
}

// A block's frames: one, or several sharing it, their sizes given one of three ways.
fn frames(data: &[u8], lacing: u8) -> Option<Vec<&[u8]>> {
    if lacing == 0 {
        return Some(vec![data]);
    }
    let count = usize::from(*data.first()?) + 1;
    let mut rest = &data[1..];
    let mut sizes = Vec::with_capacity(count);
    match lacing {
        // Xiph's: bytes added up until one is short of 255.
        1 => {
            for _ in 1..count {
                let mut size = 0;
                loop {
                    let byte = *rest.first()?;
                    rest = &rest[1..];
                    size += usize::from(byte);
                    if byte < 255 {
                        break;
                    }
                }
                sizes.push(size);
            }
        }
        // All alike.
        2 => sizes = vec![rest.len() / count; count - 1],
        // The first size, then each one's difference from the last.
        _ => {
            let mut size = 0i64;
            for n in 1..count {
                let (value, len) = number(rest, true, 8)?;
                rest = &rest[len..];
                size = if n == 1 {
                    value as i64
                } else {
                    size + value as i64 - ((1i64 << (7 * len - 1)) - 1)
                };
                sizes.push(usize::try_from(size).ok()?);
            }
        }
    }
    let mut out = Vec::with_capacity(count);
    for size in sizes {
        out.push(rest.get(..size)?);
        rest = &rest[size..];
    }
    out.push(rest);
    Some(out)
}

impl Demuxer for Matroska {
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
            let at = self.reader.pos();
            if at >= self.end {
                return Ok(None);
            }
            let step = element(&mut self.reader).and_then(|found| match (found.id, found.size) {
                (CLUSTER | SEGMENT, _) => Ok(()),
                (TIMESTAMP, Some(size @ 0..=8)) => {
                    self.cluster_at = unsigned(&self.reader.bytes(size)?) as i64;
                    Ok(())
                }
                (SIMPLE_BLOCK, Some(size)) => {
                    let body = self.reader.bytes(size)?;
                    _ = self.block(&body, None, None);
                    Ok(())
                }
                (BLOCK_GROUP, Some(size)) => {
                    let body = self.reader.bytes(size)?;
                    let (mut block, mut lasts, mut key) = (None, None, true);
                    for (id, body) in Children(&body) {
                        match id {
                            0xA1 => block = Some(body),
                            0x9B => lasts = Some(unsigned(body)),
                            0xFB => key = false,
                            _ => {}
                        }
                    }
                    _ = block.and_then(|block| self.block(block, Some(key), lasts));
                    Ok(())
                }
                (id, Some(size)) if is_known(id) => {
                    self.reader.seek(self.reader.pos().saturating_add(size));
                    Ok(())
                }
                _ => bad("damaged"),
            });
            match step {
                Ok(()) => {}
                Err(Fault::Bad(why)) if why == "damaged" || why.starts_with("damaged") => {
                    match self.cluster_from(at + 1)? {
                        Some(cluster) => self.reader.seek(cluster),
                        None => return Ok(None),
                    }
                }
                // Cut short, as a download that stopped or a recording that crashed is.
                Err(Fault::End) => return Ok(None),
                Err(other) => return Err(other),
            }
        }
    }

    fn seek(&mut self, at: Micros) -> Read_<()> {
        self.ready.clear();
        let to = match self.cues.partition_point(|(time, _)| *time <= at) {
            0 if self.cues.is_empty() && at > self.info.start => self.hunt(at)?,
            0 => self.first_cluster,
            n => self.cues[n - 1].1,
        };
        self.reader.seek(to);
        Ok(())
    }
}

// Ids that may turn up between or inside clusters. Anything else means the reader has lost its place.
fn is_known(id: u32) -> bool {
    matches!(
        id,
        0xEC | 0xBF | 0x5854 | 0xA7 | 0xAB | 0xAF | 0x1254_C367 | 0x1043_A770 | 0x1941_A469
    ) || [SEEK_HEAD, INFO, TRACKS, CUES].contains(&id)
}

fn track(entry: &[u8]) -> (Line, Track) {
    let mut line = Line::default();
    let (mut kind, mut codec, mut setup) = (0, String::new(), Vec::new());
    let (mut video, mut audio) = (&[][..], &[][..]);
    let mut out = Track {
        kind: Kind::Ignored,
        default: true,
        forced: false,
        title: None,
        language: None,
    };
    let mut tagged = None;
    let mut readable = true;
    for (id, body) in Children(entry) {
        match id {
            0xD7 => line.number = unsigned(body),
            0x83 => kind = unsigned(body),
            0x88 => out.default = unsigned(body) != 0,
            0x55AA => out.forced = unsigned(body) != 0,
            0x86 => codec = text(body),
            0x63A2 => setup = body.to_vec(),
            0x23E383 => line.each = unsigned(body),
            0x56AA => line.delay = unsigned(body),
            0x536E => out.title = Some(text(body)).filter(|title| !title.is_empty()),
            0x22B59C => out.language = Some(text(body)),
            0x22B59D => tagged = Some(text(body)),
            0xE0 => video = body,
            0xE1 => audio = body,
            0x6D80 => match packing(body) {
                Some(packing) => line.packing = packing,
                None => readable = false,
            },
            _ => {}
        }
    }
    out.language = tagged.or(out.language).filter(|language| language != "und");
    out.kind = match kind {
        _ if !readable => Kind::Ignored,
        1 => Kind::Video(picture(&codec, setup, video)),
        2 => Kind::Audio(sound(&codec, setup, audio)),
        0x11 => match codec.as_str() {
            "S_TEXT/UTF8" | "S_TEXT/ASCII" => Kind::Text {
                codec: TextCodec::Srt,
                head: setup,
            },
            "S_TEXT/ASS" | "S_TEXT/SSA" | "S_ASS" | "S_SSA" => Kind::Text {
                codec: TextCodec::Ass,
                head: setup,
            },
            "S_TEXT/WEBVTT" | "D_WEBVTT/SUBTITLES" | "D_WEBVTT/CAPTIONS" => Kind::Text {
                codec: TextCodec::WebVtt,
                head: setup,
            },
            _ => Kind::Ignored,
        },
        _ => Kind::Ignored,
    };
    (line, out)
}

// How the frames are packed; None for encryption and packings nobody uses.
fn packing(body: &[u8]) -> Option<Packing> {
    let mut out = Packing::None;
    for (_, encoding) in Children(body).filter(|(id, _)| *id == 0x6240) {
        let (mut encrypted, mut scope, mut compression) = (false, 1, None);
        for (id, body) in Children(encoding) {
            match id {
                0x5033 => encrypted = unsigned(body) == 1,
                0x5032 => scope = unsigned(body),
                0x5034 => compression = Some(body),
                _ => {}
            }
        }
        if encrypted {
            return None;
        }
        if scope & 1 == 0 {
            continue;
        }
        let (mut method, mut settings) = (0, Vec::new());
        for (id, body) in Children(compression.unwrap_or_default()) {
            match id {
                0x4254 => method = unsigned(body),
                0x4255 => settings = body.to_vec(),
                _ => {}
            }
        }
        out = match method {
            0 => Packing::Zlib,
            3 => Packing::Head(settings),
            _ => return None,
        };
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::playback::mkv_entry::ratio;

    #[test]
    fn numbers_say_their_own_length() {
        assert_eq!(number(&[0x81], true, 8), Some((1, 1)));
        assert_eq!(number(&[0x40, 0x02], true, 8), Some((2, 2)));
        assert_eq!(
            number(&[0x1F, 0x43, 0xB6, 0x75], false, 4),
            Some((u64::from(CLUSTER), 4))
        );
        assert_eq!(number(&[0x40], true, 8), None);
        assert_eq!(number(&[0], true, 8), None);
    }

    #[test]
    fn laced_frames_come_apart_every_way() {
        let xiph = [2, 1, 2, 9, 8, 8, 7, 7, 7];
        assert_eq!(frames(&xiph, 1).unwrap(), [&[9u8][..], &[8, 8], &[7, 7, 7]]);
        assert_eq!(
            frames(&[1, 9, 9, 8, 8], 2).unwrap(),
            [&[9u8, 9][..], &[8, 8]]
        );
        // Sizes 1, then +1, then the rest.
        let ebml = [2, 0x81, 0xC0, 9, 8, 8, 7];
        assert_eq!(frames(&ebml, 3).unwrap(), [&[9u8][..], &[8, 8], &[7]]);
        assert_eq!(frames(&[5, 255, 255], 1), None, "cut short");
        assert_eq!(frames(&[1, 0xFF], 3), None);
    }

    #[test]
    fn a_child_larger_than_its_parent_ends_the_list() {
        assert_eq!(
            Children(&[0xD7, 0x81, 5, 0x83, 0x85, 1]).collect::<Vec<_>>(),
            [(0xD7, &[5u8][..])]
        );
    }

    #[test]
    fn pixel_shapes_reduce() {
        assert_eq!(ratio(1024 * 576, 576 * 720), (64, 45));
        assert_eq!(ratio(0, 5), (1, 1));
    }
}
