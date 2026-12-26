// Draws the one-off icons beside the coats: node design/icon/special.mjs [name…]
// Each is the dog made of something, drawn the way that thing is made. Chrome paints every layer to a PNG inside an Icon
// Composer file, which adds the tile, its edge light and the shadows between layers; tools/app_icons.py renders those.
import { execFile } from "node:child_process";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";
import { pose } from "../rebrand/dogs.js";
import { contour } from "../rebrand/gallop.js";

const out = dirname(fileURLToPath(import.meta.url)), W = 1024, work = mkdtempSync(join(tmpdir(), "waffle-icons-"));
const CHROME = process.env.CHROME ?? "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome";
const wanted = process.argv.slice(2), srgb = h => "srgb:" + [1, 3, 5].map(i => (parseInt(h.slice(i, i + 2), 16) / 255).toFixed(5)).join(",") + ",1.00000";
const svg = (body, defs = "") => `<svg xmlns="http://www.w3.org/2000/svg" width="${W}" height="${W}" viewBox="0 0 ${W} ${W}" style="position:absolute;inset:0"><defs>${defs}</defs>${body}</svg>`;

/// layers: front to back, [name, html, { shade, night… }]; `night` is the picture the dark icon gets instead.
async function icon(key, [tile, night], layers) {
  if (wanted.length && !wanted.includes(key)) return;
  const dir = join(out, `${key}.icon`); rmSync(dir, { recursive: true, force: true }); mkdirSync(join(dir, "Assets"), { recursive: true });
  const pictures = layers.flatMap(([name, html, o]) => [[name, html], ...(o?.night ? [[name + "Night", o.night]] : [])]);
  await Promise.all(pictures.map(async ([name, html]) => {
    const page = join(work, `${key}-${name}.html`); writeFileSync(page, `<!doctype html><meta charset="utf-8"><body style="margin:0;background:transparent">${html}`);
    await promisify(execFile)(CHROME, ["--headless=new", `--user-data-dir=${join(work, key + name)}`, "--hide-scrollbars", "--default-background-color=00000000", "--force-device-scale-factor=1", `--window-size=${W},${W}`, `--screenshot=${join(dir, "Assets", name + ".png")}`, "file://" + page]);
  }));
  const groups = layers.map(([name, , o = {}]) => ({ layers: [{ ...(o.night ? { "image-name-specializations": [{ value: `${name}.png` }, { appearance: "dark", value: `${name}Night.png` }] } : { "image-name": `${name}.png` }), name, glass: o.glass ?? false }], shadow: { kind: "neutral", opacity: o.shade ?? 0 }, specular: o.shine ?? false, translucency: { enabled: false, value: .5 } }));
  writeFileSync(join(dir, "icon.json"), JSON.stringify({ "fill-specializations": [{ value: { "automatic-gradient": srgb(tile) } }, { appearance: "dark", value: { "automatic-gradient": srgb(night) } }], groups, "supported-platforms": { squares: ["macOS"] } }, null, 2) + "\n");
}
const fit = (s, [x, y]) => `transform="translate(${W / 2 - x * s} ${W / 2 - y * s}) scale(${s})"`;
const hole = ([x, y], r) => `M${x - r} ${y}a${r} ${r} 0 1 0 ${2 * r} 0a${r} ${r} 0 1 0 ${-2 * r} 0Z`;
const logo = pose({}), n1 = v => +v.toFixed(3);

