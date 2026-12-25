// H.264 and HEVC streams: their units, their set-up records (avcC, hvcC) and what a sequence's parameter set
// says about its pictures.
use super::demux::Color;

// How units are told apart: a length ahead of each, or start codes between them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Framing {
    Length(usize),
    StartCodes,
}

pub fn units(data: &[u8], framing: Framing) -> Vec<&[u8]> {
    let mut out = Vec::new();
    match framing {
        Framing::Length(size) => {
            let mut rest = data;
            while let Some(head) = rest.get(..size) {
                let len = head.iter().fold(0usize, |n, b| n << 8 | usize::from(*b));
                let Some(unit) = rest.get(size..size.saturating_add(len)) else {
                    break;
                };
                if !unit.is_empty() {
                    out.push(unit);
                }
                rest = &rest[size + len..];
            }
        }
        Framing::StartCodes => {
            let mut start = None;
            let mut at = 0;
            while at + 3 <= data.len() {
                if data[at..at + 3] == [0, 0, 1] {
                    out.extend(start.map(|start| trimmed(&data[start..at])));
                    start = Some(at + 3);
                    at += 3;
                } else {
                    at += 1;
                }
            }
            out.extend(start.map(|start| trimmed(&data[start..])));
            out.retain(|unit: &&[u8]| !unit.is_empty());
        }
    }
    out
}

