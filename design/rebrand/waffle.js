import { draw, icon as tile, outline } from "./dogs.js";
import { stageDog, runner } from "./puppet.js";
import { word } from "./word.js";
import { share, css as shareCss } from "./share.js";
import { gallery, empty, css as artCss } from "./art.js";
import { onboard, css as onboardCss } from "./onboard.js";
import { colours, css as coloursCss } from "./colours.js";
import { PALETTES as HUES } from "./palettes.js";

let hue = "ball";
const root = document.documentElement, ink = () => HUES[hue].inks;
const app = ([bg, c], small, move) => tile(c, bg, small, move);
const flat = x => ({ x, y: 36, bend: Math.min(.25, 62 / x) });
const level = (x, h) => draw({ ...flat(x), box: `4 24 ${x + 92} 74`, attr: `height="${h}" style="aspect-ratio:${x + 92}/74"` });

const css = Object.entries(HUES).flatMap(([k, h]) => ["light", "dark"].map(t => {
  const { dog, ...p } = h[t], day = t === "light", wash = n => `color-mix(in srgb,${p.ink} ${n}%,transparent)`;
  const roles = { ...p, tile: h.inks[0], coat: h.inks[1], dogink: dog, coatdark: h.dark.dog, knob: day ? "#fff" : p.onfill, wash: wash(day ? 6 : 7), wash2: wash(day ? 11 : 12), line: wash(day ? 10 : 9) };
  return `[data-dir=waffle][data-hue=${k}][data-theme=${t}],.wf-t[data-hue=${k}] [data-t=${t}]{${Object.entries(roles).map(([r, v]) => `--${r}:${v}`).join(";")}}`;
})).join("\n") + shareCss + artCss + onboardCss + coloursCss + `
[data-dir=waffle]{--ui:"Figtree";--r1:10px;--r2:14px;--r3:20px}
[data-dir=waffle] .word svg{display:block}[data-dir=waffle] .step .word{margin-bottom:32px}
[data-dir=waffle] .ch.sel{background:var(--tint);color:var(--aink);font-weight:600}[data-dir=waffle] .ch.sel svg{color:inherit}
[data-dir=waffle] .sw[aria-checked=true] i{background:var(--mark)}[data-dir=waffle] .sw[aria-checked=true] i:after{background:var(--knob)}[data-dir=waffle] :focus-visible{outline-color:var(--mark)}
[data-dir=waffle] .home svg{width:44px;height:44px}[data-dir=waffle] .home{box-shadow:none}
.wf-stage{position:absolute;inset:0;width:100%;height:100%;display:block}
.wf-hero,[data-dir=waffle] .run .toy,.wf-launch{background:var(--tile);color:var(--coat);position:relative;overflow:hidden}
.wf-hero{height:min(60vh,540px);touch-action:pan-y}
.wf-new{display:flex;align-items:center;gap:7px;height:32px;margin:22px 16px 10px;color:var(--alert)}.wf-new .wave{flex:1;min-width:0;height:20px;overflow:hidden}.wf-new .wave svg{display:block;height:20px;width:2400px}.wf-new .wave.l svg{margin-left:calc(100% - 2400px);transform:scaleX(-1)}
.wf-badge{position:relative;flex:none;height:48px;margin-top:-7px}.wf-badge svg{display:block;height:100%;overflow:visible}.wf-badge b{position:absolute;left:0;top:0;color:#fff;font-size:12px;line-height:16px;font-weight:700;white-space:nowrap;font-variant-numeric:tabular-nums}
.vc .wf-bars{display:flex;align-items:flex-end;gap:2px;height:16px;flex:none;margin:0 2px 0 4px}.wf-bars i{width:4px;border-radius:1.3px;background:var(--on);transition:opacity .16s}.wf-bars i:nth-child(1){height:25%}.wf-bars i:nth-child(2){height:50%}.wf-bars i:nth-child(3){height:75%}.wf-bars i:nth-child(4){height:100%}.wf-bars.dim i{opacity:.25}
[data-dir=waffle] .typing .t{width:47px;height:20px}.wf-paws{color:var(--dogink)}.wf-paws g>g{transform-box:fill-box;transform-origin:center;animation:wf-pad 1.4s ease-out infinite backwards}.wf-paws>g:nth-child(2)>g{animation-delay:.22s}.wf-paws>g:nth-child(3)>g{animation-delay:.44s}.typing:not(.on) .wf-paws g>g{animation:none}@keyframes wf-pad{0%{opacity:.2;transform:scale(1.18)}9%{opacity:1;transform:none}52%{opacity:1}80%,100%{opacity:.2}}
.wf-launch{height:100%;display:block;width:100%;cursor:pointer}.wf-launch .wf-name{position:absolute;left:0;right:0;top:69%;display:grid;justify-items:center;gap:18px;color:var(--coat)}.wf-launch small{font-size:19px;line-height:26px;font-weight:700}.wf-launch .wf-name>*{animation:wf-up .5s cubic-bezier(.23,1,.32,1) .55s backwards}.wf-launch .wf-name>small{animation-delay:.75s}@keyframes wf-up{from{opacity:0;transform:translateY(14px)}}
.wf-off{position:absolute;inset:0;z-index:5;background:var(--page);display:grid;place-content:center;justify-items:center;text-align:center;gap:18px;padding:24px;animation:wf-in .18s ease-out}.wf-off.gone{opacity:0;transition:opacity .2s ease-out;pointer-events:none}.wf-off .art{width:min(460px,86vw);height:230px;position:relative;color:var(--dogink)}.wf-off .say{min-height:96px;max-width:380px}.wf-off h2{all:unset;display:block;font-size:18px;line-height:24px;font-weight:650;text-wrap:balance}.wf-off p{margin:6px 0 0;color:var(--mute);text-wrap:pretty}@keyframes wf-in{from{opacity:0}}
.wf-none{flex:1;display:grid;place-content:center;justify-items:center;text-align:center;gap:6px;padding:24px 24px 72px}.wf-none .wa{width:260px;max-width:100%}.wf-none h2{margin:14px 0 0;font-size:20px;line-height:26px;font-weight:700;max-width:26ch;text-wrap:balance}.wf-none p{margin:0 0 14px;color:var(--mute);max-width:36ch}
.wf-hues{display:flex;gap:9px;padding-left:4px}.wf-hues button{width:26px;height:26px;border-radius:50%;box-shadow:0 0 0 2px var(--side)}.wf-hues [aria-pressed=true]{box-shadow:0 0 0 2px var(--side),0 0 0 4px var(--ink)}
.wf-brand{height:100%;overflow:auto;background:var(--page)}.wf-brand section{max-width:1160px;margin:auto;padding:56px 32px 72px}.wf-brand h2{font-size:24px;line-height:30px;letter-spacing:-.01em;margin:72px 0 6px;font-weight:700}.wf-brand h2+p{margin:0 0 24px;color:var(--mute);font-size:16px;line-height:24px;max-width:60ch;text-wrap:pretty}
.wf-lead{display:grid;grid-template-columns:auto 1fr;gap:20px 72px;align-items:center}.wf-lead .lock{color:var(--dogink)}.wf-lead p{font-size:20px;line-height:30px;margin:0;max-width:44ch}
.wf-marks{display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:20px}.wf-marks figure{margin:0;border-radius:var(--r3);background:var(--raise);display:flex;flex-direction:column}.wf-marks .show{flex:1;display:flex;align-items:center;justify-content:center;gap:24px;min-height:300px;padding:28px;flex-wrap:wrap}.wf-marks figcaption{padding:0 20px 18px;color:var(--mute)}.wf-marks figcaption b{color:var(--ink);display:block;font-size:16px}.wf-marks .whole{color:var(--dogink)}.wf-sm{display:flex;flex-direction:column;gap:16px;align-items:center}
.wf-roles{display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:16px}.wf-roles>div{border-radius:var(--r3);background:var(--page);color:var(--ink);padding:18px 20px 20px;box-shadow:inset 0 0 0 1px var(--line)}.wf-roles h3{margin:0 0 14px;font-size:16px;line-height:24px}.wf-roles ul{list-style:none;margin:0;padding:0;display:grid;grid-template-columns:repeat(auto-fill,minmax(128px,1fr));gap:12px 16px}.wf-roles li{display:flex;align-items:center;gap:10px;font-size:13px;line-height:18px;min-width:0}.wf-roles i{width:34px;height:34px;border-radius:10px;flex:none;box-shadow:inset 0 0 0 1px var(--line)}.wf-roles small{display:block;color:var(--mute);font-size:12px;line-height:16px;font-variant-numeric:tabular-nums}.wf-to{margin-top:20px}
.wf-row{display:flex;flex-wrap:wrap;gap:18px}.wf-row .icon{width:84px}.wf-row img{width:100%;height:100%;display:block}
@media(max-width:1100px){[data-dir=waffle] .bar #views{order:3;width:100%}}
@media(max-width:900px){.wf-lead,.wf-marks{grid-template-columns:minmax(0,1fr)}.wf-brand section{padding:36px 16px 56px}.wf-hero{height:42vh}.wf-roles{grid-template-columns:minmax(0,1fr)}.wf-row{gap:12px}.wf-row .icon{width:calc((100% - 60px)/6)}.wf-marks .show{min-height:220px}}
`;

