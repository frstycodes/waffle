import { outline, pose } from "./dogs.js";
import { gallop, jump, flat, LOGO } from "./gallop.js";

// The dog in motion. Every part is a spring that rests at 0, which is the logo, so it can be sent anywhere, at any
// moment, and never jumps. The ear is dragged along by the head.
const SPRING = { hx: [130, 17], hy: [130, 17], rx: [95, 16], ry: [95, 16], bend: [120, 21], ear: [210, 11], tail: [320, 13], hind: [220, 15], paw: [220, 15], nod: [180, 17], blink: [900, 50] };
const lim = (v, a, b) => Math.max(a, Math.min(b, v));

/// el: an svg <g> holding a path. The head (hx, hy) and the tail end (rx, ry) travel on their own; the body is what's between.
export function puppet(group, { still = false } = {}) {
  const path = group.querySelector("path"), at = {}, v = {}, to = {};
  for (const k in SPRING) at[k] = v[k] = to[k] = 0;
  at.bend = to.bend = 1;
  let frame = 0, last = 0, beat = null, clocks = [], dead = false, shut = false;
  const paint = () => {
    const x = Math.max(0, at.hx - at.rx), y = lim(at.hy - at.ry, -x - 1, 44);
    try { path.setAttribute("d", outline({ x, y, bend: lim(at.bend, .12, 1), ear: lim(at.ear, -8, 28), tail: lim(at.tail, -16, 16), hind: at.hind, paw: at.paw, nod: lim(at.nod, -10, 10), blink: lim(at.blink, 0, 1) })); } catch { /* the last good outline stays */ }
    group.setAttribute("transform", `translate(${at.rx.toFixed(2)} ${at.ry.toFixed(2)})`);
  };
  const tick = now => {
    const dt = Math.min(34, now - last) / 1000 / 2; last = now;
    beat?.(now / 1000, to);
    for (let i = 0; i < 2; i++) for (const k in SPRING) {
      const [stiff, damp] = SPRING[k], goal = k === "ear" ? to.ear + lim(v.hy * .11 + v.hx * .022, -20, 24) : to[k];
      v[k] += ((goal - at[k]) * stiff - v[k] * damp) * dt; at[k] += v[k] * dt;
    }
    paint();
    const busy = beat || Object.keys(SPRING).some(k => Math.abs(to[k] - at[k]) + Math.abs(v[k]) > .02);
    frame = busy && !dead ? requestAnimationFrame(tick) : 0;
  };
  const wake = () => { if (dead) return; if (still) { Object.assign(at, to); at.blink = 0; return paint(); } if (!frame) { last = performance.now(); frame = requestAnimationFrame(tick); } };
  const later = (f, ms) => clocks.push(setTimeout(f, ms));
  const self = {
    to(t) { Object.assign(to, t); wake(); return self; },
    set(t) { Object.assign(at, t); Object.assign(to, t); for (const k in t) v[k] = 0; paint(); return self; },
    kick(t) { if (!still) { for (const k in t) v[k] += t[k]; wake(); } return self; },
    beat(f) { beat = still ? null : f; wake(); return self; },
    wag(times = 3) { if (still) return self; for (let i = 0; i < times * 2; i++) later(() => self.kick({ tail: i % 2 ? -260 : 260 }), i * 95); return self; },
    blinks() { if (still) return self; const next = () => { self.to({ blink: 1 }); later(() => self.to({ blink: shut ? .72 : 0 }), 90); later(next, 2600 + Math.random() * 3600); }; later(next, 1800); return self; },
    /// Eyes closed until told otherwise.
    peek(open) { shut = !open; return self.to({ blink: shut ? .72 : 0 }); },
    stop() { dead = true; cancelAnimationFrame(frame); clocks.forEach(clearTimeout); },
  };
  paint();
  return self;
}

