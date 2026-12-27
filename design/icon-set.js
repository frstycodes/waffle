// Waffle's own icons: solid pieces on a 24 grid, 1.5 apart, and the hover motion of each piece.
// Every icon is { id, name, group, says, body, cut?, top?, hole?, wrap?, on?, a }. `body` is drawn, `cut` is taken out of it,
// `badge` names its corner marks, `top` sits over it (`hole` is taken out of that), `on` lists its other states, `wrap` names one part that carries all three. `a` moves parts by name.
const n = v => +v.toFixed(3);
// A corner that eases into its edges (longer than a circular arc, same depth), shared by rects and polygons.
const reach = 1.35, pull = r => p => Math.max(0, (2.343 * r - p) / 3);
function sq(x, y, w, h, r) {
  const p = Math.min(reach * r, w / 2, h / 2), q = pull(Math.min(r, w / 2, h / 2))(p), X = x + w, Y = y + h;
  return `M${n(x + p)} ${n(y)}H${n(X - p)}C${n(X - q)} ${n(y)} ${n(X)} ${n(y + q)} ${n(X)} ${n(y + p)}V${n(Y - p)}C${n(X)} ${n(Y - q)} ${n(X - q)} ${n(Y)} ${n(X - p)} ${n(Y)}H${n(x + p)}C${n(x + q)} ${n(Y)} ${n(x)} ${n(Y - q)} ${n(x)} ${n(Y - p)}V${n(y + p)}C${n(x)} ${n(y + q)} ${n(x + q)} ${n(y)} ${n(x + p)} ${n(y)}Z`;
}
// Points as [x, y, how far the corner reaches along its edges].
function poly(...pts) {
  return pts.map(([x, y, r = 1.6], i) => {
    const at = (o) => { const d = Math.hypot(o[0] - x, o[1] - y), t = Math.min(r, d / 2); return [x + (o[0] - x) / d * t, y + (o[1] - y) / d * t]; };
    const a = at(pts[(i + pts.length - 1) % pts.length]), b = at(pts[(i + 1) % pts.length]), k = 0.28;
    const c = (e) => `${n(x + (e[0] - x) * k)} ${n(y + (e[1] - y) * k)}`;
    return `${i ? "L" : "M"}${n(a[0])} ${n(a[1])}C${c(a)} ${c(b)} ${n(b[0])} ${n(b[1])}`;
  }).join("") + "Z";
}
const P = (d, more = "") => `<path d="${d}" fill="currentColor" ${more}/>`;
const L = (d, w = 2.25, more = "") => `<path d="${d}" fill="none" stroke="currentColor" stroke-width="${w}" stroke-linecap="round" stroke-linejoin="round" ${more}/>`;
const D = (d, w = 2.25) => L(d, w, 'pathLength="1" stroke-dasharray="1 2"');
const C = (x, y, r) => `<circle cx="${x}" cy="${y}" r="${r}" fill="currentColor"/>`;
const Q = (...a) => P(sq(...a));
// Outer group: the pose of the icon's state. Inner group: the hover, so either can move without disturbing the other.
const G = (part, ...kids) => `<g data-s="${part}"><g data-p="${part}">${kids.join("")}</g></g>`;
// A shape per state, in the order of `on` (empty keeps the first). All need the same commands, so every number can travel.
const shapes = (a, b) => `data-a="${a}" data-b="${[b].flat().join("|")}"`;
const V = (a, b, w = 2.25) => L(a, w, shapes(a, b));
const VP = (a, b) => P(a, shapes(a, b));
const flip = (d, fx, fy) => { let i = 0; return d.replace(/-?[\d.]+/g, v => i++ % 2 ? (fy ? n(24 - v) : v) : (fx ? n(24 - v) : v)); };
const HALF = (a, b) => `<path d="${a}" ${shapes(a, b)} fill="currentColor" stroke="currentColor" stroke-width="2.6" stroke-linejoin="round"/>`;
const eye = x => [V(`M${x} 9.1L${x} 9.9`, ["", `M${x - 1.5} 8L${x + 1.5} 11`], 2.5), V(`M${x} 9.1L${x} 9.9`, ["", `M${x + 1.5} 8L${x - 1.5} 11`], 2.5)];
const corner = (fx, fy) => V(...["M3.2 8.8L3.2 7.2C3.2 5 5 3.2 7.2 3.2L8.8 3.2", "M3.2 8.8L4.8 8.8C7 8.8 8.8 7 8.8 4.8L8.8 3.2"].map(d => flip(d, fx, fy)));
const T = (transform, ...kids) => `<g transform="${transform}">${kids.join("")}</g>`;

const HANDSET = "M12 7.7c-4.1 0-7.8 1.5-9.6 3.7-1.1 1.3-1 3.4-.2 4.8.4.8 1.3 1.1 2.1.9l3.2-.9c.8-.2 1.4-1 1.4-1.8v-1.6c2-.6 4.2-.6 6.2 0v1.6c0 .8.6 1.6 1.4 1.8l3.2.9c.8.2 1.7-.1 2.1-.9.8-1.4.9-3.5-.2-4.8C19.8 9.2 16.1 7.7 12 7.7Z";
const SHOULDERS = "M1.9 19.3c0-3.4 2.8-5.6 6.7-5.6s6.7 2.2 6.7 5.6c0 1.4-.9 2.3-2.3 2.3H4.2c-1.4 0-2.3-.9-2.3-2.3Z";
const RIBBON = poly([6.1, 3.1, 2.2], [17.9, 3.1, 2.2], [17.9, 20.500, 1], [12, 16.300, 1], [6.1, 20.500, 1]);
const FLAP = "M2 10.900H22v3.900c0 4-2 6-6 6H8c-4 0-6-2-6-6Z";
const LOCK = "M16 16.500V14.600a2.200 2.200 0 0 1 4.400 0V16.500", GEAR = () => T("translate(18.300 18) scale(.4) translate(-12 -12)", P(gear + hole(12, 12, 3.4), 'fill-rule="evenodd"'));
const ALERT = poly([18.2, 13.200, 1.900], [23.500, 22.600, 2.100], [12.900, 22.600, 2.100]), BUBBLE = sq(13.2, 14.200, 9.800, 7.200, 2.700) + poly([13.6, 18.500, .4], [18.2, 20.800, .4], [13.9, 23.400, 1.200]), VEIL = "M12.600 18.600C14 16.200 15.900 15 18.100 15s4.100 1.200 5.500 3.600C22.200 21 20.300 22.200 18.100 22.200S14 21 12.600 18.600Z", FILM = sq(11.8, 15.2, 7.200, 7.200, 2.200) + poly([19.900, 18.2, .5], [23, 16.300, 1], [23, 21.300, 1], [19.900, 19.400, .5]);
// Corner marks, hidden until a state scales them in. `cut` keeps the family's gap round them.
const BADGE = {
  lock: { cut: G("lock", Q(13.8, 15.8, 8.8, 6.800, 2.2), L(sq(13.8, 15.8, 8.8, 6.800, 2.2), 3), L(LOCK, 4.7)), get top() { return G("lock", Q(13.8, 15.8, 8.8, 6.800, 2.2), L(LOCK, 1.7)); } },
  mark: { cut: G("mark", L("M18.500 14.700V22.300M14.700 18.500H22.300", 5.4)), top: G("mark", L("M18.500 14.700V22.300M14.700 18.500H22.300")) },
  gear: { cut: G("gear", C(18.3, 18, 5.700)), get top() { return G("gear", GEAR()); } },
  alert: { cut: G("alert", L(ALERT, 3), P(ALERT)), get top() { return G("alert", P(ALERT + sq(17.45, 16.7, 1.500, 2.700, .7) + hole(18.2, 20.800, .85), 'fill-rule="evenodd"')); } },
  veil: { cut: G("veil", L(VEIL, 3), P(VEIL)), get top() { return G("veil", P(VEIL + hole(18.1, 18.600, 1.500), 'fill-rule="evenodd"') + L("M14.300 23.200 21.900 14", 1.500)); } },
  bubble: { cut: G("bubble", L(BUBBLE, 3), P(BUBBLE)), top: G("bubble", P(BUBBLE)) },
  film: { cut: G("film", L(FILM, 3), P(FILM)), top: G("film", P(FILM)) },
};
const HIDDEN = { lock: "s0", mark: "s0", gear: "s0", alert: "s0", veil: "s0", bubble: "s0", film: "s0" }, CORNER = { lock: [18.2, 19], mark: [18.5, 18.5], gear: [18.3, 18], alert: [18.2, 19], veil: [18.1, 18.6], bubble: [18.2, 18.5], film: [17.5, 18.8] };
const ZED = "M16 3H21.500L16 9.200H21.500";
const RING = "M14.6 2.7C18.2 3.2 20.8 5.8 21.3 9.4";
const TIP = "M17.600 6 20.400 8.600M20.400 3.400V8.600H15.200";
const PAGE = "M12.750 5.800v14.700c1.850-1.500 4.350-2.200 7.250-2.200 1.300 0 2.200-.9 2.200-2.200V6c0-1.300-.9-2.200-2.200-2.200-3 0-5.500.6-7.250 2Z";
const HEART = "M12 21.2c-.5 0-1-.2-1.5-.5C6.300 17.700 2 14.100 2 9.200 2 5.800 4.500 3.200 7.700 3.200c1.700 0 3.300.8 4.300 2.100 1-1.300 2.600-2.100 4.300-2.100C19.500 3.200 22 5.800 22 9.200c0 4.900-4.300 8.500-8.500 11.500-.5.300-1 .5-1.500.5Z";
const star = (cx, cy, R, r, k) => poly(...Array.from({ length: 10 }, (_, i) => { const a = -Math.PI / 2 + i * Math.PI / 5, d = i % 2 ? r : R; return [cx + Math.cos(a) * d, cy + Math.sin(a) * d, i % 2 ? .8 : k]; }));
const STAR = star(12, 12.600, 9.700, 4.700, 1.2);
// A square whose corners can round all the way to a circle.
const rr = (at, size, p, c) => { const x = at, X = at + size, q = n(p * c), a = n(x + p), b = n(X - p), lo = n(x + q), hi = n(X - q); return `M${a} ${x}L${b} ${x}C${hi} ${x} ${X} ${lo} ${X} ${a}L${X} ${b}C${X} ${hi} ${hi} ${X} ${b} ${X}L${a} ${X}C${lo} ${X} ${x} ${hi} ${x} ${b}L${x} ${a}C${x} ${lo} ${lo} ${x} ${a} ${x}Z`; };
const gear = (() => {
  const pts = [], step = Math.PI / 4;
  for (let i = 0; i < 8; i++) for (const [o, r, k] of [[-.27, 7.7, 1], [-.185, 10.4, 1.5], [.185, 10.4, 1.5], [.27, 7.7, 1]]) { const a = i * step + o; pts.push([12 + Math.cos(a) * r, 12 + Math.sin(a) * r, k]); }
  return poly(...pts);
})();
const hole = (x, y, r) => `M${x - r} ${y}a${r} ${r} 0 1 0 ${r * 2} 0a${r} ${r} 0 1 0 ${-r * 2} 0Z`;

