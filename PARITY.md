# Waffle ↔ Discord parity

What Waffle does, what it doesn't, and what is left to build, measured against Discord's desktop client: 1,202 items,
down to single tooltips and toasts.

Audited 2026-12-24, then built and checked against the code on 2026-12-25. "Built" means the code is complete, compiles
and passes the tests, and most of its screens were looked at in light and dark in offline demo scenes. It does not mean it was
tried on a live account: [Built but not verified](#built-but-not-verified) lists what still needs that.

| Status | Means |
|---|---|
| have | Waffle already did this before the audit |
| built | added in the December 2026 pass |
| partial | works, with the gap named in its row |
| missing | not there |
| excluded | left out on purpose, with the reason in its row |
| paid | needs Nitro, a boost or a purchase, so out of scope |

| Area | Have | Built | Partial | Missing | Excluded | Paid |
|---|---|---|---|---|---|---|
| [Composer](docs/parity/composer.md) | 22 | 62 | 1 | 0 | 1 | 0 |
| [Messages and media](docs/parity/messages.md) | 30 | 97 | 1 | 0 | 3 | 0 |
| [Servers, channels and navigation](docs/parity/navigation.md) | 19 | 109 | 2 | 0 | 4 | 2 |
| [Threads, forums, events and stages](docs/parity/threads.md) | 40 | 99 | 0 | 0 | 2 | 0 |
| [DMs, friends, inbox and search](docs/parity/social.md) | 26 | 107 | 2 | 0 | 1 | 0 |
| [Profiles and presence](docs/parity/profiles.md) | 29 | 95 | 2 | 1 | 3 | 0 |
| [Voice, video and streaming](docs/parity/voice.md) | 27 | 57 | 0 | 1 | 6 | 0 |
| [Server settings and moderation](docs/parity/server-admin.md) | 29 | 86 | 3 | 0 | 9 | 0 |
| [Settings, notifications and keyboard](docs/parity/settings-user.md) | 14 | 62 | 2 | 3 | 4 | 0 |
| [Errors, connection and everything between](docs/parity/edges.md) | 32 | 102 | 1 | 2 | 2 | 0 |
| **Total** | 268 | 876 | 14 | 7 | 35 | 2 |

[docs/discord-parity-gaps.md](docs/discord-parity-gaps.md) holds Discord's behaviour in more depth for the older items.
[docs/better.md](docs/better.md) lists what people complain about in Discord and what Waffle does instead.

## What's left

| ID | Item | What is missing | Status |
|---|---|---|---|
| [CMP-57](docs/parity/composer.md) | Text box settings and sync | The switch is there and syncs. Waffle has no game suggestions, so it only changes your other Discord apps, and says so. | partial |
| [MSG-56](docs/parity/messages.md) | System lines not drawn | Unknown kinds say the message type isn't supported. Names in kinds 52-54 need the join request, which has no known source; kind 49's link is a dead link in Discord too. | partial |
| [NAV-102](docs/parity/navigation.md) | Favorites header | Star in the header and a voice hover card on the tile. No Thread Settings: what it opens is not known. | partial |
| [NAV-113](docs/parity/navigation.md) | Notice: other voice trouble | Spotify auto-pause bar built (scene notice-spotify). Left out: the video background bar (Waffle has no video backgrounds) and the microphone mute-switch Support link (its address per microphone model has no data source). | partial |
| [SOC-23](docs/parity/social.md) | Notifications: cleared when read | Read messages leave the notification centre on macOS; Windows and Linux code is written. Not verified: neither was compiled or run. | partial |
| [SOC-108](docs/parity/social.md) | Active Now: Ask to Join | Ask to Join is on Active Now game cards and in their menu; it sends the request in your DM. Joining a running game directly needs the game's own local connection. | partial |
| [PRF-33](docs/parity/profiles.md) | Account card from the user panel | Your card leads the status menu (NAV-106) and accounts are listed there with add and log out. No banner or bio in that card: a click opens the full one. | partial |
| [PRF-42](docs/parity/profiles.md) | Join and Ask to Join from the user menu | Ask to Join and Invite to Join work through a message card; joining a running game itself needs that game's own local connection. | partial |
| [PRF-92](docs/parity/profiles.md) | How others see your session | The session reads as web in others' eyes. How Waffle identifies itself is a decision, not a gap to fill quietly. | missing |
| [VOX-50](docs/parity/voice.md) | Persistent verification codes | Same as SET-46. | missing |
| [SRV-66](docs/parity/server-admin.md) | Server Profile page | Live preview card (icon, colour, counts, Est. date, description, games, traits) and Games with search, 20 at most, and Your Members Play. The search holds the games this computer's system can run, not every game. A banner image is still not offered there | partial |
| [SRV-71](docs/parity/server-admin.md) | Roles: colour, style, icon | Colour picker (shades, hues, hex) for the main and second colour. Left: the eyedropper, which needs the system's own screen sampler | partial |
| [SRV-93](docs/parity/server-admin.md) | Server Discovery inside the app | Search, categories, preview and Join. No Apps tab: apps open in the App Directory. | partial |
| [SET-41](docs/parity/settings-user.md) | Idle in a voice channel | Moves you to the AFK channel, never disconnects you. That part is on purpose. | partial |
| [SET-46](docs/parity/settings-user.md) | Voice end-to-end encryption: persistent codes | No saved verification codes or Verified Devices. The key format is not documented. | missing |
| [SET-58](docs/parity/settings-user.md) | Composer display choices | The switch is there and syncs; Waffle has no game suggestions to show. | partial |
| [SET-65](docs/parity/settings-user.md) | Clips | No clip recording or clip settings: a feature of its own, not started. | missing |
| [SET-72](docs/parity/settings-user.md) | Application Test Mode | No Application Test Mode. | missing |
| [EDG-73](docs/parity/edges.md) | Friend suggestions, notification centre, message summaries | Friend suggestions are live; there is no notification centre or message summaries. | partial |
| [EDG-116](docs/parity/edges.md) | Drop text, a link or a browser image | Only files can be dropped. Text, links and browser images need a gpui change. | missing |
| [EDG-118](docs/parity/edges.md) | Drag an image or link out | Nothing drags out of the app; needs a gpui change. | missing |

Not in the lists because they are projects of their own: Linux (build, capture, tray, key hook, updater), screen
reader support (waits on gpui exposing an accessibility tree), localisation, and native crash capture.

## Decisions, not work

These are deliberate. Change them only on purpose.

- **Sign-in is QR only.** Email and password, 2FA challenge and token sign-in are absent (`src/login.rs`).
  Adding password sign-in means also building the MFA step.
- **Account security links out** to discord.com: password, email and phone, 2FA setup, billing, data request,
  delete account. `src/settings/registry.rs`
- **Server settings link out** for server tag, rules screening, onboarding editing, insights and vanity URL: their
  routes are undocumented or closed to user accounts.
- **Nothing can be bought**: Nitro, Shop, boosts and gifts, so the composer has no Gift button.
- **No Back and Forward buttons**, in the title bar or anywhere else. History is the mouse's side buttons and
  ⌘[ ⌘] only.
- **Waffle never leaves a call for you.** Not after three minutes alone in a DM call, and not after five idle hours.
- **One Join button on a DM call.** No Join With Video.
- **No buttons in the title bar.** It is a slim strip only where the traffic lights show, carrying the server's
  name. Help is ⌘/Ctrl+Shift+H.
- **A destructive confirm starts on Cancel**, and Enter acts on the focused button only. Discord's Enter runs the
  destructive one.

## More than Discord

- Videos Discord hands to the browser play in Waffle: MKV, WebM, AVI and MPEG-TS, with H.264, HEVC, VP8,
  VP9 and AV1 picture and AAC, Opus, MP3, FLAC, Vorbis and AC-3 sound, plus the subtitles inside the file.
- Every sticker format draws: PNG, APNG, GIF and Lottie.

## Built but not verified

Complete in code; each needs a real run before it counts.

- [ ] Everything that writes to Discord: join requests, reminders, profile widgets, application commands' permissions,
  linked roles, scheduled messages, MFA and captcha challenges. Demo scenes cover the screens, not Discord's answers.
- [ ] Settings kept in sync with Discord's own clients, both ways.
- [ ] Sending a camera and going live. `src/voice/mod.rs`
- [ ] Go Live, HEVC decoding, idle detection, attenuation, the system speller and sound cues on Windows: written, never
  compiled or run there.
- [ ] DAVE in a channel that requires end-to-end encryption.
- [ ] "Stage is full" notice at capacity. `src/stage_dialogs.rs`
- [ ] AV1 video on Macs without AV1 hardware: decoded on the CPU, so high resolutions may stutter.
- [ ] Unread pill and unread channel text against Discord's #F2F3F5.
- [ ] Member list group header spacing ("Council · 3").
- [ ] Hover fills: Discord fades about 150ms, ours change instantly. Settle which is right.
- [ ] Mention pills, reply connector curve, rail pill timing: built to spec, not compared on screen.

## Reference: measured from Discord (2026-11-14)

Title bar 32px; rail 72px, icons 40px; channel rows 32px in 34px slots, 4×8 padding, radius 8, 16/24 weight 500;
categories 14/18 weight 500; headers 48px + hairline, padding 8/8/8/16; messages 16/22, names 16 weight 500,
timestamps 12 weight 500 #81828A; group top margin 17px, padding 2/24/2/72, avatar 40; composer 56px, radius 8,
8px below, form padding 0 8; user panel 58px, radius 8, inset 8, border #97979F @16%.
Nameplates: palette tint gradient 10%→40% across the card; art contain-fit right, 40% in the user panel; in the
member list full strength, masked to 30% under the name and full 50px past it.
Colour tokens: [docs/discord-tokens.json](docs/discord-tokens.json).