/// An svg filling `el`, `tall` dog units high, with a dog in it at (x, y).
export function stageDog(el, { tall, x, y, still }) {
  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg"), at = typeof x === "function" ? x : () => x;
  svg.setAttribute("class", "wf-stage"); svg.setAttribute("aria-hidden", "true");
  svg.innerHTML = `<g class="wf-at"><g><path fill="currentColor"/></g></g>`;
  el.append(svg);
  const size = { w: 100, h: tall, u: 1 };
  const fit = () => { const w = el.clientWidth, h = el.clientHeight; if (!w || !h) return; size.u = h / tall(w / h); size.w = w / size.u; size.h = h / size.u; size.x = at(size); size.y = y(size); svg.setAttribute("viewBox", `0 0 ${size.w} ${size.h}`); svg.firstChild.setAttribute("transform", `translate(${size.x} ${size.y})`); self.onfit?.(size); };
  const self = puppet(svg.querySelector("g g"), { still }), watch = new ResizeObserver(fit), halt = self.stop;
  self.size = size; watch.observe(el); fit();
  self.stop = () => { halt(); watch.disconnect(); };
  return self;
}

// Loading. The dog runs on the spot, and when the wait is over it jumps into `rest` and stays.
const STRIDE = .45, TAKEOFF = .34;
/// at: where the resting dog goes, from the stage's size. rest: the pose it settles into. lead: how much further right it
/// runs. up: how far above its resting place the jump goes.
export function runner(el, { tall, at, rest = {}, lead = 0, up = 24, still }) {
  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  svg.setAttribute("class", "wf-stage"); svg.setAttribute("aria-hidden", "true");
  svg.innerHTML = `<g><g class="dog"><path fill="currentColor"/></g></g>`;
  el.append(svg);
  const $ = s => svg.querySelector(s), group = $(".dog"), path = $(".dog path"), size = {}, rx = rest.x ?? 0, side = lead - 2, into = still ? null : jump(pose(rest).d, rx ? flat(rest) : LOGO, { up, level: rx ? .55 : 0 });
  let t = .5, from = 0, start = performance.now(), last = start, frame = 0, leap = null, asked = null, dog = null, dead = false;
  const fit = () => {
    const w = el.clientWidth, h = el.clientHeight; if (!w || !h) return;
    const u = h / tall(w / h); Object.assign(size, { w: w / u, h: h / u }); [size.x, size.y] = at(size);
    svg.setAttribute("viewBox", `0 0 ${size.w} ${size.h}`); svg.lastElementChild.setAttribute("transform", `translate(${size.x} ${size.y})`);
  };
  const sit = { hx: rx, hy: rest.y ?? 0, rx: 0, ry: 0, bend: rest.bend ?? 1, ear: rest.ear ?? 0 }, settle = () => { dog = puppet(group, { still }); dog.set(sit); };
  const paint = (d, x, y) => { path.setAttribute("d", d); group.setAttribute("transform", `translate(${x.toFixed(2)} ${y.toFixed(2)})`); };
  const tick = now => {
    const dt = Math.min(50, now - last) / 1000; last = now;
    if (leap) {
      const ms = now - leap.start; t = TAKEOFF + .1 * Math.min(1, ms / 130);
      if (ms >= into.ms) {
        // At the top it's the resting dog itself, which floats down into place with its ear and tail behind it.
        const { done } = leap; leap = null; dog = puppet(group, { still }); dog.set({ ...sit, hy: sit.hy - up, ry: -up }).to(sit); dog.kick({ tail: -160, paw: 80 }); dog.blinks(); return done?.();
      }
      const { d, y } = into(ms, t, side); paint(d, 0, y);
    } else {
      // Asked to stop, it hurries to the next time its hind feet land instead of making anyone wait for it.
      const was = t; t += dt / STRIDE * (asked ? 1.25 : 1);
      if (asked && was < TAKEOFF && t >= TAKEOFF) { t = TAKEOFF; leap = { start: now, ...asked }; }
      if (t >= 1) t -= 1;
      paint(gallop(t), side + from * (1 - Math.min(1, (now - start) / 700)) ** 2, 0);
    }
    if (!dead) frame = requestAnimationFrame(tick);
  };
  const watch = new ResizeObserver(fit); watch.observe(el); fit();
  const self = {
    /// away: how far to the left it starts, to run in from there.
    run({ away = 0 } = {}) { dog?.stop(); dog = leap = asked = null; from = -away; start = last = performance.now(); cancelAnimationFrame(frame); if (still) settle(); else tick(start); return self; },
    land(done) { if (still || dog) { done?.(); return self; } asked = { done }; return self; },
    size, get dog() { return dog; },
    stop() { dead = true; cancelAnimationFrame(frame); dog?.stop(); watch.disconnect(); },
  };
  return self;
}
