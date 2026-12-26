// The valley the page opens on. What's far away is painted once and only the clouds slide over it; the hill in front is alive:
// its grass, trees and flowers go with the wind, and the grass bends out of the way of the pointer, a ball or the dog.
import { ball } from "./ball.js";
import { balloon, basket, CHIMNEY, chalet, clamp, cow, cowHead, cowTail, crown, dot, fence, fir, kennel, mix, owl, rnd, sheep, sheepHead, signpost, stump, toadstool, trunk, tuft } from "./paint.js";
import { birds, cloud, smoke } from "./air.js";
import { sheet, turf } from "./turf.js";
import { valley } from "./valley.js";

const CELL = 22, nod = (a, s, p) => t => Math.sin(t * s + p) * a + Math.max(0, Math.sin(t * s * .37 + p)) ** 6 * a * 1.6;
// What stands on the hill: [what, across the page from 0 to 1, its nudge in units, how far below the crest, how big].
const ART = {
  chalet: [370, 236, 158, 232, chalet], kennel: [120, 96, 46, 90, kennel], signpost: [96, 96, 47, 93, signpost], stump: [130, 66, 66, 58, stump], cow: [112, 68, 54, 66, cow], cowHead: [44, 48, 21, 24, cowHead], cowTail: [22, 42, 6, 3, cowTail], sheep: [56, 48, 28, 46, sheep], sheepHead: [32, 34, 14, 16, sheepHead], owl: [30, 40, 15, 38, owl], toadstool: [36, 34, 18, 31, g => toadstool(g, 0, 0, 1)], basket: [64, 44, 32, 42, basket], balloon: [104, 148, 52, 146, balloon],
  ...Object.fromEntries(["leaf", "blossom", "birch", "dusk"].flatMap(k => [[`${k}Trunk`, [70, 90, 35, 88, g => trunk(g, k)]], ...[0, 1, 2].map(n => [k + n, [124, 112, 62, 104, g => crown(g, n, k)]])])), fir1: [62, 104, 31, 102, g => fir(g, -1, 3)], fir2: [62, 104, 31, 102, g => fir(g, -1, 8)], darkFir: [62, 104, 31, 102, g => fir(g, -1, 5, ["#0E2F24", "#17432F", "#28623F", "#4B8656"])],
  birchTrunk: [70, 122, 35, 119, g => { g.scale(.9, 1.34); trunk(g, "birch"); }], ...Object.fromEntries([0, 1, 2].map(n => ["birch" + n, [100, 150, 50, 143, g => { g.translate(0, -30); g.scale(.74, 1.02); crown(g, n, "birch"); }]])),
  ...Object.fromEntries([["lupin", 1], ["lupin", 2], ["poppy", 3], ["bell", 4], ["daisy", 5]].map(([k, n], i) => [`tuft${i}`, [66, 72, 33, 68, g => tuft(g, k, n)]])),
};
/// Collects pictures and where they stand. `add(name, x, y, size, more)`: the foot at (x, y), size pixels to a unit.
export function crowd(dress) {
  const art = [], have = new Map(), things = [];
  const add = (name, x, y, s, more = {}) => { const [w, h, a, b, art_] = ART[name], paint = dress ? dress(art_, name, more.lit) : art_, key = name + (more.way ?? 1); if (!have.has(key)) { have.set(key, art.length); art.push({ size: [w, h], pin: [a, b], s, paint: more.way === -1 ? g => { g.translate(w - 2 * a, 0); g.scale(-1, 1); paint(g); } : paint }); } const o = art[have.get(key)]; o.s = Math.max(o.s, s); things.push({ art: have.get(key), x, y, w: w * s, h: h * s, pin: [more.way === -1 ? 1 - a / w : a / w, b / h], ...more, sway: (more.sway ?? 0) * s, leaf: (more.leaf ?? 0) * s }); };
  /// A tree is a trunk and three coats of leaves, each with its own mind.
  const tree = (kind, x, y, s, more = {}) => { const p = x * .7; add(`${kind}Trunk`, x, y, s, { ...more, sway: 1.6, phase: p }); [0, 1, 2].forEach(n => add(kind + n, x, y, s, { ...more, sway: [3.4, 4.6, 6][n], leaf: [.25, .55, .85][n], phase: p + n * .5 })); };
  const pine = (name, x, y, s, more = {}) => add(name, x, y, s, { sway: 4, leaf: .18, phase: x * .9, ...more });
  const grazer = (kind, x, y, s, p, more = {}) => { const w = more.way ?? 1, up = more.up ? 1 : 0; if (kind === "cow") { add("cowTail", x + w * 47 * s, y - 54 * s, s, { ...more, turn: nod(.22 * w, 1.1, p), foot: y }); add("cow", x, y, s, more); add("cowHead", x - w * 44 * s, y - (up ? 54 : 34) * s, s, { ...more, turn: t => nod(.05, .8, p)(t) * w - (up ? 0 : .5 * w), foot: y }); } else { add("sheep", x, y, s, more); add("sheepHead", x - w * 20 * s, y - (up ? 25 : 13) * s, s, { ...more, turn: t => nod(.07, .9, p)(t) * w - (up ? 0 : .45 * w), foot: y }); } };
  return { add, tree, pine, grazer, things, get art() { return art; } };
}
const KEEP = [[0, "#EDF39A"], [.10, "#D3E254"], [.36, "#A9CE3F"], [.62, "#79B23C"], [.82, "#3F8038"], [1, "#15321F"]];
/// The ground under the grass: bands of colour and long strokes of the brush, running with the hill.
export function ground(W, H, crest, stops, r, k = 1, glow = 1) {
  const c = document.createElement("canvas"), g = c.getContext("2d"); c.width = Math.ceil(W * k); c.height = Math.ceil(H * k); g.scale(k, k); let top = H; for (let x = 0; x <= W; x += 40) top = Math.min(top, crest(x)); g.lineCap = "round"; const f = g.createLinearGradient(0, 0, 0, 1); for (const [at, ink] of stops) f.addColorStop(at, ink);
  for (let x = 0; x < W; x += 12) { const y = crest(x + 6) - 6; g.save(); g.translate(x, y); g.scale(1, H - y); g.fillStyle = f; g.fillRect(0, 0, 12.5, 1.02); g.restore(); }
  for (let i = 0; i < W * (H - top) / 2600; i++) { const d = r() ** 1.5, x = r() * W * 1.1 - W * .05, l = (30 + 190 * d) * (.5 + r()), y = q => mix(crest(q), H, d), light = r() < .55; g.strokeStyle = light ? `rgba(255,255,170,${(.10 + r() * .12) * glow})` : `rgba(30,95,40,${.05 + r() * .09})`; g.lineWidth = (2 + 24 * d) * (.4 + r()); g.beginPath(); g.moveTo(x, y(x)); g.quadraticCurveTo(x + l / 2, y(x + l / 2) - 4 * d, x + l, y(x + l)); g.stroke(); }
  return [c, g];
}
/// A shadow on the grass, a little to the side away from the sun.
export const shadow = (g, x, y, w, h, a = .30) => { for (const [q, b] of [[1, .5], [.8, .5]]) dot(g, `rgba(18,62,36,${a * b})`, x, y, w * q, h * q); };

