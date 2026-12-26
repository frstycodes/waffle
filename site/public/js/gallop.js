// The gallop, traced from slow-motion footage of a real dachshund: eight poses, evenly spaced over one stride, in the
// video's pixels (x forward, y down, ground at 268). mid is the middle of the body, which stays put while it runs.
const mid = [259, 259.5, 266, 262, 263, 270, 297, 295];
const TRACE = {
  haunch: [[178, 146], [183, 142], [183, 149], [169, 169], [167, 176], [171, 169], [190, 160], [198, 153]],
  loin: [[232, 130], [238, 126], [245, 134], [250, 159], [255, 171], [258, 168], [276, 162], [285, 152]],
  chest: [[350, 163], [354, 154], [362, 153], [368, 160], [374, 168], [383, 172], [394, 180], [388, 176]],
  skull: [[432, 98], [438, 84], [437, 67], [441, 62], [452, 67], [480, 82], [502, 102], [500, 110]],
  // near front, far front: elbow, wrist, paw
  fa: [[[340, 194], [308, 232], [279, 264]], [[338, 194], [342, 226], [306, 236]], [[358, 196], [398, 212], [366, 238]], [[374, 194], [428, 204], [448, 228]], [[395, 200], [450, 218], [482, 240]], [[400, 204], [430, 236], [440, 264]], [[395, 208], [408, 238], [417, 264]], [[388, 208], [374, 238], [365, 264]]],
  fb: [[[368, 200], [350, 234], [339, 264]], [[350, 198], [310, 234], [290, 262]], [[352, 198], [372, 218], [336, 240]], [[370, 196], [408, 214], [420, 238]], [[402, 194], [458, 210], [497, 226]], [[420, 192], [466, 206], [492, 224]], [[424, 200], [456, 232], [474, 256]], [[414, 208], [424, 238], [425, 264]]],
  // near hind, far hind: knee, hock, paw
  ha: [[[206, 178], [156, 198], [207, 236]], [[236, 184], [206, 208], [282, 218]], [[232, 186], [214, 214], [272, 240]], [[224, 206], [192, 224], [217, 264]], [[200, 214], [154, 236], [168, 264]], [[176, 206], [132, 226], [122, 264]], [[182, 200], [132, 218], [99, 260]], [[204, 188], [164, 196], [144, 219]]],
  hb: [[[198, 180], [160, 196], [188, 230]], [[224, 186], [198, 222], [262, 246]], [[212, 190], [182, 228], [201, 264]], [[186, 206], [148, 232], [147, 264]], [[172, 208], [116, 230], [98, 264]], [[158, 198], [94, 214], [62, 248]], [[172, 184], [116, 178], [66, 200]], [[196, 186], [168, 190], [148, 212]]],
  // degrees: the nose below level, the tail above it, the ear above straight back
  nose: [21, 22, 23, 22, 22, 28, 35, 31], tail: [8, 11, 18, 30, 38, 50, 55, 28], ear: [-14, -44, -58, -46, -16, 18, 48, 30],
};
// A smooth, endless curve through eight samples; `n` harmonics, so the hand's jitter in the tracing drops out.
const wave = (samples, n) => { const N = samples.length, c = []; for (let k = 0; k <= n; k++) { let a = 0, b = 0; samples.forEach((v, i) => { a += v * Math.cos(2 * Math.PI * k * i / N); b += v * Math.sin(2 * Math.PI * k * i / N); }); const m = (k && k < N / 2 ? 2 : 1) / N; c.push([a * m, b * m]); } return t => c.reduce((s, [a, b], k) => s + a * Math.cos(2 * Math.PI * k * t) + b * Math.sin(2 * Math.PI * k * t), 0); };
const GROUND = 105;
const U = .305, X0 = 50, X = (v, i) => X0 + (v - mid[i]) * U, Y = v => GROUND - (268 - v) * U;
const point = (list, n) => { const x = wave(list.map((p, i) => X(p[0], i)), n), y = wave(list.map(p => Y(p[1])), n); return t => [x(t), y(t)]; };
const leg = list => [0, 1, 2].map(j => point(list.map(p => p[j]), 3)), W = {};
for (const k of ["haunch", "loin", "chest", "skull"]) W[k] = point(TRACE[k], 2);
for (const k of ["fa", "fb", "ha", "hb"]) W[k] = leg(TRACE[k]);
for (const k of ["nose", "tail", "ear"]) W[k] = wave(TRACE[k], 2);

