# Waffle ↔ Discord parity

What Waffle does, what it doesn't, and what to build next, measured against Discord's desktop client.

Audited 2026-12-07 by reading `src/` feature by feature. Nothing was run, so "works" means the code is complete,
not that it was checked against Discord side by side. Discord's behaviour for each gap is specified in
[docs/discord-parity-gaps.md](docs/discord-parity-gaps.md) (cited as §1.6 etc.). That file's "Waffle has today" lines
predate this audit and are often stale; this file wins.

Effort for what's left: **S** under half a day (UI only, or an endpoint Waffle already calls), **M** one to three
days, **L** more, or new infrastructure.

## Where things stand

| Area | State | Biggest gaps |
|---|---|---|
| Messaging and composer | Mostly works | Lottie, voice message recording, super reactions |
| Navigation, servers, DMs | Mostly works | Forum Hide After Inactivity, Friends Since and friend wave |
| Profiles and presence | Mostly works | Game profiles, Ask to Join, per-server banner |
| Voice, video and calls | Mostly works | Camera and Go Live sending unverified, Streamer Mode, clips, attenuation off Windows |
| Settings and the app | Mostly works | Account security links out, open at login, Windows taskbar badge, localisation |
| Server settings and moderation | Mostly works | Require 2FA for moderation |
| Linux | Missing | No build: capture, tray, key hook, game detection, updater all absent |

## 1. Easy wins (S), most visible first

Each is under half a day. Start at the top.

### Bugs
- [x] **Ban never deletes message history.** Every ban path (user menu, Mod View, member page, bulk ban) now opens
  one confirm with Discord's reason and delete-history choices; the reason goes to the audit log. `src/ban.rs`
- [x] **Drafts lose their reply target on restart.** The reply target is saved with the draft. `src/drafts.rs`

### Messages and composer
- [x] Message hover bar quick reactions: the tooltip names the emoji and flips to remove once you've reacted
  ("Click to react with :x:" / "Click to remove :x:"), and emoji you can't use here are skipped. Ours says
  "Click to react" on all three and can offer a locked server emoji. `src/chat/attachments.rs:285`, `src/chat.rs:502`
- [x] End poll early: creator's End Poll, `POST /channels/{c}/polls/{m}/expire`. §1.5, `src/poll.rs`
- [x] Emoji skin tones: the selector beside search. `src/overlays/emoji.rs:240` (GAP)
- [x] Code block language label above the block. §1.14, `src/chat/attachments.rs:139` (GAP) Shipped as a file-type icon top right beside Copy, the name in its tooltip.
- [x] Image attachments: file-size badge and hover Download button (file cards have both). `src/chat/attachments.rs:100`
- [x] Apps button in the composer, opening the command picker. §1.6, `src/chat/composer.rs:34`
- [x] GIF picker: Shift+click inserts the URL, right-click copies the link. §1.20, `src/gif.rs`
- [x] Lock on emoji you can't use in `:` autocomplete. §1.2, `src/composer_emoji.rs` Shipped as one Nitro row in the suggestions.
- [ ] Sticker "Join to use" reason and hover card for other servers' stickers. §1.1, `src/stickers.rs`
- [ ] Forward picker: grey out places you can't post in, with Discord's reason. §1.4, `src/forward.rs`
- [x] Reaction limit: block the 21st distinct emoji on a message. §1.11
- [x] Reaction picker opens beside the message, not at the pointer. `src/overlays/emoji.rs:55`
- [x] Pins list loads only the first 50. Page with `before`. `src/discord/client.rs:336`
- [x] Emoticon conversion happens silently on send; offer it inline as Discord does. §1.2, `src/emoticons.rs:36` Tab swaps it.

### Navigation, threads, DMs
- [x] Edit Thread: name, slowmode, Hide After Inactivity (`PATCH` name, `rate_limit_per_user`,
  `auto_archive_duration`). §2.8, `src/channel_menu/thread.rs`
