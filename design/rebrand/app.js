import { iron, dog, dogHead, longDog, pop, hash, fork } from "./marks.js";
import { NEAR } from "./near.js";
import { six, wordmark, named, mountLetters } from "./letters.js";
import { mountPlate } from "./plate.js";
import { mountFork } from "./fork.js";
import { mountDough } from "./dough.js";
import * as MORE from "./directions.js";

const $ = (s, r = document) => r.querySelector(s), $$ = (s, r = document) => [...r.querySelectorAll(s)];
const still = matchMedia("(prefers-reduced-motion: reduce)").matches;
const pic = (id, s = 96) => `https://picsum.photos/id/${id}/${s}`;
const ic = (id, s = 20, st = 0) => draw(id, s, st).outerHTML;
// Sample people and pictures: nobody here is real.
const P = { mira: ["Mira", 1069], ode: ["Ode", 237], tam: ["Tam", 1025], jun: ["Jun", 1074], pilar: ["Pilar", 582], you: ["You", 1084], bo: ["Bo", 433], sol: ["Sol", 593], wren: ["Wren", 219] };
const av = (k, s) => `<img class="av" src="${pic(P[k][1])}" width="${s}" height="${s}" alt="">`;
const DIRS = {
  iron: { name: "Iron", idea: "A waffle iron is a mouth. It opens to talk, chews while someone types, and sticks its waffle out.", weak: "Its weak spot: it's a character, so it needs restraint. On a crowded Dock it's the silliest icon there.", swatch: [["Enamel", "#1B66DD", "#fff"], ["Batter", "#FFCB57", "#2a1c00"], ["Night", "#1B1C1F", "#fff"], ["Steam", "#F0F1F3", "#1c1d20"]], line: "Come talk with your mouth full." },
  dog: { name: "Long Dog", idea: "Waffling means going on and on. So Waffle is a dog who does too: the longer the chat, the longer the dog.", weak: "Its weak spot: buttons are black or white, so pictures and people bring all the colour. If you want the app itself to feel colourful, this isn't it.", swatch: [["Ink", "#171716", "#fff"], ["Paper", "#FBFBF8", "#171716"], ["Stone", "#E9E9E5", "#171716"], ["Coal", "#252524", "#fff"]], line: "It's a long story. Sit." },
  pop: { name: "Pop", idea: "A bubble waffle is a sheet of bubbles, and here every bubble is a person. Whoever talks puffs up.", weak: "Its weak spot: without its tile the icon is only circles, so it leans on pink and gloss to be recognised.", swatch: [["Strawberry", "#F79CC4", "#34101f"], ["Batter", "#EC7FB1", "#34101f"], ["Jam", "#34101F", "#fff"], ["Night", "#1B1C1F", "#fff"], ["Milk", "#FFE4F0", "#34101f"]], line: "Everyone's in one batter." },
  heat: { name: "Hot Plate", idea: "The gaps in a waffle iron make a #. When people are talking, it glows, so you can see where the heat is before you read a word.", weak: "Its weak spot: heat is orange, and orange sits close to the honey you're leaving. It's also quieter in light mode.", swatch: [["Ember", "#FF6A2B", "#2a0d00"], ["Flare", "#FFC58A", "#2a0d00"], ["Coil", "#9C1D05", "#fff"], ["Iron", "#171515", "#fff"], ["Enamel", "#FBF9F7", "#1f1b19"]], line: "Something's cooking in #general." },
  fork: { name: "Fork", idea: "A fork is four bars, and four bars is a sound level. Its tines rise and fall with whoever is speaking.", weak: "Its weak spot: a fork says food before it says chat. The link to waffles comes from the name, not the picture.", swatch: [["Bistro", "#0E5A3E", "#fff"], ["Steel", "#DDE3E6", "#17191a"], ["Napkin", "#EDF1EC", "#17191a"], ["Slate", "#17191A", "#fff"]], line: "Pull up a chair, grab a fork." },
  six: { name: "Six Letters", idea: "Waffle has six letters, and a waffle has pockets. So the name fills the waffle, in any colour you like.", weak: "Its weak spot: six letters is a lot for a tiny icon. At 16 pixels you see a texture, not a word.", swatch: [], line: "Say it loud, say it square." },
};
for (const k of new Set(["waffle", ...Object.keys(MORE)])) if (MORE[k]) DIRS[k] = MORE[k];
document.head.append(Object.assign(document.createElement("style"), { textContent: Object.values(MORE).map(d => d.css).join("\n") }));
for (const d of Object.values(MORE)) if (d.fonts) document.head.append(Object.assign(document.createElement("link"), { rel: "stylesheet", href: `https://fonts.googleapis.com/css2?family=${d.fonts}&display=swap` }));
const VIEWS = { brand: "Brand", start: "First run", chat: "Chat", friends: "Friends", call: "Voice call" };
let [dir, view, theme, made] = location.hash.slice(1).split("/");
if (!DIRS[dir]) dir = "waffle"; MORE[dir]?.pick?.(made); if (!VIEWS[view] && view !== "dm" && !MORE[dir]?.views?.[view]) view = "brand"; if (!["light", "dark"].includes(theme)) theme = matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light";
const PAINTS = [["Mint", "#8FE3BE"], ["Apricot", "#FFB08A"], ["Citrus", "#EFE35A"], ["Sky", "#9CCBFF"], ["Lilac", "#CDB9FF"], ["Rose", "#FFA9BF"]], INK = "#16181a";
let paint = PAINTS[0][1];
const GLOW = [[0, "#FFE9C4"], [.22, "#FFAE5C"], [.5, "#FF5A1C"], [.8, "#9C1D05"], [1, "#2a0905"]];
let person = "mira", channel = "general", step = 0, inCall = true, muted = false, deaf = false, live = [], timers = [], notify = { mentions: true, calls: true }, joined = Date.now() - 47 * 60e3, tab = "Online";
const later = (f, ms) => { const t = setTimeout(f, ms); timers.push(t); return t; };