const GAP = 2, PAW = 5.1, SOLE = GROUND - PAW, rad = d => d * Math.PI / 180;
/// How far the ground goes by in one stride. While a paw is planted it goes with the ground, so it never skates.
const PACE = 122;
const PLANT = { fa: [.58, 1.02], fb: [.77, 1.12], ha: [.33, .72], hb: [.21, .58] };
for (const k in PLANT) { const [a, b] = PLANT[k], n = 24; let sum = 0; for (let i = 0; i <= n; i++) { const t = a + (b - a) * i / n; sum += W[k][2](t)[0] + PACE * (t - a); } PLANT[k].push(sum / (n + 1)); }
const plant = (k, t, x) => { const [a, b, at] = PLANT[k], u = t - Math.floor(t - (a + b) / 2 + .5), out = Math.max(0, a - u, u - b) / .09; if (out >= 1) return 0; const w = 1 - out * out * (3 - 2 * out); return (at - PACE * (u - a) - x) * w; };
/// How much longer than a real dachshund's its back is.
const BACK = 12;
/// The skeleton at `t` turns into a stride.
export function skeleton(t, long = BACK) {
  const s = { nose: W.nose(t) * .62 - 4, tail: W.tail(t) * .8, ear: W.ear(t) * .62 + 9 };
  for (const k of ["haunch", "loin", "chest", "skull"]) s[k] = W[k](t);
  for (const k in PLANT) { const [a, b, d] = W[k].map(f => f(t)), by = plant(k, t, d[0]); s[k] = [a, [b[0] + by * .5, b[1]], [d[0] + by, d[1]]]; }
  // A longer back arches and dips by more.
  const back = p => [p[0] - long, p[1]], k = (s.loin[0] - s.haunch[0]) / (s.chest[0] - s.haunch[0]), line = s.haunch[1] + (s.chest[1] - s.haunch[1]) * k;
  s.loin = [s.loin[0] - long / 2, line + (s.loin[1] - line) * 1.45]; s.haunch = back(s.haunch);
  // The tail carries on the line of the back and sweeps up from there; its tip follows a moment later.
  const dir = Math.atan2(s.loin[1] - s.haunch[1], s.loin[0] - s.haunch[0]) + Math.PI, up = s.tail, lag = W.tail(t - .07) * .8, root = along(along(s.haunch, dir + Math.PI / 2, 3), dir, 4), bend = along(root, dir + rad(up * .62 + 9), 15);
  s.tail = [root, bend, along(bend, dir + rad(lag * 1.1 + 20), 14)];
  for (const k of ["ha", "hb"]) s[k] = s[k].map(back);
  for (const k of ["fa", "fb", "ha", "hb"]) s[k] = s[k].map((p, j) => j === 2 ? [p[0], Math.min(SOLE, p[1] - 3.3)] : p);
  return s;
}
/// The skeleton that sits inside the logo.
export const LOGO = { haunch: [33, 75.500], loin: [50.500, 60.500], chest: [64.500, 40.500], skull: [65.4, 19.4], nose: -6, tail: [[24, 69], [9, 65], [15.300, 49.800]], ear: -29, fa: [[74, 43], [82, 42.2], [88.6, 41.4]], fb: [[74, 43], [82, 42.2], [88.6, 41.4]], ha: [[31, 79], [26.500, 83.800], [22.2, 88.4]], hb: [[22.500, 70], [17.500, 75.300], [12.6, 80.4]], rest: 1 };
// The crouch before a jump, hind feet planted under the body, and the push off, the last moment its toes touch the ground.
const CROUCH = { haunch: [27, 88], loin: [43, 80], chest: [67, 73], skull: [75, 53], nose: -8, ear: 4, flop: 6, tail: [[19, 87], [4, 89], [1, 73]], fa: [[74, 80], [80, 85], [85, 91]], fb: [[74, 80], [80, 85], [85, 91]], ha: [[32, 92], [36, 96], [39, SOLE]], hb: [[27, 92], [27, 96], [27, SOLE]] };
const PUSH = { haunch: [30, 80], loin: [46, 63], chest: [62, 43.500], skull: [68, 23], nose: -12, ear: -20, flop: -8, tail: [[21, 74], [6, 74], [5, 57]], fa: [[71, 44], [79, 42], [86, 40]], fb: [[71, 44], [79, 42], [86, 40]], ha: [[27, 88], [23, 94], [20, SOLE]], hb: [[23, 86], [15, 93], [8, SOLE]] };
/// From one pose to another. Bones turn and keep their length, where moving their ends in straight lines would shrink them.
export function blend(a, b, k) {
  const TAU = 2 * Math.PI, num = (x, y) => (x ?? 0) + ((y ?? 0) - (x ?? 0)) * k, s = { nose: num(a.nose, b.nose), ear: num(a.ear, b.ear), flop: num(a.flop, b.flop), rest: num(a.rest, b.rest), haunch: [0, 1].map(i => num(a.haunch[i], b.haunch[i])) };
  const swing = (a0, a1, b0, b1, from) => { const p = Math.atan2(a1[1] - a0[1], a1[0] - a0[0]), q = Math.atan2(b1[1] - b0[1], b1[0] - b0[0]), by = ((q - p + Math.PI) % TAU + TAU) % TAU - Math.PI; return along(from, p + by * k, num(Math.hypot(a1[0] - a0[0], a1[1] - a0[1]), Math.hypot(b1[0] - b0[0], b1[1] - b0[1]))); };
  const chain = (n, hip) => { let from = s[hip]; s[n] = a[n].map((p, i) => from = swing(i ? a[n][i - 1] : a[hip], p, i ? b[n][i - 1] : b[hip], b[n][i], from)); };
  s.loin = swing(a.haunch, a.loin, b.haunch, b.loin, s.haunch); s.chest = swing(a.haunch, a.chest, b.haunch, b.chest, s.haunch); s.skull = swing(a.chest, a.skull, b.chest, b.skull, s.chest);
  for (const n of ["tail", "ha", "hb"]) chain(n, "haunch"); for (const n of ["fa", "fb"]) chain(n, "chest");
  return s;
}
const shift = (s, x, y) => { const go = v => Array.isArray(v[0]) ? v.map(go) : [v[0] + x, v[1] + y]; return Object.fromEntries(Object.entries(s).map(([k, v]) => [k, Array.isArray(v) ? go(v) : v])); };
// Whatever the pose, its lowest hind foot is on the ground.
const stand = s => shift(s, 0, SOLE - Math.max(s.ha[2][1], s.hb[2][1]));

