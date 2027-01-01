// Writes Waffle's badges for the app: node design/badges/export.mjs
// Each becomes assets/badges/<Discord's id>.svg, which src/profile/badges.rs looks up by that id.
import { mkdirSync, rmSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const { badges, draw } = createRequire(import.meta.url)("./art.js");
const out = join(dirname(fileURLToPath(import.meta.url)), "../../assets/badges");
// GAP: drawn from their names alone, Discord's own art for these was never seen; the app shows Discord's image for them.
const UNSEEN = ["orb_void", "april_fools_2026", "gifting", "account_age", "streaming", "game_time", "game_variety"];
// Waffle marks a boosted server nowhere yet.
const UNUSED = ["server_boost"];

rmSync(out, { recursive: true, force: true });
mkdirSync(out, { recursive: true });
for (const [id] of badges.flatMap(([, list]) => list))
  if (![...UNSEEN, ...UNUSED].some(skip => id.startsWith(skip))) writeFileSync(join(out, `${id}.svg`), draw(id, "b") + "\n");
