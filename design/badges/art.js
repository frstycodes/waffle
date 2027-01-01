// Every profile and server badge, drawn on a 48 grid. `draw(id)` returns an SVG.
// Discord's own emblems and colours, so each is known at a glance, in Waffle's finish: one strong hue turning from light
// to shade, bright marks, eased corners and no outlines.

const f = n => +n.toFixed(2);

// Exported as hex: the app's SVG renderer has no oklch.
function hex(l, c, h) {
  const a = c * Math.cos(h * Math.PI / 180), b = c * Math.sin(h * Math.PI / 180);
  const L = (l + 0.3963377774 * a + 0.2158037573 * b) ** 3, M = (l - 0.1055613458 * a - 0.0638541728 * b) ** 3, S = (l - 0.0894841775 * a - 1.291485548 * b) ** 3;
  return "#" + [4.0767416621 * L - 3.3077115913 * M + 0.2309699292 * S, -1.2684380046 * L + 2.6097574011 * M - 0.3413193965 * S, -0.0041960863 * L - 0.7034186147 * M + 1.707614701 * S]
    .map(v => Math.max(0, Math.min(1, v <= 0.0031308 ? 12.92 * v : 1.055 * v ** (1 / 2.4) - 0.055))).map(v => Math.round(v * 255).toString(16).padStart(2, "0")).join("");
}

// The strongest colour the screen can show at that lightness and hue, up to `c`.
function vivid(l, c, h) {
  const lit = k => { const a = k * Math.cos(h * Math.PI / 180), b = k * Math.sin(h * Math.PI / 180), L = (l + 0.3963377774 * a + 0.2158037573 * b) ** 3, M = (l - 0.1055613458 * a - 0.0638541728 * b) ** 3, S = (l - 0.0894841775 * a - 1.291485548 * b) ** 3; return [4.0767416621 * L - 3.3077115913 * M + 0.2309699292 * S, -1.2684380046 * L + 2.6097574011 * M - 0.3413193965 * S, -0.0041960863 * L - 0.7034186147 * M + 1.707614701 * S].every(v => v > -0.002 && v < 1.002); };
  while (c > 0 && !lit(c)) c -= 0.004;
  return hex(l, Math.max(c, 0), h);
}

// A tone's steps: w the mark on a form, p palest, l lit, b the badge's colour, s shade, d the deepest, for a hub or an eye.
// Light comes from above, and the hue turns with it: `turn` degrees back at the top, on at the foot.
const tone = (h, c, l, turn = 8) => ({
  w: hex(0.99, 0.012, h), p: vivid(Math.min(l + 0.22, 0.92), c * 0.5, h - turn),
  l: [vivid(Math.min(l + 0.17, 0.93), c * 0.8, h - turn * 1.5), vivid(Math.min(l + 0.1, 0.9), c * 0.95, h - turn * 0.5)],
  b: [vivid(l + 0.06, c, h - turn), vivid(l - 0.06, c, h + turn)],
  s: [vivid(l - 0.06, c, h + turn * 0.5), vivid(l - 0.15, c, h + turn * 1.5)], d: vivid(l - 0.28, c, h + turn),
});

const T = {
  indigo: tone(274, 0.23, 0.61), orange: tone(50, 0.19, 0.74, -12), gold: tone(76, 0.18, 0.82, -12), violet: tone(296, 0.23, 0.64), coral: tone(24, 0.21, 0.68, -10),
  teal: tone(174, 0.16, 0.78, 12), green: tone(150, 0.21, 0.73, 10), blue: tone(256, 0.2, 0.64, 10), sky: tone(238, 0.16, 0.74, 12), pink: tone(328, 0.25, 0.73, -5),
  slate: tone(268, 0.1, 0.56), wumpus: tone(272, 0.14, 0.74), helmet: { b: ["#dfe7ff", "#aebcf3"] }, laurel: { b: [vivid(0.92, 0.09, 212), vivid(0.64, 0.22, 284)] },
  bronze: tone(46, 0.15, 0.66, -10), silver: tone(255, 0.035, 0.78), platinum: tone(244, 0.17, 0.7, 12), diamond: tone(292, 0.24, 0.65, 12), emerald: tone(144, 0.26, 0.77, 8), ruby: tone(14, 0.24, 0.64, -10),
  opal: { w: "#ffffff", p: "#fff6fd", l: [hex(0.93, 0.1, 185), hex(0.84, 0.13, 215)], b: [hex(0.79, 0.17, 345), hex(0.67, 0.2, 300)], s: [hex(0.7, 0.19, 300), hex(0.58, 0.21, 282)], d: hex(0.46, 0.21, 280), bands: ["#dffcf6", "#8fe9ff", "#25c6ff", "#5ff4f6", "#fff0a0", "#ffc4de"] },
  orb: { w: "#ffffff", d: [hex(0.36, 0.17, 276), hex(0.24, 0.13, 276)], s: hex(0.45, 0.19, 276), facets: ["#ffffff", "#7df0da", "#7df0da", "#8a4dff", "#3f45ff", "#ff4fe6", "#ff4fe6", "#d596ff"] },
};

