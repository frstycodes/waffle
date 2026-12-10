# Handoff: move Waffle from gpui to Rune

Decided 2026-12-10. Waffle's UI is rewritten on [Rune](https://github.com/anomalyco/rune) (`anomalyco/rune`), by
agents, with no throwaway spike first. This file is the brief for the session that starts the work (on a Mac). It
records what was found and decided; nothing below has been built or run yet.

## Decisions already made

- **Full rewrite onto Rune, no spike.** The user is fine rewriting all UI code; agents do the work.
- **Track Rune `dev` closely:** bump the pinned rev about every other day (process below).
- **Waffle keeps shipping on gpui until the Rune app reaches parity**, then gpui and `vendor/gpui-*` go.
- **Port in parallel, as much as possible.** The strong model sets the foundations and writes a gpui-to-Rune porting
  guide; then many cheaper agents port the plain one-to-one units from it at once.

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
   overlays and popovers. Fix the shape of the app state `S` and how it splits into slices.
6. **Reference ports, then the porting guide.** Port three units by hand with the strong model, chosen to cover the
   patterns: one simple view (a settings page), one long list (the channel list, `virtual_rows`), and one floating
   surface (a popover or menu). Then write `docs/rune-port/GUIDE.md` from them (contents below).
7. **Parallel port.** Many cheaper agents port the remaining units one-to-one from the guide (see "Running the port in
   parallel").
8. **Hard units stay with the strong model:** chat (message list, composer on `rune-edit` with mention and emoji pills),
   call stage and video tiles (`rune-media`), Activities (`El::native_view` + wry), the window frame, and anything with
   `unsafe` or platform code.
9. **Cutover:** the Rune app becomes `waffle`. Delete the gpui app, `vendor/gpui-*` and their patches, and rewrite
   `CLAUDE.md` for Rune.

Steps 1 to 6 run in order, in one session, with the strong model: they set the patterns every agent copies. Steps 7
and 8 run at the same time.

## The porting guide (`docs/rune-port/GUIDE.md`)

The guide is what makes cheap agents safe: they follow it instead of inventing patterns. It holds:

- **A concept map, gpui to Rune, with a before/after snippet for each row:**
  - `Entity` + `Render` → a slice of `S` + a `view` function
  - `cx.notify()` → nothing (state changes recommit)
  - `cx.listener` → `.on_press(|s: &mut S, tx| …)`
  - `cx.spawn` / `background_spawn` → `rune::task::spawn`; debounced search → `rune::Latest`
  - `list` / `uniform_list` + `ListState` → `El::virtual_rows`
  - cached views → `memo` / `region`
  - `anchored` / `deferred` / `ui::Popover::floating` → Rune's popover and overlay
  - `InputState` / `TextInput` → `rune-edit`
  - gpui animations / `gpui-motion-kit` → `motion` springs
  - per-entity tickers (meters, `VideoPlayer`) → `Live<T>`
  - actions and key bindings → Rune's keymap
  - tooltips → Rune's help elements
- **A component map:** each `crate::ui` component (shadcn name) to its Rune-side version. The names stay the same, so
  most ports change imports and builder calls, not structure.
- **State rules:** where a unit's state lives in `S`, how it reads shared data (guilds, users, messages), and how it
  sends events to `waffle-core`.
- **The per-unit checklist:**
  - it compiles; clippy passes
  - `--snap` goldens in both themes; `--tree` shows the expected roles and labels
  - worst-case data (the longest name, 99+ counts, an empty list, a missing avatar, the minimum window width)
  - the Rune-side lint is clean
  - every behaviour in the gpui file is kept, including its comments' reasons
- **The three worked examples** from step 6, with their diffs.
- **An open questions list:** agents append to it rather than guessing. When two agents hit the same gap, the lead
  answers it in the guide (and adds a component or helper if one is missing) before more agents start.

## Running the port in parallel

- **Manifest:** `docs/rune-port/manifest.tsv` lists every UI unit with columns: unit, gpui files, lines, depends on,
  tier, status, branch.
  - A unit is one module or view, about 1.5k gpui lines at most.
  - Tier is `cheap` or `strong` (step 8's list, plus anything the guide doesn't cover).
  - Order by dependency: leaf components and dialogs first, then views, then the columns that hold them.
- **One agent per unit**, on the cheaper model (Sonnet for 1:1 ports). Each agent:
  - works in its own worktree and branch
  - reads `GUIDE.md`, its gpui files and the Rune versions of what they use
  - writes only its unit's new files
  - runs the checklist
  - reports gaps to the open questions list instead of working around them
- **No two agents share a file.** The lead (strong model) alone owns the shared pieces: the app state `S`, the
  design-system crate, `GUIDE.md` and the manifest. An agent that needs a new field or component asks for it in its
  report; it doesn't add it.
- **Waves:** run a wave of units whose dependencies are done. Then the lead reviews and merges the wave, updates the
  guide from its open questions, and starts the next wave. A strong-model reviewer checks each unit's diff and
  snapshots against the gpui original before merge.
- **Scale:** in Claude Code, ask for it in words ("use a workflow" or "fan out agents") so the session may run many
  agents at once. The default guideline is under 10 agents per workflow unless you say otherwise; raise it in
  `/config` (Dynamic workflow size) or in the request.
- **Rune bumps pause during a wave.** Bump between waves, so every agent in a wave ports against the same rev.

## Notes for the Mac session

- Rune defaults to its native Metal backend on macOS. Windows-only paths (Mica, Media Foundation, `capture_windows`,
  the move loop) can't be checked there: keep them compiling behind `cfg` and leave them for verification on Windows.
- Headless `--snap`/`--tree` runs the same anywhere, so screens can be checked on the Mac.
- The current `CLAUDE.md` rules (lint ratchet, file length, no vendor edits without asking, overflow, pointer
  occlusion) still bind the gpui code until cutover. Write the Rune-side equivalents into `CLAUDE.md` as the new
  crate gets them.
