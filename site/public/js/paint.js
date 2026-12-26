// Everything that stands in the valley, painted flat: a few tones each, with the brush left in. Each painter draws in its own
// units with its foot at (0, 0). They are painted once, when the page is measured, and never downloaded.
export const rnd = seed => () => (seed = (seed * 16807) % 2147483647) / 2147483647;
export const mix = (a, b, k) => a + (b - a) * k, clamp = (v, a, b) => Math.max(a, Math.min(b, v));
const TAU = Math.PI * 2;
export const poly = (...p) => { const o = new Path2D(); p.forEach(([x, y], i) => i ? o.lineTo(x, y) : o.moveTo(x, y)); o.closePath(); return o; };
export const dot = (g, ink, x, y, r, ry = r, a = 0) => { g.fillStyle = ink; g.beginPath(); g.ellipse(x, y, Math.max(0, r), Math.max(0, ry), a, 0, TAU); g.fill(); };
const line = (g, ink, w, ...p) => { g.strokeStyle = ink; g.lineWidth = w; g.beginPath(); p.forEach(([x, y], i) => i ? g.lineTo(x, y) : g.moveTo(x, y)); g.stroke(); };
const box = (g, ink, x, y, w, h, r = 0) => { g.fillStyle = ink; g.beginPath(); g.roundRect(x, y, w, h, r); g.fill(); };
/// Fills a shape and works the brush over it, along `way`, in the given inks.
export function brushed(g, path, base, inks, r, [x, y, w, h], n, long = 30, fat = 4, way = 0) {
  g.fillStyle = base; g.fill(path); g.save(); g.clip(path); g.lineCap = "round";
  for (let i = 0; i < n; i++) { const X = x + r() * w, Y = y + r() * h, l = long * (.4 + r()), a = way + (r() - .5) * .22; g.strokeStyle = inks[r() * inks.length | 0]; g.lineWidth = fat * (.4 + r() * .9); g.beginPath(); g.moveTo(X, Y); g.quadraticCurveTo(X + Math.cos(a + .1) * l * .5, Y + Math.sin(a + .1) * l * .5, X + Math.cos(a) * l, Y + Math.sin(a) * l); g.stroke(); }
  g.restore();
}
// A soft-edged clump: one round middle with smaller rounds all along its rim.
const clump = (g, x, y, R, r, flat = 1) => { const n = Math.max(6, Math.round(4 + R * .22)); g.moveTo(x + R * .9, y); g.ellipse(x, y, R * .9, R * .9 * flat, 0, 0, TAU); for (let i = 0; i < n; i++) { const a = (i + r() * .5) / n * TAU, q = R * (.24 + r() * .1), X = x + Math.cos(a) * R * .8, Y = y + Math.sin(a) * R * .8 * flat; g.moveTo(X + q, Y); g.arc(X, Y, q, 0, TAU); } };
const heart = (g, ink, x, y, s) => { g.fillStyle = ink; g.beginPath(); g.moveTo(x, y + s); g.bezierCurveTo(x - s * 1.7, y - s * .2, x - s * .8, y - s * 1.3, x, y - s * .4); g.bezierCurveTo(x + s * .8, y - s * 1.3, x + s * 1.7, y - s * .2, x, y + s); g.fill(); };
const LEAF = ["#2F6E38", "#3F8740", "#57A046", "#7DBB4C"], BLOOM = ["#F2503C", "#F2503C", "#FF7A68", "#FFB3A6", "#FFF6EA"];
/// Flowers spilling over an edge from x0 to x1.
const spill = (g, x0, x1, y, h, r, n = (x1 - x0) * 1.3, bloom = BLOOM, big = 1) => { for (let i = 0; i < n; i++) dot(g, LEAF[Math.min(3, i / n * 4 | 0)], x0 + r() * (x1 - x0), y + (r() - .45) * h, 2.6 * big, 1.7 * big, r() * 3); for (let i = 0; i < n * .75; i++) { const x = x0 + r() * (x1 - x0), Y = y + (r() - .56) * h * .9, q = (1.3 + r() * 1.1) * big; dot(g, bloom[r() * bloom.length | 0], x, Y, q); if (q > 1.8 * big) dot(g, "rgba(255,255,240,.5)", x - q * .3, Y - q * .3, q * .35); } };

