import { PALETTES } from "./palettes.js";

// Every palette as the real window, by day and by night, so both modes can be judged side by side.
const WIDE = 980, TALL = 600;
export const css = `
.co{height:100%;overflow:auto;background:var(--page)}.co>div{max-width:1240px;margin:auto;padding:48px 32px 88px}.co h1{font-size:32px;line-height:38px;letter-spacing:-.015em;margin:0 0 6px;font-weight:700}.co h1+p{margin:0;color:var(--mute);font-size:16px;line-height:24px;max-width:62ch;text-wrap:pretty}
.co section{margin-top:56px}.co-top{display:flex;align-items:center;gap:14px;margin-bottom:16px}.co-top .icon{width:48px;flex:none}.co-top h2{font-size:22px;line-height:28px;margin:0;font-weight:700;letter-spacing:-.01em}.co-top p{margin:0;color:var(--mute);font-size:14px;line-height:20px}.co-top>div{flex:1;min-width:0}
.co-two{display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:20px}.co-one{border-radius:var(--r3);overflow:hidden;position:relative;background:var(--page);color:var(--ink)}.co-one:after{content:"";position:absolute;inset:0;border-radius:inherit;box-shadow:inset 0 0 0 1px var(--line);pointer-events:none}
.co-win{overflow:hidden;height:calc(var(--h)*var(--k)*1px)}.co-win>.app{width:calc(var(--w)*1px);height:calc(var(--h)*1px);transform:scale(var(--k));transform-origin:0 0;background:var(--side)}
.co-set{display:flex;align-items:center;gap:12px 20px;padding:14px 18px 16px;font-size:14px;border-top:1px solid var(--line)}.co-set .sw{width:auto;min-height:0;gap:0}.co-set .sw i{display:block}.co-set .pic2{display:flex;align-items:flex-end;margin-left:auto;gap:2px}.co-set .pic2 svg{display:block;height:46px;color:var(--dogink)}.co-set .pic2 i{width:20px;height:20px;border-radius:50%;background:var(--thing);margin-bottom:3px}.co-set .new{min-width:18px;height:18px;border-radius:9px;background:var(--alert);color:#fff;font-size:12px;line-height:18px;text-align:center;padding:0 5px;font-weight:700}
@media(max-width:900px){.co>div{padding:28px 16px 56px}.co h1{font-size:26px;line-height:32px}.co-two{grid-template-columns:minmax(0,1fr);gap:14px}.co section{margin-top:44px}.co-set{gap:12px 14px;padding-inline:14px}.co-set .pic2,.co-set .btn:not(.pri){display:none}}
`;

export function colours(el, ctx, { icon, dog }) {
  const shell = ctx.shell(), use = k => k === ctx.hue(), box = ctx.small ? [430, 560] : [WIDE, TALL];
  const one = (k, t) => `<div class="co-one" data-dir="waffle" data-hue="${k}" data-theme="${t}" role="img" aria-label="${PALETTES[k].name}, ${t === "light" ? "day" : "night"}"><div inert><div class="co-win">${shell}</div>
    <div class="co-set"><span class="btn pri">Join Kitchen</span><span class="btn">Not now</span><span class="sw" aria-checked="true"><i></i></span><span class="at">@You</span><span class="new">3</span><span class="pic2">${dog}<i></i></span></div></div></div>`;
  const row = k => { const p = PALETTES[k]; return `<section><div class="co-top"><span class="icon">${icon(p.inks)}</span><div><h2>${p.name}</h2><p>${p.says[0]} and ${p.says[1].toLowerCase()}</p></div><button class="btn" data-use="${k}"></button></div><div class="co-two">${one(k, "light")}${one(k, "dark")}</div></section>`; };
  el.innerHTML = `<div class="co" style="--w:${box[0]};--h:${box[1]}"><div><h1>Colours</h1><p>The three you kept, rebuilt, then five new ones. Day and night are each picked on their own, down to the greys.</p>${Object.keys(PALETTES).map(row).join("")}</div></div>`;
  const page = el.firstElementChild, wins = [...page.querySelectorAll(".co-win")];
  const fit = () => page.style.setProperty("--k", wins[0].clientWidth / box[0]), watch = new ResizeObserver(fit); watch.observe(wins[0]); fit();
  for (const w of wins) { w.querySelector(".home").innerHTML = icon(PALETTES[w.closest("[data-hue]").dataset.hue].inks); w.querySelector("[data-c=general]")?.classList.add("sel"); const feed = w.querySelector(".feed"), at = feed?.querySelector(".wf-new"); if (at) feed.scrollTop = at.offsetTop - feed.offsetTop - box[1] * .3; }
  const mark = () => page.querySelectorAll("[data-use]").forEach(b => { const on = use(b.dataset.use); b.textContent = on ? "In use" : `Use ${PALETTES[b.dataset.use].name}`; b.disabled = on; }); mark();
  page.addEventListener("click", e => { const b = e.target.closest("[data-use]"); if (b) { ctx.setHue(b.dataset.use); mark(); } });
  return { stop() { watch.disconnect(); } };
}
