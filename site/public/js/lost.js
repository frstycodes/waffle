import { dog, FEET, NOSE, THICK } from "./dog.js";
import { cloth, ground } from "./ground.js";
import { letters } from "./letters.js";
import { path, STEP } from "./path.js";
import { word } from "./word.js";

// The page that isn't there: the dog runs one way, then back the other, and stops at the edge.
const $ = s => document.querySelector(s), still = matchMedia("(prefers-reduced-motion: reduce)").matches, pet = dog($(".dog")), { s } = pet, earth = ground($(".ground-felt"), still), name = $(".name"); name.innerHTML = word(34);
let end = 0, W = 0, born = performance.now(), last = born, raf = 0, ptr = null; const heads = still ? null : letters([$("h1")], () => wake());
const place = () => {
  W = document.documentElement.clientWidth; const H = innerHeight, page = document.querySelector("header").offsetHeight, u = Math.max(1.2, Math.min(.45 + W * .0016, H / 330, 2.8)), low = page - (FEET + 8) * u, high = low - Math.max(THICK * 2.5 * u, 92), far = W * (W < 700 ? .86 : .8), bend = (low - high) / 2;
  const p = path([{ x: -1200, y: high }, { x: far, y: high, r: bend }, { x: far, y: low, r: bend }, { x: Math.max(NOSE * u + 26, W * .16), y: low }], bend), at = (x, y) => { let k = 0, best = 1e9; for (let i = 0; i < p.n; i++) { const d = (p.xs[i] - x) ** 2 + (p.ys[i] - y) ** 2; if (d < best) { best = d; k = i; } } return k * STEP; };
  const band = { from: 0, to: page, dog: "#15321F", on: "#DDEB3C" }; end = p.length; pet.fit({ path: p, bands: [band], says: [{ text: "not here", l: at(W * .4, high) }, { text: "not here either", l: at(W * .56, low) }], u, W, H, page, cross: [-2, -1] });
  earth?.fit({ W, V: H, page, bands: [{ ...band, ...cloth("ball", band.on, band.dog) }] }); heads?.measure(); if (still) { s.head = end; s.way = -1; } pet.paint(scrollY, H);
};
const run = now => {
  const dt = Math.min(.034, (now - last) / 1000 || .016), t = Math.min(1, Math.max(0, (now - born - 300) / 2400)), was = s.head; last = now; raf = 0; s.head = Math.max(1, end * (t < .5 ? 2 * t * t : 1 - (2 - 2 * t) ** 2 / 2)); const by = s.head - was; s.walked += Math.abs(by);
  const busy = [pet.tick(dt, by / dt / 60), heads?.tick(dt), t < 1].some(Boolean); pet.paint(scrollY, innerHeight); if (busy && !raf) raf = requestAnimationFrame(run);
};
const wake = () => { if (raf || still) return; last = performance.now(); raf = requestAnimationFrame(run); };
addEventListener("pointermove", e => { const x = e.pageX, y = e.pageY, dt = ptr ? Math.max(4, e.timeStamp - ptr.t) / 1000 : 1, vx = ptr ? (x - ptr.x) / dt : 0, vy = ptr ? (y - ptr.y) / dt : 0; ptr = { x, y, t: e.timeStamp, on: ptr?.on }; earth?.comb(x, y, vx, vy, 74); heads?.touch(x, y, vx, vy, ptr); const n = pet.near(x, y, THICK * s.u * .5 + 14); if (n && n.l < s.head - 20) { const side = vx * -Math.sin(n.a) + vy * Math.cos(n.a); if (Math.abs(side) > 40) pet.hit(n.l, Math.max(-420, Math.min(420, side * .35))); wake(); } }, { passive: true });
place(); addEventListener("resize", () => { place(); wake(); }); document.fonts?.ready.then(place); wake();
