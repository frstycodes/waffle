# Waffle

A lightweight Discord client in Rust and gpui (the crate and data folders still use its first name, Waffle).

A lightweight Discord desktop client in Rust and [gpui](https://www.gpui.rs): messaging, voice, video and Go Live.

Personal project. `assets/discord/` holds Discord's own icons and fonts, kept for reference only: no build compiles
them in, and none may (see `assets/discord/README.md`).

## Feature parity

The goal is 1:1 parity with Discord's desktop client. Screens are compared side by side with the official client
and measured values come from its own CSS. [`PARITY.md`](PARITY.md) lists every gap with its effort, easy wins first; macOS is the most tested.

| Area | State | Notes |
|---|---|---|
| Sign-in | Partial | QR code from the Discord mobile app, several accounts. No email and password yet. |
| Servers and channels | Works | Rail with folders and drag reordering, categories, mute dimming, quick switcher, channel and server menus, create server and channel, invites, joining and onboarding. |
| Messages | Works | Discord markdown, embeds, inline GIFs and video, stickers, polls, reactions, replies, forwards, system messages, search with filters. |
| Composer | Works | Mention and emoji autocomplete, per-channel drafts, uploads by paste or drop, emoji, GIF and sticker pickers, app commands, send options. |
| Threads and forums | Mostly works | Threads popout, thread menu, forum post list. Threads open in the main view, not Discord's split pane. |
| DMs and calls | Mostly works | Friends, message requests, group DMs, DM calls. |
| Voice, video and Go Live | Mostly works | Real audio, DAVE, push-to-talk, noise suppression, soundboard, stage channels, call view, PiP, Go Live. Native camera capture is an experiment. |
| Members and profiles | Works | Role groups, nameplates, server nicknames and avatars, profile popout, status menu. |
| Inbox and pins | Works | Unreads and Mentions, pinned messages as cards. |
| Settings | Mostly works | Discord's settings layout with search, keybinds with a global keyboard hook, server and channel settings, Mod View. |
| Notifications | Works | System notifications with Discord's rules, Dock badge, sound cues (macOS). |
| Platforms | Partial | macOS (Apple silicon and Intel) and Windows builds with a built-in updater. No Linux build. |

### Features

**Servers and navigation**
- Server rail with folders, unread and mention badges, and drag to reorder or to make a folder.
- Channel list with categories, mute dimming, Hide Muted Channels, drafts marked with a pencil, resizable sidebar.
- Drag channels to reorder or into a category, and drag people between voice channels.
- Quick switcher (Ctrl/Cmd+K), Esc to mark read, Alt+↑/↓ between channels, Favorites.
- Create a server or channel (stage included), invite dialogs, joining with rules screening and onboarding.
- Announcement channels: publish, follow and the followed-source line. Scheduled events and the create event flow.
- Right-click menus rebuilt from Discord's own: user, message, channel, voice channel, category, server, folder.

**Messages and composer**
- Discord markdown: headings, lists, quotes, subtext, masked links, spoilers, timestamps.
- Embeds with Discord's card styling, link previews, components v2, bot buttons and selects, polls with live results.
- GIFs, animated WebP and APNG stickers inline; H.264 video attachments with a player; image gallery and viewer.
- Replies with the @ ON/OFF toggle, forwards to up to five places, reactions with Who Reacted, pins, Mark Unread.
- System messages, blocked-message rows, compact mode, text-to-speech.
- `:` emoji and `@` mention autocomplete, app commands with options, emoticons converted to emoji.
- Per-channel drafts kept across restarts; uploads by picker, paste or drop; voice messages; send options.
- Emoji, GIF and sticker pickers in one tabbed popover, with recents and server emoji.
- Search with `from:`, `mentions:`, `has:`, `in:`, `before:`, `after:`, `during:`, `pinned:`, in servers and DMs.

**Threads and forums**
- Thread chips under messages, joined threads nested under their channel, the Threads popout and thread menu.
- Forum and media channels: post list, New Post, open a post as a thread.

**DMs and calls**
- Friends page (Online, All, Pending, Blocked), Add Friend, Active Now, message requests.
- Group DMs: start, edit, leave and mention; DM and group calls with camera.

**Voice, video and Go Live**
- Real voice with DAVE end-to-end encryption, Discord's connection stages and the connection details popout.
- Push-to-talk, voice activity, noise suppression, echo cancellation, input profiles, mic test, per-user volume.
- Call view with Discord's tile order, speaking rings, side chat, popout window and a stacked picture-in-picture.
- Go Live of a screen, app or window, stream previews on tiles and LIVE rows, Watch Stream.
- Soundboard with emoji effects, stage channels (audience, speakers, requests, end stage), voice channel status.
- Activities in a call; the in-game overlay with voice roster and chat toasts.

**Members and profiles**
- Member list with role groups, owner crown, nameplates, server nicknames and avatars.
- Profile popout and full profile: effects, frames, themes, server tag, roles, mutual friends and servers, notes.
- Profile editor for your account and per server; status menu with timed presence and custom status.
- Activity status from the games you run, and other people's activities on profiles and member rows.

**Inbox, moderation and notifications**
- Inbox with Unreads, Mentions (with filter chips) and Saved.
- Mod View, report flows, server settings (roles, members, permissions, audit log), channel settings with overwrites.
- System notifications with Discord's rules (DND, muted servers and channels, levels), Dock badge, sound cues.

**Settings and desktop**
- Discord's settings layout with every setting searchable.
- Appearance: Light, Dark and Midnight, fonts, app icon, sidebar material, UI density, zoom.
- Accessibility: high contrast, saturation, reduced motion, text size, message spacing, link underlines.
- Global keybinds through a keyboard hook, so held combos and bare keys work while other apps have focus.
- Several accounts, a crash log, a framerate counter, and a built-in updater.

### Known gaps
- Sign-in is QR only. Password, email, phone and 2FA changes link to discord.com.
- Lottie animations (most of Discord's own sticker packs, some effects) don't play: there is no Lottie player.
- Videos other than H.264 open in the browser.
- Threads open in the main view, not in Discord's split pane beside the channel.
- Native camera capture (virtual cameras such as OBS) is an experiment, off by default.
- No Linux build; Windows is less tested than macOS.
- Nitro, Shop, Server Boosts and purchases aren't built.

## Build

Rust stable (pinned by `rust-toolchain.toml`).

```sh
cargo run
```

Sign in by scanning the QR code with the Discord mobile app.

### Windows

Not yet built or tested on Windows. Expected needs:

- [Rust](https://rustup.rs) with the MSVC toolchain
- Visual Studio Build Tools with "Desktop development with C++"
- [CMake](https://cmake.org/download/) on `PATH` (Opus is built from source)

Known gaps on Windows: Go Live (screen capture is macOS-only), sound cues (macOS-only), and debug sign-ins are
saved under `%APPDATA%\Waffle`.

## How to release

Release builds update themselves at launch from this repository's GitHub Releases (debug builds and
`WAFFLE_DEMO` runs never do).

1. Bump `version` in `Cargo.toml` (e.g. `0.2.0`), run `cargo check` so `Cargo.lock` follows, and commit.
2. Tag that commit with the same version and push it:

   ```sh
   git tag v0.2.0
   git push origin v0.2.0
   ```

`.github/workflows/release.yml` checks the tag matches `Cargo.toml`, creates the release, and attaches, each with
a `.sha256`:

- installers: `waffle-macos-aarch64.dmg`, `waffle-macos-x86_64.dmg`, `waffle-windows-x86_64-setup.exe` (per-user, no admin)
- what the updater downloads: `waffle-macos-*.zip` (zipped `Waffle.app`) and `waffle-windows-x86_64.zip`

Updates are signed once `packaging/update-key.pub` holds a key; until then the app checks only the checksum. To turn
it on, make the pair with [minisign](https://jedisct1.github.io/minisign/) and commit the public half:

```sh
minisign -G -W -p packaging/update-key.pub -s ~/waffle-update.key
gh secret set UPDATE_SIGNING_KEY < ~/waffle-update.key
```

Keep `~/waffle-update.key` somewhere safe, such as a password manager, and never commit it. Installed apps accept no
other key: without it they can't update themselves again.

Once the release is out, the same run deploys `site/` to trywaffle.dev. It needs a Cloudflare API token (the "Edit
Cloudflare Workers" template, limited to the account and the trywaffle.dev zone) and the account's id; each command asks for its value:

```sh
gh secret set CLOUDFLARE_API_TOKEN
gh secret set CLOUDFLARE_ACCOUNT_ID
```

Without them the release still goes out and the website step says it was skipped.

Running copies older than the tag download theirs on next launch and restart into it.

## Where things are

- `src/` app: `main.rs` state, `layout.rs` frame, `sidebar.rs`, `chat.rs`, `panel.rs`, `call.rs`, `settings.rs`
- `src/voice/` voice, video and Go Live engine
- `PARITY.md` what matches Discord, what doesn't, and what to build next