// Blueprint: a drawing that could be built from. The circles are the ones the logo is made of, the long dashed arcs are
// its back and belly carried on past the dog, and the one dimension that matters is marked.
{
  const at = fit(7.7, [53, 52.5]), eye = hole(logo.eye, 2.5);
  const line = (d, w, o = 1, extra = "") => `<path fill="none" stroke="#fff" stroke-width="${w}" stroke-opacity="${o}" stroke-linecap="round" stroke-linejoin="round" d="${d}" ${extra}/>`;
  const rounds = [[65.4, 19.4, 10.8], [85, 17.4, 6.4], [33.4, 33.4, 11.8], [88.6, 41.4, 5], [22.2, 88.4, 4.6], [12.6, 80.4, 4.6]];
  // An arc through two points, carried on `more` degrees past each.
  const carry = ([ax, ay], [bx, by], r, side, more) => {
    const dx = bx - ax, dy = by - ay, l = Math.hypot(dx, dy), h = Math.sqrt(r * r - l * l / 4) * side, cx = (ax + bx) / 2 - dy / l * h, cy = (ay + by) / 2 + dx / l * h;
    let a = Math.atan2(ay - cy, ax - cx), b = Math.atan2(by - cy, bx - cx); const way = Math.sign(Math.atan2(Math.sin(b - a), Math.cos(b - a))), e = more * Math.PI / 180; a -= way * e; b += way * e;
    return `M${n1(cx + r * Math.cos(a))} ${n1(cy + r * Math.sin(a))}A${r} ${r} 0 0 ${way > 0 ? 1 : 0} ${n1(cx + r * Math.cos(b))} ${n1(cy + r * Math.sin(b))}`;
  };
  const arcs = carry([24.766, 62.209], [60.309, 23.653], 58, -1, 15) + carry([33.87, 84.532], [74.335, 51.905], 71.98, -1, 15);
  const centre = rounds.map(([x, y, r]) => { const k = r + 2.6; return `M${x - k} ${y}H${x + k}M${x} ${y - k}V${y + k}`; }).join("");
  // The length, paw to paw.
  const A = [22.2, 88.4], B = [88.6, 41.4], len = Math.hypot(B[0] - A[0], B[1] - A[1]), u = [(B[0] - A[0]) / len, (B[1] - A[1]) / len], v = [-u[1], u[0]], P = ([x, y], along, off) => `${n1(x + u[0] * along + v[0] * off)} ${n1(y + u[1] * along + v[1] * off)}`, OFF = 18.5, GAP = 11.6;
  const M = [(A[0] + B[0]) / 2, (A[1] + B[1]) / 2], arrow = (p, way) => `M${P(p, 0, OFF)}L${P(p, way * 3.6, OFF - 1.15)}L${P(p, way * 3.6, OFF + 1.15)}Z`;
  const reach = `M${P(A, 0, 7)}L${P(A, 0, OFF + 2.4)}M${P(B, 0, 7)}L${P(B, 0, OFF + 2.4)}`, rule = `M${P(A, 1, OFF)}L${P(M, -GAP, OFF)}M${P(M, GAP, OFF)}L${P(B, -1, OFF)}`;
  const letters = ["M0 0V6H3.300", "M0 3a2 2.100 0 0 1 2 -3.100a2 2.100 0 0 1 2 3.100a2 2.900 0 0 1 -4 0Z", "M0 6V0L3.700 6V0", "M3.900 1.300A2.100 3.100 0 1 0 4 4.500V3.300H2.500"];
  const O = "M2 0C.8 0 0 1.300 0 3S.8 6 2 6 4 4.700 4 3 3.200 0 2 0Z", G = "M3.900 1.200C3.500 .5 2.900 0 2.100 0 .8 0 0 1.300 0 3s.8 3 2.100 3C3.300 6 4 5.100 4 3.900V3.300H2.300";
  const word = [letters[0], O, letters[2], G].map((d, i) => `<path fill="none" stroke="#fff" stroke-width=".95" stroke-linecap="round" stroke-linejoin="round" transform="translate(${[-9.200, -4.400, .9, 5.900][i]} -3)" d="${d}"/>`).join("");
  const grid = (step, o, w) => { let d = ""; for (let i = 0; i <= W; i += step) d += `M${i} 0V${W}M0 ${i}H${W}`; return `<path fill="none" stroke="#fff" stroke-opacity="${o}" stroke-width="${w}" d="${d}"/>`; };
  const fold = (x1, y1, x2, y2, id) => `<linearGradient id="${id}" gradientUnits="userSpaceOnUse" x1="${x1}" y1="${y1}" x2="${x2}" y2="${y2}"><stop offset="0" stop-color="#001A66" stop-opacity="0"/><stop offset=".494" stop-color="#001A66" stop-opacity=".2"/><stop offset=".5" stop-color="#fff" stop-opacity=".26"/><stop offset=".506" stop-color="#fff" stop-opacity=".1"/><stop offset="1" stop-color="#fff" stop-opacity="0"/></linearGradient>`;
  await icon("blueprint", ["#2459D6", "#123A9E"], [
    ["Dog", svg(`<g ${at}>${line(logo.d, 1.75)}<path fill="#fff" d="${eye}"/></g>`), { shade: .25 }],
    ["Drawing", svg(`<g ${at}><g clip-path="url(#in)"><path fill="#fff" fill-opacity=".13" d="${logo.d}"/>${line(Array.from({ length: 60 }, (_, i) => `M${i * 3.4 - 60} 110l110 -110`).join(""), .34, .42)}</g>${line(rounds.map(r => hole(r, r[2])).join(""), .42, .75)}${line(centre, .3, .7, 'stroke-dasharray="2.6 .9 .5 .9"')}${line(arcs, .42, .75, 'stroke-dasharray="2.4 1.5"')}${line(reach, .42, .85)}${line(rule, .5, .95)}<path fill="#fff" d="${arrow(A, 1)}${arrow(B, -1)}"/><g transform="translate(${P(M, 0, OFF).replace(" ", ",")}) rotate(${n1(Math.atan2(u[1], u[0]) * 180 / Math.PI)})">${word}</g></g>`, `<clipPath id="in"><path clip-rule="evenodd" d="${logo.d}"/></clipPath>`)],
    ["Paper", svg(`${grid(32, .07, 1.5)}${grid(128, .17, 2)}<rect x="212" width="300" height="1024" fill="url(#a)"/><rect y="372" width="1024" height="280" fill="url(#b)"/>`.replace('x="212" width="300"', 'x="372" width="280"'), fold(372, 0, 652, 0, "a") + fold(0, 372, 0, 652, "b"))],
  ]);
}

