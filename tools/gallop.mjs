// Writes assets/brand/gallop.bin, the running dog as src/mascot/run.rs plays it: node tools/gallop.mjs
// The run is worked out from the tracing in design/rebrand/gallop.js, which is too slow to do live, so every frame of
// one stride and of the jump out of it is kept as its outline.
// Little endian: u8 stride frames, u8 jump frames, then each frame: i16 lift, i16 eye x, i16 eye y, u8 outlines, and each
// outline: u16 points, i16 x, i16 y. A point is a curve's handle; the curve passes through the middles between them.
import { writeFileSync } from "node:fs";
import { flesh, contour, jump, skeleton, AREA, LOGO } from "../design/rebrand/gallop.js";
import { pose } from "../design/rebrand/dogs.js";

const STRIDE = 48, JUMP = 40, SCALE = 200, TAKEOFF = .34, UP = 24, SIDE = -2;
const out = [], u8 = v => out.push(v & 255), i16 = v => { const n = Math.round(v); if (n < -32768 || n > 32767) throw new Error(`out of range: ${v}`); out.push(n & 255, (n >> 8) & 255); };
const eyeOf = d => { const [, x, y] = d.match(/M(\S+) (\S+)a2\.5/); return [+x + 2.5, +y]; };

function frame(d, lift, [ex, ey]) {
  i16(lift * SCALE); i16(ex * SCALE); i16(ey * SCALE);
  const loops = d.replace(/M\S+ \S+a2\.5.*$/, "").split("Z").filter(Boolean).map(l => [...l.matchAll(/Q(\S+) (\S+) /g)].map(m => [+m[1], +m[2]]).filter((_, i, all) => i % 2 === 0 || all.length < 60));
  u8(loops.length);
  for (const l of loops) { i16(l.length); for (const [x, y] of l) { i16(x * SCALE); i16(y * SCALE); } }
}
u8(STRIDE); u8(JUMP);
for (let i = 0; i < STRIDE; i++) { const { d, eye } = flesh(skeleton(i / STRIDE)); frame(contour(d, AREA), 0, eye); }
const leap = jump(pose().d, LOGO, { up: UP });
for (let i = 0; i < JUMP; i++) { const ms = leap.ms * i / (JUMP - 1) - (i === JUMP - 1 ? .001 : 0), { d, y } = leap(ms, TAKEOFF + .1 * Math.min(1, ms / 130), SIDE); frame(d, y, eyeOf(d)); }
writeFileSync(new URL("../assets/brand/gallop.bin", import.meta.url), Buffer.from(out));
console.log(`${STRIDE} + ${JUMP} frames, ${(out.length / 1024).toFixed(0)} KB, jump ${leap.ms} ms`);
