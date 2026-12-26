// A tennis ball: felt drawn fibre by fibre, and the two curves of its seam.
const seam = r => { const p = new Path2D(); p.arc(-r * 1.28, 0, r * 1.02, -.92, .92); p.moveTo(r * 1.28 + Math.cos(Math.PI - .92) * r * 1.02, Math.sin(Math.PI - .92) * r * 1.02); p.arc(r * 1.28, 0, r * 1.02, Math.PI - .92, Math.PI + .92); return p; };
export function ball(r, { felt = "#DDEB3C", dark = "#B4C41A", light = "#F4FA9A", line = "#FBFDF0", ghost } = {}) {
  const c = document.createElement("canvas"), k = Math.min(2, devicePixelRatio || 1), g = c.getContext("2d"), size = Math.ceil(r * 2 + 4);
  c.width = c.height = size * k; g.scale(k, k); g.translate(size / 2, size / 2); g.lineCap = "round";
  if (ghost) { g.strokeStyle = felt; g.lineWidth = Math.max(1.5, r * .09); g.setLineDash([r * .34, r * .3]); g.beginPath(); g.arc(0, 0, r - g.lineWidth, 0, 7); g.stroke(); return c; }
  g.beginPath(); g.arc(0, 0, r, 0, 7); g.clip(); g.fillStyle = felt; g.fillRect(-r, -r, 2 * r, 2 * r);
  for (let i = 0; i < r * r * .8; i++) { const a = Math.random() * 7, q = Math.sqrt(Math.random()) * r, x = Math.cos(a) * q, y = Math.sin(a) * q, b = Math.random() * 7, l = r * .1; g.strokeStyle = i % 2 ? dark : light; g.globalAlpha = .28; g.lineWidth = .8; g.beginPath(); g.moveTo(x, y); g.lineTo(x + Math.cos(b) * l, y + Math.sin(b) * l); g.stroke(); }
  g.globalAlpha = 1; g.strokeStyle = line; g.lineWidth = Math.max(1.6, r * .17); g.stroke(seam(r));
  return c;
}
/// The same felt as a see-through tile for a whole section.
export function felt(dark, light, size = 300) {
  const c = document.createElement("canvas"), g = c.getContext("2d"); c.width = c.height = size * 2; g.scale(2, 2); g.lineCap = "round"; g.lineWidth = .7;
  for (let i = 0; i < 5600; i++) {
    const x = Math.random() * size, y = Math.random() * size, a = Math.random() * 7, l = 2 + Math.random() * 3.5, bend = (Math.random() - .5) * 1.6; g.strokeStyle = i % 2 ? dark : light; g.globalAlpha = .1 + Math.random() * .14;
    for (const ox of [0, x > size - 14 ? -size : x < 14 ? size : 0]) for (const oy of [0, y > size - 14 ? -size : y < 14 ? size : 0]) { g.beginPath(); g.moveTo(x + ox, y + oy); g.quadraticCurveTo(x + ox + Math.cos(a) * l / 2 + bend, y + oy + Math.sin(a) * l / 2 - bend, x + ox + Math.cos(a) * l, y + oy + Math.sin(a) * l); g.stroke(); if (!ox && !oy) continue; }
  }
  return c;
}