// Distance to a limb: two circles and everything a belt round them holds.
const bone = ([ax, ay], ra, [bx, by], rb) => {
  const x = bx - ax, y = by - ay, l2 = Math.max(1e-6, x * x + y * y), rr = ra - rb, a2 = l2 - rr * rr, i = 1 / l2, s = Math.sign(rr) * rr * rr;
  if (a2 <= 0) return ra > rb ? (px, py) => Math.hypot(px - ax, py - ay) - ra : (px, py) => Math.hypot(px - bx, py - by) - rb;
  return (px, py) => {
    const qx = px - ax, qy = py - ay, v = qx * x + qy * y, z = v - l2, ex = qx * l2 - x * v, ey = qy * l2 - y * v, x2 = ex * ex + ey * ey, y2 = v * v * l2, z2 = z * z * l2, k = s * x2;
    if (Math.sign(z) * a2 * z2 > k) return Math.sqrt(x2 + z2) * i - rb;
    if (Math.sign(v) * a2 * y2 < k) return Math.sqrt(x2 + y2) * i - ra;
    return (Math.sqrt(x2 * a2 * i) + v * rr) * i - ra;
  };
};
const soft = (a, b, k) => { const h = Math.max(k - Math.abs(a - b), 0) / k; return Math.min(a, b) - h * h * k / 4; };
const less = (a, b, k) => -soft(-a, -b, k);
const any = list => (x, y) => { let m = 1e9; for (const f of list) { const d = f(x, y); if (d < m) m = d; } return m; };
// Far from a limb its exact distance doesn't matter, so only a circle round it is measured there.
const within = (pts, r, f) => { const n = pts.length, cx = pts.reduce((s, p) => s + p[0], 0) / n, cy = pts.reduce((s, p) => s + p[1], 0) / n, R = Math.max(...pts.map(p => Math.hypot(p[0] - cx, p[1] - cy))) + r; return (x, y) => { const h = Math.hypot(x - cx, y - cy) - R; return h > 10 ? h : f(x, y); }; };
const along = (p, a, d) => [p[0] + Math.cos(a) * d, p[1] + Math.sin(a) * d];

