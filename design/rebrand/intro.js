// The first launch, once: a ball bounces through the dark, Waffle runs after it, so long that its body fills the window,
// the eye opens, the camera pulls back to the logo, and the ball lands on its nose and floods everything with colour.
// Every frame is worked out from `t` alone, so it can be scrubbed; `BEATS` is the clock the sound is written on.
import { outline } from "./dogs.js";
import { skeleton, flesh, contour } from "./gallop.js";

export const B = .45, W = 1200, H = 761;
export const BEATS = { bounce: [1, 2, 3], run: 4, hush: 11, eye: 12, blink: 12.8, pull: 13.5, logo: 15, boop: 17, name: 17.75, letter: .25, bark: [20, 20.5], settle: 21.5, settled: 23, end: 25 };
export const LENGTH = BEATS.end * B;
// Each time it crosses it is nearer: beats from and to, which way, pixels to a unit, how far down the window its body is.
export const PASSES = [[4, 7, 1, 3.2, .62], [6.9, 8.4, -1, 4.8, .38], [8.3, 9.4, 1, 7, .75], [9.3, 10.1, -1, 10.5, .27], [10, 10.6, 1, 16, .6], [10.25, 10.8, -1, 40, .5, 44]];
const LIME = "#DDEB3C", INK = "#15321F", NIGHT = "#0D1F14";
const THEMES = { light: { page: "#F8F9FB", name: "#15321F" }, dark: { page: "#17181A", name: "#D8E555" } };

const clamp = (v, a = 0, b = 1) => Math.max(a, Math.min(b, v)), part = (t, a, b) => clamp((t - a) / (b - a)), mix = (a, b, k) => a + (b - a) * k;
const out = k => 1 - (1 - k) ** 3, smooth = k => k * k * (3 - 2 * k), inOut = k => k < .5 ? 8 * k ** 4 : 1 - (2 - 2 * k) ** 4 / 2;
// A spring from 0 to 1, let go at 0: `f` swings a second, `z` how soon it settles.
const spring = (t, f, z) => { if (t <= 0) return 0; const w = 2 * Math.PI * f, d = w * Math.sqrt(1 - z * z); return 1 - Math.exp(-z * w * t) * (Math.cos(d * t) + z * w / d * Math.sin(d * t)); };
// A knock that rings out: 0, a swing, and back to 0.
const knock = (t, f, d) => t <= 0 ? 0 : Math.sin(2 * Math.PI * f * t) * Math.exp(-d * t);

// The dog's front half at a run. It is cut off at CUT, where the endless body joins on.
const CUT = -26, FRAMES = 28, LONG = 104, run = [];
function runner(k) {
  const i = ((Math.floor(k * FRAMES) % FRAMES) + FRAMES) % FRAMES;
  if (!run[i]) {
    const { d, eye } = flesh(skeleton(i / FRAMES, LONG)), body = (x, y) => Math.max(d(x, y), CUT - x);
    const inside = []; for (let y = 0; y < 110; y += .25) if (d(CUT + 2, y) < 0) inside.push(y);
    run[i] = { path: new Path2D(contour(body, [CUT - 4, -16, 185, 126], 1)), eye, top: inside[0], foot: inside[inside.length - 1] };
  }
  return run[i];
}
let MID = 0;
export const ready = () => { for (let i = 0; i < FRAMES; i++) { const f = runner(i / FRAMES); MID += (f.top + f.foot) / 2 / FRAMES; } };
// How far ahead of the skeleton's zero its nose gets.
const REACH = 142;

