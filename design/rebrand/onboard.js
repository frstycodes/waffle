import { icon as tile } from "./dogs.js";
import { puppet } from "./puppet.js";
import { word } from "./word.js";

// First run. The window you're setting up is next to the questions: it zooms to whatever is being changed, and when
// you're done it grows into the app, the same nodes and all. The dog lies along its top edge, longer with every step.
const SIZES = [12, 14, 15, 16, 18, 20, 24], NAME = "Robin", ICON = "/design/rebrand/";
const WALLS = [["dogs", "Dogs", `url(${ICON}wallpaper-dogs.svg)`], ["dots", "Dots", "url(/assets/wallpapers/dots.svg)"], ["lattice", "Lattice", "url(/assets/wallpapers/lattice.svg)"], ["none", "None", "none"]];
const MICS = ["MacBook Pro Microphone", "AirPods Pro", "Shure MV7+ (USB audio interface)"], OUTS = ["MacBook Pro Speakers", "AirPods Pro", "LG UltraFine Display Audio"];
const kept = { step: 0, way: "qr", who: "", mode: "", mic: 0, out: 0, desktop: true, sounds: true, friend: false, badge: true, ptt: false, key: "V", iso: true };

const VARS = ["page", "side", "raise", "tile", "coat", "fill", "fill2", "onfill", "tint", "aink", "dogink", "ink", "mute", "thing"];
export const css = `
${VARS.map(v => `@property --${v}{syntax:"<color>";inherits:true;initial-value:transparent}`).join("")}
:root.easing{transition:${VARS.map(v => `--${v} .26s cubic-bezier(.23,1,.32,1)`).join(",")}}
[data-dir=waffle] .main{isolation:isolate}[data-dir=waffle] .main:has(>.feed):before{content:"";position:absolute;inset:52px 0 0;z-index:-1;background:var(--ink);opacity:.05;-webkit-mask:var(--wall) 0 0/360px;mask:var(--wall) 0 0/360px;pointer-events:none}[data-dir=waffle][data-theme=dark] .main:before{opacity:.04}
${WALLS.map(([k, , u]) => `[data-wall=${k}]{--wall:${u}}`).join("")}[data-wall=none] .main:before{display:none}
[data-dir=waffle] .msg p{font-size:var(--msg,16px);line-height:1.44}
[data-space=compact] .msg{margin-top:4px;padding-block:3px}[data-space=compact] .msg.more{margin-top:0;padding-block:1px}[data-space=compact] .ch{min-height:28px}[data-space=compact] .vm{min-height:26px}[data-space=spacious] .msg{margin-top:18px;padding-block:8px}[data-space=spacious] .msg.more{margin-top:2px;padding-block:3px}[data-space=spacious] .ch{min-height:40px}[data-space=spacious] .vm{min-height:34px}
.vm.mine .face{box-shadow:0 0 0 2px var(--side),0 0 0 4px var(--on);border-radius:50%}
.ob{position:relative;height:100%;overflow:hidden;background:var(--page);--col:clamp(380px,36%,440px)}
.ob-panel{position:absolute;inset:0 12px 12px var(--col);border-radius:var(--r3);background:var(--tile)}
.ob-side{position:absolute;inset:0 auto 0 0;width:var(--col);padding:28px 36px 36px;display:grid;grid-template-rows:auto minmax(0,1fr) auto;gap:20px;transition:transform .3s cubic-bezier(.77,0,.175,1),opacity .16s ease-out}
.ob-side>header{display:flex;align-items:center;justify-content:space-between;height:40px}.ob-side .word svg{display:block}
.ob-quiet{height:32px;padding:0 10px;margin-right:-10px;border-radius:var(--r1);color:var(--mute);font-weight:600;transition:background .15s,opacity .15s}.ob-quiet:hover{background:var(--wash)}.ob [hidden]{display:block;visibility:hidden}
.ob-body{position:relative;min-height:0;margin:0 -12px;padding:clamp(12px,7vh,64px) 12px 28px;overflow:auto;scrollbar-width:none;outline:0;-webkit-mask:linear-gradient(#000 calc(100% - 28px),#0000);mask:linear-gradient(#000 calc(100% - 28px),#0000)}
.ob-body h1{font-size:32px;line-height:38px;letter-spacing:-.02em;margin:0 0 6px;font-weight:700;text-wrap:balance;outline:0;overflow-wrap:anywhere}.ob-body h1+p{font-size:16px;line-height:24px;color:var(--mute);margin:0 0 28px;text-wrap:pretty}
.ob-side>footer{display:grid;grid-template-columns:1fr auto 1fr;align-items:center;height:40px}.ob-side>footer .btn:first-child{justify-self:start}.ob-side>footer .btn:last-child{justify-self:end}.ob-n{white-space:nowrap;color:var(--mute);font-variant-numeric:tabular-nums;font-size:13px}
.ob h2{font-size:14px;line-height:20px;font-weight:600;margin:0 0 8px;display:flex;justify-content:space-between}.ob h2 small{font-weight:400;font-size:13px;color:var(--mute);font-variant-numeric:tabular-nums}.ob section+section{margin-top:26px}.ob section+section:has(>.sw){margin-top:14px}
.ob-pick{display:grid;grid-auto-flow:column;grid-auto-columns:minmax(0,1fr);gap:8px}.ob-pick button{border-radius:var(--r2);padding:6px 6px 8px;text-align:center;font-size:13px;line-height:18px;font-weight:600;color:var(--mute);transition:background .15s,color .15s}.ob-pick button:hover{background:var(--wash)}.ob-pick [aria-checked=true]{background:var(--wash2);color:var(--ink)}.ob-pick button>span:first-child{display:block;border-radius:10px;overflow:hidden;margin-bottom:7px;position:relative;box-shadow:inset 0 0 0 1px var(--line)}.ob-pick button:active>span:first-child{transform:scale(.97)}
.ob-mini{position:absolute;inset:0;display:grid;grid-template-columns:12% 30% 1fr;background:var(--side)}.ob-mini i{display:block;border-radius:3px;height:5px;background:var(--mute);opacity:.45;margin:0 6px 5px 5px}.ob-mini>b{padding:8px 0 0 3px}.ob-mini>b i{width:6px;height:6px;margin:0 0 4px}.ob-mini>span{padding-top:8px}.ob-mini>span i:first-child{background:var(--tint);opacity:1;height:9px}.ob-mini>em{background:var(--page);border-radius:6px 0 0 0;margin-top:5px;padding-top:9px}.ob-mini>em i{margin-left:8px}.ob-mini>em i:last-child{background:var(--fill);opacity:1;width:34%;height:9px;margin-top:9px}
.ob-pick[data-set=hue]{grid-auto-flow:row;grid-template-columns:repeat(4,minmax(0,1fr));gap:6px 8px}.ob-pick[data-set=hue] button{padding:8px 4px;display:grid;align-content:start}.ob-pick[data-set=hue] .ob-ic{width:min(56px,100%);margin-inline:auto;border-radius:27%}.ob-pick .ob-th{height:74px}.ob-pick .ob-ic svg{display:block;width:100%;aspect-ratio:1}.ob-pick .ob-wa{height:64px;background:var(--page)}.ob-pick .ob-wa:before{content:"";position:absolute;inset:0;background:var(--ink);opacity:.3;-webkit-mask:var(--w) 50% 50%/190px;mask:var(--w) 50% 50%/190px}.ob-pick .ob-wa.none:before{display:none}
.ob-seg{display:grid;grid-auto-flow:column;grid-auto-columns:1fr;background:var(--wash);border-radius:var(--r1);padding:3px;position:relative}.ob-seg button{height:30px;text-align:center;font-weight:600;color:var(--mute);position:relative;border-radius:8px}.ob-seg [aria-checked=true]{color:var(--ink)}.ob-seg:before{content:"";position:absolute;top:3px;bottom:3px;left:3px;width:calc((100% - 6px)/var(--n));border-radius:8px;background:color-mix(in oklab,var(--ink) 4%,var(--page));box-shadow:0 1px 3px #0003,0 0 0 .5px var(--line);transform:translateX(calc(100%*var(--i)));transition:transform .22s cubic-bezier(.23,1,.32,1)}[data-theme=dark] .ob-seg:before{background:color-mix(in oklab,var(--ink) 20%,var(--page))}
.ob-size{display:flex;align-items:center;gap:12px;font-weight:600}.ob-size>b:first-child{font-size:13px}.ob-size>b:last-child{font-size:22px;line-height:24px}.ob-bar{flex:1;position:relative;height:24px;--p:calc(var(--i)/6)}.ob-bar:before,.ob-bar:after{content:"";position:absolute;top:8px;height:8px;transition:width .16s cubic-bezier(.23,1,.32,1)}.ob-bar:before{left:0;width:max(0px,calc(var(--p)*(100% - 6px) - 4px));background:var(--mark);border-radius:4px 2.500px 2.500px 4px}.ob-bar:after{right:0;width:max(0px,calc((1 - var(--p))*(100% - 6px) - 4px));background:var(--wash2);border-radius:2.500px 4px 4px 2.500px}.ob-bar i{position:absolute;top:0;left:calc(var(--p)*(100% - 6px));width:6px;height:24px;border-radius:3px;background:var(--ink);transition:left .16s cubic-bezier(.23,1,.32,1)}.ob-bar input{position:absolute;inset:-6px 0;width:100%;height:36px;margin:0;opacity:0;cursor:pointer}.ob-bar:has(:focus-visible){outline:2px solid var(--aink);outline-offset:4px;border-radius:4px}
.ob .sw{min-height:52px;padding:7px 0;font-size:14px;line-height:20px}.ob .sw small{display:block;text-wrap:balance;font-size:13px;line-height:18px;color:var(--mute);font-weight:400}.ob .sw b{font-weight:600}.ob .sw:disabled{opacity:.45;cursor:default}.ob .sw i{flex:none}
.ob-sel{position:relative}.ob-sel>button{width:100%;height:36px;border-radius:var(--r1);background:var(--wash);padding:0 10px 0 12px;display:flex;align-items:center;gap:8px;transition:background .15s}.ob-sel>button:hover,.ob-sel [aria-expanded=true]{background:var(--wash2)}.ob-sel>button .ln{flex:1}.ob-sel>button svg{flex:none;color:var(--mute)}.ob-sel>button>svg:last-child{transition:transform .18s}.ob-sel [aria-expanded=true]>svg:last-child{transform:rotate(180deg)}
.ob-menu{position:absolute;left:0;right:0;top:42px;z-index:4;background:color-mix(in oklab,var(--ink) 4%,var(--page));border-radius:var(--r2);padding:6px;box-shadow:0 0 0 .5px var(--line),0 12px 32px #0000002e,0 2px 6px #0000001f;transform-origin:50% 0;animation:ob-open .16s cubic-bezier(.23,1,.32,1)}@keyframes ob-open{from{opacity:0;transform:scale(.97)}}.ob-menu button{display:flex;align-items:center;gap:8px;width:100%;height:34px;padding:0 10px;border-radius:9px}.ob-menu button:hover{background:var(--wash)}.ob-menu [aria-selected=true]{background:var(--wash2);font-weight:600}
.ob-mic{display:flex;align-items:center;gap:14px}.ob-meter{flex:1;display:flex;gap:3px;height:10px;border-radius:5px;overflow:hidden}.ob-meter i{flex:1;background:var(--wash2);border-radius:1.500px;transition:background .07s linear}.ob-meter i.on{background:var(--on)}
.ob-hint{min-height:28px;margin-top:8px;font-size:13px;line-height:28px;color:var(--mute);display:flex;align-items:center;gap:6px}.ob-hint kbd{font:600 13px/22px var(--ui),system-ui;color:var(--ink);background:var(--wash);border-radius:7px;min-width:26px;padding:0 7px;text-align:center;box-shadow:0 1.500px 0 var(--wash2)}.ob-hint button{color:var(--link);font-weight:600;padding:0 4px;border-radius:6px}
.ob-ways{margin-top:22px}.ob-f{scroll-margin:32px}.ob-f+.ob-f{margin-top:2px}.ob-f label{display:block;font-size:14px;line-height:20px;font-weight:600}.ob-f>div:has(>label){display:flex;justify-content:space-between;align-items:baseline;margin-bottom:6px}.ob-link{color:var(--link);font-weight:600;font-size:13px;line-height:20px;border-radius:6px}.ob-link:hover{text-decoration:underline;text-underline-offset:3px}
.ob-in{display:flex;align-items:center;height:40px;border-radius:var(--r1);background:var(--wash);box-shadow:inset 0 0 0 1px var(--line);transition:box-shadow .12s;cursor:text}.ob-in:focus-within{box-shadow:inset 0 0 0 1px color-mix(in srgb,var(--ink) 42%,transparent)}.ob-in input{flex:1;min-width:0;height:100%;border:0;outline:0;background:none;padding:0 12px;font-size:15px;color:var(--ink)}.ob-in .ib{width:28px;height:28px;margin-right:6px;color:var(--mute)}.ob-in .ib[aria-pressed=true]{color:var(--ink)}
.ob-er{min-height:26px;font-size:13px;line-height:18px;padding-top:4px;color:var(--oops)}.ob-bad .ob-in,.ob-bad .ob-code i{box-shadow:inset 0 0 0 1px var(--alert)}
.ob-f+.ob-link{margin-top:6px}.ob-code{position:relative;display:grid;grid-template-columns:repeat(var(--n),minmax(0,1fr));gap:8px;max-width:calc(var(--n)*52px)}.ob-code i{width:100%;height:52px;box-sizing:border-box;border-radius:var(--r1);background:var(--wash);box-shadow:inset 0 0 0 1px var(--line);display:grid;place-items:center;font:600 22px/1 var(--ui);font-variant-numeric:tabular-nums;transition:box-shadow .12s}.ob-code:focus-within i.now{box-shadow:inset 0 0 0 1.500px var(--mark)}.ob-code input{position:absolute;inset:0;width:100%;height:100%;opacity:0;cursor:text;font-size:16px}.ob-code.n8{gap:6px}.ob-code.n8 i{height:44px;font-size:18px}
.ob .qr{gap:20px}.ob .qr svg{width:148px;height:148px;box-shadow:0 0 0 1px var(--line)}.ob-hi{display:grid;justify-items:start;gap:18px}.ob-hi .av{border-radius:50%}.ob-wait{display:flex;align-items:center;gap:10px;color:var(--mute);font-size:16px;line-height:24px}.ob-ring{width:16px;height:16px;border-radius:50%;border:2.500px solid var(--wash2);border-top-color:var(--mark);animation:ob-spin .8s linear infinite;flex:none}@keyframes ob-spin{to{transform:rotate(1turn)}}
.ob-win,.ob-shade{position:absolute;left:0;top:0;transform-origin:0 0}.ob-win{background:var(--side)}.ob-shade{box-shadow:0 0 0 1px #0000001a,0 24px 60px #00000038,0 6px 16px #0000001f;background:var(--side)}
.ob-dog{position:absolute;inset:0;width:100%;height:100%;overflow:visible;pointer-events:none;color:var(--coat)}
.ob-toasts{position:absolute;right:28px;top:16px;width:min(330px,calc(100% - var(--col) - 48px));display:grid;gap:8px;pointer-events:none}.ob-toast{grid-row:1;display:flex;align-items:center;gap:11px;padding:11px 14px 11px 11px;border-radius:18px;background:color-mix(in oklab,var(--ink) 3%,var(--page));box-shadow:0 0 0 .5px var(--line),0 14px 36px #0000003d;font-size:13px;line-height:18px;transform:translateX(calc(100% + 60px));transition:transform .34s cubic-bezier(.23,1,.32,1)}.ob-toast.in{transform:none}.ob-toast+.ob-toast{grid-row:2}.ob-toast>span{width:38px;flex:none;border-radius:9px;overflow:hidden}.ob-toast>span svg{display:block;width:100%}.ob-toast>div{flex:1;min-width:0}.ob-toast strong{display:block}.ob-toast>svg{flex:none;color:var(--mute);transition:opacity .15s,transform .2s}.ob-toast.hush>svg{opacity:0;transform:scale(.6)}
.ob-dockicon{position:absolute;right:44px;bottom:36px;width:76px;transform:translateY(150px);transition:transform .34s cubic-bezier(.23,1,.32,1);pointer-events:none}.ob-dockicon.in{transform:none}.ob-dockicon>span{display:block;border-radius:19px;overflow:hidden;box-shadow:0 0 0 1px #ffffff2e,0 12px 28px #00000052}.ob-dockicon svg{display:block;width:100%}.ob-dockicon b{position:absolute;right:-8px;top:-8px;min-width:28px;height:28px;border-radius:14px;padding:0 7px;background:var(--alert);color:#fff;font-size:15px;line-height:28px;text-align:center;transition:transform .2s cubic-bezier(.23,1,.32,1),opacity .15s}.ob-dockicon.off b{transform:scale(.3);opacity:0}
.ob.done .ob-side{transform:translateX(-36px);opacity:0;pointer-events:none}
@media(max-width:900px){.ob-panel{inset:0 8px auto;height:36%}.ob-side{inset:36% 0 0;width:auto;padding:16px 20px 20px;gap:8px}.ob-side>header{height:32px}.ob-body{padding-top:12px}.ob-body h1{font-size:26px;line-height:32px}.ob-body h1+p{margin-bottom:18px;font-size:15px;line-height:22px}.ob-toasts{right:28px;top:74px;gap:6px;width:min(290px,calc(100% - 56px))}.ob-toast{padding:9px 12px 9px 9px}.ob-toast>span{width:32px}.ob-dockicon{width:46px;right:16px;top:calc(36% - 54px);bottom:auto;transform:scale(.6);opacity:0;transition:transform .2s cubic-bezier(.23,1,.32,1),opacity .15s}.ob-dockicon.in{opacity:1}.ob-dockicon b{min-width:22px;height:22px;line-height:22px;font-size:13px;padding:0 5px}.ob-shade{box-shadow:0 0 0 1px #0000001a,0 6px 18px #0000002e}.ob .qr svg{width:112px;height:112px;padding:10px}.ob.done .ob-side{transform:translateY(36px)}}`;

