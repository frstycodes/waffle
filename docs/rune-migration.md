# Handoff: move Waffle from gpui to Rune

Decided 2026-12-10. Waffle's UI is rewritten on [Rune](https://github.com/anomalyco/rune) (`anomalyco/rune`), by
agents, with no throwaway spike first. This file is the brief for the session that starts the work (on a Mac). It
records what was found and decided; nothing below has been built or run yet.

## Decisions already made

- **Full rewrite onto Rune, no spike.** The user is fine rewriting all UI code; agents do the work.
- **Track Rune `dev` closely:** bump the pinned rev about every other day (process below).
- **Waffle keeps shipping on gpui until the Rune app reaches parity**, then gpui and `vendor/gpui-*` go.

## Rune in brief

- Native GPU UI framework in Rust from Anomaly (the opencode team), MIT licensed, created 2026-10-22, about 10k stars.
  Pre-release with no semver: you pin a `dev` rev; `dev` is never rewritten. About 100 PRs merge a day, mostly
  agent-written; two humans (Hona, kitlangton) write about 95% of commits.
- Model: one plain state `S`, `fn view(&S, &mut Cx<S>) -> El`, handlers that take `&mut S` and queue between frames.
  Keyed retained tree; springs animate between commits without re-running the view. `Live<T>` covers high-rate values
  (meters, scroll, zoom) with no view commit; `Tracked`/`Selector`/`region` cache derived data; `virtual_rows`
  virtualizes lists; `memo` shares unchanged subtrees. No entities and no `cx.notify()`.
- Built-ins Waffle needs:
  - Text: `rune-edit` (rich text, inline pills for mentions and emoji, IME, undo), `rune-spell`
  - Media: `rune-media` (video and audio, D3D shared textures, IOSurface)
  - Windowing: `El::native_view` (host an `NSView`/`HWND`, so wry can sit inside it), Mica, Mica Alt and Acrylic via
    `WindowBackdrop`, backdrop blur, group opacity, tray, toasts, global shortcuts, AccessKit
  - Images: animated images with a memory cap (`ImageLimits::with_stream_animations_over`)
  - Components: `rune-kit` and `rune-headless`
- Built for agents: every app runs headless. `--snap` renders PNGs, `--tree` dumps the element tree, and `--script`
  drives input. Use these to check every screen.

### Read first, in the Rune checkout

