import { outline, pose } from "./dogs.js";

// Every still picture in Waffle: the logo's dog, always at one size, in a small scene that says it without the words.
// The dog is one flat colour, like the logo. All the rest comes from the palette's second colour:
// `b` a thing, `d` its shaded side, `l` its lit side, `k` what's deep inside it, `p` paper, `v` the air behind, `gr` floor.
// `m` is metal or a leg seen against the air. `hl`, `kl` and `gl` are lines: light, deep, and in the colour of the air. `cut` leaves a thin gap round what's in front.
const W = 300, H = 190, S = 1.3, FLOOR = 172, STAND = FLOOR - 93 * S;
const P = (c, d, a = "") => `<path class="${c}" d="${d}" ${a}/>`, R = (c, x, y, w, h, r = 0) => `<rect class="${c}" x="${x}" y="${y}" width="${w}" height="${h}" rx="${r}"/>`, C = (c, x, y, r) => `<circle class="${c}" cx="${x}" cy="${y}" r="${r}"/>`;
const G = (x, y, body, turn = 0, s = 1) => `<g transform="translate(${x} ${y}) rotate(${turn}) scale(${s})">${body}</g>`;
const L = (c, d, w) => `<path class="${c}" style="stroke-width:${w}" d="${d}"/>`;
const dog = (p, x, y = STAND, c = "a", turn = 0) => `<path class="${c}" transform="translate(${x} ${y}) rotate(${turn}) scale(${S})" d="${outline({ eye: 3, ...p })}"/>`;
const flat = (x, y = 36) => ({ x, y, bend: .16 });
// Where the mouth is, in the picture.
const mouth = ({ x: a = 0, y: b = 0 }, x, y = STAND) => [x + (84 + a) * S, y + (25 + b) * S];
const clip = (id, d, body) => `<clipPath id="${id}"><path d="${d}"/></clipPath><g clip-path="url(#${id})">${body}</g>`;

const floor = R("gr", 5, FLOOR - 1, 290, 9, 4.5);
const yard = P("v", "M20 172c-2-44 22-72 58-72 14-36 42-62 82-62 44 0 72 30 80 66 26 6 42 32 40 68z");
const wall = P("v", "M24 172V38q0-26 26-26h200q26 0 26 26v134z"), room = wall + R("gr", 24, 157, 252, 2.4);
const tuft = (x, s = 1) => G(x, FLOOR, P("b", "M-9 0c0-7-2-11-5-14 6 1 9 4 10 8 0-7 1-13 5-18 2 6 2 12 1 18 2-4 5-7 11-7-4 4-5 8-5 13z"), 0, s);
const ball = (x, y, r) => G(x, y, C("b", 0, 0, r) + P("d", `M${r * .77} ${-r * .64}A${r} ${r} 0 1 1 ${-r * .77} ${r * .64}A${r * 1.18} ${r * 1.18} 0 0 0 ${r * .77} ${-r * .64}z`) + L("hl", `M${-r * .5} ${-r * .84}q${r * .62} ${r * .84} 0 ${r * 1.68}M${r * .5} ${-r * .84}q${-r * .62} ${r * .84} 0 ${r * 1.68}`, r * .17), -28);

// The far end of the seesaw is up in the air, with nobody on it.
const seesaw = () => yard + tuft(258) + P("d", "M150 128l25 44h-50z") + P("b", "M150 128l25 44h-10l-22-32z") + G(150, 132,
  dog(flat(0), -139, -5 - 93 * S) + R("m", 70, -28, 6, 26, 3) + R("m", 62, -34, 22, 8, 4) + R("d", 92, -14, 28, 9, 4.5) + R("b", -130, -6, 260, 12, 6) + R("l", -124, -4, 248, 3.4, 1.7) + C("k", -112, 1.5, 2) + C("k", 112, 1.5, 2), -10) + C("k", 150, 133, 4) + floor;
