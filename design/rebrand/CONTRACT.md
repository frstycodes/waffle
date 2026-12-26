# A direction in one file

`directions.js` re-exports each direction: `export { default as cone } from "./cone.js";`. The export name is its key (`data-dir`, URL hash). `app.js` calls these; everything marked optional may be left out.

```js
export default {
  name, idea, weak, line,          // tab name; one-sentence idea; "Its weak spot: ..."; a sample headline
  type: "X in the app, Y for the name",
  swatch: [["Name", "#hex", "#ink on it"], ...],   // 4 or 5
  fonts: "Family:wght@400..700&family=Other:wght@800",   // optional, Google Fonts css2 syntax
  css: `...`,                      // injected once; start every rule with [data-dir=KEY]
  layout: "split" | "over",        // first run: art in a panel beside the step (.toy), or art behind everything
  icon(v) { return ["full", svg] },     // v 0..3, four app-icon colourings, svg viewBox 0 0 100 100, art fills the tile
  mark(ctx) { return svg },        // the home button in the server rail, 44px, fills its tile
  heroBg(theme) { return "#hex" },
  hero(el, ctx) { return { stop() {} } },          // the impressive moment, fills el
  start(el, ctx) { return { set(step) {}, stop() {} } },  // el is .toy (split) or .run (over); step 0 to 2
  typing() { return html },        // about 24x22, animates only under .typing.on
  word(h) { return html },         // optional: a drawn wordmark; default is the text "waffle" set with --word
  dock() { return html },          // optional: a mark beside "Kitchen" in the voice dock
  fresh(n) { return html },        // optional: the unread divider; keep the text "N new" and class "newline" or "missed"
  reply(html) { return html },     // optional: wraps the line that says which message this one answers
  spoiler(el, ctx) { return { stop() {} } },       // optional: covers a hidden picture; el is a button.spoil with an img in it
  chat(stage, ctx) { return { stop() {} } },       // optional, after the chat screen is drawn
  call(el, ctx) { return { talk(set) {}, stop() {} } },   // optional: el is .tiles, holding a .ct[data-p] per person
  talk(set, ctx) {},               // optional: the set of people talking changed, on any screen
}
```

`ctx`: `{ still, theme, small, later(fn, ms), pic(id, size), people, call, talking(), av(key, size) }`. `still` is reduced motion: draw the final state, no loops. Every `stop()` must cancel frames, observers and listeners and free WebGL.

Tokens to set per direction in css, for `[data-dir=KEY]`: `--ui` (font family name), `--word` (font shorthand for the name), `--track`, `--fill --fill2 --onfill` (primary button, its hover, its text), `--tint` (selected reaction), `--aink` (accent as text), `--r1 --r2 --r3` (radii). Per theme, `[data-dir=KEY][data-theme=dark|light]`: `--side --page --raise --ink --mute --dock` where the defaults don't fit. `--on` is the green for online and talking, `--alert` the red for unread; keep both.

`gl.js` has `screen(el, fragmentShader)`: a canvas over el, one triangle, uniforms `res` and `px`. `fork.js` and `plate.js` show it in use.
