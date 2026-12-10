# Handoff: move Waffle from gpui to Rune

Decided 2026-12-10. Waffle's UI is rewritten on [Rune](https://github.com/anomalyco/rune) (`anomalyco/rune`), by
agents, with no throwaway spike first. This file is the brief for the session that starts the work (on a Mac). It
records what was found and decided; nothing below has been built or run yet.

## Decisions already made

- **Full rewrite onto Rune, no spike.** The user is fine rewriting all UI code; agents do the work.
- **Track Rune `dev` closely:** bump the pinned rev about every other day (process below).
- **Waffle keeps shipping on gpui until the Rune app reaches parity**, then gpui and `vendor/gpui-*` go.
- **Components first.** Before any screen, build the whole shadcn/ui library natively with proper variants
  (enums, not placement methods like `on_sidebar()`), folding Waffle's one-offs in through a triage.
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

1. **Rune crate, pins and bump tooling.** Add a `waffle-rune` crate (a library for the components, a binary for the
   app). Put Rune's `[patch.crates-io]` entries (`winit`, `sctk-adwaita`, `parley_engine`, `wgpu-hal`, `naga`, at one
   rev; check Rune's root `Cargo.toml` for the current list) in the workspace root. **Check first** that these patches
   don't collide with the gpui stack's own `wgpu`, `naga` or `winit` versions. If they do, give the Rune side its own
   workspace (or a long-lived branch). Then write a `make rune-bump` script that:
   - sets one rev on `rune` and every patch entry, taking the patch list from `git show <rev>:Cargo.toml`
   - runs Rune's `scripts/check_rune_pins.py`
   - fails on any Cargo "Patch … was not used" warning
   - runs the checks and snapshot comparisons

   Each bump is one commit with nothing else in it, the changelog entries since the last rev are reviewed, and no bump
   lands right before a release.
2. **Workspace split, alongside everything below.** Move the gpui-free code into a `waffle-core` crate (Discord client
   and types, gateway, voice, updater, storage), with no gpui types in its API. Untangle the three `discord/` files
   that touch gpui. The gpui app then depends on `waffle-core` and keeps shipping. It touches no UI, so a separate
   session can do it while steps 3 and 4 run.
3. **Triage the one-offs** (section below). Every allowed exception in `src/ui/ONE_OFFS.md` becomes a variant, a new
   component, a composition of existing ones, a kept one-off, or nothing on Rune. Done first, so the component API
   includes what the app needs.
4. **The component library** (section below): shadcn's library, component for component and variant for variant,
   with a gallery that mirrors ui.shadcn.com. Nothing app-specific is built until it's done.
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

Steps 1, 3, 4, 5 and 6 run in order with the strong model leading: they set the patterns every agent copies. Step 2
runs beside them. Inside steps 3 and 4, the mechanical parts fan out to cheaper agents (see each section). Steps 7
and 8 run at the same time.

## The component library

The current `crate::ui` borrows shadcn's names but not its discipline. Looks are bolted on as methods named after
where a component sits: `Field::on_sidebar()`, `Control::on_stage()` / `flat()` / `round()` / `stacked()`,
`Face::bare()`, `Button::bordered()` / `danger()` / `round()`, `Progress::thin()`, `Tabs::accent()`,
`FeedCard::positive_icon()`. Only 8 components have proper enums (`ButtonVariant`, `ButtonSize`, `ButtonScope`,
`BadgeVariant`, `InputSize`, `SliderVariant`, `TabsVariant`, `ToggleSize`). The rewrite fixes that.

**Goal:** the library as shadcn/ui ships it on ui.shadcn.com, natively: the same components, the same anatomy, the
same variants and sizes, the same props, the same behaviour, in Waffle's tokens (honey `primary`, `accent_wash` for
shadcn's `accent`).

**Rules for variants (write them into `CLAUDE.md` for the Rune crate):**
- **A look is an enum, never a method.** Every component that shadcn styles with `cva` gets `variant` and `size`
  enums with exactly shadcn's names and defaults (`Button`: `Default`, `Destructive`, `Outline`, `Secondary`, `Ghost`,
  `Link`; sizes `Default`, `Sm`, `Lg`, `Icon`, `IconSm`, `IconLg`), and one `match` that says what each looks like.
  Waffle-only looks are extra members of the same enum, each with a doc comment saying why shadcn's set lacks it.
- **Booleans only where shadcn has them:** `disabled`, `checked`, `pressed`, `open`, `required`, `invalid`
  (`aria-invalid`). No boolean that changes a look.
- **Where it sits isn't a variant.**
  - When shadcn has a part for a place, use that part. `on_sidebar()` becomes shadcn's `SidebarInput`, and sidebar
    buttons become `SidebarMenuButton`.
  - When a surface has its own ink (call stage, media, art), it's a token scope that the region sets: a subtree that
    overrides theme tokens, the way shadcn scopes CSS variables or `.dark`. A component never knows where it sits.
    `on_stage()` and `ButtonScope` both become a scope.
- **Compound anatomy as shadcn has it:**
  - `Card` → `CardHeader`, `CardTitle`, `CardDescription`, `CardAction`, `CardContent`, `CardFooter`
  - `Dialog` → `DialogTrigger`, `DialogContent`, `DialogHeader`, `DialogFooter`, `DialogTitle`, `DialogDescription`,
    `DialogClose`
  - and the same for `DropdownMenu`, `Select`, `Field`, `Item`, `Sidebar`, `Tabs` and the rest

  Each part is a component with its own props.