// A part's motion: d ms, w wait, o the point it turns and scales about, then keyframes "percent x y r(otate) s sx sy
// k(skew X) j(skew Y) o(pacity) d(ash offset) ~curve to the next".
const ICONS = [
  // Channels
  { id: "hashtag", name: "Text channel", group: "Channels", badge: ["lock", "alert", "bubble", "veil"], says: "The bars slide through each other and click back",
    body: G("a", L("M4.4 8.700H20.6")) + G("b", L("M3.400 15.300H19.600")) + G("c", L("M9.900 3.500 7.700 20.500")) + G("d", L("M16.300 3.500 14.100 20.500")),
   
    on: [{ name: "Private channel", says: "A lock grows in and the bars make room for it", to: { lock: "s1" } }, { name: "Age-restricted channel", says: "A warning grows into the corner", to: { alert: "s1" } },
      { name: "Channel with threads", says: "A bubble grows into the corner", to: { bubble: "s1" } }, { name: "Spoiler channel", says: "An eye crossed out grows into the corner", to: { veil: "s1" } }],
    a: { a: { d: 460, k: ["0", "38 x2.4", "72 x-.5", "100"] }, b: { d: 460, k: ["0", "38 x-2.4", "72 x.5", "100"] }, c: { d: 460, w: 50, k: ["0", "38 x-.23 y1.8", "72 x.06 y-.4", "100"] }, d: { d: 460, w: 50, k: ["0", "38 x.23 y-1.8", "72 x-.06 y.4", "100"] } } },
  { id: "voice", name: "Voice channel", group: "Channels", badge: ["lock", "alert", "film", "veil"], says: "The cone thumps and pushes its waves out",
    body: G("cone", P(poly([2.2, 8.7, 1.8], [6.4, 8.7, 1.2], [12.2, 3.6, 2], [12.2, 20.4, 2], [6.4, 15.3, 1.2], [2.2, 15.3, 1.8]))) + G("w1", V("M15.5 8.9C17.06 10.6 17.06 13.4 15.5 15.1", "M15.8 9.2C17.6 11 19.6 13 21.4 14.8")) + G("w2", V("M18.7 5.7C21.98 9 21.98 15 18.7 18.3", "M21.4 9.2C19.6 11 17.6 13 15.8 14.8")),
    on: [{ name: "Muted", says: "The two waves straighten into a cross", a: { cone: { d: 440, o: [2, 12], k: ["0", "36 sx.9", "70 sx1.04", "100"] }, w1: { d: 440, o: [18.6, 12], k: ["0", "36 r-14", "70 r5", "100"] }, w2: { d: 440, o: [18.6, 12], k: ["0", "36 r14", "70 r-5", "100"] } } },
      { name: "Private voice", says: "A lock grows into the corner", to: { lock: "s1" } }, { name: "Age-restricted voice", says: "A warning grows into the corner", to: { alert: "s1" } },
      { name: "Voice with video", says: "A camera grows into the corner", to: { film: "s1" } }, { name: "Spoiler channel", says: "An eye crossed out grows into the corner", to: { veil: "s1" } }],
    a: { cone: { d: 520, o: [2, 12], k: ["0", "22 sx.88 sy1.05", "44 sx1.06", "66 sx.96 sy1.02", "100"] }, w1: { d: 440, w: 40, o: [12, 12], k: ["0", "28 x-1.100 s.86", "62 x.8 s1.08", "100"] }, w2: { d: 440, w: 110, o: [12, 12], k: ["0", "28 x-1.600 s.84", "62 x1.100 s1.08", "100"] } } },
  { id: "thread", name: "Thread", group: "Channels", badge: "mark", says: "The thread runs slack, then winds back tight",
    body: Q(4.6, 2.2, 14.8, 4.3, 1.9) + Q(4.6, 17.5, 14.8, 4.3, 1.9) + G("a", D("M7.600 9.800 16.400 8.400", 2)) + G("b", D("M7.600 12.900 16.400 11.500", 2)) + G("c", D("M7.600 16 16.400 14.600C19.300 14.100 21.300 13.200 21.300 11", 2)),
    on: [{ name: "New thread", says: "A plus grows into the corner", to: { mark: "s1" } }],
    a: { a: { d: 480, w: 120, k: ["0", "44 d.55", "100 d0"] }, b: { d: 480, w: 60, k: ["0", "44 d.62", "100 d0"] }, c: { d: 480, k: ["0", "44 d.7", "100 d0"] } } },
  { id: "forum", name: "Forum", group: "Channels", badge: ["lock", "alert", "veil"], says: "One bubble speaks up, the other answers",
    body: G("a", P(sq(1.8, 2.6, 14.4, 11.4, 4.2)), P(poly([2.6, 10, .4], [10.6, 12.6, .4], [3, 18.400, 2.700]))),
    cut: G("b", L(sq(9, 9.700, 13.200, 9.900, 3.900), 3), P(sq(9, 9.7, 13.2, 9.9, 3.9)), L(poly([21.4, 15.5, .4], [13.6, 18.6, .4], [21, 23.500, 2.700]), 3)),
    top: G("b", P(sq(9, 9.7, 13.2, 9.9, 3.9)), P(poly([21.4, 15.5, .4], [13.6, 18.6, .4], [21, 23.500, 2.700]))),
    on: [{ name: "Private forum", says: "A lock grows into the corner", to: { lock: "s1" } }, { name: "Age-restricted forum", says: "A warning grows into the corner", to: { alert: "s1" } }, { name: "Spoiler channel", says: "An eye crossed out grows into the corner", to: { veil: "s1" } }],
    a: { a: { d: 380, o: [3.8, 17], k: ["0", "35 s1.09 r-4", "70 s.98", "100"] }, b: { d: 400, w: 170, o: [20.2, 22], k: ["0", "35 s1.12 r5", "70 s.98", "100"] } } },
  { id: "announce", name: "Announcements", group: "Channels", badge: ["lock", "alert", "veil"], says: "It rears back and shouts",
    body: G("horn", P(poly([9.2, 6.9, .8], [18.4, 2.8, 2.2], [18.4, 18.4, 2.2], [9.2, 14.3, .8])), P(poly([2.2, 6.9, 3], [7.7, 6.9, .7], [7.7, 14.3, .7], [2.2, 14.3, 3])), P(poly([4.6, 15.8, .8], [8.3, 15.8, .8], [9.7, 21.4, 1.5], [6.2, 21.4, 1.5]))) + G("shout", L("M21.500 8.300a4.200 4.200 0 0 1 0 4.600")),
    on: [{ name: "Private news", says: "A lock grows into the corner", to: { lock: "s1" } }, { name: "Age-restricted news", says: "A warning grows into the corner", to: { alert: "s1" } }, { name: "Spoiler channel", says: "An eye crossed out grows into the corner", to: { veil: "s1" } }],
    a: { horn: { d: 540, o: [6, 14], k: ["0", "28 r10 x-1 ~o", "50 r-9 x.8", "66 r-6", "80 r-8", "100"] }, shout: { d: 500, w: 120, o: [14, 10.6], k: ["0", "24 o.35 s.8", "50 o1 s1.18", "74 s.97", "100"] } } },
  { id: "stage", name: "Stage", group: "Channels", badge: "lock", says: "The curtains part and the speaker steps up",
    body: Q(2, 2.4, 20, 3.9, 1.8) + G("l", P("M2.400 7.800H9.900C9.900 13 8.300 16.700 5.100 19.300 3.900 20.200 2.400 19.400 2.400 18Z")) + G("r", P("M21.600 7.800H14.100C14.100 13 15.700 16.700 18.900 19.300 20.100 20.200 21.600 19.400 21.600 18Z")) + G("p", C(12, 16, 1.9), P("M8.300 21.700c.3-1.500 1.800-2.500 3.700-2.500s3.400 1 3.700 2.500Z")),
    on: [{ name: "Private stage", says: "A lock grows into the corner", to: { lock: "s1" } }],
    a: { l: { d: 620, o: [2.4, 8], k: ["0", "18 sx1.24", "52 sx.5", "76 sx.56", "100"] }, r: { d: 620, o: [21.6, 8], k: ["0", "18 sx1.24", "52 sx.5", "76 sx.56", "100"] }, p: { d: 620, o: [12, 21.7], k: ["0", "18 y3 s.7", "52 y-1.600 s1.22", "76 y-1 s1.14", "100"] } } },
  { id: "event", name: "Event", group: "Channels", badge: "mark", says: "The page flips up over its rings and falls back",
    body: L("M7.800 2v3.500M16.200 2v3.500") + Q(2.6, 3.8, 18.8, 5, 2.4) + G("page", P(sq(2.6, 10.3, 18.8, 11.3, 4) + sq(6.4, 13.4, 4.6, 4.600, 1.500), 'fill-rule="evenodd"')),
    on: [{ name: "New event", says: "A plus grows into the corner", to: { mark: "s1" } }, { name: "Cancelled event", says: "The plus turns into a cross", to: { mark: "s1 r45" } }],
    a: { page: { d: 560, o: [12, 10.3], k: ["0", "38 sy.3 k7 ~i", "66 sy1.07 k-1", "84 sy.98", "100"] } } },
  { id: "rules", name: "Rules", group: "Channels", says: "A page turns from right to left",
    body: P("M11.250 5.800v14.700C9.400 19 6.900 18.300 4 18.300c-1.300 0-2.200-.9-2.200-2.200V6c0-1.300.9-2.200 2.200-2.200 3 0 5.500.6 7.250 2Z") + P(PAGE), cut: G("gap", L(PAGE, 2.4)), top: G("leaf", P(PAGE)), rest: { gap: "o0" },
    a: { leaf: { d: 580, o: [12, 13], k: ["0 ~i", "46 sx0 j-12 y-1.500 ~e", "100 sx-1"] }, gap: { d: 580, o: [12, 13], k: ["0 o0 ~i", "46 sx0 j-12 y-1.500 o1 ~e", "100 sx-1 o0"] } } },

  // Voice and video
  { id: "mic", name: "Microphone", group: "Voice and video", says: "The capsule ducks into its cradle and springs back",
    body: G("cap", Q(8.2, 1.8, 7.6, 13, 3.8)) + G("arm", L("M4.800 11.300a7.200 7.200 0 0 0 14.400 0M12 18.700v2.700")),
    on: { name: "Muted", says: "The capsule ducks as the slash is drawn", slash: 1 },
    a: { cap: { d: 460, o: [12, 14.8], k: ["0", "24 y1.5 sy.86 sx1.08", "52 y-1.100 sy1.07 sx.96", "78 y.3", "100"] }, arm: { d: 460, k: ["0", "30 y.9", "58 y-.3", "100"] } } },
  { id: "headphones", name: "Headphones", group: "Voice and video", says: "Stretched open, then clamped on",
    body: G("band", L("M4.400 14.500v-2.700a7.600 7.600 0 0 1 15.200 0v2.700")) + G("l", Q(2, 13.2, 5.8, 8.4, 2.5)) + G("r", Q(16.2, 13.2, 5.8, 8.4, 2.5)),
    on: { name: "Deafened", says: "The cups clamp as the slash is drawn", slash: 1 },
    a: { band: { d: 480, o: [12, 4], k: ["0", "36 sx1.17 sy.94", "62 sx.94 sy1.02", "82 sx1.02", "100"] }, l: { d: 480, o: [5, 13], k: ["0", "36 x-1.4 r9", "62 x.9 r-4", "82 x-.2", "100"] }, r: { d: 480, o: [19, 13], k: ["0", "36 x1.4 r-9", "62 x-.9 r4", "82 x.2", "100"] } } },
  { id: "camera", name: "Camera", group: "Voice and video", says: "The lens racks in and the record light blinks",
    body: G("body", P(sq(1.6, 5, 14.2, 14, 4.4) + hole(6.2, 9.6, 1.35), 'fill-rule="evenodd"')) + G("lens", P(poly([17.3, 10.6, .9], [22.4, 7, 1.8], [22.4, 17, 1.8], [17.3, 13.4, .9]))) + G("rec", C(6.2, 9.6, 1.6)), rest: { rec: "o0" },
    on: { name: "Camera off", says: "The lens racks back as the slash is drawn", slash: 1 },
    a: { lens: { d: 520, o: [17, 12], k: ["0", "28 x-1.500 sx.72", "60 x.5 sx1.1", "100"] }, body: { d: 520, o: [2, 12], k: ["0", "28 sx.96", "60 sx1.01", "100"] }, rec: { d: 520, k: ["0 o0", "24 o1", "48 o0", "72 o1", "100 o0"] } } },
  { id: "screen", name: "Share screen", group: "Voice and video", badge: "gear", says: "The arrow flies off the screen, the next one follows",
    body: G("panel", Q(1.8, 2.8, 20.4, 14.6, 4.4)), cut: G("up", V("M12 13.7L12 6.9", "M14.7 12.8L9.3 7.4", 2), V("M8.8 9.7L12 6.5L15.2 9.7", "M9.3 12.8L12 10.1L14.7 7.4", 2)), top: Q(7.4, 18.9, 9.2, 2.7, 1.3),
    on: [{ name: "Stop sharing", says: "The arrow comes apart and crosses into a stop", a: { up: { d: 420, o: [12, 10.1], k: ["0", "38 s.72 r-12", "72 s1.12 r3", "100"] } } },
      { name: "Display", says: "The arrow shrinks away", o: { up: [12, 10.1] }, to: { up: "s0" }, a: { panel: { d: 460, o: [12, 19], k: ["0", "36 r-5", "70 r3", "100"] } } },
      { name: "Stream settings", says: "A gear rolls into the corner", to: { up: "s0", gear: "s1 r90" }, a: { gear: { d: 480, o: [18.3, 18], k: ["0", "20 r-9", "66 r52", "100 r45"] } } }],
    a: { up: { d: 540, k: ["0 ~i", "46 y-13", "46.1 y13 ~e", "84 y-.6", "100"] } } },
  { id: "activity", name: "Activities", group: "Voice and video", says: "Steers left, steers right, thumbs on the buttons", wrap: "pad",
    body: P("M7.400 5.200h9.200c3.700 0 5.900 7.700 5.900 11.200 0 2.600-1.500 3.900-3.100 3.900-2.400 0-3.200-3.900-5.300-3.900H9.900c-2.100 0-2.900 3.900-5.300 3.900-1.600 0-3.100-1.300-3.100-3.900C1.500 12.900 3.700 5.200 7.400 5.200Z"), cut: G("d", L("M5.700 10.800h4.200M7.800 8.700v4.200", 1.7)) + G("x", C(14.8, 12.2, 1.25)) + G("y", C(17.4, 9.500, 1.25)),
    a: { pad: { d: 600, o: [12, 14], k: ["0", "25 r-13 x-.6", "60 r11 x.6", "84 r-2", "100"] }, d: { d: 600, o: [7.8, 10.8], k: ["0", "25 s.7", "45", "100"] }, y: { d: 600, o: [17.4, 9.5], k: ["0", "40", "58 s.45", "75", "100"] }, x: { d: 600, o: [14.8, 12.2], k: ["0", "55", "72 s.45", "90", "100"] } } },
  { id: "soundboard", name: "Soundboard", group: "Voice and video", says: "Four pads, drummed in rhythm",
    body: G("a", Q(2.2, 2.2, 9, 9, 3)) + G("b", Q(12.8, 2.2, 9, 9, 3)) + G("c", Q(2.2, 12.8, 9, 9, 3)) + G("d", C(17.3, 17.3, 4.5)),
    on: [{ name: "Soundboard off", says: "The pads settle as the slash is drawn", slash: 1 }],
    a: { a: { d: 200, o: [6.7, 6.7], k: ["0", "40 s.74", "100"] }, d: { d: 200, w: 130, o: [17.3, 17.3], k: ["0", "40 s.7", "100"] }, b: { d: 200, w: 260, o: [17.3, 6.7], k: ["0", "40 s.74", "100"] }, c: { d: 200, w: 325, o: [6.7, 17.3], k: ["0", "40 s.74", "100"] }, "d ": { d: 240, w: 450, o: [17.3, 17.3], k: ["0", "40 s1.16", "100"] } } },
  { id: "call", name: "Start call", group: "Voice and video", says: "Rattles in two rings, like a phone on a table",
    body: G("h", T("translate(-.9 .9) rotate(-135 12 12)", P(HANDSET))) + G("r", V(RING, ["", "M15.4 3C17.2 4.8 19 6.6 20.8 8.4"], 2), V(RING, ["", "M20.8 3C19 4.8 17.2 6.6 15.4 8.4"], 2)),
    on: [{ name: "Hang up", says: "The handset rolls over and lies down", o: { r: [11, 13] }, to: { h: "r135 y1.27", r: "s.4 o0" }, a: { h: { d: 540, o: [12, 12], k: ["0", "34 x-2.500 y2.500 r-12 ~i", "58 x1.200 y-1.200 r2", "78 x-.6 y.6", "100"] } } },
      { name: "No answer", says: "The ringing arc splits and crosses out", a: { h: { d: 520, o: [11, 13], k: ["0", "36 r9", "70 r-4", "100"] }, r: { d: 520, o: [18.1, 5.7], k: ["0", "36 s.76", "70 s1.1", "100"] } } }],
    a: { h: { d: 640, o: [11, 13], k: ["0", "8 r8", "16 r-8", "24 r8", "32 r-6", "42 r0", "54 r0", "62 r7", "70 r-7", "78 r5", "88 r-3", "100"] }, r: { d: 640, o: [12, 12], k: ["0", "16 o.35 s.9", "34 o1 s1.06", "48", "64 o.35 s.9", "84 o1 s1.05", "100"] } } },
  { id: "live", name: "Go live", group: "Voice and video", says: "The signal turns like a dish finding its station",
    body: G("dot", C(12, 12, 2.9)) + G("in", L("M8.200 8.200a5.400 5.400 0 0 0 0 7.600M15.800 8.200a5.400 5.400 0 0 1 0 7.600")) + G("out", L("M5 5a9.900 9.900 0 0 0 0 14M19 5a9.900 9.900 0 0 1 0 14")),
    a: { in: { d: 560, o: [12, 12], k: ["0 ~m", "78 r192", "100 r180"] }, out: { d: 640, o: [12, 12], k: ["0 ~m", "80 r-190", "100 r-180"] }, dot: { d: 560, o: [12, 12], k: ["0", "40 s.65", "76 s1.18", "100"] } } },
  { id: "play", name: "Play", group: "Voice and video", says: "Winds back, then pushes off",
    body: G("all", G("l", HALF("M7.2 5L13.1 8.5L13.1 15.5L7.2 19Z", "M7 5.3L8.6 5.3L8.6 18.7L7 18.7Z")), G("r", HALF("M13.1 8.5L19 12L19 12L13.1 15.5Z", "M15.4 5.3L17 5.3L17 18.7L15.4 18.7Z"))),
    on: { name: "Pause", says: "The triangle splits down the middle into two bars", a: { l: { d: 400, o: [7.8, 12], k: ["0", "40 sy.76", "74 sy1.06", "100"] }, r: { d: 400, w: 70, o: [16.2, 12], k: ["0", "40 sy.76", "74 sy1.06", "100"] } } },
    a: { all: { d: 460, o: [7, 12], k: ["0", "36 x-1.500 sx.9", "68 x1.300 sx1.05", "100"] } } },
  { id: "fullscreen", name: "Full screen", group: "Voice and video", says: "Corners pull in, then push out to the edges",
    body: G("a", corner(0, 0)) + G("b", corner(1, 0)) + G("c", corner(1, 1)) + G("d", corner(0, 1)),
    on: { name: "Exit full screen", says: "Each corner folds through itself and points back in", a: { a: { d: 440, k: ["0", "38 x-1.3 y-1.3", "70 x.7 y.7", "100"] }, b: { d: 440, k: ["0", "38 x1.3 y-1.3", "70 x-.7 y.7", "100"] }, c: { d: 440, k: ["0", "38 x1.3 y1.3", "70 x-.7 y-.7", "100"] }, d: { d: 440, k: ["0", "38 x-1.3 y1.3", "70 x.7 y-.7", "100"] } } },
    a: { a: { d: 440, k: ["0", "38 x1.8 y1.8", "70 x-1 y-1", "100"] }, b: { d: 440, k: ["0", "38 x-1.8 y1.8", "70 x1 y-1", "100"] }, c: { d: 440, k: ["0", "38 x-1.8 y-1.8", "70 x1 y1", "100"] }, d: { d: 440, k: ["0", "38 x1.8 y-1.8", "70 x-1 y1", "100"] } } },

  // Messages
  { id: "reply", name: "Reply", group: "Messages", says: "The tail whips round behind the arrowhead",
    body: G("head", L("M8.800 5 3.400 10.400l5.400 5.400")) + G("tail", D("M3.600 10.400H13.600a7 7 0 0 1 7 7V19.200")),
    a: { head: { d: 440, k: ["0", "26 x2.6 ~o", "62 x-1", "100"] }, tail: { d: 440, k: ["0 d0", "26 d.5 x2.600 ~o", "70 d0 x-.4", "100 d0"] } } },
  { id: "forward", name: "Forward", group: "Messages", says: "Skips ahead like a stone, two hops",
    body: G("all", L("M15.200 5l5.400 5.400-5.400 5.400M20.400 10.400H10.400a7 7 0 0 0-7 7V19.200")),
    a: { all: { d: 580, o: [12, 19], k: ["0", "24 x1.600 y-2.800 r-7", "46 x2.800 y.3 r3", "62 x2.400 y-1.200", "78 x1.400 y.1", "100"] } } },
  { id: "edit", name: "Edit", group: "Messages", says: "Takes the line back and writes it again",
    body: G("pen", T("translate(-1.200 -.6) rotate(45 12 12)", P(poly([9, 1.2, 1.5], [15, 1.2, 1.5], [15, 4.4, .4], [9, 4.4, .4])), P(poly([9, 5.9, .4], [15, 5.9, .4], [15, 16.400, 1.400], [12, 22.600, 1.600], [9, 16.400, 1.400])))) + G("line", D("M11.400 21.200H20.600")),
    a: { pen: { d: 680, o: [4, 20], k: ["0", "30 x6.600 y-.4 r-8", "68 x15 y-.4 r-36", "100"] }, line: { d: 680, k: ["0", "30 d.97", "68 d0", "100 d0"] } } },
  { id: "delete", name: "Delete", group: "Messages", says: "The lid flips, the can gulps, the lid claps shut",
    body: G("lid", Q(2.8, 4.4, 18.4, 3, 1.5), L("M9 4.300C9 3 9.800 2.200 11 2.200h2C14.200 2.200 15 3 15 4.300", 1.9)) + G("can", P(poly([4.6, 8.9, .8], [19.4, 8.9, .8], [18.3, 21.8, 3.2], [5.7, 21.8, 3.2]) + "M8.900 12.400l.35 5.600a.8.8 0 0 0 1.600-.1l-.35-5.600a.8.8 0 0 0-1.600.1ZM15.100 12.400l-.35 5.600a.8.8 0 0 1-1.600-.1l.35-5.600a.8.8 0 0 1 1.600.1Z", 'fill-rule="evenodd"')),
    a: { lid: { d: 560, o: [20.6, 7], k: ["0", "30 r30 y-.6", "52 r26 ~i", "72 r-3 y.5", "86 r3", "100"] }, can: { d: 560, o: [12, 21.8], k: ["0", "30 sy1.03 sx.97", "52 sy.9 sx1.07", "74 sy1.03", "100"] } } },
  { id: "pin", name: "Pin", group: "Messages", says: "Pulled out, pushed in, and it quivers",
    body: G("pin", T("rotate(38 12 12)", Q(7, 1.4, 10, 3.6, 1.6), P(poly([8.7, 4.600, .3], [15.3, 4.600, .3], [15.6, 9.600, 1.4], [18.2, 14.4, 1.7], [5.8, 14.4, 1.7], [8.400, 9.600, 1.4])), L("M12 14.600V22"))),
    on: { name: "Unpin", says: "Tugged loose and stood up as the slash is drawn", slash: 1, to: { pin: "r-38" } },
    a: { pin: { d: 540, o: [5.8, 19.8], k: ["0", "30 x3.2 y-4.100 ~i", "48 x-.6 y.8", "60 r7", "72 r-5", "84 r3", "100"] } } },
  { id: "copy", name: "Copy", group: "Messages", says: "The front sheet slides home and back out",
    body: Q(2, 2, 13.6, 13.6, 4.2), cut: G("f", P(sq(8.4, 8.4, 13.6, 13.6, 4.2)), L(sq(8.4, 8.4, 13.6, 13.6, 4.2), 3)), top: G("f", Q(8.4, 8.4, 13.6, 13.6, 4.2)), hole: G("f", G("tick", D("M11.900 15.500 14.300 17.900 18.600 12.900", 2.1))),
    on: { name: "Copied", says: "A tick is cut into the front sheet", from: { tick: "d1 o0" }, to: { tick: "d0 o1" }, a: { f: { d: 400, o: [15.2, 15.2], k: ["0", "38 s.93", "72 s1.04", "100"] } } },
    a: { f: { d: 460, k: ["0", "42 x-5 y-5", "78 x.7 y.7", "100"] } } },
  { id: "link", name: "Link", group: "Messages", says: "Pulled taut until the links catch",
    body: G("a", L("M10.500 7.200 12.900 4.800a4.450 4.450 0 0 1 6.300 6.300L16.800 13.500")) + G("b", L("M13.500 16.800 11.100 19.200a4.450 4.450 0 0 1-6.300-6.300L7.200 10.500")) + G("bar", L("M9.300 14.700 14.700 9.300")),
    a: { a: { d: 460, k: ["0", "24 x-1.6 y1.6 ~o", "54 x1.4 y-1.4", "76 x-.3 y.3", "100"] }, b: { d: 460, k: ["0", "24 x1.6 y-1.6 ~o", "54 x-1.4 y1.4", "76 x.3 y-.3", "100"] }, bar: { d: 460, o: [12, 12], k: ["0", "24 s.7", "54 s1.22", "100"] } } },
  { id: "emoji", name: "Emoji", group: "Messages", badge: "mark", says: "Tilts its head and winks", wrap: "face",
    body: C(12, 12, 10.2), cut: G("l", ...eye(8.5)) + G("r", ...eye(15.5)) + G("m", P("M7.400 13.600h9.200c.5 0 .9.500.8 1-.5 2.400-2.700 4-5.400 4s-4.900-1.600-5.400-4c-.1-.5.300-1 .8-1Z")),
    on: [{ name: "Add reaction", says: "A plus grows into the corner", to: { mark: "s1" } }, { name: "Dizzy", says: "The eyes cross and the mouth drops open", o: { m: [12, 16] }, to: { m: "sx.36 sy.86" } }],
    a: { face: { d: 600, o: [12, 12], k: ["0", "28 r13", "66 r13", "100"] }, r: { d: 600, o: [15.5, 9.9], k: ["0", "28 sy1", "40 sy.18 sx1.35", "58 sy.18 sx1.35", "72", "100"] }, m: { d: 600, o: [12, 13.6], k: ["0", "32 sx1.12 sy1.18", "66 sx1.12 sy1.18", "100"] } } },
  { id: "gif", name: "GIF", group: "Messages", says: "The I stretches and shoves the other two aside",
    body: Q(1.4, 4.2, 21.2, 15.6, 4.800), cut: G("g", L("M9.300 9.900A2.700 2.700 0 1 0 9.500 13.900V12.300H8", 1.75)) + G("i", L("M12.600 9.200v5.600", 1.75)) + G("f", L("M18.700 9.200H15.800v5.600M15.800 12.200h2.300", 1.75)),
    a: { g: { d: 520, o: [7.8, 14.8], k: ["0", "38 x-1 r-11", "70 x.3 r3", "100"] }, i: { d: 520, o: [12.6, 12], k: ["0", "38 sy1.5", "70 sy.88", "100"] }, f: { d: 520, o: [15.8, 14.8], k: ["0", "38 x.8 r11", "70 x-.2 r-3", "100"] } } },
  { id: "sticker", name: "Sticker", group: "Messages", says: "The corner peels up and gets smoothed down",
    body: P("M8.200 2h7.600C19.600 2 22 4.400 22 8.200V13.300L13.300 22H8.200C4.400 22 2 19.600 2 15.800V8.200C2 4.400 4.400 2 8.200 2Z"), cut: G("peel", P(poly([14.4, 14.4, 3.4], [22.2, 14.4, .9], [14.400, 22.200, .9])), L(poly([14.4, 14.4, 3.4], [22.2, 14.4, .9], [14.400, 22.200, .9]), 3)), top: G("peel", P(poly([14.4, 14.4, 3.4], [22.4, 14.4, 2.600], [14.400, 22.400, 2.600]))),
    a: { peel: { d: 560, o: [18.2, 18.2], k: ["0", "38 x-1.900 y-1.900 s1.4", "56 x-1.700 y-1.700 s1.34", "82 x.3 y.3 s.94", "100"] } } },
  { id: "attach", name: "Add", group: "Messages", says: "Folds down and grows back one arm at a time",
    body: G("all", G("h", L("M4.200 12H19.800")), G("v", L("M12 4.200V19.800"))),
    on: [{ name: "Close", says: "Turns an eighth and becomes a cross", to: { all: "r45" }, a: { h: { d: 420, o: [12, 12], k: ["0", "38 sx.7", "72 sx1.07", "100"] }, v: { d: 420, o: [12, 12], k: ["0", "38 sy.7", "72 sy1.07", "100"] } } },
      { name: "Minus", says: "The upright folds into the bar", to: { v: "sy0" }, a: { h: { d: 420, o: [12, 12], k: ["0", "38 sx.6", "72 sx1.08", "100"] } } }],
    a: { h: { d: 460, o: [12, 12], k: ["0", "30 sx.02 ~o", "66 sx1.12", "100"] }, v: { d: 460, w: 80, o: [12, 12], k: ["0", "30 sy.02 ~o", "66 sy1.12", "100"] } } },
  { id: "send", name: "Send", group: "Messages", says: "Loops the loop and lands where it left",
    body: G("plane", P(poly([1.6, 1.500, 4], [24.6, 11.250, 4.200], [5.6, 11.250, 1.8])), P(poly([5.6, 12.750, 1.8], [24.6, 12.750, 4.200], [1.6, 22.500, 4]))),
    a: { plane: { d: 760, o: [10, 12], k: ["0", "14 x-1.5 ~i", "25.2 x2.00 y-0.54 r-30 ~l", "30.3 x3.46 y-2.00 r-60 ~l", "35.5 x4.00 y-4.00 r-90 ~l", "40.7 x3.46 y-6.00 r-120 ~l", "45.8 x2.00 y-7.46 r-150 ~l", "51 x0.00 y-8.00 r-180 ~l", "56.2 x-2.00 y-7.46 r-210 ~l", "61.3 x-3.46 y-6.00 r-240 ~l", "66.5 x-4.00 y-4.00 r-270 ~l", "71.7 x-3.46 y-2.00 r-300 ~l", "76.8 x-2.00 y-0.54 r-330 ~l", "84 x.6 r-360", "100 r-360"] } } },
  { id: "search", name: "Search", group: "Messages", says: "The glass circles, looking, then settles",
    body: G("g", L("M10.300 3.200a7.100 7.100 0 1 0 0 14.200a7.100 7.100 0 1 0 0-14.200Z")  , L("M16 16 20.600 20.600", 2.8)),
    a: { g: { d: 640, k: ["0 ~i", "16 x1.7 y-.7 ~l", "33 x1.8 y1 ~l", "50 x0 y1.900 ~l", "67 x-1.5 y.7 ~l", "82 x-.9 y-.7", "100"] } } },
  { id: "bookmark", name: "Saved", group: "Messages", says: "The ribbon rolls up and drops open",
    body: G("r", L(RIBBON, 2.3), G("in", P(RIBBON))),
    on: { name: "Not saved", says: "The fill draws back and leaves the outline", o: { in: [12, 10.5] }, to: { in: "s0" } },
    a: { r: { d: 500, o: [12, 2], k: ["0", "36 sy.5 sx1.03", "68 sy1.09 sx.98", "86 sy.98", "100"] } } },
  { id: "poll", name: "Poll", group: "Messages", says: "Votes come in and the lead changes hands",
    body: G("a", Q(2.4, 2.8, 12.6, 5, 2.200)) + G("b", Q(2.4, 9.5, 19.2, 5, 2.200)) + G("c", Q(2.4, 16.2, 8, 5, 2.200)),
    a: { a: { d: 660, o: [2.4, 5], k: ["0", "30 sx.5", "62 sx1.46", "80 sx1.4", "100"] }, b: { d: 660, o: [2.4, 12], k: ["0", "30 sx.4", "62 sx.72", "80 sx.72", "100"] }, c: { d: 660, o: [2.4, 18.7], k: ["0", "30 sx1.9", "62 sx1.5", "80 sx1.5", "100"] } } },

  // People
  { id: "friends", name: "Friends", group: "People", says: "They lean in and bump heads",
    body: G("a", C(8.6, 7.4, 4.500), P(SHOULDERS)) + G("b", C(17.7, 8.7, 3.100), P("M16.200 13.500c.5-.1 1-.1 1.500-.1 2.700 0 4.600 1.700 4.600 4.200 0 1.300-.9 2.200-2.200 2.200h-3.300v-.5c0-2.200-.9-4.100-2.500-5.300.6-.2 1.200-.4 1.900-.5Z")),
    a: { a: { d: 520, o: [8, 21.6], k: ["0", "24 r-6", "48 r6", "66 r2", "100"] }, b: { d: 520, o: [19, 20], k: ["0", "24 r8", "48 r-8", "66 r-2", "100"] } } },
  { id: "addfriend", name: "Add friend", group: "People", says: "The plus turns a quarter and they hop to meet it",
    body: G("p", C(8.6, 7.4, 4.500), P(SHOULDERS)) + G("plus", V("M16 9.6L22.4 9.6", ["M15.8 9.9L18 12.1", ""]), V("M19.2 6.4L19.2 12.8", ["M22.6 6.9L18 12.1", "M19.2 9.6L19.2 9.6"])),
    on: [{ name: "Request sent", says: "The two arms of the plus fold into a tick", a: { p: { d: 460, o: [8.6, 21.6], k: ["0", "36 r5", "70 r-2", "100"] }, plus: { d: 420, w: 40, o: [18, 12.1], k: ["0", "38 s.8 r8", "72 s1.1 r-3", "100"] } } },
      { name: "Remove friend", says: "The upright folds into the bar", a: { plus: { d: 440, o: [19.2, 9.6], k: ["0", "38 sx.6", "72 sx1.1", "100"] }, p: { d: 480, o: [8.6, 21.6], k: ["0", "38 r-6", "72 r2", "100"] } } }],
    a: { plus: { d: 540, o: [19.2, 9.6], k: ["0", "26 r-16 s.9", "74 r97 s1.05", "100 r90"] }, p: { d: 480, w: 60, o: [8.6, 21.6], k: ["0", "24 sy.93 sx1.04", "50 y-2 sy1.03 ~i", "76 sy.95 sx1.03", "100"] } } },
  { id: "profile", name: "Profile", group: "People", says: "Shrugs", body: G("s", P("M3.200 19c0-3.500 3.700-5.700 8.800-5.700s8.800 2.200 8.800 5.700c0 1.600-1.100 2.700-2.700 2.700H5.900c-1.600 0-2.700-1.100-2.700-2.700Z")) + G("h", C(12, 6.900, 4.900)),
    a: { s: { d: 560, o: [12, 21.7], k: ["0", "28 sy1.22 sx.95", "56 sy1.22 sx.95", "80 sy.96", "100"] }, h: { d: 560, o: [12, 11], k: ["0", "28 r12 y-.2", "56 r12 y-.2", "80 r-2 y.3", "100"] } } },
  { id: "moderation", name: "Moderation", group: "People", says: "Two halves swing open and clank shut",
    body: G("l", P("M11.250 3.300V20.500c0 .7-.6 1-1.200.7C5.300 19.100 3 16 3 11.600V7.300c0-1.200.6-2 1.700-2.400L10 2.500c.7-.3 1.250.1 1.250.8Z")) + G("r", P("M12.750 3.300V20.500c0 .7.6 1 1.200.7 4.750-2.100 7.050-5.200 7.050-9.600V7.300c0-1.200-.6-2-1.700-2.400L14 2.500c-.7-.3-1.250.1-1.250.8Z")),
    a: { l: { d: 500, o: [3, 12], k: ["0", "36 sx.66 j-9 x-.6 ~i", "62 x.75", "76 x-.3", "100"] }, r: { d: 500, o: [21, 12], k: ["0", "36 sx.66 j9 x.6 ~i", "62 x-.75", "76 x.3", "100"] } } },
  { id: "owner", name: "Server owner", group: "People", says: "Tossed up, and it lands straight",
    body: G("c", P(poly([1, 5.2, 3.2], [7.4, 9.900, 1.6], [12, 1.8, 3], [16.6, 9.900, 1.6], [23, 5.200, 3.2], [20.2, 16.300, 1.4], [3.8, 16.300, 1.4]))) + G("b", Q(4, 17.8, 16, 3.6, 1.7)),
    a: { c: { d: 580, o: [12, 11], k: ["0", "36 y-4.600 r-16 ~i", "64 y.9 r3 ~o", "80 y-.6", "100"] }, b: { d: 580, o: [12, 21.4], k: ["0", "20 sy.9", "58 sy1", "68 sy.72 sx1.05", "84 sy1.05", "100"] } } },
  { id: "wave", name: "Wave", group: "People", says: "The fingers ripple hello",
    body: G("hand", G("f1", L("M7.400 13V7", 2.6)) + G("f2", L("M11.050 12V3.700", 2.6)) + G("f3", L("M14.700 12V4.500", 2.6)) + G("f4", L("M18.350 13V7.800", 2.6)) + P("M6.100 11.500h13.550v4.200c0 3.900-2.600 6.500-6.500 6.500h-1.200c-2 0-3.700-.8-4.900-2.300L3 14.900c-.6-.8-.5-1.800.2-2.400.8-.6 1.700-.4 2.300.3l.6.700Z")),
    a: { hand: { d: 640, o: [13, 21], k: ["0", "30 r-7", "70 r6", "100"] }, f1: { d: 280, w: 0, o: [7.4, 13], k: ["0", "45 sy.45", "100"] }, f2: { d: 280, w: 80, o: [11, 12.500], k: ["0", "45 sy.45", "100"] }, f3: { d: 280, w: 160, o: [14.7, 12.500], k: ["0", "45 sy.45", "100"] }, f4: { d: 280, w: 240, o: [18.3, 13], k: ["0", "45 sy.45", "100"] } } },

  // App
  { id: "settings", name: "Settings", group: "App", says: "Turns one tooth and drops into the notch",
    body: G("g", P(gear + hole(12, 12, 3.6), 'fill-rule="evenodd"')) + G("hub", C(12, 12, 1.7)),
    a: { g: { d: 480, o: [12, 12], k: ["0", "18 r-9 ~o", "62 r53", "82 r42", "100 r45"] }, hub: { d: 480, o: [12, 12], k: ["0", "40 s.6", "70 s1.15", "100"] } } },
  { id: "inbox", name: "Inbox", group: "App", says: "Something lands in the tray",
    body: G("tray", L(sq(2.9, 2.9, 18.2, 18.2, 5.400)), P("M3 13.300H7.300c.7 0 1.200.4 1.500 1a3.500 3.500 0 0 0 6.400 0c.3-.6.8-1 1.500-1H21V15c0 4-2 6-6 6H9c-4 0-6-2-6-6Z")) + G("mail", Q(8.2, 6.700, 7.6, 3.4, 1.4)), rest: { mail: "o0" },
    a: { mail: { d: 600, o: [12, 8], k: ["0 y-9 o0 r-10 ~i", "20 y-5 o1 r-7 ~i", "48 y2.200 r0", "62 y1.200 o1", "82 y6 s.7 o1", "100 y7 s.5 o0"], pre: "o0" }, tray: { d: 600, o: [12, 21], k: ["0", "44", "56 y1.200 sy.95", "74 y-.4", "100"] } } },
  { id: "bell", name: "Notifications", group: "App", says: "Swings from the top while the clapper lags behind",
    body: G("ring", L("M2.300 8.800C2.500 6.700 3.300 4.900 4.700 3.500M21.700 8.800C21.500 6.700 20.700 4.900 19.300 3.500", 2)) + G("b", P("M12 1.800c-4.200 0-7.200 3-7.200 7.100 0 3.700-1 5.200-2 6.500-.9 1.200-.1 2.800 1.400 2.800h15.600c1.500 0 2.300-1.600 1.400-2.800-1-1.300-2-2.800-2-6.500 0-4.100-3-7.100-7.200-7.100Z")) + G("c", P("M8.700 19.700h6.600c.4 0 .6.3.5.7-.5 1.300-2 2.100-3.800 2.100s-3.300-.8-3.800-2.100c-.1-.4.1-.7.5-.7Z")), cut: G("z", L(ZED, 5)), top: G("z", L(ZED, 2)),
    on: [{ name: "Notifications off", says: "One last swing as the slash is drawn", slash: 1 },
      { name: "Ringing", says: "Two arcs open out on either side", o: { ring: [12, 9] }, from: { ring: "s.8 o0" }, to: { ring: "s1 o1", b: "s.9", c: "s.9" }, a: { b: { d: 680, o: [12, 2], k: ["0", "12 r13", "28 r-13", "44 r11", "60 r-8", "78 r3", "100"] }, c: { d: 680, w: 40, o: [12, 2], k: ["0", "12 r20", "28 r-20", "44 r16", "60 r-11", "78 r4", "100"] } } }, { name: "Snoozed", says: "A Z drifts in from the bell", o: { z: [15, 10] }, from: { z: "s0" }, to: { z: "s1" }, a: { z: { d: 620, o: [18.7, 6], k: ["0", "40 y-1.400 r8", "72 y.3 r-3", "100"] }, b: { d: 620, o: [12, 2], k: ["0", "40 r-5", "72 r2", "100"] }, c: { d: 620, o: [12, 2], k: ["0", "40 r-7", "72 r3", "100"] } } }],
    a: { b: { d: 680, o: [12, 2], k: ["0", "16 r15", "38 r-12", "58 r7", "78 r-3", "100"] }, c: { d: 680, w: 45, o: [12, 2], k: ["0", "16 r24", "38 r-20", "58 r12", "78 r-5", "100"] } } },
  { id: "dm", name: "Messages", group: "App", says: "Someone starts typing",
    body: P("M12 2.200c5.900 0 10.300 3.900 10.300 9.100S17.900 20.400 12 20.400c-1 0-2-.1-2.900-.3-1.500 1-3.300 1.600-5.200 1.700-.8 0-1.200-.8-.7-1.400.7-.9 1.100-1.900 1.200-3C2.700 15.800 1.700 13.700 1.700 11.300c0-5.200 4.400-9.100 10.300-9.100Z"), cut: G("a", C(7.6, 11.4, 1.45)) + G("b", C(12, 11.4, 1.45)) + G("c", C(16.4, 11.4, 1.45)),
    a: { a: { d: 360, k: ["0", "38 y-3 ~i", "76 y.6", "100"] }, b: { d: 360, w: 100, k: ["0", "38 y-3 ~i", "76 y.6", "100"] }, c: { d: 360, w: 200, k: ["0", "38 y-3 ~i", "76 y.6", "100"] } } },
  { id: "download", name: "Download", group: "App", says: "The arrow drops and the tray gives under it",
    body: G("arrow", V("M12 3.2L12 14.6", ["M10.6 14L10.6 14", "M12 15L12 3.6"]), V("M7.2 10.2L12 15L16.8 10.2", ["M6.8 10.2L10.6 14L17.8 6.2", "M7.2 8L12 3.2L16.8 8"])) + G("tray", L("M3.600 16.700v.6a3.800 3.800 0 0 0 3.800 3.800h9.200a3.800 3.800 0 0 0 3.800-3.800v-.6")),
    on: [{ name: "Downloaded", says: "The shaft sinks into the head, which opens into a tick" },
      { name: "Upload", says: "The head slides up the shaft and turns over", a: { arrow: { d: 520, k: ["0", "30 y1.500 ~i", "54 y-2.200", "78 y.5", "100"] }, tray: { d: 520, o: [12, 21], k: ["0", "30 sx1.04 sy.9", "54 sx.98 sy1.04", "100"] } } }],
    a: { arrow: { d: 520, k: ["0", "30 y-2.200 ~i", "54 y2.200", "78 y-.5", "100"] }, tray: { d: 520, o: [12, 21], k: ["0", "44", "60 y1.100 sx1.05 sy.88", "80 y-.3", "100"] } } },
  { id: "eye", name: "Show", group: "App", says: "Blinks, then looks around",
    body: G("lid", P("M12 4.400c4.500 0 8.300 2.600 10.200 6.100.5.900.5 2.100 0 3C20.300 17 16.500 19.600 12 19.600S3.700 17 1.800 13.500c-.5-.9-.5-2.100 0-3C3.700 7 7.500 4.400 12 4.400Z" + hole(12, 12, 4.7), 'fill-rule="evenodd"') + G("pupil", C(12, 12, 2.700))),
    on: { name: "Hide", says: "A blink as the slash is drawn", slash: 1 },
    a: { lid: { d: 700, o: [12, 12], k: ["0", "13 sy.12", "28 sy1.04", "36", "100"] }, pupil: { d: 700, k: ["0", "34", "48 x-1.7", "60 x-1.7", "74 x1.7", "86 x1.7", "100"] } } },
  { id: "lock", name: "Private", group: "App", says: "The shackle pops, thinks better of it, and locks",
    body: G("sh", L("M7.200 11V7.400a4.800 4.800 0 0 1 9.600 0V11", 2.4)) + G("bd", P(sq(3.4, 9.900, 17.2, 12, 4.300) + "M12 13.300a1.700 1.700 0 0 0-.85 3.170v1.180a.85.85 0 0 0 1.700 0v-1.180A1.700 1.700 0 0 0 12 13.300Z", 'fill-rule="evenodd"')),
    on: { name: "Unlocked", says: "The shackle swings clear of the body", o: { sh: [16.8, 11] }, to: { sh: "r26 y-.4" }, a: { sh: { d: 460, o: [16.8, 11], k: ["0", "38 r-9", "72 r4", "100"] }, bd: { d: 460, o: [12, 22], k: ["0", "38 sy.97", "72 sy1.01", "100"] } } },
    a: { sh: { d: 560, o: [16.8, 11], k: ["0", "26 y-2.400", "44 y-2.400 r14 ~i", "60 y-2.400 r0 ~i", "72 y.4", "100"] }, bd: { d: 560, o: [12, 22], k: ["0", "68", "78 y.9 sy.95", "90 y-.2", "100"] } } },
  { id: "favourite", name: "Favourite", group: "App", says: "Draws in to a spark and bursts open",
    body: G("s", L(STAR, 2.4), G("in", P(STAR))) + G("ray", L("M17.05 5.64L18.35 3.86M20.18 15.26L22.27 15.94M12.00 21.20L12.00 23.40M3.82 15.26L1.73 15.94M6.95 5.64L5.65 3.86", 1.6)), rest: { ray: "o0" },
    on: { name: "Not a favourite", says: "The fill draws back and leaves the outline", o: { in: [12, 12.6] }, to: { in: "s0" } },
    a: { s: { d: 560, o: [12, 12.6], k: ["0", "34 s.6 r-24", "68 s1.1 r3", "100"] }, ray: { d: 560, o: [12, 12.6], k: ["0 o0 s.5", "36 o0 s.6", "66 o1 s1", "88 o0 s1.08", "100 o0 s1.08"] } } },
  { id: "heart", name: "Liked", group: "App", says: "Two beats, the second one stronger",
    body: G("h", T("translate(12 12.200) scale(.89) translate(-12 -12.200)", L(HEART, 2.6), G("in", P(HEART)))),
    on: { name: "Not liked", says: "The fill draws back and leaves the outline", o: { in: [12, 12.6] }, to: { in: "s0" } },
    a: { h: { d: 640, o: [12, 13], k: ["0", "18 s1.1", "34 s.98", "54 s1.17", "78 s.98", "100"] } } },
  { id: "idle", name: "Idle", group: "App", says: "The moon rocks itself to sleep",
    body: G("m", P("M9.900 2.600c1-.3 1.700.7 1.200 1.600A7.300 7.300 0 0 0 20 14.500c1-.4 1.900.4 1.500 1.400A10 10 0 1 1 9.900 2.600Z")) + G("z", P(poly([15.4, 2.6, .5], [21, 2.6, 1], [18.200, 6.800, .4], [21.200, 6.800, .5], [21.200, 8.700, .5], [15.200, 8.700, 1], [18.100, 4.500, .4], [15.400, 4.500, .5]))), rest: { z: "o0" },
    a: { m: { d: 760, o: [12, 20], k: ["0", "22 r-14", "50 r10", "76 r-4", "100"] }, z: { d: 700, w: 60, o: [18, 6], k: ["0 o0 s.4 x-3 y4", "36 o1 s.9 x0 y0", "66 o1 s1 x.6 y-1.500", "100 o0 s1.08 x1.200 y-4"], pre: "o0" } } },
  { id: "folder", name: "Folder", group: "App", badge: "mark", says: "The flap leans open a crack and claps shut",
    body: P("M2 7.500c0-2.900 1.500-4.400 4.400-4.400h2.300c1 0 1.900.4 2.600 1.100l.6.6c.4.400.9.6 1.500.6h4.200C20.500 5.400 22 6.900 22 9.400V14.800c0 4-2 6-6 6H8c-4 0-6-2-6-6Z"), cut: G("flap", P(FLAP), L(FLAP, 3)), top: G("flap", P(FLAP)),
    on: [{ name: "Open folder", says: "The flap falls forward and shows the back", o: { flap: [2, 20.8] }, to: { flap: "sx.87 sy.76 k-24" } },
      { name: "New folder", says: "A plus grows into the corner", to: { mark: "s1" } }],
    a: { flap: { d: 520, o: [2, 20.8], k: ["0", "40 sx.95 sy.87 k-11", "70 sx1.005 sy1.03 k1.5", "100"] } } },
  { id: "image", name: "Image", group: "App", badge: ["lock", "alert", "veil"], says: "Tilts like a photo in the hand, and the view shifts with it", wrap: "photo",
    body: Q(1.8, 2.8, 20.4, 18.4, 5.400), cut: G("sun", C(8, 8.9, 2.1)) + G("hills", L("M-4.200 22.650 6.600 13.900c.8-.6 1.800-.6 2.500.1l2.200 2.100 4.700-4.800c.8-.8 2-.8 2.800 0L28.600 20.600", 1.7)),
    on: [{ name: "Private media", says: "A lock grows into the corner", to: { lock: "s1" } }, { name: "Age-restricted media", says: "A warning grows into the corner", to: { alert: "s1" } }, { name: "Spoiler channel", says: "An eye crossed out grows into the corner", to: { veil: "s1" } }],
    a: { photo: { d: 620, o: [12, 12], k: ["0", "34 r-7", "70 r3", "100"] }, sun: { d: 620, k: ["0", "34 x2.200 y-.5", "70 x-.8 y.2", "100"] }, hills: { d: 620, k: ["0", "34 x-1.800 y.5", "70 x.7 y-.2", "100"] } } },
  { id: "refresh", name: "Try again", group: "App", says: "Winds back, then whips all the way round",
    body: G("r", G("ring", L("M20.200 12a8.200 8.200 0 1 1-2.600-6"), G("h1", L(TIP)), G("h2", T("rotate(133 12 12) translate(24 0) scale(-1 1)", L(TIP))))),
    on: [{ name: "Undo", says: "The ring turns back and the point crosses to its other end", o: { h1: [17.6, 6], h2: [20.2, 12] }, from: { h2: "s0" }, to: { ring: "r-133", h1: "s0", h2: "s1" }, a: { r: { d: 580, o: [12, 12], k: ["0", "24 r42 ~o", "78 r-372", "100 r-360"] } } }],
    a: { r: { d: 580, o: [12, 12], k: ["0", "24 r-42 ~o", "78 r372", "100 r360"] } } },
  { id: "more", name: "More", group: "App", says: "Holds still",
    body: G("a", C(5, 12, 2.200)) + G("b", C(12, 12, 2.200)) + G("c", C(19, 12, 2.200)),
    on: [{ name: "More, upright", says: "The row stands up", to: { a: "x7 y-7", c: "x-7 y7" } }],
    a: {} },
  { id: "done", name: "Done", group: "App", says: "Rewinds to the corner, then strikes again",
    body: G("t", L("M4 12.8L9.3 18.1L20 6.6", 2.5, `pathLength="1" stroke-dasharray="1 2" ${shapes("M4 12.8L9.3 18.1L20 6.6", "M1.5 12.8L6.7 18L15.9 7.9")}`)) + G("t2", L("M9.3 18.1L9.3 18.1L20 6.6", 2.5, `pathLength="1" stroke-dasharray="1 2" ${shapes("M9.3 18.1L9.3 18.1L20 6.6", "M12.2 17L13.2 18L22.5 7.9")}`)), on: [{ name: "Seen", says: "The tick parts into two", a: { t: { d: 440, o: [6.7, 18], k: ["0", "38 r-9", "72 r3", "100"] }, t2: { d: 440, w: 70, o: [13.2, 18], k: ["0", "38 r-9", "72 r3", "100"] } } }],
    a: { t2: { d: 460, o: [9.3, 18], k: ["0", "40 d.88", "76 d0 s1.05", "100 d0"] }, t: { d: 460, o: [9.3, 18], k: ["0", "40 d.6", "76 d0 s1.05", "100 d0"] } } },
  { id: "chevron", name: "Closed list", group: "App", says: "Both arms flatten out, then fold back past the point",
    body: G("all", G("l", L("M5.200 9 12 15.600")), G("r", L("M18.800 9 12 15.600"))),
    on: [{ name: "Open list", says: "Turns from right to down", o: { all: [12, 12.3] }, from: { all: "r-90" }, to: { all: "r0" } },
      { name: "Up", says: "Turns to point up", to: { all: "r180" } }, { name: "Back", says: "Turns to point back", to: { all: "r90" } }],
    a: { l: { d: 420, o: [12, 15.6], k: ["0", "38 r-26", "72 r7", "100"] }, r: { d: 420, o: [12, 15.6], k: ["0", "38 r26", "72 r-7", "100"] } } },
  { id: "close", name: "Close", group: "App", says: "Snips shut like scissors and opens again",
    body: G("a", L("M5.600 5.600 18.400 18.400")) + G("b", L("M18.400 5.600 5.600 18.400")),
    a: { a: { d: 420, o: [12, 12], k: ["0", "38 r40 ~o", "74 r-6", "100"] }, b: { d: 420, o: [12, 12], k: ["0", "38 r-40 ~o", "74 r6", "100"] } } },
  { id: "leave", name: "Leave server", group: "App", says: "The door swings and the arrow steps out",
    body: G("door", P(poly([2.4, 4.8, 2.600], [12, 1.9, 2.200], [12, 22.100, 2.200], [2.400, 19.200, 2.600]) + hole(9, 12, 1.150), 'fill-rule="evenodd"')) + G("arrow", L("M14.900 12H21.600M18.300 8.500 21.800 12l-3.500 3.500")),
    on: [{ name: "Join", says: "The arrow turns round and heads in", o: { arrow: [18.3, 12] }, to: { arrow: "r180" }, a: { door: { d: 560, o: [2.4, 12], k: ["0", "34 sx.6 j6", "62 sx1.04", "100"] }, arrow: { d: 560, k: ["0", "34 x2", "66 x-1.500", "100"] } } }],
    a: { door: { d: 560, o: [2.4, 12], k: ["0", "34 sx.5 j7", "56 sx.55 j6 ~i", "80 sx1.05", "100"] }, arrow: { d: 560, k: ["0", "20 x-5", "56 x1.800", "80 x1.200", "100"] } } },
  { id: "clock", name: "Recent", group: "App", says: "An hour goes by in half a second",
    body: C(12, 12, 10.2), cut: G("m", L("M12 12V5.900", 2)) + G("h", L("M12 12 15.900 14.200", 2)),
    a: { m: { d: 640, o: [12, 12], k: ["0 ~m", "82 r366", "100 r360"] }, h: { d: 640, o: [12, 12], k: ["0", "76 r30", "100"] } } },
  { id: "streak", name: "Streak", group: "App", says: "The flame licks up, and the core flickers against it",
    body: G("f", P("M12.900 1.900c.500 3.500 2.400 5 4.200 7.100 1.700 2 2.900 3.900 2.900 6.300 0 4-3.300 6.900-8 6.900s-8-2.900-8-7.100c0-2.900 1.500-5.100 3.300-6.900.6-.6 1.500-.3 1.700.5.2.800.5 1.400 1 1.900 1.300-2 1.700-5 1.300-8.200-.1-1.100 1.400-1.600 1.600-.5Z")), cut: G("core", P("M12.200 12.600c.3 1.600 2.700 2.500 2.700 4.900 0 1.700-1.300 2.800-2.900 2.800s-2.900-1.100-2.900-2.700c0-2.100 1.900-2.900 2.200-4.900.1-.6.8-.7.9-.1Z")),
    a: { f: { d: 640, o: [12, 22], k: ["0", "20 sy1.1 sx.93 k-5", "42 sy.93 sx1.05 k5", "64 sy1.07 sx.96 k-3", "84 k1", "100"] }, core: { d: 640, o: [12, 20], k: ["0", "20 sy.7", "42 sy1.25", "64 sy.8", "100"] } } },
  { id: "discover", name: "Discover", group: "App", says: "The needle swings wide and finds north",
    body: C(12, 12, 10.2), cut: G("nd", P(poly([17.2, 6.8, 1], [13.700, 13.700, 1.1], [6.8, 17.2, 1], [10.3, 10.3, 1.1]))), top: C(12, 12, 1.25),
    a: { nd: { d: 780, o: [12, 12], k: ["0", "24 r118", "46 r-48", "64 r24", "82 r-9", "100"] } } },
  { id: "arrow", name: "Next", group: "Arrows", says: "Draws back like a bow and lets go",
    body: G("all", G("shaft", L("M4 12H19.600")), G("head", L("M13.800 5.800 20 12l-6.200 6.200"))),
    on: [["Back", 180], ["Up", -90], ["Down", 90]].map(([name, r]) => ({ name, says: "Swings round to its new heading", to: { all: `r${r}` } })),
    a: { shaft: { d: 480, o: [4, 12], k: ["0", "36 sx.82", "68 sx1.05", "100"] }, head: { d: 480, k: ["0", "36 x-3", "68 x1", "100"] } } },
  { id: "toedge", name: "Move to", group: "Arrows", says: "Runs up to the wall and nudges it",
    body: G("all", G("arrow", L("M3.400 12H15.400M10.200 6.800 15.600 12l-5.400 5.200")), G("wall", L("M20.400 4.200V19.800"))),
    on: [["To the top", -90], ["To the bottom", 90]].map(([name, r]) => ({ name, says: "Swings round to the other wall", to: { all: `r${r}` } })),
    a: { arrow: { d: 500, k: ["0", "32 x-1.700 ~i", "56 x1.500", "78 x-.4", "100"] }, wall: { d: 500, k: ["0", "50", "64 x1.200", "82 x-.3", "100"] } } },
  { id: "open", name: "Open outside", group: "Arrows", says: "The arrow darts out of the box and back",
    body: L("M10.200 4H8a4.400 4.400 0 0 0-4.400 4.400V16A4.400 4.400 0 0 0 8 20.400h7.600A4.400 4.400 0 0 0 20 16v-2.200") + G("arrow", L("M11.400 12.600 20.400 3.600M14.200 3.400H20.600V9.800")),
    a: { arrow: { d: 480, k: ["0", "30 x-1.200 y1.200 ~i", "56 x1.700 y-1.700", "80 x-.3 y.3", "100"] } } },
  { id: "collapse", name: "Collapse all", group: "Arrows", says: "The two points squeeze a spring between them",
    body: G("t", V("M6.4 4.2L12 9.6L17.6 4.2", "M6.4 9L12 3.6L17.6 9")) + G("b", V("M6.4 19.8L12 14.4L17.6 19.8", "M6.4 15L12 20.4L17.6 15")),
    on: [{ name: "Expand all", says: "Each point folds through and faces out", a: { t: { d: 460, k: ["0", "38 y1.400", "70 y-.8", "100"] }, b: { d: 460, k: ["0", "38 y-1.400", "70 y.8", "100"] } } }],
    a: { t: { d: 460, k: ["0", "38 y1.200 sx1.080", "70 y-.7", "100"] }, b: { d: 460, k: ["0", "38 y-1.200 sx1.080", "70 y.7", "100"] } } },
  { id: "menu", name: "Menu", group: "App", says: "The bars breathe out one after the other",
    body: G("a", V("M4 6L20 6", "M5.6 5.6L18.4 18.4")) + G("m", L("M4 12H20")) + G("b", V("M4 18L20 18", "M5.6 18.4L18.4 5.6")),
    on: [{ name: "Close menu", says: "The outer bars cross as the middle one folds away", to: { m: "sx0 o0" }, a: { a: { d: 420, o: [12, 12], k: ["0", "38 r-16", "72 r5", "100"] }, b: { d: 420, o: [12, 12], k: ["0", "38 r16", "72 r-5", "100"] } } }],
    a: { a: { d: 380, o: [4, 6], k: ["0", "42 sx.72", "76 sx1.04", "100"] }, m: { d: 380, w: 60, o: [4, 12], k: ["0", "42 sx.72", "76 sx1.04", "100"] }, b: { d: 380, w: 120, o: [4, 18], k: ["0", "42 sx.72", "76 sx1.04", "100"] } } },
  { id: "filter", name: "Filter", group: "App", says: "The bars narrow like something passing through",
    body: G("a", L("M3.400 6.200H20.600")) + G("b", V("M6.8 12L17.2 12", "M3.4 12L14.4 12")) + G("c", V("M10.2 17.800L13.8 17.800", "M3.4 17.800L8.200 17.800")),
    on: [{ name: "Sort", says: "The short bars slide to the left edge", a: { a: { d: 420, o: [3.4, 6], k: ["0", "40 sx.7", "74 sx1.03", "100"] }, b: { d: 420, w: 40, o: [3.4, 12], k: ["0", "40 sx1.3", "74 sx.97", "100"] }, c: { d: 420, w: 80, o: [3.4, 18], k: ["0", "40 sx2", "74 sx.95", "100"] } } }],
    a: { a: { d: 420, o: [12, 6], k: ["0", "40 sx.74", "74 sx1.03", "100"] }, b: { d: 420, w: 60, o: [12, 12], k: ["0", "40 sx.66", "74 sx1.05", "100"] }, c: { d: 420, w: 120, o: [12, 18], k: ["0", "40 sx.4", "74 sx1.15", "100"] } } },
  { id: "view", name: "Grid view", group: "App", says: "The tiles lean out from the middle and snap home",
    body: [["a", 2.6, 2.6, 2.6, 4.2, 5.6, 6], ["b", 12.8, 2.6, 10, 4.6, 11.4, 5.2], ["c", 2.6, 12.8, 2.6, 13.8, 5.6, 6], ["d", 12.8, 12.8, 10, 14.2, 11.4, 5.2]].map(([p, x, y, X, Y, w, h]) => G(p, VP(sq(x, y, 8.6, 8.6, 2.800), sq(X, Y, w, h, 1.8)))).join(""),
    on: [{ name: "List view", says: "The right tiles stretch into lines beside their pictures", a: { b: { d: 440, o: [10, 7], k: ["0", "40 sx.76", "74 sx1.04", "100"] }, d: { d: 440, w: 70, o: [10, 17], k: ["0", "40 sx.76", "74 sx1.04", "100"] } } }],
    a: { a: { d: 440, k: ["0", "42 x-.9 y-.9 r-6", "76 x.2 y.2", "100"] }, b: { d: 440, k: ["0", "42 x.9 y-.9 r6", "76 x-.2 y.2", "100"] }, c: { d: 440, k: ["0", "42 x-.9 y.9 r6", "76 x.2 y-.2", "100"] }, d: { d: 440, k: ["0", "42 x.9 y.9 r-6", "76 x-.2 y-.2", "100"] } } },
  { id: "grip", name: "Drag handle", group: "App", says: "Holds still", body: [5.6, 12, 18.4].map(y => C(8.4, y, 1.8) + C(15.6, y, 1.8)).join(""), a: {} },
  { id: "apps", name: "Apps", group: "App", says: "The plus rolls a quarter turn among the tiles",
    body: Q(2.4, 2.4, 8.8, 8.8, 2.9) + Q(12.8, 2.4, 8.8, 8.8, 2.9) + Q(2.4, 12.8, 8.8, 8.8, 2.9) + G("plus", L("M17.200 13.600V20.800M13.600 17.200H20.800")),
    a: { plus: { d: 500, o: [17.2, 17.2], k: ["0", "22 r-14", "70 r97", "100 r90"] } } },

  { id: "status", name: "Info", group: "Status", says: "The dot bounces on its stem",
    body: C(12, 12, 10.2), cut: G("m", G("s", V("M12 11.4L12 16.6", ["M12 7.2L12 12.4", "M7.7 12.5L10.6 15.4", "M8.7 8.7L15.3 15.3", "M12 7.8L12 16.2", "M12 12L12 12"], 2.3)), G("d", V("M12 7.6L12 7.6", ["M12 16.4L12 16.400", "M10.6 15.4L16.4 9.1", "M8.7 15.3L15.3 8.7", "M7.8 12L16.2 12", "M7.8 12L16.2 12"], 2.3))),
    on: [{ name: "Problem", says: "The dot drops through to the foot", a: { m: { d: 480, o: [12, 12], k: ["0", "24 r12", "50 r-9", "76 r4", "100"] } } },
      { name: "Success", says: "Dot and stem join into a tick", a: { m: { d: 440, o: [10.6, 15.4], k: ["0", "38 s.8 r-10", "72 s1.09", "100"] } } },
      { name: "Failed", says: "The two strokes cross", a: { m: { d: 440, o: [12, 12], k: ["0", "38 s.72", "72 s1.1", "100"] } } },
      { name: "Add", says: "The two strokes square up", a: { m: { d: 500, o: [12, 12], k: ["0", "22 r-14", "70 r97", "100 r90"] } } },
      { name: "Remove", says: "The upright folds into the bar", a: { m: { d: 440, o: [12, 12], k: ["0", "38 sx.6", "72 sx1.1", "100"] } } }],
    a: { d: { d: 520, k: ["0", "30 y-1.700 ~i", "54 y.9", "76 y-.4", "100"] }, s: { d: 520, o: [12, 16.6], k: ["0", "30 sy1.05", "54 sy.82", "76 sy1.03", "100"] } } },
  { id: "warning", name: "Warning", group: "Status", says: "Teeters on its base and drops flat",
    body: P(poly([12, 1.2, 4.2], [23.400, 21.4, 4.6], [.6, 21.4, 4.6])), cut: L("M12 9.200v4.200M12 17.400v.01", 2.4), wrap: "tri",
    a: { tri: { d: 560, o: [20.6, 21.2], k: ["0", "34 r7 ~i", "58 r-1", "76 r2", "100"] } } },
  { id: "prohibit", name: "Not allowed", group: "Status", says: "The bar spins half a turn inside the ring",
    body: L("M12 2.900a9.100 9.100 0 1 0 0 18.200a9.100 9.100 0 1 0 0-18.200Z", 2.5) + G("bar", L("M6 6 18 18", 2.5)),
    a: { bar: { d: 540, o: [12, 12], k: ["0", "20 r-14", "74 r188", "100 r180"] } } },
  { id: "timer", name: "Timer", group: "Status", says: "The button clicks and the hand sweeps a lap",
    body: C(12, 13.6, 8.6) + G("btn", L("M9.800 2.400h4.400", 2.4)) + G("lug", L("M19.200 5.600 20.400 6.800", 2.2)), cut: G("hand", L("M12 13.600V9.200", 2)),
    a: { btn: { d: 300, k: ["0", "45 y1.200", "100"] }, hand: { d: 640, w: 60, o: [12, 13.6], k: ["0 ~m", "84 r367", "100 r360"] } } },
  { id: "bulb", name: "Idea", group: "Status", says: "Swells as it warms up",
    body: G("bulb", P("M12 4.600c-3.700 0-6.400 2.700-6.400 6.200 0 2.200 1 3.800 2.300 5 .5.500.8 1 .8 1.600h6.600c0-.600.3-1.100.8-1.600 1.300-1.200 2.300-2.800 2.300-5 0-3.500-2.700-6.200-6.400-6.200Z")) + G("cap", L("M10 20.700h4", 2.4)) + G("ray", L("M12 1.200v.6M3.700 4.100l.5.5M20.300 4.100l-.5.5M1.600 11.600h.6M22.400 11.600h-.6", 1.9)),
    on: [{ name: "Light off", says: "The rays draw back into the bulb", o: { ray: [12, 11] }, to: { ray: "s.6 o0" }, a: { bulb: { d: 460, o: [12, 20], k: ["0", "38 r-6", "72 r3", "100"] } } }],
    a: { bulb: { d: 520, o: [12, 17.4], k: ["0", "40 s1.06", "74 s.99", "100"] }, ray: { d: 520, o: [12, 11], k: ["0", "24 s.92 o.4", "56 s1.08 o1", "100"] } } },

  { id: "bolt", name: "Bolt", group: "Status", says: "Pulls up its own line, then strikes",
    body: G("z", P(poly([14.4, 1.7, 1.3], [4.2, 13.7, 1.6], [10.9, 13.7, .8], [9.6, 22.3, 1.3], [19.8, 10.300, 1.6], [13.1, 10.300, .8]))),
    a: { z: { d: 460, o: [12, 12], k: ["0", "34 x1.100 y-1.600 s.95", "54 x-.9 y1.500 s1.05 ~o", "76 x.3 y-.4", "100"] } } },
  { id: "flag", name: "Report", group: "People", says: "Catches the wind",
    body: L("M4.800 3.200V21") + G("cloth", P("M7.400 4.300C10.200 3 12.600 5.200 15.300 4.900c1.300-.1 2.300-.5 3.200-.9 1-.5 2 .1 2 1.200v8.200c0 .8-.4 1.400-1.100 1.700-1.100.5-2.400.9-4.100.9-2.700 0-5-1.900-7.900-.8Z")),
    a: { cloth: { d: 640, o: [7.4, 10], k: ["0", "26 j-8 sx.95", "54 j7 sx1.03", "78 j-3", "100"] } } },
  { id: "gavel", name: "Ban", group: "People", says: "Raised, brought down, and the block jumps",
    body: G("gavel", T("rotate(-45 12 10)", Q(7.4, .8, 9.2, 3.4, 1.5), Q(8.5, 5.7, 7, 5.8, .9), Q(7.4, 13, 9.2, 3.4, 1.5)), L("M8.400 12.200 3 17.400", 2.8)) + G("block", L("M12.400 20.900H20.600", 2.6)),
    a: { gavel: { d: 540, o: [3, 18], k: ["0", "38 r-20 ~i", "60 r7", "78 r-2", "100"] }, block: { d: 540, k: ["0", "58", "70 y.9", "86 y-.3", "100"] } } },
  { id: "usersettings", name: "Manage members", group: "People", badge: "gear", says: "The gear at their shoulder turns a tooth",
    body: C(9.4, 7.2, 4.7) + P("M1.800 19.400c0-3.700 3.200-5.900 7.600-5.900s7.600 2.200 7.600 5.900c0 1.400-1 2.300-2.400 2.300H4.200c-1.400 0-2.400-.9-2.400-2.300Z"), shown: { gear: "s1" },
    a: { gear: { d: 500, o: [18.3, 18], k: ["0", "20 r-10", "66 r52", "100 r45"] } } },
  { id: "account", name: "Account", group: "People", says: "Ducks out of the frame and pops back up",
    body: C(12, 12, 10.2), cut: G("h", C(12, 9.4, 3.3)) + G("s", P("M5.700 18.200C6.700 15.800 9.100 14.400 12 14.400S17.300 15.800 18.300 18.200C16.700 19.800 14.500 20.700 12 20.700S7.300 19.800 5.700 18.200Z")),
    a: { h: { d: 520, o: [12, 13], k: ["0", "40 y2.600 s.9", "74 y-.7", "100"] }, s: { d: 520, o: [12, 20.7], k: ["0", "40 sy.6", "74 sy1.06", "100"] } } },
  { id: "idcard", name: "ID", group: "People", says: "Turns on its edge and shows its face again", wrap: "card",
    body: Q(1.6, 4, 20.8, 16, 4.6), cut: C(8, 10, 2.2) + P("M4.600 15.800c.3-1.700 1.700-2.700 3.400-2.700s3.100 1 3.400 2.700Z") + L("M14.400 9.800H18.600M14.400 14H17.200", 1.8),
    a: { card: { d: 560, o: [12, 12], k: ["0", "42 sx.24 j-5", "76 sx1.04 j1", "100"] } } },
  { id: "tag", name: "Role", group: "People", says: "Swings from its hole", wrap: "tag",
    body: P("M11.900 2.600H18.200c2 0 3.200 1.200 3.200 3.200V12.100c0 1.100-.4 2.100-1.200 2.900l-5.600 5.600c-1.400 1.400-3.200 1.400-4.600 0L3.400 14c-1.400-1.400-1.400-3.200 0-4.600L9 3.800C9.800 3 10.800 2.600 11.900 2.600Z"), cut: C(16.6, 7.4, 1.7),
    a: { tag: { d: 640, o: [16.6, 7.4], k: ["0", "24 r-16", "50 r11", "74 r-5", "100"] } } },
  { id: "gem", name: "Boost", group: "People", says: "The facets part and catch the light",
    body: G("l", P(poly([6, 3, .9], [9, 3, .4], [6.9, 8.4, .5], [1.2, 8.4, 1.3]))) + G("m", P(poly([10.7, 3, .4], [13.3, 3, .4], [15.400, 8.4, .5], [8.6, 8.4, .5]))) + G("r", P(poly([15, 3, .4], [18, 3, .9], [22.8, 8.4, 1.3], [17.1, 8.4, .5]))) + G("b1", P(poly([1.4, 9.9, 1.2], [7, 9.9, .5], [10.4, 20.2, .5]))) + G("b2", P(poly([8.6, 9.9, .5], [15.4, 9.9, .5], [12, 21.4, 1.2]))) + G("b3", P(poly([17, 9.9, .5], [22.6, 9.9, 1.2], [13.6, 20.2, .5]))),
    a: { l: { d: 520, k: ["0", "42 x-1.200 y-.6", "76 x.2", "100"] }, m: { d: 520, k: ["0", "42 y-1.300", "76 y.2", "100"] }, r: { d: 520, k: ["0", "42 x1.200 y-.6", "76 x-.2", "100"] }, b1: { d: 520, k: ["0", "42 x-1.100 y.5", "76 x.2", "100"] }, b2: { d: 520, k: ["0", "42 y1.200", "76 y-.2", "100"] }, b3: { d: 520, k: ["0", "42 x1.100 y.5", "76 x-.2", "100"] } } },
  { id: "trophy", name: "Trophy", group: "People", says: "Hoisted, and shown to both sides",
    body: G("cup", P("M7.200 2.200h9.600c.9 0 1.500.6 1.500 1.500v5.100c0 3.700-2.600 6.300-6.300 6.300S5.700 12.500 5.700 8.800V3.700c0-.9.6-1.500 1.500-1.500Z"), L("M5 4.900H3.600c-1 0-1.500.5-1.400 1.500.2 2 1.300 3.600 3.300 4.300M19 4.900h1.400c1 0 1.500.5 1.400 1.500-.2 2-1.300 3.600-3.300 4.300", 1.9), L("M12 14.500V18", 2.6)) + G("base", Q(6.6, 18.600, 10.8, 3.300, 1.5)),
    a: { cup: { d: 640, o: [12, 17], k: ["0", "24 y-2 r-9", "54 y-2 r9", "80 y.3 r-1", "100"] }, base: { d: 640, o: [12, 21.9], k: ["0", "70", "82 sy.84 sx1.04", "100"] } } },

  { id: "window", name: "App window", group: "Things", says: "Rolls up into its title bar and back down",
    body: Q(1.8, 3, 20.4, 5.700, 2.6) + G("pane", P("M1.800 10.200H22.200V15c0 4-2 6-6 6H7.800c-4 0-6-2-6-6Z")), cut: C(5.4, 5.85, 1) + C(8.6, 5.85, 1),
    a: { pane: { d: 520, o: [12, 10.2], k: ["0", "42 sy.4", "76 sy1.05", "100"] } } },
  { id: "file", name: "File", group: "Things", says: "The lines wind back and are typed again",
    body: P("M8.200 1.800H12.200V6.400c0 2.300 1.100 3.400 3.400 3.400H20.200V16.600c0 3.700-1.900 5.600-5.600 5.600H9.400c-3.700 0-5.600-1.900-5.600-5.600V6.200C3.800 3.300 5.300 1.800 8.200 1.800Z") + P("M13.700 2.400c0-.500.6-.8 1-.4l5.100 5.200c.4.4.1 1.100-.5 1.100h-3.500c-1.400 0-2.100-.7-2.100-2.100Z"), cut: G("a", D("M8 13.400H16", 1.8)) + G("b", D("M8 17.300H13.200", 1.8)),
    a: { a: { d: 460, k: ["0", "42 d.75", "100 d0"] }, b: { d: 460, w: 90, k: ["0", "42 d.8", "100 d0"] } } },
  { id: "note", name: "Note", group: "Things", says: "The cover lifts on its rings",
    body: G("cover", P(sq(5.4, 2.200, 15.600, 19.600, 4.2) + sq(10.200, 7.200, 7, 1.9, .95) + sq(10.200, 11.200, 4.600, 1.900, .95), 'fill-rule="evenodd"')), cut: L("M2.800 7.800H7M2.800 16.200H7", 4.4), top: L("M3.200 7.800H6.800M3.200 16.200H6.800", 1.9),
    a: { cover: { d: 540, o: [5.4, 12], k: ["0", "42 sx.74 j-7", "76 sx1.03 j1", "100"] } } },
  { id: "signature", name: "Signature", group: "Things", says: "Signs again in one stroke",
    body: G("ink", D("M3 14.600C5.400 14.600 9.400 9.400 9.400 5.900 9.400 4.300 8.500 3.500 7.500 3.500 6 3.500 5.200 5.600 5.200 8.600 5.200 13.200 6.800 16.200 9 16.200 11.300 16.200 11.600 11.200 13.400 11.200 14.900 11.200 13.900 15.600 15.700 15.600 17.200 15.600 17.600 13.400 21 13.400")) + G("rule", L("M3 20.800H21")),
    a: { ink: { d: 700, k: ["0", "36 d.7", "100 d0"] }, rule: { d: 700, o: [3, 20.8], k: ["0", "36 sx.9", "80 sx1.02", "100"] } } },
  { id: "archive", name: "Archive", group: "Things", says: "The lid presses down and the label slides across",
    body: G("lid", Q(1.800, 3, 20.4, 5.2, 2.1)) + G("box", P("M3.200 9.700H20.800V16c0 3.400-1.600 5-5 5H8.200c-3.400 0-5-1.600-5-5Z")), cut: G("slot", L("M9.800 13.600H14.200", 2)),
    a: { lid: { d: 500, o: [12, 8.2], k: ["0", "34 y-1.500", "60 y.6 sx1.03", "80 y-.1", "100"] }, box: { d: 500, o: [12, 21], k: ["0", "46", "62 sy.94 sx1.02", "100"] }, slot: { d: 500, o: [12, 13.6], k: ["0", "34 sx.55", "66 sx1.300", "100"] } } },
  { id: "cloud", name: "Cloud", group: "Things", says: "Drifts over and puffs up as it settles",
    body: G("puff", P("M6.900 20C3.800 20 1.400 17.700 1.400 14.800C1.400 12.200 3.200 10.100 5.700 9.600C6.500 6.300 9.400 4 12.800 4C16.600 4 19.700 6.800 20.200 10.500C21.800 11.300 22.600 13 22.600 14.900C22.600 17.800 20.400 20 17.500 20Z")),
    a: { puff: { d: 560, o: [12, 20], k: ["0", "34 x1.200 sy.94 sx1.03", "68 x-.400 sy1.05 sx.98", "100"] } } },
  { id: "envelope", name: "Mail", group: "Things", says: "The flap flutters",
    body: G("body", Q(1.6, 4, 20.8, 16, 4.800)), cut: G("flap", V("M1.4 5.6L10.2 12.4C11.3 13.2 12.7 13.2 13.8 12.4L22.6 5.6", "M2.6 10L10.2 14.9C11.3 15.6 12.7 15.6 13.8 14.9L21.4 10", 1.7)), top: G("lift", VP("M12 10L12 10L12 10L12 10L12 10Z", "M3.4 7.700L11 2.500C11.600 2.100 12.400 2.100 13 2.500L20.6 7.700Z".replace(/C[^L]*/, "L13 2.5L13 2.5")) ),
    on: [{ name: "Opened", says: "The front drops and the flap stands up behind it", o: { body: [12, 21.2], lift: [12, 8] }, from: { lift: "sy0" }, to: { body: "sy.74 y1", lift: "sy1" }, a: { lift: { d: 480, o: [12, 7.7], k: ["0", "38 sy.7", "72 sy1.08", "100"] } } }],
    a: { flap: { d: 520, o: [12, 4], k: ["0", "34 sy.62", "64 sy1.1", "84 sy.97", "100"] } } },
  { id: "at", name: "Mention", group: "Things", says: "The tail uncurls and winds back round",
    body: G("a", D("M15.900 8.200V13.300a2.650 2.650 0 0 0 5.300 0V12A9.200 9.200 0 1 0 17.400 19.400")) + G("o", L("M12 8.100a3.900 3.900 0 1 0 0 7.800a3.900 3.900 0 1 0 0-7.800Z")),
    a: { a: { d: 600, k: ["0", "40 d.4", "100 d0"] }, o: { d: 600, o: [12, 12], k: ["0", "40 s.86", "76 s1.05", "100"] } } },
  { id: "keyboard", name: "Keyboard", group: "Things", says: "A quick word is typed across the keys",
    body: Q(1.4, 4.6, 21.2, 14.8, 4.600), cut: [["a", 6, 9.2], ["b", 10, 9.2], ["c", 14, 9.2], ["d", 18, 9.2]].map(([p, x, y]) => G(p, C(x, y, 1.15))).join("") + G("sp", L("M8 14.700H16", 2)),
    a: { b: { d: 220, o: [10, 9.2], k: ["0", "45 s.35", "100"] }, d: { d: 220, w: 90, o: [18, 9.2], k: ["0", "45 s.35", "100"] }, a: { d: 220, w: 180, o: [6, 9.2], k: ["0", "45 s.35", "100"] }, c: { d: 220, w: 270, o: [14, 9.2], k: ["0", "45 s.35", "100"] }, sp: { d: 260, w: 380, o: [12, 14.7], k: ["0", "45 sx.7", "100"] } } },
  { id: "phone", name: "Phone", group: "Things", says: "Buzzes twice on the table", wrap: "phone",
    body: Q(5.6, 1.4, 12.8, 21.2, 4.200), cut: L("M10.600 19H13.400", 1.7),
    a: { phone: { d: 560, o: [12, 12], k: ["0", "8 x.7 r2", "18 x-.7 r-2", "28 x.6 r2", "38 x0 r0", "52 x0", "62 x.6 r2", "72 x-.6 r-2", "84 x.3 r1", "100"] } } },
  { id: "usb", name: "Security key", group: "Things", says: "Pushed home into its port",
    body: G("key", Q(5.6, 8.8, 12.800, 13.600, 3.8)) + G("plug", P("M7.800 7.300V3.200c0-.9.5-1.400 1.400-1.400h5.600c.9 0 1.400.5 1.400 1.400V7.300ZM9.700 4.200V5.700h1.500V4.200ZM12.800 4.200V5.700h1.500V4.200Z", 'fill-rule="evenodd"')), cut: G("key", L("M12 13.400V17.800", 2.1)),
    a: { key: { d: 500, k: ["0", "30 y1 ~i", "56 y-1.600", "80 y.3", "100"] }, plug: { d: 500, o: [12, 3], k: ["0", "30 sy1.1", "56 sy.7", "80 sy1.04", "100"] } } },
  { id: "palette", name: "Appearance", group: "Things", says: "The wells fill one after another",
    body: P("M12 1.800C6.200 1.800 1.800 6.300 1.800 12S6.200 22.200 11.600 22.200c1.800 0 2.700-1.100 2.700-2.500 0-1.500-1-2-1-3.300 0-1.200.9-2 2.300-2h2.200c2.700 0 4.400-1.600 4.400-4.300C22.200 5.300 17.700 1.800 12 1.800Z"), cut: [["a", 6.6, 13.2], ["b", 7.8, 8], ["c", 12.4, 6], ["d", 17, 8.300]].map(([p, x, y]) => G(p, C(x, y, 1.45))).join(""),
    a: { a: { d: 280, o: [6.6, 13.2], k: ["0", "46 s1.45", "100"] }, b: { d: 280, w: 80, o: [7.8, 8], k: ["0", "46 s1.45", "100"] }, c: { d: 280, w: 160, o: [12.4, 6], k: ["0", "46 s1.45", "100"] }, d: { d: 280, w: 240, o: [17, 8.3], k: ["0", "46 s1.45", "100"] } } },
  { id: "place", name: "Location", group: "Things", says: "Lifts off the map and drops back on its point",
    body: G("pin", P("M12 1.600c-4.700 0-8.200 3.500-8.200 8 0 5 4.200 9 6.700 11.900.8.900 2.200.9 3 0 2.500-2.900 6.700-6.900 6.700-11.900 0-4.500-3.500-8-8.200-8Z" + hole(12, 9.6, 2.9), 'fill-rule="evenodd"')),
    a: { pin: { d: 540, o: [12, 22], k: ["0", "34 y-2.800 sy1.03 ~i", "58 sy.88 sx1.07", "80 sy1.03 sx.98", "100"] } } },
  { id: "scissors", name: "Cut", group: "Things", says: "Two quick snips",
    body: G("a", L("M8.300 8.300 20.400 19.400"), L("M6 3.400a2.900 2.900 0 1 0 0 5.800a2.900 2.900 0 1 0 0-5.800Z")) + G("b", L("M8.300 15.700 20.400 4.600"), L("M6 14.800a2.900 2.900 0 1 0 0 5.800a2.900 2.900 0 1 0 0-5.800Z")),
    a: { a: { d: 560, o: [12.3, 12], k: ["0", "22 r-24", "44 r5", "66 r-24", "86 r3", "100"] }, b: { d: 560, o: [12.3, 12], k: ["0", "22 r24", "44 r-5", "66 r24", "86 r-3", "100"] } } },
  { id: "leaf", name: "Nature", group: "Things", says: "Lifts at the stem as if in a breeze", wrap: "leaf",
    body: P("M20.800 3c.5 0 .9.400.9.900.500 9.600-3.500 15.900-10.300 15.900-4.700 0-7.900-3-7.900-7.200C3.500 6.200 10.200 3.200 20.800 3Z"), cut: L("M2 22 13.800 10.200", 1.7), top: L("M3 21 5.400 18.600", 2.1),
    a: { leaf: { d: 660, o: [3, 21], k: ["0", "28 r-10 k3", "58 r6 k-2", "80 r-2", "100"] } } },
  { id: "ball", name: "Sports", group: "Things", says: "Rolls away a little and rolls back", wrap: "ball",
    body: C(12, 12, 10.2), cut: L(poly([12, 7.4, .5], [16.4, 10.6, .5], [14.7, 15.7, .5], [9.3, 15.7, .5], [7.6, 10.6, .5]), 1.6) + L("M12 7.400V1M16.400 10.600 23 8.500M14.700 15.700 18.700 21.200M9.300 15.700 5.300 21.200M7.600 10.600 1 8.500", 1.6),
    a: { ball: { d: 640, o: [12, 12], k: ["0", "42 x2.200 r42", "78 x-.5 r-9", "100"] } } },
  { id: "airplane", name: "Travel", group: "Things", says: "Banks one way, then the other", wrap: "plane",
    body: T("rotate(45 12 12)", P("M12 .8c1.100 0 1.900 1.300 1.900 3.200V8.400l7.300 4.500c.6.400 1 1 1 1.700v.9c0 .600-.5 1-1.100.8L13.900 14v4.600l2.200 1.700c.4.300.6.700.6 1.200v.5c0 .500-.4.800-.9.700L12 21.700l-3.800 1c-.5.100-.9-.2-.9-.7v-.5c0-.500.2-.9.600-1.200l2.200-1.700V14L2.900 16.300c-.6.200-1.100-.2-1.100-.8v-.9c0-.7.4-1.300 1-1.700L10.100 8.400V4C10.100 2.100 10.900.8 12 .8Z")),
    a: { plane: { d: 640, o: [12, 12], k: ["0", "30 r-12 x.8 y-1 s.96", "66 r9 x1 y-.6 s1.03", "100"] } } },
  { id: "rocket", name: "Launch activity", group: "Things", says: "Shudders, lifts, and the flame stretches",
    body: G("ship", T("rotate(45 12 12)", P("M12 .6c3 2.300 4.500 5.500 4.500 9.300 0 2.400-.5 4.700-1.400 6.900H8.900C8 14.600 7.500 12.300 7.500 9.900 7.500 6.100 9 2.900 12 .6Z" + hole(12, 9, 1.9), 'fill-rule="evenodd"'), P("M6 11.200c.1 1.900.5 3.700 1.100 5.400L4.900 18.300c-.5.400-1.200 0-1.200-.600V15.300c0-1.700.8-3.200 2.300-4.100ZM18 11.200c-.1 1.900-.5 3.700-1.100 5.400l2.200 1.700c.5.400 1.200 0 1.200-.6V15.300c0-1.700-.8-3.200-2.300-4.100Z"))) + G("fire", T("rotate(45 12 12)", P("M10 18.300h4c.4 0 .6.400.5.700-.4 1.600-1.200 3-2.500 4.200-1.300-1.200-2.100-2.600-2.500-4.200-.1-.3.1-.7.500-.7Z"))),
    a: { ship: { d: 640, k: ["0", "14 x-.8 y.6", "26 x-.3 y.9", "38 x-.7 y.5", "66 x1.200 y-1.200", "100"] }, fire: { d: 640, o: [7.5, 16.5], k: ["0", "20 s.8", "40 s1.05", "66 x.8 y-.8 s1.4", "100"] } } },
  { id: "p2p", name: "Waffle P2P", group: "Things", says: "The cells squeeze together and the honey rises",
    body: G("a", `<path d="M6.23 2.78Q6.83 2.43 7.44 2.78L10.64 4.63Q11.25 4.98 11.25 5.68L11.25 9.38Q11.25 10.08 10.64 10.43L7.44 12.28Q6.83 12.63 6.23 12.28L3.02 10.43Q2.42 10.08 2.42 9.38L2.42 5.68Q2.42 4.98 3.02 4.63Z" fill="currentColor"/>`) + G("b", `<path d="M16.56 2.78Q17.17 2.43 17.77 2.78L20.98 4.63Q21.58 4.98 21.58 5.68L21.58 9.38Q21.58 10.08 20.98 10.43L17.77 12.28Q17.17 12.63 16.56 12.28L13.36 10.43Q12.75 10.08 12.75 9.38L12.75 5.68Q12.75 4.98 13.36 4.63Z" fill="currentColor"/>`) + G("c", `<path d="M11.47 12.29Q12 11.99 12.53 12.29L15.32 13.9Q15.85 14.2 15.85 14.81V18.03Q15.85 18.64 15.32 18.94L12.53 20.55Q12 20.85 11.47 20.55L8.68 18.94Q8.15 18.64 8.15 18.03V14.81Q8.15 14.2 8.68 13.9Z" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linejoin="round"/>`, G("honey", `<path d="M9.26 16.7Q10.63 16.1 12 16.7T14.74 16.7V17.98L12 19.56L9.26 17.98Z" fill="currentColor"/>`)),
    a: { a: { d: 540, o: [6.8, 7.5], k: ["0", "38 x1 y.8 s.94", "72 x-.4 y-.3", "100"] }, b: { d: 540, o: [17.2, 7.5], k: ["0", "38 x-1 y.8 s.94", "72 x.4 y-.3", "100"] }, c: { d: 540, o: [12, 16.4], k: ["0", "38 y-1.200 s.94", "72 y.4", "100"] }, honey: { d: 540, w: 40, o: [12, 19.5], k: ["0", "42 sy1.5", "74 sy.85", "100"] } } },
  { id: "repeat", name: "Repeat", group: "Voice and video", says: "The two arrows chase each other half a lap",
    body: G("loop", L("M3.400 11V10a4.800 4.800 0 0 1 4.800-4.800H20.200M16.800 1.800 20.400 5.200 16.800 8.600M20.600 13v1a4.800 4.800 0 0 1-4.800 4.800H3.800M7.200 22.200 3.600 18.800 7.200 15.400")) + G("one", L("M10.800 10.700 12.500 9.600V14.500", 1.9)),
    on: [{ name: "Repeat one", says: "A one lands in the middle of the loop", o: { one: [12, 12] }, from: { one: "s0" }, to: { one: "s1" } }],
    a: { loop: { d: 620, o: [12, 12], k: ["0", "18 r-10", "76 r187", "100 r180"] } } },
  { id: "record", name: "Record", group: "Voice and video", says: "The light swells and dims",
    body: L("M12 2.900a9.100 9.100 0 1 0 0 18.200a9.100 9.100 0 1 0 0-18.200Z", 2.3) + G("dot", VP(rr(6.900, 10.2, 5.1, .4477), rr(7.700, 8.600, 2.2, .42))),
    on: [{ name: "Stop", says: "The dot squares off", a: { dot: { d: 420, o: [12, 12], k: ["0", "38 s.8", "72 s1.06", "100"] } } }],
    a: { dot: { d: 620, o: [12, 12], k: ["0", "38 s.74", "72 s1.09", "100"] } } },
  { id: "sound", name: "Sound", group: "Voice and video", says: "A beat runs along the bars",
    body: [["a", 3.4, 2.4], ["b", 7.7, 5.6], ["c", 12, 8.8], ["d", 16.3, 5.2], ["e", 20.6, 2]].map(([p, x, h]) => G(p, V(`M${x} ${12 - h}L${x} ${12 + h}`, `M${x} 11.9L${x} 12.1`, 2.4))).join(""),
    on: [{ name: "Silence", says: "The bars sink to a row of dots", a: { c: { d: 420, k: ["0", "40 y-1.200", "74 y.3", "100"] } } }],
    a: { a: { d: 360, o: [3.4, 12], k: ["0", "45 sy1.9", "100"] }, b: { d: 360, w: 60, o: [7.7, 12], k: ["0", "45 sy.5", "100"] }, c: { d: 360, w: 120, o: [12, 12], k: ["0", "45 sy.55", "100"] }, d: { d: 360, w: 180, o: [16.3, 12], k: ["0", "45 sy1.5", "100"] }, e: { d: 360, w: 240, o: [20.6, 12], k: ["0", "45 sy2.300", "100"] } } },
  { id: "music", name: "Music", group: "Voice and video", says: "The two notes hop one after the other",
    body: G("n", G("l", C(6, 17.8, 3.4)) + G("r", C(16.6, 15.6, 3.4)) + L("M8.3 17.500V6.700L18.900 4.500V15.300", 2.25) + P(poly([7.2, 5.7, 1.6], [20, 3.050, 1.6], [20, 8, 1], [7.2, 10.650, 1]))),
    a: { n: { d: 560, o: [12, 20], k: ["0", "30 r-5 y-.8", "62 r4 y-.5", "100"] }, l: { d: 560, o: [8.3, 17.5], k: ["0", "26 y-1.500 r-14", "50 y.5", "70 y-.2", "100"] }, r: { d: 560, o: [18.9, 15.3], k: ["0", "20", "50 y-1.500 r-14", "76 y.5", "100"] } } },
  { id: "tv", name: "Watching", group: "Voice and video", says: "The ears spread to find a signal and the knobs turn",
    body: Q(1.8, 7.3, 20.4, 13.9, 4.4), cut: G("k", C(18, 11.8, 1.3) + C(18, 16.3, 1.3)), top: G("e1", L("M11.200 5 7.700 1.900", 2.1)) + G("e2", L("M12.800 5 16.300 1.900", 2.1)),
    a: { e1: { d: 520, o: [11.2, 5], k: ["0", "30 r-24", "56 r9", "80 r-3", "100"] }, e2: { d: 520, w: 40, o: [12.8, 5], k: ["0", "30 r24", "56 r-9", "80 r3", "100"] }, k: { d: 560, o: [18, 14.050], k: ["0", "60 r196", "100 r180"] } } },
];

