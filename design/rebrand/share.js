import { runner } from "./puppet.js";

// Watching someone's screen. Until the first frame is here the dog runs over their last preview, blurred; then the
// preview sharpens into the stream while the dog jumps, so nobody waits for an animation.
export const css = `
.ws{flex:1;min-height:0;margin:0 12px;border-radius:var(--r3);overflow:hidden;position:relative;background:#141614;color:#f3f4f3;isolation:isolate}
.ws>img{position:absolute;inset:0;width:100%;height:100%}.ws>.far{object-fit:cover;filter:blur(30px) brightness(.42) saturate(.9);transform:scale(1.12)}.ws>.near{object-fit:contain;transition:filter .48s var(--ease),opacity .3s ease-out}.ws.wait>.near{filter:blur(26px) brightness(.6);opacity:0}
.ws .w{position:absolute;inset:0;display:grid;place-content:center;justify-items:center;gap:14px;text-align:center;padding:24px;transition:opacity .2s ease-out}.ws .w .art{width:min(420px,70vw);height:min(210px,30vh);position:relative;color:var(--coatdark);transition:transform .26s var(--ease)}.ws .w p{margin:0;font-size:16px;line-height:22px;font-weight:600;transition:opacity .12s}.ws .w small{display:block;font-size:14px;line-height:20px;font-weight:400;color:#c9cdc9;min-height:20px}
.ws:not(.wait) .w p{opacity:0}.ws.done .w{opacity:0;pointer-events:none}.ws.done .w .art{transform:translateY(-14px)}
.ws .by{position:absolute;left:12px;bottom:12px;display:flex;align-items:center;gap:8px;font-weight:600;padding:6px 10px 6px 6px;border-radius:var(--r2);background:#0b0c0bb8}.ws .by b{font-size:11px;line-height:18px;padding:0 6px;border-radius:6px;background:var(--alert);color:#fff}
.wsp{display:flex;justify-content:center;gap:8px;padding:8px 12px 0;flex:none}.wsp>div{width:112px;height:64px;border-radius:var(--r2);background:var(--raise);display:grid;place-items:center;min-width:0;transition:box-shadow .12s}.wsp>div.talk{box-shadow:inset 0 0 0 2px var(--on)}
@media(max-width:900px){.wsp>div{width:auto;flex:1;height:56px}}
@media(prefers-reduced-motion:reduce){.ws *,.ws{transition:none!important}}`;

export function share(el, { later, still, av, call, people, wait = 4200 }) {
  const who = people.ode[0];
  el.querySelector(".tiles").outerHTML = `<div class="ws wait"><img class="far" src="/assets/demo/stream.jpg" alt=""><img class="near" src="/assets/demo/stream.jpg" alt="${who}’s screen, a game"><div class="w"><div class="art"></div><p role="status">Loading ${who}’s screen<small></small></p></div><span class="by">${av("ode", 24)}${who}<b>LIVE</b></span></div><div class="wsp">${call.map(k => `<div data-p="${k}" title="${people[k][0]}">${av(k, 40)}</div>`).join("")}</div>`;
  const box = el.querySelector(".ws"), dog = runner(box.querySelector(".art"), { tall: () => 150, at: s => [s.w / 2 - 51, 34], still });
  const go = () => {
    box.className = "ws wait"; dog.run({ away: 40 });
    later(() => { box.classList.remove("wait"); dog.land(() => box.classList.add("done")); if (still) box.classList.add("done"); }, wait);
  };
  go(); box.ondblclick = go;
  return { stop: dog.stop };
}
