// Writes assets/brand/first-launch.bin, the long dog's front half at a run as src/first_launch/runner.rs plays it:
// node tools/first_launch.mjs
// It is worked out from the same tracing as tools/gallop.mjs, with a back too long to see the end of: everything behind
// CUT is left off, for the endless body to join on to.
// Little endian: u8 frames, then each frame: i16 top and i16 foot of the cut, i16 eye x, i16 eye y, u8 outlines, and each
// outline: u16 points, i16 x, i16 y. A point is a curve's handle; the curve passes through the middles between them.
import { writeFileSync } from "node:fs";
import { flesh, contour, skeleton } from "../design/rebrand/gallop.js";

const FRAMES = 28, LONG = 104, CUT = -26, SCALE = 180;
const out = [], u8 = v => out.push(v & 255), i16 = v => { const n = Math.round(v); if (n < -32768 || n > 32767) throw new Error(`out of range: ${v}`); out.push(n & 255, (n >> 8) & 255); };
u8(FRAMES);
for (let i = 0; i < FRAMES; i++) {
  const { d, eye } = flesh(skeleton(i / FRAMES, LONG)), inside = [];
  for (let y = 0; y < 110; y += .25) if (d(CUT + 2, y) < 0) inside.push(y);
  const loops = contour((x, y) => Math.max(d(x, y), CUT - x), [CUT - 4, -16, 185, 126], 1).split("Z").filter(Boolean).map(l => [...l.matchAll(/Q(\S+) (\S+) /g)].map(m => [+m[1], +m[2]]));
  for (const v of [inside[0], inside.at(-1), ...eye]) i16(v * SCALE);
  u8(loops.length);
  for (const l of loops) { i16(l.length); for (const [x, y] of l) { i16(x * SCALE); i16(y * SCALE); } }
}
writeFileSync(new URL("../assets/brand/first-launch.bin", import.meta.url), Buffer.from(out));
console.log(`${FRAMES} frames, ${(out.length / 1024).toFixed(0)} KB`);