const ROLES = [["side", "Sidebar"], ["page", "Page"], ["raise", "Raised"], ["ink", "Text"], ["mute", "Quiet text"], ["fill", "Button"], ["onfill", "Button text"], ["tint", "Chosen row"], ["aink", "Accent text"], ["mark", "Switches"], ["thing", "In pictures"], ["on", "Online"], ["alert", "Alert"], ["link", "Links"]];
const NEAR = ["Discord", "GitHub", "Bear", "Bluesky", "Spotify"];
const box = (svg, w) => `<span class="icon" style="width:${w}px">${svg}</span>`;

// A quick flap of the ear on the icon in the rail, back to rest by itself.
function flap(svg) {
  if (svg.dataset.busy || matchMedia("(prefers-reduced-motion: reduce)").matches) return;
  svg.dataset.busy = 1; const from = performance.now(), inks = ink();
  const step = now => { const t = (now - from) / 620; if (t >= 1 || !svg.isConnected) { delete svg.dataset.busy; if (svg.isConnected) svg.innerHTML = inner(app(inks)); return; } const a = Math.sin(t * Math.PI * 3) * (1 - t) ** 1.4; svg.innerHTML = inner(app(inks, false, { ear: a * 20, nod: -a * 4 })); requestAnimationFrame(step); };
  requestAnimationFrame(step);
}
const inner = s => s.slice(s.indexOf(">") + 1, s.lastIndexOf("</svg>"));
document.addEventListener("pointerover", e => { const h = e.target.closest?.(".home,[data-flap]"); if (h && !h.contains(e.relatedTarget) && root.dataset.dir === "waffle") flap(h.querySelector("svg")); });

