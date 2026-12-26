import { ball } from "./ball.js";
import { BALL, STATES } from "./numbers.js";

// Memory as tennis balls, one for every 10 MB, dropped into two halves of a court. They're real enough to bat about.
export function count(court, { still, wall: thick, mid: where, tell }) {
  const canvas = court.querySelector("canvas"), g = canvas.getContext("2d"), balls = [], mouse = { x: -999, y: -999, vx: 0 };
  let W = 0, H = 0, r = 10, mid = 0, half = 3, kinds = [], raf = 0, calm = 0, want = null, seen = false, queue = [];
  const wall = b => b.side ? [mid + half + r, W - r - 3] : [r + 3, mid - half - r];
  const fit = () => {
    const w = court.clientWidth, h = court.clientHeight; if (!w || (w === W && h === H)) return;
    const was = r, k = Math.min(2, devicePixelRatio || 1), old = [W, H]; W = w; H = h; mid = Math.round(W * where()); half = Math.max(3, thick() / 2); canvas.width = W * k; canvas.height = H * k; g.setTransform(k, 0, 0, k, 0, 0);
    const most = Math.max(...STATES.map(s => s.discord)) / BALL; r = Math.sqrt((mid - half) * H * .47 / (most * Math.PI)); kinds = [ball(r), ball(r, { ghost: true })];
    for (const b of balls) { b.x = b.px = b.x * W / (old[0] || W); b.y = b.py = H - (old[1] - b.y) * r / was; }
    go();
  };
  const step = () => {
    for (const b of balls) { const vx = (b.x - b.px) * .994, vy = (b.y - b.py) * .994; b.px = b.x; b.py = b.y; b.x += vx; b.y += vy + (b.out ? .5 : .16) * Math.min(1.4, r / 14); }
    for (let n = 0; n < 7; n++) {
      for (let i = 0; i < balls.length; i++) {
        const a = balls[i]; if (a.out) continue;
        for (let j = i + 1; j < balls.length; j++) { const b = balls[j]; if (b.out || a.side !== b.side) continue; const dx = b.x - a.x, dy = b.y - a.y, q = dx * dx + dy * dy; if (q >= 4 * r * r || !q) continue; const l = Math.sqrt(q), m = (2 * r - l) / l * .5; a.x -= dx * m; a.y -= dy * m; b.x += dx * m; b.y += dy * m; }
        const dx = a.x - mouse.x, dy = a.y - mouse.y, l = Math.hypot(dx, dy), reach = r + 34; if (l < reach && l) { a.x += dx / l * (reach - l) * .4; a.y += dy / l * (reach - l) * .4; calm = 0; }
        const [lo, hi] = wall(a); const nudge = calm || a.y > H - r - 6 ? 0 : Math.random() * .5; if (a.x < lo) a.x = lo + nudge; if (a.x > hi) a.x = hi - nudge; if (a.y > H - r - 3) { a.y = H - r - 3; a.px += (a.x - a.px) * .04; }
      }
    }
    let most = 0; for (let i = balls.length; i--;) { const b = balls[i]; b.a += (b.x - b.px) / r; most = Math.max(most, Math.hypot(b.x - b.px, b.y - b.py)); if (b.y > H + 4 * r) balls.splice(i, 1); }
    calm = most < .09 ? calm + 1 : 0;
  };
  const paint = () => { g.clearRect(0, 0, W, H); for (const b of balls) { const k = kinds[b.ghost ? 1 : 0], s = r * 2 + 4; g.save(); g.translate(b.x, b.y); g.rotate(b.a); g.drawImage(k, -s / 2, -s / 2, s, s); g.restore(); } };
  const drop = () => { const b = queue.shift(); if (!b) return; const [lo, hi] = wall(b); b.x = lo + Math.random() * Math.max(1, hi - lo); b.px = b.x - (Math.random() - .5) * 2; b.y = -r - Math.random() * r * 3; b.py = b.y - 5; b.a = Math.random() * 7; balls.push(b); told(b.side); };
  const told = side => tell(side, balls.filter(b => b.side === side && !b.ghost && !b.out).length, !queue.some(b => b.side === side));
  // Two steps to a 60th of a second, however fast the screen is.
  let last = 0, owed = 0, turn = 0;
  const frame = now => { raf = 0; owed = Math.min(8, owed + (now - (last || now - 16)) / 8.33); last = now; for (; owed >= 1; owed--) { if (turn++ % 3 === 0) drop(); step(); } paint(); if (seen && (queue.length || calm < 40)) raf = requestAnimationFrame(frame); else last = 0; };
  const go = () => {
    calm = 0; if (!W) return;
    if (still) { while (queue.length) { drop(); for (let i = 0; i < 6; i++) step(); } for (let i = 0; i < 900; i++) step(); return paint(); }
    if (seen && !raf) raf = requestAnimationFrame(frame);
  };
  const fill = (side, solid, ghost) => {
    queue = queue.filter(b => b.side !== side);
    for (const [kind, n] of [[false, solid], [true, ghost]]) { const have = balls.filter(b => b.side === side && b.ghost === kind && !b.out), extra = have.length - n; if (extra > 0) have.sort((a, b) => a.y - b.y).slice(-extra).forEach(b => { b.out = true; b.py = b.y - 2; }); for (let i = 0; i < -extra; i++) queue.push({ side, ghost: kind }); }
    told(side);
  };
  new ResizeObserver(fit).observe(court);
  new IntersectionObserver(([e]) => { seen = e.isIntersecting; if (seen) { fit(); if (want) { show(want); want = null; } go(); } }, { threshold: .25 }).observe(court);
  court.addEventListener("pointermove", e => { const b = court.getBoundingClientRect(); mouse.x = e.clientX - b.left; mouse.y = e.clientY - b.top; if (e.pointerType === "mouse" && !still) go(); });
  court.addEventListener("pointerleave", () => { mouse.x = -999; });
  const show = s => { const n = v => Math.max(1, Math.round(v / BALL)), [lo, hi] = s.waffle.map(n); fill(1, lo, hi - lo); fill(0, n(s.discord), 0); queue.sort(() => Math.random() - .5).sort((a, b) => b.side - a.side); go(); };
  return { show(s) { if (seen) show(s); else want = s; } };
}