// A space the shape of a friend.
const ghost = () => { const p = flat(0), { d, eye: [x, y] } = pose(p); return yard + `<g transform="translate(296 ${STAND}) scale(${-S} ${S})">${P("ghost", d)}${C("m", x, y, 2.8)}</g>` + dog(p, 4) + ball(150, 156, 15) + floor; };
const door = () => room + R("d", 182, 24, 82, 148, 8) + R("k", 190, 32, 66, 140, 4) + R("b", 193, 35, 60, 137, 3)
  + P("k", "M201 76V60a22 18 0 0 1 44 0v16z") + P("l", "M204 73V60a19 15 0 0 1 17.500-15v28zM224.500 73V45a19 15 0 0 1 17.500 15v13z")
  + R("d", 201, 122, 44, 38, 4) + R("k", 210, 90, 28, 9, 3) + R("l", 212, 92, 24, 2.5, 1.2) + C("k", 200, 108, 5) + C("l", 199, 107, 2.6)
  + R("d", 50, 30, 48, 10, 5) + L("ml", "M64 36v8q0 5 5 5", 3.6) + L("ml", "M84 36v8q0 5 5 5", 3.6) + L("bl", "M66 48c-14 10-13 28-3 29s13-16 5-29", 4) + L("bl", "M66 48c5 20 14 26 24 22", 4) + C("m", 91, 70, 3.4) + dog({ x: 14, y: 30, bend: .4 }, 24, STAND) + floor + R("d", 176, 164, 92, 9, 4) + R("l", 183, 166.5, 78, 2, 1);
const GRAIN = ["M10 132v14M22 104v14", "M20 106v10M12 134v12", "M9 104v12M21 132v12", "M20 104v14M10 130v14", "M10 106v12M21 134v10", "M21 104v12M11 130v14"];
const plank = i => G(24 + i * 43.6, 0, P("b", "M0 172V101q0-3 2-5l11.500-12q3-3 6 0L31 96q2 2 2 5v71z") + P("d", "M26 90.800L31 96q2 2 2 5v71h-7z") + P("l", "M3 172v-70q0-2 1.500-3.500L14 88.500l2 2-9 9.500v72z") + L("kl", GRAIN[i], 1.8) + [118, 152].map(y => C("k", 11, y, 1.9) + C("k", 21, y, 1.9)).join(""));
const fence = () => yard + clip("over", "M0-60h300v178H0z", dog({ x: 4, y: -34, bend: .9, low: 1, ear: 4 }, 57, 70)) + R("d", 12, 112, 276, 11, 3) + R("d", 12, 146, 276, 11, 3) + [0, 1, 2, 3, 4, 5].map(plank).join("") + tuft(20) + tuft(151, .8) + tuft(280) + floor;
// Its point is at 0 0.
const PIN = "M-17-22q-2 0-2-2.500C-19-36-9-39-8-40v-14l-4-2.500q-1.500-1-1.500-3V-63q0-3 3-3h21q3 0 3 3v3.500q0 2-1.500 3L8-54v14c1 1 11 4 11 15.500q0 2.500-2 2.500z";
const pin = R("m", -1.7, -24, 3.4, 24, 1.7) + P("b", PIN) + P("d", "M3-22q3-10-1-19v-14l3-3v-8h5.500q3 0 3 3v3.500q0 2-1.500 3L8-54v14c1 1 11 4 11 15.500q0 2.500-2 2.500z") + P("l", "M-10-63h12v3h-12zM-15-26c1-6 4-9 7-10v3c-3 1-4 4-4 7z");
const board = () => { const p = { x: 2, y: 8, bend: .8 }, [mx, my] = mouth(p, 0); return wall
  + R("d", 182, 28, 112, 104, 9) + R("b", 182, 25, 112, 103, 9) + R("k", 190, 33, 96, 87, 4) + R("cork", 190, 36, 96, 84, 3)
  + [[198, 50], [214, 44], [276, 46], [246, 111], [278, 98], [199, 94], [264, 113], [240, 46], [220, 111], [280, 70]].map(([x, y], i) => C(i % 2 ? "b" : "d", x, y, 2)).join("")
  + P("slot", "M217 57h44v42h-44z") + G(mx + 76, my - 7, pin, -98, 1.18) + dog(p, 0, STAND, "a cut") + floor; };