/// The chalet: gable towards the sun, the long side in shade. Its chimney ends at CHIMNEY.
export const CHIMNEY = [92, -226];
export function chalet(g) {
  const r = rnd(5); g.lineCap = g.lineJoin = "round";
  const lerp = (a, b, k) => [mix(a[0], b[0], k), mix(a[1], b[1], k)], top = [-14, -196], back = [118, -210], eave = [128, -92], far = [222, -112], left = [-156, -92];
  // The long side.
  brushed(g, poly([84, 0], [196, -9], [196, -122], [84, -132]), "#D9CDAE", ["#CFC2A1", "#E2D7BA"], r, [84, -130, 112, 130], 40, 26, 5, -.08);
  brushed(g, poly([84, -58], [196, -62], [196, -124], [84, -134]), "#86502B", ["#7A4725", "#925A32"], r, [84, -132, 112, 80], 40, 34, 4, -.03); for (let i = 1; i < 8; i++) line(g, "#6B3C1F", 1, [84, -58 - i * 8.4], [196, -62 - i * 7.6]);
  for (const x of [108, 152]) { const k = (x - 84) * -.05; box(g, "#1F5238", x - 8, -103 + k, 36, 25, 1.5); box(g, "#EFE2C2", x - 1, -105 + k, 22, 28, 1.5); box(g, "#FFD98A", x + 1.5, -102.5 + k, 17, 23); box(g, "#EFE2C2", x + 9, -103 + k, 2, 24); box(g, "#EFE2C2", x + 1, -92 + k, 18, 1.8); }
  for (const x of [112, 154]) { const k = (x - 84) * -.06; box(g, "#EFE2C2", x - 2, -44 + k, 22, 27, 1.5); box(g, "#FFDE96", x, -42 + k, 18, 23); box(g, "#EFE2C2", x + 8, -42 + k, 2, 23); }
  // Firewood under the eaves.
  for (let y = 0; y < 4; y++) for (let x = 0; x < 9 - (y > 2) * 2; x++) { const X = 108 + x * 8.6 + (y % 2) * 4, Y = -6.5 - y * 7.4 - x * .6; dot(g, "#6B3E22", X, Y, 4.4); dot(g, ["#E5B77F", "#DCA96F", "#EBC492"][r() * 3 | 0], X, Y - .3, 3.4); g.strokeStyle = "#B98050"; g.lineWidth = .7; g.beginPath(); g.arc(X, Y - .3, 1.7, 0, TAU); g.stroke(); }
  // The gable wall: plaster below, timber above.
  brushed(g, poly([-112, 0], [84, 0], [84, -64], [-112, -64]), "#FCF5E0", ["#FFFBEE", "#F4EACF", "#FFF9E8"], r, [-112, -64, 196, 64], 70, 34, 7);
  brushed(g, poly([-112, -60], [84, -60], [84, -116], top, [-112, -116]), "#C4813F", ["#CE8D4B", "#B97638", "#D69A58"], r, [-112, -190, 196, 132], 110, 46, 5); g.save(); g.clip(poly([-112, -60], [84, -60], [84, -116], top, [-112, -116])); for (let i = 0; i < 15; i++) { const y = -68 - i * 8.6; line(g, "#93571F", 1.3, [-112, y], [84, y]); line(g, "rgba(255,226,170,.34)", 1.1, [-112, y + 1.6], [84, y + 1.6]); } g.restore();
  // Quoins, big and small in turn.
  for (const [x, way] of [[-114, 1], [86, -1]]) for (let i = 0; i < 6; i++) { const w = i % 2 ? 11 : 17; box(g, ["#D6CDB6", "#C9BFA6", "#E1D9C4"][i % 3], way > 0 ? x : x - w, -10.5 - i * 10.4, w, 9.4, 2); }
  // Upstairs: a door onto the balcony between two windows, and one more under the ridge.
  const window_ = (x, y, w, h, shut = 11) => { for (const n of [-1, 1]) { const X = n < 0 ? x - shut - 2 : x + w + 2; box(g, "#1E5439", X, y - 2, shut, h + 4, 1.2); box(g, "#2F7550", X + 1, y - 1, shut - 2, h + 2, 1); for (let i = 0; i < 4; i++) box(g, "#246144", X + 2, y + h * .52 + i * h * .12, shut - 4, 1.3); heart(g, "#FCF5E0", X + shut / 2, y + h * .26, 2); } box(g, "#FFF9E8", x - 3, y - 3, w + 6, h + 6, 2); const f = g.createLinearGradient(0, y, 0, y + h); f.addColorStop(0, "#FFC95E"); f.addColorStop(1, "#FFEDB0"); g.fillStyle = f; g.fillRect(x, y, w, h); g.fillStyle = "rgba(255,255,246,.75)"; g.beginPath(); g.moveTo(x, y); g.lineTo(x + w * .44, y); g.quadraticCurveTo(x + w * .36, y + h * .62, x, y + h * .74); g.fill(); g.beginPath(); g.moveTo(x + w, y); g.lineTo(x + w * .56, y); g.quadraticCurveTo(x + w * .64, y + h * .62, x + w, y + h * .74); g.fill(); box(g, "#FFF9E8", x + w / 2 - 1.1, y, 2.2, h); box(g, "#FFF9E8", x, y + h * .46, w, 2); };
  window_(-84, -108, 24, 24); window_(32, -108, 24, 24); window_(-26, -154, 24, 20, 10); box(g, "#FFF9E8", -28, -112, 28, 52, 2); box(g, "#2F7550", -25, -109, 22, 49, 1.5); box(g, "#FFE296", -22, -106, 16, 22, 1); box(g, "#FFF9E8", -14.7, -106, 1.6, 22);
  // The balcony and what grows over it.
  g.save(); g.globalAlpha = .3; g.fillStyle = "#4A2812"; g.fillRect(-112, -62, 196, 9); g.restore(); for (const x of [-100, -48, 18, 70]) { g.fillStyle = "#7A4725"; g.fill(poly([x - 3, -60], [x + 3, -60], [x + 3, -40], [x - 3, -42])); }
  box(g, "#6B3C1F", -126, -64, 224, 6, 1.5); box(g, "#A5662F", -126, -66, 224, 4, 1.5); for (let i = 0; i < 23; i++) { const x = -122 + i * 9.7; g.fillStyle = i % 2 ? "#B4733A" : "#A96A32"; g.beginPath(); g.moveTo(x, -66); g.quadraticCurveTo(x + 2.4, -72, x, -76); g.lineTo(x, -86); g.lineTo(x + 7, -86); g.lineTo(x + 7, -76); g.quadraticCurveTo(x + 4.6, -72, x + 7, -66); g.fill(); dot(g, "#6B3C1F", x + 3.5, -80, 1.2); } box(g, "#8C5529", -128, -89, 228, 4.5, 1.5); box(g, "#CE8D4B", -128, -89, 228, 1.6, 1);
  spill(g, -126, 98, -88, 17, r, 330, BLOOM, 1.12);
  // Cowbells, under the balcony.
  for (const [x, s] of [[-72, .8], [-34, 1], [4, .9], [50, 1]]) { line(g, "#5B3318", 1.4, [x, -58], [x, -52]); g.fillStyle = "#E2A92E"; g.beginPath(); g.moveTo(x - 2.4 * s, -52); g.lineTo(x + 2.4 * s, -52); g.quadraticCurveTo(x + 3 * s, -46, x + 4.8 * s, -43); g.lineTo(x - 4.8 * s, -43); g.quadraticCurveTo(x - 3 * s, -46, x - 2.4 * s, -52); g.fill(); dot(g, "#FFE08A", x - 1.3 * s, -47.5, .9 * s, 2 * s); dot(g, "#8A5A17", x, -42.4, 1.3 * s); }
  // Downstairs: an arched door with a heart, its lantern, and a wide window either side.
  g.fillStyle = "#CFC6AE"; g.beginPath(); g.roundRect(-34, -48, 40, 49, [20, 20, 0, 0]); g.fill(); g.strokeStyle = "#B7AC90"; g.lineWidth = 1.2; for (let i = 0; i < 9; i++) { const a = Math.PI + i / 8 * Math.PI; g.beginPath(); g.moveTo(-14 + Math.cos(a) * 15, -28 + Math.sin(a) * 15); g.lineTo(-14 + Math.cos(a) * 20, -28 + Math.sin(a) * 20); g.stroke(); } g.fillStyle = "#2F7550"; g.beginPath(); g.roundRect(-29, -43, 30, 44, [15, 15, 0, 0]); g.fill(); for (const x of [-21.5, -14, -6.5]) line(g, "#1E5439", 1.2, [x, -41 + Math.abs(x + 14) * .4], [x, 0]); heart(g, "#FFE08A", -14, -27, 4); dot(g, "#FFE08A", -4, -17, 1.5);
  window_(-86, -39, 26, 22, 10); window_(30, -39, 26, 22, 10); for (const x of [-94, 22]) { box(g, "#8C5529", x, -14, 42, 6, 1.5); spill(g, x, x + 42, -15, 9, r, 50); } box(g, "#D8CFB9", -38, -3, 48, 4.5, 2); box(g, "#EEE7D4", -38, -3, 48, 1.6, 1);
  { const f = g.createRadialGradient(12, -33, 0, 12, -33, 15); f.addColorStop(0, "rgba(255,221,130,.75)"); f.addColorStop(1, "rgba(255,221,130,0)"); g.fillStyle = f; g.fillRect(-4, -49, 32, 32); box(g, "#3A2716", 9.5, -38, 5, 8, 1); box(g, "#FFEBA6", 10.5, -36.5, 3, 5); }
  // The roof: rows of shingle over the long side, moss on it, and stones to hold it down.
  const face = poly(top, back, far, eave); g.fillStyle = "#7E3B28"; g.fill(face); g.save(); g.clip(face); for (let i = 0; i < 12; i++) { const a0 = lerp(top, eave, i / 12), b0 = lerp(back, far, i / 12), a1 = lerp(top, eave, (i + 1.12) / 12), b1 = lerp(back, far, (i + 1.12) / 12); for (let j = -1; j < 15; j++) { const k = (j + (i % 2) * .5) / 14, q = k + 1 / 14 - .006, p = [lerp(a0, b0, k), lerp(a0, b0, q), lerp(a1, b1, q), lerp(a1, b1, k)]; g.fillStyle = ["#B35A3B", "#A85236", "#C06845", "#B96040", "#9C4A31"][r() * 5 | 0]; g.beginPath(); g.moveTo(...p[0]); g.lineTo(...p[1]); g.lineTo(p[2][0], p[2][1] - 2); g.quadraticCurveTo(mix(p[2][0], p[3][0], .5), mix(p[2][1], p[3][1], .5) + 1.5, p[3][0], p[3][1] - 2); g.fill(); } line(g, "rgba(72,26,14,.38)", 1.3, [a1[0], a1[1] - .6], [b1[0], b1[1] - .6]); }
  for (let i = 0; i < 90; i++) { const c = r() < .5 ? [.16, .8] : [.75, .55], p = lerp(lerp(top, back, clamp(c[0] + (r() - .5) * .34, 0, 1)), lerp(eave, far, clamp(c[0] + (r() - .5) * .34, 0, 1)), clamp(c[1] + (r() - .5) * .5, 0, 1)); dot(g, ["#8DB53D", "#A9C845", "#6E9C36", "#C6DB62"][r() * 4 | 0], p[0], p[1], 1.5 + r() * 3.2, 1 + r() * 1.5); } g.restore();
  for (const [a, b] of [[.18, .3], [.5, .22], [.8, .36], [.32, .66], [.66, .7], [.9, .78]]) { const p = lerp(lerp(top, back, a), lerp(eave, far, a), b); dot(g, "rgba(60,22,12,.4)", p[0] + 2, p[1] + 2, 7, 3.6); dot(g, "#B4B3A4", p[0], p[1], 6.4, 4); dot(g, "#DAD8C8", p[0] - 1.2, p[1] - 1.2, 4, 2); }
  g.lineCap = "round"; line(g, "#C97350", 4, [top[0], top[1] - 1], [back[0], back[1] - 1]);
  // The chimney.
  brushed(g, poly([80, -178], [106, -181], [106, -222], [80, -220]), "#CFC8B4", ["#BDB49D", "#DED8C6"], r, [80, -222, 26, 44], 14, 12, 4); for (let y = 0; y < 6; y++) for (let x = 0; x < 3; x++) box(g, ["#DDD6C3", "#C6BDA6", "#E9E3D2", "#B8AE95"][r() * 4 | 0], 81 + x * 8.5 - (y % 2) * 2, -219 + y * 6.6, 7.6, 5.6, 1.8); box(g, "#A85236", 76, -227, 34, 6, 1.5); box(g, "#C97350", 76, -227, 34, 2.2, 1.2); g.fillStyle = "rgba(40,24,14,.16)"; g.fillRect(98, -221, 8, 41);
  // The front edge of the roof: its shadow on the timber, dark boards, then the white scalloped trim.
  g.save(); g.clip(poly([-112, 0], [84, 0], [84, -116], top, [-112, -116])); line(g, "rgba(70,34,10,.34)", 24, [left[0], left[1] + 8], [top[0], top[1] + 8], [eave[0], eave[1] + 8]); g.restore(); line(g, "#6B3520", 13, left, top, eave); line(g, "#B96040", 5, [left[0] - 1, left[1] - 5], [top[0], top[1] - 6], [eave[0] + 1, eave[1] - 5]);
  g.lineCap = "butt"; for (const [a, b] of [[left, top], [eave, top]]) { for (let i = 0; i < 19; i++) { const p = lerp(a, b, (i + .5) / 19.5); dot(g, "#FFF9E8", p[0], p[1] + 7.4, 4.5); } g.lineCap = "round"; line(g, "#FFF9E8", 6.5, [a[0], a[1] + 2], [b[0], b[1] + 2]); line(g, "#E9DDBE", 1.2, [a[0], a[1] + 4.6], [b[0], b[1] + 4.6]); } heart(g, "#F2503C", top[0], top[1] + 15, 4.6);
  // Roses up the corner, and bushes along the foot.
  for (const [x, w, h, n] of [[-110, 17, 78, 130], [-124, 40, 24, 90], [60, 46, 22, 90], [178, 40, 26, 80]]) { for (let i = 0; i < n; i++) { const k = i / n, u = r(), X = x + (r() - .5) * w * (h > 50 ? 1 - u * .5 : Math.sqrt(1 - u * .7)), Y = -u * h; dot(g, LEAF[Math.min(3, (k * 3 + r() * 1.3) | 0)], X, Y, 4.4 - k * 1.8, 3 - k, r() * 3); } for (let i = 0; i < n * .3; i++) { const u = r(), X = x + (r() - .5) * w * (h > 50 ? 1 - u * .5 : .9), Y = -u * h * .96; dot(g, ["#FF8FA8", "#FFC2CD", "#FFF6EA", "#F2503C"][r() * 4 | 0], X, Y, 1.7 + r()); } }
}