// Shapes.
const circle = (x, y, r) => `M${f(x - r)} ${f(y)}a${r} ${r} 0 1 0 ${2 * r} 0a${r} ${r} 0 1 0 ${-2 * r} 0z`;
// A polygon whose corners are eased by `r`, flatter at the ends than an arc, so they run into the edges.
function soft(points, r = 3) {
  const n = points.length;
  return points.map((p, i) => {
    const q = points[(i + n - 1) % n], s = points[(i + 1) % n], k = Array.isArray(r) ? r[i % r.length] : r;
    const on = (o, t) => [f(p[0] + (o[0] - p[0]) * t), f(p[1] + (o[1] - p[1]) * t)];
    const cut = o => Math.min(k, Math.hypot(o[0] - p[0], o[1] - p[1]) / 2) / Math.hypot(o[0] - p[0], o[1] - p[1]);
    const a = cut(q), b = cut(s);
    return `${i ? "L" : "M"}${on(q, a).join(" ")}C${on(q, a * 0.3).join(" ")} ${on(s, b * 0.3).join(" ")} ${on(s, b).join(" ")}`;
  }).join("") + "z";
}
const rect = (x, y, w, h, r) => soft([[x, y], [x + w, y], [x + w, y + h], [x, y + h]], r);
const ring = (n, x, y, r, turn = -90, inner) => Array.from({ length: inner ? n * 2 : n }, (_, i) => {
  const a = (turn + i * 360 / (inner ? n * 2 : n)) * Math.PI / 180, k = inner && i % 2 ? inner : r;
  return [x + k * Math.cos(a), y + k * Math.sin(a)];
});
const star = (x, y, r, ease = r * 0.42) => soft(ring(5, x, y, r, -90, r * 0.58), [ease, ease * 0.7]);
const spark = (x, y, r) => soft(ring(4, x, y, r, -90, r * 0.42), [r * 0.3, r * 0.55]);
const seal = Array.from({ length: 120 }, (_, i) => { const a = i * 3 * Math.PI / 180, r = 19.3 + Math.cos(10 * a); return `${i ? "L" : "M"}${f(24 + r * Math.sin(a))} ${f(24 - r * Math.cos(a))}`; }).join("") + "z";

// Part of a ring round a planet, in degrees: 0 to 180 passes in front.
const orbit = (from, to) => Array.from({ length: (to - from) / 5 + 1 }, (_, i) => { const t = (from + i * 5) * Math.PI / 180, x = 21 * Math.cos(t), y = 7.6 * Math.sin(t), c = Math.cos(-0.42), q = Math.sin(-0.42); return `${i ? "L" : "M"}${f(24 + x * c - y * q)} ${f(24 + x * q + y * c)}`; }).join("");

// Layers: F a form (`gap` parts it from what is under it), S a stroked form, D a detail clipped to the form before it,
// H a hole through everything so far, HS a stroked hole. `o.t` is another tone, `o.at` a transform, `o.r` rounds corners by that much.
const F = (role, d, o = {}) => ({ kind: "form", role, d, ...o });
const S = (role, d, w, o = {}) => ({ kind: "form", role, d, w, ...o });
const D = (role, d, o = {}) => ({ kind: "detail", role, d, ...o });
const H = (d, o = {}) => ({ kind: "hole", d, ...o });
const HS = (d, w, o = {}) => ({ kind: "hole", d, w, ...o });
// A bright mark on a form, filled or stroked.
const M = (d, o = {}) => F("w", d, o);
const MS = (d, w, o = {}) => S("w", d, w, o);

