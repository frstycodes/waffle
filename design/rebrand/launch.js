// The whole first launch in one page: the intro, then who you are, then the setup and the way in. Everyone gets it once
// in this release; whoever already has accounts here meets them first. The setup and the last screens are pictures of the app.
import { draw, ready, BEATS, B, W, H, boopAt } from "./intro.js";
import { heard } from "./intro-sound.js";
import { ripple } from "./intro-wave.js";
import { outline } from "./dogs.js";

const $ = id => document.getElementById(id), FACES = "/assets/demo/website/", ICONS = "/assets/discord/icons/";
const ic = name => `<i class="ic" style="--i:url(${ICONS}${name}.svg)"></i>`, esc = s => s.replace(/[&<>"]/g, c => `&#${c.charCodeAt()};`), /* A short name whole ("not kiwi"), a long one by its first word. */ first = name => name.trim().length <= 16 ? name.trim() : name.trim().split(/\s+/)[0];
const face = a => a.face ? `<img class="face" src="${FACES}${a.face}.png" alt="">` : `<img class="face" src="${BLANK}" alt="">`;
const BLANK = `data:image/svg+xml,${encodeURIComponent('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 44 44"><path fill="#5865F2" d="M0 0h44v44H0z"/><circle cx="22" cy="17" r="7" fill="#fff"/><path fill="#fff" d="M8 38a14 12 0 0 1 28 0z"/></svg>')}`;
const PEOPLE = [{ id: "1", name: "kiwi", face: "you", last: true }, { id: "2", name: "Harbour Print Co-operative Newcastle", face: "camera" }, { id: "3", name: "not kiwi", face: "ode" }, { id: "4", name: "Night Shift radio", face: "radio" }, { id: "5", name: "test account" }];
const NEW = { id: "9", name: "Juno", face: "jun" }, MOST = 5;
const WHO = { one: ["One account", [0]], three: ["Three", [0, 1, 2]], five: ["Five", [0, 1, 2, 3, 4]], expired: ["One signed out", [0, 1, 2], "2"], none: ["New here", []] };

let who = "three", theme = matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light", calm = matchMedia("(prefers-reduced-motion: reduce)").matches, slow = 1, muted = false, small = false;
let accounts = [], page = "accounts", way = "phone", asking = null, picked = null, again = null, size = [W, H];

// ---- time ----
const clamp = (v, a = 0, b = 1) => Math.max(a, Math.min(b, v)), mix = (a, b, k) => a + (b - a) * k, out = k => 1 - (1 - k) ** 3, inOut = k => k < .5 ? 4 * k ** 3 : 1 - (2 - 2 * k) ** 3 / 2;
const spring = (t, f = 1.9, z = .72) => { if (t <= 0) return 0; const w = 2 * Math.PI * f, d = w * Math.sqrt(1 - z * z); return 1 - Math.exp(-z * w * t) * (Math.cos(d * t) + z * w / d * Math.sin(d * t)); };
const knock = (t, f, d) => t <= 0 ? 0 : Math.sin(2 * Math.PI * f * t) * Math.exp(-d * t), now = () => performance.now() / 1000 / slow;
let turn = 0; class Left extends Error {}
/// Runs a scene; starting another one, or leaving, ends it where it is.
const scene = async fn => { const mine = ++turn, still = () => { if (mine !== turn) throw new Left(); }; const go = {
  wait: s => new Promise((ok, no) => setTimeout(() => mine === turn ? ok() : no(new Left()), s * 1000 * slow)),
  over: (s, step) => new Promise((ok, no) => { const from = now(); (function tick() { if (mine !== turn) return no(new Left()); const t = now() - from; step(Math.min(t, s), clamp(t / s)); t >= s ? ok() : requestAnimationFrame(tick); })(); }) };
  try { await fn(go, still); } catch (e) { if (!(e instanceof Left)) throw e; } };

// ---- sound: the intro, being signed in, and Waffle opening. Nothing you press in between makes any. ----
let ac, gain, playing = [];
const sound = async () => { ac ??= new AudioContext({ sampleRate: 48000 }); if (!gain) { gain = ac.createGain(); gain.gain.value = muted ? 0 : 1; gain.connect(ac.destination); } if (ac.state !== "running") await ac.resume(); };
const cue = async id => { if (!ac || slow > 1) return; const n = ac.createBufferSource(); n.buffer = await heard(id); n.connect(gain); n.start(); };
const hush = () => { for (const [n, g] of playing) { g.gain.setTargetAtTime(0, ac.currentTime, .05); n.stop(ac.currentTime + .4); } playing = []; };
const setMuted = v => { muted = v; if (gain) gain.gain.setTargetAtTime(v ? 0 : 1, ac.currentTime, .02); $("mute").textContent = v ? "Unmute" : "Mute"; $("hush").setAttribute("aria-pressed", v); };

// ---- where everything stands, as src/login/frame.rs and first_run/preview.rs work it out ----
const place = () => { const [w, h] = size, col = clamp(w * .36, 380, 440), panel = [col, 12, w - col - 12, h - 24], unit = .52 * Math.min(panel[2], panel[3]) / 100;
  const side = Math.max(24, panel[2] * .06), pre = [col + side, 116, panel[2] - 2 * side, h - 24 - 148];
  return { col, panel, home: [panel[0] + (panel[2] - 100 * unit) / 2, panel[1] + (panel[3] - 100 * unit) / 2, unit], pre, card: [pre[0] + 34, pre[1] + pre[3] - 35, 32] }; };

// ---- the dog ----
const REST = { x: 0, y: 0, bend: 1 }, dog = { at: null, x: 0, y: 0, bend: 1, bark: -9, ear: -9, wag: -9, hit: -9, hold: 0 };
const pose = () => { const t = now(), b = Math.max(0, knock(t - dog.bark + .04, 2.4, 7)) + Math.max(0, knock(t - dog.bark - .19, 2.4, 7)), land = knock(t - dog.hit, 3, 7), sway = dog.hold * Math.sin(t * 4.2), blink = (t % 4.7);
  if (calm) return { x: dog.x, y: dog.y, bend: dog.bend, nod: 0 };
  return { x: dog.x, y: dog.y, bend: dog.bend, nod: 12 * land - 13 * b + 1.8 * sway - 7 * dog.hold, ear: -26 * knock(t - dog.ear, 2.6, 5) + 22 * land + 26 * b, paw: 12 * b, hind: -8 * b,
    tail: 15 * Math.sin(Math.PI * clamp((t - dog.wag) / 1.1)) ** 2 * Math.sin(t * 34) + 5 * dog.hold * Math.sin(t * 9), blink: Math.max(Math.sin(Math.PI * clamp(blink / .16)), Math.sin(Math.PI * clamp((t - dog.hit) / .2))), lift: 7.5 * b }; };
// The top of its nose in the window, wherever its head has got to.
const nose = p => { const a = p.nod * Math.PI / 180, dx = 15.6, dy = -16, [x, y, u] = dog.at; return [x + (66 + p.x + dx * Math.cos(a) - dy * Math.sin(a)) * u, y + (26 + p.y - (p.lift ?? 0) + dx * Math.sin(a) + dy * Math.cos(a)) * u]; };
let last = ""; (function frame() { requestAnimationFrame(frame); if (!dog.at) return; const p = pose(), [x, y, u] = dog.at, d = outline(p), at = `translate(${x} ${y - (p.lift ?? 0) * u}) scale(${u})`; if (last !== d + at) { const path = $("dog").firstElementChild; path.setAttribute("d", d); path.setAttribute("transform", at); last = d + at; } if (ball.held) holdBall(p); })();

// ---- the face on its way ----
const ball = { held: false, r: 36, fell: -9 };
const putBall = (x, y, r, turn = 0, squash = 0) => { const f = $("flyer"); f.hidden = false; f.style.width = f.style.height = "88px"; f.style.transformOrigin = "0 0"; f.style.transform = `translate(${x}px,${y}px) rotate(${turn}deg) scale(${r / 44 * (1 + squash * .6)},${r / 44 * (1 - squash)}) translate(-44px,-44px)`; };
const holdBall = p => { const [x, y] = nose(p), t = now(), s = knock(t - ball.fell, 3, 9) * .22; putBall(x + 5 * Math.sin(t * 4.2 + .5) * dog.hold, y - ball.r * (1 - s) + 2, ball.r, 8 * Math.sin(t * 4.2 + .5) * dog.hold, s); };

// ---- the pages ----
const FOOT = { accounts: "Your accounts are kept on this computer.", phone: "Waffle never sees your password.", password: "Your password only ever goes to Discord." };
const rise = n => `rise" style="--n:${n}`;
function accountsPage() {
  if (accounts.length === 1 && !accounts[0].expired) { const a = accounts[0]; return `<div class="solo"><span class="seat ${rise(0)}">${face(a)}</span><div class="${rise(1)}"><h1>Welcome back, ${esc(first(a.name))}</h1><p class="why">Waffle has a new look. The rest is as you left it.</p></div><div class="stack ${rise(2)}"><button class="main big wide" data-pick="${a.id}">Continue as ${esc(first(a.name))}</button><button class="ghost big wide" data-add>Add another account</button></div></div>`; }
  const row = (a, i) => `<li class="account ${rise(1 + i * .6)}" data-row="${a.id}">${asking === a.id
    ? `<div class="asking"><span title="Log out of ${esc(a.name)}?"><i>Log out of </i><i class="n">${esc(a.name)}</i><i>?</i></span><button data-keep>Cancel</button><button class="danger" data-out="${a.id}">Log out</button></div>`
    : `<button class="pick" data-pick="${a.id}" title="${esc(a.name)}"><span class="seat">${face(a)}</span><span class="who"><b>${esc(a.name)}</b>${a.expired ? '<small class="warn">Needs signing in again</small>' : a.last ? "<small>Last used</small>" : ""}</span></button><button class="out" data-ask="${a.id}" aria-label="Log out of ${esc(a.name)}" title="Log out of ${esc(a.name)}">${ic("door-exit")}</button>`}</li>`;
  const add = accounts.length < MOST ? `<button class="add ${rise(1.4 + accounts.length * .6)}" data-add><span class="plus"><svg width="18" height="18" viewBox="0 0 18 18" aria-hidden="true"><path d="M9 3v12M3 9h12" stroke="currentColor" stroke-width="2" stroke-linecap="round"/></svg></span>Add another account</button>` : `<p class="full ${rise(4)}">Five is Discord's limit. Log out of one to add another.</p>`;
  return `<div class="${rise(0)}"><h1>Choose an account</h1><p class="why">New look, same accounts.</p></div><ul class="accounts">${accounts.map(row).join("")}</ul>${add}`;
}
function signPage() {
  const [title, why] = again ? [`Sign in again, ${first(again.name)}`, "Discord signed this account out. Your servers and friends are all still there."] : accounts.length ? ["Add another account", "Sign in to Discord with it. You can switch between accounts whenever you like."] : ["Sign in to Discord", "Your servers and friends are already there, so there's nothing to set up again."];
  const tab = (id, label) => `<button role="tab" aria-selected="${way === id}" data-way="${id}">${label}</button>`;
  return `<div class="${rise(0)}"><h1>${esc(title)}</h1><p class="why">${why}</p></div><div class="tabs ${rise(1)}" role="tablist">${tab("phone", "Phone")}${tab("password", "Password")}</div>` + (way === "phone"
    ? `<div class="phone ${rise(2)}"><button class="qr" data-scan aria-label="Pretend a phone scanned this" title="Press to pretend a phone scanned this"></button><ol><li><i>1</i><span>In Discord, open <b>Settings</b></span></li><li><i>2</i><span>Choose <b>Scan QR Code</b> and point it here</span></li></ol></div>`
    : `<form class="fields ${rise(2)}" autocomplete="off"><label>Email or phone number<input name="demo-login" value="juno@example.com" readonly></label><label>Password<input type="password" name="demo-secret" value="not a password" readonly></label><div><button class="main big">Log in</button></div></form>`);
}
function render({ rises = false, focus } = {}) {
  const at = page === "accounts" && accounts.length ? "accounts" : "sign"; page = at;
  $("body").innerHTML = at === "accounts" ? accountsPage() : signPage(); $("body").className = "";
  if (!rises || calm) for (const el of $("body").querySelectorAll(".rise")) el.classList.remove("rise");
  $("end").innerHTML = at === "sign" && accounts.length ? `<button class="ghost" data-back>${accounts.length === 1 ? `Back to ${esc(first(accounts[0].name))}` : "Back to accounts"}</button>` : "";
  $("foot").innerHTML = `${ic("hashtag-lock")}<span>${FOOT[at === "accounts" ? "accounts" : way]}</span>`; $("scroll").scrollTop = 0; fades();
  if (focus) $("body").querySelector(focus)?.focus({ preventScroll: true });
}
const fades = () => { const s = $("scroll"); s.style.setProperty("--a", clamp(s.scrollTop / 24)); s.style.setProperty("--z", clamp((s.scrollHeight - s.clientHeight - s.scrollTop - 8) / 24)); }; $("scroll").addEventListener("scroll", fades);
const say = text => { $("say").textContent = text; };

/// The sign-in page as it stands, with the big dog beside it.
function land({ rises = true } = {}) {
  const p = place(); turn++; hush(); picked = asking = again = null; way = "phone"; page = "accounts"; ball.held = false; dog.hold = 0; Object.assign(dog, REST, { at: p.home });
  $("start").hidden = $("still").hidden = $("flyer").hidden = true; $("over").hidden = true; $("wave").style.opacity = 0; $("view").classList.add("gone"); $("screen").className = "screen on"; $("preview").style.visibility = "hidden"; $("left").style.cssText = "";
  Object.assign($("panel").style, { left: p.panel[0] + "px", top: p.panel[1] + "px", width: p.panel[2] + "px", height: p.panel[3] + "px", borderRadius: "", transition: "", zIndex: "" }); $("dog").style.opacity = "";
  render({ rises, focus: "[data-pick]" }); say(accounts.length ? "Press an account to go in as it." : "Nobody has signed in on this computer. Press the code to pretend a phone scanned it.");
}

// ---- the intro ----
const view = $("view"), c = view.getContext("2d", { alpha: false }), D = 2; view.width = W * D; view.height = H * D; ready();
const wave = ripple($("wave"), view); let skipTo = null;
async function intro() {
  if (small) setSize(false); accounts = make(); await sound(); const parts = await Promise.all((calm ? ["calm", "calm-bark-dachshund"] : ["intro", "bark-dachshund"]).map(heard));
  land({ rises: true }); const p = place(), rise = calm ? 1.6 : (BEATS.settle + 1.15) * B, done = calm ? 2 : BEATS.settled * B + .1; let t0 = 0, from = 0, shown = false;
  // It runs on the sound's own clock, so the two can't drift; slowed down there is no sound to follow.
  const start = at => { hush(); from = at; t0 = slow > 1 ? now() : ac.currentTime + .06; if (slow === 1) playing = parts.map(b => { const n = ac.createBufferSource(), g = ac.createGain(); n.buffer = b; n.connect(g); g.connect(gain); n.start(t0, at); return [n, g]; }); };
  const clock = () => from + Math.max(0, slow > 1 ? now() - t0 : ac.currentTime - t0 - (ac.outputLatency || 0));
  view.classList.remove("gone"); $("screen").className = "screen blank waits"; $("over").hidden = false; say("");
  skipTo = () => { start(calm ? 1.6 : BEATS.settle * B); $("over").hidden = true; }; start(0);
  scene(async go => { let t = 0; while (t < done) { await go.wait(0); await new Promise(requestAnimationFrame); t = clock(); c.setTransform(D, 0, 0, D, 0, 0); draw(c, Math.min(t, done), { theme, still: calm });
      const since = t - BEATS.boop * B; if (since > -.3 && since <= 0) wave(0, boopAt); $("wave").style.opacity = !calm && since > 0 && since < 1.5 && wave(since, boopAt) ? 1 : 0;
      if (t > BEATS.settle * B) $("over").hidden = true;
      // The page's own column comes up in place while the picture is still settling round it.
      if (!shown && t >= rise) { shown = true; $("screen").className = calm ? "screen on" : "screen under"; } }
    view.classList.add("gone"); $("screen").className = "screen on"; skipTo = null; $("body").querySelector("[data-pick]")?.focus({ preventScroll: true }); say(accounts.length ? "Press an account to go in as it." : "Press the code to pretend a phone scanned it."); });
}

// ---- going in ----
// Seconds: row to nose, the least it stays there, the dip before the toss, nose to the user card, and all of it still.
const PACE = { hop: .36, hold: .22, duck: .06, toss: .44, settle: .56 };
/// `from`: the face that was pressed. It hops onto the dog's nose and stays there while Discord connects.
function goIn(who, from) {
  const p = place(), s = $("stage").getBoundingClientRect(), k = s.width / size[0], r = from.getBoundingClientRect(), a = [(r.x + r.width / 2 - s.x) / k, (r.y + r.height / 2 - s.y) / k, r.width / 2 / k];
  picked = who.id; new Image().src = shot("setup-1"); ball.r = p.home[2] * 9.4; $("flyer").src = who.face ? `${FACES}${who.face}.png` : BLANK; $("flyer").className = "face flying"; $("body").firstElementChild.classList.contains("solo") || $("body").classList.add("picked"); $("body").firstElementChild.classList.add("picked");
  from.closest(".seat")?.parentElement.closest(".account, .solo")?.classList.add("away"); const line = from.closest(".pick")?.querySelector(".who"); if (line) { line.querySelector("small")?.remove(); line.insertAdjacentHTML("beforeend", "<small>Signing in\u2026</small>"); }
  const main = $("body").querySelector(".solo .main"); if (main) { main.textContent = "Signing in\u2026"; main.setAttribute("aria-busy", "true"); } say(`Signing in as ${first(who.name)}\u2026`);
  scene(async go => {
    if (calm) { await go.wait(.4); cue("hello"); return setup(1); }
    dog.ear = now(); const [nx, ny] = nose(pose()), end = [nx, ny - ball.r], top = Math.max(ball.r + 20, Math.min(a[1], end[1]) - 90);
    // One throw: straight across, up and over, faster down than up, round once and a bit like a ball.
    const up = Math.sqrt(a[1] - top), down = Math.sqrt(end[1] - top), peak = up / (up + down);
    await go.over(PACE.hop, (_, t) => { const y = t < peak ? top + (a[1] - top) * (1 - t / peak) ** 2 : top + (end[1] - top) * ((t - peak) / (1 - peak)) ** 2; putBall(mix(a[0], end[0], t), y, mix(a[2], ball.r, out(t)), 360 * out(t)); });
    dog.hit = ball.fell = now(); ball.held = true; dog.wag = now(); await go.over(PACE.hold, (_, t) => { dog.hold = inOut(t); });
    // Discord let them in (in the app the hold lasts until it has): two barks, and the toss into the window coming up.
    cue("hello"); dog.bark = now(); dog.wag = now(); await go.wait(PACE.duck); ball.held = false; if (small) { setSize(false, true); }
    const q = place(), h = nose(pose()), s0 = [h[0], h[1] - ball.r], card = q.card, high = Math.max(60, s0[1] - 120), stand = { at: [q.pre[0] + 26, q.pre[1] - 72.9, .8], x: 167.6, y: 36, bend: .0955 }, big = [...dog.at];
    preview(q); $("left").style.transition = "opacity .18s"; $("left").style.opacity = 0; const strip = pieces(1);
    const upA = Math.sqrt(s0[1] - high), downA = Math.sqrt(card[1] - high), peakA = upA / (upA + downA);
    await go.over(PACE.settle, (t, k) => {
      const f = clamp(t / PACE.toss), y = f < peakA ? high + (s0[1] - high) * (1 - f / peakA) ** 2 : high + (card[1] - high) * ((f - peakA) / (1 - peakA)) ** 2; putBall(mix(s0[0], card[0], f), y, mix(ball.r, card[2] / 2, inOut(f)), -360 * f);
      const e = spring(t, 2.7, .84), d = inOut(clamp(t / PACE.toss)); const rest = (1 - e) * (size[1] - q.pre[1]); $("preview").style.transform = `translateY(${rest}px)`;
      dog.hold = 1 - clamp(t / .1); dog.at = big.map((v, i) => i < 2 ? mix(v, stand.at[i], d) : v * (stand.at[2] / v) ** d);
      // The window lifts the dog on its top edge rather than running over it, and leaves it room above.
      dog.at[2] = Math.min(dog.at[2], Math.max(stand.at[2], (q.pre[1] + rest - 24) / 96));
      dog.at[1] = Math.min(dog.at[1], q.pre[1] + rest + 1.5 - 93 * dog.at[2]); dog.x = stand.x * d ** 1.6; dog.y = stand.y * d; dog.bend = (stand.bend) ** (d ** .8); });
    strip.remove(); setup(1);
  });
}
const shot = name => `launch/${name}-${theme}.jpg`;
function preview(p) { const box = $("preview"), [x, y, w, h] = p.pre; box.style.cssText = `left:${x}px;top:${y}px;width:${w}px;height:${h}px;visibility:visible;transform:translateY(${size[1]}px)`; const img = $("previewShot"); img.src = shot("setup-1"); img.style.cssText = `width:1200px;height:760px;left:${-x}px;top:${-y}px`; }
// A setup step's left column, out of its picture and up a piece at a time.
function pieces(n) { const box = document.createElement("div"); box.style.cssText = "position:absolute;inset:0;z-index:1"; [[40, 110], [120, 210], [215, 395], [396, 500], [650, 750]].forEach(([a, b], i) => { const d = document.createElement("div"); d.className = "rise"; d.style.cssText = `--n:${i};position:absolute;left:0;top:${a}px;width:431px;height:${b - a}px;background:url(${shot(`setup-${n}`)}) 0 ${-a}px/1200px 760px`; box.append(d); }); $("screen").append(box); return box; }

function still(name, spots) { $("still").hidden = false; $("stillShot").src = shot(name); $("spots").replaceChildren(...spots.map(([label, x, y, w, h, go]) => { const b = document.createElement("button"); b.setAttribute("aria-label", label); b.title = label; b.style.cssText = `left:${x}px;top:${y}px;width:${w}px;height:${h}px`; b.onclick = go; return b; })); $("spots").lastElementChild?.focus({ preventScroll: true }); }
function setup(n) {
  if (n > 5) return dive(); turn++; ball.held = false; stage = n; $("flyer").hidden = true;
  still(`setup-${n}`, [["Skip setup", 306, 43, 90, 34, dive], ...(n > 1 ? [["Back", 34, 687, 66, 42, () => setup(n - 1)]] : []), ["Continue", 304, 687, 92, 42, () => setup(n + 1)]]);
  say(accounts.length && !NEW.in ? "Setup starts from the settings you already have, and Skip setup keeps them. These steps are pictures of the app: Continue, Back and Skip setup work." : "These steps are pictures of the app: Continue, Back and Skip setup work.");
}
let stage = 0;
function dive() {
  stage = 6; const p = place(), panel = $("panel"); say("");
  scene(async go => { const next = new Image(); next.src = shot("setup-dive"); await next.decode();
    if (!calm) { panel.style.zIndex = 7; await go.wait(0); await go.over(.42, (_, t) => { const k = inOut(t), [x, y, w, h] = p.panel; Object.assign(panel.style, { left: mix(x, 0, k) + "px", top: mix(y, 0, k) + "px", width: mix(w, size[0], k) + "px", height: mix(h, size[1], k) + "px", borderRadius: 28 * (1 - k) + "px" }); }); }
    still("setup-dive", [["Open Waffle", 543, 665, 113, 41, () => open()]]); const el = $("stillShot"); if (!calm) el.animate([{ opacity: 0, transform: "translateY(14px)" }, { opacity: 1, transform: "none" }], { duration: 320 * slow, easing: "cubic-bezier(.23,1,.32,1)" }); $("still").style.background = "var(--lime)"; panel.style.zIndex = ""; say("Press Open Waffle."); });
}
function open() {
  cue("open"); scene(async go => { const home = new Image(); home.src = shot("home"); await home.decode(); c.setTransform(1, 0, 0, 1, 0, 0); c.drawImage(home, 0, 0, W * D, H * D); $("still").style.background = ""; still("home", []);
    if (!calm) { const at = [600, 726]; wave(0, at); $("wave").style.cssText = "opacity:1;z-index:7"; await go.over(1.5, t => wave(t, at)); $("wave").style.cssText = ""; }
    say("That's the whole first launch. It plays once; after this Waffle opens straight here."); });
}

// ---- what can be pressed ----
const make = () => { const [, ids, bad] = WHO[who]; NEW.in = false; return ids.map(i => ({ ...PEOPLE[i], expired: PEOPLE[i].id === bad })); };
$("left").addEventListener("click", e => {
  const b = e.target.closest("button"); if (!b || picked) return; const d = b.dataset;
  if (d.pick) { const a = accounts.find(a => a.id === d.pick), from = $("body").querySelector(".solo .face") ?? b.querySelector(".face"); if (a.expired) { again = a; page = "sign"; way = "phone"; return render({ rises: true, focus: "[aria-selected=true]" }); } return goIn(a, from); }
  if (d.ask) { asking = d.ask; return render({ focus: "[data-keep]" }); }
  if ("keep" in d) { const id = asking; asking = null; return render({ focus: `[data-ask="${id}"]` }); }
  if (d.out) { const id = d.out, i = accounts.findIndex(a => a.id === id), done = () => { accounts.splice(i, 1); asking = null; render({ rises: accounts.length < 2, focus: accounts.length ? "[data-pick]" : "[data-way]" }); say(`Logged out of ${id && PEOPLE.find(p => p.id === id).name}.`); }; const row = b.closest(".account"); if (calm) return done(); row.classList.add("gone"); return setTimeout(done, 220 * slow); }
  if ("add" in d) { page = "sign"; again = null; way = "phone"; return render({ rises: true, focus: "[aria-selected=true]" }); }
  if ("back" in d) { page = "accounts"; again = null; return render({ rises: true, focus: "[data-pick]" }); }
  if (d.way) { way = d.way; return render({ focus: "[aria-selected=true]" }); }
  if ("scan" in d) signedIn(b);
});
$("left").addEventListener("submit", e => { e.preventDefault(); signedIn(e.submitter ?? e.target); });
function signedIn(from) { if (picked) return; const a = again ?? NEW; if (a === NEW) NEW.in = true; goIn(a, from); }
$("left").addEventListener("pointerover", e => { const row = e.target.closest(".account, .solo .main"); if (row && !row.contains(e.relatedTarget) && !picked) { dog.ear = dog.wag = now(); } });
$("left").addEventListener("keydown", e => {
  if (e.key === "Escape" && asking) return $("body").querySelector("[data-keep]").click(); if (e.key === "Escape" && page === "sign") return $("end").querySelector("button")?.click();
  const step = { ArrowDown: 1, ArrowUp: -1 }[e.key], all = [...$("body").querySelectorAll("[data-pick], [data-add]")], i = all.indexOf(document.activeElement); if (step && all.length) { e.preventDefault(); const to = all[clamp(i + step, 0, all.length - 1)]; to.focus(); to.scrollIntoView({ block: "nearest" }); }
});

const fit = () => { const room = Math.min(innerWidth - 48, 1200), k = Math.min(room / 1200, Math.max(.45, (innerHeight - 190) / 761)); $("frame").style.width = size[0] * k + "px"; $("frame").style.height = size[1] * k + "px"; $("stage").style.transform = `scale(${k})`; };
function setSize(v, quiet) { small = v; size = v ? [940, 520] : [W, H]; $("size").setAttribute("aria-pressed", v); const s = $("stage").style, h = size[1]; s.width = size[0] + "px"; s.height = h + "px"; s.setProperty("--col", place().col + "px"); s.setProperty("--lead", 64 * clamp((h - 520) / 300) + "px"); s.setProperty("--top", h < 600 ? "32px" : "40px"); s.setProperty("--bottom", h < 600 ? "16px" : "32px"); fit(); if (!quiet) { accounts = make(); land(); } else { const p = place(); dog.at = p.home; Object.assign($("panel").style, { left: p.panel[0] + "px", top: p.panel[1] + "px", width: p.panel[2] + "px", height: p.panel[3] + "px" }); } }
addEventListener("resize", fit);
const setTheme = v => { theme = v; document.documentElement.dataset.theme = v; $("theme").textContent = v === "dark" ? "Light" : "Dark"; $("name").src = `data:image/svg+xml,${encodeURIComponent(NAME.replace("#15321F", v === "dark" ? "#D8E555" : "#15321F"))}`; if (!$("still").hidden) $("stillShot").src = $("stillShot").src.replace(/(light|dark)(?=\.jpg)/, v); };
const NAME = await (await fetch("waffle-name.svg")).text();
for (const [id, [label]] of Object.entries(WHO)) { const b = document.createElement("button"); b.textContent = label; b.setAttribute("aria-pressed", id === who); b.onclick = () => { who = id; for (const x of $("who").children) x.setAttribute("aria-pressed", x === b); accounts = make(); land(); }; $("who").append(b); }
$("go").onclick = $("replay").onclick = intro; $("skip").onclick = () => skipTo?.(); $("mute").onclick = $("hush").onclick = () => setMuted(!muted); $("jump").onclick = async () => { await sound(); accounts = make(); land(); };
$("theme").onclick = () => setTheme(theme === "dark" ? "light" : "dark"); $("size").onclick = () => setSize(!small);
$("slow").onclick = () => { slow = slow > 1 ? 1 : 4; $("slow").setAttribute("aria-pressed", slow > 1); }; const setCalm = v => { calm = v; $("calm").setAttribute("aria-pressed", v); $("stage").classList.toggle("calm", v); }; $("calm").onclick = () => setCalm(!calm);
addEventListener("keydown", e => { if (e.key === "Escape" && skipTo && !$("over").hidden) skipTo(); });
setTheme(theme); setCalm(calm); setSize(false, true); $("screen").className = "screen blank"; ["intro", "bark-dachshund", "hello", "open"].forEach(heard); (async () => { for (const t of [theme, theme === "dark" ? "light" : "dark"]) for (const n of ["setup-1", "setup-2", "setup-3", "setup-4", "setup-5", "setup-dive", "home"]) { const i = new Image(); i.src = `launch/${n}-${t}.jpg`; await i.decode().catch(() => {}); } })();
window.launch = { land: w => { who = w ?? who; accounts = make(); land({ rises: false }); }, dog, place, setTheme, setSize, setMuted, setCalm };