/// The doghouse, in ball yellow.
export function kennel(g) {
  const r = rnd(8); g.fillStyle = "#B7C62B"; g.fill(poly([30, 0], [58, -5], [58, -40], [30, -44])); for (let i = 1; i < 5; i++) line(g, "#93A11D", 1.1, [30, -i * 8.8], [58, -5 - i * 7]);
  brushed(g, poly([-34, 0], [30, 0], [30, -42], [-2, -72], [-34, -42]), "#E3EF4E", ["#EDF66E", "#D6E33A", "#F3F98C"], r, [-34, -72, 64, 72], 36, 26, 5); for (let i = 1; i < 8; i++) { const y = -i * 8.8, x = y > -42 ? 32 : 32 * (1 + (y + 42) / 30); line(g, "rgba(140,155,25,.55)", 1.1, [-2 - x, y], [-2 + x - 1, y]); }
  g.fillStyle = "#FFFDF0"; g.beginPath(); g.roundRect(-21, -37, 38, 37, [19, 19, 0, 0]); g.fill(); g.fillStyle = "#1B3A25"; g.beginPath(); g.roundRect(-17.5, -33.5, 31, 33.5, [15.5, 15.5, 0, 0]); g.fill(); g.fillStyle = "#254D31"; g.beginPath(); g.ellipse(-2, 0, 14, 6, 0, Math.PI, TAU); g.fill();
  g.fillStyle = "#9C4A31"; g.fill(poly([-2, -80], [26, -86], [70, -42], [40, -38])); for (let i = 0; i < 5; i++) for (let j = 0; j < 4; j++) { const p = (a, b) => [mix(mix(-2, 26, a), mix(40, 70, a), b), mix(mix(-80, -86, a), mix(-38, -42, a), b)], a = j / 4, b = i / 5; g.fillStyle = ["#C06845", "#B35A3B", "#CC7A55"][r() * 3 | 0]; g.fill(poly(p(a + .01, b), p(a + .24, b), p(a + .24, b + .185), p(a + .01, b + .185))); }
  g.lineCap = g.lineJoin = "round"; line(g, "#6B3520", 8, [-44, -37], [-2, -79], [40, -37]); line(g, "#D9875F", 4, [-44, -39], [-2, -81], [40, -39]); heart(g, "#F2503C", -2, -52, 5.5); dot(g, "#FFFDF0", 25, -5, 9, 3); dot(g, "#F2503C", 25, -7, 8, 3.6); box(g, "#F2503C", 17, -7, 16, 6, 2); dot(g, "#9AD7EA", 25, -8, 6, 2.2);
}