// 8-bit: a sprite on a hand-held's four-shade screen, thirty-two pixels square, each one a cell of liquid crystal.
{
  const sprite = [
    "...............kkkkkk..........", "..............kllllmmkkkk......", ".............kllmmmkwmmmmk.....", ".......kkkkk.klmmmmkkmmmkkk....", "......klllmmkkmmmmmmmmmmkkk....", ".....kllmmmmmmmkmmmmmmmmmk.....",
    ".....klmmmmmmmkkmmmmmkkkk......", ".....kmmmmmmmk.klmmmk..........", ".....kkmmmmkk..klmmmmkkkkk.....", ".kk...kkkkkk..kllmmmmlllmmk....", "klk...........klmmmmmmmmmmk....", "klk..........kllmmmmmkkkkk.....",
    "klmk........kllmmmmmk..........", "klmk......kkllmmmmmk...........", "klmmk..kkkllllmmmmkk...........", ".klmmkklllllmmmmmk.............", "..klmmmmmmmmmmmkk..............", "...kmmmmmmmmkkk................",
    "..klmmkmmmkkk..................", ".klmmkklmmk....................", "kllmkkllmk.....................", "kkkk.kkkk......................",
  ];
  const X = 3, Y = 3, cell = {}, put = (x, y, c) => { if (x >= 0 && y >= 0 && x < 32 && y < 32) cell[x + "," + y] = c; };
  // Behind it all: a cloud, and the ground it's clearing with its shadow on it.
  [["1", 2, 7, 4], ["1", 3, 6, 6], ["1", 4, 5, 9]].forEach(([c, y, x, n]) => { for (let i = 0; i < n; i++) put(x - 1 + i, y, c); });
  for (let x = 0; x < 32; x++) { put(x, 27, "3"); for (let y = 28; y < 32; y++) put(x, y, (y - 28) % 4 === 3 || (x + (Math.floor((y - 28) / 4) % 2) * 4) % 8 === 7 ? "3" : y === 28 ? "1" : "2"); }
  [[3, 26], [4, 26], [4, 25], [5, 26], [25, 26], [26, 26], [26, 25], [27, 26], [27, 25], [28, 26]].forEach(([x, y]) => put(x, y, "2"));
  sprite.forEach((row, j) => [...row].forEach((c, i) => c !== "." && put(X + i, Y + j, { k: "3", m: "2", l: "1", w: "0" }[c])));
  const px = W / 32, shades = { 0: "#D3E45A", 1: "#A5C136", 2: "#5C8F2E", 3: "#17351F" }, box = (x, y, g = 1.3) => `<rect x="${x * px + g}" y="${y * px + g}" width="${px - 2 * g}" height="${px - 2 * g}" rx="2.4"/>`;
  const all = Object.entries(cell).map(([k, c]) => [...k.split(",").map(Number), c]), paint = list => Object.entries(shades).map(([c, f]) => `<g fill="${f}">${list.filter(q => q[2] === c).map(q => box(q[0], q[1])).join("")}</g>`).join("");
  const blank = Array.from({ length: 1024 }, (_, i) => box(i % 32, i >> 5)).join("");
  await icon("pixel", ["#C9DB4B", "#A9BF3A"], [
    ["Pixels", svg(`<g opacity=".2" transform="translate(7 8)" fill="#17351F">${all.filter(q => q[2] > 1).map(q => box(q[0], q[1], .5)).join("")}</g>${paint(all)}<rect width="1024" height="1024" fill="url(#g)"/>`, `<linearGradient id="g" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#fff" stop-opacity=".2"/><stop offset=".42" stop-color="#fff" stop-opacity=".05"/><stop offset=".421" stop-color="#fff" stop-opacity="0"/></linearGradient>`)],
    ["Screen", svg(`<g fill="#D3E45A" fill-opacity=".75">${blank}</g>`)],
  ]);
}

// Groovy: a screen print. Bands of one width running round the dog, every hollow rounded off before the next is laid.
{
  const zoom = pose({ x: 26, y: -24.6, bend: .98, low: 1 }), at = fit(1024 / 74, [88.2, 9.6]), BAND = 4.4, ROUND = 8, box = [-40, -110, 270, 270];
  // Distance to a closed outline given as points: below zero inside.
  const dist = pts => { const n = pts.length; return (x, y) => { let m = 1e9, inside = false; for (let i = 0, j = n - 1; i < n; j = i++) { const [ax, ay] = pts[j], [bx, by] = pts[i], ex = bx - ax, ey = by - ay, t = Math.max(0, Math.min(1, ((x - ax) * ex + (y - ay) * ey) / (ex * ex + ey * ey || 1))), qx = x - ax - ex * t, qy = y - ay - ey * t; m = Math.min(m, qx * qx + qy * qy); if ((ay > y) !== (by > y) && x < ex * (y - ay) / ey + ax) inside = !inside; } return Math.sqrt(m) * (inside ? -1 : 1); }; };
  const flat = d => { const pts = []; let p = [0, 0]; for (const [, c, rest] of d.matchAll(/([MLAZ])([^MLAZ]*)/g)) { const v = rest.trim().split(/[\s,]+/).map(Number); if (c === "M" || c === "L") { p = [v[0], v[1]]; pts.push(p); } if (c === "A") { const [r, , , big, sweep, X, Y] = v, dx = X - p[0], dy = Y - p[1], l = Math.hypot(dx, dy), h = Math.sqrt(Math.max(0, r * r - l * l / 4)) * (big !== sweep ? 1 : -1), cx = (p[0] + X) / 2 - dy / l * h, cy = (p[1] + Y) / 2 + dx / l * h, a = Math.atan2(p[1] - cy, p[0] - cx); let s = Math.atan2(Y - cy, X - cx) - a; if (sweep && s < 0) s += 2 * Math.PI; if (!sweep && s > 0) s -= 2 * Math.PI; const k = Math.max(2, Math.ceil(Math.abs(s) * r / .8)); for (let i = 1; i <= k; i++) pts.push([cx + r * Math.cos(a + s * i / k), cy + r * Math.sin(a + s * i / k)]); p = [X, Y]; } } return pts; };
  const points = path => path.split("Z").filter(Boolean).map(q => q.replace(/[A-Z]/g, " ").trim().split(/[\s,]+/).map(Number)).map(q => { const o = []; for (let i = 0; i + 1 < q.length; i += 2) o.push([q[i], q[i + 1]]); return o; }).sort((a, b) => b.length - a.length)[0];
  const grown = (field, by) => { const g = dist(points(contour((x, y) => field(x, y) - by - ROUND, box, 1.6))); return contour((x, y) => g(x, y) + ROUND, box, 1.6); };
  const first = dist(flat(zoom.d)), bands = []; let field = first;
  if (!wanted.length || wanted.includes("groovy")) for (let i = 0; i < 4; i++) { const path = grown(field, BAND); bands.push(path); field = dist(points(path)); }
  const inks = ["#D93A2B", "#F2722B", "#F9A72B", "#FBD36B"], shape = (d, c) => svg(`<path ${at} fill="${c}" fill-rule="evenodd" d="${d}"/>`);
  await icon("groovy", ["#FFF0CC", "#FFF0CC"], [["Dog", shape(zoom.d + hole(zoom.eye, 2.6), "#3D1026").replace("</svg>", `<path ${at} fill="#FFF0CC" d="${hole(zoom.eye, 2.7)}"/></svg>`), { shade: .35 }], ...bands.map((d, i) => [`Band ${i + 1}`, shape(d, inks[i]), { shade: .28 }])]);
}

