import { cloth, ground } from "./ground.js";
import { letters as words } from "./letters.js";
import { word } from "./word.js";
import { dog, FEET, NOSE, THICK } from "./dog.js";
import { pace, path, STEP } from "./path.js";
import { LIFT, pup } from "./pup.js";
import { meadow } from "./meadow.js";
import { flutter } from "./flutter.js";
import { places } from "./places.js";
import { ball, felt } from "./ball.js";
import { count } from "./count.js";
import { BALL, MEASURED, STATES } from "./numbers.js";

const $ = (s, r = document) => r.querySelector(s), $$ = (s, r = document) => [...r.querySelectorAll(s)];
const still = matchMedia("(prefers-reduced-motion: reduce)").matches, root = document.documentElement;
const clamp = (v, a, b) => Math.max(a, Math.min(b, v)), mix = (a, b, k) => a + (b - a) * k, ease = k => k * k * (3 - 2 * k);
const seen = (el, f, opt = { threshold: .4 }) => { const o = new IntersectionObserver(es => es.some(e => e.isIntersecting) && (o.disconnect(), f()), opt); o.observe(el); };

$(".name").innerHTML = word(34);
$("[data-measured]").textContent = MEASURED;
root.style.setProperty("--squiggle", `url("data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 20 8'%3E%3Cpath d='M0 4q5-6 10 0t10 0' fill='none' stroke='%23000' stroke-width='2'/%3E%3C/svg%3E")`);
for (const [name, a, b] of [["--felt", "#B7C81E", "#F3F98F"], ["--felt-fir", "#0C2315", "#234A30"], ["--felt-any", "#00000022", "#ffffff40"]]) felt(a, b).toBlob(f => root.style.setProperty(name, `url(${URL.createObjectURL(f)})`));

// Downloads: the visitor's own system first. The names never change, so they always point at the newest release.
const FROM = "https://github.com/frstycodes/waffle/releases/latest/download/", GET = [
  ["mac", "apple", "Download for Mac", "Apple silicon", "waffle-macos-aarch64.dmg"],
  ["win", "win", "Download for Windows", "", "waffle-windows-x86_64-setup.exe"],
  ["intel", "apple", "Intel Mac", "", "waffle-macos-x86_64.dmg"],
];
const win = /win/i.test(navigator.userAgentData?.platform || navigator.platform || navigator.userAgent);
for (const el of $$("[data-get]")) el.innerHTML = [...GET].sort((a, b) => win ? (b[0] === "win") - (a[0] === "win") : 0).map(([, i, name, more, file], n) => `<a class="btn ${n ? "alt" : ""} ${n === 2 ? "third" : ""}" href="${FROM + file}"><svg viewBox="0 0 24 24" aria-hidden="true"><use href="#${i}"/></svg>${name}${more ? `<small>${more}</small>` : ""}</a>`).join("");

/// Arrow keys move through a row of choices, as they do in any radio group.
const choices = (el, pick) => {
  const all = $$("[role=radio]", el), set = b => { for (const o of all) { o.setAttribute("aria-checked", o === b); o.tabIndex = o === b ? 0 : -1; } pick(b.value); };
  for (const b of all) b.onclick = () => set(b);
  el.addEventListener("keydown", e => { const by = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[e.key]; if (!by) return; e.preventDefault(); const b = all[(all.indexOf(document.activeElement) + by + all.length) % all.length]; b.focus(); set(b); });
  set(all[0]);
};

// Memory
const court = $(".court"), states = $("[data-states]"), scores = ["discord", "waffle"].map(k => $(`[data-side=${k}] b`));
const span = ([a, b]) => a === b ? `${a} MB` : `${a}–${b} MB`;
let state = STATES[0];
// The figures count up with the balls, ten megabytes at a time.
const tell = (side, n, done) => { const full = side ? span(state.waffle) : `${state.discord}${state.more ? "+" : ""} MB`; scores[side].textContent = done ? full : `${n * BALL} MB`; };
const css = k => parseFloat(getComputedStyle(root).getPropertyValue(k));
const balls = count(court, { still, tell, wall: () => css("--u") * THICK, mid: () => css("--mid") / 100 });
states.innerHTML = STATES.map(s => `<button type="button" role="radio" value="${s.id}">${s.name}</button>`).join("");
choices(states, id => {
  state = STATES.find(s => s.id === id); const less = Math.floor((1 - state.waffle[1] / state.discord) * 100);
  $(".call b").textContent = `Waffle uses at least ${less}% less.`; $(".call span").textContent = state.note;
  court.setAttribute("aria-label", `${state.name}: Discord uses about ${state.discord} MB, Waffle ${span(state.waffle)}`); balls.show(state); if (!court.dataset.on) { tell(0, 0, true); tell(1, 0, true); court.dataset.on = 1; }
});