// Crowns: [x, y, radius] of each clump, for a tree 100 tall. Three coats of paint, each moving a little apart in the wind.
const ROUND = [[0, -62, 27], [-24, -52, 20], [25, -52, 20], [-14, -80, 17], [16, -78, 17], [0, -44, 20], [-37, -42, 12], [38, -43, 12]], BLOSSOM = [[-4, -66, 25], [-30, -56, 19], [27, -60, 19], [-18, -82, 14], [12, -84, 15], [44, -50, 12], [-46, -46, 11], [6, -50, 17], [-24, -42, 11], [30, -42, 11]];
const TONES = {
  leaf: [["#2B6637", "#25592F", "#357541"], ["#4D9341", "#5AA146", "#438539"], ["#8CC24B", "#A2D052", "#7BB545"], ["#D0E766", "#E0F080"]],
  blossom: [["#C9587C", "#B94B70", "#D56C8D"], ["#F190AA", "#EC7F9C", "#F7A3B8"], ["#FFC3D0", "#FFD3DB", "#FFB5C6"], ["#FFF0EF", "#FFFFFA"]],
  birch: [["#6E9B34", "#62902F", "#7CA83B"], ["#A3C748", "#B0D152", "#94BA40"], ["#D5E76A", "#E0EF7E", "#C9DE5C"], ["#F5F9A8", "#FBFCCB"]],
  dusk: [["#0F3327", "#0C2B21", "#133C2D"], ["#1A4C37", "#205540", "#164431"], ["#2C6A49", "#357553", "#256043"], ["#4C8A5C", "#5C9868"]],
};
/// One coat of a tree's crown, 0 the darkest. The sun is towards `sun`, -1 left or 1 right.
export function crown(g, coat, kind = "leaf", sun = -1, seed = 9) {
  const r = rnd(seed + coat * 31), at = kind === "blossom" ? BLOSSOM : ROUND, tones = TONES[kind][coat], by = [1, .8, .54][coat], dx = [0, .16, .32][coat] * sun, dy = [0, -.16, -.34][coat];
  g.fillStyle = tones[0]; g.beginPath(); for (const [x, y, R] of at) clump(g, x + dx * R, y + dy * R, R * by, r, .94); g.fill();
  // Leaves, along the edge of each clump and across it, so the coats run into each other.
  for (const [x, y, R] of at) for (let i = 0, n = R * (coat === 2 ? 3 : 2.6); i < n; i++) { const a = r() * TAU, q = R * by * (.35 + .72 * Math.sqrt(r())), X = x + dx * R + Math.cos(a) * q, Y = y + dy * R + Math.sin(a) * q * .94; dot(g, tones[1 + (r() * (tones.length - 1) | 0)], X, Y, 1.5 + r() * 1.5, .9 + r() * .6, a + 1.2 + (r() - .5)); }
  if (coat === 2) for (const [x, y, R] of at) for (let i = 0; i < R * .8; i++) { const a = (sun < 0 ? Math.PI * 1.25 : Math.PI * 1.75) + (r() - .5) * 1.7, q = R * (.42 + r() * .42); dot(g, TONES[kind][3][r() * 2 | 0], x + Math.cos(a) * q, y + Math.sin(a) * q, 1.3 + r() * 1.1, .8 + r() * .5, a + 1.5); }
}
export function trunk(g, kind = "leaf", sun = -1) {
  const bark = kind === "birch" ? ["#D9DCC6", "#FBFBEE", "#33473A"] : kind === "dusk" ? ["#1C2B22", "#33473A", "#121D17"] : ["#6B4128", "#A06A41", "#4E2D1A"]; g.fillStyle = bark[0]; g.beginPath(); if (kind === "birch") { g.moveTo(-3.4, 1); g.quadraticCurveTo(-1.5, -40, -1.4, -84); g.lineTo(1.4, -84); g.quadraticCurveTo(1.8, -40, 3.6, 1); } else { g.moveTo(-9, 1); g.quadraticCurveTo(-3.6, -6, -3.8, -24); g.quadraticCurveTo(-8, -38, -22, -50); g.lineTo(-19, -53); g.quadraticCurveTo(-6, -42, -1.5, -36); g.lineTo(-2, -62); g.lineTo(2.5, -62); g.lineTo(3, -36); g.quadraticCurveTo(10, -44, 21, -52); g.lineTo(23, -49); g.quadraticCurveTo(9, -36, 4.4, -24); g.quadraticCurveTo(4.2, -6, 10, 1); } g.fill();
  g.save(); g.clip(); if (kind === "birch") { g.fillStyle = bark[1]; g.fillRect(sun < 0 ? -5 : 0, -90, 4.6, 92); const r = rnd(4); for (let i = 0; i < 17; i++) dot(g, bark[2], (r() - .5) * 5, -3 - i * 5 - r() * 3, .9 + r() * 1.5, .5 + r() * .4); } else { g.lineCap = "round"; line(g, bark[1], 2.6, [sun * 3.2 - .5, 0], [sun * 2 - .4, -22], [sun * 9, -38], [sun * 21, -51]); for (const x of [-1.5, 1.6]) line(g, bark[2], .8, [x, -2], [x * .7, -16], [x, -30]); } g.restore();
}
/// A fir, 100 tall: skirts of branches, one over the next.
export function fir(g, sun = -1, seed = 3, tones = ["#1F5238", "#2F7048", "#4C8F52", "#7FB45A"]) {
  const r = rnd(seed); box(g, "#5B3720", -2.6, -9, 5.2, 10, 1); const n = 7;
  for (let i = 0; i < n; i++) { const k = i / (n - 1), y0 = -38 - k * 54, y1 = y0 + 25 - k * 6, w = mix(27, 7, k ** .9), lobes = Math.round(mix(8, 4, k)), rim = o => { for (let j = 0; j <= lobes; j++) { const x = mix(w, -w, j / lobes), y = y1 - Math.abs(x / w) ** 2 * 5; o(x, y, j); } };
    const skirt = new Path2D(); skirt.moveTo(0, y0 - 5); skirt.quadraticCurveTo(w * .35, y1 - 14, w, y1 - 5); let was = [w, y1 - 5]; rim((x, y, j) => { if (j) { skirt.quadraticCurveTo(mix(was[0], x, .5), Math.max(was[1], y) + 5.5, x, y); } was = [x, y]; }); skirt.quadraticCurveTo(-w * .35, y1 - 14, 0, y0 - 5);
    g.fillStyle = tones[0]; g.fill(skirt); g.save(); g.clip(skirt); g.fillStyle = tones[1]; g.fill(poly([sun * -w * .05, y0 - 8], [sun * w * 1.2, y1 - 9], [sun * w * 1.2, y1 + 1], [sun * w * .3, y1 - 1])); g.lineCap = "round";
    for (let q = 0; q < 8 + w; q++) { const u = r() * 2 - 1, x = u * w * .92, lit = u * sun > -.1, y = mix(y0 + 4, y1, .45 + r() * .5) - Math.abs(u) * 2; line(g, lit ? tones[2 + (r() < .34)] : tones[1], .9 + r() * 1.1, [x * .74, y - 4], [x, y + 1]); } g.restore(); g.fillStyle = "rgba(8,30,18,.2)"; }
  line(g, tones[1], 1.6, [0, -99], [0, -90]);
}

