// MP4 and QuickTime (ISO/IEC 14496-12): boxes inside boxes. The index may come before the media or after it, or be
// spread through the file in fragments, which are read as they're reached.
use super::{
    demux::{Demuxer, Info, Kind, Micros, Packet, Track},
    mp4_entry::{self, rotation, spelled},
    source::{Fault, Read_, Reader, bad},
};

const MAX_INDEX: u64 = 64 << 20;
// Samples held for one track: 90 hours at 60 pictures a second.
const MAX_SAMPLES: usize = 20_000_000;
// Uncompressed sound is indexed frame by frame; they're read this many at a time.
const SOUND_FRAMES: u32 = 4096;
const MAX_TRACKS: usize = 128;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Sample {
    at: u64,
    size: u32,
    // Ticks: when it's decoded, how much later it's shown, and how long it lasts.
    dts: i64,
    later: i32,
    lasts: u32,
    key: bool,
}

#[derive(Default)]
struct Line {
    id: u32,
    timescale: u64,
    // Added to every time, in ticks: what the edit list skips, or waits.
    shift: i64,
    samples: Vec<Sample>,
    next: usize,
    // A fragment's defaults: how long, how large, and flags.
    defaults: [u32; 3],
    // Where the next fragment's times carry on from when it doesn't say.
    follows: i64,
}

pub struct Mp4 {
    reader: Reader,
    info: Info,
    lines: Vec<Line>,
    wanted: Vec<bool>,
    fragmented: bool,
    // The next box to look at for fragments.
    ahead: u64,
    // Where fragments start: (time, place), sorted.
    fragments: Vec<(Micros, u64)>,
    lead: usize,
}

struct Header {
    kind: [u8; 4],
    body: u64,
    end: u64,
}

fn header(reader: &mut Reader) -> Read_<Header> {
    let at = reader.pos();
    let head: [u8; 8] = reader.array()?;
    let kind = head[4..].try_into().expect("4 bytes");
    let size = match u32::from_be_bytes(head[..4].try_into().expect("4 bytes")) {
        0 => reader.len() - at,
        1 => u64::from_be_bytes(reader.array()?),
        size => u64::from(size),
    };
    let body = reader.pos();
    if size < body - at {
        return bad("damaged MP4 file");
    }
    Ok(Header {
        kind,
        body,
        end: at.saturating_add(size),
    })
}

// The boxes in a body already read, stopping at the first that doesn't fit.
#[derive(Clone)]
pub struct Boxes<'a>(pub &'a [u8]);

impl<'a> Iterator for Boxes<'a> {
    type Item = ([u8; 4], &'a [u8]);

    fn next(&mut self) -> Option<Self::Item> {
        let head = self.0.get(..8)?;
        let kind = head[4..].try_into().expect("4 bytes");
        let (from, size) = match be32(self.0, 0) {
            0 => (8, self.0.len()),
            1 => (16, usize::try_from(be64(self.0, 8)?).ok()?),
            size => (8, size as usize),
        };
        let body = self.0.get(from..size)?;
        self.0 = &self.0[size..];
        Some((kind, body))
    }
}

pub fn child<'a>(body: &'a [u8], kind: &[u8; 4]) -> Option<&'a [u8]> {
    Boxes(body)
        .find(|(found, _)| found == kind)
        .map(|(_, body)| body)
}

fn path<'a>(body: &'a [u8], kinds: &[&[u8; 4]]) -> Option<&'a [u8]> {
    kinds.iter().try_fold(body, |body, kind| child(body, kind))
}

// Numbers at a place, zero past the end.
pub fn be16(data: &[u8], at: usize) -> u16 {
    data.get(at..at + 2)
        .map_or(0, |b| u16::from_be_bytes([b[0], b[1]]))
}