// Coats
const COATS = [
  ["ball", "Tennis ball", "#DDEB3C", "#15321F"],
  ["puddle", "Puddle", "#7CC4FF", "#0A2A4A"],
  ["tongue", "Tongue", "#FF9DC0", "#15382A"],
  ["potato", "Sweet potato", "#FF872F", "#1E1F51"],
  ["bath", "Bath time", "#97E9C5", "#451F0D"],
  ["coat", "Raincoat", "#FEDB1D", "#4D0E32"],
  ["belly", "Belly rub", "#FEC2A3", "#610722"],
  ["grass", "Long grass", "#7ADE52", "#241A54"],
];
const show = $(".win"), room = $("#coats"), flood = $(".flood"), coats = $(".coats"), strips = places(still, COATS.map(c => [c[2], c[3]]), i => coats.children[i].click()); let flooding = null, bands = [];
coats.innerHTML = COATS.map(([k, name, a, b]) => `<button type="button" role="radio" value="${k}"><img src="icons/${k}-light.png" width="256" height="256" alt=""><span>${name}</span></button>`).join("");
/// The new coat spreads from the icon that was picked, over the room, the window and the dog.
const wear = (k, first) => {
  strips.wearing(COATS.findIndex(c => c[0] === k)); const [, , a, b] = COATS.find(c => c[0] === k), settle = () => { root.style.setProperty("--coat", a); room.style.setProperty("--tile", a); room.style.setProperty("--inkdog", b); room.style.setProperty("--dog", b); room.style.setProperty("--on", a); flood.style.visibility = ""; flooding = null; const band = bands.find(b => b.id === "#coats"); if (band) { Object.assign(band, { dog: b, on: a, flood: null }, cloth("ball", a, b)); earth?.flood(null); if (still) earth?.paint(); } };
  flooding?.(1e12); if (first || still) return settle(), still && !first && wake();
  const at = $(`[value=${k}] img`, coats).getBoundingClientRect(), r = room.getBoundingClientRect(), x = at.left + at.width / 2 - r.left, y = at.top + at.height / 2 - r.top, far = Math.hypot(Math.max(x, r.width - x), Math.max(y, r.height - y)), t0 = performance.now(), band = bands.find(b => b.id === "#coats");
  flood.style.background = a; flood.style.visibility = "visible"; room.style.setProperty("--inkdog", b);
  flooding = now => { const p = clamp((now - t0) / 720, 0, 1), q = far * (1 - (1 - p) ** 2.4); if (p >= 1) return settle(), false; flood.style.clipPath = `circle(${q}px at ${x}px ${y}px)`; band.flood = { x: x + r.left, y: band.from + y, r: q, dog: b, on: a }; earth?.flood({ x: x + r.left, y: band.from + y, r: q, i: bands.indexOf(band), band: { to: 0, ...cloth("ball", a, b) } }); return true; };
  flooding(t0); pet.wag(200); s.earV += 160; wake();
};
let dressed = false, coat = "ball", time = "light";
choices(coats, k => { coat = k; wear(k, !dressed); if (dressed) put($(`[value=${k}] img`, coats)); dressed = true; });