/// A brown and white cow, 100 long, looking left. Its head and tail are painted apart, so they can move.
export function cow(g) {
  const r = rnd(6), hide = "#FFF8E8"; g.lineCap = g.lineJoin = "round"; for (const x of [-25, 30]) { box(g, "#D9CBB0", x, -24, 9, 23, 3); box(g, "#3A2716", x, -5, 9, 5, 2); }
  const body = new Path2D("M-40-58C-20-63 10-60 32-62C44-62 48-54 47-42C46-30 42-23 32-22L-22-22C-36-22-42-30-43-40C-44-48-46-54-40-58Z"); brushed(g, body, hide, ["#FFFDF4", "#F4E9D0"], r, [-46, -62, 94, 42], 24, 30, 7); g.save(); g.clip(body);
  for (const [d, ink] of [["M-46-66C-28-70-18-60-20-48C-22-38-34-34-46-38Z", "#B9612F"], ["M-6-66C10-68 24-64 22-52C20-42 8-46 0-48C-10-50-14-62-6-66Z", "#B9612F"], ["M34-66C48-66 54-50 50-36C44-30 32-36 32-46C32-54 28-62 34-66Z", "#B9612F"], ["M4-28C12-34 22-30 22-20L2-20Z", "#B9612F"]]) { g.fillStyle = ink; g.fill(new Path2D(d)); } g.fillStyle = "rgba(205,122,66,.75)"; g.fill(new Path2D("M-46-66C-30-69-20-62-20-54C-28-60-38-60-46-56Z")); g.fill(new Path2D("M-6-66C10-68 22-64 22-56C14-60 2-62-8-58Z")); g.fillStyle = "rgba(110,80,50,.13)"; g.fillRect(-50, -31, 104, 12); g.restore();
  dot(g, "#F3A99B", 16, -21, 9, 5); for (const x of [12, 19]) box(g, "#E8917F", x, -18, 2.6, 4.5, 1.2); for (const x of [-34, 37]) { box(g, hide, x, -28, 10, 27, 3.5); box(g, "#4E2D1A", x, -5, 10, 5.5, 2); }
}
export function cowHead(g) {
  g.lineCap = g.lineJoin = "round"; g.fillStyle = "#B9612F"; g.fill(new Path2D("M14-8C4-14-4-12-8-6L-10 14C-2 18 12 14 18 6Z")); line(g, "#F6E7B8", 3, [-10, -14], [-13, -20]); line(g, "#F6E7B8", 3, [-1, -15], [3, -21]); g.fillStyle = "#A35229"; g.fill(new Path2D("M1-9C8-14 14-12 16-8C12-4 6-3 1-5Z")); g.fillStyle = "#C97340"; g.fill(new Path2D("M-13-9C-14-15 0-16 2-9L1 5C0 13-14 13-16 5Z")); g.fillStyle = "#FFF8E8"; g.fill(new Path2D("M-9-14C-4-15-4-13-4-6L-3 2L-13 2L-10-6Z")); dot(g, "#FFC9B8", -8.5, 7.5, 7.6, 5.4); dot(g, "#A8604E", -11, 7, 1.1, 1.5); dot(g, "#A8604E", -6, 7, 1.1, 1.5); dot(g, "#22160E", -1.7, -4, 1.7, 2.1); dot(g, "#FFFFFF", -2.3, -4.8, .6); line(g, "#8A2F22", 3, [2, 12], [14, 9]); g.fillStyle = "#E2A92E"; g.fill(new Path2D("M5 12L11 11L14 20L4 21Z")); dot(g, "#8A5A17", 9, 21.5, 1.5);
}
export function cowTail(g) { g.lineCap = "round"; g.strokeStyle = "#B9612F"; g.lineWidth = 3.2; g.beginPath(); g.moveTo(0, 0); g.quadraticCurveTo(8, 8, 6, 24); g.stroke(); g.fillStyle = "#7A3F1E"; g.fill(new Path2D("M4 22C8 22 11 30 7 36C2 34 1 27 4 22Z")); }
/// A sheep, 50 long, looking left.
export function sheep(g, seed = 2) {
  const r = rnd(seed); for (const x of [-11, -4, 7, 13]) box(g, x === -4 || x === 7 ? "#22392B" : "#2F4A3A", x, -13, 4, 13, 1.5); for (const [ink, by, dx, dy] of [["#D5DCC4", 1, 0, 1], ["#F1F3E2", .88, -1, -1.5], ["#FFFFF6", .62, -2.5, -4]]) { g.fillStyle = ink; g.beginPath(); for (const [x, y, R] of [[-12, -20, 9], [-2, -25, 10], [9, -23, 10], [17, -18, 8], [2, -16, 11]]) clump(g, x + dx, y + dy, R * by, r); g.fill(); }
  g.strokeStyle = "#D5DCC4"; g.lineWidth = 1; for (let i = 0; i < 15; i++) { g.beginPath(); g.arc(-14 + r() * 32, -27 + r() * 14, 2.2, 0, 3.5); g.stroke(); }
}
export function sheepHead(g) { g.fillStyle = "#22392B"; g.fill(new Path2D("M6-7C0-9-7-4-9 3C-10 8-5 10-2 7C3 5 7 1 6-7Z")); dot(g, "#22392B", 7, -4, 5, 2.2, .5); g.fillStyle = "#FFFFF6"; g.beginPath(); clump(g, 2, -8, 5, rnd(3)); g.fill(); dot(g, "#FFFFF6", -2.5, -.5, 1.3); dot(g, "#0E1E14", -2.8, -.4, .7); }