// A unit never ends in zeros; those belong to the next start code.
fn trimmed(unit: &[u8]) -> &[u8] {
    let end = unit
        .iter()
        .rposition(|b| *b != 0)
        .map_or(0, |last| last + 1);
    &unit[..end]
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Family {
    H264,
    Hevc,
}

impl Family {
    pub fn kind(self, unit: &[u8]) -> u8 {
        let head = unit.first().copied().unwrap_or(0);
        match self {
            Self::H264 => head & 0x1F,
            Self::Hevc => head >> 1 & 0x3F,
        }
    }

    // Whether the unit is a parameter set: SPS and PPS, and HEVC's VPS.
    pub fn is_set(self, unit: &[u8]) -> bool {
        match self {
            Self::H264 => matches!(self.kind(unit), 7 | 8),
            Self::Hevc => matches!(self.kind(unit), 32..=34),
        }
    }

    pub fn is_sequence(self, unit: &[u8]) -> bool {
        self.kind(unit) == if self == Self::H264 { 7 } else { 33 }
    }

    // Units that say nothing about the picture: delimiters, padding and ends of sequence.
    fn is_filler(self, unit: &[u8]) -> bool {
        match self {
            Self::H264 => matches!(self.kind(unit), 9..=12),
            Self::Hevc => matches!(self.kind(unit), 35..=38),
        }
    }

    // Whether decoding can start at this unit.
    pub fn starts(self, unit: &[u8]) -> bool {
        match self {
            Self::H264 => self.kind(unit) == 5 || is_recovery_point(unit),
            Self::Hevc => matches!(self.kind(unit), 16..=21),
        }
    }

    pub fn sequence(self, unit: &[u8]) -> Option<Sequence> {
        match self {
            Self::H264 => h264_sequence(unit),
            Self::Hevc => hevc_sequence(unit),
        }
    }
}

// Supplemental information whose first message is a recovery point: an open GOP's start.
fn is_recovery_point(unit: &[u8]) -> bool {
    unit.first().is_some_and(|head| head & 0x1F == 6) && unit.get(1) == Some(&6)
}

// The parameter sets a stream decodes with, in the order they came.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sets(pub Vec<Vec<u8>>);

impl Sets {
    // What a set-up record says: its parameter sets, and how the packets' units are framed.
    pub fn from_setup(family: Family, setup: &[u8]) -> Option<(Self, Framing)> {
        let (size_at, mut at) = match family {
            Family::H264 => (4, 5),
            Family::Hevc => (21, 22),
        };
        if setup.first() != Some(&1) {
            return None;
        }
        let size = usize::from(setup.get(size_at)? & 3) + 1;
        let mut sets = Vec::new();
        let mut take = |at: &mut usize| -> Option<()> {
            let len = usize::from(u16::from_be_bytes([*setup.get(*at)?, *setup.get(*at + 1)?]));
            sets.push(setup.get(*at + 2..*at + 2 + len)?.to_vec());
            *at += 2 + len;
            Some(())
        };
        match family {
            Family::H264 => {
                for mask in [0x1F, 0xFF] {
                    let count = setup.get(at)? & mask;
                    at += 1;
                    for _ in 0..count {
                        take(&mut at)?;
                    }
                }
            }
            Family::Hevc => {
                let arrays = *setup.get(at)?;
                at += 1;
                for _ in 0..arrays {
                    let count = u16::from_be_bytes([*setup.get(at + 1)?, *setup.get(at + 2)?]);
                    at += 3;
                    for _ in 0..count {
                        take(&mut at)?;
                    }
                }
            }
        }
        sets.retain(|set| family.is_set(set));
        Some((Self(sets), Framing::Length(size)))
    }

    // Takes in the sets a packet carries; true when that changed anything. A set replaces the one of its kind that
    // has its id.
    pub fn take_in(&mut self, family: Family, units: &[&[u8]]) -> bool {
        let mut changed = false;
        for unit in units.iter().filter(|unit| family.is_set(unit)) {
            match self.0.iter_mut().find(|held| {
                family.kind(held) == family.kind(unit)
                    && set_id(family, held) == set_id(family, unit)
            }) {
                Some(held) if held == unit => continue,
                Some(held) => *held = unit.to_vec(),
                None => self.0.push(unit.to_vec()),
            }
            changed = true;
        }
        changed
    }

    pub fn sequence(&self, family: Family) -> Option<Sequence> {
        self.0
            .iter()
            .find(|set| family.is_sequence(set))
            .and_then(|set| family.sequence(set))
    }

    // Enough of them to decode with.
    pub fn is_whole(&self, family: Family) -> bool {
        let has = |kind| self.0.iter().any(|set| family.kind(set) == kind);
        match family {
            Family::H264 => has(7) && has(8),
            Family::Hevc => has(32) && has(33) && has(34),
        }
    }
}

fn set_id(family: Family, set: &[u8]) -> Option<u32> {
    let data = unescaped(set);
    let mut bits = Bits::new(&data);
    match (family, family.kind(set)) {
        (Family::H264, 7) => bits.skip(32),
        (Family::H264, _) => bits.skip(8),
        (Family::Hevc, 32) => {
            bits.skip(16);
            return bits.read(4);
        }
        // An SPS's id sits behind its profile, and there is never more than one in a file.
        (Family::Hevc, 33) => return Some(0),
        (Family::Hevc, _) => bits.skip(16),
    }
    bits.golomb()
}

// A packet as VideoToolbox takes it: a 4-byte length ahead of each unit, without the parameter sets.
pub fn lengths(family: Family, units: &[&[u8]]) -> Vec<u8> {
    let mut out = Vec::with_capacity(units.iter().map(|unit| unit.len() + 4).sum());
    for unit in units
        .iter()
        .filter(|unit| !family.is_set(unit) && !family.is_filler(unit))
    {
        out.extend_from_slice(&(unit.len() as u32).to_be_bytes());
        out.extend_from_slice(unit);
    }
    out
}

// As a stream's decoder takes it: start codes between units, with `sets` ahead of them.
pub fn start_codes(sets: &[Vec<u8>], units: &[&[u8]]) -> Vec<u8> {
    let mut out = Vec::with_capacity(units.iter().map(|unit| unit.len() + 4).sum());
    for unit in sets.iter().map(Vec::as_slice).chain(units.iter().copied()) {
        out.extend_from_slice(&[0, 0, 0, 1]);
        out.extend_from_slice(unit);
    }
    out
}

// What a sequence parameter set says about the pictures.
#[derive(Clone, Debug, PartialEq)]
pub struct Sequence {
    pub width: u32,
    pub height: u32,
    pub depth: u8,
    // 0 grey, 1 4:2:0, 2 4:2:2, 3 4:4:4.
    pub chroma: u8,
    // Pictures that may be held back before the first can be shown.
    pub reorder: usize,
    pub pixel: (u32, u32),
    pub color: Color,
    pub interlaced: bool,
}

// A unit without the bytes put in to keep start codes out of it.
pub fn unescaped(unit: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(unit.len());
    let mut zeros = 0;
    for &byte in unit {
        if zeros >= 2 && byte == 3 {
            zeros = 0;
            continue;
        }
        zeros = if byte == 0 { zeros + 1 } else { 0 };
        out.push(byte);
    }
    out
}

pub struct Bits<'a> {
    data: &'a [u8],
    at: usize,
}

