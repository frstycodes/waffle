// The dog before it gets long: small, ordinary, and living on a hill. It trots in, sits down, watches whatever moves, and
// fetches any ball you throw. Its shape comes from the same skeleton as the traced run, so all of it is one animal.
import { blend, contour, flat, flesh, gallop, skeleton } from "./gallop.js";
import { ball } from "./ball.js";

const SOLE = 99.9, MID = 58, TAU = Math.PI * 2, clamp = (v, a, b) => Math.max(a, Math.min(b, v)), mix = (a, b, k) => a + (b - a) * k, ease = k => k * k * (3 - 2 * k);
// Where a leg bends, given its hip and its paw: elbow back and wrist forward in front, knee forward and hock back behind.
const fore = (h, p) => [[mix(h[0], p[0], .4) - 1.5, mix(h[1], p[1], .42)], [mix(h[0], p[0], .8) + .8, mix(h[1], p[1], .74)], p];
const rear = (h, p) => [[mix(h[0], p[0], .4) + 5.5, mix(h[1], p[1], .42)], [mix(h[0], p[0], .8) - 5, mix(h[1], p[1], .74)], p];
/// On its feet. `t` turns through a trot whose steps are `go` of full length; at go 0 it stands.
const trot = (t, go = 1) => {
  const DUTY = .56, STEP = 26, bob = Math.sin(t * TAU * 2) * 1.5 * go, haunch = [14, 69 + bob], chest = [77, 70 - bob * .7], skull = [100 + bob * .4, 43 - bob * .5];
  const paw = (x, at) => { const u = ((t + at) % 1 + 1) % 1, on = u < DUTY, k = on ? u / DUTY : (u - DUTY) / (1 - DUTY); return [x + (on ? .5 - k : -.5 + ease(k)) * STEP * go, SOLE - (on ? 0 : Math.sin(k * Math.PI) * 8 * go)]; };
  return { haunch, loin: [46, 69.5 - bob * .4], chest, skull, nose: 5 + bob, ear: -66 + Math.sin(t * TAU * 2 - 1.1) * 9 * go, tail: [[5, 66 + bob], [-9, 63], [-17, 48]], fa: fore(chest, paw(80, 0)), fb: fore(chest, paw(73, .5)), ha: rear(haunch, paw(14, .5)), hb: rear(haunch, paw(7, 0)) };
};
const SIT = { haunch: [26, 88], loin: [43, 77], chest: [62, 64], skull: [80, 36], nose: 2, ear: -68, tail: [[17, 95], [4, 100], [-9, 97]], fa: [[62, 80], [65, 91], [67, SOLE]], fb: [[59, 80], [60, 91], [61, SOLE]], ha: [[41, 86], [30, 96], [44, SOLE]], hb: [[38, 87], [28, 96], [37, SOLE]] };
/// Pulled out flat with its head a body's length ahead: the shape the long dog starts from.
const LONG = flat({ x: 80, y: 32 });
/// From the ground up to the spine of that shape, and how far along it the long dog begins, in its own units.
export const LIFT = 25, FROM = 100, FEET_AT = 105;

