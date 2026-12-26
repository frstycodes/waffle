// The three candidate marks, flat, on a 100 grid. `c` is the shape's colour, `t` its second tone, `bg` what shows through.
const S = (x, a = "") => `<svg viewBox="0 0 100 100" ${a}>${x}</svg>`;
export const iron = ({ c, t }, a) => S(`<g transform="translate(0 3)"><g fill="${c}"><circle cx="16" cy="51" r="12"/><g class="lid"><path d="M4 51C4 30 20 16 45 16S86 30 86 45A4 4 0 0 1 82 49H16Z"/><path d="M80 36H90A6.5 6.5 0 0 1 90 49H80Z"/>${[36, 51, 66].map(x => `<path d="M${x} 47H${x + 9}V54A3 3 0 0 1 ${x + 6} 57H${x + 3}A3 3 0 0 1 ${x} 54Z"/>`).join("")}</g><path d="M4 51H16V55H82A4 4 0 0 1 86 59C86 77 70 88 45 88S4 74 4 51Z"/></g><path fill="${t}" d="M40 47.5H68C83 47.5 91 55 91 68V80A8.5 8.5 0 0 1 74 80V71Q74 64.5 67 64.5H40A8.5 8.5 0 0 1 40 47.5Z"/></g>`, a);
export { dog, dogHead, longDog } from "./dog.js";
// Bubble waffle: a full-bleed sheet, one bubble swollen. `lone` is the same mark cut free of its tile.
export const pop = ({ base, c, hi }, { lone = false, a = "" } = {}) => {
  const dots = [], w = 30, dome = (x, y, r) => `<circle cx="${x}" cy="${y}" r="${r}" fill="${c}"/><path d="M${x - r * .6} ${y}A${r * .6} ${r * .6} 0 0 1 ${x} ${y - r * .6}" fill="none" stroke="${hi}" stroke-width="${r * .2}" stroke-linecap="round"/>`;
  for (let q = -3; q <= 3; q++) for (let k = -3; k <= 3; k++) {
    if (!q && !k) continue;
    const x = w * (q + k / 2), y = w * .866 * k, d = Math.hypot(x, y);
    if (d > 80 || (lone && d > 31)) continue;
    const f = (d + (d < 33 ? 5.5 : 2.5)) / d;
    dots.push(dome(+(50 + x * f).toFixed(2), +(50 + y * f).toFixed(2), 10.2));
  }
  return S((lone ? "" : `<rect x="-20" y="-20" width="140" height="140" fill="${base}"/>`) + dots.join("") + dome(50, 50, 21), a);
};
// The gaps between a waffle iron's studs make a hash, the sign every channel already wears. Lit from below.
let uid = 0;
export const hash = ({ stud, glow, edge }, { a = "" } = {}) => { const id = "hot" + ++uid, r = (x, y, w, h) => `<rect x="${x}" y="${y}" width="${w}" height="${h}" rx="6.5" fill="${stud}"/>`, X = [[-20, 50.5], [36.5, 27], [69.5, 50]], Y = [[-20, 50.5], [36.5, 27], [69.5, 50.5]]; return S(`<defs><radialGradient id="${id}" gradientUnits="userSpaceOnUse" cx="50" cy="50" r="56">${glow.map(([o, c]) => `<stop offset="${o}" stop-color="${c}"/>`).join("")}</radialGradient></defs><rect x="-20" y="-20" width="140" height="140" fill="${edge}"/><rect x="-20" y="-20" width="140" height="140" fill="url(#${id})"/><g transform="translate(50 50) skewX(-9) translate(-50 -50)">${Y.map(([y, h]) => X.map(([x, w]) => r(x, y, w, h)).join("")).join("")}</g>`, a); };
// Four tines at four heights: a fork and a level meter at once.
export const fork = ({ c, bg }, { a = "", lone = false } = {}) => { const w = 10.6, g = 7.6, x = i => 50 - (4 * w + 3 * g) / 2 + i * (w + g), L = x(0), R = x(3) + w, f = v => v.toFixed(2); let top = `M${f(L)} 46`; for (let i = 0; i < 4; i++) top += `H${f(x(i) + w)}` + (i < 3 ? `V56A${g / 2} ${g / 2} 0 0 0 ${f(x(i + 1))} 56V46` : ""); return S(`${bg ? `<rect x="-20" y="-20" width="140" height="140" fill="${bg}"/>` : ""}<g fill="${c}" ${lone ? 'transform="translate(50 50) scale(1.1) translate(-50 -53)"' : ""}>${[6, 0, 11, 3].map((d, i) => `<rect class="tine" style="--d:${d}px;--i:${i}" x="${f(x(i))}" y="11" width="${w}" height="46" rx="${w / 2}"/>`).join("")}<path d="${top}V58C${f(R)} 69 ${f(R - 11)} 73.500 62 76.500Q56.500 78.500 56 85L${lone ? "57.500 92A7.500 7.500 0 0 1 42.500 92" : "59 130H41"}L44 85Q43.500 78.500 38 76.500C${f(L + 11)} 73.500 ${f(L)} 69 ${f(L)} 58Z"/></g>`, a); };