impl<'a> Bits<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self { data, at: 0 }
    }

    pub fn bit(&mut self) -> Option<u32> {
        let byte = *self.data.get(self.at / 8)?;
        let bit = byte >> (7 - self.at % 8) & 1;
        self.at += 1;
        Some(u32::from(bit))
    }

    pub fn read(&mut self, n: usize) -> Option<u32> {
        (0..n).try_fold(0, |value, _| Some(value << 1 | self.bit()?))
    }

    pub fn flag(&mut self) -> Option<bool> {
        Some(self.bit()? == 1)
    }

    pub fn skip(&mut self, n: usize) {
        self.at = self.at.saturating_add(n);
    }

    // Exp-Golomb, unsigned.
    pub fn golomb(&mut self) -> Option<u32> {
        let mut zeros = 0;
        while self.bit()? == 0 {
            zeros += 1;
            if zeros > 31 {
                return None;
            }
        }
        Some(((1u64 << zeros) - 1 + u64::from(self.read(zeros)?)) as u32)
    }

    fn signed(&mut self) -> Option<i32> {
        let n = i64::from(self.golomb()?);
        Some(if n % 2 == 0 { -(n / 2) } else { (n + 1) / 2 } as i32)
    }
}

fn h264_sequence(unit: &[u8]) -> Option<Sequence> {
    let data = unescaped(unit.get(1..)?);
    let mut b = Bits::new(&data);
    let profile = b.read(8)?;
    b.skip(8);
    let level = b.read(8)?;
    b.golomb()?;
    let (mut chroma, mut depth) = (1, 8);
    if [100, 110, 122, 244, 44, 83, 86, 118, 128, 138, 139, 134, 135].contains(&profile) {
        chroma = b.golomb()?;
        if chroma == 3 {
            b.skip(1);
        }
        depth = 8 + b.golomb()?;
        b.golomb()?;
        b.skip(1);
        if b.flag()? {
            for list in 0..if chroma == 3 { 12 } else { 8 } {
                if b.flag()? {
                    skip_scaling(&mut b, if list < 6 { 16 } else { 64 })?;
                }
            }
        }
    }
    b.golomb()?;
    match b.golomb()? {
        0 => _ = b.golomb()?,
        1 => {
            b.skip(1);
            b.signed()?;
            b.signed()?;
            for _ in 0..b.golomb()?.min(255) {
                b.signed()?;
            }
        }
        _ => {}
    }
    let references = b.golomb()?;
    b.skip(1);
    let across = b.golomb()?.checked_add(1)?;
    let down = b.golomb()?.checked_add(1)?;
    let whole_frames = b.flag()?;
    if !whole_frames {
        b.skip(1);
    }
    b.skip(1);
    let rows = down.checked_mul(if whole_frames { 1 } else { 2 })?;
    let (mut width, mut height) = (across.checked_mul(16)?, rows.checked_mul(16)?);
    if b.flag()? {
        let crop = [b.golomb()?, b.golomb()?, b.golomb()?, b.golomb()?];
        let unit = (
            if matches!(chroma, 1 | 2) { 2 } else { 1 },
            if chroma == 1 { 2 } else { 1 } * if whole_frames { 1 } else { 2 },
        );
        width = width.saturating_sub(crop[0].saturating_add(crop[1]).saturating_mul(unit.0));
        height = height.saturating_sub(crop[2].saturating_add(crop[3]).saturating_mul(unit.1));
    }
    // Without a word on reordering, a stream may hold back as many pictures as its level has room for.
    let room = (h264_room(level) / (across * rows).max(1)).clamp(1, 16) as usize;
    let constrained_baseline = profile == 66;
    let mut out = Sequence {
        width,
        height,
        depth: depth.min(16) as u8,
        chroma: chroma.min(3) as u8,
        reorder: if constrained_baseline {
            0
        } else {
            room.min(references.max(1) as usize)
        },
        pixel: (1, 1),
        color: Color::default(),
        interlaced: !whole_frames,
    };
    if b.flag()? {
        _ = h264_extras(&mut b, &mut out);
    }
    (width > 0 && height > 0).then_some(out)
}

// Macroblocks a level's decoded pictures may take up (table A-1).
fn h264_room(level: u32) -> u32 {
    match level {
        0..=10 => 396,
        11 => 900,
        12..=20 => 2376,
        21 => 4752,
        22..=30 => 8100,
        31 => 18_000,
        32 => 20_480,
        40 | 41 => 32_768,
        42 => 34_816,
        50 => 110_400,
        51 | 52 => 184_320,
        _ => 696_320,
    }
}

fn skip_scaling(b: &mut Bits, size: usize) -> Option<()> {
    let (mut last, mut next) = (8i32, 8i32);
    for _ in 0..size {
        if next != 0 {
            next = (last + b.signed()? + 256) % 256;
        }
        last = if next == 0 { last } else { next };
    }
    Some(())
}

