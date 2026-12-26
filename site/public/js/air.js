// What's in the air over the valley. It moves in CSS, so it costs next to nothing.
import { clamp, rnd } from "./paint.js";

/// Three birds a long way off, and the smoke over the chimney, as elements CSS can move.
export const birds = (W, y) => Array.from({ length: 3 }, (_, i) => { const b = document.createElement("div"); b.className = "bird"; b.style.cssText = `top:${y + [0, 13, 24][i]}px;--from:${W * .42 + [0, 26, 8][i]}px;--to:${W * 1.08 + [0, 40, 14][i]}px;animation-delay:${-18 - i * .9}s;scale:${[1, .8, .7][i]}`; b.innerHTML = `<svg viewBox="-10 -6 20 12"><path d="M0 0Q-4-5-9-3M0 0Q4-5 9-3"/></svg>`; return b; });
export const smoke = (x, y, s) => { const e = document.createElement("div"); e.className = "smoke"; e.style.cssText = `left:${x}px;top:${y}px;scale:${s}`; e.innerHTML = Array.from({ length: 7 }, (_, i) => `<i style="animation-delay:${-i * 1.6}s"></i>`).join(""); return e; };

/// A cloud: puffs along a flat base, laid three times, each smaller, lighter and nearer the sun.
export function cloud(w, seed) {
  const r = rnd(seed), c = document.createElement("canvas"), k = Math.min(2, devicePixelRatio || 1), h = w * .46, g = c.getContext("2d"), puffs = []; c.width = w * k; c.height = h * k; c.style.width = w + "px"; c.style.height = h + "px"; g.scale(k, k);
  const hump = .30 + r() * .4; for (let i = 0; i < 26; i++) { const x = (i + r() * .8) / 26, top = Math.pow(Math.sin(Math.PI * clamp(x, 0, 1)), .8) * (.55 + .45 * Math.exp(-(((x - hump) / .2) ** 2))), q = w * (.035 + .085 * top * (.7 + r() * .5)); puffs.push([w * (.09 + x * .82), h * .84 - q * .55 - top * h * .40 * r(), q]); }
  g.save(); g.beginPath(); g.rect(0, 0, w, h * .84); g.clip();
  for (const [ink, by, dx, dy] of [["#D3E9EE", 1, 0, 0], ["#EBF6F1", .86, .10, -.16], ["#FFFFF8", .66, .22, -.34]]) { g.fillStyle = ink; g.beginPath(); for (const [x, y, q] of puffs) { g.moveTo(x + q * dx + q * by, y + q * dy); g.arc(x + q * dx, y + q * dy, q * by, 0, 7); } if (by === 1) g.rect(w * .2, h * .70, w * .6, h * .2); g.fill(); }
  g.restore(); g.globalCompositeOperation = "destination-out"; const f = g.createLinearGradient(0, h * .66, 0, h * .85); f.addColorStop(0, "rgba(0,0,0,0)"); f.addColorStop(1, "rgba(0,0,0,.55)"); g.fillStyle = f; g.fillRect(0, h * .6, w, h * .4); return c;
}