pub fn be32(data: &[u8], at: usize) -> u32 {
    data.get(at..at + 4)
        .map_or(0, |b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
}

fn be64(data: &[u8], at: usize) -> Option<u64> {
    data.get(at..at + 8)
        .map(|b| u64::from_be_bytes(b.try_into().expect("8 bytes")))
}

// A time that is 4 bytes in a version 0 box and 8 in a version 1.
fn long(data: &[u8], at: usize, wide: bool) -> u64 {
    if wide {
        be64(data, at).unwrap_or(0)
    } else {
        u64::from(be32(data, at))
    }
}

// The rows of a full box that counts them after its version and flags.
fn rows<const N: usize>(body: Option<&[u8]>) -> impl Iterator<Item = &[u8; N]> + Clone {
    let body = body.unwrap_or_default();
    body.get(8..)
        .unwrap_or_default()
        .as_chunks::<N>()
        .0
        .iter()
        .take(be32(body, 4) as usize)
}

impl Mp4 {
    pub fn open(mut reader: Reader) -> Read_<Self> {
        let mut index = None;
        let mut first_fragment = None;
        let mut at = 0;
        while at + 8 <= reader.len() {
            reader.seek(at);
            let found = match header(&mut reader) {
                Ok(found) => found,
                Err(Fault::Stopped) => return Err(Fault::Stopped),
                Err(_) => break,
            };
            match &found.kind {
                b"moov" => index = Some((found.body, found.end)),
                b"moof" => _ = first_fragment.get_or_insert(at),
                _ => {}
            }
            // Fragments follow the index; without any, the index is all there is.
            if index.is_some() && first_fragment.is_some() {
                break;
            }
            at = found.end;
            if let Some((_, end)) = index
                && at == end
            {
                // The first fragment, when there is one, comes shortly after the index.
                continue;
            }
        }
        let Some((body, end)) = index else {
            return bad("this MP4 file, which was cut off before its index");
        };
        reader.seek(body);
        if end - body > MAX_INDEX {
            return bad("this MP4 file, whose index is too large");
        }
        let moov = reader.bytes(end.min(reader.len()) - body)?;
        let movie = child(&moov, b"mvhd").unwrap_or_default();
        let wide = movie.first() == Some(&1);
        let movie_scale = u64::from(be32(movie, if wide { 20 } else { 12 })).max(1);
        let movie_length = long(movie, if wide { 24 } else { 16 }, wide);
        let mut this = Self {
            info: Info::default(),
            lines: Vec::new(),
            wanted: Vec::new(),
            fragmented: child(&moov, b"mvex").is_some(),
            ahead: first_fragment.unwrap_or(reader.len()),
            fragments: Vec::new(),
            lead: 0,
            reader,
        };
        for (_, trak) in Boxes(&moov)
            .filter(|(kind, _)| kind == b"trak")
            .take(MAX_TRACKS)
        {
            if let Some((line, track)) = this.track(trak, &moov, movie_scale) {
                this.lines.push(line);
                this.info.tracks.push(track);
            }
        }
        this.wanted = vec![true; this.lines.len()];
        this.lead = this
            .info
            .tracks
            .iter()
            .position(|track| matches!(track.kind, Kind::Video(_)))
            .unwrap_or(0);
        this.info.start = 0;
        // Without an edit list to say otherwise, the first picture is where the file starts.
        let firsts = this
            .info
            .tracks
            .iter()
            .zip(&this.lines)
            .filter(|(track, line)| {
                !matches!(track.kind, Kind::Ignored) && !line.samples.is_empty()
            });
        if let Some(first) = firsts
            .map(|(_, line)| {
                line.samples
                    .iter()
                    .take(32)
                    .map(|sample| line.time(sample))
                    .min()
                    .unwrap_or(0)
            })
            .min()
        {
            this.info.start = first.max(0);
        }
        let length = (u128::from(movie_length) * 1_000_000 / u128::from(movie_scale))
            .min(i64::MAX as u128 / 4) as Micros;
        let tracks_end = this
            .lines
            .iter()
            .zip(&this.info.tracks)
            .filter(|(_, track)| matches!(track.kind, Kind::Video(_) | Kind::Audio(_)))
            .filter_map(|(line, _)| line.end())
            .max();
        this.info.end = tracks_end
            .unwrap_or(0)
            .max(if this.fragmented { length } else { 0 });
        if this.fragmented {
            this.fragment_index()?;
        }
        Ok(this)
    }

    fn track(&self, trak: &[u8], moov: &[u8], movie_scale: u64) -> Option<(Line, Track)> {
        let mdia = child(trak, b"mdia")?;
        let (tkhd, mdhd) = (child(trak, b"tkhd")?, child(mdia, b"mdhd")?);
        let id = be32(tkhd, if tkhd.first() == Some(&1) { 20 } else { 12 });
        let wide = mdhd.first() == Some(&1);
        let timescale = u64::from(be32(mdhd, if wide { 20 } else { 12 })).max(1);
        let handler: [u8; 4] = child(mdia, b"hdlr")?.get(8..12)?.try_into().ok()?;
        let stbl = path(mdia, &[b"minf", b"stbl"])?;
        let entries = child(stbl, b"stsd")?.get(8..)?;
        // Players show one description; a file with several changes format part way, which nothing here follows.
        let (kind, entry) = Boxes(entries).next()?;
        let mut kind = mp4_entry::kind(&handler, kind, entry);
        if let Kind::Video(video) = &mut kind {
            video.rotation = rotation(tkhd);
            if (video.width, video.height) == (0, 0) {
                let wide = if tkhd.first() == Some(&1) { 12 } else { 0 };
                (video.width, video.height) =
                    (be32(tkhd, 76 + wide) >> 16, be32(tkhd, 80 + wide) >> 16);
            }
        }
        let frame = match &kind {
            Kind::Audio(sound) => match sound.codec {
                super::demux::AudioCodec::Pcm(pcm) => {
                    pcm.width() as u32 * u32::from(sound.channels)
                }
                _ => 0,
            },
            _ => 0,
        };
        let mut line = Line {
            id,
            timescale,
            shift: edits(path(trak, &[b"edts", b"elst"]), timescale, movie_scale),
            ..Default::default()
        };
        if let Some(mvex) = child(moov, b"mvex") {
            let mut defaults = Boxes(mvex)
                .filter(|(kind, _)| kind == b"trex")
                .map(|(_, body)| body);
            line.defaults = defaults
                .find(|body| be32(body, 4) == id)
                .map_or([0; 3], |body| {
                    [be32(body, 12), be32(body, 16), be32(body, 20)]
                });
        }
        line.samples = samples(stbl, self.reader.len(), frame);
        line.follows = line
            .samples
            .last()
            .map_or(0, |last| last.dts + i64::from(last.lasts));
        let language = be16(mdhd, if wide { 32 } else { 20 });
        let title = path(trak, &[b"udta", b"name"])
            .map(|name| String::from_utf8_lossy(name).trim_matches('\0').to_owned())
            .filter(|name| !name.is_empty());
        Some((
            line,
            Track {
                kind,
                default: tkhd.get(3).is_some_and(|flags| flags & 1 == 1),
                forced: false,
                title,
                language: spelled(language),
            },
        ))
    }

    // Finds where fragments start from whatever lists them: `mfra` at the end of the file or `sidx` ahead of them.
    // Without either they're learned as they're reached.
    fn fragment_index(&mut self) -> Read_<()> {
        let len = self.reader.len();
        self.reader.seek(len.saturating_sub(16));
        let tail = self.reader.bytes(len.min(16))?;
        let size = u64::from(be32(&tail, tail.len().saturating_sub(4)));
        if tail.get(4..8) == Some(b"mfro") && size <= len.min(MAX_INDEX) {
            self.reader.seek(len - size);
            let body = self.reader.bytes(size)?;
            let lead = &self.lines[self.lead.min(self.lines.len().saturating_sub(1))..].first();
            if let (Some(lead), Some(mfra)) = (lead, child(&body, b"mfra")) {
                self.fragments = Boxes(mfra)
                    .filter(|(kind, _)| kind == b"tfra")
                    .find(|(_, body)| be32(body, 4) == lead.id)
                    .map(|(_, body)| entries(body, lead))
                    .unwrap_or_default();
            }
        } else {
            let at = self.ahead;
            self.sidx(at)?;
        }
        self.fragments.sort_unstable();
        self.fragments.dedup();
        // How long it lasts: what the last fragment says.
        let from = self.fragments.last().map(|(_, at)| *at);
        if let Some(at) = from
            && at < len
        {
            let ahead = std::mem::replace(&mut self.ahead, at);
            while self.more()? {}
            self.info.end = self
                .lines
                .iter()
                .filter_map(Line::end)
                .max()
                .unwrap_or(0)
                .max(self.info.end);
            self.lines.iter_mut().for_each(Line::forget);
            self.ahead = ahead;
        } else if self.info.end <= 0 {
            // Nothing lists them: go through the headers once, which skips over the media itself.
            let ahead = self.ahead;
            while self.more()? {
                self.info.end = self
                    .lines
                    .iter()
                    .filter_map(Line::end)
                    .max()
                    .unwrap_or(0)
                    .max(self.info.end);
                self.lines.iter_mut().for_each(Line::forget);
            }
            self.ahead = ahead;
        }
        self.lines.iter_mut().for_each(|line| line.follows = 0);
        Ok(())
    }

    // A segment index, which sits between the movie's own index and its first fragment.
    fn sidx(&mut self, before: u64) -> Read_<()> {
        let mut at = 0;
        while at < before.min(self.reader.len()) {
            self.reader.seek(at);
            let Ok(found) = header(&mut self.reader) else {
                return Ok(());
            };
            if &found.kind == b"sidx" && found.end - found.body < MAX_INDEX {
                let body = self.reader.bytes(found.end - found.body)?;
                let wide = body.first() == Some(&1);
                let scale = i128::from(be32(&body, 8).max(1));
                let mut time = i128::from(long(&body, 12, wide));
                let (skip, table) = (
                    long(&body, if wide { 20 } else { 16 }, wide),
                    if wide { 28 } else { 20 },
                );
                let mut place = found.end.saturating_add(skip);
                for row in body
                    .get(table + 4..)
                    .unwrap_or_default()
                    .as_chunks::<12>()
                    .0
                    .iter()
                    .take(usize::from(be16(&body, table + 2)))
                {
                    let size = be32(row, 0);
                    if size >> 31 == 0 {
                        self.fragments
                            .push(((time * 1_000_000 / scale) as Micros, place));
                    }
                    place = place.saturating_add(u64::from(size & 0x7FFF_FFFF));
                    time += i128::from(be32(row, 4));
                }
                return Ok(());
            }
            at = found.end;
        }
        Ok(())
    }

    // Reads the next fragment's index into the tracks; false when there are no more.
    fn more(&mut self) -> Read_<bool> {
        while self.ahead + 8 <= self.reader.len() {
            let at = self.ahead;
            self.reader.seek(at);
            let found = match header(&mut self.reader) {
                Ok(found) => found,
                Err(Fault::Stopped) => return Err(Fault::Stopped),
                Err(_) => return Ok(false),
            };
            self.ahead = found.end;
            if &found.kind != b"moof" {
                continue;
            }
            if found.end - found.body > MAX_INDEX || found.end > self.reader.len() {
                return Ok(false);
            }
            let body = self.reader.bytes(found.end - found.body)?;
            for (_, traf) in Boxes(&body).filter(|(kind, _)| kind == b"traf") {
                self.run(traf, at);
            }
            let first = self
                .lines
                .get(self.lead)
                .and_then(|line| line.samples.get(line.next))
                .map(|sample| self.lines[self.lead].time(sample));
            if let Some(first) = first
                && self.fragments.last().is_none_or(|(time, _)| *time < first)
            {
                self.fragments.push((first, at));
            }
            return Ok(true);
        }
        Ok(false)
    }

    // One track's part of a fragment whose box starts at `moof`.
    fn run(&mut self, traf: &[u8], moof: u64) {
        let Some(tfhd) = child(traf, b"tfhd") else {
            return;
        };
        let Some(line) = self.lines.iter_mut().find(|line| line.id == be32(tfhd, 4)) else {
            return;
        };
        let flags = be32(tfhd, 0) & 0xFF_FFFF;
        let mut at = 8;
        let mut field = |wide: bool| {
            let value = long(tfhd, at, wide);
            at += if wide { 8 } else { 4 };
            value
        };
        let base = if flags & 1 != 0 { field(true) } else { moof };
        if flags & 2 != 0 {
            field(false);
        }
        let defaults = [(8, 0), (0x10, 1), (0x20, 2)].map(|(bit, n)| {
            if flags & bit != 0 {
                field(false) as u32
            } else {
                line.defaults[n]
            }
        });
        if let Some(tfdt) = child(traf, b"tfdt") {
            line.follows = long(tfdt, 4, tfdt.first() == Some(&1)).min(i64::MAX as u64 / 4) as i64;
        }
        let mut place = base;
        for (_, trun) in Boxes(traf).filter(|(kind, _)| kind == b"trun") {
            let flags = be32(trun, 0) & 0xFF_FFFF;
            let count = be32(trun, 4) as usize;
            let mut at = 8;
            if flags & 1 != 0 {
                place = base.saturating_add_signed(i64::from(be32(trun, at) as i32));
                at += 4;
            }
            let first_flags = (flags & 4 != 0).then(|| {
                at += 4;
                be32(trun, at - 4)
            });
            let width = [0x100, 0x200, 0x400, 0x800]
                .iter()
                .filter(|bit| flags & **bit != 0)
                .count()
                * 4;
            // A run that names nothing per sample could claim any number of them; no sample is under a byte.
            let most = trun.len().saturating_sub(at).checked_div(width).unwrap_or(count.min(1 << 20));
            for n in 0..count.min(most) {
                if line.samples.len() >= MAX_SAMPLES {
                    return;
                }
                let mut field = |bit: u32, default: u32| {
                    if flags & bit == 0 {
                        return default;
                    }
                    at += 4;
                    be32(trun, at - 4)
                };
                let (lasts, size) = (field(0x100, defaults[0]), field(0x200, defaults[1]));
                let marks = field(0x400, first_flags.filter(|_| n == 0).unwrap_or(defaults[2]));
                let later = field(0x800, 0) as i32;
                line.samples.push(Sample {
                    at: place,
                    size,
                    dts: line.follows,
                    later,
                    lasts,
                    key: marks & 0x1_0000 == 0,
                });
                place = place.saturating_add(u64::from(size));
                line.follows = line.follows.saturating_add(i64::from(lasts));
            }
        }
    }
}

impl Line {
    fn micros(&self, ticks: i64) -> Micros {
        (i128::from(ticks) * 1_000_000 / i128::from(self.timescale)) as Micros
    }

    fn time(&self, sample: &Sample) -> Micros {
        self.micros(
            sample
                .dts
                .saturating_add(i64::from(sample.later))
                .saturating_add(self.shift),
        )
    }

    fn end(&self) -> Option<Micros> {
        self.samples
            .iter()
            .rev()
            .take(32)
            .map(|sample| self.time(sample) + self.micros(i64::from(sample.lasts)))
            .max()
    }

    fn forget(&mut self) {
        self.samples.clear();
        self.next = 0;
    }
}

// Where the edit list has the media start: earlier by what it skips, later by what it waits. Later edits, which cut
// and repeat, aren't followed.
fn edits(elst: Option<&[u8]>, timescale: u64, movie_scale: u64) -> i64 {
    let Some(elst) = elst else { return 0 };
    let wide = elst.first() == Some(&1);
    let (row, field) = if wide { (20, 8) } else { (12, 4) };
    let mut wait = 0i128;
    for edit in elst
        .get(8..)
        .unwrap_or_default()
        .chunks_exact(row)
        .take(be32(elst, 4).min(16) as usize)
    {
        let from = if wide {
            be64(edit, field).unwrap_or(0) as i64
        } else {
            i64::from(be32(edit, field) as i32)
        };
        if from >= 0 {
            return (wait - i128::from(from))
                .clamp(i128::from(i64::MIN / 4), i128::from(i64::MAX / 4))
                as i64;
        }
        wait += i128::from(long(edit, 0, wide)) * i128::from(timescale) / i128::from(movie_scale);
    }
    0
}

// The table of samples, put together from the ones that give times, sizes, chunks and keyframes. `frame` is the size
// of one frame of uncompressed sound, whose samples are too small to read singly.
fn samples(stbl: &[u8], len: u64, frame: u32) -> Vec<Sample> {
    let sizes = child(stbl, b"stsz").unwrap_or_default();
    let compact = child(stbl, b"stz2").unwrap_or_default();
    let alike = be32(sizes, 4);
    let count = if sizes.is_empty() {
        be32(compact, 8)
    } else {
        be32(sizes, 8)
    } as usize;
    let size = |n: usize| match (sizes.is_empty(), compact.get(7).copied().unwrap_or(0)) {
        (false, _) if frame > 0 => frame,
        (false, _) if alike > 0 => alike,
        (false, _) => be32(sizes, 12 + n * 4),
        (true, 16) => u32::from(be16(compact, 12 + n * 2)),
        (true, 8) => u32::from(compact.get(12 + n).copied().unwrap_or(0)),
        (true, _) => u32::from(
            compact.get(12 + n / 2).copied().unwrap_or(0) >> if n.is_multiple_of(2) { 4 } else { 0 } & 15,
        ),
    };
    // No sample is under a byte, so a table claiming more than the file holds is made up.
    let count = count.min(usize::try_from(len).unwrap_or(usize::MAX));
    let mut places: Box<dyn Iterator<Item = u64>> = match child(stbl, b"co64") {
        Some(wide) => Box::new(rows::<8>(Some(wide)).map(|row| u64::from_be_bytes(*row))),
        None => {
            Box::new(rows::<4>(child(stbl, b"stco")).map(|row| u64::from(u32::from_be_bytes(*row))))
        }
    };
    let mut groups = rows::<12>(child(stbl, b"stsc"))
        .map(|row| (be32(row, 0), be32(row, 4)))
        .peekable();
    let mut times = rows::<8>(child(stbl, b"stts")).map(|row| (be32(row, 0), be32(row, 4)));
    let mut laters = rows::<8>(child(stbl, b"ctts")).map(|row| (be32(row, 0), be32(row, 4) as i32));
    let keys = child(stbl, b"stss");
    let mut key_rows = rows::<4>(keys)
        .map(|row| u32::from_be_bytes(*row))
        .peekable();
    let (mut time, mut later) = ((0, 0), (0, 0));
    let mut out = Vec::new();
    let (mut n, mut dts, mut chunk, mut per_chunk) = (0, 0i64, 0u32, 0);
    while n < count && out.len() < MAX_SAMPLES {
        chunk += 1;
        let Some(mut at) = places.next() else { break };
        while let Some((_, each)) = groups.next_if(|(first, _)| *first <= chunk) {
            per_chunk = each;
        }
        if per_chunk == 0 {
            break;
        }
        let mut left = per_chunk.min((count - n).min(u32::MAX as usize) as u32);
        while left > 0 {
            while time.0 == 0 {
                match times.next() {
                    Some(next) => time = next,
                    None => time = (u32::MAX, time.1),
                }
            }
            if frame > 0 {
                let take = left.min(SOUND_FRAMES).min(time.0);
                out.push(Sample {
                    at,
                    size: take * frame,
                    dts,
                    later: 0,
                    lasts: take * time.1,
                    key: true,
                });
                at = at.saturating_add(u64::from(take * frame));
                dts = dts.saturating_add(i64::from(take) * i64::from(time.1));
                (time.0, left, n) = (time.0 - take, left - take, n + take as usize);
                continue;
            }
            while later.0 == 0 {
                later = laters.next().unwrap_or((u32::MAX, 0));
            }
            while key_rows.next_if(|key| *key as usize <= n).is_some() {}
            let key = keys.is_none() || key_rows.peek() == Some(&(n as u32 + 1));
            let bytes = size(n);
            out.push(Sample {
                at,
                size: bytes,
                dts,
                later: later.1,
                lasts: time.1,
                key,
            });
            at = at.saturating_add(u64::from(bytes));
            dts = dts.saturating_add(i64::from(time.1));
            (time.0, later.0, left, n) = (time.0 - 1, later.0 - 1, left - 1, n + 1);
        }
    }
    out
}

fn entries(tfra: &[u8], line: &Line) -> Vec<(Micros, u64)> {
    let wide = tfra.first() == Some(&1);
    let sizes = be32(tfra, 8);
    let each = if wide { 16 } else { 8 }
        + (0..3)
            .map(|n| (sizes >> (n * 2) & 3) as usize + 1)
            .sum::<usize>();
    let rows = tfra
        .get(16..)
        .unwrap_or_default()
        .chunks_exact(each)
        .take(be32(tfra, 12) as usize);
    rows.map(|row| {
        (
            line.micros(long(row, 0, wide).min(i64::MAX as u64 / 4) as i64 + line.shift),
            long(row, if wide { 8 } else { 4 }, wide),
        )
    })
    .collect()
}

impl Demuxer for Mp4 {
    fn info(&self) -> &Info {
        &self.info
    }

    fn want(&mut self, tracks: &[bool]) {
        self.wanted = (0..self.lines.len())
            .map(|i| tracks.get(i) == Some(&true))
            .collect();
    }

    // The wanted packet that decodes first: files whose tracks aren't interleaved play all the same.
    fn next(&mut self) -> Read_<Option<Packet>> {
        loop {
            let next = |line: &Line| {
                line.samples
                    .get(line.next)
                    .map(|sample| line.micros(sample.dts.saturating_add(line.shift)))
            };
            let lines = self
                .lines
                .iter()
                .enumerate()
                .filter(|(i, _)| self.wanted[*i]);
            let Some((_, index)) = lines.filter_map(|(i, line)| Some((next(line)?, i))).min()
            else {
                if !self.fragmented {
                    return Ok(None);
                }
                self.lines.iter_mut().for_each(Line::forget);
                if self.more()? {
                    continue;
                }
                return Ok(None);
            };
            let line = &mut self.lines[index];
            let sample = line.samples[line.next];
            line.next += 1;
            let (pts, lasts) = (line.time(&sample), line.micros(i64::from(sample.lasts)));
            self.reader.seek(sample.at);
            match self.reader.bytes(u64::from(sample.size)) {
                Ok(data) => {
                    return Ok(Some(Packet {
                        track: index,
                        pts,
                        lasts,
                        key: sample.key,
                        data,
                    }));
                }
                // Past the end of a file that was cut short; other tracks may still have some.
                Err(Fault::End) => {}
                Err(other) => return Err(other),
            }
        }
    }

    fn seek(&mut self, at: Micros) -> Read_<()> {
        if self.fragmented {
            let found = self
                .fragments
                .partition_point(|(time, _)| *time <= at)
                .saturating_sub(1);
            if let Some((_, place)) = self.fragments.get(found).copied() {
                self.lines.iter_mut().for_each(Line::forget);
                self.ahead = place;
                // Fragments nobody has listed yet are gone through until one starts past the time.
                let mut last = place;
                loop {
                    let from = self.ahead;
                    if !self.more()?
                        || self.fragments.last().is_some_and(|(time, _)| *time > at)
                        || found + 1 < self.fragments.len()
                    {
                        break;
                    }
                    let first = self
                        .lines
                        .get(self.lead)
                        .and_then(|line| line.samples.first().map(|sample| line.time(sample)));
                    if first.is_some_and(|first| first <= at) {
                        last = from;
                    }
                    self.lines.iter_mut().for_each(Line::forget);
                }
                self.lines.iter_mut().for_each(Line::forget);
                self.ahead = last;
                return Ok(());
            }
            if self.lines.iter().all(|line| line.samples.is_empty()) && !self.more()? {
                return Ok(());
            }
        }
        // The video's keyframe, then every other track from the same moment.
        let start = |line: &Line, by: Micros| {
            let shown = |sample: &Sample| line.time(sample) <= by;
            let upto = line
                .samples
                .partition_point(|sample| line.micros(sample.dts.saturating_add(line.shift)) <= by);
            line.samples[..upto]
                .iter()
                .rposition(|sample| sample.key && shown(sample))
                .unwrap_or(0)
        };
        let mut from = at;
        if let Some(line) = self.lines.get_mut(self.lead) {
            line.next = start(line, at);
            from = line
                .samples
                .get(line.next)
                .map_or(at, |sample| line.time(sample))
                .min(at);
        }
        for (index, line) in self
            .lines
            .iter_mut()
            .enumerate()
            .filter(|(index, _)| *index != self.lead)
        {
            _ = index;
            line.next = start(line, from);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn boxed(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
        [&((body.len() + 8) as u32).to_be_bytes()[..], kind, body].concat()
    }

    fn table(kind: &[u8; 4], rows: &[&[u32]]) -> Vec<u8> {
        let mut body = vec![0; 4];
        body.extend((rows.len() as u32).to_be_bytes());
        rows.iter()
            .flat_map(|row| row.iter())
            .for_each(|n| body.extend(n.to_be_bytes()));
        boxed(kind, &body)
    }

    #[test]
    fn the_tables_give_each_sample_its_place_and_time() {
        // I P B B: two chunks of two, the P shown after both Bs.
        let sizes = boxed(
            b"stsz",
            &[0u32, 0, 4, 10, 20, 30, 40]
                .iter()
                .flat_map(|n| n.to_be_bytes())
                .collect::<Vec<_>>(),
        );
        let stbl = [
            table(b"stts", &[&[4, 10]]),
            table(b"ctts", &[&[1, 10], &[1, 30], &[2, 0]]),
            table(b"stss", &[&[1]]),
            table(b"stsc", &[&[1, 2, 1]]),
            table(b"stco", &[&[100], &[500]]),
            sizes,
        ]
        .concat();
        let out = samples(&stbl, 10_000, 0);
        assert_eq!(
            out.iter()
                .map(|s| (s.at, s.size, s.dts + i64::from(s.later), s.key))
                .collect::<Vec<_>>(),
            [
                (100, 10, 10, true),
                (110, 20, 40, false),
                (500, 30, 20, false),
                (530, 40, 30, false)
            ]
        );
    }

    #[test]
    fn a_made_up_count_ends_with_the_file() {
        let sizes = boxed(
            b"stsz",
            &[0u32, 1, u32::MAX]
                .iter()
                .flat_map(|n| n.to_be_bytes())
                .collect::<Vec<_>>(),
        );
        let stbl = [
            table(b"stts", &[&[u32::MAX, 1]]),
            table(b"stsc", &[&[1, u32::MAX, 1]]),
            table(b"stco", &[&[0]]),
            sizes,
        ]
        .concat();
        assert_eq!(samples(&stbl, 50, 0).len(), 50);
        assert_eq!(samples(&[], 50, 0).len(), 0);
    }

    #[test]
    fn uncompressed_sound_is_read_in_runs() {
        let sizes = boxed(
            b"stsz",
            &[0u32, 1, 10_000]
                .iter()
                .flat_map(|n| n.to_be_bytes())
                .collect::<Vec<_>>(),
        );
        let stbl = [
            table(b"stts", &[&[10_000, 1]]),
            table(b"stsc", &[&[1, 10_000, 1]]),
            table(b"stco", &[&[8]]),
            sizes,
        ]
        .concat();
        let out = samples(&stbl, 100_000, 4);
        assert_eq!(
            out.iter()
                .map(|s| (s.at, s.size, s.dts))
                .collect::<Vec<_>>(),
            [(8, 16_384, 0), (16_392, 16_384, 4096), (32_776, 7232, 8192)]
        );
    }

    #[test]
    fn edits_skip_and_wait() {
        let elst = |rows: &[[u32; 3]]| {
            [&[0u32, rows.len() as u32][..], &rows.concat()]
                .concat()
                .iter()
                .flat_map(|n| n.to_be_bytes())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            edits(Some(&elst(&[[1000, 1024, 0x1_0000]])), 48_000, 1000),
            -1024
        );
        assert_eq!(
            edits(
                Some(&elst(&[[500, u32::MAX, 0x1_0000], [1000, 0, 0x1_0000]])),
                48_000,
                1000
            ),
            24_000
        );
        assert_eq!(edits(None, 48_000, 1000), 0);
    }

    #[test]
    fn a_box_too_large_for_its_parent_ends_the_list() {
        assert_eq!(Boxes(&[0, 0, 0, 99, b'f', b'r', b'e', b'e', 1]).count(), 0);
        assert_eq!(
            Boxes(&[0, 0, 0, 9, b'f', b'r', b'e', b'e', 1, 0, 0]).count(),
            1
        );
    }

    #[test]
    fn languages_unpack() {
        assert_eq!(spelled(0x15C7), Some("eng".into()));
        assert_eq!(spelled(0x55C4), None, "und");
    }
}