- [x] Thread menu: Mute Thread and Notification Settings work once you've joined; Discord disables them until then too. §2.8
- [ ] Forum channel settings: Hide After Inactivity picker (1h, 24h, 3d, 1w). §2.9, `src/channel_settings/pages.rs:76`
- [x] "+" beside the Direct Messages header, opening New Message. `src/sidebar/channels.rs:158`
- [x] Duplicate group guard: "Confirm New Group" when a group with the same members exists. §2.3, `src/group_dm.rs:5`
- [x] Folder Settings: colour picker (rename works). `src/channel_menu/server.rs:337`
- [x] Bans page search covers only the loaded page. `src/server_settings/lists.rs:694`

### Profiles
- [x] Note button: not a gap. Discord's opens the full profile at its Note, as ours does.
- [x] "Notify friends when you go live" switch: the setting is read but has no control. `src/settings/proto.rs:48`
- [x] Role popout and @role card stop at 100 members: virtualise and show everyone cached. `src/role_popout.rs:22` (GAP)
- [x] Legacy username toggle on Main Profile (`legacy_username`). `src/settings/profiles.rs`
- [ ] Application identities in connections (`/users/{id}/application-identities`). `src/profile/connections.rs`
- [ ] Verified recolour and tooltip for Twitter, Bluesky and Mastodon connections. `src/profile/connections.rs:44`
- [ ] Registered games: Edit name and Report in the More menu. `src/settings/games.rs`

### Voice and calls
- [x] Per-user volume goes to 400% with a value readout, as Discord's. `src/user_menu.rs:222`
- [x] Push-to-talk delays: not a gap. Discord has only the release delay (0 to 2000ms), which we have.
- [x] Call tiles fall back to the banner colour before a hash of the user ID, as Discord. `src/call/tiles.rs:299`
- [x] Connection details: Discord's card shows the average ping, not a median; ours now does too. `src/call/dock.rs:312`
- [x] Soundboard picker: Discord's top sounds and sort by use. §4.2
- [ ] Camera-on sound cue. `src/sounds.rs`

### Settings and keyboard
- [x] ⌘/Ctrl+, opens Settings. `src/app_keys.rs`
- [x] ⌘/Ctrl+B, I, U wrap the selection in bold, italic, underline. §5.6, `src/chat/composer.rs`
- [x] ⌘/Ctrl+Alt+← jumps to the call's channel, as Discord binds it beside ⌘/Ctrl+Alt+Shift+V (Discord has no Ctrl+Alt+@, and ⌘/Ctrl+Alt+→ already toggles the last server). §5.6, `src/shortcuts.rs`
- [x] Keybinds: say which action a recorded combo already belongs to. §5.6, `src/settings.rs:856`

### Server settings
- [x] Rename emoji, stickers and soundboard sounds (`PATCH` each). `src/server_settings/api.rs:267`, `:282`, `:295`
- [x] Webhooks: rename, move channel, change avatar. `src/server_settings/api.rs:335`
- [x] Roles → Members: Add Members (the call exists, only undo uses it). `src/server_settings/roles.rs:515`
- [x] Role editor: role icon (fields are parsed, not editable). `src/server_settings/api.rs:171`
- [ ] Safety: Require 2FA for moderation (owner); the safety alerts channel is done. `src/server_settings/view.rs:570`
- [x] Welcome screen: `GET`/`PATCH /guilds/{id}/welcome-screen`.
- [x] Enable Community: let the owner pick the rules and updates channels instead of always creating them.
  `src/server_settings/api.rs:130`

## 2. Medium (M)

