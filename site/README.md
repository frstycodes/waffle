# trywaffle.dev

A static page with no build step.

- Preview: `python3 site/serve.py`, then open http://localhost:4320
- Deploy: every release does it (`.github/workflows/release.yml`); by hand, `npx wrangler deploy` from this folder

Memory figures live only in `public/js/numbers.js`. `public/shots/` is the app itself, in every coat by day and night, plus a phone-shaped cut of each (`-slim`): the demo scenes `website` and `website-narrow` (`src/demo/website.rs`), shot with `cargo build --features shots` and `WAFFLE_SHOT`. Shoot them again when the app's look changes. `public/icons/` is Icon Composer's own export of `design/icon`. `public/share.jpg` is the first screen at 1200 by 630.

How the page is drawn: `js/dog.js` is the dog, `js/path.js` its way through the page, `js/ground.js` the felt and the ball's line, `js/letters.js` the headlines, and `js/site.js` puts them together.

The scenery is painted in code when the page opens; there are no image files. `js/paint.js` has each thing on its own (the chalet, trees, cows), `js/valley.js` what's far away, `js/meadow.js` the first screen, `js/places.js` the smaller places further down, and `js/turf.js` the grass and wind. Everything stops after two and a half minutes with nobody about.

## Before it goes live

- Measure both apps again, side by side on the same release, and add the minimised and in-a-call states back.
- Ship it with the rebrand. The page shows its window, colours and Dock icons, which the released app doesn't have.
- Host the display font (Bagel Fat One) here instead of loading it from Google Fonts.
