use serde_json::{Value, json};
use tiny_skia::Pixmap;

use super::{Pace, model::Animation, picture, render::draw};

const WAFFLE: &[u8] = include_bytes!("../../testdata/waving-waffle.json");

fn read(v: Value) -> Result<Animation, &'static str> {
    Animation::read(v.to_string().as_bytes())
}

fn still(v: Value) -> Value {
    json!({ "a": 0, "k": v })
}

// A red 100x100 square at the top left of a 200x200 canvas, plus what `extra` puts on its layer.
fn square(extra: Value) -> Value {
    let mut layer = json!({ "ind": 1, "ty": 4, "ip": 0, "op": 60, "st": 0, "ks": {}, "shapes": [
        { "ty": "rc", "p": still(json!([50, 50])), "s": still(json!([100, 100])), "r": still(json!(0)) },
        { "ty": "fl", "c": still(json!([1, 0, 0])), "o": still(json!(100)) },
    ] });
    if let (Some(layer), Value::Object(extra)) = (layer.as_object_mut(), extra) {
        layer.extend(extra);
    }
    layer
}

fn scene(layers: Vec<Value>) -> Value {
    json!({ "w": 200, "h": 200, "fr": 30, "ip": 0, "op": 60, "layers": layers })
}

fn drawn(v: Value, t: f32) -> Pixmap {
    draw(&read(v).expect("a readable file"), t, 200).expect("a frame within its budget")
}

fn seen(frame: &Pixmap, x: u32, y: u32) -> [u8; 4] {
    let p = frame.pixel(x, y).expect("inside the frame");
    [p.red(), p.green(), p.blue(), p.alpha()]
}

const RED: [u8; 4] = [255, 0, 0, 255];
const CLEAR: [u8; 4] = [0; 4];

#[test]
fn a_keyframed_layer_moves_and_eases() {
    let moving = |ease: Value| {
        let mut first = json!({ "t": 0, "s": [0, 0] });
        first.as_object_mut().expect("an object").extend(ease.as_object().expect("an object").clone());
        scene(vec![square(json!({ "ks": { "p": { "a": 1, "k": [first, { "t": 60, "s": [100, 0] }] } } }))])
    };
    let linear = json!({ "i": { "x": 1, "y": 1 }, "o": { "x": 0, "y": 0 } });
    let late = json!({ "i": { "x": 1, "y": 1 }, "o": { "x": 0.9, "y": 0 } });
    let half = drawn(moving(linear), 30.);
    assert_eq!([seen(&half, 45, 50), seen(&half, 55, 50), seen(&half, 145, 50)], [CLEAR, RED, RED]);
    assert_eq!(seen(&drawn(moving(late), 30.), 45, 50), RED, "an eased one has barely left");
}

#[test]
fn masks_and_mattes_cut_a_layer() {
    let half = json!({ "v": [[0, 0], [50, 0], [50, 200], [0, 200]], "i": [[0, 0], [0, 0], [0, 0], [0, 0]], "o": [[0, 0], [0, 0], [0, 0], [0, 0]], "c": true });
    let masked = |mode: &str| drawn(scene(vec![square(json!({ "masksProperties": [{ "mode": mode, "inv": false, "o": still(json!(100)), "pt": still(half.clone()) }] }))]), 0.);
    assert_eq!([seen(&masked("a"), 25, 50), seen(&masked("a"), 75, 50)], [RED, CLEAR]);
    assert_eq!([seen(&masked("s"), 25, 50), seen(&masked("s"), 75, 50)], [CLEAR, RED]);

    let matte = square(json!({ "td": 1, "ks": { "p": still(json!([50, 0])) } }));
    let matted = drawn(scene(vec![matte, square(json!({ "ind": 2, "tt": 1 }))]), 0.);
    assert_eq!([seen(&matted, 25, 50), seen(&matted, 75, 50), seen(&matted, 125, 50)], [CLEAR, RED, CLEAR]);
}

#[test]
fn a_trimmed_stroke_stops_where_its_told() {
    let line = |end: f32| {
        let path = json!({ "v": [[0, 100], [200, 100]], "i": [[0, 0], [0, 0]], "o": [[0, 0], [0, 0]], "c": false });
        drawn(scene(vec![square(json!({ "shapes": [
            { "ty": "sh", "ks": still(path) },
            { "ty": "tm", "s": still(json!(0)), "e": still(json!(end)), "o": still(json!(0)) },
            { "ty": "st", "c": still(json!([1, 0, 0])), "o": still(json!(100)), "w": still(json!(10)), "lc": 1, "lj": 1 },
        ] }))]), 0.)
    };
    assert_eq!([seen(&line(100.), 150, 100), seen(&line(50.), 50, 100), seen(&line(50.), 150, 100)], [RED, RED, CLEAR]);
}

