// Block letters cut from solid cells, so any cell can be any size and the letter stretches with it.
// h: a slit across [y, from, to]; v: a slit down [x, from, to]; b: a bite [x0, y0, x1, y1]. -1 and 2 run off the edge. r: the soft corners.
const CUT = {
  w: { r: "bl br", v: [[.345, -1, .6], [.655, -1, .6]] },
  a: { r: "tl tr bl", h: [[.31, -1, .62], [.665, .32, .66]] },
  f: { r: "tl", h: [[.31, .52, 2]], b: [[.64, .57, 2, 2]] },
  l: { r: "bl", b: [[.6, -1, 2, .68]] },
  e: { r: "tl tr bl", h: [[.345, .33, .68], [.665, .42, 2]] },
  i: { r: "", h: [[.25, -1, 2]] },
  m: { r: "tl tr", v: [[.345, .4, 2], [.655, .4, 2]] },
  t: { r: "bl", b: [[-1, -1, .18, .24], [.66, -1, 2, .24], [.66, .5, 2, .74]] },
  r: { r: "tl tr", b: [[.62, .5, 2, 2]], v: [] },
};
const f2 = v => +v.toFixed(2);
export function letter(c, x, y, w, h, s, ink, bg) {
  const L = CUT[c], soft = Math.min(w, h) * .3, sharp = Math.min(s * .35, 8), R = k => L.r.includes(k) ? soft : sharp, [a, b, d, e] = [R("tl"), R("tr"), R("br"), R("bl")];
  let o = `<path fill="${ink}" d="M${f2(x + a)} ${f2(y)}H${f2(x + w - b)}Q${f2(x + w)} ${f2(y)} ${f2(x + w)} ${f2(y + b)}V${f2(y + h - d)}Q${f2(x + w)} ${f2(y + h)} ${f2(x + w - d)} ${f2(y + h)}H${f2(x + e)}Q${f2(x)} ${f2(y + h)} ${f2(x)} ${f2(y + h - e)}V${f2(y + a)}Q${f2(x)} ${f2(y)} ${f2(x + a)} ${f2(y)}Z"/>`;
  const at = (v, len) => v === -1 ? -s : v === 2 ? len + s : v * len, box = (x0, y0, x1, y1, r) => { o += `<rect fill="${bg}" x="${f2(x + x0)}" y="${f2(y + y0)}" width="${f2(Math.max(0, x1 - x0))}" height="${f2(Math.max(0, y1 - y0))}" rx="${f2(r)}"/>`; };
  const t = Math.min(s, h * .16), u = Math.min(s, w * .16);
  for (const [p, m, n] of L.h || []) box(at(m, w), p * h - t / 2, at(n, w), p * h + t / 2, m > 0 && n < 1 ? t / 2 : t * .35);
  for (const [p, m, n] of L.v || []) box(p * w - u / 2, at(m, h), p * w + u / 2, at(n, h), u * .35);
  for (const [m, n, p, q] of L.b || []) box(at(m, w), at(n, h), at(p, w), at(q, h), sharp);
  return o;
}
const spans = (parts, len, s) => { const sum = parts.reduce((a, b) => a + b, 0), room = len - s * (parts.length - 1); let at = 0; return parts.map(p => { const v = [at, room * p / sum]; at += v[1] + s; return v; }); };
export function grid(rows, W, H, s, ink, bg, { cols, lines, pad = 0 } = {}) {
  const y = spans(lines || rows.map(() => 1), H - pad * 2, s);
  return rows.map((row, j) => { const x = spans(cols ? cols.slice(0, row.length) : [...row].map(() => 1), W - pad * 2, s); return [...row].map((c, i) => letter(c, pad + x[i][0], pad + y[j][0], x[i][1], y[j][1], s, ink, bg)).join(""); }).join("");
}
export const six = (ink, bg, { lone = false } = {}) => `<svg viewBox="0 0 100 100">${lone ? "" : `<rect x="-5" y="-5" width="110" height="110" fill="${bg}"/>`}<g transform="translate(${lone ? 2 : 13} ${lone ? 8 : 15})">${lone ? grid(["waf", "fle"], 96, 84, 5, ink, bg, { cols: [1.12, 1, .92] }) : grid(["waf", "fle"], 74, 70, 4.4, ink, bg, { cols: [1.12, 1, .92] })}</g></svg>`;
export const wordmark = (ink, bg, h = 100) => { const w = [1.3, 1, .86, .86, .66, 1], s = 7; let x = 0; return `<svg class="blockword" viewBox="0 0 ${w.reduce((a, b) => a + b * 82 + s, -s)} 100" height="${h}" role="img" aria-label="waffle">${[..."waffle"].map((c, i) => { const o = letter(c, x, 0, w[i] * 82, 100, s, ink, bg); x += w[i] * 82 + s; return o; }).join("")}</svg>`; };
// A server with no picture shows its first word, set the way the logo is.
export const named = (word, ink, bg) => { const n = Math.ceil(word.length / 2); return `<svg viewBox="0 0 44 44"><rect width="44" height="44" fill="${bg}"/><g transform="translate(6 7)">${grid([word.slice(0, n), word.slice(n)], 32, 30, 2.6, ink, bg)}</g></svg>`; };
export function mountLetters(el, { ink, bg, still, pad = 0 }) {
  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg"); svg.setAttribute("class", "letters"); el.prepend(svg);
  const now = [1, 1, 1, 1, 1], goal = [1.12, 1, .92, 1, 1], v = [0, 0, 0, 0, 0], rest = [...goal]; let raf, last = performance.now(), W = 0, H = 0, dirty = true;
  const s = () => Math.max(8, Math.min(W, H) * .034), draw = () => { svg.innerHTML = grid(["waf", "fle"], W, H, s(), ink, bg, { cols: now.slice(0, 3), lines: now.slice(3), pad: s() * pad }); };
  const size = () => { W = el.clientWidth; H = el.clientHeight; if (!W || !H) return; svg.setAttribute("viewBox", `0 0 ${W} ${H}`); dirty = true; };
  const tick = t => { const dt = Math.min(.033, (t - last) / 1000); last = t; let go = dirty; goal.forEach((g, i) => { if (still) { if (now[i] !== g) go = true; now[i] = g; return; } v[i] += ((g - now[i]) * 150 - v[i] * 15) * dt; now[i] = Math.max(.25, now[i] + v[i] * dt); if (Math.abs(v[i]) > .002 || Math.abs(g - now[i]) > .002) go = true; }); if (go && W) { draw(); dirty = false; } raf = requestAnimationFrame(tick); };
  const lean = (i, j) => { for (let k = 0; k < 3; k++) goal[k] = i < 0 ? rest[k] : k === i ? 2.3 : .72; for (let k = 0; k < 2; k++) goal[3 + k] = j < 0 ? rest[3 + k] : k === j ? 1.45 : .72; };
  svg.onpointermove = e => { const b = svg.getBoundingClientRect(), n = spans(now.slice(0, 3), b.width, 0), x = e.clientX - b.left, y = (e.clientY - b.top) / b.height; lean(n.findIndex(([a, w]) => x < a + w), y < now[3] / (now[3] + now[4]) ? 0 : 1); };
  svg.onpointerleave = () => lean(-1, -1);
  const ro = new ResizeObserver(size); ro.observe(el); size(); raf = requestAnimationFrame(tick);
  return { focus(i) { [0, 1, 2].forEach(k => rest[k] = i < 0 ? [1.12, 1, .92][k] : k === i ? 2.1 : .8); lean(-1, -1); }, stop() { cancelAnimationFrame(raf); ro.disconnect(); svg.remove(); } };
}