const GAP = 2;
const glint = (x, y, r) => F("b", spark(x, y, r), { t: T.gold, gap: GAP });

// A cut stone: a facet per edge, lit from the top left, round a pale table, with a sheen on the finer ones.
const sheen = D("w", "M2 36L32 6H39L9 36zM15 40L45 10H49L19 40z", { fade: 0.85 });
function stone(points, table = 0.52, ease = 4, shiny = false) {
  const n = points.length, x = points.reduce((s, p) => s + p[0], 0) / n, y = points.reduce((s, p) => s + p[1], 0) / n;
  const inner = points.map(([a, b]) => [x + (a - x) * table, y + (b - y) * table]);
  const facets = points.map((p, i) => {
    const j = (i + 1) % n, q = points[j], lit = -((p[0] + q[0]) / 2 - x) * 0.55 - ((p[1] + q[1]) / 2 - y) * 0.83;
    return lit > 5 ? D("l", `M${[p, q, inner[j], inner[i]].map(v => v.map(f).join(" ")).join("L")}z`) : lit > -9 ? null : D("s", `M${[p, q, inner[j], inner[i]].map(v => v.map(f).join(" ")).join("L")}z`);
  }).filter(Boolean);
  return [F("b", soft(points, ease)), ...facets, F("p", soft(inner, ease * 0.5)), ...(shiny ? [sheen] : [])];
}
const lozenge = [[24, 4], [36, 15.500], [36, 32.500], [24, 44], [12, 32.500], [12, 15.500]];
const twinkle = (x, y) => S("l", `M${x} ${y - 5.500}V${y - 3.500}M${x} ${y + 3.500}V${y + 5.500}M${x - 5.500} ${y}H${x - 3.500}M${x + 3.500} ${y}H${x + 5.500}`, 2.400, { t: T.sky, gap: 1.200 });

// The Nitro wheel, the same for every tenure: only its metal changes.
const WHEEL = "M4.500 7.500H28C37 7.500 44 15 44 24C44 33 36.500 40.300 27.500 40.300C19.500 40.300 13.500 35.700 11.400 29.600Q11 28.500 9.900 28.500H9Q7.800 28.500 7.500 27.300L6.100 21Q5.800 19.500 7.300 19.500H10.300Q11.300 19.500 11.700 18.600L12.200 17.500Q12.800 16 11.300 16H6.200Q5 16 4.700 14.800L3.200 9Q2.900 7.500 4.500 7.500z";
const hub = [F("d", circle(27.300, 24, 8.600)), F("l", circle(27.300, 24, 4))];
const wheel = [F("b", WHEEL), D("l", "M0 21L48 8V15L0 28z"), D("s", "M0 43L48 30V50H0z"), ...hub];
const opal = [F("b", WHEEL), ...T.opal.bands.map((c, i) => D("c", `M0 ${[0, 14, 18, 23.500, 27, 29.500][i]}L48 ${[-13, 1, 5, 10.500, 14, 16.500][i]}V${[1, 5, 10.500, 14, 16.500, 24][i]}L0 ${[14, 18, 23.500, 27, 29.500, 37][i]}z`, { t: { c } })), F("d", circle(27.300, 24, 8.600)), F("p", circle(27.300, 24, 4))];