for (const icon of ICONS) {
  icon.on = [icon.on || []].flat();
  icon.from = Object.assign({ ...HIDDEN }, ...icon.on.map(s => s.from), icon.shown);
  icon.pivot = Object.assign({ ...CORNER }, ...icon.on.map(s => s.o));
}

// The app's glyph names, by drawing; `:n` is the state one shows. tools/icon_set.js writes src/icons/ from this.
// Everyday marks, seen too often to perform: they change state but never play on hover.
const STILL = "attach close done chevron arrow toedge open collapse menu filter view search more grip status".split(" ");
for (const icon of ICONS) if (STILL.includes(icon.id)) { icon.says = "Holds still"; icon.a = {}; for (const state of icon.on || []) delete state.a; }

const GLYPHS = {
  hashtag: "Hashtag HashtagLock:1 TextLocked:1 TextAlert:2 TextThreads:3 TextSpoiler:4", voice: "VolumeHigh VolumeOff:1 VoiceLocked:2 VoiceAlert:3 VoiceVideo:4 VoiceSpoiler:5", thread: "Thread ThreadNew:1", forum: "Forum ForumLocked:1 ForumAlert:2 ForumSpoiler:3", announce: "Megaphone AnnouncementLocked:1 AnnouncementAlert:2 AnnouncementSpoiler:3", stage: "Stage StageLocked:1", event: "Calendar CalendarAdd:1 CalendarX:2", rules: "BookOpen",
  mic: "Mic MicOff:1 MicFill MicOffFill:1", headphones: "Headphones HeadphonesOff:1", camera: "Video VideoOff:1 VideoFill VideoOffFill:1", screen: "ShareScreen ShareScreenFill ScreenOff:1 Screen:2 StreamSettings:3", activity: "Game", soundboard: "Soundboard SoundboardOff:1", call: "Phone CallEnd:1 PhoneDisconnect:1", live: "Stream StreamBold", play: "Play Pause:1", fullscreen: "Fullscreen FullscreenExit:1", repeat: "Repeat", record: "Record Stop:1", sound: "Soundwave", music: "Music", tv: "Tv",
  reply: "Reply", forward: "Forward", edit: "Pen", delete: "Trash", pin: "Pin PinSlash:1", copy: "Copy CopySimple", link: "Link", emoji: "Emoji EmojiAdd:1 SmileyXEyes:2", gif: "Gif", sticker: "Sticker", attach: "Plus Minus:2 MinusBold:2", send: "PaperPlane PaperPlaneBold", search: "Search", bookmark: "Bookmark", poll: "Poll",
  friends: "Users", addfriend: "GroupPlus UserMinus:2", profile: "User", moderation: "Shield", owner: "Crown", wave: "HandWaving Hand Wave", flag: "Flag", gavel: "Gavel", usersettings: "UserGear", account: "UserCircle", idcard: "Id", tag: "Tag", gem: "Gem", trophy: "Trophy",
  settings: "Settings", inbox: "Inbox", bell: "Bell BellSlash:1 BellRinging:2 BellZ:3", dm: "ChatRound", download: "Download Upload:2", eye: "Eye EyeSlash:1 EyeBold", favourite: "Star", heart: "Heart", idle: "Moon", folder: "Folder FolderPlus:2", image: "Image Gallery MediaLocked:1 MediaAlert:2 MediaSpoiler:3", refresh: "Retry TryAgain ArrowCounterClockwise:1", more: "More MoreVertical:1", done: "Checkmark Checks:1", chevron: "ChevronRight ChevronDown:1 ChevronUp:2 ChevronUpBold:2 ChevronLeft:3", close: "X", leave: "DoorExit DoorOpen SignIn:1", clock: "Clock Recent", streak: "Fire", discover: "Compass",
  menu: "Hamburger", filter: "Filter SortDesc:1", view: "Rows:1", grip: "Grip", apps: "Apps", arrow: "ArrowRight ArrowLeft:1 ArrowUp:2 ArrowDown:3", toedge: "MoveTo ArrowLineUp:1 ArrowLineDown:2", open: "Open", collapse: "Collapse CollapseAll",
  status: "Info InfoFill WarningCircle:1 CheckCircle:2 XCircle:3 PlusCircle:4", warning: "Warning WarningBold", prohibit: "Prohibit", timer: "Timer", bulb: "Lightbulb", bolt: "Bolt",
  window: "AppWindow", file: "File", note: "Note", signature: "Signature", archive: "Archive", envelope: "Envelope", at: "At AtFill AtBold", keyboard: "Keyboard", phone: "DeviceMobile", usb: "Usb", palette: "Palette", place: "MapPoint", scissors: "Scissors", leaf: "Leaf", ball: "SoccerBall", airplane: "Airplane", rocket: "Activities ActivitiesFill", p2p: "P2p", cloud: "Cloud",
};