const linking = () => Date.now() - joined < 3400;
const own = () => MORE[dir], views = () => own()?.views ?? VIEWS;
// What the first run asks for, worn by every screen after it.
const prefs = { size: 16, space: "default", wall: "dogs" }, wear = () => { Object.assign(document.documentElement.dataset, { space: prefs.space, wall: prefs.wall }); document.documentElement.style.setProperty("--msg", prefs.size + "px"); };
const ctx = () => ({ ic, qr, prefs, wear, inks: () => own().inks(), hue: () => own().state(), hues: () => own().hues(),
  shell: () => { channel = "general"; inCall = true; return chatHtml(); }, boot: () => { talkBox(LOG.general, "tam"); showTalk(); },
  setTheme: t => { theme = t; bar(); }, setHue: k => { own().pick(k); bar(); },
  adopt: app => { view = "chat"; const feed = $(".feed", app), y = feed.scrollTop; stage.replaceChildren(app); feed.scrollTop = y; live = []; bar(); },
  still, theme, small: innerWidth < 900, later, pic, people: P, call: CALL, av, talking: () => talking, mins: () => (Date.now() - joined) / 6e4, linking });
const icon = (d, v = 0) => MORE[d] ? MORE[d].icon(v) : ({
  iron: [["#F3F4F6", iron({ c: "#1f6fe8", t: "#FFC94F" })], ["#1B66DD", iron({ c: "#fff", t: "#FFC94F" })], ["#FFCB57", iron({ c: "#1748A8", t: "#fff" })], ["#1B1C1F", iron({ c: "#64A5FF", t: "#FFD98A" })]],
  dog: [["#F6F6F2", dog({ c: "#171716", bg: "#F6F6F2" })], ["#171716", dog({ c: "#F6F6F2", bg: "#171716" })], ["#F6F6F2", dogHead({ c: "#171716" }, 'class="bust"')], ["#D5D6D2", dog({ c: "#171716", bg: "#D5D6D2" })]],
  pop: [["full", pop({ base: "#EC7FB1", c: "#F9B0D0", hi: "#FFEAF4" })], ["full", pop({ base: "#1C1C1E", c: "#F79CC4", hi: "#FFE1EE" })], ["full", pop({ base: "#FFE4F0", c: "#F79CC4", hi: "#fff" })], ["full", pop({ base: "#34101F", c: "#F9B0D0", hi: "#fff" })]],
  heat: [["full", hash({ stud: "#171515", glow: GLOW, edge: "#171515" })], ["full", hash({ stud: "#FBF9F7", glow: [[0, "#FF7A2E"], [.45, "#FF6A2B"], [1, "#FFD2B8"]], edge: "#eee" })], ["full", hash({ stud: "#FF6A2B", glow: [[0, "#fff"], [1, "#FFE3D1"]], edge: "#fff" })], ["full", hash({ stud: "#171515", glow: [[0, "#fff"], [1, "#6f6864"]], edge: "#666" })]],
  fork: [["full", fork({ c: "#EEF3F0", bg: "#0E5A3E" })], ["full", fork({ c: "#0E5A3E", bg: "#EDF1EC" })], ["full", fork({ c: "#DDE3E6", bg: "#17191A" })], ["full", fork({ c: "#17191A", bg: "#9FD8B4" })]],
  six: [["full", six(INK, paint)], ["full", six(paint, INK)], ["full", six(INK, "#F4F1EA")], ["full", six(INK, PAINTS[(PAINTS.findIndex(p => p[1] === paint) + 1) % PAINTS.length][1])]],
}[d][v]);
const tile = (d, w, v = 0) => { const [bg, s] = icon(d, v); return `<span class="icon ${bg === "full" ? "" : "in"}" style="width:${w}px;${bg === "full" ? "" : `background:${bg}`}">${s}</span>`; };
const FULL = ["pop", "heat", "fork", "six"], word = (h = 26) => own()?.word ? own().word(h) : dir === "six" ? wordmark("var(--ink)", "var(--page)", h) : "waffle";
const mark = () => own() ? own().mark(ctx()) : dir === "heat" || dir === "fork" || dir === "six" ? icon(dir)[1] : dir === "iron" ? iron({ c: theme === "dark" ? "#5b9fff" : "#1f6fe8", t: "#FFC94F" }) : dir === "dog" ? dogHead({ c: "var(--ink)", bg: "var(--side)" }) : pop({ base: "#EC7FB1", c: "#F9B0D0", hi: "#FFEAF4" });