// Three prints, one after the other, walking towards the name.
const PAW = "M0 1.600c-3.500 0-6.700 2.900-6.700 6.200 0 2.400 1.800 3.700 3.900 3.700 1.100 0 1.900-.5 2.800-.5s1.700.5 2.800.5c2.100 0 3.900-1.300 3.900-3.700 0-3.300-3.200-6.200-6.700-6.200z", TOES = [[-8.600, 1.200, -26], [-3.300, -4.600, -8], [3.300, -4.600, 8], [8.600, 1.200, 26]];
const paws = () => `<svg class="wf-paws" viewBox="0 0 80 34" fill="currentColor">${[0, 1, 2].map(i => `<g transform="translate(${11 + i * 27} ${i % 2 ? 24 : 10}) rotate(90)"><g><path d="${PAW}"/>${TOES.map(([x, y, a]) => `<ellipse cx="${x}" cy="${y}" rx="2.500" ry="3.500" transform="rotate(${a} ${x} ${y})"/>`).join("")}</g></g>`).join("")}</svg>`;

// The unread line: Waffle's wave either side of a badge, and the badge is the dog, as long as its label needs.
const WAVE = (() => { let d = "M0 10"; for (let x = 1; x <= 2400; x++) d += `L${x} ${(10 - 1.6 * Math.min(1, x / 6) * Math.sin(x / 9 * 2 * Math.PI)).toFixed(2)}`; return `<svg viewBox="0 0 2400 20" preserveAspectRatio="none"><path d="${d}" fill="none" stroke="currentColor" stroke-width="1.25"/></svg>`; })();
const pen = document.createElement("canvas").getContext("2d");
function badge(label) {
  pen.font = '700 12px Figtree, system-ui'; const k = 48 / 70, wide = pen.measureText(label).width, x = (wide + 28) / k - 48;
  return `<span class="wf-badge" data-x="${x}"><svg viewBox="4 32 ${x + 92} 70" style="width:${(x + 92) * k}px"><path fill="currentColor" d="${outline({ x, y: 36, bend: .12, eye: 3.4 })}"/></svg><b style="transform:translate(${(x / 2 + 43) * k}px,${42 * k}px) translate(-50%,-50%) rotate(1.500deg)">${label}</b></span>`;
}
// It says hello once when the channel opens.
function wag(el) {
  const p = el?.querySelector("path"), x = +el?.dataset.x; if (!p || matchMedia("(prefers-reduced-motion: reduce)").matches) return;
  const from = performance.now() + 260, step = now => { const t = Math.max(0, (now - from) / 1100), a = Math.min(1, t * 6) * Math.max(0, 1 - t) ** 1.5; if (!el.isConnected) return; p.setAttribute("d", outline({ x, y: 36, bend: .12, eye: 3.4, tail: 14 * a * Math.sin(t * 34), ear: 9 * a * Math.sin(t * 17) })); if (t < 1) requestAnimationFrame(step); };
  requestAnimationFrame(step);
}

