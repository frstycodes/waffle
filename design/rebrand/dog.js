// Waffle, a dog who goes on and on. Every pose is one outline pulled round circles (see belt.js), so all joins are
// tangent; the body, both legs and the ear share one width, and every inside corner one radius.
import { bow } from "./belt.js";

const W = 18.5, K = .74, F = 2.5, SLIT = 3.2, PAW = 7.2, TOE = 7;
const n = v => +v.toFixed(3);

// The head, on its own grid: its crown is at y 29 and the front leg's front edge at x 46.
const grid = (X, crown) => (x, y, r) => [X + (x - 46) * K, crown + (y - 29) * K, r * K];
const SKULL = [47.5, 52, 23], EAR_BACK = [24.5, 56, 7.5], NOSE = [83.2, 51.2, 4];
const crease = deg => { const a = deg * Math.PI / 180, r = 1.7, d = NOSE[2] + r + .004; return [NOSE[0] + d * Math.cos(a), NOSE[1] + d * Math.sin(a), -r]; };
const face = H => [H(...SKULL), 27 * K, H(61, 41.6, 6.6), H(74.6, 38.8, -7), H(...crease(224)), H(...NOSE), H(...crease(64)), H(75.4, 59.9, 8.8)];
const chin = (X, crown) => [X + F, crown + 42.5 * K + F, -F];
const foot = (edge, y, w = W) => [[edge + F, y - PAW - F, -F], [edge + TOE - PAW / 2, y - PAW / 2, PAW / 2], [edge - w + 3.2, y - 3.2, 3.2]];
const eye = H => H(60.4, 45.2, 3 / K);

// The line that frees the ear: down the front edge, a tight turn, then a wider one out to `end`.
function ear(X, crown, end, wide) {
  const r = W * .44, y = crown + 33 * K, t = Math.PI * .56, ox = X - r, c = [ox + (r - wide) * Math.cos(t), y + (r - wide) * Math.sin(t)];
  return `M${n(X)} ${n(crown + 10 * K)}V${n(y)}A${n(r)} ${n(r)} 0 0 1 ${n(ox + r * Math.cos(t))} ${n(y + r * Math.sin(t))}A${n(wide)} ${n(wide)} 0 0 1 ${n(end)} ${n(c[1] + Math.sqrt(wide ** 2 - (end - c[0]) ** 2))}`;
}
// The ear line and the eye are real holes, so the dog sits on any colour.
let made = 0;
const paint = (outline, slit, e, c) => { const id = `dogcut${made++}`; return `<mask id="${id}" maskUnits="userSpaceOnUse" x="-20" y="-20" width="140" height="140"><path fill="#fff" d="M-20-20h140v140h-140z"/><path fill="none" stroke="#000" stroke-width="${SLIT}" stroke-linecap="round" d="${slit}"/><circle cx="${n(e[0])}" cy="${n(e[1])}" r="${n(e[2])}"/></mask><path mask="url(#${id})" fill="${c}" d="${bow(outline)}"/>`; };
const svg = (box, body, a = "") => `<svg viewBox="${box}" aria-hidden="true" ${a}>${body}</svg>`;

// The logo: up and over in a half circle.
const x = 9, gap = 13.5, top = 8, ground = 92, crown = 42, X = x + 2 * W + gap, R = (X - x) / 2, mid = [x + R, top + R];
const drop = (H, X) => { const [sx, sy, r] = H(...SKULL); return [X + F, sy - Math.sqrt((r + F) ** 2 - (X + F - sx) ** 2), -F]; };
const hoop = c => { const H = grid(X, crown); return paint([[...mid, R], drop(H, X), ...face(H), chin(X, crown), ...foot(X, ground), [...mid, W - R], ...foot(x + W, ground)], ear(X, crown, X - W - 3, W * 1.3), eye(H), c); };
export const dog = ({ c }, a) => svg("0 0 100 100", hoop(c), a);

// The same dog standing, in three pieces so its middle can be any length. The back is at y 24 in a strip 60 tall.
const BACK = 24, FEET = 59, HEAD_Y = 1, FX = 30;
// Overlaps the middle a little, short of its edges, so no line shows where the pieces meet.
const tongue = x => `<path fill="currentColor" d="M${x - 1.5} ${BACK + .5}h3v${W - 1}h-3z"/>`;
const nape = H => { const [bx, by, br] = H(...EAR_BACK), y = BACK - F; return [bx - Math.sqrt((br + F) ** 2 - (by - y) ** 2), y, -F]; };
const crownOf = H => [H(...EAR_BACK), 60 * K, ...face(H)];
const fore = c => { const H = grid(FX, HEAD_Y); return paint([[0, BACK, 0], nape(H), ...crownOf(H), chin(FX, HEAD_Y), ...foot(FX, FEET), [FX - W - F, BACK + W + F, -F], [0, BACK + W, 0]], ear(FX, HEAD_Y, FX - 23.5, W * .98), eye(H), c); };
// The tail grows out of the rump's own circle and turns about its centre, so the join stays smooth while it wags.
const HX = 11, RUMP = [HX + 9, BACK + 9, 9];
const hind = c => `<path fill="${c}" d="${bow([[44, BACK, 0], [44, BACK + W, 0], [HX + W + F, BACK + W + F, -F], ...foot(HX + W, FEET), RUMP])}"/><path class="wag" style="transform-box:view-box;transform-origin:${RUMP[0]}px ${RUMP[1]}px" fill="${c}" d="${bow([RUMP, -90, [HX - 6, BACK - 18.500, 2.2], -34])}"/>`;
export const longDog = (cls = "", body = "") => `<div class="longdog ${cls}" aria-hidden="true">${svg("0 0 44 60", hind("currentColor") + tongue(44), 'class="hind"')}<i class="mid"><svg viewBox="0 0 10 60" preserveAspectRatio="none"><path fill="currentColor" d="M0 ${BACK}H10V${BACK + W}H0Z"/></svg>${body}</i>${svg("0 0 64 60", fore("currentColor") + tongue(0), 'class="fore"')}</div>`;

// Head and neck, for places too small for the whole dog.
export const dogHead = ({ c }, a) => { const H = grid(FX, HEAD_Y + 5); return svg("4 0 60 60", paint([[FX - W - 1, 64, 0], ...crownOf(H), chin(FX, HEAD_Y + 5), [FX, 64, 0]], ear(FX, HEAD_Y + 5, FX - 23.5, W * .98), eye(H), c), a); };