function offline() { channel = "general"; chat(); live.push(own().offline(stage, ctx())); }
function launch() { live.push(own().launch(stage, ctx())); }
function brand() {
  if (own()?.brand) return live.push(own().brand(stage, NEAR, ctx()));
  const D = DIRS[dir], bg = { iron: "#1B66DD", dog: "#F0F0EC", pop: "#EC7FB1", heat: theme === "light" ? "#d5d2cf" : "#0a0909", fork: "#0E5A3E", six: paint }[dir] ?? own().heroBg(theme);
  stage.innerHTML = `<div class="brand"><div class="hero" style="background:${bg};--page:${bg};--ink:${dir === "dog" ? "#171716" : "#fff"}">${dir === "dog" ? longDog("wags") : ""}</div>
  <section><div class="idea"><h1 class="word">${word(92)}</h1><div><p>${D.idea}</p><p>${D.weak}</p></div></div>
  <h2>App icon</h2><div class="sizes">${[0, 1, 2, 3].map(v => tile(dir, 120, v)).join("")}${[64, 32, 16].map(w => tile(dir, w)).join("")}</div>
  ${dir === "six" ? `<h2>Colour, your pick</h2>${paints()}` : `<h2>Colour</h2>`}<div class="sws" ${dir === "six" ? "hidden" : ""}>${D.swatch.map(([n, c, i]) => `<div style="background:${c};color:${i}">${n}<small>${c.toUpperCase()}</small></div>`).join("")}</div>
  <h2>Type</h2><p class="typo">${D.line}</p><p class="mute">${{ iron: "Onest in the app, Unbounded for the name", dog: "Schibsted Grotesk in the app, Gasoek One for the name", pop: "Figtree in the app as today, Bagel Fat One for the name", heat: "Hanken Grotesk in the app, Anybody for the name", fork: "Sofia Sans in the app, its extra condensed cut for the name", six: "Golos Text in the app, and letters drawn for Waffle for the name" }[dir] ?? D.type}</p></section></div>`;
  const hero = $(".hero");
  if (own()) live.push(own().hero(hero, ctx()));
  if (dir === "iron") { hero.insertAdjacentHTML("beforeend", '<div class="toy" style="width:100%"></div>'); toy($(".toy"), true, i => { i.open(.12); later(() => i.open(.86), 500); }); hero.style.background = theme === "dark" ? "#101113" : "#FFCB57"; }
  if (dir === "dog") { hero.style.placeItems = "end start"; const l = $(".longdog"); l.style.cssText = `--u:round(down,clamp(2.4px,.46vw,5.4px),.25px);--len:20px;margin-left:5vw`; later(() => l.style.setProperty("--len", "calc(82vw - 108*var(--u))"), 400); }
  if (dir === "heat") live.push(mountPlate(hero, { still, press: true, light: theme === "light", layout: studs(230), warmth: (x, y, w, h) => .96 * Math.exp(-(((x - .5) * w) ** 2 + ((y - .5) * h) ** 2) / (h * .62) ** 2) }));
  if (dir === "fork") { const f = mountFork(hero, { bg: "#0e5a3e", still, pose: (w, h) => w > h * 1.4 ? { ang: -Math.PI / 2 + .12, zoom: 3.3, mid: [w / h * .3, 0] } : { ang: -.2, zoom: 6.4, mid: [0, .2] } }); live.push(f); f.tines([.78, 1, .6, .88]); later(() => f.strum(), 900); }
  if (dir === "six") live.push(mountLetters(hero, { ink: INK, bg: paint, still, pad: 1.6 }));
  if (dir === "pop") dough(hero, { base: "#ec7fb1", dome: "#f9b0d0", glow: "#ffe0ee", press: true, layout: (w, h) => hex(w, h, 104, [[w / 2, h / 2, Math.min(150, h * .33)]]) });
}
const studs = size => (w, h) => { const c = size > 200 ? Math.min(size, h / 2.05) : Math.max(size * .7, Math.min(size, w / 6)), gap = c * .27; return { cell: [c, c], off: [w / 2 - c / 2, h / 2 - c / 2], skew: .158, gap, rad: c * .05, big: true }; };
const paints = () => `<div class="paints" role="group" aria-label="Colour">${PAINTS.map(([n, c]) => `<button data-paint="${c}" aria-pressed="${c === paint}" style="background:${c}">${n}</button>`).join("")}</div>`;
// Packs a hex sheet and parts it round the big bubbles.
function hex(w, h, gap, big, clear) {
  gap = Math.max(gap, Math.sqrt(w * h / 112));
  const out = big.map(([x, y, r], i) => ({ x, y, r, key: "b" + i, fixed: big[i][3] })), rows = Math.ceil(h / (gap * .866)) + 2, cols = Math.ceil(w / gap) + 2;
  for (let j = -1; j < rows; j++) for (let i = -1; i < cols; i++) {
    let x = w / 2 + (i - Math.floor(cols / 2)) * gap + (j & 1 ? gap / 2 : 0), y = h / 2 + (j - Math.floor(rows / 2)) * gap * .866, r = gap * .345, dead = false;
    for (const [bx, by, br] of big) { const d = Math.hypot(x - bx, y - by) || 1, need = br + r + gap * .1; if (d < br * .8) dead = true; else if (d < need) { x += (x - bx) / d * (need - d); y += (y - by) / d * (need - d); } }
    for (const o of out) if (o.key[0] !== "b") r = Math.min(r, Math.hypot(o.x - x, o.y - y) - o.r - 5);
    if (r < gap * .16) continue;
    if (dead || clear?.(x, y, r) || x < -r || y < -r || x > w + r || y > h + r) continue;
    out.push({ x, y, r, key: `${i},${j}` });
  }
  return out;
}
const dough = (el, o) => { const m = mountDough(el, { still, ...o }); live.push(m); return m; };
let turn = 0;
const toy = (el, bare, ready) => { const mine = turn; import("./iron.js").then(m => { if (mine !== turn) return; const t = m.mountIron(el, { dark: theme === "dark", still }); live.push(t); ready?.(t); }); };