// Where in a pass it is: the way the head has gone, in units, from just off one side to where its cut is off the other.
export function pass([from, to, dir, unit], t) {
  const k = (t / B - from) / (to - from), wide = W / unit;
  return { k, head: mix(-6, wide + REACH - CUT + 4, k), wide, dir, unit };
}
function drawPass(c, p, t) {
  const { k, head, wide, dir, unit } = pass(p, t);
  if (k <= 0) return;
  const stride = head / 122, f = runner(stride), mid = MID, thick = p[5] ?? 25, gap = 5 + unit * .55;
  c.save();
  if (dir < 0) { c.translate(W, 0); c.scale(-1, 1); }
  c.translate(0, p[4] * H); c.scale(unit, unit); c.translate(0, -mid);
  const at = head - REACH, join = at + CUT + 3;
  const body = new Path2D();
  // The body ripples behind the shoulders, less the further back it is.
  const line = (x, end) => { const s = join - x, near = smooth(clamp(1 - s / (p[5] ? 14 : 120))), sway = Math.sin(s / 17 - stride * 2 * Math.PI) * 2 * smooth(clamp(s / 90)); return mix(mid + end * thick / 2 + sway, end < 0 ? f.top : f.foot, near); };
  if (join > -4) {
    const step = Math.max(2, 14 / unit), to = Math.min(join, wide + 6);
    body.moveTo(-6, line(-6, -1));
    for (let x = -6; x < to; x += step) body.lineTo(x, line(x, -1));
    body.lineTo(to, line(to, -1)); body.lineTo(to, line(to, 1));
    for (let x = to; x > -6; x -= step) body.lineTo(x, line(x, 1));
    body.lineTo(-6, line(-6, 1)); body.closePath();
  }
  const head_ = new Path2D(); head_.addPath(f.path, new DOMMatrix([1, 0, 0, 1, at, 0]));
  c.lineJoin = "round"; c.strokeStyle = NIGHT; c.fillStyle = LIME; c.lineWidth = 2 * gap / unit;
  c.stroke(body); if (at + CUT < wide) c.stroke(head_);
  c.fill(body); if (at + CUT < wide) { c.fill(head_); c.fillStyle = NIGHT; c.beginPath(); c.arc(at + f.eye[0], f.eye[1], 2.7, 0, 7); c.fill(); }
  c.restore();
}

function ball(c, x, y, r, squash = 0, turn = 0, gap = 0) {
  c.save(); c.translate(x, y + r * squash); c.scale(1 + squash * .55, 1 - squash);
  if (gap) { c.fillStyle = NIGHT; c.beginPath(); c.arc(0, 0, r + gap, 0, 7); c.fill(); }
  c.fillStyle = LIME; c.beginPath(); c.arc(0, 0, r, 0, 7); c.fill(); c.clip();
  c.rotate(turn); c.strokeStyle = INK; c.lineWidth = r * .15; c.lineCap = "round";
  for (const s of [-1, 1]) { c.beginPath(); c.arc(s * r * 1.42, 0, r * 1.02, 0, 7); c.stroke(); }
  c.restore();
}

// waffle, a letter at a time, as design/rebrand/waffle-name.svg has it.
const LETTERS = [
  { line: "M10 46L24.500 82L38.500 50L52.500 82L67 46", mid: 38 },
  { fill: "M118.694 36.962A7 7 0 0 0 125.062 36.593A9.75 9.75 0 0 1 139.75 45L139.75 82.5A9.75 9.75 0 0 1 124.783 90.737A7 7 0 0 0 118.308 90.205A29 29 0 1 1 118.694 36.962ZM111.4 63.5a7.4 7.4 0 1 0 -14.8 0a7.4 7.4 0 1 0 14.8 0Z", mid: 107 },
  { line: "M160 82.500V30A15 15 0 0 1 175 15M152.500 47H181", mid: 165 },
  { line: "M197 82.500V30A15 15 0 0 1 212 15M176 47H211", mid: 200 },
  { line: "M233.500 14.500V82.500", mid: 233 },
  { fill: "M303.994 62.92A4 4 0 0 1 299.995 67L265 67A3.3 3.3 0 0 0 265 73.6L287.349 73.6A7.5 7.5 0 0 1 291.656 87.24A29 29 0 1 1 303.994 62.92ZM263.171 53.14A15 15 0 0 1 286.829 53.14A2.7 2.7 0 0 1 284.7 57.5L265.3 57.5A2.7 2.7 0 0 1 263.171 53.14Z", mid: 275 },
].map(l => ({ ...l, path: new Path2D(l.line ?? l.fill) }));
function name(c, x, y, scale, ink, t) {
  c.save(); c.translate(x, y); c.scale(scale, scale); c.translate(0, -4);
  c.fillStyle = c.strokeStyle = ink; c.lineWidth = 19.5; c.lineCap = c.lineJoin = "round";
  LETTERS.forEach((l, i) => {
    const since = t - (BEATS.name + i * BEATS.letter) * B + .06;
    if (since <= 0) return;
    // Each drops in from above and squashes where it lands.
    const fall = clamp(since / .11), hit = knock(since - .11, 3.4, 11) * .3;
    c.save(); c.translate(l.mid, 92 - (1 - fall * fall) * 150); c.scale(1 + hit * .6, 1 - hit); c.translate(-l.mid, -92); c.globalAlpha = clamp(since / .05);
    if (l.line) c.stroke(l.path); else c.fill(l.path, "evenodd");
    c.restore();
  });
  c.restore();
}