const CURVES = { o: "cubic-bezier(.3,.55,.3,1)", e: "cubic-bezier(.2,.6,.35,1)", i: "cubic-bezier(.5,0,.9,.5)", m: "cubic-bezier(.77,0,.175,1)", l: "linear", d: "cubic-bezier(.37,0,.63,1)" };
function pose(text) {
  const v = { x: 0, y: 0, r: 0, sx: 1, sy: 1, k: 0, j: 0, o: 1, d: 0, at: undefined, curve: "d" };
  for (const [i, word] of text.split(" ").filter(Boolean).entries()) {
    if (word[0] === "~") v.curve = word[1];
    else if (/^[\d.]+$/.test(word) && !i) v.at = word / 100;
    else { const [, key, value] = word.match(/^([a-z]+)(-?[\d.]+)$/); if (key === "s") v.sx = v.sy = +value; else v[key] = +value; }
  }
  return v;
}
function frames(list) {
  const poses = list.map(pose), fades = poses.some(v => v.o !== 1), draws = poses.some(v => v.d !== 0);
  return poses.map(v => ({
    offset: v.at, easing: CURVES[v.curve], ...(fades && { opacity: v.o }), ...(draws && { strokeDashoffset: v.d }),
    transform: `translate(${v.x}px, ${v.y}px) rotate(${v.r}deg) skew(${v.k}deg, ${v.j}deg) scale(${v.sx}, ${v.sy})`,
  }));
}