const STEPS = ["Sign in", "Pick a look", "Get notified"];
function start() {
  if (own()?.onboard) return live.push(own().onboard(stage, ctx()));
  const body = [
    `<h1>Sign in with your phone</h1><p>Waffle uses your Discord account, so your servers and friends are already here.</p><div class="qr">${qr()}<ol><li>In Discord, open <b>Settings</b></li><li>Choose <b>Scan QR Code</b> and point it here</li></ol></div><div class="btns"><button class="btn big pri" data-go="1">I've scanned it</button></div>`,
    `<h1>Light or dark?</h1><p>You can change this any time in Appearance.</p><div class="pick"><button data-look="light" aria-pressed="${theme === "light"}"><i style="background:linear-gradient(90deg,#dfe1e6 32%,#fbfbfc 32%)"></i>Light</button><button data-look="dark" aria-pressed="${theme === "dark"}"><i style="background:linear-gradient(90deg,#0c0d0e 32%,#26272b 32%)"></i>Dark</button></div>${dir === "six" ? paints() : ""}<div class="btns"><button class="btn big pri" data-go="2">Continue</button><button class="btn big" data-go="0">Back</button></div>`,
    `<h1>What should Waffle tell you about?</h1><p>Everything else waits quietly until you open the app.</p>${[["mentions", "Mentions and direct messages"], ["calls", "Incoming calls"]].map(([k, l]) => `<button class="sw" role="switch" aria-checked="${notify[k]}" data-n="${k}"><span>${l}</span><i></i></button>`).join("")}<div class="btns"><button class="btn big pri" data-go="3">Open Waffle</button><button class="btn big" data-go="1">Back</button></div>`,
  ];
  stage.innerHTML = `<div class="run ${dir} ${own()?.layout ?? ""}"><div class="step"></div>${dir === "iron" || dir === "fork" || dir === "six" || own()?.layout === "split" ? '<div class="toy"></div>' : dir === "dog" ? longDog("wags") : ""}</div>`;
  const run = $(".run"), show = () => { $(".step").innerHTML = `<div class="word">${word()}</div>` + body[step]; };
  let set = () => {};
  if (own()) { const m = own().start(own().layout === "split" ? $(".toy") : run, ctx()); live.push(m); set = () => m.set(step); }
  if (dir === "iron") toy($(".toy"), false, t => { set = () => t.open([.1, .42, .86][step]); set(); });
  if (dir === "fork") { const f = mountFork($(".toy"), { bg: "#0e5a3e", still, pose: (w, h) => ({ ang: -.16, zoom: 6.1 * Math.max(1, h / w * .82), mid: [.1, -.75] }) }); live.push(f); set = () => { f.tines([0, 1, 2, 3].map(i => i <= step ? 1 : .12)); setTimeout(f.strum, 420); }; }
  if (dir === "six") { const l = mountLetters($(".toy"), { ink: INK, bg: paint, still, pad: 1.4 }); live.push(l); set = () => l.focus(step); }
  if (dir === "heat") { const p = mountPlate(run, { still, press: true, light: theme === "light", layout: studs(168) }); live.push(p); set = () => { const at = step; p.warmth = (x, y, w, h) => { const far = Math.hypot((x - .74) * w, (y - .5) * h) / Math.min(w, h); return w < 900 ? [.35, .6, .95][at] * Math.exp(-(((y - .1) * 3) ** 2)) : [.42, .68, 1][at] * Math.exp(-((far / [.26, .4, .62][at]) ** 2)); }; }; }
  if (dir === "dog") { const l = $(".longdog"); set = () => l.style.setProperty("--len", ["40px", "calc(50vw - 108*var(--u))", "calc(88vw - 108*var(--u))"][step]); set(); }
  if (dir === "pop") {
    run.insertAdjacentHTML("beforeend", STEPS.map((s, i) => `<div class="n"><span></span>${s}</div>`).join(""));
    const spots = (w, h) => { const small = w < 900, L = small ? w * .5 : Math.max(560, w * .43), W = w - L, u = small ? h * .5 : Math.min(W, h); return small ? [[w * .2, h * .13, 38], [w * .52, h * .2, 38], [w * .83, h * .12, 38]].map((p, i) => [p[0], p[1], step > i ? 56 : 40, true]) : [[L + W * .3, h * .27, .15], [L + W * .62, h * .54, .15], [L + W * .3, h * .79, .15]].map((p, i) => [p[0], p[1], u * (step > i ? .185 : step === i ? .135 : .105), true]); };
    const m = dough(run, { ...sheetInk(), press: true, layout: (w, h) => hex(w, h, w < 900 ? 72 : Math.max(96, w / 12), spots(w, h), w < 900 ? null : (x, y, r) => { const b = $(".step").getBoundingClientRect(), o = run.getBoundingClientRect(); return x + r > b.left - o.left + 14 && x - r < b.right - o.left - 14 && y + r > b.top - o.top + 14 && y - r < b.bottom - o.top - 14; }),
      frame: d => $$(".n").forEach((n, i) => { const b = d.find(q => q.key === "b" + i); if (b) n.style.transform = `translate(${b.x}px,${b.y}px) scale(${Math.min(1.1, b.r / 82)})`; }) });
    set = () => { $$(".n span").forEach((s, i) => s.innerHTML = step > i ? ic("done", 24) : `${i + 1}`); m.relayout(); };
  }
  show(); set();
  $(".step").onclick = e => { const b = e.target.closest("button"); if (!b) return; const { go, look, n } = b.dataset;
    if (go) { step = +go; if (step > 2) { step = 0; return nav("chat"); } show(); set(); $(".step h1").tabIndex = -1; }
    if (look) { theme = look; render(); }
    if (n) { notify[n] = !notify[n]; b.setAttribute("aria-checked", notify[n]); } };
}
const sheetInk = () => theme === "dark" ? { base: "#1b1b1d", dome: "#f294be", glow: "#ffc1dc" } : { base: "#ec7fb1", dome: "#f9b0d0", glow: "#ffe0ee" };
// A picture of a code, not a working one.
function qr() { let s = 7, o = ""; const rnd = () => (s = s * 16807 % 2147483647) / 2147483647, eye = (x, y) => `<path fill-rule="evenodd" d="M${x} ${y}h7v7h-7zM${x + 1} ${y + 1}v5h5v-5zM${x + 2} ${y + 2}h3v3h-3z"/>`; for (let y = 0; y < 25; y++) for (let x = 0; x < 25; x++) if (rnd() > .52 && !((x < 8 || x > 16) && y < 8) && !(x < 8 && y > 16)) o += `<rect x="${x}" y="${y}" width="1.02" height="1.02"/>`; return `<svg viewBox="0 0 25 25" role="img" aria-label="Sample QR code"><g fill="#171716">${o}${eye(0, 0)}${eye(18, 0)}${eye(0, 18)}</g></svg>`; }