/// A fence of n posts, 34 apart, following `at(x)`: how far down the ground is from the first post.
export function fence(g, n, at) {
  const r = rnd(3), p = Array.from({ length: n }, (_, i) => [i * 34, at(i * 34), 27 + r() * 3, (r() - .5) * 2.4]); g.lineCap = "round"; for (const k of [.42, .8]) for (const [ink, w, dy] of [["#8A5530", 5, 0], ["#CF9660", 2.8, -.8]]) line(g, ink, w, [p[0][0] - 8, p[0][1] - 27 * k + dy], ...p.map(([x, y, h, t], i) => [x + t * k, y - h * k + dy + Math.sin(i * 2.1)]), [p.at(-1)[0] + 8, p.at(-1)[1] - 27 * k + dy]);
  for (const [x, y, h, t] of p) { line(g, "#7A4725", 6.6, [x, y], [x + t, y - h]); line(g, "#C58A55", 3.4, [x - 1, y], [x + t - 1, y - h]); dot(g, "#E9BD8A", x + t, y - h - 1.5, 3, 1.7); }
}
/// The signpost: walkies one way, a bone the other.
export function signpost(g) {
  g.lineCap = g.lineJoin = "round"; line(g, "#7A4725", 8, [0, 0], [1, -86]); line(g, "#C58A55", 4, [-1.5, 0], [-.5, -86]); const r = rnd(4);
  const b = (d, y, tilt, mark) => { g.save(); g.translate(0, y); g.rotate(tilt); const p = new Path2D(d); g.save(); g.translate(1.5, 3); g.fillStyle = "#6B3C1F"; g.fill(p); g.restore(); brushed(g, p, "#D89F63", ["#E3AE74", "#C98D52", "#EBBC86"], r, [-46, -11, 92, 22], 22, 40, 3); mark(); g.restore(); };
  b("M-30-10H30L43 0L30 10H-30L-26 0Z", -72, -.05, () => { const ink = "#4E2D1A"; dot(g, ink, 0, 3, 5.5, 4.5); for (const [x, y] of [[-6, -2.5], [-2.2, -5.5], [2.2, -5.5], [6, -2.5]]) dot(g, ink, x, y, 1.9, 2.5); }); b("M30-10H-30L-43 0L-30 10H30L26 0Z", -46, .06, () => { const ink = "#FFF8E8"; line(g, ink, 4.5, [-9, 0], [9, 0]); for (const [x, y] of [[-10, -2.8], [-10, 2.8], [10, -2.8], [10, 2.8]]) dot(g, ink, x, y, 3.2); });
}
/// A stump somebody lives in, with toadstools by the door.
export function stump(g, night) {
  const r = rnd(7), wood = new Path2D("M-34 2C-28-4-28-14-29-44L29-44C28-16 28-6 38 3C24 6-20 6-34 2Z"); brushed(g, wood, "#8A5530", ["#7A4725", "#9C6539", "#A8713F"], r, [-36, -46, 74, 50], 46, 30, 4, 1.57); dot(g, "#6B3C1F", 0, -44, 30, 9); dot(g, "#E3B881", 0, -45, 27.5, 7.4); g.strokeStyle = "#BD8650"; g.lineWidth = 1.2; for (const k of [.75, .5, .25]) { g.beginPath(); g.ellipse(1, -45, 27 * k, 7.2 * k, 0, 0, TAU); g.stroke(); }
  g.fillStyle = "#FFF8E8"; g.beginPath(); g.roundRect(-12, -29, 24, 30, [12, 12, 0, 0]); g.fill(); g.fillStyle = "#DDEB3C"; g.beginPath(); g.roundRect(-9, -26, 18, 27, [9, 9, 0, 0]); g.fill(); line(g, "#B7C62B", 1.1, [-3, -25], [-3, 0]); line(g, "#B7C62B", 1.1, [3, -25], [3, 0]); dot(g, "#1B3A25", 5.5, -12, 1.3); dot(g, "#FFF8E8", 20, -28, 6); dot(g, night ? "#FFE08A" : "#FFDE96", 20, -28, 4.2); line(g, "#FFF8E8", 1.2, [20, -32], [20, -24]); line(g, "#FFF8E8", 1.2, [16, -28], [24, -28]);
  for (const [x, y, s] of [[-40, 4, 1], [-52, 5, .62], [44, 5, .84]]) toadstool(g, x, y, s); for (let i = 0; i < 16; i++) dot(g, ["#7DB848", "#A9C845", "#5B9C40"][i % 3], -30 + r() * 58, -44 + r() * 4, 2 + r() * 2.5, 1.5);
}
export function toadstool(g, x, y, s) { g.save(); g.translate(x, y); g.scale(s, s); g.fillStyle = "#FFF3DC"; g.fill(new Path2D("M-4-14L-5 1C-3 3 3 3 5 1L4-14Z")); g.fillStyle = "#D93A2B"; g.fill(new Path2D("M-15-12C-14-30 14-30 15-12C9-8-9-8-15-12Z")); g.fillStyle = "#F2604E"; g.fill(new Path2D("M-13-14C-12-27 2-29 6-26C-3-26-9-22-13-14Z")); for (const [a, b, q] of [[-7, -16, 2.2], [1, -21, 2.8], [8, -15, 2], [-1, -13, 1.5]]) dot(g, "#FFFDF4", a, b, q, q * .8); g.restore(); }