// The window: a screenshot of the app for every coat, by day and by night, and one more shape of each for phones.
const slim = matchMedia("(max-width: 760px)"), shot = (k, t) => `shots/${k}-${t}${slim.matches ? "-slim" : ""}.webp`, fetched = {};
const get = (k, t) => { const src = shot(k, t); return fetched[src] ??= Object.assign(new Image(), { src }).decode().catch(() => {}); };
let turn = 0;
/// Lays the screenshot over the last one, spreading from what was clicked along with the coat's own flood.
async function put(from) {
  const mine = ++turn, src = shot(coat, time); await get(coat, time); if (mine !== turn) return;
  const old = $$("img", show), next = Object.assign(new Image(), { src, alt: "" }), done = () => { for (const o of old) o.remove(); };
  await next.decode().catch(() => {}); if (mine !== turn) return; show.append(next);
  if (!from || still || !old.length) return done();
  const a = from.getBoundingClientRect(), w = show.getBoundingClientRect(), x = a.left + a.width / 2 - w.left, y = a.top + a.height / 2 - w.top, far = Math.hypot(Math.max(x, w.width - x), Math.max(y, w.height - y)), near = Math.hypot(Math.max(0, -x, x - w.width), Math.max(0, -y, y - w.height));
  next.animate([{ clipPath: `circle(${near}px at ${x}px ${y}px)` }, { clipPath: `circle(${far}px at ${x}px ${y}px)` }], { duration: 520, easing: "cubic-bezier(.23, 1, .32, 1)" }).finished.then(done, done);
}
const clock = $(".time");
choices(clock, t => { time = t; for (const b of $$("img", coats)) b.src = b.src.replace(/(light|dark)\.png/, `${t}.png`); if (turn) put($(`[value=${t}]`, clock)); });
seen(room, () => put(), { rootMargin: "800px" });
slim.addEventListener("change", () => turn && put());
// The next screenshot is on its way as soon as the pointer or the keyboard reaches its button.
for (const e of ["pointerover", "focusin"]) room.addEventListener(e, ({ target }) => { const b = target.closest?.("[role=radio]"); if (b && turn) b.parentElement === clock ? get(coat, b.value) : get(b.value, time); });

// The words the dog eats, letter by letter.
const letters = $$(".ate li").flatMap(li => { const t = li.textContent; li.setAttribute("aria-label", t); li.innerHTML = [...t].map(c => `<span aria-hidden="true">${c}</span>`).join(""); return $$("span", li); });

// The chatter that folds away: a channel's worth of grey lines, each squashed into the squiggle nearest to it.
if (!still) {
  const skim = $(".skim"), folds = $$(".fold", skim), kept = $$(".kept", skim), lines = Array.from({ length: 21 }, (_, i) => { const e = document.createElement("div"); e.className = "chat"; e.style.top = `${i / 21 * 100 + 1}%`; e.innerHTML = `<i style="width:${9 + i * 7 % 8}%"></i><i style="width:${22 + i * 37 % 55}%"></i>`; skim.append(e); return e; });
  for (const e of [...folds, ...kept]) e.style.opacity = 0;
  seen(skim, () => {
    const mid = e => e.offsetTop + e.offsetHeight / 2, out = "cubic-bezier(.77, 0, .175, 1)";
    lines.forEach((e, i) => { const to = folds.reduce((a, b) => Math.abs(mid(a) - mid(e)) < Math.abs(mid(b) - mid(e)) ? a : b); e.animate([{ transform: "none", opacity: 1 }, { transform: `translateY(${mid(to) - mid(e)}px) scaleY(.2)`, opacity: 1, offset: .85 }, { transform: `translateY(${mid(to) - mid(e)}px) scaleY(0)`, opacity: 0 }], { duration: 620, delay: 380 + i * 14, easing: out, fill: "both" }).onfinish = () => e.remove(); });
    folds.forEach((e, i) => { e.style.opacity = ""; e.animate([{ opacity: 0 }, { opacity: 1 }], { duration: 260, delay: 960 + i * 60, fill: "backwards" }); });
    kept.forEach((e, i) => { e.style.opacity = ""; e.animate([{ opacity: 0, transform: "scale(.94)" }, { opacity: 1, transform: "none" }], { duration: 420, delay: 900 + i * 110, easing: "cubic-bezier(.23, 1, .32, 1)", fill: "backwards" }); });
  }, { threshold: .55 });
}

// The ground under everything, and the headlines on it.
const earth = ground($(".ground-felt"), still);
const heads = still ? null : words($$("h1, h2"), () => wake());
if (heads) for (const h of $$("h2")) seen(h, () => heads.hop(h), { threshold: 1, rootMargin: "0px 0px -12% 0px" });

// The field at the top, and the dog while it is still small.
const field = meadow($(".field"), still);
const small = pup(), flies = flutter();

