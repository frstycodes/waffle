// Butterflies. Each picks a flower, flutters over to it, sits a while with its wings folding, and picks another. When the
// dog sits still, one of them may pick its nose.
const clamp = (v, a, b) => Math.max(a, Math.min(b, v)), COATS = [["#E9762B", "#FFB45E"], ["#F2A9B8", "#FFF3F0"], ["#5AA7D6", "#BFE4F6"], ["#E8B92F", "#FFF1A6"], ["#F4F2DC", "#FFFFFA"], ["#E9762B", "#FFD08A"]];
export function flutter() {
  let W = 0, H = 0, crest = () => 0, clear = 0, all = [], t = 0;
  // Over the words there's nothing to land on, so they keep to the field and the air above the hill.
  const spot = f => { if (Math.random() < .28) { const x = W * (clear + Math.random() * (.97 - clear)); return [x, crest(x) - (24 + Math.random() * 120), .16, false]; } const d = .06 + Math.random() ** 1.3 * .62, x = W * (.05 + Math.random() * .9); return [x, crest(x) + (H - crest(x)) * d, d, true]; };
  return {
    fit(o) { const moved = o.W !== W; ({ W, H, crest, clear } = o); if (moved) all = COATS.slice(0, W < 700 ? 3 : 6).map(([edge, wing], i) => { const [x, y, d] = spot(); return { edge, wing, x, y, d, vx: 0, vy: 0, to: spot(), sit: i % 2 ? 0 : 1 + Math.random() * 3, p: Math.random() * 9, i }; }); },
    /// nose(): where the dog's nose is while it sits still, or nothing.
    tick(dt, nose) {
      t += dt; const tip = nose?.();
      for (const f of all) {
        if (f.nose && !tip) { f.nose = false; f.sit = 0; f.to = spot(); }
        if (f.sit > 0) { f.sit -= dt; if (f.nose) { f.x = tip[0]; f.y = tip[1]; } if (f.sit <= 0) { f.nose = false; f.to = f.i === 0 && tip && Math.random() < .5 ? [tip[0], tip[1], .16, true, true] : spot(); f.vy = -60; } continue; }
        if (f.to[4]) { if (!tip) f.to = spot(); else { f.to[0] = tip[0]; f.to[1] = tip[1]; } }
        const dx = f.to[0] - f.x, dy = f.to[1] - f.y, far = Math.hypot(dx, dy) || 1, near = clamp(far / 90, 0, 1), k = .5 + f.d, sway = Math.sin(t * 2.1 + f.p) * 60 * near;
        f.vx += ((dx / far) * (34 + 34 * near) * k - (dy / far) * sway - f.vx) * dt * 2.4; f.vy += ((dy / far) * (34 + 34 * near) * k + (Math.sin(t * 5.3 + f.p * 3) * 46 - 8) * near - f.vy) * dt * 2.8; f.x += f.vx * dt; f.y += f.vy * dt; f.d += (f.to[2] - f.d) * dt * .6;
        if (far < 5) { if (f.to[3]) { f.sit = f.to[4] ? 5 + Math.random() * 3 : 2.5 + Math.random() * 5; f.nose = !!f.to[4]; f.vx = f.vy = 0; } else f.to = spot(); }
      }
    },
    /// The nearest one to (x, y) that's on the wing, for a dog to watch.
    near(x, y, within) { let best = null, d = within; for (const f of all) { const q = Math.hypot(f.x - x, f.y - y); if (!f.sit && q < d) { d = q; best = [f.x, f.y]; } } return best; },
    get resting() { return all.some(f => f.nose); },
    paint(g) {
      for (const f of all) {
        const s = (.52 + f.d * 1.25) * (W < 700 ? .85 : 1), open = f.sit > 0 ? .22 + .5 * (.5 + .5 * Math.sin(t * 1.6 + f.p)) : .2 + .8 * Math.abs(Math.sin(t * 13 + f.p));
        g.save(); g.translate(f.x, f.y); g.rotate(f.sit > 0 ? .5 : clamp(f.vx / 90, -.6, .6) + .15);
        for (const n of [-1, 1]) { g.save(); g.scale(s * n * open, s); for (const [ink, by] of [[f.edge, 1], [f.wing, .72]]) { g.fillStyle = ink; g.beginPath(); g.moveTo(0, -1); g.bezierCurveTo(2 * by, -8 * by, 10 * by, -10 * by, 10.5 * by, -5 * by); g.bezierCurveTo(10.8 * by, -1.5 * by, 5 * by, 0, 0, 0); g.bezierCurveTo(5 * by, .4 * by, 8 * by, 3 * by, 6.6 * by, 6 * by); g.bezierCurveTo(5 * by, 8.6 * by, by, 5 * by, 0, 1); g.fill(); } g.restore(); }
        g.fillStyle = "#15321F"; g.beginPath(); g.ellipse(0, 0, .8 * s, 3.8 * s, 0, 0, 7); g.fill(); g.strokeStyle = "#15321F"; g.lineWidth = .5 * s; g.beginPath(); g.moveTo(0, -3 * s); g.lineTo(-1.8 * s, -6.4 * s); g.moveTo(0, -3 * s); g.lineTo(1.8 * s, -6.4 * s); g.stroke(); g.restore();
      }
    },
  };
}