const SERVERS = [["Night Shift", 1080, "", "sel"], ["Trail Club", 1018, 3], ["Synth Repair", 145, "", "new"], ["Book Nook", 24, 1], ["Film Dev", 250, ""]];
const CALL = ["mira", "ode", "tam", "you", "pilar"];
const LOG = {
  general: [["ode", "21:04", "kitchen's open, who's around"], ["tam", "21:06", "me in ten, finishing the dishes"], ["mira", "21:15", "Found the lake we were talking about. Forty minutes by train, and you can swim from the far side.", { img: 1015, re: [["heart", 4, 1], ["leaf", 2]] }], ["mira", "", "Saturday?"],
    "new", ["jun", "22:31", "Saturday works. I can bring the big blanket"], ["pilar", "22:31", "my guess at which lake. don't look, Mira", { spoil: 1036 }], ["sol", "22:31", "is there shade"], ["jun", "22:32", "one tree. it is a good tree", { to: ["sol", "is there shade"] }], ["bo", "22:32", "I call the tree"], ["sol", "22:32", "we can share the tree"], ["tam", "22:33", "I'll do sandwiches. who doesn't eat cheese"], ["wren", "22:33", "me, still"], ["tam", "", "noted, still"], ["pilar", "22:36", '<span class="at">@You</span> are you still driving, or should we all take the train?', { re: [["place", 3]] }], ["ode", "22:40", 'timetable is here: <a href="#" onclick="return false">9:12 from Central</a>'], ["ode", "", "the one after that is 10:42, so nobody oversleep"], ["bo", "22:41", "I will be the one who oversleeps"], ["mira", "22:41", "we know. we are calling you at eight"], ["bo", "", "seven thirty please"], ["pilar", "22:44", "bringing the small speaker"], ["wren", "22:45", "and I have the good thermos"], ["mira", "22:46", "Then it's settled. Lake on Saturday."]],
  clips: ["new", ["bo", "19:20", "that last round, from my side", { img: 96, re: [["fire", 0]].slice(1) }], ["sol", "19:26", "how did you even see him"]],
  "book-club": [["jun", "Tuesday", "finished chapter 8 on the bus and missed my stop"], "new", ["wren", "Yesterday", "Chapters 9 to 12 for Thursday. No spoilers past the letter, please."], ["wren", "", "tea at mine if the cafe is full"]],
};
const DM = { mira: [["mira", "18:02", "did you get home ok"], ["you", "18:20", "yes! asleep on the train, woke up one stop late"], ["mira", "18:21", "classic"], ["mira", "", "come to the kitchen later, we're planning Saturday"]] };
const answers = ([k, t]) => { const h = `<div class="to">${av(k, 16)}<b>${P[k][0]}</b><span class="ln">${t}</span></div>`; return own()?.reply?.(h) ?? h; };
const msg = ([k, at, text, x = {}], fresh) => `<div class="msg ${at ? "" : "more"} ${fresh ? "fresh" : ""} ${x.to ? "answers" : ""}">${x.to ? answers(x.to) : ""}${av(k, 40)}<div>${at ? `<span class="who">${P[k][0]}</span><time>${at}</time>` : ""}<p>${text}</p>${x.spoil ? `<button class="spoil" data-spoil aria-label="Show the hidden picture"><img src="${pic(x.spoil, "840/525")}" crossorigin="anonymous" alt=""><span>Spoiler</span></button>` : ""}${x.img ? `<img class="shot" src="${pic(x.img, "840/525")}" alt="">` : ""}${x.re?.length ? `<div class="re">${x.re.map(([i, n, on]) => `<button aria-pressed="${!!on}" data-re>${ic(i, 16)}<span>${n}</span></button>`).join("")}</div>` : ""}</div></div>`;
// How much was missed: a line for two directions, the dog's own length for the third.
const fresh = n => own()?.fresh ? own().fresh(n) : dir === "dog" ? `<div class="missed" role="separator" aria-label="${n} new messages">${longDog("", `<span>${n} new</span>`).replace('class="longdog ', `style="--len:${Math.min(620, 24 + n * 24)}px" class="longdog `)}</div>` : `<div class="newline" role="separator">${n} new</div>`;