// The start of both codecs' video usability information: pixel shape and colour.
fn usability(b: &mut Bits, out: &mut Sequence) -> Option<()> {
    if b.flag()? {
        let shape = b.read(8)?;
        out.pixel = match shape {
            255 => (b.read(16)?, b.read(16)?),
            n => SHAPES.get(n as usize).copied().unwrap_or((1, 1)),
        };
        if out.pixel.0 == 0 || out.pixel.1 == 0 {
            out.pixel = (1, 1);
        }
    }
    if b.flag()? {
        b.skip(1);
    }
    if b.flag()? {
        b.skip(3);
        out.color.full = b.flag()?;
        if b.flag()? {
            out.color.primaries = b.read(8)? as u8;
            out.color.transfer = b.read(8)? as u8;
            out.color.matrix = b.read(8)? as u8;
        }
    }
    if b.flag()? {
        b.golomb()?;
        b.golomb()?;
    }
    Some(())
}

// Pixel shapes by number (H.264 table E-1).
const SHAPES: [(u32, u32); 17] = [
    (1, 1),
    (1, 1),
    (12, 11),
    (10, 11),
    (16, 11),
    (40, 33),
    (24, 11),
    (20, 11),
    (32, 11),
    (80, 33),
    (18, 11),
    (15, 11),
    (64, 33),
    (160, 99),
    (4, 3),
    (3, 2),
    (2, 1),
];

fn h264_extras(b: &mut Bits, out: &mut Sequence) -> Option<()> {
    usability(b, out)?;
    if b.flag()? {
        b.skip(65);
    }
    let mut timed = false;
    for _ in 0..2 {
        if b.flag()? {
            timed = true;
            let count = b.golomb()?.min(31) + 1;
            b.skip(8);
            for _ in 0..count {
                b.golomb()?;
                b.golomb()?;
                b.skip(1);
            }
            b.skip(20);
        }
    }
    if timed {
        b.skip(1);
    }
    b.skip(1);
    if b.flag()? {
        b.skip(1);
        for _ in 0..4 {
            b.golomb()?;
        }
        out.reorder = b.golomb()?.min(16) as usize;
    }
    Some(())
}

fn hevc_sequence(unit: &[u8]) -> Option<Sequence> {
    let data = unescaped(unit.get(2..)?);
    let mut b = Bits::new(&data);
    b.skip(4);
    let layers = b.read(3)? as usize;
    b.skip(1);
    // The general profile, then which of the lower layers name their own.
    b.skip(88 + 8);
    let named: Vec<(bool, bool)> = (0..layers)
        .map(|_| Some((b.flag()?, b.flag()?)))
        .collect::<Option<_>>()?;
    if layers > 0 {
        b.skip(2 * (8 - layers));
    }
    for (profile, level) in named {
        b.skip(if profile { 88 } else { 0 } + if level { 8 } else { 0 });
    }
    b.golomb()?;
    let chroma = b.golomb()?;
    if chroma == 3 {
        b.skip(1);
    }
    let (mut width, mut height) = (b.golomb()?, b.golomb()?);
    if b.flag()? {
        let crop = [b.golomb()?, b.golomb()?, b.golomb()?, b.golomb()?];
        let unit = (
            if matches!(chroma, 1 | 2) { 2 } else { 1 },
            if chroma == 1 { 2 } else { 1 },
        );
        width = width.saturating_sub(crop[0].saturating_add(crop[1]).saturating_mul(unit.0));
        height = height.saturating_sub(crop[2].saturating_add(crop[3]).saturating_mul(unit.1));
    }
    let depth = 8 + b.golomb()?;
    b.golomb()?;
    let count_bits = b.golomb()?.min(12) as usize + 4;
    let each = b.flag()?;
    let mut reorder = 0;
    for _ in 0..if each { layers + 1 } else { 1 } {
        b.golomb()?;
        reorder = reorder.max(b.golomb()?);
        b.golomb()?;
    }
    let out = Sequence {
        width,
        height,
        depth: depth.min(16) as u8,
        chroma: chroma.min(3) as u8,
        reorder: reorder.min(16) as usize,
        pixel: (1, 1),
        color: Color::default(),
        interlaced: false,
    };
    let mut told = out.clone();
    let told = hevc_extras(&mut b, count_bits, &mut told).map(|()| told);
    (width > 0 && height > 0).then(|| told.unwrap_or(out))
}