`README.md`, `AGENTS.md`, `ARCHITECTURE.md`, `crates/rune/README.md` (adding the dependency, the core model),
`REACT.md`, `crates/rune-kit/README.md`, `examples/hello`, `examples/README.md`, and `research/01-gpui-zed-warp.md`
(Rune's own gpui comparison).

## Waffle today

- One crate, `src/`, about 129k lines in 426 files. About 99k touch gpui or `crate::ui`; about 30k don't.
- Already gpui-free and portable as-is: `src/voice/` (9.8k lines), `src/gateway*` and most of `src/discord/` (5k clean;
  `discord/http.rs`, `message.rs` and `profile.rs` touch gpui and need untangling). The same goes for `updater.rs`,
  `memory.rs`, `server_settings/api.rs` and `audit.rs`, and other files with no gpui import.
- The design system (`src/ui/`, 7.3k lines) mirrors shadcn names (see `CLAUDE.md`). `design/` (HTML and `tokens.css`)
  is the source of truth for looks. `PARITY.md` is the feature list to rebuild against.
- gpui deps: `gpui-kit =0.10.0` (with `gpui-fast`), `gpui-motion-kit`, plus vendored, patched copies in `vendor/`
  (`gpui-fast*`, `gpui-base`, `gpui-motion-kit`, `gpui-ce-motion`) wired through `[patch.crates-io]`.
- Platform-specific code that has to keep compiling: `voice/capture_windows.rs`, `voice/video_mf.rs` (Media
  Foundation), Mica/window frame, `activity_frame.rs` (wry 0.57 for Discord Activities).

## Waffle's vendor patches and Rune

About 26 fixes across 23 files carry `Waffle patch` comments. They were checked against Rune's source by reading
only; none of this has been tested.

- **Not needed on Rune (16):**
  - `Entity::query`
  - tooltip owner-only refresh and `redraw`/`refresh_view`
  - hover-freeze wheel refresh
  - image cache leaks in list prepaint and deferred elements
  - double scroll bounce
  - Metal header `build.rs`, display link after close, park/unpark GPU memory (`App::release_gpu_when_hidden`)
  - shader prewarm (`prewarm_gpu`)
  - test-context helpers and synchronous test resize (replaced by headless tooling)
  - anchored, flipping tooltips (`HelpLook::side`), tooltip warm-up (`Tip::Warm`), one tooltip at a time
  - no entrance replay after a hidden window returns ("covered steps")
  - GIF memory cap
- **Probably not needed; verify (5):**
  - hit-testing under transforms
  - no redraw when the window moves
  - mouse release lost in the Windows move loop (Rune drags via `HTCAPTION`)
  - links in message text underlined on hover (rune-kit `Link` has `Hover`)
  - pausing frames when a Windows window is fully covered
- **Still to solve (5):**
  - a hoverable tooltip staying open while the pointer travels into it
  - holding presents so a re-shown window doesn't flash its images
  - a list's max height capping its inferred height
  - CSS-style box-shadow spread growing the corner radii
  - the Windows move/size loop's 15.6 ms forced paint

  Prefer fixing these upstream in Rune (PRs merge fast) over forking.

## Plan

1. **Workspace split.** Move the gpui-free code into a `waffle-core` crate (Discord client and types, gateway, voice,
   updater, storage), with no gpui types in its API. Untangle the three `discord/` files that touch gpui. The gpui app
   then depends on `waffle-core` and keeps shipping.
2. **Rune app beside it.** Add a `waffle-rune` binary crate. Put Rune's `[patch.crates-io]` entries (`winit`,
   `sctk-adwaita`, `parley_engine`, `wgpu-hal`, `naga`, at one rev; check Rune's root `Cargo.toml` for the current
   list) in the workspace root. **Check first** that these patches don't collide with the gpui stack's own `wgpu`,
   `naga` or `winit` versions. If they do, build the Rune app in its own workspace (or a long-lived branch) that
   depends on `waffle-core` by path.
3. **Bump tooling, before any UI.** Write a `make rune-bump` script that:
   - sets one rev on `rune` and every patch entry, taking the patch list from `git show <rev>:Cargo.toml`
   - runs Rune's `scripts/check_rune_pins.py`
   - fails on any Cargo "Patch … was not used" warning
   - runs the checks and snapshot comparisons

   Each bump is one commit with nothing else in it, the changelog entries since the last rev are reviewed, and no bump
   lands right before a release.
4. **Design system on Rune.**
   - Port `design/tokens.css` into Rune theme tokens.
   - Rebuild the shadcn-named components on `rune-kit`/`rune-headless`, keeping the names and props in `CLAUDE.md`.
   - Rebuild the design-system page as a Rune scene, with `--snap` goldens in both themes.
   - Retarget `tools/ui_find.py` and `tools/ui_lint.py` to the new crate. Drop the rules that only fought gpui's
     redraw model (`global-notify`, `waffle-notify`, `hot-notify`, `full-refresh`, cached-column rules).
5. **App shell:** window, title bar and frame, backdrop (Mica on Windows, system material on macOS), three columns,
   overlays and popovers.
6. **Screens, one PR each, each with snapshot goldens:**
   1. server list and DMs
   2. channel list
   3. chat (`virtual_rows`, composer on `rune-edit` with mention and emoji pills)
   4. member list, profiles and popovers
   5. settings and server settings
   6. call stage and video tiles (`rune-media`)
   7. Activities (`El::native_view` + wry)
   8. the rest of `PARITY.md`
7. **Cutover:** the Rune app becomes `waffle`. Delete the gpui app, `vendor/gpui-*` and their patches, and rewrite
   `CLAUDE.md` for Rune.

## Notes for the Mac session

- Rune defaults to its native Metal backend on macOS. Windows-only paths (Mica, Media Foundation, `capture_windows`,
  the move loop) can't be checked there: keep them compiling behind `cfg` and leave them for verification on Windows.
- Headless `--snap`/`--tree` runs the same anywhere, so screens can be checked on the Mac.
- The current `CLAUDE.md` rules (lint ratchet, file length, no vendor edits without asking, overflow, pointer
  occlusion) still bind the gpui code until cutover. Write the Rune-side equivalents into `CLAUDE.md` as the new
  crate gets them.