// In Six Letters a server without a picture shows its name; in Hot Plate, how busy a server or channel is right now shows as heat (0 to 1).
const LETTERED = { "Trail Club": "trail", "Film Dev": "film" }, WARM = { "Night Shift": 1, "Trail Club": .55, "Book Nook": .3 }, BUSY = { general: [1, "Busy right now"], clips: [0, "Quiet"], "book-club": [.45, "Someone was just here"] };
const rail = home => `<div class="rail"><div class="slot ${home ? "sel" : ""}"><button class="tile home ${FULL.includes(dir) || own() ? "full" : ""}" data-v="friends" aria-label="Friends and direct messages" title="Friends and direct messages">${mark()}</button></div><hr>${SERVERS.map(([n, p, c, s], i) => `<div class="slot ${s === "sel" ? (home ? "" : "sel") : s || (c ? "new" : "")}"><button class="tile" ${i ? "" : 'data-v="chat"'} aria-label="${n}" title="${n}">${dir === "six" && LETTERED[n] ? named(LETTERED[n], INK, paint) : `<img src="${pic(p)}" alt="">`}</button>${dir === "heat" && WARM[n] ? `<i class="warm" style="--w:${WARM[n]}"></i>` : ""}${c ? `<b>${c}</b>` : ""}</div>`).join("")}</div>`;
function dock() {
  const mk = { iron: `<div class="mk" id="mouth">${mark()}</div>`, dog: "", pop: "", heat: `<div class="mk" id="coil">${hash({ stud: "var(--dock)", glow: theme === "dark" ? GLOW : [[0, "#FF7A2E"], [1, "#FF9A66"]], edge: "var(--dock)" })}</div>`, fork: `<div class="mk" id="tines">${fork({ c: "var(--aink)" }, { lone: true })}</div>`, six: "" }[dir] ?? own().dock?.(ctx()) ?? "";
  const v = !inCall ? "" : dir === "dog" ? `<div style="--dog-bg:color-mix(in oklab,var(--ink) 6%,var(--side))">${longDog("", "").replace('class="longdog ', 'id="cdog" title="Your dog grows a little every minute you talk" style="--u:.75px;--dog-bg:inherit;--len:70px" class="longdog ')}</div><div class="vc">` : dir === "pop" ? `<div class="stack">${CALL.map(k => `<span class="p" data-p="${k}">${av(k, 26)}</span>`).join("")}</div><div class="vc">` : `<div class="vc">${mk}`;
  return `<div class="dock">${inCall ? v + `<button data-v="call"><strong>Kitchen</strong><small class="ln" id="said"></small></button><button class="ib" data-leave aria-label="Leave the call" title="Leave the call">${ic("leave")}</button></div>` : ""}<div class="me"><span class="pic">${av("you", 32)}<i></i></span><div><strong class="ln">You</strong><small>Online</small></div><button class="ib" data-mic aria-pressed="${muted}" aria-label="Mute" title="${muted ? "Unmute" : "Mute"}">${ic("mic", 20, +muted)}</button><button class="ib" data-deaf aria-pressed="${deaf}" aria-label="Deafen" title="${deaf ? "Undeafen" : "Deafen"}">${ic("headphones", 20, +deaf)}</button></div></div>`;
}
const channels = () => `<div class="side"><header><span class="ln">Night Shift</span></header><div class="list"><div class="lab">Text</div>${[["general", "sel", ""], ["clips", "new", ""], ["book-club", "", 2]].map(([n, s, c]) => `<button class="ch ${view === "chat" && channel === n ? "sel" : s === "new" || c ? "new" : ""}" data-c="${n}" ${dir === "heat" ? `style="--w:${BUSY[n][0]}" title="${BUSY[n][1]}"` : ""}>${ic("hashtag", 18)}<span class="ln">${n}</span>${c && channel !== n ? `<b>${c}</b>` : ""}</button>`).join("")}<div class="lab">Voice</div><button class="ch ${["call", "share"].includes(view) ? "sel" : ""}" data-join>${ic("voice", 18)}<span class="ln">Kitchen</span></button>${CALL.filter(k => inCall || k !== "you").map(k => `<div class="ch vm" data-p="${k}"><span class="face">${av(k, 22)}</span><span class="ln">${P[k][0]}</span></div>`).join("")}<button class="ch" style="cursor:default">${ic("voice", 18)}<span class="ln">Late lobby</span></button></div>${dock()}</div>`;
const dms = () => `<div class="side"><header><span class="ln">Direct messages</span></header><div class="list"><button class="ch ${view === "friends" ? "sel" : "new"}" data-v="friends">${ic("friends", 18)}<span class="ln">Friends</span></button><div class="lab">Recent</div>${["mira", "ode", "wren", "bo"].map(k => `<button class="ch ${view === "dm" && person === k ? "sel" : ""}" style="min-height:42px" data-dm="${k}"><span class="pic">${av(k, 30)}<i class="${k === "wren" ? "idle" : ""}"></i></span><span class="ln">${P[k][0]}</span></button>`).join("")}</div>${dock()}</div>`;
const compose = to => `<div class="typing"><span class="t">${own() ? own().typing() : dir === "iron" ? mark() : dir === "dog" ? dogHead({ c: "var(--ink)", bg: "var(--page)" }, 'class="nod"') : dir === "fork" ? fork({ c: "var(--aink)" }, { lone: true }) : dir === "heat" ? `<svg viewBox="0 0 24 24"><path class="coil" d="M9.5 3 7 21M17 3l-2.5 18M3.500 8.500h18M2.500 15.500h18" fill="none" stroke="currentColor" stroke-width="2.6" stroke-linecap="round"/></svg>` : dir === "six" ? `<span class="keys"><i></i><i></i><i></i></span>` : `<svg viewBox="0 0 100 60" fill="var(--aink)"><circle class="d" cx="18" cy="32" r="16"/><circle class="d" cx="50" cy="32" r="16"/><circle class="d" cx="82" cy="32" r="16"/></svg>`}</span><span></span></div><form class="compose"><input aria-label="Message ${to}" placeholder="Message ${to}" autocomplete="off"><button class="ib go" aria-label="Send message" title="Send message">${ic("send")}</button></form>`;