// The dog. Its way through the page is measured from the page, so it holds at any width.
const pet = dog($(".dog")), { s } = pet, end = $(".last"), born = performance.now(), balls_ = [];
const toy = { x: 0, vx: 0, y: 0, vy: 0, a: 0, r: 20, floor: 0, home: 0, want: null, art: null };
let leap = still || scrollY > 1 ? 1 : 0, used = born, last = 0, spot = null, lane = () => 0, size0 = 1, first = null, way = () => 0, W = 0, view = 0, tail = 0, raf = 0, before = 0, ptr = null, spare = {}, card = null;
const box = e => { const b = e.getBoundingClientRect(); return { x: b.left, y: b.top + scrollY, w: b.width, h: b.height }; };
const find = (p, x, y) => { let k = 0, best = 1e9; for (let i = 0; i < p.n; i++) { const q = (p.xs[i] - x) ** 2 + (p.ys[i] - y) ** 2; if (q < best) { best = q; k = i; } } return k * STEP; };
const place = () => {
  root.style.setProperty("--foot", `${$(".ground").offsetHeight - 2}px`); W = root.clientWidth; view = innerHeight; const z = parseFloat(getComputedStyle(root).fontSize) / 16; root.style.setProperty("--z", z); const u = clamp(Math.min(.45 + W * .0016, view / 310), 1.2, 2.8 * z), wide = W >= 1000;
  const T = THICK * u;
  root.style.setProperty("--u", `${u}px`); root.style.setProperty("--ledge", `${Math.round(clamp(view * .30, wide ? 180 : 210, 330))}px`);
  root.style.setProperty("--carry", `${Math.max(box($(".end .wrap")).x + T / 2, 50 * u) - box($(".end .wrap")).x}px`);
  const run = Object.fromEntries($$("[data-run]").map(e => [e.dataset.run, box(e).y + 57 * u])), hero = box($(".hero")), court = box($(".court")), wrap = box($(".end .wrap")), win_ = box(show), pcs = $$(".pc i").map(box), rows = $$(".ate li").map(box);
  // The hill: low under the words, higher where the dog sits. The dog leaves along its crest, comes back across the field
  // nearer and bigger, and is at its full size by the time it runs off along the bottom.
  const words_ = box($(".hero .get")), after_ = box($(".hero .get .btn:last-child")), beside = wide && after_.x + after_.w + 110 < W * .738, foot = words_.y + words_.h;
  const unit = field.unit(W, view); size0 = unit * (wide ? .62 : .68); field.fit({ W, H: hero.h, V: view, crest: hero.h - clamp(view * .34, 235, 370), under: beside ? 0 : foot + 22, home: W * (wide ? .722 : .72) + 4 }); lane = x => field.crest(x) + 5 * size0; flies.fit({ W, H: hero.h, crest: field.crest, clear: wide ? .62 : .1 });
  const base = hero.y + hero.h - (FEET + 13) * u, spine = x => lane(x) - LIFT * size0, r1 = wide ? W * .862 : W - Math.max(W * .05, 34), l1 = Math.max(W * .09, 40), y1 = lane(r1) + (base - lane(r1)) * (wide ? .40 : .42), y2 = mix(y1, base, wide ? .24 : .20), b1 = (y1 - spine(r1)) / 2, b2 = (base - y2) / 2;
  const off = 82 * u + 60, right = W + off, mid = court.x + court.w * parseFloat(getComputedStyle(root).getPropertyValue("--mid")) / 100;
  const gx = Math.max(wrap.x + T / 2, 50 * u), pair = pcs[0].y + pcs[0].h * .6, l = wrap.x + T * .5, r = wrap.x + wrap.w - T * .5, w = rows.map(b => b.y + b.h / 2), bend = (w[1] - w[0]) / 2;
  const coat = win_.y - (THICK / 2 - 1) * u;
  // Corners, and where in the window the head should be as it reaches each: 1 is the bottom edge, 0 the top.
  const steps = [
    ...Array.from({ length: Math.ceil((r1 + 1300) / 30) }, (_, i) => [-1300 + i * 30, spine(-1300 + i * 30), 0]).filter(c => c[0] < r1 - b1), [r1, spine(r1 - b1), b1 * .98, "crest"], [r1, y1, b1 * .98], [l1, y2, b2 * .98], [l1, base, b2 * .98, "near"],
    [right, base, , "out", view * .60], [right, run.in, , "a", .92], [mid, run.in, , "b", .62], [mid, run.floor, , "c", .7], [-off, run.floor, , "d", .42],
    [-off, coat, , "e", .92], [right, coat, , "f", .34], [right, run.turn, , "g", .92], [gx, run.turn, , "h", .6], [gx, pair, , "i", .72], [right, pair, , "j", .34],
    [right, w[0], , "k", .86], [l, w[0], bend], [l, w[1], bend], [r, w[1], bend], [r, w[2], bend], [l, w[2], bend], [l, w[3], bend], [right, w[3], , "l", .42],
    [right, run.on, , "m", .94], [-off, run.on, , "n", .45], [-off, run.end, , "o", .98], [W, run.end, , "end"],
  ].map(c => Array.isArray(c) ? { x: c[0], y: c[1], r: c[2], name: c[3], f: c[4] } : c);
  const p = path(steps, Math.max(T * 1.35, 44)), most = document.documentElement.scrollHeight - view;
  const home = W * (wide ? .722 : .72), near = beside ? Math.min(home - 40, after_.x + after_.w + 96 * size0) : 0; small.fit({ lane, W, size: size0, home, near, start: first === null && !leap ? Math.max(near, home - W * (wide ? .14 : .26)) : undefined }); first = 1; tail = Math.round((small.root + 1300) / STEP) * STEP;
  { const y = spine(small.root); let k = 0, best = 1e9; for (let i = 0; i * STEP < p.at.crest; i++) { const q = (p.xs[i] - small.root) ** 2 + (p.ys[i] - y) ** 2; if (q < best) { best = q; k = i; } } tail = k * STEP; }
  const grown = new Float32Array(p.n).fill(1), from = p.at.crest, to = p.at.near + W * .16; for (let i = 0; i * STEP < to; i++) grown[i] = (size0 / u) ** (1 - clamp((i * STEP - from) / (to - from), 0, 1) ** 1.1);
  way = pace([[tail, 0], ...steps.filter(c => c.f).map(c => [find(p, c.x, c.y), c.name === "out" ? c.f : c.y - c.f * view]), [p.length, most - 2]]);
  const say = (text, x, y, more) => (more?.size < 10 ? null : { text, l: find(p, x, y), ...more }), names = ["gift button", "shop tab", "quests", "nitro pop-ups"];
  const says = [...(wide ? [say("Hi, I’m Waffle. I go on a bit.", W * .46, base)] : [say("Hi, I’m Waffle.", W * .52, base)]), say("still me", mid * .52, run.floor), say("does this suit me?", W * .5, coat), say("yep, still me", W * .56, run.turn), say("holiday.mov, 4.2 GB", (pcs[0].x + pcs[0].w + pcs[1].x) / 2, pair, { size: Math.min(13.5 * u, (pcs[1].x - pcs[0].x - pcs[0].w) / 10.5) }), ...names.map((t, i) => say(t, W / 2, w[i], { fat: .2 })), say("and on, and on, and on", W * .5, run.on), say("that’s all of me", Math.max(W * .36, 100 * u), run.end)].filter(Boolean);
  const ink = e => { const c = getComputedStyle(e); return [c.getPropertyValue("--dog").trim(), c.getPropertyValue("--on").trim()]; };
  bands = [".hero", "#memory", "#coats", "#only", "#questions", ".end"].map(q => { const e = $(q), b = box(e), [d, on] = ink(e); return { id: q, from: b.y, to: b.y + b.h, dog: d, on }; });
  bands[0].hidden = true; bands.at(-1).to = box($(".ground")).y;
  for (const b of bands) { b.kind = b.id === "#memory" || b.id === "#questions" ? "fir" : b.id === "#only" ? "pale" : "ball"; Object.assign(b, cloth(b.kind, b.on, b.dog)); }
  earth?.fit({ W, V: view, page: document.documentElement.scrollHeight, bands }); heads?.measure();
  pet.fit({ path: p, bands, says, u, W, H: view, page: document.documentElement.scrollHeight, grown, close: [p.at.near, p.at.out] });
  letters.forEach(e => { const b = e.getBoundingClientRect(), li = $$(".ate li").indexOf(e.parentNode); e.at = find(p, b.left + b.width / 2, w[li]); });
  card = { el: $(".file"), l: find(p, pcs[0].x, pair), x0: pcs[0].x + pcs[0].w * .56, x1: pcs[1].x + pcs[1].w * .62, y: pair, ox: box($(".pair")).x, oy: box($(".pair")).y };
  toy.r = 9.5 * u; toy.art = ball(toy.r, CREAM); toy.floor = run.end + FEET * u - toy.r; toy.home = Math.min(W - toy.r - 20, W * .86); if (!toy.x || still) toy.x = toy.home; toy.end = p.length; spare = { cream: ball(9 * u, CREAM), ball: ball(9 * u), r: 9 * u };
  const cm = Math.round((p.length - tail) / 96 * 2.54); $(".long").textContent = `On your screen, this dog is ${(cm / 100).toFixed(1)} m long.`;
  s.tail = tail; if (still || !s.head || !leap) s.head = aim(); s.hide = leap < 1 || s.head - s.tail < 1; spot = hero;
  after(); draw();
};
const CREAM = { felt: "#FBFDF0", dark: "#D9DFC2", light: "#FFFFFF", line: "#15321F" };
// At the end the dog stops at the ball, wherever that is.
const aim = () => scrollY < 2 ? s.tail : Math.min(still ? 1e9 : Math.max(s.tail, way(scrollY)), toy.end - (W - (toy.x - toy.r - 5 - NOSE * s.u)));
const after = () => {
  const nose = s.head + NOSE * s.u * 1.15; for (const e of letters) if (e.gone !== nose > e.at) e.classList.toggle("gone", e.gone = nose > e.at);
  const x = clamp(pet.at(Math.max(s.head, card.l - 400)).x + (s.head < card.l - 300 ? -1e4 : (NOSE + 13) * s.u), card.x0, s.head > card.l + W * 1.2 ? card.x1 : card.x1), k = (x - card.x0) / (card.x1 - card.x0), w = 34 * s.u;
  card.el.style.transform = `translate(${x - card.ox - w / 2}px, ${card.y - card.oy - w * (.95 + Math.sin(k * Math.PI) * .12 + (k === 1 ? .1 : 0))}px) rotate(${4 + Math.sin(s.walked / 40) * 2 * (k > 0 && k < 1)}deg)`;
};
const draw = () => pet.paint(scrollY, view, g => {
  if (s.hide && scrollY < spot.h) small.paint(g, bands[0].dog);
  for (const b of balls_) { g.save(); g.translate(b.x, b.y); g.rotate(b.a); const q = b.r * 2 + 4; g.drawImage(b.art, -q / 2, -q / 2, q, q); g.restore(); }
  g.save(); g.translate(toy.x, toy.floor + toy.y); g.rotate(toy.a); const q = toy.r * 2 + 4; g.drawImage(toy.art, -q / 2, -q / 2, q, q); g.restore();
});

