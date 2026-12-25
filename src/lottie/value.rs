// Values that change over an animation: a constant, or keyframes with easing between them. Expressions are
// ignored, as in Discord's own sticker renderer: the baked keyframes beside them play.
use kurbo::{CubicBez, ParamCurve, ParamCurveArclen};
use serde_json::Value;

const ARC_ACCURACY: f64 = 0.05;

pub(super) type Vec2 = [f32; 2];

pub(super) trait Blend: Clone {
    fn read(v: &Value) -> Option<Self>;
    // `e` gives the eased progress of one component.
    fn blend(&self, to: &Self, e: &dyn Fn(usize) -> f32) -> Self;
    // Along a curved motion path; None for values that don't move through space.
    fn along(&self, _to: &Self, _bend: &[Vec2; 2], _e: f32) -> Option<Self> {
        None
    }
}

pub(super) fn mix(a: f32, b: f32, e: f32) -> f32 {
    a + (b - a) * e
}

pub(super) fn number(v: &Value) -> Option<f32> {
    let n = v.as_f64().or_else(|| v.get(0)?.as_f64())? as f32;
    n.is_finite().then_some(n)
}

impl Blend for f32 {
    fn read(v: &Value) -> Option<Self> {
        number(v)
    }

    fn blend(&self, to: &Self, e: &dyn Fn(usize) -> f32) -> Self {
        mix(*self, *to, e(0))
    }
}

impl Blend for Vec2 {
    fn read(v: &Value) -> Option<Self> {
        match v {
            Value::Number(_) => number(v).map(|n| [n, n]),
            _ => Some([number(v.get(0)?)?, number(v.get(1)?)?]),
        }
    }

    fn blend(&self, to: &Self, e: &dyn Fn(usize) -> f32) -> Self {
        [mix(self[0], to[0], e(0)), mix(self[1], to[1], e(1))]
    }

    fn along(&self, to: &Self, bend: &[Vec2; 2], e: f32) -> Option<Self> {
        let point = |p: &Vec2, by: Vec2| (f64::from(p[0] + by[0]), f64::from(p[1] + by[1]));
        let curve = CubicBez::new(point(self, [0.; 2]), point(self, bend[0]), point(to, bend[1]), point(to, [0.; 2]));
        let length = curve.arclen(ARC_ACCURACY);
        // Easing that overshoots runs off the end of the curve; the straight line covers it.
        if length < ARC_ACCURACY || !(0. ..=1.).contains(&e) {
            return None;
        }
        let at = curve.eval(curve.inv_arclen(length * f64::from(e), ARC_ACCURACY));
        Some([at.x as f32, at.y as f32])
    }
}

// Colours and gradient stops: a run of numbers.
impl Blend for Vec<f32> {
    fn read(v: &Value) -> Option<Self> {
        v.as_array()?.iter().map(number).collect()
    }

    fn blend(&self, to: &Self, e: &dyn Fn(usize) -> f32) -> Self {
        self.iter().zip(to).map(|(a, b)| mix(*a, *b, e(0))).collect()
    }
}

#[derive(Clone, Copy)]
struct Ease {
    out: Vec2,
    into: Vec2,
}

impl Ease {
    // The y of the cubic (0,0) `out` `into` (1,1) where its x is `x`.
    fn at(&self, x: f32) -> f32 {
        let curve = |a: f32, b: f32, t: f32| {
            let u = 1. - t;
            3. * u * u * t * a + 3. * u * t * t * b + t * t * t
        };
        if x <= 0. || x >= 1. || (self.out[0] == self.out[1] && self.into[0] == self.into[1]) {
            return x.clamp(0., 1.);
        }
        let (mut low, mut high) = (0., 1.);
        for _ in 0..20 {
            let middle = (low + high) / 2.;
            if curve(self.out[0], self.into[0], middle) < x { low = middle } else { high = middle }
        }
        curve(self.out[1], self.into[1], (low + high) / 2.)
    }
}

pub(super) struct Key<T> {
    at: f32,
    from: T,
    to: T,
    hold: bool,
    // One per component, or one for all of them; none is linear.
    ease: Vec<Ease>,
    bend: Option<[Vec2; 2]>,
}

pub(super) enum Track<T> {
    Still(T),
    Moving(Vec<Key<T>>),
}

impl<T: Blend> Track<T> {
    // A property object (`{ "a": …, "k": … }`), or None when it's missing or unreadable.
    pub(super) fn read(v: &Value) -> Option<Self> {
        let k = v.get("k").unwrap_or(v);
        match k.as_array() {
            Some(keys) if keys.first().is_some_and(|key| key.get("t").is_some()) => Self::keys(keys),
            _ => T::read(k).map(Track::Still),
        }
    }

    pub(super) fn or(v: &Value, fallback: T) -> Self {
        Self::read(v).unwrap_or(Track::Still(fallback))
    }

    fn keys(list: &[Value]) -> Option<Self> {
        // A path's keyframe holds its shape in an array of one.
        let read = |v: &Value| T::read(v).or_else(|| T::read(v.get(0)?));
        let mut keys: Vec<Key<T>> = Vec::with_capacity(list.len());
        for (i, key) in list.iter().enumerate() {
            let from = read(&key["s"]).or_else(|| Some(keys.last()?.to.clone()));
            let Some(from) = from else { continue };
            let to = read(&key["e"]).or_else(|| read(&list.get(i + 1)?["s"])).unwrap_or_else(|| from.clone());
            let Some(at) = number(&key["t"]) else { continue };
            // Out of order: the search for the current key needs them sorted.
            if keys.last().is_some_and(|k| k.at > at) {
                continue;
            }
            let bend = Vec2::read(&key["to"]).zip(Vec2::read(&key["ti"])).map(|(to, ti)| [to, ti]).filter(|b| *b != [[0.; 2]; 2]);
            keys.push(Key { at, from, to, hold: number(&key["h"]) == Some(1.), ease: eases(key), bend });
        }
        (!keys.is_empty()).then_some(Track::Moving(keys))
    }

    pub(super) fn at(&self, t: f32) -> T {
        let keys = match self {
            Track::Still(value) => return value.clone(),
            Track::Moving(keys) => keys,
        };
        let next = keys.partition_point(|k| k.at <= t);
        let Some(key) = next.checked_sub(1).map(|i| &keys[i]) else { return keys[0].from.clone() };
        let Some(end) = keys.get(next).map(|k| k.at) else { return key.from.clone() };
        if key.hold {
            return key.from.clone();
        }
        let x = (t - key.at) / (end - key.at);
        let eased = |i: usize| key.ease.get(i).or(key.ease.first()).map_or(x, |ease| ease.at(x));
        key.bend.as_ref().and_then(|bend| key.from.along(&key.to, bend, eased(0))).unwrap_or_else(|| key.from.blend(&key.to, &eased))
    }
}

fn eases(key: &Value) -> Vec<Ease> {
    let component = |v: &Value, i: usize| v.get(i).and_then(Value::as_f64).or_else(|| number(v).map(f64::from)).map(|n| n as f32);
    let handle = |v: &Value, i: usize| Some([component(&v["x"], i)?.clamp(0., 1.), component(&v["y"], i)?]);
    let count = key["o"]["x"].as_array().map_or(1, |x| x.len().clamp(1, 3));
    (0..count).map_while(|i| Some(Ease { out: handle(&key["o"], i)?, into: handle(&key["i"], i)? })).collect()
}