### Messages and composer
- [x] Code syntax highlighting by language tag. §1.14, `src/chat/markdown.rs:135` Already shipped.
- [x] Spoilers: a grey veil that fades on click, not a run of █. `src/chat/markdown.rs:347` Text only; images keep their own veil.
- [x] Poll voter list per answer. §1.5
- [x] GIF picker opens on categories (Trending, Favourites, moods). `src/overlays.rs:361` No Favourites yet.
- [x] Age-restricted channel gate (Continue / Nope). §1.10, `src/chat_guard.rs`
- [x] Spellcheck in the composer. §1.20, `src/chat/composer.rs:523` macOS only (the system speller).
- [x] Spotify and Twitter/Bluesky special embed cards. §1.15
- [x] Rendered `.md` uploads with tables. §1.20, `src/text_file.rs` Tables not checked.
- [ ] Text-box preview setting (emoji, mentions, markdown while typing). §5.5
- [x] Message requests open in Discord's side panel, with a Not Spam confirm. §1.19, `src/requests.rs`
- [x] Menu items not built: Translate, Bookmarks and Reminders. `src/message_menu.rs` Bookmarks and Reminders; Translate is staff-only.

### Navigation, threads, DMs
- [x] Threads open in a resizable split pane beside the channel. §2.8, `src/chat.rs:130`
- [x] Threads browser: Joined, Active and Archived tabs, archived search. §2.8 Discord's sections, not tabs.
- [x] Private threads (type 12, invitable flag). §2.8
- [x] Group DM invite links. §2.3
- [x] Create server from a template link, with preview. §2.5, `src/create_server.rs`
- [x] Members page safety flags (new account, unusual DM activity). §2.16 Not a gap: already built.
- [ ] Friends Since, friend wave, Remind Friends (2026 additions; confirm in Discord first). §2.4

### Profiles
- [x] Display-name style picker for your own name (font, effect, colours). §3.2 Nitro only.
- [x] Decoration, nameplate, effect and frame pickers (owned collectibles). §3.2, `src/settings/profiles.rs:503`
- [x] Per-server avatar, banner and bio editing. §3.2, `src/settings/profile_draft.rs:172` Banner left out.
- [x] Server tag card: member counts and Join. §3.1, `src/profile/popovers.rs:120`
- [ ] Ask to Join on activity cards. `src/profile/activity_card.rs:65`
- [ ] Game Collection row: find the live data source (only demo data fills it). `src/discord/profile.rs:23` (GAP)

### Voice and calls
- [ ] Streamer Mode: hide personal info, mute sounds and notifications, turn on with OBS.
- [ ] Attenuation (lower other apps while people talk) works on Windows only. `src/voice/attenuation.rs:67`
- [ ] Voice channel status: render custom emoji and markdown, not `:name:`. §4.5, `src/voice_status.rs:4`
- [ ] Pop out one stream instead of the whole stage. `src/call/popout.rs`
- [x] Zoom and pan inside a stream tile. 100 to 400%, with Reset.
- [x] Go Live bitrate presets. Dropped: the bitrate now adapts to packet loss.
- [x] Entrance sounds. §4.2 One global sound.
- [ ] Soundboard and voice-effect art: Discord's emoji animations, not procedural particles. `src/soundboard_fx.rs`
- [ ] Activities pop-out window on Windows. `src/activity_frame.rs:330`
- [ ] Game overlay on displays other than the primary, and chat scrollback. `src/game_overlay.rs:189`

### Settings and the app
- [ ] Open at login and start minimised (launch agent on macOS, Run key on Windows). §5.7
- [ ] Windows taskbar badge (ITaskbarList3). §5.7, `src/notify.rs:236`
- [ ] Text-to-speech on Windows (macOS uses `say`). `src/message_menu.rs:409`
- [ ] Notifications: friend-online frequency and reaction notifications. §5.7
- [x] Devices (sessions, log out all) and Authorized Apps natively instead of links. §5.2
- [ ] Ash and Onyx themes. §5.3
- [ ] Native crash capture (only Rust panics are saved). `src/crash.rs`

### Server settings and moderation
- [x] AutoMod: actions beyond Block, exempt roles and channels (the UI sends empty lists). `src/server_settings/api.rs:377`
- [x] View Server As Role.
- [x] Channel settings for forums: tags, default sort and layout, default reaction.
- [x] Channel settings: add a member overwrite.