// Neon: two glass tubes bent to the logo, their ends turned back and blacked out, clipped to a brick wall they light up.
{
  const S = 7.9, at = fit(S, [50.5, 51.5]);
  const script = mode => `<script>
    const P = document.createElementNS("http://www.w3.org/2000/svg", "path"); P.setAttribute("d", ${JSON.stringify(logo.d)}); document.querySelector("svg").append(P);
    const L = P.getTotalLength(), near = (x, y) => { let m = 1e9, at = 0; for (let s = 0; s < L; s += .1) { const p = P.getPointAtLength(s), d = Math.hypot(p.x - x, p.y - y); if (d < m) { m = d; at = s; } } return at; };
    const run = (a, b) => { if (b < a) b += L; const o = []; for (let s = a; s <= b; s += .25) { const p = P.getPointAtLength(s % L); o.push([p.x, p.y]); } return o; };
    const path = o => "M" + o.map(p => p[0].toFixed(3) + " " + p[1].toFixed(3)).join("L");
    const slot = near(56.2, 24.4), dip = near(52.4, 18.6); P.remove();
    // The body starts and ends at the ear, and the ear's tube tucks in between.
    const body = run(dip + .2, slot - 3.4 + L * (slot < dip)), ear = run(slot + 1.2, dip - 3.4);
    document.querySelectorAll("[data-tube]").forEach(e => { const w = { body, ear }[e.dataset.tube]; e.setAttribute("d", path(e.dataset.cut ? w.slice(+e.dataset.cut, -e.dataset.cut) : w)); });
    document.querySelectorAll("[data-end]").forEach(e => { const w = { body, ear }[e.dataset.end]; e.setAttribute("d", path(w.slice(0, 9)) + path(w.slice(-9))); });
    document.querySelectorAll("[data-clip]").forEach(e => { const w = { body, ear }[e.dataset.clip], i = Math.round(w.length * e.dataset.at), [x, y] = w[i], q = w[i + 2]; e.setAttribute("transform", "translate(" + x + " " + y + ") rotate(" + Math.atan2(q[1] - y, q[0] - x) * 180 / Math.PI + ")"); });
  </script>`;
  const eye = `cx="${logo.eye[0]}" cy="${logo.eye[1]}"`, tubes = (w, body, ear, o = 1, blur = "", cut = 9) => `<g fill="none" stroke-linecap="round" stroke-linejoin="round" stroke-width="${w}" stroke-opacity="${o}" ${blur && `filter="url(#${blur})"`}><path data-tube="body" data-cut="${cut}" stroke="${body}"/><path data-tube="ear" data-cut="${cut}" stroke="${ear}"/><circle ${eye} r="1.900" stroke="${ear}"/></g>`;
  const blur = (id, d) => `<filter id="${id}" filterUnits="userSpaceOnUse" x="-60" y="-60" width="220" height="220" color-interpolation-filters="sRGB"><feGaussianBlur stdDeviation="${d}"/></filter>`;
  const clips = [["body", .16], ["body", .37], ["body", .6], ["body", .84], ["ear", .5]].map(([t, a]) => `<g data-clip="${t}" data-at="${a}"><rect x="-.8" y="-2.300" width="1.600" height="4.600" rx=".7" fill="#0E0716"/><rect x="-.45" y="-1.900" width=".5" height="3.800" rx=".25" fill="#fff" fill-opacity=".28"/></g>`).join("");
  const BW = 146.3, BH = 64, bricks = Array.from({ length: 17 }, (_, r) => Array.from({ length: 9 }, (_, c) => { const x = c * BW - (r % 2 ? BW / 2 : 0) - 6, y = r * BH, k = ((r * 7 + c * 13) * 2654435761 >>> 0) % 100 / 100; return `<rect x="${x + 3}" y="${y + 3}" width="${BW - 6}" height="${BH - 6}" rx="5" fill="hsl(${262 + k * 14} ${30 + k * 8}% ${17.5 + k * 4.5}%)"/><path d="M${x + 7} ${y + 4}h${BW - 14}" stroke="#fff" stroke-opacity=".07" stroke-width="2"/>`; }).join("")).join("");
  const pink = "#FF2D8E", gold = "#FFC43D";
  await icon("neon", ["#21122F", "#150A20"], [
    ["Tube", svg(`<g ${at}><g fill="none" stroke-linecap="round" stroke-width="3.100" stroke="#0E0716"><path data-end="body"/><path data-end="ear"/></g>${tubes(3.1, "#E0136F", "#E88A00")}${tubes(2.5, pink, "#FFB31F")}${tubes(1.75, "#FF8FC4", "#FFDD7A", 1, "b0")}${tubes(.95, "#FFF3F9", "#FFFBEA", 1, "b00")}<g transform="translate(-.5 -.8)">${tubes(.34, "#fff", "#fff", .75)}</g>${clips}</g>`, blur("b0", .32) + blur("b00", .18)) + script(), { shade: 0 }],
    ["Wall", svg(`<rect width="1024" height="1024" fill="#120A1B"/>${bricks}<g ${at}><g transform="translate(1.300 2.300)">${tubes(3.2, "#05020A", "#05020A", .55, "b1", 0)}</g></g><g style="mix-blend-mode:color-dodge" ${at}>${tubes(4, pink, gold, .6, "b4")}${tubes(5, pink, gold, .5, "b3")}</g><g style="mix-blend-mode:screen" ${at}>${tubes(3.4, pink, gold, .85, "b1")}${tubes(4, pink, gold, .55, "b2")}${tubes(6, pink, gold, .5, "b3")}${tubes(9, pink, gold, .42, "b4")}</g><rect width="1024" height="1024" fill="url(#v)"/>`, blur("b1", 1.1) + blur("b2", 2.8) + blur("b3", 6.5) + blur("b4", 14) + `<radialGradient id="v" r=".74"><stop offset=".55" stop-color="#0B0512" stop-opacity="0"/><stop offset="1" stop-color="#0B0512" stop-opacity=".6"/></radialGradient>`) + script()],
  ]);
}