/// Throws a ball from (x, y) on the page. It bounces off the dog.
const toss = (x, y, vx = 60 + Math.random() * 120, vy = 0) => { const b = bands.find(b => y < b.to) ?? bands[0]; balls_.push({ x, y, vx, vy, a: 0, r: spare.r, art: ["#memory", "#only", "#questions"].includes(b.id) ? spare.ball : spare.cream }); if (balls_.length > 14) balls_.shift(); wake(); };
const fly = dt => {
  for (let i = balls_.length; i--;) {
    const b = balls_[i];
    for (let k = 0; k < 2; k++) {
      const h = dt / 2; b.vy += 2600 * h; b.x += b.vx * h; b.y += b.vy * h; const n = !b.free && pet.near(b.x, b.y, b.r + THICK * s.u * .6); if (!n) continue; b.on = n.l;
      const nx = (b.x - n.x) / (n.far || 1), ny = (b.y - n.y) / (n.far || 1), deep = b.r + n.thick - n.far; if (deep <= 0) continue;
      b.x += nx * deep; b.y += ny * deep; const into = b.vx * nx + b.vy * ny; if (into >= 0) continue;
      const push = -into > 90; b.vx -= nx * into * (push ? 1.62 : 1); b.vy -= ny * into * (push ? 1.62 : 1); if (push) { const side = nx * -Math.sin(n.a) + ny * Math.cos(n.a); pet.hit(n.l, into * side * .8, 60); if (n.l - s.tail < 900) pet.wag(-into * .5); } else b.vx += 30 * dt;
    }
    // One that settles on the dog is bucked off, and the second time let go.
    b.idle = Math.hypot(b.vx, b.vy) < 130 ? (b.idle ?? 0) + dt : 0; if (b.idle > 1.1) { b.idle = 0; b.free = b.kicked; b.kicked = true; b.vy = -980; b.vx = -240; if (b.on) pet.hit(b.on, 520, 90); pet.wag(260); }
    earth?.comb(b.x, b.y, b.vx, b.vy, b.r * 2.4); heads?.touch(b.x, b.y, b.vx, b.vy, b, b.r * .7); b.a += b.vx * dt / b.r; if (b.y > scrollY + view * 1.4 || b.x < -80 || b.x > W + 80) balls_.splice(i, 1);
  }
  return balls_.length;
};