// Where the logo stands on its own, and where the sign-in screen has it (src/login/frame.rs): the box's corner and unit.
const ALONE = [600 - 158, 142, 3.16], HOME = [618.4, 188.9, 3.832], PANEL = [432, 12, 756, 737, 20];
const NAME = { alone: [600 - 137, 520, .9], home: [36, 45.4, .335] };
const EYE = [70.2, 16.8], NOSE = [83.6, 10.7];
export const boopAt = [ALONE[0] + NOSE[0] * ALONE[2], ALONE[1] + NOSE[1] * ALONE[2]];

// What the dog itself is doing, whatever it's drawn on.
function posture(t) {
  const b = t / B, since = at => t - at * B, bark = BEATS.bark.reduce((s, at) => s + Math.max(0, knock(since(at) + .04, 2.4, 7)), 0);
  const look = smooth(part(b, 15.5, 16.2)) * (1 - part(b, 17, 17.05));
  const idle = Math.max(0, b - BEATS.settled), wag = Math.sin(Math.PI * clamp((b - BEATS.bark[0]) / 2.6)) ** 2;
  return {
    nod: -11 * look + 13 * knock(since(17), 3, 7) - 13 * bark, ear: -26 * knock(since(14.75), 2.6, 5) - 12 * look + 24 * knock(since(17), 2.8, 5.5) + 26 * bark, paw: 12 * bark,
    tail: 15 * wag * Math.sin(t * 34) + 10 * knock(since(14.8), 3, 5), hind: -8 * bark, blink: Math.max(Math.sin(Math.PI * part(b, 17, 17.45)), Math.sin(Math.PI * part(idle, .7, 1))),
    lift: 7.5 * bark,
  };
}
function dog(c, [x, y, unit], ink, { lift = 0, ...p }) { c.save(); c.translate(x, y - lift * unit); c.scale(unit, unit); c.fillStyle = ink; c.fill(new Path2D(outline(p)), "evenodd"); c.restore(); }

function rounded(c, [x, y, w, h, r]) { c.beginPath(); c.roundRect(x, y, w, h, r); }

// The sign-in's left column, a piece at a time out of its picture: [top, bottom].
const PIECES = [[120, 226], [238, 288], [292, 480], [690, 745]];

/// Draws the moment `t` seconds in. `shot` is the real sign-in screen it ends on.
export function draw(c, t, { theme = "light", shot, still = false } = {}) {
  const b = t / B, look = THEMES[theme];
  if (still) return drawStill(c, t, look, shot);
  c.save(); c.fillStyle = NIGHT; c.fillRect(0, 0, W, H);
  if (b < BEATS.hush) {
    const heavy = part(b, 9, 11) ** 2 * 7; c.translate(Math.sin(t * 71) * heavy, Math.cos(t * 83) * heavy);
    ballIn(c, b);
    PASSES.forEach((p, i) => { chased(c, p, t); drawPass(c, p, t); });
  } else if (b < BEATS.boop) {
    pullBack(c, t, b);
    if (b > 16) { const k = part(b, 16, BEATS.boop), r = 30; ball(c, boopAt[0] + 60 * (1 - k), mix(-60, boopAt[1] - r, k * k), r, 0, -k * 3); }
  } else flooded(c, t, b, look, shot);
  c.restore();
}

function ballIn(c, b) {
  if (b > 4.2) return;
  const r = 26, floor = .62 * H + 118, x = 300 * b, u = b < 1 ? b : b % 1, high = 250;
  const y = floor - r - (b < 1 ? (1 - u * u) * 620 : 4 * high * u * (1 - u)), near = b < .9 ? 0 : Math.min(u, 1 - u), squash = near < .07 && b > .9 ? .3 * (1 - near / .07) : 0;
  // What it lands on, only there while it does.
  BEATS.bounce.forEach(at => { const k = part(b, at, at + .9); if (k > 0 && k < 1) { c.save(); c.globalAlpha = (1 - k) ** 2 * .5; c.strokeStyle = LIME; c.lineWidth = 3 * (1 - k) + .5; c.beginPath(); c.ellipse(300 * at, floor, 26 + 130 * out(k), 5 + 17 * out(k), 0, 0, 7); c.stroke(); c.restore(); } });
  ball(c, x, y, r, squash, b * 2.4);
}
// The ball just ahead of its nose, once it has turned round.
function chased(c, p, t) {
  const { k, head, dir, unit } = pass(p, t);
  if (k <= -.4 || k > 1 || unit > 20 || p === PASSES[0]) return;
  const x = (head + 26) * unit, bob = Math.abs(Math.sin(head / 24)) * 34 * unit * .8;
  ball(c, dir > 0 ? x : W - x, p[4] * H + 22 * unit - bob, 7 * unit, 0, head / 14 * dir, 5 + unit * .55);
}

