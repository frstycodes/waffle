import { outline } from "./dogs.js";
import { STEP } from "./path.js";

// One dog, as long as the page. Its rear and its front are Waffle's own outline; the body between them is drawn along
// the path, and bends like a string when something touches it. It lives on one canvas a little taller than the window,
// placed on the page itself, so it scrolls with the words it runs between.
const REACH = 300, FLAT = { x: REACH, y: 32, bend: .01, low: 1 }, REAR = 100, FRONT = 320;
export const NOSE = REACH + 92 - FRONT, THICK = 27.9, FEET = 25;
const BACK = [73, 11.6], NECK = [71.95, 13.95], SPEED = 900, HOLD = 70, DRAG = 4.2, STIFF = 34, MOST = 44, GAP = .13;
const clamp = (v, a, b) => Math.max(a, Math.min(b, v)), mix = (a, b, t) => a + (b - a) * t, ease = t => t * t * (3 - 2 * t);

export function dog(canvas) {
  const g = canvas.getContext("2d");
  const s = { u: 1, head: 0, tail: 0, way: 1, wag: 0, wagV: 0, ear: 0, earV: 0, nod: 0, look: 0, walked: 0, blink: 0, hide: false };
  let W = 0, H = 0, Y = 0, page = 0, p = null, grown = null, d = [], v = [], bands = [], says = [], cross = null, close = null, lively = 0;

  const at = l => { const i = clamp(l / STEP, 0, p.n - 1.001), k = i | 0, t = i - k; return { k, t, x: mix(p.xs[k], p.xs[k + 1], t), y: mix(p.ys[k], p.ys[k + 1], t), a: p.turn[k] + turnBy(p.turn[k], p.turn[k + 1]) * t }; };
  const turnBy = (a, b) => { const q = b - a; return q - Math.round(q / (Math.PI * 2)) * Math.PI * 2; };
  // How big one unit is at length l. It starts far off, so it starts small.
  const unit = l => s.u * (grown ? grown[clamp(Math.round(l / STEP), 0, p.n - 1)] : 1);
  // The string holds still where the body meets the rear and the head.
  const free = l => ease(clamp((l - s.tail) / (44 * s.u), 0, 1)) * ease(clamp((s.head - l) / (44 * s.u), 0, 1));
  const point = l => { const q = at(l), b = mix(d[q.k], d[q.k + 1], q.t) * free(l); return { x: q.x - Math.sin(q.a) * b, y: q.y + Math.cos(q.a) * b, a: q.a }; };
  const fat = l => { let h = mix(BACK[1], NECK[1], clamp((l - s.tail) / (190 * s.u), 0, 1)) * unit(l); for (const w of says) if (w.fat && s.head > w.l + w.w / 2) { const q = (l - w.l) / (w.w * .62); if (q > -1.6 && q < 1.6) h *= 1 + w.fat * Math.exp(-(q ** 4)); } return h; };

  /// Fills the body from a to b, `more` px wider on both sides.
  const strip = (a, b, more = 0) => {
    const up = [], down = [], put = l => { const q = point(l), h = fat(l) + more, x = Math.sin(q.a) * h, y = Math.cos(q.a) * h; up.push([q.x + x, q.y - y]); down.push([q.x - x, q.y + y]); };
    put(a); for (let i = Math.floor(a / STEP) + 1; i * STEP < b; i++) put(i * STEP); put(b);
    g.beginPath(); g.moveTo(...up[0]); for (let i = 1; i < up.length; i++) g.lineTo(...up[i]); for (let i = down.length; i--;) g.lineTo(...down[i]); g.closePath(); g.fill();
  };
  const piece = (l, [mid], x0, flip, shape, side, apart) => {
    const q = point(l); g.save(); g.translate(q.x, q.y); g.rotate(q.a); g.scale(unit(l), unit(l) * flip); g.translate(-x0, -mid);
    g.beginPath(); side > 0 ? g.rect(x0 - .8, -90, 300, 320) : g.rect(x0 - 160, -90, 160.800, 320); g.clip(); const whole = new Path2D(shape);
    // Passing close under its own body, a gap keeps the head from melting into it.
    if (apart) { g.save(); g.beginPath(); g.rect(x0 + 6, -90, 300, 320); g.clip(); g.globalCompositeOperation = "destination-out"; g.lineJoin = "round"; g.lineWidth = 7.5; g.stroke(whole); g.restore(); } g.fill(whole, "evenodd"); g.restore();
  };
  const write = (w, ink) => {
    if (s.head < w.l + w.w / 2 + 6 * s.u) return;
    g.font = `${w.size}px "Bagel Fat One", Figtree, sans-serif`; g.textAlign = "center"; g.fillStyle = ink;
    const back = Math.cos(at(w.l).a) < 0 ? -1 : 1; let l = w.l - back * w.w / 2;
    for (const [i, ch] of w.glyphs.entries()) { const q = point(l + back * w.wide[i] / 2); l += back * w.wide[i]; if (q.y < Y - 80 || q.y > Y + H + 80) continue; g.save(); g.translate(q.x, q.y); g.rotate(back < 0 ? q.a + Math.PI : q.a); g.fillText(ch, 0, w.size * .335); g.restore(); }
  };
  /// The stretches of body on the canvas now, as [from, to] in length.
  const shown = () => { const out = [], pad = 60 * s.u; let from = null; const a = Math.max(0, Math.ceil(s.tail / STEP)), b = Math.min(p.n - 1, Math.floor(s.head / STEP)); for (let i = a; i <= b; i++) { const y = p.ys[i], on = y > Y - pad && y < Y + H + pad && p.xs[i] > -pad && p.xs[i] < W + pad; if (on && from === null) from = i === a ? s.tail : i * STEP; if (from !== null && (!on || i === b)) { out.push([from, i === b ? s.head : i * STEP]); from = null; } } return out; };
  const body = parts => {
    if (!parts.length || s.hide) return;
    for (const [a, b] of parts) if (b > a) strip(a, b);
    // Where it crosses itself, a gap shows which part is in front.
    if (cross && s.head > cross[0]) for (const [a, b] of parts) if (a < cross[1] && b > cross[0]) { const x = Math.max(a, cross[0]), y = Math.min(b, cross[1]); if (y - x < 4) continue; g.save(); g.globalCompositeOperation = "destination-out"; strip(x + 2, y - (y < cross[1] ? 0 : 2), THICK * s.u * GAP); g.restore(); strip(x, y); }
    const t = at(s.tail), h = at(s.head), step = Math.sin(s.walked / (26 * s.u));
    if (t.y > Y - 200 && t.y < Y + H + 200) piece(s.tail, BACK, REAR, 1, outline({ ...FLAT, tail: s.wag, hind: step * 10 }), -1);
    if (h.y > Y - 300 && h.y < Y + H + 300) piece(s.head, NECK, FRONT, Math.abs(s.way) < .2 ? .2 * (Math.sign(s.way) || 1) : s.way, outline({ ...FLAT, ear: s.ear, paw: step * 10, nod: step * 1.5 + s.nod, blink: s.blink }), 1, close && s.head > close[0] && s.head < close[1]);
  };

  const self = {
    s, at, point, unit, get path() { return p; },
    /// Measures the page again. bands: [{ from, to, dog, on, flood }]; says: [{ l, text, fat }]; cross: the stretch in front.
    fit(next) {
      ({ path: p, bands, cross, grown, close } = next); s.u = next.u; W = next.W; page = next.page; H = Math.min(page, Math.round(next.H * 1.5));
      const k = Math.min(2, devicePixelRatio || 1); canvas.width = Math.round(W * k); canvas.height = Math.round(H * k); canvas.style.width = W + "px"; canvas.style.height = H + "px"; canvas.k = k;
      if (d.length !== p.n) { d = new Float32Array(p.n); v = new Float32Array(p.n); }
      says = next.says.map(w => { const size = w.size ?? 13.5 * s.u; g.font = `${size}px "Bagel Fat One", Figtree, sans-serif`; const glyphs = [...w.text], wide = glyphs.map((c, i) => g.measureText(c + (glyphs[i + 1] ?? "")).width - (glyphs[i + 1] ? g.measureText(glyphs[i + 1]).width : 0)); return { ...w, size, glyphs, wide, w: wide.reduce((a, b) => a + b, 0) }; });
    },
    paint(scroll, view, more) {
      Y = Math.round(clamp(scroll - (H - view) / 2, 0, page - H)); canvas.style.transform = `translateY(${Y}px)`;
      const k = canvas.k; g.setTransform(1, 0, 0, 1, 0, 0); g.clearRect(0, 0, canvas.width, canvas.height); g.setTransform(k, 0, 0, k, 0, -Y * k);
      const parts = shown();
      for (const b of bands) {
        if (b.to < Y || b.from > Y + H) continue;
        const coat = (ink, on) => { g.fillStyle = ink; body(parts); for (const w of says) { const q = at(w.l); if (q.y > b.from - 60 && q.y < b.to + 60) write(w, on); } };
        g.save(); g.beginPath(); g.rect(0, b.from, W, b.to - b.from); g.clip(); coat(b.dog, b.on);
        if (b.flood) { g.beginPath(); g.arc(b.flood.x, b.flood.y, b.flood.r, 0, 7); g.clip(); g.clearRect(0, b.from, W, b.to - b.from); coat(b.flood.dog, b.flood.on); }
        g.restore();
      }
      more?.(g);
    },
    /// Pushes the body at length l with a speed in px a second, over `wide` px. Positive is towards its right.
    hit(l, speed, wide = 46) { const m = l / STEP, r = wide / STEP * 3; for (let i = Math.max(0, Math.floor(m - r)); i < Math.min(p.n, m + r); i++) v[i] += speed * Math.exp(-(((i - m) * STEP / wide) ** 2)); lively = .001; },
    wag(n = 260) { s.wagV += n; },
    /// The nearest place on the body to a point: how far, and how far along.
    near(x, y, within) {
      let best = null; if (s.hide) return best; const a = Math.max(0, Math.ceil(s.tail / STEP)), b = Math.min(p.n - 1, Math.floor(s.head / STEP));
      for (let i = a; i <= b; i++) { const dx = p.xs[i] - x, dy = p.ys[i] - y; if (Math.abs(dy) > within + MOST || Math.abs(dx) > within + MOST) continue; const q = point(i * STEP), l = Math.hypot(q.x - x, q.y - y); if (l < within && (!best || l < best.far)) best = { far: l, l: i * STEP, x: q.x, y: q.y, a: q.a, thick: fat(i * STEP) }; }
      return best;
    },
    /// Moves everything soft on by dt seconds. True while any of it still moves.
    tick(dt, pull) {
      let busy = 0;
      if (lively) {
        const n = 4, h = Math.min(dt, .033) / n, c = (SPEED / STEP) ** 2, a = Math.max(1, Math.floor(s.tail / STEP)), b = Math.min(p.n - 2, Math.ceil(s.head / STEP));
        for (let k = 0; k < n; k++) {
          // The second half of the pull is stiffness: it takes the ripples out and leaves the long waves.
          let before = v[a - 1]; for (let i = a; i <= b; i++) { const was = v[i]; v[i] += (c * (d[i - 1] + d[i + 1] - 2 * d[i]) + STIFF * (before + v[i + 1] - 2 * was) - HOLD * d[i] - DRAG * was) * h; before = was; }
          for (let i = a; i <= b; i++) d[i] = clamp(d[i] + v[i] * h, -MOST, MOST);
        }
        // A string can hum below what shows for minutes, which would keep the page awake.
        lively += dt; if (lively > 2) { const f = Math.exp(-dt * 6); for (let i = 0; i < d.length; i++) { d[i] *= f; v[i] *= f; } }
        let most = 0; for (let i = a; i <= b; i++) most = Math.max(most, Math.abs(d[i]), Math.abs(v[i]) / 60); busy = most; if (most < .08) { d.fill(0); v.fill(0); lively = 0; }
      }
      const spring = (x, vel, to, k, z) => { s[vel] += ((to - s[x]) * k - s[vel] * z) * dt; s[x] += s[vel] * dt; busy = Math.max(busy, Math.abs(to - s[x]), Math.abs(s[vel]) / 20); };
      spring("wag", "wagV", 0, 340, 9); s.wag = clamp(s.wag, -16, 16); spring("ear", "earV", clamp(pull, -8, 24), 200, 11); s.ear = clamp(s.ear, -8, 26);
      const f = 1 - Math.exp(-dt * 9); s.nod += (s.look - s.nod) * f; busy = Math.max(busy, Math.abs(s.look - s.nod));
      const way = p.up[clamp(Math.round((s.head + 20 * s.u) / STEP), 0, p.n - 1)], by = (way - s.way) * (1 - Math.exp(-dt * 26)); s.way = Math.abs(way - s.way) < .01 ? way : s.way + by; busy = Math.max(busy, Math.abs(way - s.way) * 10);
      return busy > .08;
    },
  };
  return self;
}
