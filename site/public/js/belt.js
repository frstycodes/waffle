// An outline as a belt pulled round circles: arcs joined by the straight lines that touch both, so every join is
// tangent by construction. Circles are [x, y, r] in clockwise order on screen; a negative r is a hollow the belt
// bends into from outside. [x, y, 0] is a sharp corner.
export function belt(circles, { open = false } = {}) {
  const n = circles.length, seg = [];
  for (let i = 0; i < (open ? n - 1 : n); i++) {
    const [ax, ay, ar] = circles[i], [bx, by, br] = circles[(i + 1) % n];
    const dx = bx - ax, dy = by - ay, l = Math.hypot(dx, dy), k = (ar - br) / l;
    if (Math.abs(k) > 1 + 1e-6) throw new Error(`circles ${i} and ${(i + 1) % n} have no common tangent`);
    // The normal points out of the shape, which is to the left of a clockwise walk on a y-down screen.
    const a = Math.atan2(dy, dx) - Math.acos(Math.max(-1, Math.min(1, k))), nx = Math.cos(a), ny = Math.sin(a);
    seg.push([[ax + ar * nx, ay + ar * ny], [bx + br * nx, by + br * ny], a]);
  }
  const f = v => +v.toFixed(3), pt = p => `${f(p[0])} ${f(p[1])}`, turn = 2 * Math.PI;
  let d = `M${pt(seg[0][0])}`;
  for (let i = 0; i < seg.length; i++) {
    d += `L${pt(seg[i][1])}`;
    const j = (i + 1) % n, next = seg[(i + 1) % seg.length];
    if (open && i === seg.length - 1) break;
    const r = circles[j][2];
    if (!r) continue;
    const sweep = r > 0 ? ((next[2] - seg[i][2]) % turn + turn) % turn : ((seg[i][2] - next[2]) % turn + turn) % turn;
    if (sweep > turn - 1e-6 || sweep < 1e-6) continue;
    d += `A${f(Math.abs(r))} ${f(Math.abs(r))} 0 ${sweep > Math.PI ? 1 : 0} ${r > 0 ? 1 : 0} ${pt(next[0])}`;
  }
  return d + (open ? "" : "Z");
}

// The same belt with bowed sides. Between two circles, a number is the radius of the arc that touches both
// (negative bows inwards); leave it out for a straight side.
export function bow(list, opt) {
  const at = list.map((v, i) => i).filter(i => Array.isArray(list[i])), out = [];
  at.forEach((i, n) => {
    const a = list[i], b = list[at[(n + 1) % at.length]], R = list[i + 1];
    out.push(a);
    if (typeof R !== "number") return;
    const da = Math.abs(R - a[2]), db = Math.abs(R - b[2]), dx = b[0] - a[0], dy = b[1] - a[1], l = Math.hypot(dx, dy);
    const t = (da * da - db * db + l * l) / (2 * l), h2 = da * da - t * t;
    if (h2 < 0) throw new Error(`an arc of ${R} can't reach from circle ${n} to the next`);
    const h = Math.sqrt(h2) * Math.sign(R);
    out.push([a[0] + dx / l * t - dy / l * h, a[1] + dy / l * t + dx / l * h, R]);
  });
  return belt(out, opt);
}