const chatHtml = () => { const list = LOG[channel]; return `<div class="app">${rail()}${channels()}<div class="main"><header>${ic("hashtag")}<strong>${channel}</strong><span class="ln mute">${{ general: "Plans, dinners and whoever is up late", clips: "Good rounds only", "book-club": "This month: The Summer Book" }[channel]}</span></header><div class="feed">${list.map((m, i) => m === "new" ? fresh(list.length - i - 1) : msg(m)).join("")}</div>${compose("#" + channel)}</div></div>`; };
function chat() {
  const list = LOG[channel]; stage.innerHTML = chatHtml();
  talkBox(list, channel === "clips" ? "bo" : channel === "general" ? "tam" : "wren");
  if (own()?.chat) live.push(own().chat(stage, ctx()));
}
function dm() {
  const k = person, list = DM[k] ||= [[k, "Yesterday", "see you there"]];
  stage.innerHTML = `<div class="app">${rail(true)}${dms()}<div class="main"><header><strong>${P[k][0]}</strong><span class="ln mute"></span><button class="ib" data-join aria-label="Start a call" title="Start a call">${ic("call")}</button></header><div class="dm"><div><div class="feed">${list.map(m => msg(m)).join("")}</div>${compose(P[k][0])}</div><div class="card"><span class="pic">${av(k, 88)}<i></i></span><h2>${P[k][0]}</h2><p class="mute">Friends since March</p><h3>About me</h3><p>${k === "mira" ? "Lakes, trains, bad puns. Usually awake." : "Around most evenings."}</p><h3>Servers you share</h3>${SERVERS.slice(0, k === "mira" ? 3 : 1).map(s => `<div class="row"><img src="${pic(s[1])}" width="28" height="28" alt=""><span>${s[0]}</span></div>`).join("")}</div></div></div></div>`;
  talkBox(list, k);
}
const REPLY = ["oh, that works", "say that again but slower", "putting it in my calendar before I forget"]; let ri = 0;
function talkBox(list, who) {
  const feed = $(".feed"), box = $(".compose input"), ty = $(".typing"), end = () => feed.scrollTop = feed.scrollHeight;
  const mark = $(".missed,.newline", feed); if (mark) feed.scrollTop = mark.offsetTop - feed.offsetTop - 210; else end();
  const typing = on => { ty.classList.toggle("on", on); ty.lastElementChild.textContent = on ? `${P[who][0]} is typing` : ""; };
  const now = () => new Date().toTimeString().slice(0, 5), add = m => { list.push(m); feed.insertAdjacentHTML("beforeend", msg(m, true)); end(); };
  if (view !== "dm" && channel === "general") later(() => typing(true), 900);
  $(".compose").onsubmit = e => { e.preventDefault(); const t = box.value.trim(); if (!t) return; const safe = document.createElement("i"); safe.textContent = t; const last = list.at(-1); add(["you", last[0] === "you" ? "" : now(), safe.innerHTML]); box.value = ""; later(() => typing(true), 700); later(() => { typing(false); add([who, now(), REPLY[ri++ % REPLY.length]]); }, 2900); };
  if (own()?.spoiler) $$(".spoil", feed).forEach(el => live.push(own().spoiler(el, ctx())));
  feed.onclick = e => { const s = e.target.closest(".spoil"); if (s) return s.classList.toggle("open"); const b = e.target.closest("[data-re]"); if (!b) return; const on = b.getAttribute("aria-pressed") !== "true", n = $("span", b); n.textContent = +n.textContent + (on ? 1 : -1); b.setAttribute("aria-pressed", on); };
}
function friends() {
  const rows = [["mira", "In Kitchen with 4 others"], ["ode", "In Kitchen with 4 others"], ["wren", "Reading, back at ten", "idle"], ["bo", "Online"], ["sol", "Online"]], all = tab === "All" ? [...rows, ["jun", "Offline", "off"]] : rows;
  stage.innerHTML = `<div class="app">${rail(true)}${dms()}<div class="main"><header>${ic("friends")}<strong style="margin-right:12px">Friends</strong><div class="tabs">${["Online", "All", ...(own()?.nobody ? ["Requests"] : [])].map(t => `<button data-tab="${t}" aria-pressed="${t === tab}">${t}</button>`).join("")}</div></header>${tab === "Requests" ? `<div class="wf-none"></div>` : `<div class="people"><h2>${tab}, ${all.length}</h2>${all.map(([k, s, st]) => `<button class="fr" data-dm="${k}"><span class="pic">${av(k, 40)}${st === "off" ? "" : `<i class="${st || ""}"></i>`}</span><div><strong class="ln">${P[k][0]}</strong><small class="ln">${s}</small></div><span class="mute">${ic("dm")}</span></button>`).join("")}</div>`}</div></div>`;
  if ($(".wf-none")) live.push(own().nobody($(".wf-none"), ctx()));
}
const controls = () => `<div class="ctl"><button class="ib" data-mic aria-pressed="${muted}" aria-label="Mute" title="${muted ? "Unmute" : "Mute"}">${ic("mic", 22, +muted)}</button><button class="ib" data-deaf aria-pressed="${deaf}" aria-label="Deafen" title="${deaf ? "Undeafen" : "Deafen"}">${ic("headphones", 22, +deaf)}</button><button class="ib bad" data-leave aria-label="Leave the call" title="Leave the call">${ic("leave", 22)}</button></div>`;
const mutedMark = k => (k === "pilar" || k === "you" && muted) ? ic("mic", 16, 1) : "";
function call() {
  inCall = true;
  stage.innerHTML = `<div class="app">${rail()}${channels()}<div class="main"><header>${ic("voice")}<strong>Kitchen</strong><span class="ln mute" id="len"></span></header><div class="call">${dir === "pop" ? `<div class="sheet">${CALL.map(k => `<div class="bub" data-b="${k}">${av(k, 100)}</div><div class="tag" data-t="${k}">${P[k][0]}${mutedMark(k)}</div>`).join("")}</div>` : `<div class="tiles">${CALL.map(k => `<div class="ct" data-p="${k}">${av(k, 96)}<span>${dir === "fork" ? `<b class="lvl"><i></i><i></i><i></i><i></i></b>` : ""}<em>${P[k][0]}${mutedMark(k)}</em></span></div>`).join("")}</div>`}${controls()}</div></div></div>`;
  if (dir === "heat") {
    const box = $(".tiles"), wide = () => box.clientWidth > 620 ? [3, 2] : [2, 3];
    live.push(mountPlate(box, { still, light: theme === "light", layout: (w, h) => { const [c, r] = wide(); return { cell: [w / c, h / r], off: [0, 0], gap: 16, rad: 22 }; },
      warmth: () => .1, sources: (w, h) => { const [c, r] = wide(); return CALL.flatMap((k, i) => talking.has(k) ? [[(i % c + .5) * w / c, (Math.floor(i / c) + .5) * h / r, 1, Math.max(w / c, h / r) * .72]] : []); } }));
  }
  if (own()?.call) { const m = own().call($(".tiles"), ctx()); live.push(m); onTalk = () => m.talk?.(talking); }
  if (dir !== "pop") return;
  const spots = (w, h) => { const u = Math.min(w / 5.4, h / 3.6), at = w > h * 1.1 ? [[-1.45, -.62], [0, -.82], [1.45, -.62], [-.76, .82], [.76, .82]] : [[-.85, -1.6], [.85, -1.6], [0, 0], [-.85, 1.6], [.85, 1.6]], s = w > h * 1.1 ? u * 1.12 : Math.min(w / 4, h / 5.4); return at.map(([x, y], i) => [w / 2 + x * s, h / 2 + y * s * .95, s * (talking.has(CALL[i]) ? .72 : .5), true]); };
  const m = dough($(".sheet"), { ...sheetInk(), press: true, layout: (w, h) => hex(w, h, Math.max(70, Math.min(w / 5.4, h / 3.6) * .62), spots(w, h)),
    frame: d => CALL.forEach((k, i) => { const b = d.find(q => q.key === "b" + i); if (!b) return; $(`[data-b=${k}]`).style.transform = `translate(${b.x}px,${b.y}px) scale(${b.r * 1.62 / 100})`; $(`[data-t=${k}]`).style.transform = `translate(${b.x}px,${b.y + b.r * .84}px) translate(-50%,-50%)`; }) });
  onTalk = () => m.relayout();
}
function colours() { live.push(own().colours(stage, ctx())); }
function art() { live.push(own().art(stage, ctx())); }
function share() { call(); live.push(own().share($(".call"), ctx())); }
let talking = new Set(), onTalk = null;
function speak() {
  const can = CALL.filter(k => k !== "pilar" && k !== "you"), was = [...talking][0], pool = can.filter(k => k !== was);
  talking = new Set(Math.random() < .22 ? [] : [pool[Math.random() * pool.length | 0]]); showTalk(); setTimeout(speak, 1100 + Math.random() * 2200);
}
function showTalk() {
  $$("[data-p]").forEach(e => { const on = talking.has(e.dataset.p); e.classList.toggle("talk", on); e.classList.toggle("up", on); });
  const who = [...talking].map(k => P[k][0])[0]; $("#said") && ($("#said").textContent = deaf ? "Deafened" : own()?.dock && linking() ? "Connecting" : who ? `${who} is talking` : `${CALL.length} here`); onTalk?.(); own()?.talk?.(talking, ctx());
}
setInterval(() => { $$("#tines .tine").forEach(t => t.style.setProperty("--d", talking.size && !still ? `${Math.random() * 24}px` : "22px")); $("#coil")?.style.setProperty("--w", talking.size ? 1 : .25);
  $$(".ct.talk .lvl i").forEach(t => t.style.setProperty("--h", still ? 1 : .3 + Math.random() * .7));
  const m = $("#mouth"); if (m) m.style.setProperty("--a", talking.size && !still ? -(12 + Math.random() * 26) : talking.size ? -32 : -9); }, 95);