function pullBack(c, t, b) {
  const far = ALONE[2], near = Math.hypot(W, H) / 2 / 5.1, k = inOut(part(b, BEATS.pull, BEATS.logo)), unit = near * (far / near) ** k;
  // Seen from this close, the eye is all there is. It drifts to its place at the same rate the rest shrinks.
  const go = (near - unit) / (near - far), ex = mix(W / 2, ALONE[0] + EYE[0] * far, go), ey = mix(H / 2, ALONE[1] + EYE[1] * far, go);
  const since = t - BEATS.eye * B, wide = spring(since, 2.6, .8), open = spring(since - .05, 2.1, .62) * (1 - Math.sin(Math.PI * part(b, BEATS.blink, BEATS.blink + .45)) ** .7);
  const p = posture(t);
  if (k <= 0) { c.fillStyle = LIME; c.fillRect(-20, -20, W + 40, H + 40); if (since > 0) { c.fillStyle = NIGHT; c.beginPath(); c.ellipse(ex, ey, 2.5 * unit * wide, Math.max(4, 2.5 * unit * open) * clamp(since / .06), 0, 0, 7); c.fill(); } return; }
  dog(c, [ex - EYE[0] * unit, ey - EYE[1] * unit, unit], LIME, { ...p, eye: 2.5 });
}

function flooded(c, t, b, look, shot) {
  const s = inOut(part(b, BEATS.settle, BEATS.settled)), r = 30 + 1500 * out(part(b, BEATS.boop, BEATS.boop + 1.7)) ** 1.25, p = posture(t);
  const place = ALONE.map((v, i) => mix(v, HOME[i], s)), full = [0, 0, W, H, 0], panel = full.map((v, i) => mix(v, PANEL[i], i === 4 ? clamp(s * 2.5) : s));
  if (r < 1400) dog(c, ALONE, LIME, p);
  if (s > 0) {
    c.fillStyle = look.page; c.fillRect(0, 0, W, H);
    if (shot) PIECES.forEach(([top, foot], i) => { const k = out(part(b, BEATS.settle + 1.15 + i * .16, BEATS.settle + 2.3 + i * .16)); if (k > 0) { c.save(); c.globalAlpha = k; c.drawImage(shot, 0, top * 2, 431 * 2, (foot - top) * 2, 0, top + 18 * (1 - k), 431, foot - top); c.restore(); } });
  }
  // The name goes left before it goes up, clear of the dog's hind legs.
  const aside = inOut(part(b, BEATS.settle - .25, BEATS.settled - .3)), up = inOut(part(b, BEATS.settle + .15, BEATS.settled + .1)), spot = [mix(NAME.alone[0], NAME.home[0], aside), mix(NAME.alone[1], NAME.home[1], up), mix(NAME.alone[2], NAME.home[2], aside)];
  if (s > 0) name(c, ...spot, look.name, t);
  c.save();
  if (r < 1400) { c.beginPath(); c.arc(boopAt[0], boopAt[1] - 20, r, 0, 7); c.clip(); }
  rounded(c, panel); c.fillStyle = LIME; c.fill(); c.clip();
  // A second, fainter ring on the first one's heels.
  const ring = part(b, BEATS.boop + .25, BEATS.boop + 2); if (ring > 0 && ring < 1) { c.strokeStyle = `rgb(255 255 255 / ${.5 * (1 - ring) ** 2})`; c.lineWidth = 46 * (1 - ring); c.beginPath(); c.arc(boopAt[0], boopAt[1], 1250 * out(ring), 0, 7); c.stroke(); }
  dog(c, place, INK, p); name(c, ...spot, INK, t);
  c.restore();
}

// With reduced motion: the finished logo comes up, then the sign-in screen, with nothing moving.
function drawStill(c, t, look, shot) {
  c.fillStyle = LIME; c.fillRect(0, 0, W, H); dog(c, ALONE, INK, {}); name(c, ...NAME.alone, INK, 99);
  const k = smooth(part(t, 1.6, 2)); if (k > 0 && shot) { c.save(); c.globalAlpha = k; c.fillStyle = look.page; c.fillRect(0, 0, W, H); c.drawImage(shot, 0, 0, W, H); c.restore(); }
}