// HypeSquad's wings, alone under the star and as the crest in each house.
const wings = (x = 24, y = 27, k = 1) => soft([[4, 13], [20.500, 23.500], [24, 30.500], [27.500, 23.500], [44, 13], [37, 27.300], [42.500, 27.800], [24, 41], [5.500, 27.800], [11, 27.300]].map(([a, b]) => [x + (a - 24) * k, y + (b - 27) * k]), [3, 5, 2.500, 5, 3, 2, 2.500, 4, 2.500, 2].map(v => v * k));
const hand = (k = 1) => { const at = (a, b) => `${f(24 + (a - 24) * k)} ${f(24 + (b - 24) * k)}`; return [`M${at(8, 25)}L${at(17.500, 18.600)}C${at(21.300, 16)} ${at(25.500, 15.600)} ${at(28.800, 18)}`, `M${at(40, 23)}L${at(30.500, 29.400)}C${at(26.700, 32)} ${at(22.500, 32.400)} ${at(19.200, 30)}`]; };
const net = golden => [
  F(golden ? "l" : "b", "M33 4.500C40 9 44 16.500 44 24.500C44 33 38.500 40.500 32 40.500C29 40.500 27.800 38 29 36.200C31 33.500 31 31.500 28 30L19 25z"),
  F(golden ? "b" : "l", "M19 7.800C23.500 3.500 30.500 3 34 6.500C37.500 10 36.500 16.500 32.200 20.700C28 25 21.500 25.700 18.200 22.400C14.700 19 15 12 19 7.800z"),
  ...(golden ? [D("w", "M25 0H28L24.500 30H21z"), D("w", "M30 0H34.500L30 30H26z")] : []),
  S(golden ? "b" : "l", "M6.800 39.300L19 23", 5),
];
const brace = "M17.800 15.800H22V18.500C21.500 21 20 22.800 18 24C20 25.200 21.500 27 22 29.500V32.200H17.800C17.500 28.500 15.500 26.300 11.800 26V22C15.500 21.700 17.500 19.600 17.800 15.800z";
// Drawn by its points, so the light stays upright however a leaf is turned.
const leaf = (x, y, w, h, turn, side) => { const a = turn * Math.PI / 180, at = (u, v) => `${f(24 + side * (x + u * Math.cos(a) - v * Math.sin(a) - 24))} ${f(y + u * Math.sin(a) + v * Math.cos(a))}`; return `M${at(0, -h)}C${at(w * 1.100, -h * 0.650)} ${at(w * 1.200, h * 0.500)} ${at(0, h)}C${at(-w * 1.200, h * 0.500)} ${at(-w * 1.100, -h * 0.650)} ${at(0, -h)}z`; };
const laurel = [1, -1].flatMap(side => [
  ...[[17, 9.800, 5, 7.300, 42], [8.300, 15.500, 4.600, 7, -8], [7.600, 25, 4.600, 7.200, -38], [10, 33.300, 4.400, 7.400, -68]].map(v => F("b", leaf(...v, side))),
  S("b", side > 0 ? "M13 14.500C9.800 20 10 27 13.500 32C16 35.500 20 37.800 24 37.800M13.500 42C17 39.400 20.500 38 24 38" : "M35 14.500C38.200 20 38 27 34.500 32C32 35.500 28 37.800 24 37.800M34.500 42C31 39.400 27.500 38 24 38", 3.600),
]);
const gem = ring(8, 24, 24, 19);
const crystal = (x, y, k, at, gap) => { const p = [[0, -11.500], [5.500, -5], [5.500, 7], [0, 11.500], [-5.500, 7], [-5.500, -5]].map(([a, b]) => [x + a * k, y + b * k]); return [F("b", soft(p, 2.600 * k), { at, gap }), D("s", `M${x} ${y - 14 * k}H${x + 9 * k}V${y + 14 * k}H${x}z`, { at }), D("l", `M${[[x, y - 14 * k], [x + 8 * k, y - 5 * k], [x, y - 1.500 * k], [x - 8 * k, y - 5 * k]].map(v => v.map(f).join(" ")).join("L")}z`, { at })]; };