// With nobody about for a while the field holds still too: a light app's page shouldn't keep a graphics card warm.
const REST = 150_000; let thrown = still;
const run = now => {
  const inField = scrollY < spot.h && now - used < REST && !document.hidden, calm = inField && !leap && !small.v && !small.balls.length && !field.lively && scrollY < 2;
  if (calm && now - before < 30) { raf = requestAnimationFrame(run); return; }
  const dt = Math.min(.05, (now - before) / 1000 || .016); before = now; raf = 0; let busy = false, pull = 0; const was = s.head;
  // Small until you scroll. Then it springs off the hill, and its head goes on without the rest of it.
  const go = scrollY > 1 || s.head - s.tail > 1; leap = clamp(leap + (go ? dt / .26 : -dt / .42), 0, 1); if (leap > 0 && leap < 1) busy = true;
  if (inField || s.hide) { small.tick(dt, ease(leap), field.breeze, (x, y) => flies.near(x, y, 260)); flies.tick(dt, small.nose); if (!go || leap < 1) { s.tail = near_(small.root); if (leap < 1) s.head = s.tail; } if (small.v > 200) field.comb(small.x, lane(small.x), small.v * small.dir, 0, 40); }
  if (leap === 1) { const to = aim(); s.head += (to - s.head) * (1 - Math.exp(-dt * (s.head - s.tail < 1200 ? 5.5 : 7.5))); if (Math.abs(to - s.head) > .3) busy = true; else s.head = to; }
  s.hide = leap < 1 || s.head - s.tail < 1; if (inField) busy = true;
  if (!thrown && inField && now - born > 8500 && !leap) { thrown = true; small.toss(W * .5, scrollY - 30); }
  const by = s.head - was; s.walked += Math.abs(by); pull = by / dt / 60;
  if (pet.tick(dt, pull)) busy = true;
  { const from = toy.x, to = toy.want ?? toy.home; toy.vx += ((to - toy.x) * 60 - toy.vx * 11) * dt; toy.x += toy.vx * dt; toy.a += (toy.x - from) / toy.r; if (toy.y || toy.vy) { toy.vy += 2400 * dt; toy.y += toy.vy * dt; if (toy.y > 0) { toy.y = 0; toy.vy = toy.vy > 120 ? toy.vy * -.55 : 0; } } if (Math.abs(to - toy.x) > .3 || Math.abs(toy.vx) > 2 || toy.vy || toy.y) busy = true; }
  if (inField && !s.hide && Math.abs(by) > .5) for (let l = s.tail; l < Math.min(s.head, 6000); l += 40) { const q = pet.at(l), e = Math.exp(-(((s.head - l) / 700) ** 2)); if (e > .05 && q.y < spot.h) field.comb(q.x, q.y + 20, Math.cos(q.a) * by / dt * .3 * e, Math.sin(q.a) * by / dt * .3 * e, 52); }
  if (Math.abs(by) > .5) for (let l = Math.max(s.tail, s.head - 2600); l < s.head + 40 * s.u; l += 46) { const q = pet.at(Math.min(l, s.head)), v = by / dt * .35; if (q.y < scrollY - 120 || q.y > scrollY + view + 120) continue; for (const k of [-1, 1]) earth?.comb(q.x - Math.sin(q.a) * k * T_(), q.y + Math.cos(q.a) * k * T_(), Math.cos(q.a) * v, Math.sin(q.a) * v, 46); }
  if (heads?.tick(dt)) busy = true;
  if (fly(dt)) busy = true; if (flooding?.(now)) busy = true;
  after(); draw(); if (scrollY < spot.h) scene(dt); if (busy && !raf) raf = requestAnimationFrame(run);
};
const scene = dt => { const c = $(".dog"); field.paint(dt, c, parseFloat(c.style.transform.slice(11)) || 0, c.k, s.hide ? [-1e4, 0, 0, 0] : (q => { const u = pet.unit(s.head); return [q.x + Math.cos(q.a) * 24 * u, q.y + Math.sin(q.a) * 24 * u, 62 * u, 20 * u]; })(pet.point(s.head)), g => flies.paint(g)); };
/// The length along the crest at x.
const near_ = x => { const p = pet.path; let k = 0, best = 1e9; for (let i = 0; i * STEP < p.at.crest; i++) { const q = Math.abs(p.xs[i] - x); if (q < best) { best = q; k = i; } } return k * STEP; };
const T_ = () => THICK * s.u * .72;
const wake = () => { if (raf) return; if (still) { raf = requestAnimationFrame(() => { raf = 0; s.head = aim(); s.hide = scrollY < 2; draw(); if (scrollY < spot.h) scene(0); }); return; } before = performance.now(); raf = requestAnimationFrame(run); };
addEventListener("scroll", wake, { passive: true });
if (!still) { for (const k of ["pointermove", "pointerdown", "scroll", "keydown"]) addEventListener(k, () => { used = performance.now(); }, { passive: true, capture: true }); document.addEventListener("visibilitychange", () => wake()); }