const hedge = (x, w, seed) => { const n = Math.round(w / 15), d = [...Array(n + 1)].map((_, i) => { const t = i / n, y = 172 - Math.sin(Math.PI * (.12 + t * .76)) * 40; return `M${x + t * w - 13} ${y}a13 13 0 1 0 26 0a13 13 0 1 0-26 0`; }).join(""); return P("b", d + `M${x - 6} 172h${w + 12}q0-22-16-28h${28 - w}q-20 8-24 28z`)
  + [...Array(n * 2)].map((_, i) => { const t = (i + .5) / (n * 2), top = Math.sin(Math.PI * (.12 + t * .76)) * 40, u = [.2, .72, .46, .95][(i + seed) % 4]; return G(x + 2 + t * (w - 4), 168 - u * top, P(i % 3 ? "d" : "l", "M-6 2.500q1-8 11-8-1 9.500-11 8z"), [-20, 35, 5, -45, 20][(i * 2 + seed) % 5]); }).join(""); };
const lens = R("k", -4, -4, 8, 42, 4) + R("d", -5, 2, 10, 34, 5) + C("b", 0, -30, 29) + C("p", 0, -30, 22) + P("l", "M-15-31a15 15 0 0 1 15-14v5a10 10 0 0 0-10 9z");
const search = () => { const p = { x: 4, y: -92, bend: .7, low: 1, nod: 6 }, [mx, my] = mouth(p, 92, 164); return yard + clip("ground", "M-20-60h340v218H-20z", dog({ x: 20, y: -14, tail: 8 }, 140, 166, "a", 146) + dog(p, 92, 164)) + hedge(16, 92, 0) + hedge(142, 128, 2) + `<g class="edge">${G(mx + 25, my + 6, lens, 34)}</g>` + floor; };
const letter = (open = "") => R("d", -40, -25, 80, 53, 5) + R("p", -40, -27, 80, 53, 5) + open;
const sofa = () => { const p = { x: 40, y: 40, bend: .1, blink: 1, eye: .2, ear: -8, tail: -14 }; const y = 134 - 93 * S; return room
  + R("m", 46, 158, 9, 14, 3) + R("m", 245, 158, 9, 14, 3) + P("d", "M44 132V78q0-20 20-20h172q20 0 20 20v54z") + P("b", "M52 128V80q0-14 14-14h82v62zM152 128V66h82q14 0 14 14v48z") + P("l", "M60 80q0-8 8-8h76v3H68q-5 0-5 6zM156 72h76q8 0 8 8h-3q0-5-6-5h-75z")
  + dog(p, 40, y) + L("gl", `M${40 + (p.x + 67) * S} ${y + 56.6 * S}q4.500 5 9 0`, 3)
  + G(230, 112, P("d", "M-15-6 0-19 15-6v18h-30z") + R("p", -11, -21, 22, 26, 2) + L("bl", "M-5-11l4 4 7-8", 3) + P("l", "M-15-6 0 5 15-6v17q0 3-3 3h-24q-3 0-3-3z") + L("kl", "M-14-5 0 5 14-5", 1.8), 6)
  + R("b", 40, 126, 220, 20, 9) + R("l", 50, 128.500, 200, 3, 1.5) + R("d", 40, 142, 220, 20, 7) + L("kl", "M150 146v13", 2)
  + P("b", "M50 162H36q-8 0-8-8v-36q0-13 13-13t13 13v40q0 4-4 4zM250 162h14q8 0 8-8v-36q0-13-13-13t-13 13v40q0 4 4 4z") + P("l", "M32 120q0-10 9-10v3q-6 0-6 7v30h-3zM250 120q0-10 9-10v3q-6 0-6 7v30h-3z")
  + L("bl", "M226 40h11l-11 14h11M246 22h14l-14 17h14", 4.4) + floor; };