// The pieces Discord levels up by rarity; each is one object in a metal, the metals Nitro's tenure uses for the same rarities.
const PIECES = {
  gifting: [S("s", "M24 15C20.500 6 11.500 6.500 12.500 11.500C13.300 15 19 15.500 24 15.500C29 15.500 34.700 15 35.500 11.500C36.500 6.500 27.500 6 24 15z", 4), F("b", rect(7.500, 25.500, 33, 17.500, [2.500, 2.500, 7, 7])), D("p", "M21 20H27V46H21z"), F("b", rect(4.500, 14.500, 39, 9, 4)), D("l", "M0 10H48V30H0z"), D("p", "M21 10H27V26H21z")],
  account_age: [S("l", "M24 19V14.500", 4.200), F("b", "M24 2.500C28.500 6.800 28.500 11.500 24 11.500C19.500 11.500 19.500 6.800 24 2.500z", { t: T.gold }), F("b", rect(6, 19, 36, 24, 8)), D("l", "M0 10H48V27.500C45 27.500 44.500 31.500 40.500 31.500C36 31.500 36.500 27.500 32.500 27.500C28.500 27.500 28.500 31.500 24 31.500C19.500 31.500 19.500 27.500 15.500 27.500C11.500 27.500 12 31.500 7.500 31.500C3.500 31.500 3 27.500 0 27.500z")],
  streaming: [S("s", "M16.500 6L24 13.500L31.500 6", 4), F("b", rect(4, 13, 40, 29, 11)), D("l", "M2 44L36 10H0V44z"), M(soft([[19.500, 19.500], [33, 27.500], [19.500, 35.500]], 3.200))],
  game_time: [F("l", "M13 12H35C35 19 29.500 21 28 24C29.500 27 35 29 35 36H13C13 29 18.500 27 20 24C18.500 21 13 19 13 12z"), D("b", "M10 17H38C36 21 30 22 24 25C18 22 12 21 10 17z"), D("b", "M10 40C11 34 18 31 24 31C30 31 37 34 38 40z"), F("b", rect(8, 4, 32, 7.500, 3.700)), F("b", rect(8, 36.500, 32, 7.500, 3.700))],
  game_variety: [F("b", soft([[24, 2.500], [43, 13], [43, 35], [24, 45.500], [5, 35], [5, 13]], 8)), D("l", "M24 0L48 10.500L24 24L0 10.500z"), D("s", "M24 24L48 10.500V48H24z"), F("s", "M24 10c3 0 4.800 1.200 4.800 2.800s-1.800 2.800-4.800 2.800s-4.800-1.200-4.800-2.800s1.800-2.800 4.800-2.800z"), M(circle(11, 24.500, 2.400)), M(circle(18, 35.500, 2.400)), M(circle(30.300, 35.300, 2.300)), M(circle(33.700, 29.600, 2.300)), M(circle(37.100, 23.900, 2.300))],
};
const RARITY = [["common", "Common", "bronze"], ["rare", "Rare", "platinum"], ["epic", "Epic", "diamond"], ["mythic", "Mythic", "opal"]];

const brilliant = [F("b", soft([[15, 11], [34, 11], [41, 18.500], [24.500, 42], [8, 18.500]], [3, 3, 3, 3.500, 3])), D("l", "M15 10L18.500 18.500H6V10z"), D("l", "M34 10L30.500 18.500H43V10z"), D("s", "M15 10H34L30.500 18.500L24.500 12L18.500 18.500z"), D("p", "M18.500 18.500H30.500L24.500 44z"), D("s", "M30.500 18.500H44L24.500 44z", { fade: 0.55 }), F("p", "M19 18.500H30L24.500 40z"), sheen];

