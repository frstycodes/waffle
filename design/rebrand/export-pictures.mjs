// Writes Waffle's pictures for the app: node design/rebrand/export-pictures.mjs
// art.js draws them in roles (the dog, a thing, its shaded side…). Each becomes assets/pictures/<name>.svg with the role
// left as {a}, {b}…, and inks.tsv says what every role is in every coat, by day and by night; src/illustration.rs puts
// the two together.
import { mkdirSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { picture } from "./art.js";
import { PALETTES } from "./palettes.js";

const out = join(dirname(fileURLToPath(import.meta.url)), "../../assets/pictures");
const NAMES = { online: "friends-online", friends: "friends-all", pending: "friends-pending", blocked: "friends-blocked", pins: "pins-empty", search: "search-empty", inbox: "inbox-empty", forum: "forum-empty", failed: "load-failed", sent: "report-sent", voice: "voice-status", news: "whats-new", setup: "installer" };
const ROLES = ["a", "b", "d", "l", "k", "m", "p", "v", "gr", "cork"];

const line = ink => `fill="none" stroke="{${ink}}" stroke-linecap="round" stroke-linejoin="round"`, dashed = `fill-opacity=".12" stroke-width="2.2" stroke-dasharray="5 4.5" stroke-linecap="round"`;
const LOOK = { ...Object.fromEntries(ROLES.map(r => [r, `fill="{${r}}"`])), hl: line("p"), kl: line("k"), gl: line("v"), bl: line("b"), ml: line("m"), cord: line("d"), ghost: `fill="{b}" stroke="{m}" ${dashed}`, slot: `fill="{k}" stroke="{k}" ${dashed}`, "a cut": `fill="{a}" stroke="{v}" stroke-width="3" stroke-linejoin="round" paint-order="stroke"` };

const flat = svg => {
  // What a held thing covers is set apart by a rim in the colour of the air, drawn as the same shapes, fatter, behind it.
  for (let from; (from = svg.indexOf('<g class="edge">')) >= 0;) {
    let depth = 0, to = from; do { const next = svg.slice(to).match(/<g[ >]|<\/g>/); to += next.index + next[0].length; depth += next[0] === "</g>" ? -1 : 1; } while (depth);
    const body = svg.slice(from + 16, to - 4), rim = body.replace(/class="[^"]*"/g, 'fill="{v}" stroke="{v}" stroke-width="3.4" stroke-linejoin="round"').replace(/style="stroke-width:([\d.]+)"/g, "");
    svg = svg.slice(0, from) + rim + body + svg.slice(to);
  }
  return svg.replace('class="wa" ', 'xmlns="http://www.w3.org/2000/svg" ').replace(' aria-hidden="true"', "").replace(/ class="([^"]*)"/g, (_, c) => { if (!LOOK[c]) throw new Error("no look for " + c); return " " + LOOK[c]; }).replace(/ style="stroke-width:([\d.]+)"/g, ' stroke-width="$1"').replace(/<(path|rect|circle)([^>]*?) >/g, "<$1$2>");
};

// CSS's color-mix(in oklab), so the app's pictures are the prototype's to the byte.
const lab = hex => { const [r, g, b] = [1, 3, 5].map(i => parseInt(hex.slice(i, i + 2), 16) / 255).map(v => v <= .04045 ? v / 12.92 : ((v + .055) / 1.055) ** 2.4), l = Math.cbrt(.4122214708 * r + .5363325363 * g + .0514459929 * b), m = Math.cbrt(.2119034982 * r + .6806995451 * g + .1073969566 * b), s = Math.cbrt(.0883024619 * r + .2817188376 * g + .6299787005 * b); return [.2104542553 * l + .793617785 * m - .0040720468 * s, 1.9779984951 * l - 2.428592205 * m + .4505937099 * s, .0259040371 * l + .7827717662 * m - .808675766 * s]; };
const hex = ([L, a, b]) => { const l = (L + .3963377774 * a + .2158037573 * b) ** 3, m = (L - .1055613458 * a - .0638541728 * b) ** 3, s = (L - .0894841775 * a - 1.291485548 * b) ** 3; return "#" + [4.0767416621 * l - 3.3077115913 * m + .2309699292 * s, -1.2684380046 * l + 2.6097574011 * m - .3413193965 * s, -.0041960863 * l - .7034186147 * m + 1.707614701 * s].map(v => Math.round(255 * Math.min(1, Math.max(0, v <= .0031308 ? 12.92 * v : 1.055 * v ** (1 / 2.4) - .055))).toString(16).padStart(2, "0")).join(""); };
const mix = (a, much, b) => { const x = lab(a), y = lab(b); return hex(x.map((v, i) => v * much + y[i] * (1 - much))); };
const inks = ({ thing, dog, page }, night) => {
  const p = night ? mix(dog, .16, "#ffffff") : mix(thing, .05, "#ffffff"), k = night ? mix(thing, .36, page) : mix(thing, .38, dog);
  return { a: dog, b: thing, d: night ? mix(thing, .74, page) : mix(thing, .8, dog), l: night ? mix(thing, .66, dog) : mix(thing, .45, "#ffffff"), k, m: night ? mix(thing, .45, p) : k, p, v: mix(thing, .2, page), gr: mix(thing, night ? .4 : .46, page), cork: mix(thing, .55, p) };
};

rmSync(out, { recursive: true, force: true }); mkdirSync(out, { recursive: true });
for (const [key, name] of Object.entries(NAMES)) writeFileSync(join(out, name + ".svg"), flat(picture(key)) + "\n");
writeFileSync(join(out, "inks.tsv"), ["coat\tmode\t" + ROLES.join("\t"), ...Object.entries(PALETTES).flatMap(([k, p]) => ["light", "dark"].map(mode => { const c = inks(p[mode], mode === "dark"); return [k, mode, ...ROLES.map(r => c[r].toLowerCase())].join("\t"); }))].join("\n") + "\n");