/// A tuft of tall flowers, 60 high: lupins, poppies or bluebells.
export function tuft(g, kind, seed = 1) {
  const r = rnd(seed); g.lineCap = "round"; const stems = Array.from({ length: kind === "lupin" ? 5 : 6 }, (_, i, a) => { const u = (i + .5) / 5 - .55; return [u * 26 + (r() - .5) * 5, -(34 + r() * 24), u * 9]; });
  for (let i = 0; i < 15; i++) { const u = r() * 2 - 1; g.fillStyle = ["#3F8740", "#5AA146", "#2F6E38"][i % 3]; g.beginPath(); g.moveTo(u * 9 - 1.6, 2); g.quadraticCurveTo(u * 12, -14, u * 24, -(16 + r() * 18)); g.quadraticCurveTo(u * 16, -10, u * 9 + 1.6, 2); g.fill(); }
  for (const [x, y, x0] of stems) { g.strokeStyle = "#4D9341"; g.lineWidth = 1.5; g.beginPath(); g.moveTo(x0, 1); g.quadraticCurveTo(x0 + (x - x0) * .2, y * .6, x, y); g.stroke();
    if (kind === "lupin") { const ink = seed % 2 ? ["#5F8FD6", "#8DB4EA", "#D8E8FB"] : ["#F0708F", "#FFA3B6", "#FFE0E3"]; for (let i = 0; i < 9; i++) for (const n of [-1, 0, 1]) { const k = i / 9; dot(g, ink[n + 1], x + n * (3.6 - k * 2.4), y + 12 - i * 3, 2.3 - k * 1.1, 1.9 - k * .8); } }
    if (kind === "poppy") { dot(g, "#C93424", x, y, 6.6, 4.6); dot(g, "#F2503C", x - 2.5, y - 1.2, 4.4, 4); dot(g, "#FF7A5E", x + 2.5, y - 1.4, 4, 3.6); dot(g, "#2B1A14", x, y - .6, 1.7, 1.3); }
    if (kind === "bell") for (let i = 0; i < 4; i++) { const n = i % 2 ? 1 : -1, X = x + n * 3.4, Y = y + 2 + i * 4.5; g.fillStyle = ["#6F9FE0", "#94BCEF"][i % 2]; g.beginPath(); g.moveTo(X - 1, Y - 3); g.quadraticCurveTo(X - 3, Y + 1, X - 3.6, Y + 3.6); g.lineTo(X + 3.6, Y + 3.6); g.quadraticCurveTo(X + 3, Y + 1, X + 1, Y - 3); g.fill(); }
    if (kind === "daisy") { for (let i = 0; i < 9; i++) { const a = i / 9 * TAU; dot(g, i % 2 ? "#FFFFF8" : "#F1F3E2", x + Math.cos(a) * 4.2, y + Math.sin(a) * 3.4, 2.7, 1.5, a); } dot(g, "#F6BF2B", x, y, 2.3, 2); } }
}

/// The balloon, 100 wide and 140 tall, with a dog in its basket. Its foot is the basket's.
export function balloon(g) {
  g.save(); g.translate(0, -90); const skin = new Path2D("M0 50C-14 38-50 14-50-14C-50-34-28-50 0-50C28-50 50-34 50-14C50 14 14 38 0 50Z"); g.fillStyle = "#DDEB3C"; g.fill(skin); g.save(); g.clip(skin); for (const [a, b, ink] of [[-34, -17, "#FBFDF0"], [0, 17, "#FBFDF0"], [34, 50, "#FBFDF0"]]) { g.fillStyle = ink; g.beginPath(); g.moveTo(0, -52); g.bezierCurveTo(a * 1.05, -46, a * 1.1, 10, 0, 52); g.bezierCurveTo(b * 1.1, 10, b * 1.05, -46, 0, -52); g.fill(); } g.fillStyle = "#F2503C"; g.beginPath(); g.moveTo(-52, -14); g.quadraticCurveTo(0, 4, 52, -14); g.lineTo(52, -4); g.quadraticCurveTo(0, 15, -52, -4); g.fill(); g.fillStyle = "rgba(21,50,31,.13)"; g.fill(new Path2D("M52-50C40-10 24 22-4 52L60 60Z")); dot(g, "rgba(255,255,250,.55)", -27, -26, 7, 13, .5); g.restore(); g.restore();
  g.lineCap = "round"; for (const x of [-7, -2.5, 2.5, 7]) line(g, "#6B3C1F", .9, [x, -42], [x * 1.1, -16]); dot(g, "#15321F", 1, -20, 4.6, 4); g.fillStyle = "#15321F"; g.fill(new Path2D("M2-23C7-24 11-21 11-18C8-16 4-17 2-19Z")); dot(g, "#0F2717", -2, -17, 2, 4.5, .3); dot(g, "#FBFDF0", 4, -21, .8); box(g, "#B97638", -9, -16, 18, 15, 3); for (let i = 0; i < 3; i++) line(g, "#8A5530", 1, [-8, -12 + i * 4], [8, -12 + i * 4]); box(g, "#E3AE74", -10, -17, 20, 3, 1.5);
}