if (!still) {
  // Brushing past the dog bends it, wherever on the page it is. It looks at the pointer, and shuts its eye when petted.
  const head = () => { const q = pet.point(s.head), f = 30 * s.u; return { x: q.x + Math.cos(q.a) * f, y: q.y + Math.sin(q.a) * f, a: q.a }; };
  addEventListener("pointermove", e => {
    const x = e.pageX, y = e.pageY, dt = ptr ? Math.max(4, e.timeStamp - ptr.t) / 1000 : 1, vx = ptr ? (x - ptr.x) / dt : 0, vy = ptr ? (y - ptr.y) / dt : 0; ptr = { x, y, t: e.timeStamp, on: ptr?.on }; if (Math.abs(vx) + Math.abs(vy) < 9000) { earth?.comb(x, y, vx, vy, 74); field.comb(x, y, vx, vy, 62); heads.touch(x, y, vx, vy, ptr); }
    if (s.hide) { const h = small.head(), d = Math.hypot(x - h[0], y - h[1]); if (y < spot.h) small.see(x, y); if (d < 70 * size0) small.wag(1.2); wake(); return; }
    const n = pet.near(x, y, THICK * s.u * .5 + 14); if (n && n.l < s.head - 20) { const side = vx * -Math.sin(n.a) + vy * Math.cos(n.a); if (Math.abs(side) > 40) { pet.hit(n.l, clamp(side * .35, -420, 420)); if (n.l - s.tail < 700) pet.wag(clamp(side, -200, 200)); } }
    const h = head(), far = Math.hypot(x - h.x, y - h.y); s.look = far < 620 && far > 30 ? clamp(Math.sin(Math.atan2(y - h.y, x - h.x) - h.a) * 9 * s.way * (Math.cos(Math.atan2(y - h.y, x - h.x) - h.a) > -.3 ? 1 : .3), -8, 8) : 0;
    const petted = far < 46 * s.u; if (petted && !s.petted) { s.earV += 160; if (s.head - s.tail < 4000) pet.wag(300); } s.petted = petted; s.blink = petted ? 1 : 0; wake();
  }, { passive: true });
  addEventListener("click", e => { if (e.target.closest("a, button, input, summary, details, .win, .court, .seg, .last") || String(getSelection())) return; if (s.hide && e.pageY < spot.h) { small.toss(e.pageX, e.pageY); thrown = true; wake(); } else toss(e.pageX, e.pageY); });
  setInterval(() => { if (document.hidden || s.hide || s.petted) return; const q = pet.at(s.head); if (q.y < scrollY || q.y > scrollY + view || q.x < 0 || q.x > W) return; s.blink = 1; if (Math.random() < .4) s.earV += 120; wake(); setTimeout(() => { s.blink = 0; wake(); }, 120); }, 3600);
  // At the end, the ball goes where the pointer goes and the dog gets longer or shorter to reach it.
  const lead = e => { toy.want = clamp(e.pageX, 130 * s.u, W - toy.r - 12); wake(); };
  end.addEventListener("pointermove", lead); end.addEventListener("pointerdown", e => { lead(e); if (!toy.y) toy.vy = -760; });
  for (const b of $$("[data-get] .btn")) b.addEventListener("pointerenter", () => { small.wag(1.6); pet.wag(320); s.earV += 200; wake(); });
}
place(); let tall = 0; new ResizeObserver(() => { const h = document.documentElement.scrollHeight; if (root.clientWidth !== W || innerHeight !== view && W >= 700 || h !== tall) { tall = h; place(); wake(); } }).observe(document.body);
addEventListener("resize", () => { if (W >= 700 && innerHeight !== view) { place(); wake(); } });
document.fonts?.ready.then(() => { place(); wake(); });
if (!still) document.body.classList.add("live");
wake();
