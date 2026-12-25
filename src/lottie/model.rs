// A Lottie file as the renderer wants it: layers with their parents and mattes resolved to positions, and
// every number checked. Anything unreadable is left out rather than failing the file, as other players do.
use std::collections::HashMap;

use base64::Engine;
use serde_json::Value;
use tiny_skia::{BlendMode, IntSize, LineCap, LineJoin, Pixmap, Transform};

use super::{
    contour::Contour,
    value::{Track, Vec2, number},
};

// A server's own sticker is at most 512 KB; Discord's packs run larger.
pub(super) const MOST_BYTES: usize = 4 << 20;
const MOST_CANVAS: f32 = 8192.;
const MOST_FRAME_RATE: f32 = 120.;
const MOST_SECONDS: f32 = 600.;
const MOST_LAYERS: usize = 4096;
const MOST_IMAGE_SIDE: u32 = 2048;
const MOST_IMAGE_PIXELS: usize = 8 << 20;
// Groups in groups.
const MOST_DEPTH: usize = 24;

pub(super) struct Animation {
    pub(super) size: Vec2,
    pub(super) start: f32,
    pub(super) end: f32,
    pub(super) rate: f32,
    pub(super) layers: Vec<Layer>,
    pub(super) comps: Vec<Vec<Layer>>, // lint-allow(unbounded-growth): one file's, capped by MOST_LAYERS
    // Roughly what keeping it read costs, in bytes.
    pub(super) weight: usize,
    pub(super) images: Vec<Pixmap>, // lint-allow(unbounded-growth): one file's, capped by MOST_IMAGE_PIXELS
}

pub(super) struct Layer {
    pub(super) parent: Option<usize>,
    pub(super) kind: Kind,
    pub(super) place: Place,
    pub(super) follows_path: bool,
    // The frames it shows for, in its composition's time.
    pub(super) shows: std::ops::Range<f32>,
    pub(super) starts: f32,
    pub(super) stretch: f32,
    pub(super) remap: Option<Track<f32>>,
    pub(super) masks: Vec<Mask>,
    pub(super) matte: Option<(Matte, usize)>,
    // Drawn only as another layer's matte, or not at all.
    pub(super) unseen: bool,
    pub(super) blend: BlendMode,
}