#[test]
fn a_nested_composition_plays_inside_its_own_box() {
    let mut v = scene(vec![json!({ "ty": 0, "refId": "inner", "w": 50, "h": 50, "ip": 0, "op": 60, "st": 0, "ks": { "p": still(json!([100, 100])) } })]);
    v["assets"] = json!([{ "id": "inner", "layers": [square(json!({}))] }]);
    let frame = drawn(v, 0.);
    assert_eq!([seen(&frame, 50, 50), seen(&frame, 125, 125), seen(&frame, 175, 175)], [CLEAR, RED, CLEAR]);
}

#[test]
fn the_waving_waffle_draws_and_moves() {
    let waffle = Animation::read(WAFFLE).expect("our own file");
    let pace = Pace::of(&waffle);
    assert_eq!(pace, Pace { count: 60, fps: 30. });
    let (first, later) = (picture(&waffle, 0, 320).expect("drawn"), picture(&waffle, 8, 320).expect("drawn"));
    assert_eq!(first.dimensions(), (320, 320));
    assert_ne!(first, later);
    let [b, g, r, a] = first.get_pixel(160, 240).0;
    assert!(a == 255 && r > g && g > b, "honey, blue first: {:?}", [b, g, r, a]);
}

#[test]
fn a_loop_comes_back_around() {
    let pace = Pace { count: 60, fps: 30. };
    assert_eq!([0., 1., 1.99, 2.01, 61.].map(|secs| pace.at(secs).0), [0, 30, 59, 0, 30]);
    assert!(pace.at(0.01).1 > 0. && pace.at(0.01).1 < 1. / 30.);
    let fast = read(json!({ "w": 10, "h": 10, "fr": 60, "ip": 0, "op": 120, "layers": [square(json!({}))] })).expect("a readable file");
    assert_eq!(Pace::of(&fast), Pace { count: 60, fps: 30. });
}

#[test]
fn hostile_files_are_turned_away() {
    let with = |key: &str, value: Value| {
        let mut v = scene(vec![square(json!({}))]);
        v[key] = value;
        read(v)
    };
    assert!(with("w", json!(100_000)).is_err() && with("h", json!(0)).is_err() && with("fr", json!(-1)).is_err() && with("op", json!(0)).is_err());
    assert!(Animation::read(&vec![b' '; super::model::MOST_BYTES + 1]).is_err());
    assert!(Animation::read(format!("{}{}", "[".repeat(100_000), "]".repeat(100_000)).as_bytes()).is_err());
    assert!(read(scene(vec![json!({ "ty": 3 }); 10_000])).is_err());
    let endless = with("op", json!(1e12)).expect("cut short instead");
    assert!(Pace::of(&endless).count <= 18_000);
}

#[test]
fn a_frame_that_would_never_end_is_given_up() {
    let started = std::time::Instant::now();
    // A composition that holds itself eight times over.
    let nested = json!({ "ty": 0, "refId": "a", "w": 200, "h": 200, "ip": 0, "op": 60, "st": 0, "ks": {} });
    let mut v = scene(vec![nested.clone(); 8]);
    v["assets"] = json!([{ "id": "a", "layers": vec![nested; 8] }]);
    let _ = draw(&read(v).expect("a readable file"), 0., 320);
    // Repeaters of repeaters.
    let repeat = json!({ "ty": "rp", "c": still(json!(1_000_000)), "o": still(json!(0)), "m": 1, "tr": { "p": still(json!([1, 1])), "s": still(json!([100, 100])) } });
    let mut shapes = vec![json!({ "ty": "rc", "p": still(json!([50, 50])), "s": still(json!([1e30, 1e30])), "r": still(json!(5)) }), json!({ "ty": "fl", "c": still(json!([1, 0, 0])), "o": still(json!(50)) })];
    shapes.extend(vec![repeat; 6]);
    let _ = draw(&read(scene(vec![square(json!({ "shapes": shapes })); 200])).expect("a readable file"), 0., 320);
    assert!(started.elapsed().as_secs() < 60, "took {:?}", started.elapsed());
}