const stick = P("b", "M-46-8q-6 0-6 8t6 8h52l13 19q4 5 9 2t2-9l-8-12h86l12 14q4 4 8 1t1-8l-7-9q10-1 10-6 0-7-9-7l-60-1 11-15q3-5-2-8t-9 1L48-8z") + P("d", "M-46 8q-5 0-6-5h176q-3 3-8 3l7 9q2 5-1 8t-8-1L102 8H16l8 12q2 6-2 9t-9-2L0 8z") + C("l", -46, 0, 6) + L("kl", "M-43 0a3 3 0 1 1-3-3M-22-2h18M34 1h22M78-3h20", 1.8) + G(80, -34, P("b", "M0 6C-4-8 4-18 18-20 20-6 14 4 0 6z") + L("kl", "M2 4 13-13", 1.8)) + G(27, 34, P("b", "M0 0c12-6 22-2 26 8-12 5-22 2-26-8z") + L("kl", "M3 1l17 6", 1.8));
const forum = () => { const p = { x: 12, y: 16, bend: .6 }, [mx, my] = mouth(p, 4); return yard + tuft(262) + dog(p, 4) + `<g class="edge">${G(mx + 8, my + 7, stick, -10, .96)}</g>` + floor; };
const socket = R("d", -26, -31, 52, 66, 9) + R("p", -26, -34, 52, 66, 9) + R("l", -18, -26, 36, 50, 18) + R("k", -9, -12, 5, 13, 2.5) + R("k", 4, -12, 5, 13, 2.5) + P("k", "M-4 14a4 4 0 0 1 8 0v3h-8z");
const plug = R("m", 24, -10, 20, 6, 2) + R("m", 24, 4, 20, 6, 2) + P("b", "M-22-6h8Q-8-18 4-18h16q6 0 6 6v24q0 6-6 6H4Q-8 18-14 6h-8q-4 0-4-6t4-6z") + P("d", "M-22 6q-3 0-4-4h52v10q0 6-6 6H4Q-8 18-14 6z") + R("l", 2, -14, 16, 3, 1.5);
const unplugged = () => { const p = { x: 6, y: 16, bend: .64 }, [mx, my] = mouth(p, 2); return room + G(250, 72, socket) + L("cord", `M${mx + 24} ${my + 3}Q${mx - 12} ${my + 6} ${mx - 14} ${my + 24}C${mx - 14} ${FLOOR + 2} ${mx - 30} ${FLOOR - 4.5} ${mx - 56} ${FLOOR - 4.5}H12`, 7) + dog(p, 2, STAND, "a cut") + G(mx + 40, my, plug, -8) + floor; };
const post = () => { const p = { x: 4, y: 14, bend: .66 }, [mx, my] = mouth(p, 2); return yard + R("k", 222, 156, 56, 16, 3)
  + P("b", "M216 158V62q0-30 34-30t34 30v96z") + P("d", "M268 158V38q16 6 16 24v96z") + P("l", "M221 150V64q0-20 14-24-8 8-8 24v86z") + P("d", "M210 66q0-7 6-7h68q6 0 6 7v3h-80z") + R("k", 212, 156, 76, 8, 4)
  + R("k", 224, 80, 46, 9, 4.5) + R("p", 228, 104, 34, 30, 3) + L("kl", "M234 112h22M234 119h22M234 126h13", 2.4) 
  + G(mx + 38, my + 14, R("d", -40, -24, 80, 54, 5) + R("p", -40, -27, 80, 54, 5) + L("kl", "M-37-24-4 2q4 3 8 0L37-24", 2.6) + P("b", "M0 20C-12 12-10 3-4 3q3 0 4 3 1-3 4-3c6 0 8 9-4 17z"), -9) + dog(p, 2, STAND, "a cut") + floor; };