// Balloon: a foil party balloon cut to the logo. The dog is blown up (a skin over the outline, highest where it's widest),
// creased where the outline turns in, welded round its edge, filled through a neck under its belly and tied off with
// ribbon. The foil has no colour of its own to speak of: it's a red mirror, showing a dim room with two lit windows.
{
  const S = 8.1, AT = [50.5, 55], at = fit(S, AT), N = 512;
  const draw = `<canvas width="1024" height="1024"></canvas><script>
    const N = ${N}, W = 1024, S = ${S}, T = [W / 2 - ${AT[0]} * S, W / 2 - ${AT[1]} * S], D = ${JSON.stringify(logo.d)}, P = new Path2D(D);
    const mask = n => { const c = new OffscreenCanvas(n, n), g = c.getContext("2d", { willReadFrequently: true }), k = n / W; g.setTransform(S * k, 0, 0, S * k, T[0] * k, T[1] * k); g.fill(P, "evenodd"); const q = g.getImageData(0, 0, n, n).data, m = new Float32Array(n * n); for (let i = 0; i < m.length; i++) m[i] = q[i * 4 + 3] / 255; return m; };
    // The skin: coarse to fine, so the middle settles without thousands of rounds.
    let h, n = 32; for (; n <= N; n *= 2) { const m = mask(n), g = new Float32Array(n * n), f = (100 / n) ** 2; if (h) for (let j = 0; j < n; j++) for (let i = 0; i < n; i++) g[j * n + i] = h[(j >> 1) * (n / 2) + (i >> 1)]; h = g;
      for (let r = 0; r < (n < 256 ? 400 : 200); r++) for (let odd = 0; odd < 2; odd++) for (let j = 1; j < n - 1; j++) for (let i = 1 + (j + odd) % 2; i < n - 1; i += 2) { const o = j * n + i; if (m[o] < .5) { h[o] = 0; continue; } const w = (h[o - 1] + h[o + 1] + h[o - n] + h[o + n] + f * 4) / 4; h[o] += (w - h[o]) * 1.7; } }
    let f = Float32Array.from(h, Math.sqrt), b = new Float32Array(N * N);
    for (let q = 0; q < 8; q++) { for (let j = 1; j < N - 1; j++) for (let i = 1; i < N - 1; i++) { const o = j * N + i; b[o] = f[o] && (f[o] * 4 + (f[o - 1] + f[o + 1] + f[o - N] + f[o + N]) * 2 + f[o - N - 1] + f[o - N + 1] + f[o + N - 1] + f[o + N + 1]) / 16; } [f, b] = [b, f]; }
    const cubic = (p, q, r, s, t) => q + .5 * t * (r - p + t * (2 * p - 5 * q + 4 * r - s + t * (3 * (q - r) + s - p)));
    const skin = (x, y) => { x = x / 2 - .5; y = y / 2 - .5; const i = Math.floor(x), j = Math.floor(y), u = x - i, v = y - j, row = q => cubic(f[q * N + i - 1], f[q * N + i], f[q * N + i + 1], f[q * N + i + 2], u); return cubic(row(j - 1), row(j), row(j + 1), row(j + 2), v); };
    const el = document.createElementNS("http://www.w3.org/2000/svg", "path"); el.setAttribute("d", D); const L = el.getTotalLength(), rim = Array.from({ length: 800 }, (_, i) => { const p = el.getPointAtLength(L * i / 800); return [p.x, p.y, L * i / 800]; });
    // Creases, [from, heading in degrees, how long, how deep], fanning out of each place the outline turns in and off the neck.
    const fan = (x, y, list) => list.map(([a, len, deep]) => [x, y, Math.cos(a * Math.PI / 180), Math.sin(a * Math.PI / 180), len, deep]);
    const creases = [...fan(74.6, 33.2, [[118, 7, .3], [148, 9.5, .42], [180, 8, .4], [208, 9, .34], [236, 6, .24]]), ...fan(75.400, 50.600, [[168, 7, .26], [196, 10, .42], [222, 8, .36], [250, 9, .3]]), ...fan(21, 61.400, [[28, 9, .36], [58, 7, .38], [88, 8, .3], [2, 6, .22]]), ...fan(31.600, 85.600, [[-28, 8, .28], [-58, 9, .36], [-88, 7, .34], [-118, 6, .26]]), ...fan(21.600, 78.300, [[-96, 6, .3], [-66, 8, .34], [-38, 6, .26]]), ...fan(47, 78.800, [[-88, 5, .3], [-106, 7.5, .4], [-122, 8.5, .44], [-138, 7, .38], [-154, 5, .28]]), ...fan(13.800, 70.300, [[-8, 6, .26], [22, 7, .3], [-38, 5, .22]]), ...fan(56.200, 23.600, [[-30, 6, .24], [2, 7, .28]])];
    const cover = mask(W), z = new Float32Array(W * W), far = new Float32Array(W * W);
    for (let j = 4; j < W - 6; j++) for (let i = 4; i < W - 6; i++) { const o = j * W + i; if (cover[o] < .02) continue; const x = (i + .5 - T[0]) / S, y = (j + .5 - T[1]) / S; let m = 1e9, s = 0; for (const p of rim) { const d = (p[0] - x) ** 2 + (p[1] - y) ** 2; if (d < m) { m = d; s = p[2]; } }
      // Small gathers all the way round the weld, no two alike.
      const d = Math.sqrt(m), t = s * 1.9 + 1.3 * Math.sin(s * .41) + .9 * Math.sin(s * .133 + 2), long = 1.1 + .75 * Math.sin(s * .57 + 1) * Math.sin(s * .23), k = 1 - Math.abs(Math.sin(t / 2)); let v = skin(i + .5, j + .5) * 1.22 + .13 * k * k * Math.exp(-((d / long) ** 2)) * Math.min(1, d / .4);
      for (const [cx, cy, ux, uy, len, deep] of creases) { const a = (x - cx) * ux + (y - cy) * uy; if (a < -.5 || a > len * 1.6) continue; const p = -(x - cx) * uy + (y - cy) * ux, wide = .42 + a * .085, fade = Math.max(0, 1 - a / (len * 1.6)) ** 2 * Math.min(1, (a + .5) / 1.500); if (Math.abs(p) < wide * 4) v -= deep * fade * (Math.exp(-((p / wide) ** 2)) - .45 * Math.exp(-(((p - wide * 1.700) / wide) ** 2)) - .45 * Math.exp(-(((p + wide * 1.700) / wide) ** 2))); }
      z[o] = v; far[o] = d; }
    // Rubbed smooth: foil doesn't have a grain.
    for (let r = 0; r < 5; r++) { const q = Float32Array.from(z); for (let j = 4; j < W - 6; j++) for (let i = 4; i < W - 6; i++) { const o = j * W + i; if (!q[o]) continue; let t = q[o] * 4, n = 4; for (const [d, w] of [[1, 2], [-1, 2], [W, 2], [-W, 2], [W + 1, 1], [W - 1, 1], [-W + 1, 1], [1 - W - 2, 1]]) if (q[o + d]) { t += q[o + d] * w; n += w; } z[o] = t / n; } }
    const step = (a, b, x) => { x = Math.max(0, Math.min(1, (x - a) / (b - a))); return x * x * (3 - 2 * x); }, c = document.querySelector("canvas"), g = c.getContext("2d"), im = g.createImageData(W, W), RED = [.95, .012, .036];
    const pane = (x, y, cx, cy, w, h, lean, q) => { const C = Math.cos(lean), Q = Math.sin(lean), u = (x - cx) * C + (y - cy) * Q, v = (y - cy) * C - (x - cx) * Q; return step(1 + q, 1 - q, ((Math.abs(u) / w) ** 5 + (Math.abs(v) / h) ** 5) ** .2); };
    for (let j = 6; j < W - 8; j++) for (let i = 6; i < W - 8; i++) { const o = j * W + i, a = cover[o]; if (a < .02) continue; const at = q => z[q] || z[o], dx = (at(o + 1) - at(o - 1)) * S / 2, dy = (at(o + W) - at(o - W)) * S / 2, m = Math.hypot(dx, dy, 1), nx = -dx / m, ny = -dy / m, nz = 1 / m, rx = 2 * nz * nx, ry = 2 * nz * ny, up = -ry, F = (1 - nz) ** 5;
      // The room: dim at eye level, light on the ceiling, the pink floor below.
      const k = .3 + 1.15 * step(-.15, .95, up + .12 * -rx) + .75 * step(.25, 1, -up), tint = up < 0 ? [1, .72 + .28 * (1 - step(0, 1, -up)), .8] : [1, 1, 1];
      const lamp = step(.35, 1.100, far[o]) * (13 * pane(rx, ry, -.3, -.74, .46, .15, -.12, .09) + 4.500 * pane(rx, ry, .5, -.62, .13, .1, .3, .14) + .4 * pane(rx, ry, -.1, .84, .5, .08, 0, .8));
      for (let q = 0; q < 3; q++) { const f = RED[q] * (1 - .35 * F), e = f * k * tint[q] * 1.7 + lamp * (f * .4 + [.2, .165, .17][q]); im.data[o * 4 + q] = 255 * (1 - Math.exp(-e * 1.25)) ** (1 / 2.2); }
      im.data[o * 4 + 3] = 255 * a; }
    g.putImageData(im, 0, 0);
  </script>`;
  const [ex, ey] = logo.eye, ink = (d, fill, o = "") => `<path d="${d}" fill="${fill}" ${o}/>`;
  const stops = list => list.map(([o, c]) => `<stop offset="${o}" stop-color="${c}"/>`).join("");
  // The weld: a flat border pressed with fine ribs, a bright edge outside and the seam inside.
  const weld = svg(`<g ${at} stroke-linejoin="round"><path d="${logo.d}" fill="#B8001F" fill-rule="evenodd" stroke="url(#w)" stroke-width="3"/><path d="${logo.d}" fill="none" stroke="#fff" stroke-opacity=".13" stroke-width="2.500" stroke-dasharray=".28 .5"/><path d="${logo.d}" fill="none" stroke="#6E0012" stroke-opacity=".8" stroke-width=".7"/></g>`, `<linearGradient id="w" gradientUnits="userSpaceOnUse" x1="30" y1="0" x2="62" y2="96">${stops([[0, "#FF5561"], [.3, "#E80A24"], [.62, "#B00018"], [1, "#DC0E28"]])}</linearGradient>`);
  // The neck, drawn hanging down from (0, 0) and turned to stand off the belly: gathered to the tie, then flaring flat.
  const TIE = 4.700, END = 13.200, lean = -29.1, foot = ([x, y]) => { const a = lean * Math.PI / 180; return [47 + x * Math.cos(a) - y * Math.sin(a), 78.500 + x * Math.sin(a) + y * Math.cos(a)]; };
  const upper = `M-4.600 -1.200C-3 .6 -1.500 2.600 -1.100 ${TIE}H1.100C1.500 2.600 3 .6 4.600 -1.200Z`, lower = `M-1.100 ${TIE}C-1.300 6.600 -2.900 7.600 -3.100 9.300L-3.300 ${END - .6}Q-3.300 ${END} -2.700 ${END}H2.700Q3.300 ${END} 3.300 ${END - .6}L3.100 9.300C2.900 7.600 1.300 6.600 1.100 ${TIE}Z`;
  const pleats = (list, w, c, o) => `<path d="${list.join("")}" fill="none" stroke="${c}" stroke-opacity="${o}" stroke-width="${w}" stroke-linecap="round"/>`;
  const neck = `<g transform="translate(47 78.500) rotate(${lean}) scale(1.18)">${ink(upper, "url(#n)")}${pleats(["M-2.900 -.4C-1.900 1.400 -.8 3 -.65 " + TIE, "M-.9 -.6C-.6 1.600 -.25 3 -.2 " + TIE, "M1.300 -.6C.9 1.600 .4 3 .3 " + TIE, "M3 -.4C2 1.400 .9 3 .7 " + TIE], .32, "#620010", .8)}${pleats(["M-2.100 -.5C-1.300 1.500 -.5 3 -.42 " + TIE, "M.3 -.5C.2 1.600 .1 3 .05 " + TIE], .3, "#FFC3CB", .75)}
    ${ink(lower, "url(#n)")}${ink(`M-2.700 9.500L-2.850 ${END - .7}H-1.950L-1.900 9.500Q-1.700 7.800 -.7 6.200Q-2.500 7.900 -2.700 9.500Z`, "#fff", 'fill-opacity=".62"')}${pleats([`M0 ${TIE + .4}C.1 7 .9 8 1 10.400`, `M.5 ${TIE + .4}C1 6.800 2.100 7.800 2.250 9.600`, `M-.4 ${TIE + .4}C-.4 7 -.7 7.800 -.7 9.200`], .3, "#620010", .7)}
    <path d="M-2.500 ${END - .2}V9.700C-2.400 8 -1.200 7 -.95 ${TIE + .5}M2.500 ${END - .2}V9.700C2.400 8 1.200 7 .95 ${TIE + .5}" fill="none" stroke="#fff" stroke-opacity=".3" stroke-width=".22" stroke-dasharray=".3 .4"/><path d="M-3.200 ${END - .16}H3.200" stroke="#FF93A2" stroke-width=".32" stroke-linecap="round"/></g>`;
  // Curling ribbon: a flat strip turning as it falls, its pale face and its dark back showing by turns, narrow on edge.
  const [kx, ky] = foot([0, TIE * 1.180]), strip = [], N2 = 260, LONG = 30;
  for (let i = 0; i < N2; i++) { const p = q => { const t = q / N2, y = ky + .8 + t * LONG, thin = Math.min(1, (1 - t) * 5), sway = Math.min(1, t * 4); return [kx + .2 + sway * (3.300 * Math.sin(t * 15) + 1.200 * Math.sin(t * 6)) - 3 * t, y, (.12 + .95 * Math.abs(Math.cos(t * 15 + .35))) * Math.max(.15, thin), Math.cos(t * 15 + .35) > 0]; }, [x1, y1, w1, face] = p(i), [x2, y2, w2] = p(i + 1.060); strip.push([face, `M${n1(x1)} ${n1(y1 - w1)}L${n1(x2)} ${n1(y2 - w2)}V${n1(y2 + w2)}L${n1(x1)} ${n1(y1 + w1)}Z`]); }
  const ribbon = [false, true].map(f => ink(strip.filter(q => q[0] === f).map(q => q[1]).join(""), f ? "#FF4457" : "#A80722", `stroke="${f ? "#FF4457" : "#A80722"}" stroke-width=".12"`)).join("");
  const tie = `<g transform="translate(47 78.500) rotate(${lean}) scale(1.18)"><path d="M-1.350 ${TIE - .55}Q0 ${TIE - .05} 1.350 ${TIE - .55}M-1.400 ${TIE + .12}Q0 ${TIE + .62} 1.400 ${TIE + .12}" fill="none" stroke="#A80722" stroke-width=".95" stroke-linecap="round"/><path d="M-1.300 ${TIE - .68}Q0 ${TIE - .18} 1.300 ${TIE - .68}M-1.350 ${TIE - .02}Q0 ${TIE + .48} 1.350 ${TIE - .02}" fill="none" stroke="#FF4457" stroke-width=".55" stroke-linecap="round"/></g>`;
  // Up in the sky, quietly: a few soft clouds behind its head and nothing under it. The dark icon has the same sky at night.
  const sky = c => `<canvas width="1024" height="1024"></canvas><script>
    const W = 1024, C = ${JSON.stringify(c)}, g = document.querySelector("canvas").getContext("2d"), rnd = s => () => { s = s + 0x6D2B79F5 | 0; let t = Math.imul(s ^ s >>> 15, 1 | s); t = t + Math.imul(t ^ t >>> 7, 61 | t) ^ t; return ((t ^ t >>> 14) >>> 0) / 4294967296; };
    const f = g.createLinearGradient(0, 0, 0, W); C.sky.forEach((k, i) => f.addColorStop(i / (C.sky.length - 1), k)); g.fillStyle = f; g.fillRect(0, 0, W, W);
    // A cloud as the site paints them: puffs along a flat base, laid three times, each smaller, lighter and nearer the sun.
    const cloud = (x0, y0, w, seed, fade) => { const r = rnd(seed), h = w * .46, c = new OffscreenCanvas(w, h), k = c.getContext("2d"), hump = .32 + r() * .36, puffs = [];
      for (let i = 0; i < 24; i++) { const x = (i + r() * .8) / 24, top = Math.sin(Math.PI * Math.min(1, x)) ** .8 * (.5 + .5 * Math.exp(-(((x - hump) / .2) ** 2))), q = w * (.04 + .09 * top * (.7 + r() * .5)); puffs.push([w * (.1 + x * .8), h * .84 - q * .55 - top * h * .4 * r(), q]); }
      k.beginPath(); k.rect(0, 0, w, h * .84); k.clip(); C.cloud.forEach((ink, n) => { const [by, dx, dy] = [[1, 0, 0], [.86, -.1, -.16], [.66, -.22, -.34]][n]; k.fillStyle = ink; k.beginPath(); for (const [x, y, q] of puffs) { k.moveTo(x + q * dx + q * by, y + q * dy); k.arc(x + q * dx, y + q * dy, q * by, 0, 7); } if (!n) k.rect(w * .2, h * .7, w * .6, h * .2); k.fill(); });
      k.globalCompositeOperation = "destination-out"; const f = k.createLinearGradient(0, h * .4, 0, h * .85); f.addColorStop(0, "rgba(0,0,0,0)"); f.addColorStop(1, "rgba(0,0,0,.95)"); k.fillStyle = f; k.fillRect(0, h * .3, w, h * .7); g.globalAlpha = fade * C.much; g.drawImage(c, x0, y0); g.globalAlpha = 1; };
    cloud(-90, 90, 420, 8, .9); cloud(690, 20, 300, 21, .75); cloud(800, 330, 340, 3, .8);
  </script>`;
  const day = { sky: ["#8CCBEF", "#B4DEF3", "#D3ECF6"], cloud: ["#D9EEF7", "#EAF6FA", "#FAFDFD"], much: .85 }, night = { sky: ["#14284C", "#1C3863", "#27497A"], cloud: ["#2C4C7C", "#36588A", "#426697"], much: .8 };
  await icon("balloon", ["#B4DEF3", "#1C3863"], [
    ["Eye", svg(`<g ${at}><circle cx="${ex}" cy="${ey}" r="2.600" fill="#2B0210"/><ellipse cx="${ex - .75}" cy="${ey - 1}" rx=".95" ry=".55" fill="#fff" transform="rotate(-20 ${ex} ${ey})"/></g>`)],
    ["Foil", draw], ["Weld", weld, { shade: .5 }],
    ["Tie", svg(`<g ${at}>${tie}</g>`)],
    ["Neck", svg(`<g ${at}>${neck}</g>`, `<linearGradient id="n" gradientUnits="userSpaceOnUse" x1="-3.600" y1="0" x2="3.600" y2="0">${stops([[0, "#C80620"], [.2, "#FF3B4A"], [.42, "#DC0A26"], [.66, "#8A0014"], [.86, "#CB0720"], [1, "#F53A4C"]])}</linearGradient>`), { shade: .35 }],
    ["Ribbon", svg(`<g ${at}>${ribbon}</g>`), { shade: .3 }],
    ["Sky", sky(day), { night: sky(night) }],
  ]);
}
rmSync(work, { recursive: true, force: true });