pub(super) enum Kind {
    Comp { index: usize, size: Vec2 },
    Solid { size: Vec2, color: [f32; 3] },
    Image(usize),
    Shapes(Vec<Item>),
    Empty,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Matte {
    Alpha,
    NotAlpha,
    Luma,
    NotLuma,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum MaskMode {
    Add,
    Subtract,
    Intersect,
    Lighten,
    Darken,
    Difference,
}

pub(super) struct Mask {
    pub(super) mode: MaskMode,
    pub(super) inverted: bool,
    pub(super) shape: Track<Contour>,
    pub(super) opacity: Track<f32>,
}

pub(super) enum Item {
    Group(Vec<Item>, Box<Place>),
    Path(Track<Contour>, bool),
    Rect { center: Position, size: Track<Vec2>, radius: Track<f32>, reversed: bool },
    Ellipse { center: Position, size: Track<Vec2>, reversed: bool },
    Star(Box<Star>),
    Fill { paint: Paint, opacity: Track<f32>, even_odd: bool },
    Stroke(Box<Stroke>),
    Trim { start: Track<f32>, end: Track<f32>, offset: Track<f32>, one_by_one: bool },
    Round(Track<f32>),
    Repeat(Box<Repeat>),
}

pub(super) struct Star {
    pub(super) center: Position,
    pub(super) points: Track<f32>,
    pub(super) turn: Track<f32>,
    // Radius and roundness.
    pub(super) outer: (Track<f32>, Track<f32>),
    pub(super) inner: Option<(Track<f32>, Track<f32>)>,
    pub(super) reversed: bool,
}

pub(super) struct Stroke {
    pub(super) paint: Paint,
    pub(super) opacity: Track<f32>,
    pub(super) width: Track<f32>,
    pub(super) cap: LineCap,
    pub(super) join: LineJoin,
    pub(super) miter: f32,
    pub(super) dashes: Vec<Track<f32>>,
    pub(super) dash_offset: Track<f32>,
}

pub(super) struct Repeat {
    pub(super) copies: Track<f32>,
    pub(super) offset: Track<f32>,
    pub(super) above: bool,
    pub(super) place: Place,
    pub(super) fades: (Track<f32>, Track<f32>),
}

pub(super) enum Paint {
    Color(Track<Vec<f32>>),
    Gradient(Box<Gradient>),
}

pub(super) struct Gradient {
    // Colour stops come first, four numbers each, then opacity stops, two each.
    pub(super) colors: usize,
    pub(super) stops: Track<Vec<f32>>,
    pub(super) from: Track<Vec2>,
    pub(super) to: Track<Vec2>,
    // A radial one's highlight: how far towards the edge (percent), and its angle.
    pub(super) highlight: Option<(Track<f32>, Track<f32>)>,
}

pub(super) enum Position {
    Joined(Track<Vec2>),
    Split(Track<f32>, Track<f32>),
}

pub(super) struct Place {
    anchor: Track<Vec2>,
    position: Position,
    scale: Track<Vec2>,
    turn: Track<f32>,
    skew: Track<f32>,
    skew_axis: Track<f32>,
    pub(super) opacity: Track<f32>,
}

impl Position {
    fn read(v: &Value) -> Self {
        match v["s"].as_bool() {
            Some(true) => Position::Split(Track::or(&v["x"], 0.), Track::or(&v["y"], 0.)),
            _ => Position::Joined(Track::or(v, [0.; 2])),
        }
    }

    pub(super) fn at(&self, t: f32) -> Vec2 {
        match self {
            Position::Joined(p) => p.at(t),
            Position::Split(x, y) => [x.at(t), y.at(t)],
        }
    }
}

impl Place {
    fn read(v: &Value) -> Self {
        let turn = if v["r"].is_null() { &v["rz"] } else { &v["r"] };
        Self {
            anchor: Track::or(&v["a"], [0.; 2]),
            position: Position::read(&v["p"]),
            scale: Track::or(&v["s"], [100.; 2]),
            turn: Track::or(turn, 0.),
            skew: Track::or(&v["sk"], 0.),
            skew_axis: Track::or(&v["sa"], 0.),
            opacity: Track::or(&v["o"], 100.),
        }
    }

    // `faces` turns it to follow its own motion path.
    pub(super) fn matrix(&self, t: f32, faces: bool) -> Transform {
        const STEP: f32 = 0.05;
        let ([x, y], [ax, ay], [sx, sy]) = (self.position.at(t), self.anchor.at(t), self.scale.at(t));
        let mut turn = self.turn.at(t);
        if faces {
            let (before, after) = (self.position.at(t - STEP), self.position.at(t + STEP));
            let (dx, dy) = (after[0] - before[0], after[1] - before[1]);
            if dx.hypot(dy) > 0. {
                turn += dy.atan2(dx).to_degrees();
            }
        }
        let skew = self.skew.at(t);
        let mut matrix = Transform::from_translate(x, y).pre_rotate(turn);
        if skew != 0. {
            let axis = self.skew_axis.at(t);
            matrix = matrix.pre_rotate(-axis).pre_concat(Transform::from_skew(-skew.clamp(-89., 89.).to_radians().tan(), 0.)).pre_rotate(axis);
        }
        matrix.pre_scale(sx / 100., sy / 100.).pre_translate(-ax, -ay)
    }

    // Copy `k` of a repeater: `k` steps of moving, turning and scaling about the anchor.
    pub(super) fn step(&self, t: f32, k: f32) -> Transform {
        let ([x, y], [ax, ay], [sx, sy]) = (self.position.at(t), self.anchor.at(t), self.scale.at(t));
        let grown = |s: f32| (s / 100.).abs().powf(k).copysign(s);
        Transform::from_translate(x * k + ax, y * k + ay).pre_rotate(self.turn.at(t) * k).pre_scale(grown(sx), grown(sy)).pre_translate(-ax, -ay)
    }
}

impl Animation {
    pub(super) fn read(json: &[u8]) -> Result<Self, &'static str> {
        if json.len() > MOST_BYTES {
            return Err("too large");
        }
        let v: Value = serde_json::from_slice(json).map_err(|_| "not JSON")?;
        let positive = |name: &str| number(&v[name]).filter(|n| *n > 0.);
        let size = [positive("w").ok_or("no width")?, positive("h").ok_or("no height")?];
        if size.iter().any(|side| *side > MOST_CANVAS) {
            return Err("canvas too large");
        }
        let rate = positive("fr").ok_or("no frame rate")?.min(MOST_FRAME_RATE);
        let start = number(&v["ip"]).unwrap_or(0.);
        let end = number(&v["op"]).ok_or("no end")?.min(start + rate * MOST_SECONDS);
        if end <= start {
            return Err("no frames");
        }
        let mut reader = Reader::default();
        let assets = v["assets"].as_array().map(Vec::as_slice).unwrap_or_default();
        for asset in assets {
            let Some(id) = asset["id"].as_str() else { continue };
            if asset["layers"].is_array() {
                let index = reader.comps.len();
                reader.comps.insert(id, index);
            } else if let Some(image) = reader.image(asset) {
                reader.images.insert(id, reader.pictures.len());
                reader.pictures.push(image);
            }
        }
        let comps = assets.iter().filter(|a| a["id"].is_string() && a["layers"].is_array()).map(|a| reader.layers(&a["layers"])).collect::<Result<_, _>>()?;
        let layers = reader.layers(&v["layers"])?;
        if layers.is_empty() {
            return Err("no layers");
        }
        let weight = json.len() + reader.pictures.iter().map(|p| p.data().len()).sum::<usize>();
        Ok(Self { size, start, end, rate, layers, comps, images: reader.pictures, weight })
    }
}

#[derive(Default)]
struct Reader<'a> {
    comps: HashMap<&'a str, usize>, // lint-allow(unbounded-growth): gone once the file is read
    images: HashMap<&'a str, usize>, // lint-allow(unbounded-growth): gone once the file is read
    pictures: Vec<Pixmap>, // lint-allow(unbounded-growth): capped by MOST_IMAGE_PIXELS, gone once the file is read
    picture_pixels: usize,
    layers_read: usize,
}

