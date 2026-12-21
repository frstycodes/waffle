# Catch up: findings

Mock: `design/explore-catch-up.html` (`?dir=a|b|c|d&data=demo|worst|quiet&w=wide|narrow&theme=light|dark`, `&open` opens B's panel). Nothing is built yet.

## What it is

When a channel has more unread messages than about a screen (or 50, whichever is more), Waffle shows a digest of what you missed. Every item is picked by counting data the client already loads (mentions, replies, reactions, attachments, system messages). There's no AI, so it's instant, private and never wrong. Each item jumps to its message.

- **For you:** mentions of you or your roles, replies to you, and your keyword highlights.
- **Took off:** the top 3 by reactions plus replies, weighted by how many distinct people reacted, and only messages that beat the channel's usual.
- **Shared:** up to 6 image thumbnails ("+n" after that) and 3 links with their embed titles. Bot posts are left out.
- **Happened:** threads started, events scheduled, polls opened, pins added.
- **Who was here:** the people who talked, most messages first.
- **Nothing stood out:** one line with the count, who talked, and Mark as read.

## Directions

| | Where | Wins | Loses |
|---|---|---|---|
| A · At the unread line | A card in the feed under "New" | Shows up exactly when needed; scrolls away like a message | A tall card pushes the first unread message down; it needs collapsing |
| B · In the side panel | A Catch up button on the new-messages bar opens the digest beside the chat | The feed is untouched; the digest stays open while you jump | One more click, easy to miss; it takes the members' place |
| C · Skim the feed | Ordinary chatter folds into rows; what mattered stays in place with a reason | Never loses context or order | No overview at a glance |
| E · Catch up + skim | The feed opens skimmed; the catch-up is pinned at the unread line as an index of chips (2 for you, 3 took off, 8 shared, 4 happened) that step through those messages in place | Overview and context together, nothing shown twice | The feed looks different by default, so Show all must be easy to find |
| D · Unreads page | Slack's Unreads: Waffle's Inbox Unreads tab (`src/inbox.rs`, 3 messages a channel today) grown into one chat of every unread channel; a busy one shows its catch-up | Clears everything across servers in one pass; reuses the Inbox | Only helps when you go there |

E is the current favourite: it merges A (the overview) and C (the skim). D can reuse E's index as each busy channel's section header.

A and D work together: the same digest component, inline when you open a busy channel and as a section on the Unreads page.

## Open questions

- Not verified: the cost of reading up to 10 history pages (about 1,000 messages) when a channel opens, against Discord's rate limits. It needs a real test.
- Slack's Unreads includes DMs. Waffle's Inbox Unreads covers server channels only. Keep that, or add DMs?