const radios = (name, label, now, opts, cls = "ob-pick") => `<div class="${cls}" role="radiogroup" aria-label="${label}" data-set="${name}" style="--n:${opts.length};--i:${Math.max(0, opts.findIndex(o => o[0] === now))}">${opts.map(([v, l, art = ""]) => `<button role="radio" data-val="${v}" aria-checked="${v === now}" tabindex="${v === now ? 0 : -1}">${art}<span>${l}</span></button>`).join("")}</div>`;
const mini = (t, extra = "") => `<span class="ob-mini" data-t="${t}" style="${extra}"><b><i></i><i></i><i></i></b><span><i></i><i></i><i></i></span><em><i style="width:62%"></i><i style="width:44%"></i><i></i></em></span>`;
const toggle = (k, name, says, off) => `<button class="sw" role="switch" data-flip="${k}" aria-checked="${kept[k]}" ${off ? "disabled" : ""}><span><b>${name}</b>${says ? `<small>${says}</small>` : ""}</span><i></i></button>`;

export function onboard(el, ctx) {
  const { prefs, still, later, ic } = ctx; kept.mode ||= ctx.theme;
  const mark = () => tile(ctx.inks()[1], ctx.inks()[0]);
  const select = (k, label, list, glyph) => `<section><h2 id="ob-${k}">${label}</h2><div class="ob-sel" data-sel="${k}"><button aria-haspopup="listbox" aria-expanded="false" aria-labelledby="ob-${k} ob-${k}v">${ic(glyph, 18)}<span class="ln" id="ob-${k}v">${list[kept[k]]}</span><svg width="12" height="12" viewBox="0 0 12 12" fill="none" stroke="currentColor" stroke-width="1.800" stroke-linecap="round" stroke-linejoin="round"><path d="M2.500 4.500 6 8l3.500-3.500"/></svg></button></div></section>`;
  const hint = () => kept.ptt ? `Hold <kbd>${kept.key}</kbd> to talk <button data-o="key">Change key</button>` : "Your mic opens when you speak";
  const field = (id, label, extra, input) => `<div class="ob-f" data-f="${id}"><div><label for="ob-${id}">${label}</label>${extra}</div><div class="ob-in">${input}</div><div class="ob-er" id="ob-${id}-e" role="alert"></div></div>`, plain = 'autocomplete="off" autocapitalize="off" autocorrect="off" spellcheck="false" data-1p-ignore data-lpignore="true"';
  const WAY = {
    qr: () => `<div class="qr">${ctx.qr()}<ol><li>In Discord, open <b>Settings</b></li><li>Choose <b>Scan QR Code</b> and point it here</li></ol></div>`,
    pass: () => field("who", "Email or phone number", "", `<input id="ob-who" type="text" ${plain} aria-describedby="ob-who-e">`) + field("pass", "Password", `<button class="ob-link" data-o="forgot" title="Opens in your browser">Forgot your password?</button>`, `<input id="ob-pass" type="password" ${plain} aria-describedby="ob-pass-e"><button class="ib" data-o="eye" aria-pressed="false" aria-label="Show password" title="Show password">${ic("eye", 18)}</button>`),
  };
  // Accounts with two-factor on get asked for a code; a backup code is longer and has letters in it.
  let asking = false, backup = false;
  const code = () => { const n = backup ? 8 : 6; return `<h1 tabindex="-1">One more check</h1><p>${backup ? "Enter one of the 8-character backup codes you saved." : "Enter the 6-digit code from your authenticator app."}</p><div class="ob-f" data-f="code"><div class="ob-code n${n}" style="--n:${n}">${"<i></i>".repeat(n)}<input id="ob-code" inputmode="${backup ? "text" : "numeric"}" maxlength="${n}" ${plain} aria-label="${backup ? "Backup code" : "Two-factor code"}" aria-describedby="ob-code-e"></div><div class="ob-er" id="ob-code-e" role="alert"></div></div><button class="ob-link" data-o="backup">${backup ? "Use your authenticator app" : "Use a backup code"}</button>`; };
  const STEPS = [
    { next: () => asking ? "Verify code" : kept.way === "qr" ? "I’ve scanned it" : "Log in", body: () => asking ? code() : `<h1 tabindex="-1">Sign in to Discord</h1><p>Your servers and friends are already there, so there’s nothing to set up again.</p>${radios("way", "How to sign in", kept.way, [["qr", "Phone"], ["pass", "Password"]], "ob-seg")}<div class="ob-ways">${WAY[kept.way]()}</div>` },
    { next: "Continue", body: () => `<h1 tabindex="-1">Make it yours</h1><p>Your window changes as you pick.</p><section><h2>Theme</h2><div class="wf-t" data-hue="${ctx.hue()}">${radios("mode", "Theme", kept.mode, [["light", "Light", `<span class="ob-th">${mini("light")}</span>`], ["dark", "Dark", `<span class="ob-th">${mini("dark")}</span>`], ["system", "Match system", `<span class="ob-th">${mini("light")}${mini("dark", "clip-path:polygon(64% 0,100% 0,100% 100%,36% 100%)")}</span>`]])}</div></section><section><h2>Colour <small>Changes the app icon too</small></h2>${radios("hue", "Colour", ctx.hue(), ctx.hues().map(([k, n, [bg, c]]) => [k, n, `<span class="ob-ic">${tile(c, bg)}</span>`]))}</section>` },
    { next: "Continue", body: () => `<h1 tabindex="-1">Get comfortable</h1><p>Messages should be easy on your eyes.</p><section><h2>Text size <small class="ob-px">${prefs.size} px</small></h2><div class="ob-size"><b aria-hidden="true">A</b><div class="ob-bar" style="--i:${SIZES.indexOf(prefs.size)}"><i></i><input type="range" min="0" max="6" step="1" value="${SIZES.indexOf(prefs.size)}" aria-label="Text size" aria-valuetext="${prefs.size} pixels"></div><b aria-hidden="true">A</b></div></section><section><h2>Spacing</h2>${radios("space", "Spacing", prefs.space, [["compact", "Compact"], ["default", "Default"], ["spacious", "Spacious"]], "ob-seg")}</section><section><h2>Chat wallpaper</h2>${radios("wall", "Chat wallpaper", prefs.wall, WALLS.map(([k, n, u]) => [k, n, `<span class="ob-wa ${k}" style="--w:${u}"></span>`]))}</section>` },
    { next: "Continue", body: () => `<h1 tabindex="-1">When should Waffle bark?</h1><p>It keeps quiet about everything else.</p>${toggle("desktop", "Desktop notifications", "For DMs, mentions and what your server settings ask for")}${toggle("sounds", "Message and mention sounds", "A short sound with each one", !kept.desktop)}${toggle("friend", "Friend online notifications", "When a friend comes online", !kept.desktop)}${toggle("badge", "Unread badge on the Dock icon", "Counts unread mentions and DMs")}` },
    { next: "Open Waffle", body: () => `<h1 tabindex="-1">Sound check</h1><p>So nobody has to say “you’re muted”.</p>${select("mic", "Input device", MICS, "mic")}${select("out", "Output device", OUTS, "headphones")}<section><div class="ob-mic"><button class="btn" data-o="test">Test your mic</button><div class="ob-meter" role="img" aria-label="Microphone level">${"<i></i>".repeat(22)}</div></div></section><section><h2>Input mode</h2>${radios("ptt", "Input mode", String(kept.ptt), [["false", "Voice activity"], ["true", "Push to talk"]], "ob-seg")}<div class="ob-hint">${hint()}</div></section><section>${toggle("iso", "Voice isolation", "Leaves out fans, keyboards and dogs")}</section>` },
  ];

  el.innerHTML = `<div class="ob"><div class="ob-panel"></div><div class="ob-side"><header><div class="word">${word(30)}</div><button class="ob-quiet" data-o="skip">Skip setup</button></header><div class="ob-body"></div><footer><button class="btn big" data-o="back">Back</button><span class="ob-n" role="status"></span><button class="btn big pri" data-o="next"></button></footer></div><div class="ob-shade"></div><div class="ob-win" aria-hidden="true">${ctx.shell()}</div><svg class="ob-dog" aria-hidden="true"><g><g><path fill="currentColor"/></g></g></svg><div class="ob-toasts" aria-hidden="true"><div class="ob-toast"><span data-tile></span><div><strong class="ln">Pilar in #general</strong><div class="ln">@You are you still driving?</div></div>${ic("voice", 18)}</div><div class="ob-toast"><span data-tile></span><div><strong class="ln">Wren is online</strong><div class="ln">Say hi in your DMs</div></div>${ic("voice", 18)}</div></div><div class="ob-dockicon" aria-hidden="true"><span data-tile></span><b>4</b></div></div>`;
  const ob = el.firstElementChild, $ = s => ob.querySelector(s), win = $(".ob-win"), shade = $(".ob-shade"), side = $(".ob-side"), body = $(".ob-body"), app = $(".app"), place = $(".ob-dog>g"), dog = puppet($(".ob-dog g g"), { still }).blinks();
  win.inert = true; ctx.boot();
  let step = kept.step, hello = false, ended = false, testing = null, busy = 0;

  // One spring moves the window's frame, the camera inside it and the dog, so they never drift apart.
  const at = {}, vel = {}; let goal = {}, frame = 0, last = 0;
  const scene = i => {
    const S = { w: ob.clientWidth, h: ob.clientHeight }, p = $(".ob-panel"), P = { x: p.offsetLeft, y: p.offsetTop, w: p.offsetWidth, h: p.offsetHeight }, small = S.w < 900;
    const mx = small ? 20 : Math.max(24, P.w * .06), top = small ? 58 : 100, foot = small ? 14 : 44, aw = P.w - 2 * mx, ah = P.h - top - foot, s = small ? aw / S.w : Math.min(aw / S.w, ah / S.h), w = small ? aw : S.w * s, h = small ? ah : S.h * s;
    const f = { x: P.x + (P.w - w) / 2, y: P.y + top + (small ? 0 : (ah - h) * .42), w, h, cx: 0, cy: 0, s, r: small ? 12 : 14 }, off = q => { const a = app.querySelector(q); return a ? [a.offsetLeft, a.offsetTop, a.offsetHeight] : [0, 0, 0]; };
    const look = (q, z, dx, dy) => { const [x, y] = off(q); f.s = z; f.cx = Math.max(0, Math.min(S.w - w / z, x + dx)); f.cy = Math.max(0, Math.min(S.h - f.h / z, y + dy)); };
    if (i === 2) look(".main", small ? 1.05 : .96, -6, small ? 60 : 0);
    if (i === 3 && !small) { f.y += 52; f.h -= 52; }
    if (i === 4 && !small) look(".side [data-join]", 1.2, -14, -90);
    const u = small ? .52 : .8, big = Math.min(P.w, P.h) * (small ? .66 : .5) / 100;
    if (i === 0) { f.y = S.h + 60; return { ...f, u: big, dx: P.x + P.w / 2 - 51 * big, dy: P.y + P.h / 2 - 50 * big, pose: { hx: 0, hy: 0, bend: 1 } }; }
    if (i === 5) return { x: 0, y: 0, w: S.w, h: S.h, cx: 0, cy: 0, s: 1, r: 0, u, dx: at.dx, dy: -140, pose: { hx: 1500 } };
    const hx = Math.max(30, (f.w - (small ? 28 : 52)) * [.36, .58, .79, 1][i - 1] / u - 93);
    return { ...f, u, dx: f.x + (small ? 14 : 26), dy: f.y - 93 * u + 1.500, pose: { hx, hy: 36, bend: Math.min(.18, 16 / hx) } };
  };
  const paint = () => {
    const { x, y, w, h, cx, cy, s, r, u, dx, dy } = at, W = ob.clientWidth, H = ob.clientHeight;
    win.style.cssText = `width:${W}px;height:${H}px;transform:translate(${x - cx * s}px,${y - cy * s}px) scale(${s});clip-path:inset(${cy}px ${Math.max(0, W - cx - w / s)}px ${Math.max(0, H - cy - h / s)}px ${cx}px round ${Math.max(0, r) / s}px)`;
    shade.style.cssText = `width:${w}px;height:${h}px;border-radius:${Math.max(0, r)}px;transform:translate(${x}px,${y}px)`;
    place.setAttribute("transform", `translate(${dx.toFixed(2)} ${dy.toFixed(2)}) scale(${u.toFixed(4)})`);
  };
  const tick = now => {
    const dt = Math.min(32, now - last) / 4000; last = now; let rest = true;
    for (let n = 0; n < 4; n++) for (const k in goal) { vel[k] += ((goal[k] - at[k]) * 210 - vel[k] * 29) * dt; at[k] += vel[k] * dt; }
    for (const k in goal) if (Math.abs(goal[k] - at[k]) > (k === "s" || k === "u" ? .0004 : .15) || Math.abs(vel[k]) > (k === "s" || k === "u" ? .004 : 2)) rest = false;
    if (rest) Object.assign(at, goal);
    paint(); frame = rest ? 0 : requestAnimationFrame(tick); if (rest && ended) finish();
  };
  const go = (snap) => {
    const { pose, ...to } = scene(ended ? 5 : step); goal = to; dog.to(pose);
    if (snap || still) { Object.assign(at, to); for (const k in to) vel[k] = 0; dog.set(pose); paint(); if (ended) finish(); return; }
    if (!frame) { last = performance.now(); frame = requestAnimationFrame(tick); }
  };
  let over = false; const finish = () => { if (over) return; over = true; stop(); ctx.adopt(app); };

  const icons = () => ob.querySelectorAll("[data-tile]").forEach(s => s.innerHTML = mark());
  const pings = () => { const on = step === 3 && !ended, [a, b] = ob.querySelectorAll(".ob-toast"); a.classList.toggle("in", on && kept.desktop); b.classList.toggle("in", on && kept.desktop && kept.friend); for (const t of [a, b]) t.classList.toggle("hush", !kept.sounds); $(".ob-dockicon").classList.toggle("in", on); $(".ob-dockicon").classList.toggle("off", !kept.badge); };
  const foot = () => {
    $("[data-o=back]").hidden = step === 0 && !hello && !asking; $("[data-o=skip]").hidden = step === 0; const say = STEPS[step].next; $("[data-o=next]").textContent = typeof say === "function" ? say() : say; $("[data-o=next]").hidden = hello;
    $(".ob-n").textContent = step ? `${step} of ${STEPS.length - 1}` : "";
  };
  // The old answers slide off the way you came from, the new ones arrive from where you're going.
  const swap = (html, way) => {
    body.getAnimations({ subtree: true }).forEach(a => a.cancel());
    const settle = () => { fill(); (body.querySelector("#ob-code") ?? body.querySelector("h1"))?.focus({ preventScroll: true }); };
    if (still || !way) { body.innerHTML = html; if (way) settle(); return; }
    const me = ++busy, out = [...body.children].map(c => c.animate([{ opacity: 1, transform: "none" }, { opacity: 0, transform: `translateX(${-14 * way}px)` }], { duration: 110, easing: "ease-out", fill: "forwards" }).finished);
    Promise.all(out).then(() => { if (me !== busy) return; body.innerHTML = html; body.scrollTop = 0; [...body.children].forEach((c, i) => c.animate([{ opacity: 0, transform: `translateX(${22 * way}px)` }, { opacity: 1, transform: "none" }], { duration: 300, delay: i * 32, easing: "cubic-bezier(.23,1,.32,1)", fill: "backwards" })); settle(); }).catch(() => {});
  };
  const show = (to, way) => {
    quiet(); hello = asking = backup = false; dog.peek(true); step = kept.step = to; swap(STEPS[step].body(), way); foot(); go(!way); pings();
    if (way > 0) { dog.kick({ ear: 260 }).wag(2); }
    if (step === 3 && way) later(() => dog.kick({ ear: 420, nod: 60 }), 380);
  };
  const sign = () => {
    const phone = kept.way === "qr"; hello = true; asking = false; foot(); $("[data-o=back]").hidden = false; dog.peek(true).wag(5).kick({ ear: 300 });
    swap(`<div class="ob-hi">${ctx.av("you", 96)}<h1 tabindex="-1" style="margin:0">Hi, ${NAME}!</h1><div class="ob-wait" role="status"><span class="ob-ring"></span>${phone ? "Approve the sign-in on your phone to finish." : "Loading your servers…"}</div></div>`, 1);
    later(() => hello && show(1, 1), phone ? 2400 : 1500);
  };
  // Nothing typed here leaves the page. The passwords "wrong" and "away", or a code of all zeros, show the refusals.
  const fault = (id, text) => { const f = body.querySelector(`[data-f=${id}]`); if (!f) return; f.classList.toggle("ob-bad", !!text); f.querySelector("input").setAttribute("aria-invalid", !!text); f.querySelector(".ob-er").textContent = text; };
  const fill = () => { const w = body.querySelector("#ob-who"); if (w && !w.value) w.value = kept.who; };
  const refuse = (id, text) => { fault(id, text); const f = body.querySelector(`#ob-${id}`); f.focus(); f.select(); f.closest(".ob-f").scrollIntoView({ block: "nearest" }); dog.peek(true).kick({ ear: -300, nod: 130 }); };
  const ask = way => { asking = true; dog.peek(true).kick({ ear: 260 }); swap(code(), way); foot(); };
  const enter = () => {
    if (asking) { const v = body.querySelector("#ob-code").value, n = backup ? 8 : 6; return v.length < n ? refuse("code", backup ? "Enter all 8 characters." : "Enter all 6 digits.") : /^0+$/.test(v) ? refuse("code", backup ? "That code didn’t work. Each one can only be used once." : "That code didn’t work. Try the one showing now.") : sign(); }
    const who = body.querySelector("#ob-who").value.trim(), pass = body.querySelector("#ob-pass").value; kept.who = who; fault("who", ""); fault("pass", "");
    if (!pass) fault("pass", "Enter your password."); if (!who) return refuse("who", "Enter your email or phone number."); if (!pass) return refuse("pass", "Enter your password.");
    pass === "wrong" ? refuse("pass", "That login or password is wrong.") : pass === "away" ? refuse("pass", "You’re somewhere new, so Discord emailed you a link. Open it, then log in again.") : ask(1);
  };
  const end = () => { if (ended) return; quiet(); ended = true; kept.step = 0; ob.classList.add("done"); pings(); go(); if (!still) { dog.kick({ ear: 500 }); later(() => dog.to({ rx: 1500 }), 90); later(finish, 760); } };

  // A pretend microphone, so the page never asks for the real one.
  const quiet = () => { clearInterval(testing); testing = null; ob.querySelectorAll(".ob-meter i").forEach(i => i.classList.remove("on")); app.querySelector(".vm[data-p=you]")?.classList.remove("mine"); const b = $("[data-o=test]"); if (b) b.textContent = "Test your mic"; };
  const test = () => {
    if (testing) return quiet(); const bars = [...ob.querySelectorAll(".ob-meter i")], you = app.querySelector(".vm[data-p=you]"), t0 = performance.now(); let v = 0; $("[data-o=test]").textContent = "Stop the test";
    testing = setInterval(() => { const t = (performance.now() - t0) / 1000; if (t > 9) return quiet(); const talk = Math.sin(t * 2.100) > -.55, want = talk ? .35 + .4 * Math.abs(Math.sin(t * 9.300)) * (.6 + .4 * Math.sin(t * 3.700)) + Math.random() * .1 : .03; v += (want - v) * (want > v ? .6 : .22); bars.forEach((b, i) => b.classList.toggle("on", i < v * bars.length)); you?.classList.toggle("mine", v > .2); }, 60);
  };
  const ease = f => { const r = document.documentElement; r.classList.add("easing"); r.offsetWidth; f(); clearTimeout(ease.t); ease.t = setTimeout(() => r.classList.remove("easing"), 320); };
  const system = matchMedia("(prefers-color-scheme: dark)"), theme = () => kept.mode === "system" ? system.matches ? "dark" : "light" : kept.mode;
  const choose = (k, v) => {
    if (k === "way") { const w = body.querySelector(".ob-ways"); kept.way = v; w.innerHTML = WAY[v](); fill(); foot(); dog.peek(true).kick({ ear: 260 }); if (!still) w.animate([{ opacity: 0 }, { opacity: 1 }], { duration: 160, easing: "ease-out" }); }
    if (k === "mode") { kept.mode = v; ease(() => ctx.setTheme(theme())); }
    if (k === "hue") { ease(() => ctx.setHue(v)); icons(); app.querySelector(".home").innerHTML = mark(); body.querySelector(".wf-t").dataset.hue = v; dog.kick({ ear: 380, tail: -240 }); }
    if (k === "space" || k === "wall") { prefs[k] = v; ctx.wear(); }
    if (k === "ptt") { kept.ptt = v === "true"; $(".ob-hint").innerHTML = hint(); }
  };
  const pick = b => { const g = b.parentNode, all = [...g.children]; all.forEach(x => { const on = x === b; x.setAttribute("aria-checked", on); x.tabIndex = on ? 0 : -1; }); g.style.setProperty("--i", all.indexOf(b)); choose(g.dataset.set, b.dataset.val); };
  const shut = back => { const m = $(".ob-menu"); if (!m) return; const b = m.previousElementSibling; m.remove(); b.setAttribute("aria-expanded", false); if (back) b.focus(); };
  const open = b => {
    const k = b.parentNode.dataset.sel, list = k === "mic" ? MICS : OUTS; b.setAttribute("aria-expanded", true);
    b.insertAdjacentHTML("afterend", `<div class="ob-menu" role="listbox" aria-labelledby="ob-${k}">${list.map((n, i) => `<button role="option" data-i="${i}" aria-selected="${i === kept[k]}">${ic(k === "mic" ? "mic" : "headphones", 18)}<span class="ln">${n}</span></button>`).join("")}</div>`); b.nextElementSibling.children[kept[k]].focus();
  };
  let hearing = false; const hear = on => { hearing = on; const h = $(".ob-hint"); if (h) h.innerHTML = on ? "Press the key you want" : hint(); };

  ob.onclick = e => {
    const b = e.target.closest("button"); if (!e.target.closest(".ob-sel")) shut(); if (!b || ended) return; const { o, flip, i } = b.dataset;
    if (o === "next") step === 0 ? asking || kept.way === "pass" ? enter() : sign() : step === STEPS.length - 1 ? end() : show(step + 1, 1);
    if (o === "back") hello || asking ? show(0, -1) : show(step - 1, -1);
    if (o === "backup") { backup = !backup; ask(1); }
    if (o === "eye") { const f = body.querySelector("#ob-pass"), on = f.type === "password"; f.type = on ? "text" : "password"; b.setAttribute("aria-pressed", on); b.ariaLabel = b.title = on ? "Hide password" : "Show password"; b.innerHTML = ic("eye", 18, +on); f.focus(); guard(); }
    if (o === "skip") end(); if (o === "test") test(); if (o === "key") { hear(true); $("[data-o=next]").focus(); }
    if (b.role === "radio") pick(b);
    if (flip) { kept[flip] = !kept[flip]; b.setAttribute("aria-checked", kept[flip]); if (flip === "desktop") for (const k of ["sounds", "friend"]) $(`[data-flip=${k}]`).disabled = !kept.desktop; pings(); if (kept[flip] && step === 3) dog.kick({ ear: 420, nod: 60 }); }
    if (i !== undefined) { const s = b.closest(".ob-sel"), k = s.dataset.sel; kept[k] = +i; s.querySelector(".ln").textContent = (k === "mic" ? MICS : OUTS)[i]; shut(true); } else if (b.getAttribute("aria-haspopup")) b.getAttribute("aria-expanded") === "true" ? shut() : (shut(), open(b));
  };
  // While a hidden password is being typed, the dog keeps its eyes shut.
  const guard = () => { if (step || asking || hello) return; later(() => { const f = document.activeElement; dog.peek(!(f?.id === "ob-pass" && f.type === "password")); }, 0); };
  ob.addEventListener("focusin", guard); ob.addEventListener("focusout", guard);
  const cells = f => { f.value = f.value.replace(backup ? /[^a-z0-9]/gi : /\D/g, "").toLowerCase(); const at = Math.min(f.value.length, f.maxLength - 1); [...f.parentNode.querySelectorAll("i")].forEach((c, i) => { c.textContent = f.value[i] ?? ""; c.classList.toggle("now", i === at); }); if (f.value.length === f.maxLength) enter(); };
  ob.oninput = e => { const r = e.target; if (r.id === "ob-code") { fault("code", ""); return cells(r); } if (r.closest?.(".ob-in")) return fault(r.closest("[data-f]").dataset.f, ""); if (r.type !== "range") return; prefs.size = SIZES[r.value]; r.parentNode.style.setProperty("--i", r.value); r.setAttribute("aria-valuetext", `${prefs.size} pixels`); $(".ob-px").textContent = `${prefs.size} px`; ctx.wear(); };
  const keys = e => {
    if (!ob.isConnected || ended) return; const b = document.activeElement, ways = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[e.key];
    if (hearing) { if (["Tab", "Shift", "Escape"].includes(e.key)) return hear(false); e.preventDefault(); kept.key = e.key === " " ? "Space" : e.key.length === 1 ? e.key.toUpperCase() : e.key; return hear(false); }
    if (e.key === "Escape") return shut(true);
    if (ways && ["radio", "option"].includes(b?.role)) { e.preventDefault(); const all = [...b.parentNode.children], row = b.parentNode.dataset.set === "hue" && /Up|Down/.test(e.key) ? 4 : 1, n = all[(all.indexOf(b) + ways * row + all.length) % all.length]; n.focus(); if (b.role === "radio") pick(n); return; }
    if (e.key === "Enter" && !hello && (b === document.body || b?.tagName === "H1" || b?.tagName === "INPUT" && b.type !== "range")) { e.preventDefault(); $("[data-o=next]").click(); }
  };
  document.addEventListener("keydown", keys);
  const watch = new ResizeObserver(() => go(true)); watch.observe(ob);
  const stop = () => { quiet(); cancelAnimationFrame(frame); dog.stop(); watch.disconnect(); document.removeEventListener("keydown", keys); };
  body.innerHTML = STEPS[step].body(); foot(); icons(); go(true); pings(); if (!step) later(() => dog.wag(3), 500);
  return { stop };
}