const mic = R("m", -30, 90, 60, 8, 4) + R("m", -3.5, 26, 7, 68, 3) + L("ml", "M-25-8v6a25 25 0 0 0 50 0v-6", 6) + R("b", -17, -46, 34, 60, 17) + P("d", "M5-45.500Q17-42 17-29V-3Q17 10 5 13.500z") + P("l", "M-12-28q0-12 9-13v4q-5 1-5 9v9h-4z") + L("kl", "M-16-12h32M-16-3h32M-3-32h12M-3-23h12", 2.2) + R("k", -17, -9, 34, 4, 0);
const voice = () => { const p = { x: 0, y: 0, bend: 1, nod: -10, ear: 6 }; return room + G(236, 74, mic) + dog(p, 34) + L("bl", "M170 70q8 10 0 22M184 60q14 20 0 42", 6) + floor; };
const NEWS = "M-31 9V-9L-19 9V-9M0-9h-11V9H0M-11 0h9M8-9l5 18 5-15 5 15 5-18M46-6q-1-3.500-5.500-3.500T35-5t6 5 6 5-6 4.500T34.500 6";
const paper = P("d", "M-46-44h92l10 6v88h-92l-10-6z") + R("p", -46, -44, 92, 88, 2) + G(-6, -29, L("kl", NEWS, 4), 0, .92) + R("k", -39, -15, 78, 2.4, 1) + R("b", -39, -8, 38, 34, 2) + G(-33, -4.5, `<path class="a" transform="scale(.27)" d="${outline({ eye: 4 })}"/>`) + L("kl", "M6-6h33M6 1h33M6 8h33M6 15h26M6 22h33M-39 32h78M-39 38h60", 2.4);
const news = () => { const p = { x: 6, y: 8, bend: .74 }, [mx, my] = mouth(p, 6); return yard + tuft(276, .8) + G(mx + 57, my + 18, paper, -7) + dog(p, 6, STAND, "a cut") + floor; };
const box = () => yard + P("k", "M76 88h148v28H76z") + P("d", "M74 100 38 72q-3-2.500-.5-5.500l13-15q2.500-3 5.500-.5L98 88v12zM226 100l36-28q3-2.500.5-5.500l-13-15q-2.500-3-5.500-.5L202 88v12z")
  + clip("crate", "M0-60h300v164H0z", dog({ x: 4, y: -34, bend: .9, low: 1, ear: 4 }, 62, 62)) + R("b", 72, 98, 156, 74, 4) + R("d", 72, 98, 156, 7, 3) + P("d", "M206 105h22v63q0 4-4 4h-18z") + R("p", 139, 98, 22, 30, 1) + L("kl", "M139 126l3.700-3 3.700 3 3.700-3 3.700 3 3.700-3 3.700 3", 1.6)
  + R("p", 84, 130, 40, 30, 3) + L("kl", "M104 136v12M98.500 143l5.500 6 5.500-6M94 154h20", 3) + L("kl", "M176 136v18M171 141l5-5 5 5M194 136v18M189 141l5-5 5 5", 2.4) + tuft(52, .9) + tuft(254) + floor;

export const PICTURES = {
  online: ["Friends, nobody on", "No one’s around to play with Waffle.", "", seesaw],
  friends: ["Friends, none yet", "Waffle is waiting on friends. You don’t have to though!", "Add a friend", ghost],
  pending: ["Friend requests, none", "There are no pending friend requests. Here’s Waffle for now.", "", door],
  blocked: ["Blocked, nobody", "You can’t unblock the Waffle.", "", fence],
  pins: ["Pins, none", "This channel doesn’t have any pinned messages... yet.", "", board],
  search: ["Search, nothing found", "We searched far and wide. Unfortunately, no results were found.", "", search],
  inbox: ["Inbox, all read", "You’re all caught up!", "", sofa],
  forum: ["Forum, no posts", "There are no posts here yet. Throw the first stick.", "New post", forum],
  failed: ["Messages didn’t load", "Messages failed to load.", "Try again", unplugged],
  sent: ["Report sent", "Thanks for the report. We’ve sent it on to Discord.", "", post],
  voice: ["Voice channel status", "What are we chatting about?", "", voice],
  news: ["What’s new", "What’s new in Waffle", "", news],
  setup: ["Installer on Windows", "Installing Waffle", "", box],
};
/// One picture as an svg; decoration, so the words beside it say it all.
export const picture = k => `<svg class="wa" viewBox="0 0 ${W} ${H}" aria-hidden="true">${PICTURES[k][3]()}</svg>`;

/// The picture with its words, for an empty screen.
export const empty = k => { const [, line, act] = PICTURES[k]; return `${picture(k)}<h2>${line}</h2>${act ? `<button class="btn pri">${act}</button>` : ""}`; };