// id, name, tone, layers, and the part of the grid it fills. Ids are Discord's own where its client names them.
const badges = [
  ["Discord's people", [
    ["staff", "Discord Staff", T.indigo, [S("l", "M7.500 14L11 10.500M10.500 13L30 34", 4.200), F("l", soft([[26, 32.500], [29.300, 29.500], [34.500, 33], [38.500, 38], [33.700, 42], [29.500, 38]], 2)), S("b", "M11.500 38.500L32 17.500", 5, { gap: GAP }), S("b", "M11.300 38.700L14.300 35.600", 6.800), F("b", soft([[22.500, 4.500], [33.500, 11.500], [35.500, 9.800], [39.200, 13.500], [38, 16], [42.500, 20.500], [37.500, 25.500], [32.500, 21], [28, 17]], [2, 2, 2, 2, 2, 2.500, 2.500, 2, 5]))], "3 2.5 42 42"],
    ["partner", "Partnered Server Owner", T.indigo, [S("l", hand()[0], 8), S("b", hand()[1], 8)], "3 3 42 42"],
    ["certified_moderator", "Moderator Programs Alumni", T.orange, [F("b", "M14.600 6H31.400Q33 6 33.400 7.400C34.300 10.300 36 12 38.600 12.800Q40 13.200 40 14.600V19C40 29 33.500 36 24.200 40.900Q23 41.500 21.800 40.900C12.500 36 6 29 6 19V14.600Q6 13.200 7.400 12.800C10 12 11.700 10.300 12.600 7.400Q13 6 14.600 6z"), D("s", "M23 0H48V48H23z"), M("M23 12.500H18.300Q17.300 12.500 17 13.500C16.500 15.300 15.300 16.400 13.500 17Q12.400 17.400 12.500 18.600C13 25.500 17 30.700 23 34.500z")], "2 2.7 42 42"],
    ["bug_hunter_level_1", "Bug Hunter", T.green, net(false), "2.5 1 43 43"],
    ["bug_hunter_level_2", "Golden Bug Hunter", T.gold, net(true), "2.5 1 43 43"],
    ["active_developer", "Active Developer", T.green, [F("b", soft([[13.500, 8.500], [34.500, 8.500], [39.500, 13.500], [39.500, 34.500], [34.500, 39.500], [13.500, 39.500], [8.500, 34.500], [8.500, 13.500]], 4)), M(brace, { r: 1.200 }), M(brace, { r: 1.200, at: "translate(48 0) scale(-1 1)" })], "6 6 36 36"],
    ["verified_developer", "Early Verified Bot Developer", T.blue, [F("b", soft([[14, 6.500], [34, 6.500], [44.500, 24], [34, 41.500], [14, 41.500], [3.500, 24]], 5)), MS("M16.500 17.800L10.800 24L16.500 30.200M31.500 17.800L37.200 24L31.500 30.200M26.300 15.800L21.700 32.200", 4)], "3 3 42 42"],
    ["early_supporter", "Early Supporter", T.wumpus, [
      F("b", rect(4.300, 28, 5, 12, 1.800), { t: T.orange }), F("b", "M14 16H39V31Q39 36.500 33.500 36.500H15Q9 36.500 9 30z"), F("p", rect(25.500, 21, 16.500, 10.500, 5)), S("b", "M31.800 28H33.800M38 28H38.800", 1.700), F("w", circle(20.500, 25.300, 2.300), { t: { w: "#1b1d3a" } }),
      F("b", "M40 15.500C35 10.500 28.500 7.800 21 7.800C10 7.800 2 15 2 24C2 28.500 5 31.800 9.300 31.800C13.600 31.800 15 27.500 16.200 23.500C17.200 20 18.800 18 22 18H40z", { t: T.helmet }), D("b", "M19 6C28 7.500 33.500 11 35.500 17H30.500C28.500 12 24.500 9.300 17.500 8.500z", { t: T.orange }),
      F("l", "M18.300 18.400C17.400 18.400 17.300 17.700 18 17.100C21 14.700 27 14 33 14.200C38.500 14.400 43.500 15.500 46.300 17.300C47 17.800 46.900 18.400 46 18.400z", { t: T.slate }), F("l", circle(6.700, 23.800, 4.600), { t: T.slate }), F("b", circle(6.700, 23.800, 2.700), { t: T.orange })], "1.5 1 46 46"],
  ]],
  ["HypeSquad", [
    ["hypesquad", "HypeSquad Events", T.gold, [F("b", wings()), F("b", star(24, 10.200, 7, 1.800))], "3 2 42 42"],
    ["hypesquad_house_1", "HypeSquad Bravery", T.violet, [F("b", soft([[7.500, 5.500], [40.500, 5.500], [40.500, 30], [24, 42.500], [7.500, 30]], [5, 5, 5, 4.500, 5])), M(wings(24, 23.500, 0.640))], "3 3 42 42"],
    ["hypesquad_house_2", "HypeSquad Brilliance", T.coral, [F("b", circle(24, 24, 19)), M(wings(24, 25, 0.620))], "3 3 42 42"],
    ["hypesquad_house_3", "HypeSquad Balance", T.teal, [F("b", soft([[24, 2], [46, 24], [24, 46], [2, 24]], 5)), M(wings(24, 25.500, 0.620))], "3 3 42 42"],
  ]],
  ["Nitro, by how long", [
    ["premium", "Nitro", T.slate, [S("b", "M12.500 11.700H30", 4.800), S("b", "M9.500 18.700H24M3.500 18.700H4.300M12 25H24", 3), F("b", circle(30.500, 24.700, 15.500)), M(circle(30.500, 24.700, 9.200)), F("l", soft(ring(6, 30.500, 24.700, 6.300, 0), 1.800), { t: T.silver })], "1.5 1.7 45 45"],
    ["premium_tenure_1_month_v2", "Bronze, 1 month", T.bronze, wheel, "1.6 2 44 44"],
    ["premium_tenure_3_month_v2", "Silver, 3 months", T.silver, wheel, "1.6 2 44 44"],
    ["premium_tenure_6_month_v2", "Gold, 6 months", T.gold, wheel, "1.6 2 44 44"],
    ["premium_tenure_12_month_v2", "Platinum, 1 year", T.platinum, wheel, "1.6 2 44 44"],
    ["premium_tenure_24_month_v2", "Diamond, 2 years", T.diamond, wheel, "1.6 2 44 44"],
    ["premium_tenure_36_month_v2", "Emerald, 3 years", T.emerald, wheel, "1.6 2 44 44"],
    ["premium_tenure_60_month_v2", "Ruby, 5 years", T.ruby, wheel, "1.6 2 44 44"],
    ["premium_tenure_72_month_v2", "Opal, 6 years", T.opal, opal, "1.6 2 44 44"],
  ]],
  ["Server boosting, by how long", [
    ["guild_booster_lvl1", "1 month", T.pink, stone([[24, 4], [46, 41], [2, 41]], 0.440, 5)],
    ["guild_booster_lvl2", "2 months", T.pink, stone([[24, 2.500], [45.500, 24], [24, 45.500], [2.500, 24]], 0.520, 4.500)],
    ["guild_booster_lvl3", "3 months", T.pink, stone(lozenge, 0.520), "3 3 42 42"],
    ["guild_booster_lvl4", "6 months", T.pink, stone(ring(6, 24, 24, 19.500), 0.620, 4, true), "3 3 42 42"],
    ["guild_booster_lvl5", "9 months", T.pink, stone([[11.500, 6.500], [36.500, 6.500], [41.500, 11.500], [41.500, 36.500], [36.500, 41.500], [11.500, 41.500], [6.500, 36.500], [6.500, 11.500]], 0.620, 4, true), "3 3 42 42"],
    ["guild_booster_lvl6", "1 year", T.pink, [F("b", star(24, 25, 20, 3.500)), D("l", "M-6 48L44 -2H-6z"), F("p", star(24, 25, 11, 2)), sheen, glint(9.500, 9, 6), twinkle(37.500, 37)], "3 3 42 42"],
    ["guild_booster_lvl7", "1 year 3 months", T.pink, [...stone(lozenge, 0.520, 4, true), glint(9, 9, 6), twinkle(38, 38)], "3 3 42 42"],
    ["guild_booster_lvl8", "1 year 6 months", T.pink, [...stone(ring(6, 24, 24, 19), 0.620, 4, true), glint(8.500, 8.500, 6), twinkle(37.800, 38)], "3 3 42 42"],
    ["guild_booster_lvl9", "2 years", T.pink, [...brilliant, glint(7.500, 9.500, 6), glint(39, 36.500, 5.500), twinkle(10.500, 36)], "2.5 3 43 43"],
  ]],
  ["Collected", [
    ["quest_completed", "Completed a Quest", T.laurel, laurel, "1 0.5 46 46"],
    ["orb_profile_badge", "Orbs Apprentice", T.orb, [F("d", soft(gem, 3)), ...T.orb.facets.map((c, i) => D("c", `M24 24L${gem[i].map(f).join(" ")}L${gem[(i + 1) % 8].map(f).join(" ")}z`, { t: { c } })), F("d", soft([[24, 9.500], [38.500, 24], [24, 38.500], [9.500, 24]], 2.500)), D("s", "M24 0V24H48V0z"), M(spark(24, 24, 9))], "4 4 40 40"],
    ["orb_void", "Orb Void", T.violet, [S("b", orbit(0, 360), 4.400, { t: T.orange }), F("b", circle(24, 24, 14.500), { gap: GAP }), HS(orbit(10, 170), 4.400 + GAP * 2), S("b", orbit(-25, 205), 4.400, { t: T.orange }), F("l", spark(39.500, 36.500, 6), { t: T.orange })]],
    ["legacy_username", "Originally known as", T.teal, [F("b", circle(24, 24, 20.500)), MS("M21.800 14.500L18.700 33.500M30.300 14.500L27.200 33.500M14.800 20H34.500M13.500 28H33.200", 3.400)]],
    ["april_fools_2026", "April Fools 2026", T.violet, [F("b", "M23 33H10C10.500 28 10.500 24 9 21.500C7.800 19.500 6 19.500 4.500 20.500C4.500 12.500 10 8.500 15.500 11C21 13.500 23 23 23 33z", { t: T.coral }), F("b", "M25 33H38C37.500 28 37.500 24 39 21.500C40.200 19.500 42 19.500 43.500 20.500C43.500 12.500 38 8.500 32.500 11C27 13.500 25 23 25 33z", { t: T.coral }), F("b", "M17 33C17 22 19 13.500 24 6.500C29 13.500 31 22 31 33z", { gap: GAP }), F("b", circle(24, 6.800, 3.800), { t: T.gold }), F("b", circle(5.500, 21.500, 3.800), { t: T.gold }), F("b", circle(42.500, 21.500, 3.800), { t: T.gold }), F("b", rect(8.500, 34.500, 31, 9, 4.500), { t: T.gold })]],
  ]],
  ...[["gifting", "Gifting Nitro"], ["account_age", "Account age"], ["streaming", "Streaming"], ["game_time", "Game time"], ["game_variety", "Game variety"]].map(([id, name]) => [name, RARITY.map(([key, label, metal]) => [`${id}_${key}`, label, T[metal], PIECES[id]])]),
  ["Beside a server's name", [
    ["server_verified", "Verified", T.green, [F("b", seal), MS("M16.300 24.800L21.700 30L31.700 19", 4.800)]],
    ["server_partnered", "Partnered", T.indigo, [F("b", seal), MS(hand(0.620).join(""), 4.900)]],
    ["server_boost_1", "Boost level 1", T.pink, crystal(24, 24, 1.900)],
    ["server_boost_2", "Boost level 2", T.pink, [...crystal(13.500, 27.500, 1.350, "rotate(-10 13.5 42)"), ...crystal(31.500, 23, 1.750, "rotate(9 31.5 42)")]],
    ["server_boost_3", "Boost level 3", T.pink, [...crystal(9, 30, 1.100, "rotate(-12 9 42)"), ...crystal(39, 30, 1.100, "rotate(12 39 42)"), ...crystal(24, 23.500, 1.800)]],
  ]],
];