const find = id => ICONS.find(i => i.id === id);
// The whole drawing: body less its cuts, then what sits over it, the corner mark, and the slash.
function markup(icon, key) {
  const mask = (name, inner) => `<mask id="${key}${name}" maskUnits="userSpaceOnUse" x="-12" y="-12" width="48" height="48"><rect x="-12" y="-12" width="48" height="48" fill="#fff"/><g color="#000">${inner}</g></mask>`;
  const masked = (name, inner, art) => inner ? mask(name, inner) + `<g mask="url(#${key}${name})">${art}</g>` : art;
  let art = masked("c", icon.cut, icon.body) + masked("h", icon.hole, icon.top || "");
  if (icon.wrap) art = G(icon.wrap, art);
  const marks = [icon.badge || []].flat().map(name => BADGE[name]);
  if (marks.length) art = masked("b", marks.map(m => m.cut).join(""), art) + marks.map(m => m.top).join("");
  if (icon.on.some(s => s.slash)) {
    const slash = w => `<path class="slash" pathLength="1" stroke-dasharray="1 2" d="M3.400 3.400 20.600 20.600" fill="none" stroke="currentColor" stroke-width="${w}" stroke-linecap="${w > 3 ? "butt" : "round"}"/>`;
    art = masked("s", slash(5.4), art) + slash(2.25);
  }
  return art;
}
let uid = 0;
function draw(id, size, state = 0) {
  const icon = find(id), art = markup(icon, `wi${++uid}`);
  const holder = document.createElement("template");
  holder.innerHTML = `<svg class="wi" data-icon="${id}" viewBox="0 0 24 24" width="${size}" height="${size}" aria-hidden="true">${art}</svg>`;
  const svg = holder.content.firstChild;
  for (const [part, at] of Object.entries(icon.rest || {})) for (const el of svg.querySelectorAll(`[data-p="${part}"]`)) el.style.opacity = pose(at).o;
  svg.state = { goal: state, at: icon.on.map((_, i) => +(i + 1 === state)), speed: icon.on.map(() => 0) };
  settle(svg);
  return svg;
}