/// Distance to the whole dog in pose `s`, and where its eye is.
export function flesh(s) {
  const still = s.rest ?? 0, m = (run, logo) => run + (logo - run) * still, { haunch: h, loin: l, chest: c, skull: q } = s, spine = [], R = [m(11.6, 10), m(11.2, 11.4), m(13.4, 11)];
  // The back is one curve through haunch, loin and chest.
  const at = k => { const a = (1 - k) * (1 - 2 * k), b = 4 * k * (1 - k), d = k * (2 * k - 1); return [0, 1].map(i => h[i] * a + l[i] * b + c[i] * d); }, thick = k => k < .5 ? R[0] + (R[1] - R[0]) * 2 * k : R[1] + (R[2] - R[1]) * (2 * k - 1);
  for (let i = 0; i < 14; i++) spine.push(bone(at(i / 14), thick(i / 14), at((i + 1) / 14), thick((i + 1) / 14)));
  const nose = rad(s.nose), muzzle = along(q, nose, 19.7), turn = p => { const a = nose - rad(-6), C = Math.cos(a), S = Math.sin(a); return [q[0] + p[0] * C - p[1] * S, q[1] + p[0] * S + p[1] * C]; };
  const earAt = Math.PI + rad(s.ear), base = turn([-4, -1.500]), lobe = along(base, earAt, m(28.5, 32)), [root, tip1, tip2] = s.tail;
  const trunk = within([h, l, c], 14, any(spine)), neck = bone(along(c, 0, 1), m(11, 10), q, 8.6), head = bone(q, 10.8, muzzle, 6.4), ear = bone(base, 3.6, lobe, m(11, 11.8)), tail = any(Array.from({ length: 8 }, (_, n) => { const q = k => [0, 1].map(i => root[i] * (1 - k) ** 2 + 2 * tip1[i] * k * (1 - k) + tip2[i] * k * k), w = k => m(5.4, 5.4) + (m(2.7, 2.5) - m(5.4, 5.4)) * k; return bone(q(n / 8), w(n / 8), q((n + 1) / 8), w((n + 1) / 8)); }));
  // A leg is one tapering curve from the body to the paw, bent at its two joints, so no joint shows as a knuckle.
  const legOf = ([a0, b0, d], from, r, toe) => {
    const out = (p, u, v) => [0, 1].map(i => p[i] + (p[i] - (u[i] + v[i]) / 2) * .3 * (1 - still)), a = out(a0, from, b0), b = out(b0, a0, d), half = [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2], parts = [], N = 4;
    const quad = (p, c, q, k) => [0, 1].map(i => p[i] * (1 - k) ** 2 + 2 * c[i] * k * (1 - k) + q[i] * k * k), wide = k => { const u = k * 3, i = Math.min(2, u | 0), f = u - i; return r[i] + (r[i + 1] - r[i]) * f; };
    const at = m => m <= N ? quad(from, a, half, m / N) : quad(half, b, d, m / N - 1), line = Array.from({ length: 2 * N + 1 }, (_, n) => at(n));
    for (let n = 0; n < 2 * N; n++) parts.push(bone(line[n], wide(n / 2 / N), line[n + 1], wide((n + 1) / 2 / N)));
    // The paw is a little fuller than the leg above it.
    const shin = any(parts), foot = bone(d, r[3], along(d, toe, m(2.4, 0)), r[3]), full = 4.4 * (1 - still) + .01; return Object.assign(within(line, r[0] + 2, (x, y) => soft(shin(x, y), foot(x, y), full)), { line });
  };
  // A paw lies flat on the ground and trails when it's lifted.
  const toe = (p, back) => { const up = Math.min(1, Math.max(0, (SOLE - p[1]) / 9)); return up * rad(back); };
  const front = [m(8.4, 7), m(6.4, 5.4), m(4.6, 5), m(PAW - 1.1, 5)], hind = [m(10.4, 8), m(7.4, 4.8), m(4.8, 4.6), m(PAW - 1.1, 4.6)];
  const legs = [legOf(s.fa, along(c, .6, 3), front, toe(s.fa[2], 50)), legOf(s.fb, along(c, .6, 3), front, toe(s.fb[2], 50)), legOf(s.ha, h, hind, toe(s.ha[2], 70)), legOf(s.hb, h, hind, toe(s.hb[2], 70))];
  // The gap opens as the far paw comes out from behind the near leg; before that the two are one leg.
  // Folded under the chest, both front paws stay one shape: a gap there would leave a loose crumb.
  const crossed = (near, far) => Math.max(...far.line.slice(2, -1).map(p => trunk(...p) < 1.5 ? 0 : Math.min(1, Math.max(0, (2.2 - near(...p)) / 2.5))));
  const shows = (near, far, p, from) => { const k = Math.min(1, Math.max(0, (near(...p) - from) / 4)) * (1 - crossed(near, far)); return GAP * Math.max(0, 1 - still * 3) * k * k * (3 - 2 * k); };
  const eye = turn([4.8, -2.6]), unit = v => Math.min(1, Math.max(0, v)), tucked = unit((SOLE - s.fb[2][1]) / 2) * unit((c[0] - s.fb[2][0] + 4) / 5), gaps = [shows(legs[0], legs[1], s.fb[2], 2 + 14 * tucked), shows(legs[2], legs[3], s.hb[2], 2)];
  return { eye, d(x, y) {
    const e = ear(x, y); let b = soft(trunk(x, y), neck(x, y), 9); b = soft(b, tail(x, y), 7);
    // The ear flies free of the neck, by the same gap it has in the logo.
    b = less(b, 2.8 - e, 3 + 5 * unit((Math.hypot(x - base[0], y - base[1]) - 6) / 14));
    const hd = head(x, y); let all = Math.min(b, soft(b, hd, 6), soft(hd, e, 4));
    // Where a near leg crosses a far one, a thin gap keeps them apart. It closes at the body, like the slit in the logo.
    const free = 2.8 - e, off = Math.min(1, Math.max(0, (b - .5) / 3));
    for (let i = 0; i < 2; i++) { const near = legs[2 * i](x, y), far = legs[2 * i + 1](x, y), gap = gaps[i] * off; all = Math.min(all, Math.max(soft(b, near, 5), free), less(Math.max(soft(b, far, 5), free), gap - near, 6 * gap / GAP + .01)); if (!gaps[i]) all = Math.min(all, Math.max(free, soft(soft(b, near, 5), soft(b, far, 5), 3))); }
    return all;
  } };
}

