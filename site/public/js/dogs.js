import { bow } from "./belt.js";

// Waffle, the logo. One outline round circles [x, y, r], clockwise from the top of the head; a negative r is a hollow,
// and a number between two circles is the radius of the arc joining them. pose() with nothing asked of it is the logo
// exactly, and every movement is a change to these circles, so the dog always settles back into it.
const n = v => +v.toFixed(3);
const spin = ([x, y, r], [cx, cy], deg) => { const a = deg * Math.PI / 180, c = Math.cos(a), s = Math.sin(a); return [cx + (x - cx) * c - (y - cy) * s, cy + (x - cx) * s + (y - cy) * c, r]; };
const REST = Math.atan2(33.4, 35.4) * 180 / Math.PI + Math.asin(.5 * 48.67 / 58) * 180 / Math.PI;
// The hollow between ear and skull keeps its distance to both, wherever the ear goes.
const between = ([ax, ay], ra, [bx, by], rb) => { const dx = bx - ax, dy = by - ay, l = Math.hypot(dx, dy), t = (ra * ra - rb * rb + l * l) / (2 * l), h = Math.sqrt(Math.max(0, ra * ra - t * t)); return [ax + dx / l * t + dy / l * h, ay + dy / l * t - dx / l * h]; };

// The front leg in the logo, and the lower one it eases into as the body flattens and the logo's would sit level under
// the chin. [hollow under the chin, 1 / radius of the chest, paw, hollow behind the leg, shoulder]
const LEG = [[[76.4, 33.4, -3.6], 1 / 400, [88.6, 41.4, 5], [80.4, 55.4, -7], [76.4, 38, 0]], [[78, 32.6, -3.8], 1 / 17, [90.8, 51.4, 4.9], [78.2, 60.6, -6.4], [73, 45, 0]]];
const UP = 66;
const mix = (a, b, t) => Array.isArray(a) ? a.map((v, i) => mix(v, b[i], t)) : a + (b - a) * t;

/// x, y: how far the head has gone from where the logo has it. bend: 1 is the logo's arc, less is straighter.
/// ear, tail, hind, paw, nod: degrees.
export function pose({ x = 0, y = 0, bend = 1, ear = 0, tail = 0, hind = 0, paw = 0, nod = 0, low = 0 } = {}) {
  const neck = [66 + x, 26 + y], at = ([a, b, r]) => spin([a + x, b + y, r], neck, nod), fixed = ([a, b, r]) => [a + x, b + y, r];
  const slot = fixed([58, 23, -2.4]), root = [22.6, 56.4, -6.2];
  const cx = slot[0] - root[0], cy = root[1] - slot[1], chord = Math.hypot(cx, cy), R = chord * 58 / 48.67 / bend;
  const leaves = Math.atan2(cy, cx) * 180 / Math.PI + Math.asin(.5 * chord / R) * 180 / Math.PI;
  // Past UP degrees the ear would leave the skull from the front, so it stops there.
  const dome = at([65.4, 19.4, 10.8]), lobe = spin(fixed([33.4, 33.4, 11.8]), slot, Math.min(UP + nod, REST - leaves + ear));
  const dip = between(lobe, 25.41, dome, 21.69), hip = [30, 80], hind_ = c => spin(c, hip, Math.max(-12, Math.min(9, hind)));
  // As the body flattens the paw drops, so it still meets the belly in a hollow.
  const drop = Math.max(0, (REST - leaves) * .22);
  const [chin, breast, foot, pit, joint] = mix(...LEG, Math.max(low, Math.min(1, Math.max(0, (REST - leaves) / 22))));
  const chest = fixed(pit), shoulder = fixed(joint), rear = [36, 91.2, -7];
  const belly = Math.hypot(chest[0] - rear[0], chest[1] - rear[1]) * 1.262 / bend;
  const tip = spin([15, 49.6, 2.5], root, tail), stub = [12.8, 70.6, -1.7], curl = Math.max(11.5, Math.hypot(tip[0] - stub[0], tip[1] - stub[1]) / 2 + 1);
  const eye = at([70.2, 16.8, 2.5]);
  return { eye, d: bow([dome, at([78.4, 7.6, -3.4]), 60, at([85, 17.4, 6.4]), 34, fixed(chin), -1 / breast, spin(fixed(foot), shoulder, Math.max(-14, Math.min(12, paw + drop))), chest, belly,
    rear, hind_([22.2, 88.4, 4.6]), hind_([21.6, 78.8, -1.3]), hind_([12.6, 80.4, 4.6]), stub, curl, tip, -8.5, root, -R, slot, 30, lobe, 90, [dip[0], dip[1], -10.4]]) };
}

/// The whole dog as one path, the eye wound the other way so it stays a hole. blink: 0 open, 1 shut. eye: radius.
export function outline({ blink = 0, eye: r = 2.5, ...p } = {}) {
  const { d, eye: [x, y] } = pose(p), h = Math.max(.35, r * (1 - blink));
  return `${d}M${n(x - r)} ${n(y)}a${r} ${n(h)} 0 1 0 ${2 * r} 0a${r} ${n(h)} 0 1 0 ${-2 * r} 0Z`;
}
/// The dog as an svg. `box` is what of the drawing shows; `bg` fills it, for a tile.
export function draw({ c = "currentColor", bg = "", box = "0 0 100 100", attr = "", ...p } = {}) {
  const [bx, by, bw, bh] = box.split(" ").map(Number);
  return `<svg viewBox="${box}" aria-hidden="true" ${attr}>${bg ? `<path fill="${bg}" d="M${bx} ${by}h${bw}v${bh}h${-bw}z"/>` : ""}<path class="wf-body" fill="${c}" d="${outline(p)}"/></svg>`;
}
/// The app icon: the same dog zoomed in, the ear and the long body running off the tile. Its eye grows as it shrinks.
export const icon = (c, bg, small, move) => draw({ c, bg, x: 26, y: -24.6, bend: .98, low: 1, eye: small ? 3.3 : 2.6, box: "51.2 -27.4 74 74", ...move });
