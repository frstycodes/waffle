import { bow } from "./belt.js";

// The name, drawn like the dog: solid round shapes, every end round, opened only by a round eye and one round-ended slit.
const W = 19.5, H = W / 2;
const stroke = d => `<path d="${d}" fill="none" stroke="#fff" stroke-width="${W}" stroke-linecap="round" stroke-linejoin="round"/>`;
const fill = d => `<path d="${d}" fill="#fff" fill-rule="evenodd"/>`;
// The hollow of radius r that touches two circles from outside, on the upper or the lower side of them.
const dip = ([ax, ay, ar], [bx, by, br], r, side) => { const p = ar + r, q = br + r, dx = bx - ax, dy = by - ay, l = Math.hypot(dx, dy), t = (p * p - q * q + l * l) / (2 * l), h = Math.sqrt(p * p - t * t) * side; return [ax + dx / l * t - dy / l * h, ay + dy / l * t + dx / l * h, -r]; };

// The a: a bowl and a stem, eased into each other.
const bowl = [107, 63.5, 29], top = [130, 45, H], foot = [130, 82.5, H];
const a = bow([bowl, dip(bowl, top, 7, -1), top, foot, dip(bowl, foot, 7, 1)]);
// The e: a circle opened by a level slit, with the bar's corner and the tail both round and both touching the circle.
const E = [275, 63.5, 29], bar = 67, gap = 6.6, tail = 7.5, corner = 4;
const on = (y, r) => [E[0] + Math.sqrt((E[2] - r) ** 2 - (y - E[1]) ** 2), y, r];
const e = bow([E, on(bar - corner, corner), [E[0] - 10, bar + gap / 2, -gap / 2], on(bar + gap + tail, tail)]) + bow([[E[0] - 9.7, 54.8, 2.7], 15, [E[0] + 9.7, 54.8, 2.7]]);

let made = 0;
export const word = (h, attr = "") => { const id = `name${made++}`; return `<svg viewBox="0 4 304.500 89.500" height="${h}" role="img" aria-label="waffle" ${attr}><mask id="${id}" maskUnits="userSpaceOnUse" x="0" y="0" width="310" height="100">
${stroke("M10 46L24.500 82L38.500 50L52.500 82L67 46")}
${fill(a)}<circle cx="104" cy="63.500" r="7.400" fill="#000"/>
${stroke("M160 82.500V30A15 15 0 0 1 175 15")}${stroke("M197 82.500V30A15 15 0 0 1 212 15")}${stroke("M152.500 47H211")}
${stroke("M233.500 14.500V82.500")}
${fill(e)}
</mask><path fill="currentColor" mask="url(#${id})" d="M0 0h310v100H0z"/></svg>`; };