const clock = () => { const s = (Date.now() - joined) / 1000 | 0, t = s >= 60 ? `${s / 60 | 0}m ${String(s % 60).padStart(2, "0")}s` : `${s}s`; $("#len") && ($("#len").textContent = t); $("#cdog")?.style.setProperty("--len", Math.min(100, 12 + s / 60 * 1.3) + "px"); };
setInterval(clock, 1000);

const stage = $("#stage");
function bar() {
  Object.assign(document.documentElement.dataset, { dir, theme }); document.documentElement.style.setProperty("--paint", paint); history.replaceState(0, "", `#${dir}/${view}/${theme}${own()?.state ? "/" + own().state() : ""}`);
  $("#dirs").className = own()?.picks ? "picks" : "seg"; $("#dirs").innerHTML = own()?.picks ? own().picks() : Object.entries(DIRS).map(([k, d]) => `<button data-d="${k}" aria-pressed="${k === dir}">${d.name}</button>`).join("");
  $("#views").innerHTML = Object.entries(views()).map(([k, n]) => `<button data-v="${k}" aria-pressed="${k === view || k === "friends" && view === "dm"}">${n}</button>`).join("");
  $("#theme").innerHTML = ic(theme === "dark" ? "bulb" : "idle");
}
function render() {
  turn++; live.forEach(m => m?.stop?.()); live = []; timers.forEach(clearTimeout); timers = []; onTalk = null; bar();
  ({ brand, launch, offline, start, colours, chat, friends, dm, call, share, art })[view](); showTalk(); clock();
}
function nav(v) { view = v; render(); }
document.addEventListener("click", e => { const b = e.target.closest("button"); if (!b) return; const d = b.dataset;
  if (b.id === "theme") { theme = theme === "dark" ? "light" : "dark"; render(); } else if (d.pick) { own().pick(d.pick); const y = $(".wf-brand")?.scrollTop; render(); if (y) $(".wf-brand").scrollTop = y; } else if (d.paint) { paint = d.paint; const y = $(".brand")?.scrollTop; render(); if (y) $(".brand").scrollTop = y; } else if (d.d) { dir = d.d; render(); } else if (d.v) nav(d.v); else if (d.c) { channel = d.c; nav("chat"); } else if ("join" in d) { if (!inCall) joined = Date.now(); inCall = true; nav("call"); } else if ("leave" in d) { inCall = false; nav(["call", "share"].includes(view) ? "chat" : view); } else if (d.dm) { person = d.dm; nav("dm"); } else if (d.tab) { tab = d.tab; render(); } else if ("mic" in d || "deaf" in d) { if ("mic" in d) muted = !muted; else deaf = !deaf; $$("[data-mic],[data-deaf]").forEach(x => { const on = "mic" in x.dataset ? muted : deaf; x.setAttribute("aria-pressed", on); const s = $("svg", x); s.replaceWith(draw("mic" in x.dataset ? "mic" : "headphones", s.getAttribute("width"), +on)); }); $$('[data-t=you],.ct[data-p=you] em').forEach(t => t.innerHTML = "You" + mutedMark("you")); showTalk(); } });
wear(); render(); speak();
