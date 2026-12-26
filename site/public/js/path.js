// The way the dog goes: a line through corners, rounded, cut into even steps so everything along it is found by length.
export const STEP = 10;
const TAU = Math.PI * 2, mix = (a, b, t) => a + (b - a) * t;

/// Corners of a loop-the-loop that starts and ends level with y. It drifts right, so it crosses itself at an angle.
export const loop = (cx, y, r, drift) => Array.from({ length: 49 }, (_, i) => { const a = i / 48 * TAU; return { x: cx + r * Math.sin(a) + drift * (i / 48 - .5), y: y - r * (1 - Math.cos(a)), r: 0, name: i === 0 ? "loop" : i === 48 ? "looped" : i === 24 ? "loop top" : undefined }; });

/// corners: [{ x, y, r, name }]. Returns the points, their angles, which way up the dog is, and the length at each name.
export function path(corners, round) {
  const raw = [], names = {}, put = (x, y, name) => { raw.push([x, y]); if (name) names[name] = raw.length - 1; };
  corners.forEach((c, i) => {
    const a = corners[i - 1], b = corners[i + 1], r = c.r ?? round; if (!a || !b || !r) return put(c.x, c.y, c.name);
    const la = Math.hypot(a.x - c.x, a.y - c.y), lb = Math.hypot(b.x - c.x, b.y - c.y), ua = [(a.x - c.x) / la, (a.y - c.y) / la], ub = [(b.x - c.x) / lb, (b.y - c.y) / lb];
    const turn = Math.acos(Math.max(-1, Math.min(1, -(ua[0] * ub[0] + ua[1] * ub[1])))); if (turn < .01) return put(c.x, c.y, c.name);
    const t = Math.min(r * Math.tan(turn / 2), la / 2, lb / 2), R = t / Math.tan(turn / 2), away = R / Math.cos(turn / 2), k = Math.hypot(ua[0] + ub[0], ua[1] + ub[1]), o = [c.x + (ua[0] + ub[0]) / k * away, c.y + (ua[1] + ub[1]) / k * away];
    const from = Math.atan2(c.y + ua[1] * t - o[1], c.x + ua[0] * t - o[0]); let by = Math.atan2(c.y + ub[1] * t - o[1], c.x + ub[0] * t - o[0]) - from; by -= Math.round(by / TAU) * TAU;
    for (let n = 0; n <= 16; n++) { const q = from + by * n / 16; put(o[0] + R * Math.cos(q), o[1] + R * Math.sin(q), n === 8 ? c.name : undefined); }
  });
  // Even steps.
  const xs = [], ys = [], at = []; let l = 0, next = 0;
  for (let i = 0; i < raw.length; i++) {
    const [x, y] = raw[i], [X, Y] = raw[i + 1] ?? raw[i], d = Math.hypot(X - x, Y - y); at[i] = l;
    while (d && next <= l + d) { const t = (next - l) / d; xs.push(mix(x, X, t)); ys.push(mix(y, Y, t)); next += STEP; }
    l += d;
  }
  // Ease into the bends, the way a real back does: an arc on its own starts too suddenly.
  for (let k = 0; k < 14; k++) for (const v of [xs, ys]) { let was = v[0]; for (let i = 1; i < v.length - 1; i++) { const now = v[i]; v[i] = (was + 2 * now + v[i + 1]) / 4; was = now; } }
  const n = xs.length, turn = new Float32Array(n), up = new Int8Array(n); let way = 1;
  for (let i = 0; i < n; i++) { const a = Math.max(0, i - 1), b = Math.min(n - 1, i + 1); turn[i] = Math.atan2(ys[b] - ys[a], xs[b] - xs[a]); const c = Math.cos(turn[i]); if (Math.abs(c) > .3) way = c > 0 ? 1 : -1; up[i] = way; }
  return { n, xs, ys, turn, up, length: (n - 1) * STEP, at: Object.fromEntries(Object.entries(names).map(([k, i]) => [k, at[i]])) };
}

/// Scroll position to length. keys: [length, scroll], in the order the dog meets them.
export function pace(keys) {
  const k = keys.map(p => [...p]); for (let i = 1; i < k.length; i++) k[i][1] = Math.max(k[i][1], k[i - 1][1] + 1);
  // Nothing may be left to run once the page has stopped scrolling.
  for (let i = k.length - 2; i > 0; i--) k[i][1] = Math.min(k[i][1], k[i + 1][1] - 1);
  return s => { if (s <= k[0][1]) return k[0][0]; for (let i = 1; i < k.length; i++) if (s <= k[i][1]) return mix(k[i - 1][0], k[i][0], (s - k[i - 1][1]) / (k[i][1] - k[i - 1][1])); return k.at(-1)[0]; };
}