// The outline of a distance field: walk the cells its zero crosses. Big blocks far from the edge are skipped.
export function contour(d, [x0, y0, w, h], step = .8) {
  const B = 5, nx = Math.ceil(w / step / B) * B, ny = Math.ceil(h / step / B) * B, V = new Float32Array((nx + 1) * (ny + 1)).fill(99), known = new Uint8Array(V.length), id = (i, j) => j * (nx + 1) + i, reach = B * step * .72 + 3.500;
  for (let j = 0; j < ny; j += B) for (let i = 0; i < nx; i += B) {
    const v = d(x0 + (i + B / 2) * step, y0 + (j + B / 2) * step); if (Math.abs(v) > reach) { for (let q = 0; q <= B; q++) for (let p = 0; p <= B; p++) if (V[id(i + p, j + q)] === 99) V[id(i + p, j + q)] = v; continue; }
    for (let q = 0; q <= B; q++) for (let p = 0; p <= B; p++) { const n = id(i + p, j + q); if (!known[n]) { known[n] = 1; V[n] = d(x0 + (i + p) * step, y0 + (j + q) * step); } }
  }
  const next = new Map(), spot = new Map(), cut = (i, j, k) => { const [a, b] = k ? [id(i, j), id(i, j + 1)] : [id(i, j), id(i + 1, j)], key = a * 2 + k; if (!spot.has(key)) { const t = V[a] / (V[a] - V[b]); spot.set(key, k ? [x0 + i * step, y0 + (j + t) * step] : [x0 + (i + t) * step, y0 + j * step]); } return key; };
  for (let j = 0; j < ny; j++) for (let i = 0; i < nx; i++) {
    const a = V[id(i, j)] < 0, b = V[id(i + 1, j)] < 0, c = V[id(i + 1, j + 1)] < 0, e = V[id(i, j + 1)] < 0; if (a === b && b === c && c === e) continue;
    const top = () => cut(i, j, 0), right = () => cut(i + 1, j, 1), low = () => cut(i, j + 1, 0), left = () => cut(i, j, 1), go = (p, q) => next.set(p, q);
    // Always with the dog on the right hand, so it fills whole and holes stay holes.
    const from = [], to = []; if (a !== b) (a ? to : from).push(top()); if (b !== c) (b ? to : from).push(right()); if (c !== e) (c ? to : from).push(low()); if (e !== a) (e ? to : from).push(left());
    if (from.length === 1) go(to[0], from[0]); else if (a) { go(top(), left()); go(low(), right()); } else { go(right(), top()); go(left(), low()); }
  }
  let path = ""; const f = v => v.toFixed(2);
  while (next.size) {
    const loop = []; let k = next.keys().next().value, area = 0, round = 0;
    while (next.has(k)) { const q = next.get(k); loop.push(spot.get(k)); next.delete(k); k = q; }
    loop.forEach((p, i) => { const o = loop[(i + 1) % loop.length]; area += (p[0] * o[1] - o[0] * p[1]) / 2; round += Math.hypot(o[0] - p[0], o[1] - p[1]); });
    if (Math.abs(area) < 5 || 2 * Math.abs(area) / round < 1.5) continue;
    // Two passes of averaging, then curves through the midpoints, so no straight step of the grid shows at any size.
    let line = loop; for (let n = 0; n < 2; n++) line = line.map((p, i) => { const a = line.at(i - 1), b = line[(i + 1) % line.length]; return [(a[0] + 2 * p[0] + b[0]) / 4, (a[1] + 2 * p[1] + b[1]) / 4]; });
    const mid = i => { const a = line[i], b = line[(i + 1) % line.length]; return `${f((a[0] + b[0]) / 2)} ${f((a[1] + b[1]) / 2)}`; };
    path += `M${mid(line.length - 1)}` + line.map((p, i) => `Q${f(p[0])} ${f(p[1])} ${mid(i)}`).join("") + "Z";
  }
  return path;
}
// Any drawn outline as a distance field, so the run can melt into it exactly.
const EDGE = 9;
function field(d, [x0, y0, w, h], step = 1) {
  const pts = []; let at = [0, 0];
  for (const [, c, a] of d.matchAll(/([MLAZ])([^MLAZ]*)/g)) {
    const v = (a.match(/-?[\d.]+/g) || []).map(Number); if (c === "Z") continue;
    const to = v.slice(-2);
    if (c === "A") {
      const [r, , , big, sweep] = v, dx = to[0] - at[0], dy = to[1] - at[1], l = Math.hypot(dx, dy), q = Math.sqrt(Math.max(0, r * r - l * l / 4)) * (big === sweep ? -1 : 1), cx = (at[0] + to[0]) / 2 - dy / l * q, cy = (at[1] + to[1]) / 2 + dx / l * q;
      const from = Math.atan2(at[1] - cy, at[0] - cx); let turn = Math.atan2(to[1] - cy, to[0] - cx) - from; if (sweep && turn < 0) turn += 2 * Math.PI; if (!sweep && turn > 0) turn -= 2 * Math.PI;
      const n = Math.max(2, Math.ceil(Math.abs(turn) * r / 1.2)); for (let i = 1; i < n; i++) pts.push([cx + Math.cos(from + turn * i / n) * r, cy + Math.sin(from + turn * i / n) * r]);
    }
    pts.push(to); at = to;
  }
  const nx = Math.ceil(w / step), ny = Math.ceil(h / step), V = new Float32Array((nx + 1) * (ny + 1)), B = 8, wideB = B * step * Math.SQRT2;
  const segs = pts.map((b, i) => { const a = pts[i ? i - 1 : pts.length - 1], x = b[0] - a[0], y = b[1] - a[1]; return [a[0], a[1], x, y, x * x + y * y || 1]; });
  const far = ([ax, ay, ex, ey, l], x, y) => { const t = Math.max(0, Math.min(1, ((x - ax) * ex + (y - ay) * ey) / l)); return Math.hypot(x - ax - ex * t, y - ay - ey * t); };
  const inside = (x, y) => { let k = false; for (const [ax, ay, ex, ey] of segs) if (ay > y !== ay + ey > y && x < ex * (y - ay) / ey + ax) k = !k; return k; };
  for (let j = 0; j <= ny; j += B) for (let i = 0; i <= nx; i += B) {
    const cx = x0 + (i + B / 2) * step, cy = y0 + (j + B / 2) * step, all = segs.map(s => far(s, cx, cy)), m = Math.min(...all), edge = m < wideB, sign = inside(cx, cy) ? -1 : 1, close = m > EDGE + wideB ? null : segs.filter((_, q) => all[q] <= m + wideB);
    for (let q = j; q < Math.min(j + B, ny + 1); q++) for (let p = i; p < Math.min(i + B, nx + 1); p++) {
      let v = EDGE; if (close) { const x = x0 + p * step, y = y0 + q * step; for (const s of close) v = Math.min(v, far(s, x, y)); V[q * (nx + 1) + p] = v * (edge ? inside(x, y) ? -1 : 1 : sign); } else V[q * (nx + 1) + p] = v * sign;
    }
  }
  return (x, y) => { const u = Math.max(0, Math.min(nx - 1e-3, (x - x0) / step)), v = Math.max(0, Math.min(ny - 1e-3, (y - y0) / step)), i = u | 0, j = v | 0, a = u - i, b = v - j, k = j * (nx + 1) + i; return (V[k] * (1 - a) + V[k + 1] * a) * (1 - b) + (V[k + nx + 1] * (1 - a) + V[k + nx + 2] * a) * b; };
}
const hole = ([x, y], r) => `M${(x - r).toFixed(2)} ${y.toFixed(2)}a${r} ${r} 0 1 0 ${2 * r} 0a${r} ${r} 0 1 0 ${-2 * r} 0Z`;
export const AREA = [-44, -16, 200, 126];
/// The run, one frame of the stride at a time. Every frame is drawn once and kept, so only the first stride costs anything.
const FRAMES = 96, kept = {};
export function gallop(t, long = BACK) { const i = Math.floor((t % 1 + 1) % 1 * FRAMES), k = long + ":" + i; if (!kept[k]) { const { d, eye } = flesh(skeleton(i / FRAMES, long)); kept[k] = contour(d, AREA) + hole(eye, 2.5); } return kept[k]; }
/// The jump out of the run into a resting pose, `up` higher than where that pose rests. at(ms, t, side): the dog that many
/// ms in, for a stride at `t` drawn `side` to the right. body: the resting dog's outline.
const CROUCHING = 130, PUSHING = 110, RISING = 250;
export function jump(body, skel, { up, long = BACK, level = 0 }) {
  const goal = field(body, AREA), down = stand(level ? blend(CROUCH, skel, level * .6) : CROUCH), off = stand(level ? blend(PUSH, skel, level) : PUSH), smooth = p => p * p * (3 - 2 * p), part = (ms, from, len) => Math.min(1, Math.max(0, (ms - from) / len));
  const at = (ms, t, side) => {
    const a = part(ms, 0, CROUCHING), b = part(ms, CROUCHING, PUSHING), c = part(ms, CROUCHING + PUSHING, RISING), out = c * (2 - c);
    // Down, then off the ground faster and faster, then up like anything thrown: slower and slower until it hangs.
    const s = c ? blend(off, skel, out) : stand(b ? blend(down, off, b * b) : blend(shift(skeleton(t, long), side, 0), down, smooth(a)));
    const { d, eye } = flesh(s), m = smooth(part(c, .45, .55));
    return { y: -up * out, d: contour(m ? (x, y) => Math.max(-EDGE, Math.min(EDGE, d(x, y))) * (1 - m) + goal(x, y) * m : d, AREA, 1) + hole(eye, 2.5) };
  };
  return Object.assign(at, { ms: CROUCHING + PUSHING + RISING });
}
/// The skeleton inside the logo pulled out flat, as it lies in the call panel. x, y: how far the head has gone.
export const flat = ({ x, y }) => { const go = ([a, b]) => [a + x, b + y]; return { ...LOGO, haunch: [32, 77], loin: [48 + x / 2, 80], chest: go([66, 42]), skull: go(LOGO.skull), ear: 16, fa: [go([74, 45]), go([82, 49]), go([91, 52.500])], fb: [go([74, 45]), go([82, 49]), go([91, 52.500])] }; };