const still = matchMedia("(prefers-reduced-motion: reduce)");
let speed = 1;

// Each state has a weight that runs 0 to 1 on its own spring; the drawing is the first state plus every other state's
// difference by weight, so any state can turn into any other, even mid-way. A weight may pass 1 a little.
const clamp = v => Math.min(1, Math.max(0, v));
function settle(svg) {
  const icon = find(svg.dataset.icon), { at } = svg.state, blend = (a, others) => n(others.reduce((sum, b, i) => sum + (b - a) * at[i], a));
  for (const part of new Set([...Object.keys(icon.from), ...icon.on.flatMap(s => Object.keys(s.to || {}))])) {
    const els = svg.querySelectorAll(`[data-s="${part}"]`);
    if (!els.length) continue;
    const a = pose(icon.from[part] || ""), to = icon.on.map(s => s.to?.[part] ? pose(s.to[part]) : a), v = key => blend(a[key], to.map(b => b[key])), [x, y] = icon.pivot[part] || [12, 12];
    for (const el of els) {
      el.setAttribute("transform", `translate(${n(x + v("x"))} ${n(y + v("y"))}) rotate(${v("r")}) skewX(${v("k")}) scale(${v("sx")} ${v("sy")}) translate(${-x} ${-y})`);
      el.style.visibility = v("sx") * v("sy") === 0 ? "hidden" : "";
      if ([a, ...to].some(p => p.o !== 1)) el.style.opacity = clamp(v("o"));
      if ([a, ...to].some(p => p.d !== 0)) el.style.strokeDashoffset = clamp(v("d"));
    }
  }
  for (const el of svg.querySelectorAll("[data-b]")) {
    const to = el.dataset.b.split("|").map(d => (d || el.dataset.a).match(/-?[\d.]+/g)); let i = 0;
    while (to.length < at.length) to.push(el.dataset.a.match(/-?[\d.]+/g));
    el.setAttribute("d", el.dataset.a.replace(/-?[\d.]+/g, from => blend(+from, to.map(d => +d[i])) + (i++, "")));
  }
  const slash = clamp(icon.on.reduce((sum, s, i) => sum + (s.slash ? at[i] : 0), 0));
  for (const el of svg.querySelectorAll(".slash")) { el.style.strokeDashoffset = 1 - slash; el.style.opacity = clamp(slash * 10); }
}