export const css = `
.wa{display:block;width:100%;overflow:visible;--b:var(--thing);--d:color-mix(in oklab,var(--thing) 80%,var(--dogink));--l:color-mix(in oklab,var(--thing) 45%,#fff);--k:color-mix(in oklab,var(--thing) 38%,var(--dogink));--m:var(--k);--v:color-mix(in oklab,var(--thing) 20%,var(--page));--gr:color-mix(in oklab,var(--thing) 46%,var(--page));--p:color-mix(in oklab,var(--thing) 5%,#fff)}
[data-theme=dark] .wa{--d:color-mix(in oklab,var(--thing) 74%,var(--page));--l:color-mix(in oklab,var(--thing) 66%,var(--dogink));--k:color-mix(in oklab,var(--thing) 36%,var(--page));--m:color-mix(in oklab,var(--thing) 45%,var(--p));--v:color-mix(in oklab,var(--thing) 20%,var(--page));--gr:color-mix(in oklab,var(--thing) 40%,var(--page));--p:color-mix(in oklab,var(--dogink) 16%,#fff)}
.wa .a{fill:var(--dogink)}.wa .b{fill:var(--b)}.wa .d{fill:var(--d)}.wa .l{fill:var(--l)}.wa .k{fill:var(--k)}.wa .m{fill:var(--m)}.wa .p{fill:var(--p)}.wa .v{fill:var(--v)}.wa .gr{fill:var(--gr)}.wa .cork{fill:color-mix(in oklab,var(--b) 55%,var(--p))}
.wa :is(.hl,.kl,.gl,.bl,.ml,.cord){fill:none;stroke-linecap:round;stroke-linejoin:round}.wa .hl{stroke:var(--p)}.wa .kl{stroke:var(--k)}.wa .gl{stroke:var(--v)}.wa .bl{stroke:var(--b)}.wa .ml{stroke:var(--m)}.wa .cord{stroke:var(--d)}
.wa .ghost{fill:var(--thing);fill-opacity:.12;stroke:var(--m);stroke-width:2.2;stroke-dasharray:5 4.5;stroke-linecap:round}.wa .slot{fill:var(--k);fill-opacity:.12;stroke:var(--k);stroke-width:2.2;stroke-dasharray:5 4.5;stroke-linecap:round}.wa .cut{stroke:var(--v);stroke-width:3;paint-order:stroke;stroke-linejoin:round}.wa .edge{filter:drop-shadow(1.6px 0 0 var(--v)) drop-shadow(-1.6px 0 0 var(--v)) drop-shadow(0 1.6px 0 var(--v)) drop-shadow(0 -1.6px 0 var(--v))}
.wal{height:100%;overflow:auto;background:var(--page)}.wal section{max-width:1160px;margin:auto;padding:48px 32px 72px}.wal h1{font-size:28px;line-height:34px;margin:0 0 6px;font-weight:700}.wal h1+p{margin:0 0 40px;color:var(--mute);font-size:16px;line-height:24px;max-width:62ch}
.wal .g3{display:grid;grid-template-columns:repeat(auto-fill,minmax(280px,1fr));gap:48px 32px}.wal article{display:grid;justify-items:center;text-align:center;align-content:start}.wal article .wa{width:240px;max-width:100%}.wal article small{color:var(--mute);margin-bottom:12px}.wal article strong{font-size:16px;line-height:22px;margin-top:12px;max-width:30ch;text-wrap:balance}.wal article .btn{margin-top:12px}
@media(max-width:900px){.wal section{padding:28px 16px 56px}}`;

export function gallery(el) {
  el.innerHTML = `<div class="wal"><section><h1>Pictures</h1><p>Every empty screen, dialog and installer that has art today, redrawn with the dog. The words are the ones the app already uses.</p><div class="g3">${Object.entries(PICTURES).map(([k, [where, line, act]]) => `<article><small>${where}</small>${picture(k)}<strong>${line}</strong>${act ? `<button class="btn ${k === "failed" ? "" : "pri"}">${act}</button>` : ""}</article>`).join("")}</div></section></div>`;
  return { stop() {} };
}