- **Behaviour from `rune-headless`** (WAI-ARIA, like Radix under shadcn): focus, keyboard, roles and labels. Looks
  come from the component. Check `rune-kit` for pieces worth wrapping, but the API is shadcn's, not rune-kit's.
- **Controlled and uncontrolled as shadcn:** `.value()` with `.on_value_change()`, `.checked()` with
  `.on_checked_change()`, `.open()` with `.on_open_change()`, and a `default_*` for each.

**Scope: every component on ui.shadcn.com,** including those Waffle doesn't use yet, because the library comes
before the app:
- Accordion, Alert, Alert Dialog, Aspect Ratio, Avatar, Badge, Breadcrumb
- Button, Button Group, Calendar, Card, Carousel, Chart, Checkbox, Collapsible, Combobox, Command, Context Menu
- Data Table, Date Picker, Dialog, Drawer, Dropdown Menu, Empty, Field, Hover Card
- Input, Input Group, Input OTP, Item, Kbd, Label, Menubar, Native Select, Navigation Menu
- Pagination, Popover, Progress, Radio Group, Resizable, Scroll Area, Select, Separator, Sheet, Sidebar
- Skeleton, Slider, Sonner, Spinner, Switch, Table, Tabs, Textarea, Toggle, Toggle Group, Tooltip, Typography

Read the live site and the shadcn source (`apps/v4/registry/new-york-v4/ui/*.tsx` in `shadcn-ui/ui`) for each
component's variants, sizes and parts at the time of the port. The list above is from memory, as of late 2026.
Web-only pieces (Form's react-hook-form glue) become the native equivalent (`Field` with validation state).

**The gallery:** a Rune app (`WAVE_DESIGN=1` successor) laid out like ui.shadcn.com.
- A sidebar of components; each page shows the demo, every example from shadcn's docs page, every variant and size,
  and the props table.
- It's checked in both themes with `--snap` goldens per page, plus `--tree` checks for roles and keyboard.
- The goldens become the library's regression tests.

**Order and parallelism:**
1. **Lead (strong model) builds the foundations:**
   - tokens from `design/tokens.css`
   - the token-scope mechanism
   - the variant/size pattern
   - the gallery shell
   - three reference components covering the patterns:
     - `Button` (variants and sizes)
     - `Dialog` (compound, overlay, focus trap)
     - `Select` (headless behaviour, popover, keyboard)
2. **Cheaper agents, one component each, in parallel.** Each gets: its shadcn source and docs page, the three
   references, and the triage rows that land on it. Each delivers the component, its gallery page and goldens.
   Dependencies set the waves (`Command` before `Combobox`, `Popover` before `DatePicker`, `Button` before almost
   everything).
3. **Lead review:** each component's API against shadcn's, and its goldens against the shadcn site in both themes.

## Triage of the one-offs

`src/ui/ONE_OFFS.md` lists about 1,000 allowed exceptions. Most belong to gpui's redraw and task model and don't
carry over (`global-notify` 366; `detached-task` 278, `unbounded-growth` 76, `hot-notify` 3, `render-work` 15,
`main-thread-io` 9 and `endless-animation` 10 get re-checked as each unit is ported). The ones that shape the
component library, about 230, are:
- `raw-margin` 64, `custom-mark` 35, `custom-button` 28, `custom-component` 27, `custom-badge` 23
- `custom-surface` 19, `raw-floating` 12, `raw-px` 12, `unvirtualized-list` 12, `raw-truncate` 6
- `custom-divider` 5, `titlebar-clearance` 3

Each of these gets one verdict:
- **Variant:** a new enum member on an existing component. Example: "`ui::round_button` lacks an accent-filled play
  button" becomes `Button` variant or size.
- **Component:** a new component. It takes the shadcn name if shadcn has the thing, otherwise it's a Waffle component
  in its own file with a shadcn-style API.
- **Part:** a part of a compound component, like `SidebarMenuAction` or `CardAction`.
- **Composition:** existing components arranged together, with nothing new.
- **Keep:** a real one-off, with its reason restated.
- **Gone:** a gpui-only problem with no equivalent on Rune.

The output is `docs/rune-port/one-offs-triage.tsv`, with columns: rule, file, allow reason, verdict, target
component, new variant/part name, notes.
- **Cheaper agents draft it in parallel, one batch of rules each.** They read only: the allow line, the code around
  it, and shadcn's docs for the candidate component.
- **The lead decides.** It merges duplicates (the lint already flags near-identical allows), and checks that a new
  variant really is a look and not a placement. Most of the 35 `custom-mark`s should collapse into a few `Badge`
  variants and one corner-mark part.
- **Approved rows go to the components they land on** and the component agents in step 4 build them.
- **Nothing triaged as Variant, Part or Component may stay a one-off in the Rune app.**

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
- **A component map:** each old `crate::ui` call to its new form. Old placement methods map to the new variant, part
  or scope (`Field::on_sidebar()` → `SidebarInput`, `Control::on_stage()` → the stage token scope). Each triaged
  one-off maps to the variant, part or component that replaced it, from `one-offs-triage.tsv`.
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
