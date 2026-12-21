# Channel tabs: findings

Status: **shelved** (2026-12-18). Waffle already has back/forward, the quick switcher, Favorites and threads in the side panel; Discord ships tabs only as an opt-in experiment. Revisit if it graduates.

Mock: `design/explore-tabs.html` (`?dir=a|b|c|d&data=demo|worst&w=wide|narrow&panel=under|tall|off&theme=light|dark`). Nothing is built yet.

## Discord's behaviour

- Opt-in. The strip shows only while tabs are on and at least one is open. Your current place is always a tab, so the last tab can't be closed.
- It sits in the title bar, in place of the centred title. Double-clicking the strip maximizes the window.
- A tab is a channel, a DM or group DM, or a page (Friends, Shop, Quests, Nitro). Each tab keeps its own back/forward history (50 entries).
- Clicking a channel in the sidebar navigates the current tab, like a browser. In a pinned tab it opens a new tab instead; at the limit it unpins the tab ("Unpinned this tab because you have the maximum of {count} tabs open.").
- Opening: the + right after the last tab, or ⌘/Ctrl+T, opens a picker. It has a search ("Open in a new tab…") and three rows each of Frequently Opened (channels opened at least twice), Recently Closed (the last 10 are kept) and Previous Channels. When there's nothing to suggest it reads "Search for a channel, DM or server to open it in a new tab." Middle-clicking a channel row, or choosing "Open in New Tab" from its context menu, opens it in the background. The quick switcher and notifications jump to an existing tab that already shows the channel.
- Limit: 9 tabs (25 for staff). At the limit the + is disabled and opening another shows "You can have up to {count} tabs open. Close one to open another."
- Closing: the × (tooltip "Close Tab", ⌘/Ctrl+W), middle-clicking the tab, or the context menu. Closing the active tab returns to the tab that opened it, otherwise the tab to its right, otherwise the one to its left. Tabs keep their width while the pointer stays on the strip (plus 32px), then reflow over 150ms.
- The context menu has Pin Tab / Unpin Tab, a separator, then Close Tab. ⌘/Ctrl+Shift+P toggles pinning. Pinned tabs sort first and show a pin in place of their icon. Dragging reorders tabs only within their group (pinned or unpinned), after a 3px threshold.
- Cycling: Ctrl+Tab, ⌘/Ctrl+Shift+], or ⌘/Ctrl+Alt+↓. The previous-tab keys weren't traced.
- Inside a tab: the server icon (or the DM avatar, or the page glyph), the channel-type glyph, then the name. The tooltip, after 500ms, reads "{channel} in {server}". It ends with one mark: a mention count, else an unread dot (never on a muted channel), else a green call timer for the voice channel you're in.

## Where Waffle departs, and why

- **No grey count.** Discord greys out low-importance mentions. Waffle's counts are always the alert red.
- **Squeezed tabs.** When a tab shrinks to its icon, its mark moves to the icon's corner, as `ui::badged` does, and a pinned tab shows its own icon instead of the pin, so you can still tell the pinned tabs apart. Past icon width the strip scrolls and the + stays visible. Discord has more room in its title bar and only shrinks.

## Directions

| | Costs | Wins | Loses |
|---|---|---|---|
| A · Title strip | 40px over the whole window | Discord's placement; room for back/forward and the inbox | Waffle has no title bar; this brings one back |
| B · Folder tabs | 40px over the main column | The active tab is cut from the card it opens; the rail and channel list keep their height | Squeezes sooner at 800px |
| C · Header tabs | Nothing | No new row | The topic and the header actions' room go |
| D · Sidebar stack | Rows in the channel list | Long names and server names fit | Takes height from the channel list; the tabs sit away from the content they switch |

Recommendation: **B**. It fits Waffle's card-in-sidebar layout, needs no title bar, and leaves the rail and channel list alone.

## Building it (later)

- Tab state is its own entity (tabs, active id, per-tab history). Only the strip and the main column observe it, never `Waffle`.
- The strip becomes a new `ui::Tabs` variant, or a new `ChannelTab` component in `src/ui/`. The flared active tab is a shape the design system doesn't have yet.
- Open question: whether Waffle exposes this as an opt-in setting, as Discord does, or turns it on by default.