## 3. Large (L) or new infrastructure

- [ ] **Lottie player.** Unblocks most of Discord's own sticker packs, mute and deafen animations and soundboard
  effects. `src/stickers.rs:184`
- [ ] **Voice message recording** (playback works). §1.8
- [ ] **Super reactions** (parse `burst` fields, animation, setting). §1.11
- [ ] **Linux**: build and packaging, updater asset, tray, global key hook, game detection (`/proc`, S on its own),
  Go Live capture, notifications check.
- [ ] YouTube inline player (today: a still that opens the browser). §1.15, `src/chat/embeds.rs:291`
- [ ] Videos other than H.264 (HEVC, VP9) play inline instead of in the browser.
- [ ] Game profile pages and game stats widgets. §3.1
- [ ] Listen Along (Spotify). §3.3
- [ ] Camera background blur and replacement (needs a segmentation model). §4.6
- [ ] Clips. §4.6
- [ ] Remote stream frame rate in the quality label (engine doesn't report it). `src/call/header.rs:132`
- [ ] Capture cards as a Go Live source. `src/go_live.rs:355`
- [ ] Screen reader support (depends on gpui exposing an accessibility tree). §5.4
- [ ] Localisation (English only). §5.7
- [ ] Connections: native OAuth linking for Spotify, Steam and others.

## 4. Decisions, not work

These are deliberate. Change them only on purpose.

- **Sign-in is QR only.** Email and password, 2FA challenge and token sign-in are absent (`src/login.rs:301`).
  Adding password sign-in means also building the MFA step. §5.1
- **Account security links out** to discord.com: password, email and phone, 2FA setup, billing, data request,
  delete account. `src/settings/registry.rs:140`
- **Server settings link out** for server tag, rules screening, onboarding editing, insights and vanity URL: their
  routes are undocumented or closed to user accounts.
- **Nothing can be bought**: Nitro, Shop, boosts and gifts, so the composer has no Gift button.
- **No Back and Forward buttons**, in the title bar or anywhere else. History is the mouse's side buttons and
  ⌘[ ⌘] only. §2.1
- **No buttons in the title bar.** It is a slim strip only where the traffic lights show, carrying the server's
  name. Help is ⌘/Ctrl+Shift+H.

## 5. Built but not verified

Code is complete; it needs a real run or a side-by-side with Discord before it counts.

- [ ] Sending a camera and going live: written from memory of what Discord's clients send. `src/voice/mod.rs:4`
- [ ] Go Live from Windows (capture and Media Foundation encoder are wired, never run). `src/voice/capture_windows.rs`
- [ ] Sound cues on Windows (rodio is not platform-gated, but untested).
- [ ] DAVE in a channel that requires end-to-end encryption.
- [ ] "Stage is full" notice fires at capacity. `src/stage_dialogs.rs:73`
- [ ] Unread pill and unread channel text against Discord's #F2F3F5.
- [ ] Member list group header spacing ("Council — 3").
- [ ] Hover fills: Discord fades about 150ms (`src/chat.rs:4`), ours change instantly. Settle which is right.
- [ ] Mention pills, reply connector curve, rail pill timing: built to spec, not compared on screen.

## 6. What works

Built end to end in code. Gaps inside each area are listed above.

**Messaging and composer.** Discord markdown (headings, lists, quotes, subtext, masked links, spoilers, timestamps),
mention pills, edit with "(edited)", delete, pin, copy link, ID and text, Speak Message, typing indicator, Mark
Unread with mention count, replies with the ping toggle, forwards (send to five places with a note; received
cards with a jump to the source), reactions with who-reacted hover card and Reactions dialog, blocked and ignored
message folds, per-channel drafts on disk, polls (create, vote, live results), stickers (picker, APNG), app
commands (picker by frecency, option chips, autocomplete, ephemeral replies, modals with file upload), components
v1 and v2, `@silent`, `/tts`, @everyone confirm, slowmode countdown, no-permission, timed-out and blocked-DM
composer states, rules screening gate, voice message and audio playback, alt text and spoilers on upload, suppress
embeds, message link previews, system messages, search with every filter and an autocomplete popover.

**Navigation, servers and DMs.** Rail with folders and drag, Favorites, Inbox, Add a Server and Discover tiles;
pinned channels and pinned DMs; history with mouse buttons and ⌘[ ⌘]; create server (templates, intent, join step)
and create channel (all types, private step); invite dialog with friends and link settings; onboarding, Server
Guide, Browse Channels; group DMs (create, add, edit, remove, transfer, leave); Friends (Online, All, Pending,
Blocked, Add Friend with error copy), Active Now; threads (create, chips, popout, menu); forums and media channels
(tags, sort, list and gallery, search, guidelines, New Post); announcements (publish, follow); scheduled events
with recurrence, Interested and calendar export; notification settings dialog and channel bell; report flows; Mod
View.

**Profiles and presence.** Popout and full profile with badges, member since, friends since, roles with add-role,
connections, frames, effects, display-name styles, nameplates, decorations animated on hover, stacked activity
cards, recent activity, mutual friends and servers; profile editor with live preview, main and per-server tabs,
avatar history, server tag, banner colour; status menu with timed presence and custom status; game detection on
macOS and Windows with Add it! and per-server activity sharing; member list activity icons; role colours adjusted
for light mode.

**Voice, video and calls.** Voice with DAVE, Discord's connection stages and details popout; push-to-talk, voice
activity, noise suppression (DeepFilterNet or WebRTC), echo cancellation, AGC, input profiles, mic test; camera
receive, device picker and preview; Go Live picker with live thumbnails, resolution, frame rate and sound; call
view with focus layout, speaking rings, hide non-video, side chat, popout and stacked PiP; DM and group calls with
ringing; stage channels (audience, raise hand, requests, invite to speak, topic, end); soundboard (picker,
favourites, preview, gating, per-user mute, volume); Activities in an embedded web view; text chat in voice
channels with previews; voice channel status; in-game overlay on macOS and Windows; Discord's sound cues.

**Settings and the app.** Discord's settings layout with every setting searchable; several accounts in the
keyring; username change; Light, Dark and Midnight; fonts, app icon, sidebar material (macOS); chat text size,
zoom, density, message display and spacing; saturation, high contrast, on/off icons, role colour modes, sticker
and GIF animation, reduced motion following the OS; chat settings (embeds, reactions, media, 24-hour clock,
spoilers, DM filter, emoticons); desktop notifications with Discord's rules, Dock badge, message sounds; keyboard
combos dialog and global keybinds through a keyboard hook; built-in updater; crash log in developer mode.

**Server settings and moderation.** Profile, system messages, widget, boost perks, emoji, stickers and soundboard
upload and delete, member search with sort and paging, kick, ban and timeout, prune, roles (create, delete,
reorder with undo, colours, permissions), invites with pause, followed channels, verification level and media
filter, audit log with filters, bans with unban, server template, delete server; channel settings (overview,
permissions with category sync, invites, webhooks).

## Reference: measured from Discord (2026-11-14)

Title bar 32px; rail 72px, icons 40px; channel rows 32px in 34px slots, 4×8 padding, radius 8, 16/24 weight 500;
categories 14/18 weight 500; headers 48px + hairline, padding 8/8/8/16; messages 16/22, names 16 weight 500,
timestamps 12 weight 500 #81828A; group top margin 17px, padding 2/24/2/72, avatar 40; composer 56px, radius 8,
8px below, form padding 0 8; user panel 58px, radius 8, inset 8, border #97979F @16%.
Nameplates: palette tint gradient 10%→40% across the card; art contain-fit right, 40% in the user panel; in the
member list full strength, masked to 30% under the name and full 50px past it.
Colour tokens: [docs/discord-tokens.json](docs/discord-tokens.json).