export function pup() {
  let lane = () => 0, W = 0, q = 1, home = 0, r = 7, art = null, t = 0, stride = 0, pose = SIT, goal = null, sitting = 0, mood = 2.5, blinkAt = 2, blink = 0, look = 0, wag = 0, wagging = 0, near = 0;
  const me = { x: 0, dir: 1, face: 1, v: 0, leap: 0, balls: [], kept: [], mouth: null, tilt: 0 };
  const turn = d => { me.dir = d; };
  /// Where a point of the drawing is on the page.
  const out = ([x, y]) => { const a = me.tilt; const px = (x - MID) * me.face * q, py = (y - FEET_AT) * q; return [me.x + px * Math.cos(a) - py * Math.sin(a), lane(me.x) + px * Math.sin(a) + py * Math.cos(a)]; };
  // Its outline is only traced again once some part of it has moved far enough to see: breathing alone is a fraction of a pixel.
  let traced = null; const outline = () => { const now = [...Object.values(pose).flat(3)]; if (!traced || traced.at.length !== now.length || now.some((v, i) => Math.abs(v - traced.at[i]) > .3)) { const s = flesh(pose); traced = { at: now, out: [s, contour(s.d, room(pose), me.v ? 1.7 : 1.15)] }; } return traced.out; };
  const self = {
    /// lane(x): how high the ground is. size: its scale. home: where it likes to sit.
    fit(o) { const first = !W, moved = W !== o.W; ({ lane, W, q } = { lane: o.lane, W: o.W, q: o.size }); home = o.home; r = 6.6 * q; art = ball(16 * q, { felt: "#FBFDF0", dark: "#D9DFC2", light: "#FFFFFF", line: "#15321F" }); if (first) { me.x = o.start ?? home; goal = home; sitting = goal === me.x ? 1 : 0; } else if (moved) { goal = me.x = home; me.balls.length = 0; me.mouth = null; } near = o.near ?? 0; },
    get v() { return me.v; }, get x() { return me.x; }, get dir() { return me.dir; }, get balls() { return me.balls; },
    /// Throws a ball from (x, y). It comes down on the hill, and the dog goes and gets it.
    toss(x, y) {
      const g = 1150, land = clamp(x + (x < me.x ? -1 : 1) * 30, Math.max(near, 70 * q), W - 90 * q), to = lane(land) - r, vy = y > to - 40 ? -Math.sqrt(2 * g * (y - to + 150)) : -160, time = (-vy + Math.sqrt(vy * vy + 2 * g * (to - y))) / g;
      me.balls.push({ x, y, vx: (land - x) / time, vy, a: 0, size: 1.9, t: 0, time, down: false, g }); if (me.balls.length > 5) me.balls.shift(); mood = 9;
    },
    /// Something moves at (x, y): the dog watches it for a while.
    see(x, y) { me.eye = [x, y, 2.4]; },
    wag(n = 1) { wagging = Math.max(wagging, n); },
    /// How far it has gone into the long dog, 0 to 1. Whatever it was doing, it drops.
    tick(dt, along, lit, watch) {
      t += dt; if (along) { if (me.mouth) { me.mouth.down = true; me.mouth = null; } me.balls.length = 0; if (me.dir < 0) turn(1); }
      for (const b of me.balls) { if (b.held) continue; b.t += dt; b.size += (1 - b.size) * (1 - Math.exp(-dt * 3 / b.time)); if (!b.down) { b.vy += b.g * dt; b.x += b.vx * dt; b.y += b.vy * dt; b.a += b.vx * dt / r; const f = lane(b.x) - r; if (b.y > f && b.vy > 0 && b.t > b.time * .8) { b.y = f; b.vx *= .55; b.vy = b.vy > 90 ? b.vy * -.46 : 0; if (!b.vy) { b.down = true; } b.size = Math.min(b.size, 1.05); } } else { b.x += b.vx * dt; b.vx *= Math.exp(-dt * 3); b.a += b.vx * dt / r; b.y = lane(b.x) - r; } }
      // Goes after the first ball, brings it home, and sits down again.
      const b = me.balls[0]; let speed = 0;
      if (!along) {
        if (me.mouth) goal = home; else if (b) goal = b.x;
        const nose = me.mouth || !b ? 0 : 58 * q, far = goal - me.x, side = Math.abs(far) > (b || me.mouth ? 6 : 40) ? Math.sign(far) : me.dir, gap = Math.max(0, (side === me.dir && !b ? far * me.dir : Math.abs(far)) - nose);
        if (b && !me.mouth && Math.abs(far) < nose - 14 * q && b.down) { goal = b.x - me.dir * nose; } if (gap > 3 || Math.abs(far) > 6 && !b) { if (side !== me.dir && sitting < .3) turn(side); }
        if (sitting > .25 && gap > 3) speed = 0; else if (gap > 3) speed = b && !me.mouth ? 330 : 96;
        if (b && !me.mouth && gap <= 3 && b.t > b.time && Math.abs(b.y - lane(b.x)) < 26 * q) { b.held = true; me.mouth = b; b.size = 1; wagging = 1.2; }
        if (me.mouth && Math.abs(home - me.x) < 4) { const d = me.mouth; d.held = false; d.down = true; d.vx = me.dir * 60; me.mouth = null; me.balls.shift(); me.kept.push(d); if (me.kept.length > 3) me.kept.shift(); wagging = 2.4; }
        speed = Math.min(speed * q, gap * 4 + 6); sitting += ((gap > 3 || b ? 0 : 1) - sitting) * (1 - Math.exp(-dt * (gap > 3 || b ? 9 : 3.4))); if (sitting < .01) sitting = 0; if (sitting > .995) sitting = 1;
        if (sitting === 1 && (mood -= dt) < 0) { mood = 11 + Math.random() * 9; if (Math.random() < .45) { goal = home; me.x += 0; } wagging = 1; }
      }
      for (const k of me.kept) { k.x += k.vx * dt; k.vx *= Math.exp(-dt * 2.4); k.a += k.vx * dt / r; k.y = lane(k.x) - r; }
      me.v += (speed - me.v) * (1 - Math.exp(-dt * 7)); if (me.v < 2) me.v = 0; if (!along) me.x += me.v * dt * me.dir; me.face += (me.dir - me.face) * (1 - Math.exp(-dt * 16)); if (Math.abs(me.dir - me.face) < .02) me.face = me.dir;
      const run = clamp((me.v / q - 150) / 90, 0, 1), go = clamp(me.v / q / 60, 0, 1); stride += me.v / q * dt / (run > .5 ? 122 : 46);
      const slope = Math.atan2(lane(me.x + 40 * q) - lane(me.x - 40 * q), 80 * q); me.tilt += (slope - me.tilt) * (1 - Math.exp(-dt * 10));
      // What it looks at: a ball in the air, then the pointer, then a butterfly.
      if (me.eye && (me.eye[2] -= dt) < 0) me.eye = null; const h = out(pose.skull), see = b && !me.mouth ? [b.x, b.y] : me.eye ?? watch?.(h[0], h[1]);let want = Math.sin(t * .37) * 4 - 2;
      if (see && !run) { const dx = (see[0] - h[0]) * me.dir, dy = see[1] - h[1]; want = clamp(Math.atan2(dy, Math.max(40, Math.abs(dx))) * 57 * (dx > -60 ? .8 : .45), -34, 24); } look += (want - look) * (1 - Math.exp(-dt * 5));
      wagging = Math.max(0, wagging - dt); wag += ((wagging ? 1 : 0) - wag) * (1 - Math.exp(-dt * 8)); blinkAt -= dt; blink = blinkAt < .13 ? 1 : 0; if (blinkAt < 0) blinkAt = 2.2 + Math.random() * 3.4;
      const s0 = run >= 1 ? null : trot(stride, go); pose = run ? run < 1 ? blend(s0, skeleton(stride % 1), ease(run)) : skeleton(stride % 1) : s0; if (sitting) pose = blend(pose, SIT, ease(sitting));
      if (run < 1) {
        // Breath, breeze and tail. The head turns about the neck, and the ear follows it late.
        const k = 1 - run, air = Math.sin(t * 1.9) * .7 * k, gust = lit ?? 0, a = look * k; pose = { ...pose, chest: [pose.chest[0] + air * .3, pose.chest[1] - air], skull: [pose.skull[0] - Math.min(0, a) * -.10, pose.skull[1] - air * 1.2 + a * .1], nose: pose.nose + a, ear: pose.ear + (Math.sin(t * 2.3) * 3 + gust * 26 + Math.sin(t * 7) * gust * 5) * k };
        const w = Math.sin(t * 17) * wag * (sitting > .5 ? 7 : 9) * k + Math.sin(t * 1.3) * 1.2, [a0, b0, c0] = pose.tail; pose.tail = [a0, [b0[0], b0[1] + w * .4 - sitting * wag * 3], [c0[0] + w * .2, c0[1] + w - sitting * wag * 8]];
      }
      me.leap = along; if (along) pose = blend(pose, LONG, along); me.busy = !!(me.balls.length || me.v || sitting < 1 || along || wag > .02 || me.eye); return me.busy;
    },
    paint(g, ink) {
      const plain = me.v / q > 240 && !me.leap, y = lane(me.x), sizes = b => b.size * r;
      const put = b => { const k = sizes(b) * 2; g.save(); g.translate(b.x, b.y - (b.size - 1) * r * .4); g.rotate(b.a); g.drawImage(art, -k / 2, -k / 2, k, k); g.restore(); };
      for (const b of me.kept) put(b);
      if (me.mouth) { const a = (pose.nose + 14) * Math.PI / 180, m = out([pose.skull[0] + Math.cos(a) * 22, pose.skull[1] + Math.sin(a) * 22 + 2]); me.mouth.x = m[0]; me.mouth.y = m[1]; }
      g.save(); g.translate(me.x, y); g.rotate(me.tilt); g.scale(q * (Math.abs(me.face) < .16 ? .16 * (Math.sign(me.face) || 1) : me.face), q); g.translate(-MID, -mix(FEET_AT, 73 + LIFT, me.leap)); g.fillStyle = ink;
      const [s, d] = plain ? [null, gallop(stride)] : outline(); g.fill(new Path2D(d + (s ? eyeOf(s.eye, blink) : "")), "evenodd"); g.restore();
      for (const b of me.balls) put(b);
    },
    /// Where the long dog starts from here: a point on its spine.
    get root() { return me.x + (FROM - MID) * q; },
    set root(x) { me.x = goal = x - (FROM - MID) * q; },
    head: () => out(pose.skull),
    /// The tip of its nose, while it sits still enough to land on.
    nose: () => { if (sitting < .98 || me.leap || me.balls.length) return null; const a = (pose.nose - 13) * Math.PI / 180; return out([pose.skull[0] + Math.cos(a) * 24.500, pose.skull[1] + Math.sin(a) * 24.500 - 1]); },
  };
  return self;
}
/// The box a pose fits in, so its outline is only looked for where it can be.
export const room = s => { let a = 1e9, b = 1e9, c = -1e9, d = -1e9; const see = (p, r) => { a = Math.min(a, p[0] - r); b = Math.min(b, p[1] - r); c = Math.max(c, p[0] + r); d = Math.max(d, p[1] + r); }; for (const p of [s.haunch, s.loin, s.chest]) see(p, 17); see(s.skull, 34); for (const k of ["fa", "fb", "ha", "hb"]) for (const p of s[k]) see(p, 9); for (const p of s.tail) see(p, 8); return [a, b, c - a, d - b]; };
const eyeOf = ([x, y], shut) => { const h = shut ? .4 : 2.5; return `M${(x - 2.5).toFixed(2)} ${y.toFixed(2)}a2.5 ${h} 0 1 0 5 0a2.5 ${h} 0 1 0 -5 0Z`; };
export const POSES = { trot, SIT, LONG };