const all = badges.flatMap(([, list]) => list);

// `pre` keeps ids apart when one page draws a badge twice.
function draw(id, pre = id) {
  const [, name, base, layers, box = "0 0 48 48"] = all.find(b => b[0] === id);
  let defs = "", body = "", form = null, n = 0;
  const lit = new Map();
  const ink = layer => {
    const color = (layer.t || base)[layer.role];
    if (!Array.isArray(color)) return color;
    const key = color.join();
    if (!lit.has(key)) {
      lit.set(key, `url(#${pre}-${n})`);
      defs += `<linearGradient id="${pre}-${n++}" gradientUnits="userSpaceOnUse" x1="0" y1="4" x2="0" y2="44"><stop stop-color="${color[0]}"/><stop offset="1" stop-color="${color[1]}"/></linearGradient>`;
    }
    return lit.get(key);
  };
  const paint = (layer, fill, extra = 0) => {
    const at = layer.at ? ` transform="${layer.at}"` : "", line = (layer.w || 0) + (layer.r || 0) + extra;
    return `<path d="${layer.d}" fill="${layer.w ? "none" : fill}"${line ? ` stroke="${fill}" stroke-width="${f(line)}" stroke-linecap="round" stroke-linejoin="round"` : ""}${layer.fade ? ` opacity="${layer.fade}"` : ""}${at}/>`;
  };
  const cut = (layer, extra) => {
    defs += `<mask id="${pre}-${n}" maskUnits="userSpaceOnUse" x="0" y="0" width="48" height="48"><path fill="#fff" d="M0 0H48V48H0z"/>${paint(layer, "#000", extra)}</mask>`;
    body = `<g mask="url(#${pre}-${n++})">${body}</g>`;
  };
  for (const layer of layers) {
    if (layer.kind === "hole") cut(layer);
    else if (layer.kind === "form") {
      if (layer.gap) cut(layer, layer.gap * 2);
      body += paint(layer, ink(layer));
      form = layer;
    } else {
      defs += `<clipPath id="${pre}-${n}"><path d="${form.d}"${form.at ? ` transform="${form.at}"` : ""}/></clipPath>`;
      body += `<g clip-path="url(#${pre}-${n++})">${paint(layer, ink(layer))}</g>`;
    }
  }
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="${box}" role="img" aria-label="${name}"><defs>${defs}</defs>${body}</svg>`;
}

const api = { badges, all, draw };
if (typeof module !== "undefined") module.exports = api; else window.Badges = api;