impl<'a> Reader<'a> {
    // Only pictures inside the file: one that names another file or a website isn't fetched.
    fn image(&mut self, asset: &Value) -> Option<Pixmap> {
        let (_, data) = asset["p"].as_str()?.strip_prefix("data:image/")?.split_once(";base64,")?;
        let bytes = base64::engine::general_purpose::STANDARD.decode(data).ok()?;
        let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok()?;
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(MOST_IMAGE_SIDE);
        limits.max_image_height = Some(MOST_IMAGE_SIDE);
        reader.limits(limits);
        let mut picture = reader.decode().ok()?.into_rgba8();
        let (width, height) = picture.dimensions();
        self.picture_pixels += width as usize * height as usize;
        if self.picture_pixels > MOST_IMAGE_PIXELS {
            return None;
        }
        for pixel in picture.pixels_mut() {
            let [r, g, b, a] = pixel.0;
            let soft = |c: u8| ((u16::from(c) * u16::from(a) + 127) / 255) as u8;
            pixel.0 = [soft(r), soft(g), soft(b), a];
        }
        Pixmap::from_vec(picture.into_raw(), IntSize::from_wh(width, height)?)
    }

    fn layers(&mut self, list: &'a Value) -> Result<Vec<Layer>, &'static str> {
        let list = list.as_array().map(Vec::as_slice).unwrap_or_default();
        self.layers_read += list.len();
        if self.layers_read > MOST_LAYERS {
            return Err("too many layers");
        }
        let index = |v: &Value| v.as_f64().map(|n| n as i64);
        let places: HashMap<i64, usize> = list.iter().enumerate().filter_map(|(i, l)| Some((index(&l["ind"])?, i))).collect();
        let find = |v: &Value| places.get(&index(v)?).copied();
        Ok(list
            .iter()
            .enumerate()
            .map(|(i, l)| {
                let matte = match index(&l["tt"]) {
                    Some(1) => Some(Matte::Alpha),
                    Some(2) => Some(Matte::NotAlpha),
                    Some(3) => Some(Matte::Luma),
                    Some(4) => Some(Matte::NotLuma),
                    _ => None,
                };
                let source = find(&l["tp"]).or(i.checked_sub(1)).filter(|source| *source != i);
                let truthy = |v: &Value| v.as_bool().unwrap_or(number(v).is_some_and(|n| n != 0.));
                Layer {
                    parent: find(&l["parent"]).filter(|p| *p != i),
                    kind: self.kind(l),
                    place: Place::read(&l["ks"]),
                    follows_path: truthy(&l["ao"]),
                    shows: number(&l["ip"]).unwrap_or(f32::MIN)..number(&l["op"]).unwrap_or(f32::MAX),
                    starts: number(&l["st"]).unwrap_or(0.),
                    stretch: number(&l["sr"]).filter(|s| *s > 0.).unwrap_or(1.),
                    remap: Track::read(&l["tm"]).filter(|_| !l["tm"].is_null()),
                    masks: l["masksProperties"].as_array().into_iter().flatten().filter_map(mask).collect(),
                    matte: matte.zip(source),
                    unseen: truthy(&l["td"]) || truthy(&l["hd"]),
                    blend: blend_mode(&l["bm"]),
                }
            })
            .collect())
    }

    fn kind(&self, l: &Value) -> Kind {
        let sized = |w: &str, h: &str| Some([number(&l[w])?, number(&l[h])?]);
        let reference = l["refId"].as_str().unwrap_or_default();
        let kind = match l["ty"].as_u64() {
            Some(0) => self.comps.get(reference).zip(sized("w", "h")).map(|(index, size)| Kind::Comp { index: *index, size }),
            Some(1) => sized("sw", "sh").zip(l["sc"].as_str().and_then(hex)).map(|(size, color)| Kind::Solid { size, color }),
            Some(2) => self.images.get(reference).map(|index| Kind::Image(*index)),
            Some(4) => Some(Kind::Shapes(items(&l["shapes"], 0))),
            _ => None,
        };
        kind.unwrap_or(Kind::Empty)
    }
}

fn hex(color: &str) -> Option<[f32; 3]> {
    let n = u32::from_str_radix(color.strip_prefix('#')?, 16).ok()?;
    Some([16, 8, 0].map(|shift| (n >> shift & 0xff) as f32 / 255.))
}

fn mask(v: &Value) -> Option<Mask> {
    let mode = match v["mode"].as_str()? {
        "a" => MaskMode::Add,
        "s" => MaskMode::Subtract,
        "i" => MaskMode::Intersect,
        "l" => MaskMode::Lighten,
        "d" => MaskMode::Darken,
        "f" => MaskMode::Difference,
        _ => return None,
    };
    Some(Mask { mode, inverted: v["inv"].as_bool().unwrap_or(false), shape: Track::read(&v["pt"])?, opacity: Track::or(&v["o"], 100.) })
}

fn blend_mode(v: &Value) -> BlendMode {
    match v.as_u64() {
        Some(1) => BlendMode::Multiply,
        Some(2) => BlendMode::Screen,
        Some(3) => BlendMode::Overlay,
        Some(4) => BlendMode::Darken,
        Some(5) => BlendMode::Lighten,
        Some(6) => BlendMode::ColorDodge,
        Some(7) => BlendMode::ColorBurn,
        Some(8) => BlendMode::HardLight,
        Some(9) => BlendMode::SoftLight,
        Some(10) => BlendMode::Difference,
        Some(11) => BlendMode::Exclusion,
        Some(12) => BlendMode::Hue,
        Some(13) => BlendMode::Saturation,
        Some(14) => BlendMode::Color,
        Some(15) => BlendMode::Luminosity,
        Some(16) => BlendMode::Plus,
        _ => BlendMode::SourceOver,
    }
}

fn items(list: &Value, depth: usize) -> Vec<Item> {
    if depth > MOST_DEPTH {
        return Vec::new();
    }
    list.as_array().into_iter().flatten().filter(|v| v["hd"].as_bool() != Some(true)).filter_map(|v| item(v, depth)).collect()
}

fn item(v: &Value, depth: usize) -> Option<Item> {
    let reversed = number(&v["d"]) == Some(3.);
    let round = |v: &Value| Track::or(v, 0.);
    Some(match v["ty"].as_str()? {
        "gr" => {
            let place = v["it"].as_array()?.iter().find(|i| i["ty"] == "tr").unwrap_or(&Value::Null);
            Item::Group(items(&v["it"], depth + 1), Box::new(Place::read(place)))
        }
        "sh" => Item::Path(Track::read(&v["ks"])?, reversed),
        "rc" => Item::Rect { center: Position::read(&v["p"]), size: Track::read(&v["s"])?, radius: round(&v["r"]), reversed },
        "el" => Item::Ellipse { center: Position::read(&v["p"]), size: Track::read(&v["s"])?, reversed },
        "sr" => Item::Star(Box::new(Star {
            center: Position::read(&v["p"]),
            points: Track::read(&v["pt"])?,
            turn: round(&v["r"]),
            outer: (Track::read(&v["or"])?, round(&v["os"])),
            inner: (number(&v["sy"]) == Some(1.)).then(|| (round(&v["ir"]), round(&v["is"]))),
            reversed,
        })),
        "fl" | "gf" => Item::Fill { paint: paint(v)?, opacity: Track::or(&v["o"], 100.), even_odd: number(&v["r"]) == Some(2.) },
        "st" | "gs" => Item::Stroke(Box::new(stroke(v)?)),
        "tm" => Item::Trim { start: round(&v["s"]), end: Track::or(&v["e"], 100.), offset: round(&v["o"]), one_by_one: number(&v["m"]) == Some(2.) },
        "rd" => Item::Round(round(&v["r"])),
        "rp" => Item::Repeat(Box::new(Repeat {
            copies: Track::read(&v["c"])?,
            offset: round(&v["o"]),
            above: number(&v["m"]) == Some(1.),
            place: Place::read(&v["tr"]),
            fades: (Track::or(&v["tr"]["so"], 100.), Track::or(&v["tr"]["eo"], 100.)),
        })),
        _ => return None,
    })
}

fn paint(v: &Value) -> Option<Paint> {
    if !v["g"].is_object() {
        return Track::read(&v["c"]).map(Paint::Color);
    }
    let radial = number(&v["t"]) == Some(2.);
    Some(Paint::Gradient(Box::new(Gradient {
        colors: v["g"]["p"].as_u64()? as usize,
        stops: Track::read(&v["g"]["k"])?,
        from: Track::read(&v["s"])?,
        to: Track::read(&v["e"])?,
        highlight: radial.then(|| (Track::or(&v["h"], 0.), Track::or(&v["a"], 0.))),
    })))
}

fn stroke(v: &Value) -> Option<Stroke> {
    let dashes = || v["d"].as_array().into_iter().flatten();
    Some(Stroke {
        paint: paint(v)?,
        opacity: Track::or(&v["o"], 100.),
        width: Track::read(&v["w"])?,
        cap: match number(&v["lc"]) {
            Some(1.) => LineCap::Butt,
            Some(3.) => LineCap::Square,
            _ => LineCap::Round,
        },
        join: match number(&v["lj"]) {
            Some(1.) => LineJoin::Miter,
            Some(3.) => LineJoin::Bevel,
            _ => LineJoin::Round,
        },
        miter: number(&v["ml"]).filter(|m| *m >= 1.).unwrap_or(4.),
        dashes: dashes().filter(|d| d["n"] != "o").filter_map(|d| Track::read(&d["v"])).collect(),
        dash_offset: dashes().find(|d| d["n"] == "o").and_then(|d| Track::read(&d["v"])).unwrap_or(Track::Still(0.)),
    })
}