/// Every window of the chalet with a lamp behind it, for when it's dark out.
export function lamps(g) { for (const [x, y, w, h] of [[-84, -108, 24, 24], [32, -108, 24, 24], [-26, -154, 24, 20], [-86, -39, 26, 22], [30, -39, 26, 22], [-22, -106, 16, 22], [109.5, -103, 17, 23], [153.5, -105, 17, 23], [112, -43, 18, 23], [154, -45, 18, 23]]) { const f = g.createRadialGradient(x + w / 2, y + h / 2, 0, x + w / 2, y + h / 2, w * 1.5); f.addColorStop(0, "rgba(255,205,96,.42)"); f.addColorStop(1, "rgba(255,190,80,0)"); g.fillStyle = f; g.fillRect(x - w, y - h, w * 3, h * 3); box(g, "#FFD36B", x, y, w, h); box(g, "#FFF0AE", x + w * .2, y + h * .3, w * .6, h * .7, 3); box(g, "#8A5A24", x + w / 2 - 1, y, 2, h); box(g, "#8A5A24", x, y + h * .46, w, 1.8); } const f = g.createRadialGradient(12, -33, 0, 12, -33, 34); f.addColorStop(0, "rgba(255,221,130,.85)"); f.addColorStop(1, "rgba(255,210,110,0)"); g.fillStyle = f; g.fillRect(-24, -69, 72, 72); box(g, "#FFF6CF", 9.5, -38, 5, 8, 1); }
/// An owl, 34 tall, wide awake.
export function owl(g) { g.fillStyle = "#6B4A34"; g.fill(new Path2D("M-12-20C-13-28-13-33-11-35C-8-32-4-31 0-31C4-31 8-32 11-35C13-33 13-28 12-20C13-8 9 0 0 0C-9 0-13-8-12-20Z")); g.fillStyle = "#8F674A"; g.fill(new Path2D("M-12-20C-14-10-12-3-7-1C-7-9-9-14-12-20ZM12-20C14-10 12-3 7-1C7-9 9-14 12-20Z")); g.fillStyle = "#E9D3A8"; g.fill(new Path2D("M0-18C7-18 8-2 0-2C-8-2-7-18 0-18Z")); for (const [x, y] of [[-2.5, -13], [2.5, -13], [0, -9.5], [-3, -7], [3, -7]]) dot(g, "#B98A5C", x, y, 1.1, .8); for (const x of [-5, 5]) { dot(g, "#F6E7C4", x, -23, 5.6); dot(g, "#DDEB3C", x, -23, 3.9); dot(g, "#14241A", x, -23, 2.2); dot(g, "#FFFFFF", x - .8, -23.9, .7); } g.fillStyle = "#E89A2E"; g.fill(poly([-1.8, -20.5], [1.8, -20.5], [0, -16.6])); }
/// A jumper for a very long dog, 118 wide, pegged by its back at x = -38 and 38.
export function knit(g, tile, ink) {
  const body = new Path2D("M-50 1C-30 5 30 5 48 0C52 6 53 24 49 32C20 36-20 36-49 33C-53 24-53 8-50 1Z"), leg = x => `M${x - 7} 26L${x + 7} 26L${x + 6} 45Q${x} 47 ${x - 6} 45Z`; g.fillStyle = tile; for (const x of [-37, -20, 22, 38]) { g.fillStyle = tile; g.fill(new Path2D(leg(x))); g.fillStyle = "rgba(20,30,20,.14)"; g.fill(new Path2D(leg(x))); box(g, ink, x - 7, 41, 14, 5, 2); }
  g.fillStyle = tile; g.fill(new Path2D("M40 1L64 4Q66 14 64 23L40 31Z")); g.fillStyle = "rgba(20,30,20,.10)"; g.fill(new Path2D("M40 20L65 17L64 23L40 31Z")); box(g, ink, 60, 1, 10, 25, 4); g.fillStyle = "rgba(255,255,245,.20)"; for (const x of [62.2, 65.2]) g.fillRect(x, 3, 1.2, 21);
  g.fillStyle = tile; g.fill(body); g.save(); g.clip(body); box(g, ink, -54, -2, 9, 40); for (const x of [-32, -14, 4, 22]) box(g, ink, x, -2, 8, 40); g.fillStyle = "rgba(255,255,245,.20)"; g.fillRect(-60, 0, 120, 9); g.fillStyle = "rgba(20,30,20,.13)"; g.fillRect(-60, 27, 120, 12); g.strokeStyle = "rgba(255,255,245,.17)"; g.lineWidth = 1; for (let y = 5; y < 36; y += 4) for (let x = -52; x < 56; x += 4) { g.beginPath(); g.moveTo(x, y); g.lineTo(x + 2, y + 2); g.lineTo(x + 4, y); g.stroke(); } g.restore();
  for (const x of [-38, 38]) { box(g, "#D89F63", x - 2.4, -7, 4.8, 14, 1.6); box(g, "#8A5530", x - .6, -7, 1.2, 14); }
}
/// The laundry basket under the line, a sleeve hanging out.
export function basket(g) { const r = rnd(2); g.fillStyle = "#F2503C"; g.beginPath(); clump(g, -8, -27, 11, r, .7); g.fill(); g.fillStyle = "#7CC4FF"; g.beginPath(); clump(g, 9, -28, 10, r, .7); g.fill(); g.fill(new Path2D("M14-28L26-22L24-8L17-9L18-18Z")); g.fillStyle = "#FBFDF0"; g.beginPath(); clump(g, 0, -29, 8, r, .7); g.fill(); const p = poly([-28, -25], [28, -25], [22, 0], [-22, 0]); brushed(g, p, "#C58A55", ["#D89F63", "#B07844"], r, [-28, -25, 56, 25], 14, 30, 3); for (let i = 0; i < 4; i++) line(g, "#8A5530", 1.2, [-27 + i * 1.6, -20 + i * 5.6], [27 - i * 1.6, -20 + i * 5.6]); for (let x = -22; x < 26; x += 7) line(g, "#9C6539", 1.4, [x, -24], [x * .8, -1]); box(g, "#E3B881", -30, -28, 60, 5, 2.5); }