// Moves to a state on a spring, from wherever the icon is now, so a second click turns it round mid-way.
function turn(svg, state) {
  const s = svg.state, icon = find(svg.dataset.icon);
  const goal = i => +(i + 1 === s.goal), slash = icon.on[state - 1]?.slash || icon.on[s.goal - 1]?.slash;
  s.goal = state;
  if (still.matches) { s.at = s.at.map((_, i) => goal(i)); return settle(svg); }
  if (slash) play(svg); else rest(svg);
  if (s.running) return;
  s.running = true;
  let last = performance.now();
  const step = now => {
    for (let left = Math.min(40, now - last) * speed / 1000; left > 0; left -= .002) {
      const by = Math.min(.002, left);
      for (const i of s.at.keys()) { s.speed[i] += ((goal(i) - s.at[i]) * 420 - s.speed[i] * 30) * by; s.at[i] += s.speed[i] * by; }
    }
    last = now;
    if (s.at.every((v, i) => Math.abs(goal(i) - v) < .001 && Math.abs(s.speed[i]) < .02)) { s.at = s.at.map((_, i) => goal(i)); s.speed.fill(0); s.running = false; }
    settle(svg);
    if (s.running) requestAnimationFrame(step);
  };
  requestAnimationFrame(step);
}

function track(svg, runs) {
  svg.runs = runs;
  // Pieces end at different times; each holds its last pose until all are done, then the drawing takes over.
  Promise.allSettled(runs.map(run => run.finished)).then(() => { if (svg.runs !== runs) return; for (const run of runs) run.cancel(); svg.runs = null; });
}
// Plays once and always finishes, so leaving early never snaps a piece back. A second hover waits for the first.
function play(svg) {
  if (still.matches || svg.runs) return;
  const icon = find(svg.dataset.icon), runs = [], motion = icon.on[svg.state.goal - 1]?.a || icon.a;
  for (const [name, m] of Object.entries(motion)) for (const el of svg.querySelectorAll(`[data-p="${name.trim()}"]`)) {
    const [ox, oy] = m.o || [12, 12];
    el.style.transformOrigin = `${ox}px ${oy}px`;
    const run = el.animate(frames(m.k), { duration: m.d, delay: m.w || 0, fill: m.pre ? "both" : "forwards" });
    run.playbackRate = speed;
    runs.push(run);
  }
  if (runs.length) track(svg, runs);
}
// Eases a hover that is still playing back to rest, from the pose it is in.
function rest(svg) {
  if (!svg.runs) return;
  const now = new Map();
  for (const run of svg.runs) { const el = run.effect.target, c = getComputedStyle(el); now.set(el, { transform: c.transform, opacity: c.opacity, strokeDashoffset: c.strokeDashoffset }); }
  const old = svg.runs;
  svg.runs = null;
  for (const run of old) run.cancel();
  track(svg, [...now].map(([el, from]) => {
    const c = getComputedStyle(el), run = el.animate([from, { transform: "none", opacity: c.opacity, strokeDashoffset: c.strokeDashoffset }], { duration: 160, easing: CURVES.e });
    run.playbackRate = speed;
    return run;
  }));
}