// Everything between the sizes and the colours, only to get to them. A picture's place takes `count_bits`.
fn hevc_extras(b: &mut Bits, count_bits: usize, out: &mut Sequence) -> Option<()> {
    for _ in 0..6 {
        b.golomb()?;
    }
    if b.flag()? && b.flag()? {
        for size in 0..4 {
            for _ in 0..if size == 3 { 2 } else { 6 } {
                if !b.flag()? {
                    b.golomb()?;
                    continue;
                }
                if size > 1 {
                    b.signed()?;
                }
                for _ in 0..(1usize << (4 + (size << 1))).min(64) {
                    b.signed()?;
                }
            }
        }
    }
    b.skip(2);
    if b.flag()? {
        b.skip(8);
        b.golomb()?;
        b.golomb()?;
        b.skip(1);
    }
    let sets = b.golomb()?.min(64);
    let mut pictures = 0u32;
    for index in 0..sets {
        if index > 0 && b.flag()? {
            b.skip(1);
            b.golomb()?;
            let mut next = 0;
            for _ in 0..=pictures {
                let used = b.flag()?;
                if used || b.flag()? {
                    next += 1;
                }
            }
            pictures = next;
            continue;
        }
        let (before, after) = (b.golomb()?.min(16), b.golomb()?.min(16));
        pictures = before + after;
        for _ in 0..pictures {
            b.golomb()?;
            b.skip(1);
        }
    }
    if b.flag()? {
        let kept = b.golomb()?.min(32) as usize;
        b.skip(kept * (count_bits + 1));
    }
    b.skip(2);
    if b.flag()? {
        usability(b, out)?;
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn units_come_apart_either_way() {
        assert_eq!(
            units(&[0, 0, 0, 2, 9, 8, 0, 0, 0, 1, 7], Framing::Length(4)),
            [&[9u8, 8][..], &[7]]
        );
        assert_eq!(
            units(&[0, 2, 9, 8, 0, 9, 1], Framing::Length(2)),
            [&[9u8, 8][..]],
            "a cut-off unit is left out"
        );
        assert_eq!(
            units(&[0, 0, 0, 1, 9, 8, 0, 0, 1, 7, 0, 0], Framing::StartCodes),
            [&[9u8, 8][..], &[7]]
        );
        assert!(units(&[], Framing::StartCodes).is_empty());
        assert!(units(&[255; 4], Framing::Length(4)).is_empty());
    }

    #[test]
    fn emulation_bytes_come_out() {
        assert_eq!(unescaped(&[1, 0, 0, 3, 1, 0, 0, 3]), [1, 0, 0, 1, 0, 0]);
    }

    // x264's High profile, 320x180, two B-frames held back, BT.709.
    const AVCC: &[u8] = &[
        1, 0x64, 0, 0x0D, 0xFF, 0xE1, 0, 0x1C, 0x67, 0x64, 0x00, 0x0D, 0xAC, 0xD9, 0x41, 0x41,
        0x9F, 0x9F, 0x01, 0x6A, 0x02, 0x02, 0x02, 0x80, 0, 0, 3, 0, 0x80, 0, 0, 0x1E, 7, 0x8A,
        0x14, 0xCB, 1, 0, 2, 0x68, 0xEB,
    ];

    #[test]
    fn a_setup_record_gives_its_sets_and_framing() {
        let (sets, framing) = Sets::from_setup(Family::H264, AVCC).expect("parses");
        assert_eq!(framing, Framing::Length(4));
        assert_eq!(sets.0.len(), 2);
        assert!(sets.is_whole(Family::H264));
        let sequence = sets.sequence(Family::H264).expect("sequence");
        assert_eq!(
            (
                sequence.width,
                sequence.height,
                sequence.depth,
                sequence.chroma
            ),
            (320, 180, 8, 1)
        );
        assert!(
            Sets::from_setup(Family::H264, &AVCC[..20]).is_none(),
            "cut short"
        );
        assert!(Sets::from_setup(Family::H264, &[]).is_none());
    }

    #[test]
    fn repeated_sets_change_nothing() {
        let (mut sets, _) = Sets::from_setup(Family::H264, AVCC).expect("parses");
        let same: Vec<Vec<u8>> = sets.0.clone();
        let refs: Vec<&[u8]> = same.iter().map(Vec::as_slice).collect();
        assert!(!sets.take_in(Family::H264, &refs));
        assert!(
            sets.take_in(Family::H264, &[&[0x68, 0xEA]]),
            "a set with the same id replaces the old one"
        );
        assert_eq!(sets.0.len(), 2);
    }

    #[test]
    fn garbage_never_panics() {
        for seed in 0..2000u32 {
            let bytes: Vec<u8> = (0..60)
                .map(|i: u32| {
                    (seed
                        .wrapping_mul(2_654_435_761)
                        .wrapping_add(i.wrapping_mul(40_503 + seed))
                        >> 7) as u8
                })
                .collect();
            for family in [Family::H264, Family::Hevc] {
                _ = family.sequence(&bytes);
                _ = Sets::from_setup(family, &[&[1], &bytes[..]].concat());
            }
        }
    }
}