/// A unit of the drawing on a page W wide seen through a window V tall. The front door is 65 of them, a cow 66, the dog about 48.
const unit = (W, V) => W >= 1000 ? clamp(Math.min(W / 1440, V / 800), .70, 1.9) : clamp(W / 520, .62, 1.12);
export function meadow(root, still) {
  const [back, sky, far, near, over] = ["i", "canvas", "canvas", "canvas", "canvas"].map(n => document.createElement(n)), things = document.createElement("i"); back.className = "clouds"; things.className = "things"; root.append(sky, back, far, things, near); over.className = "grass-front"; document.querySelector("canvas.dog").after(over);
  const field = turf(near), og = over.getContext("2d"), mask = document.createElement("canvas"), mg = mask.getContext("2d");
  let W = 0, H = 0, V = 0, k = 1, u = 1, hill = [0, 0, .5, .3], t = 40, nap = new Float32Array(4), cols = 1, rows = 1, live = 0, held = "", place = null;
  const crest = x => { const q = (x / W - hill[2]) / hill[3]; return mix(hill[0], hill[1], Math.exp(-q * q)); }, flat = (c, d) => { c.width = W * d; c.height = H * d; c.style.width = W + "px"; c.style.height = H + "px"; const g = c.getContext("2d"); g.scale(d, d); return g; };
  const painting = (home, clear) => {
    const wide = W >= 1000, small = W < 700, d = Math.min(small ? 2 : 1.5, devicePixelRatio || 1), r = rnd(11), low = hill[1] + 40, sun = wide ? [W * .735, hill[1] - Math.min(V * .52, hill[1] * .70)] : small ? [W * .86, hill[1] * .27] : [W * .84, hill[1] * .44], sr = small ? 30 : clamp(V * .062, 34, 88);
    let g = flat(sky, d), f = g.createLinearGradient(0, 0, 0, low); for (const [at, c] of [[0, "#8CCDEC"], [.34, "#B0DDEE"], [.62, "#D2ECE8"], [.84, "#EDF6DA"], [1, "#FAFACB"]]) f.addColorStop(at, c); g.fillStyle = f; g.fillRect(0, 0, W, H);
    // The brush: long flat strokes, each a touch lighter or darker than the air under it.
    g.lineCap = "round"; for (let i = 0; i < W * .9; i++) { const y = r() * low, x = r() * W * 1.2 - W * .1, l = 60 + r() * 220; g.strokeStyle = r() < .5 ? "rgba(255,255,248,.034)" : "rgba(86,170,205,.022)"; g.lineWidth = 3 + r() * 15; g.beginPath(); g.moveTo(x, y); g.quadraticCurveTo(x + l / 2, y - 5 + r() * 6, x + l, y + r() * 5); g.stroke(); }
    f = g.createRadialGradient(...sun, sr * .6, ...sun, sr * 5.4); f.addColorStop(0, "rgba(255,253,205,.95)"); f.addColorStop(.35, "rgba(253,252,205,.42)"); f.addColorStop(1, "rgba(253,252,210,0)"); g.fillStyle = f; g.fillRect(0, 0, W, H);
    const b = ball(sr, { felt: "#E4F04A", dark: "#CBDB2B", light: "#F7FBA6" }), s = sr * 2 + 4; g.save(); g.translate(...sun); g.rotate(-.5); g.drawImage(b, -s / 2, -s / 2, s, s); g.restore();
    g = flat(far, d); valley(g, { W, high: hill[1], low: hill[0], u, sun: sun[0], wide, dog: home });
    // Mist lies over the woods where the words are, so they stay easy to read.
    if (wide) { g.save(); g.globalCompositeOperation = "source-atop"; g.translate(W * .23, hill[1] - 26 * u); g.scale(W * .34, 105 * u); f = g.createRadialGradient(0, 0, 0, 0, 0, 1); f.addColorStop(0, "rgba(236,247,232,.66)"); f.addColorStop(.6, "rgba(236,247,232,.50)"); f.addColorStop(1, "rgba(236,247,232,0)"); g.fillStyle = f; g.fillRect(-1, -1, 2, 2); g.restore(); }

    // The hill, from its top down.
    const all = crowd(), { add, tree, pine, grazer } = all, X = (q, n = 0) => q * W + n * u, on = (x, n = 0) => crest(x) + n * u, hut = wide ? W - 150 * u : X(.10), hs = wide ? u * 1.25 : u * 1.12, v = clamp((H - hill[0]) / (240 * u), .45, 1), door = hut - 14 * hs;
    if (wide) { pine("fir1", W - 6 * u, on(W) + 8, 4.1 * u, { behind: true }); pine("fir2", W - 88 * u, on(W) + 8, 3.3 * u, { behind: true }); tree("leaf", W - 42 * u, on(W) + 12 * u, 3.3 * u, { behind: true }); tree("blossom", hut - 104 * u, on(hut - 104 * u) + 7 * u, 2.1 * u, { behind: true }); } else { tree("blossom", hut + 190 * hs, on(hut + 190 * hs) + 6 * u, 1.45 * u, { behind: true }); tree("leaf", hut - 60 * hs, on(hut) + 6, 2.6 * u, { behind: true }); pine("fir1", W - 4 * u, on(W) + 6, 1.8 * u, { behind: true }); }
    add("chalet", hut, on(hut) + 9 * u, hs);
    if (wide) { add("kennel", W - 92 * u, on(W - 92 * u) + 70 * u, 1.4 * u, { room: true }); add("signpost", X(.606), on(X(.606)) + 104 * u * Math.max(.8, v), 1.06 * u); add("stump", X(.435), mix(on(X(.435)), H, .52), 1.15 * u, { room: true }); grazer("cow", X(.262), on(X(.262)) + 26 * u, u, 1); grazer("cow", X(.352), on(X(.352)) + 8 * u, .92 * u, 4, { up: true, way: -1 }); for (const [x, y, s, p, way, up] of [[.106, 44, .95, 0, 1, 0], [.150, 60, 1.05, 2, -1, 0], [.186, 34, .90, 5, 1, 1], [.468, 10, .84, 3, -1, 0], [.512, 18, .90, 6, 1, 1]]) grazer("sheep", X(x), on(X(x)) + y * u * v, s * u, p, { way, up }); }
    else { add("kennel", X(.42), on(X(.42)) + 48 * u, 1.2 * u, { room: true }); grazer("sheep", X(.93), on(X(.93)) + 22 * u, .9 * u, 2); if (!small) { grazer("cow", X(.60), on(X(.60)) + 46 * u, .9 * u, 1); grazer("sheep", X(.86), on(X(.86)) + 60 * u, u, 4, { way: -1, up: 1 }); } }
    if (clear) for (let i = all.things.length; i--;) if (all.things[i].x > clear[0] && all.things[i].x < clear[1]) all.things.splice(i, 1);
    // The footpath, down from the door.
    const deep = (x, y) => clamp((y - crest(x)) / (H - crest(x)), 0, 1), S = (a, b, x) => { const q = clamp((x - a) / (b - a), 0, 1); return q * q * (3 - 2 * q); }, run = wide ? W * .20 : W * -.36, mid = q => door - run * S(0, .55, q) + run * .22 * S(.30, .72, q) - run * .55 * S(.58, 1.1, q), broad = q => (wide ? mix(12, 66, q ** 1.1) : mix(11, 52, q ** 1.1)) * u, y0 = hill[1];
    const [soil, sg] = ground(W, H, crest, KEEP, r, 1), at = q => { const x = mid(q); return [x, mix(crest(x) + 8 * u, H, q)]; }; sg.save(); for (const [ink, more] of [["rgba(96,130,50,.55)", 5 * u], ["#E9DDB2", 0]]) { sg.fillStyle = ink; sg.beginPath(); const L = [], R = []; for (let i = 0; i <= 60; i++) { const q = i / 60, [x, y] = at(q), w = broad(q) + more * (.3 + q); L.push([x - w + Math.sin(i * 1.9) * w * .05, y]); R.push([x + w + Math.sin(i * 2.3) * w * .05, y]); } [...L, ...R.reverse()].forEach(([x, y], i) => i ? sg.lineTo(x, y) : sg.moveTo(x, y)); sg.fill(); }
    // Flagstones, laid by eye.
    for (let q = .006, i = 0; q < 1; i++) { const [x, y] = at(q), w = broad(q), n = i % 2 ? 2 : 3, tall_ = (3.4 + q * 17) * u; for (let j = 0; j < n; j++) { const cx = x + ((j + .5) / n * 2 - 1) * w * .86 + (r() - .5) * w * .10, rx = w / n * (.76 + r() * .14), ry = tall_ * (.44 + r() * .08); sg.fillStyle = "rgba(120,104,66,.45)"; sg.beginPath(); sg.ellipse(cx + 1, y + ry * .22, rx, ry, 0, 0, 7); sg.fill(); sg.fillStyle = ["#CFCBB6", "#DAD6C2", "#C3C0AE"][r() * 3 | 0]; sg.beginPath(); sg.ellipse(cx, y, rx, ry, (r() - .5) * .1, 0, 7); sg.fill(); sg.fillStyle = "rgba(255,255,244,.55)"; sg.beginPath(); sg.ellipse(cx - rx * .16, y - ry * .22, rx * .66, ry * .52, 0, 0, 7); sg.fill(); } q += tall_ * 1.12 / (H - y0); }
    { const e = sg.createLinearGradient(0, mix(y0, H, .66), 0, H); e.addColorStop(0, "rgba(21,50,31,0)"); e.addColorStop(.84, "rgba(21,50,31,1)"); sg.fillStyle = e; sg.globalCompositeOperation = "source-atop"; sg.fillRect(0, y0, W, H - y0 + 4); } sg.restore();
    const flowers = [], rooms = all.things.filter(e => e.room), keepOff = (x, y) => { const q = clamp((y - crest(x) - 8 * u) / Math.max(1, H - crest(x) - 8 * u), 0, 1), w = broad(q); if (q < .84 && Math.abs(x - mid(q)) < w) return 0; for (const e of rooms) if (Math.abs(x - e.x) < e.w * .5 && y > e.y - 4 && y < e.y + (6 + 24 * q) * u) return y < e.y + (2 + 14 * q) * u ? 0 : .3; return 1; };
    for (const e of all.things) if (!e.behind && !e.foot) { const wide_ = e.w * .46; shadow(sg, e.x + (e.x > sun[0] ? 1 : -1) * wide_ * .16, e.y + 1 * u, wide_, Math.max(3, wide_ * .17)); }
    // Tall flowers in twos and threes, wherever nobody walks and nothing stands.
    for (let i = 0; i < (wide ? 44 : 20); i++) { const x = r() * W, q = .05 + r() ** .9 * .66, y = mix(crest(x), H, q); if (keepOff(x, y) < 1 || Math.abs(x - mid(q)) < broad(q) + 20 * u || all.things.some(e => e.art !== undefined && Math.abs(e.x - x) < e.w * .5 + 10 * u && Math.abs(e.y - y) < 34 * u)) continue; add(`tuft${r() * 5 | 0}`, x, y, mix(.34, 1.1, q) * u, { sway: 9, leaf: .5, phase: x }); }
    if (field) {
      const spots = [[.90, .16], [.62, .30], [.34, .42], [.80, .52], [.14, .60]]; for (let i = 0; i < (small ? 14 : 40); i++) { const [x, y] = spots[i % 5], a = r() * 7, l = r(); flowers.push([x + Math.cos(a) * l * .09, clamp(y + Math.sin(a) * l * .10, .03, .92), r(), 0]); }
      // Wildflowers come up in drifts of one colour, with a few strays.
      const drifts = Array.from({ length: 42 }, (_, i) => [r(), .02 + r() ** 1.2 * .78, .03 + r() * .07, 2 + [0, 1, 0, 2, 3, 4][i % 6]]); for (let i = 0; i < (small ? 420 : 1700); i++) { const [x, y, w, hue] = drifts[i % drifts.length], a = r() * 7, l = Math.sqrt(r()), stray = r() < .24; flowers.push([stray ? r() : x + Math.cos(a) * l * w, stray ? .015 + r() * .84 : clamp(y + Math.sin(a) * l * w * 1.1, .012, .88), r(), r() < .14 ? 2 + (r() * 5 | 0) : hue]); }
      const kept = flowers.filter(([x, d]) => { const X = x * W, c = crest(X); return keepOff(X, c + (H - c) * d ** 1.42) === 1; }); for (let i = 0; i < 9; i++) kept.push([r(), r(), r(), 10]); for (let i = 0; i < 26; i++) kept.push([r(), r(), r(), 11]); const glints = wide ? 46 : 0; for (let i = 0; i < glints; i++) kept.push([r(), r() ** .8, r(), 12]);
      if (place) field.free(place); const treeAt = wide ? [hut - 104 * u, on(hut - 104 * u) - 74 * u] : [hut + 190 * hs, on(hut) - 50 * u];
      place = field.make({ W, H, hill, tall: clamp((H - hill[1]) * .125, 26, 58), soil, art: sheet(all.art, k), things: all.things, count: Math.round(clamp(W * (H - hill[1]) / 36, 4200, 17000)), where: (x, y) => keepOff(x, y), flowers: kept, glints, petals: [...treeAt, u * (wide ? 1 : .8), 0], lake: wide ? [W * .44, hill[1] + 26 * u, hill[0] - 4, u] : null });
    } else { const c = near.getContext("2d"); near.width = W * d; near.height = H * d; near.style.width = W + "px"; near.style.height = H + "px"; c.scale(d, d); const put = e => { const o = all.art[e.art]; c.save(); c.translate(e.x, e.y); const s = e.w / o.size[0]; c.scale(s, s); c.rotate(e.turn?.(0) ?? 0); o.paint(c); c.restore(); }; all.things.filter(e => e.behind).forEach(put); c.save(); c.beginPath(); c.moveTo(0, H); for (let x = 0; x <= W + 8; x += 8) c.lineTo(x, crest(x)); c.lineTo(W, H); c.clip(); c.drawImage(soil, 0, 0); c.restore(); all.things.filter(e => !e.behind).sort((a, b) => (a.foot ?? a.y) - (b.foot ?? b.y)).forEach(put); }
    // The fence stands on what's painted: nothing about it moves.
    { const fx = wide ? [X(.004), X(.222)] : [X(.70), X(.98)], n = Math.round((fx[1] - fx[0]) / (34 * u)); g.save(); g.translate(fx[0], crest(fx[0]) + 5 * u); g.scale(u, u); fence(g, n, x => (crest(fx[0] + x * u) - crest(fx[0])) / u); g.restore(); }
    const air = [smoke(hut + CHIMNEY[0] * hs, on(hut) + 9 * u + CHIMNEY[1] * hs, .9 * hs)]; if (wide) { const w = clamp(W * .060, 62, 154), c = document.createElement("canvas"), g = c.getContext("2d"), [a, b, x, y] = ART.balloon; c.className = "balloon"; c.width = w * 2; c.height = w * 2 * b / a; c.style.cssText = `left:${W * .905}px;top:${hill[1] * .20}px;width:${w}px`; g.scale(w * 2 / a, w * 2 / a); g.translate(x, y); balloon(g); air.push(...birds(W, hill[1] * .42), c); } things.replaceChildren(...air);
    back.replaceChildren(...(small ? [[210, .02, 3, 190], [150, .30, 8, 240], [120, .20, 5, 280]] : [[430, .06, 3, 260], [250, .33, 8, 330], [330, .20, 5, 300], [190, .44, 13, 380], [280, .02, 21, 350]]).map(([w, y, seed, secs], i) => { const c = cloud(w * (small ? 1 : clamp(W / 1440, .8, 1.8)), seed); c.style.top = `${y * hill[1]}px`; c.style.setProperty("--w", w * 1.4 + "px"); c.style.animationDuration = secs + "s"; const far_ = [.80, .47, .12, .62, .95][i]; c.style.animationDelay = `${-secs * far_}s`; c.style.transform = `translateX(${(W + w * 1.4) * far_ - w * 1.4}px)`; return c; }));
  };
  return {
    crest, unit, get alive() { return !!field; },
    /// Fits the valley to a page W wide whose top part is H tall. `crest` is how far down the top of the hill is; or `under`,
    /// what the chalet has to stay below. `home` is where the dog sits. Nothing stands between the two ends of `clear`, if given.
    fit(o) {
      const key = [o.W, o.H, o.crest, o.under].join(); if (key === held) return; held = key; ({ W, H, V } = o); const wide = W >= 1000; u = unit(W, V); const high = o.under ? Math.min(o.under + (W < 700 ? 170 : 240) * u, H - (wide ? 200 : 96)) : o.crest; hill = wide ? [high + 112 * u, high, .77, .29] : [high + 24 * u, high, .66, .5];
      k = Math.min(1.5, devicePixelRatio || 1); cols = Math.ceil(W / CELL) + 1; rows = Math.ceil(H / CELL) + 1; nap = new Float32Array(cols * rows * 4); mask.width = Math.ceil(W / 2); mask.height = Math.ceil(H / 2); for (const c of [near, over]) { c.width = Math.round(W * k); c.height = Math.round(H * k); c.style.width = W + "px"; c.style.height = H + "px"; } painting(o.home, o.clear);
    },
    /// Bends the grass round (x, y) the way (vx, vy) is going.
    comb(x, y, vx, vy, r) { const v = Math.hypot(vx, vy); if (v < 14 || still || y > H + r || y < hill[1] - r) return; const q = Math.min(1, v / 700) / v; for (let j = Math.max(0, Math.floor((y - r) / CELL)); j <= Math.min(rows - 1, Math.ceil((y + r) / CELL)); j++) for (let i = Math.max(0, Math.floor((x - r) / CELL)); i <= Math.min(cols - 1, Math.ceil((x + r) / CELL)); i++) { const w = Math.exp(-(((i + .5) * CELL - x) ** 2 + ((j + .5) * CELL - y) ** 2) / (r * r * .36)) * .45; if (w < .02) continue; const n = (j * cols + i) * 4; nap[n] += (vx * q * 1.2 - nap[n]) * w; nap[n + 1] += (vy * q * 1.2 - nap[n + 1]) * w; nap[n + 2] += (1 - nap[n + 2]) * w * .35; } live = 2.2; },
    get lively() { return live > 0; },
    /// Draws the hill `dt` later. No grass covers `face`: its middle, how far round it, and how far down it goes. `dog` is the dog's canvas, whose picture starts `top` down the page at `scale` pixels each. `last` draws on top of it all.
    paint(dt, dog, top, scale, face, last) {
      t += dt; live -= dt; og.setTransform(1, 0, 0, 1, 0, 0); og.clearRect(0, 0, over.width, over.height); if (place) {
        const keep = Math.exp(-dt * 1.25), fade = Math.exp(-dt * .045); for (let i = 0; i < nap.length; i += 4) { nap[i] *= keep; nap[i + 1] *= keep; nap[i + 2] *= fade; }
        mg.globalCompositeOperation = "source-over"; mg.clearRect(0, 0, mask.width, mask.height); mg.drawImage(dog, 0, -top * scale, W * scale, H * scale, 0, 0, mask.width, mask.height); mg.globalCompositeOperation = "source-in"; mg.fillStyle = "#fff"; mg.fillRect(0, 0, mask.width, mask.height);
        const now = { k, t, since: still ? 99 : t - 40, face, mask, nap: { data: nap, cols, rows }, gusty: 1 }; field.gl.viewport(0, 0, near.width, near.height); field.draw(place, { ...now, front: 1 }); og.drawImage(near, 0, 0); field.draw(place, now);
      }
      og.setTransform(k, 0, 0, k, 0, 0); last?.(og);
    },
    /// The wind on the crest just now, 0 to about 1. Close enough to the grass's own for an ear.
    get breeze() { return .5 + .5 * Math.sin(t * .31) * Math.sin(t * .83 + 1); },
  };
}