export default {
  name: "Waffle", idea: "", weak: "", line: "", type: "", swatch: [],
  layout: "split", views: { brand: "Brand", start: "First run", launch: "Launch", offline: "Reconnecting", colours: "Colours", chat: "Chat", friends: "Friends", call: "Voice call", share: "Screen share", art: "Pictures" },
  css,
  icon: () => ["full", app(ink())],
  mark: () => app(ink()),
  heroBg: () => ink()[0],
  word: h => word(h === 26 ? 30 : h),
  hero: () => ({ stop() {} }),
  picks: () => `<div class="wf-hues" role="group" aria-label="Colour">${Object.entries(HUES).map(([k, { name, inks: [a, b] }]) => `<button data-pick="${k}" aria-pressed="${k === hue}" aria-label="${name}" title="${name}" style="background:linear-gradient(135deg,${a} 50%,${b} 50%)"></button>`).join("")}</div>`,
  pick(k) { if (HUES[k]) hue = k; root.dataset.hue = hue; },
  state: () => hue, inks: ink, hues: () => Object.entries(HUES).map(([k, h]) => [k, h.name, h.inks]), onboard,

  // The dog's nose goes where the pointer goes; its tail stays put, so the body is as long as it needs to be.
  brand(el, near, ctx) {
    const [bg, c] = ink(), h = HUES[hue];
    el.innerHTML = `<div class="wf-brand"><div class="wf-hero"></div><section>
      <div class="wf-lead"><div class="lock">${word(92)}</div><p>Waffle is a very long dog. To waffle is to talk on and on, so the dog goes on and on too.</p></div>
      <h2>The logo</h2><p>Up close for the app icon, and the whole dog everywhere bigger.</p>
      <div class="wf-marks"><figure><div class="show"><span class="icon" data-flap style="width:196px">${app(ink())}</span><div class="wf-sm">${box(app(ink()), 64)}${box(app(ink(), true), 32)}${box(app(ink(), true), 16)}</div></div><figcaption><b>App icon</b>Shown at 196, 64, 32 and 16 pixels</figcaption></figure>
      <figure><div class="show whole">${draw({ attr: 'width="230" height="230"' })}</div><figcaption><b>The whole dog</b>One colour, for launch, first run and empty screens</figcaption></figure></div>
      <h2>${h.name}</h2><p>${h.says[0]} is the tile, ${h.says[1].toLowerCase()} is the dog. Day and night each have their own set.</p>
      <div class="wf-roles">${[["light", "Day"], ["dark", "Night"]].map(([t, n]) => `<div data-dir="waffle" data-hue="${hue}" data-theme="${t}"><h3>${n}</h3><ul>${ROLES.map(([r, say]) => `<li><i style="background:${h[t][r]}"></i><span>${say}<small>${h[t][r]}</small></span></li>`).join("")}</ul></div>`).join("")}</div>
      <button class="btn wf-to" data-v="colours">Compare all ${Object.keys(HUES).length} palettes</button>
      <h2>Next to other apps</h2><p>Their real icons, at the size they sit in the Dock.</p>
      <div class="wf-row">${NEAR.map((n, i) => (i === 2 ? box(app(ink()), 84) : "") + `<span class="icon"><img src="${near[n]}" alt="${n}"></span>`).join("")}</div>
    </section></div>`;
    const hero = el.querySelector(".wf-hero"), dog = stageDog(hero, { tall: () => 132, x: s => Math.max(8, s.w * .06), y: () => 24, still: ctx.still }), off = new AbortController();
    const rest = () => dog.to({ hx: Math.max(0, (dog.size.w - 2 * dog.size.x - 100) * .74), hy: 0, bend: .8 });
    dog.onfit = rest; ctx.later(() => { rest(); dog.wag(4); }, 350); dog.blinks();
    hero.addEventListener("pointermove", e => { const b = hero.getBoundingClientRect(), { u, x, y, w } = dog.size, px = (e.clientX - b.left) / u - x - 84, py = (e.clientY - b.top) / u - y - 17; dog.to({ hx: Math.max(0, Math.min(w - x - 98, px)), hy: Math.max(-14, Math.min(36, py)), bend: py > 14 ? .45 : .8 }); }, { signal: off.signal });
    hero.addEventListener("pointerleave", rest, { signal: off.signal });
    hero.addEventListener("pointerdown", () => dog.wag(4).kick({ ear: 420, paw: -200 }), { signal: off.signal });
    return { stop() { dog.stop(); off.abort(); } };
  },

  colours: (el, ctx) => colours(el, ctx, { icon: app, dog: level(26, 46) }),

  // It runs for as long as Waffle is loading, and leaps into the logo when there's something to open.
  launch(el, ctx) {
    el.innerHTML = `<button class="wf-launch" aria-label="Play the launch again"><span class="wf-name">${word(54)}<small role="status"></small></span></button>`;
    const box = el.firstElementChild, say = box.querySelector("small"), dog = runner(box, { tall: a => Math.max(250, 196 / a), at: s => [s.w / 2 - 51, s.h * .6 - 105], still: ctx.still });
    let turn = 0; const go = () => { const me = ++turn, at = (ms, f) => ctx.later(() => me === turn && f(), ms); say.textContent = "Signing in…"; dog.run({ away: dog.size.w / 2 + 100 }); at(1500, () => say.textContent = "Loading your servers…"); at(4200, () => { say.textContent = "Opening Waffle…"; dog.land(); }); };
    go(); box.onclick = go;
    return { stop: dog.stop };
  },

  // Offline, over the whole window: the same run until the connection is back.
  offline(el, ctx) {
    const box = document.createElement("div"); box.className = "wf-off";
    box.innerHTML = `<div class="art"></div><div class="say" role="status"><h2 class="wait">Connecting…</h2><p></p></div>`; el.append(box);
    const app = el.querySelector(".app"), [h, p] = box.querySelectorAll("h2,p"); app.inert = true;
    const dog = runner(box.firstElementChild, { tall: () => 168, at: s => [s.w / 2 - 51, 42], still: ctx.still }).run();
    ctx.later(() => { h.textContent = "Looks like we’re having trouble connecting…"; p.textContent = "Check your internet connection. Waffle keeps trying and picks up where you left off."; }, 4500);
    ctx.later(() => dog.land(() => ctx.later(() => { box.classList.add("gone"); app.inert = false; ctx.later(() => { dog.stop(); box.remove(); }, 220); }, 420)), 9000);
    return { stop: dog.stop };
  },

  share, art: gallery,
  typing: paws,
  fresh: n => `<div class="wf-new missed" role="separator" aria-label="${n} new messages"><span class="wave l">${WAVE}</span>${badge(n > 99 ? "99+ new" : `${n} new`)}<span class="wave">${WAVE}</span></div>`,
  chat(el) { wag(el.querySelector(".wf-badge")); },
  dock: ctx => `<span class="wf-bars ${ctx.linking() ? "dim" : ""}" role="img" aria-label="${ctx.linking() ? "Connecting" : "Good connection"}"><i></i><i></i><i></i><i></i></span>`,
  talk(set, ctx) { if (!ctx.linking()) document.querySelector(".wf-bars.dim")?.classList.remove("dim"); },
  // The words and the picture the app already pairs up, from the same list as the Pictures page.
  nobody(el) { el.innerHTML = empty("pending");
  },
};
