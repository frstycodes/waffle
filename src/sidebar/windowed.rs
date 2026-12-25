// Which of the open server's channels are worth building: a server can hold hundreds and the sidebar redraws on
// every scroll step, so only those in view (and `OVERSCAN` either side) are, with spacers for the rest. A spacer
// stands only for channels whose height follows from the data; one that can't be sure (a voice channel with people
// or a status in it) is always built, so the list never jumps as it scrolls.
use std::collections::HashMap;

use super::*;
use super::channels::{ChannelRow, Fold, HEAD_HEIGHT, THREAD_HEIGHT};

// How far past each edge of the view rows are built, so a fast scroll doesn't outrun them before the next frame.
const OVERSCAN: f32 = 400.;
// The list's own padding above its first row.
const LIST_PAD: f32 = 8.;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Block {
    // A channel's row with its people or threads. An estimate when `sure` is false.
    height: f32,
    sure: bool,
}

#[derive(Debug, PartialEq)]
pub(super) enum Slot {
    Build(usize),
    Spacer(f32),
}

// One section's channels, each with its block, or None when it draws nothing.
pub(super) struct Plan {
    pub(super) section: Section,
    pub(super) channels: Vec<Channel>,
    blocks: Vec<Option<Block>>,
    // Where its first channel sits down the list.
    top: f32,
}

impl Plan {
    // Each channel that draws, where its row starts down the list and how tall it is with what hangs under it.
    pub(super) fn placed(&self) -> impl Iterator<Item = (&Channel, f32, f32)> {
        let drawn = self.channels.iter().zip(&self.blocks).filter_map(|(channel, block)| Some((channel, block.as_ref()?.height)));
        drawn.scan(self.top, |y, (channel, height)| {
            let top = *y;
            *y += height + row_gap();
            Some((channel, top, height))
        })
    }

    // What the arrow keys stop at, with where it sits: a category's label, then its channels.
    pub(super) fn stops(&self) -> impl Iterator<Item = (&Channel, f32, f32)> {
        let head = if let Section::Category(category) = &self.section { Some((&**category, self.top - HEAD_HEIGHT - row_gap(), HEAD_HEIGHT)) } else { None };
        head.into_iter().chain(self.placed())
    }

    pub(super) fn slots(&self, view: (f32, f32)) -> Vec<Slot> {
        slots(&self.blocks, row_gap(), self.top, view)
    }
}

// The blocks to build, laid `gap` apart from `top` down, when `view` is what shows. Each run left out becomes one
// spacer as tall as it was, gaps within it included.
fn slots(blocks: &[Option<Block>], gap: f32, top: f32, (from, to): (f32, f32)) -> Vec<Slot> {
    let (mut y, mut out) = (top, Vec::new());
    for (i, block) in blocks.iter().enumerate() {
        let Some(block) = block else { continue };
        let shows = y + block.height >= from && y <= to;
        match (shows || !block.sure, out.last_mut()) {
            (true, _) => out.push(Slot::Build(i)),
            (false, Some(Slot::Spacer(height))) => *height += gap + block.height,
            (false, _) => out.push(Slot::Spacer(block.height)),
        }
        y += block.height + gap;
    }
    out
}

fn span(blocks: &[Option<Block>], gap: f32) -> f32 {
    blocks.iter().flatten().map(|b| b.height + gap).sum()
}

impl Waffle {
    // The server's sections with where each sits, `above` px down the list, and the stretch of it to build.
    // Works from this frame's heights rather than the last layout, which on a switch is another server's.
    pub(super) fn channel_plan(&self, guild: &Guild, above: f32, folds: &HashMap<String, Fold>, window: &Window, cx: &App) -> (Vec<Plan>, (f32, f32)) {
        let mut threads: HashMap<&str, usize> = HashMap::new();
        for parent in guild.threads.iter().filter_map(|t| t.parent_id.as_deref()) {
            *threads.entry(parent).or_default() += 1;
        }
        let mut people: HashMap<&str, usize> = HashMap::new();
        for channel in guild.voice_states.iter().filter_map(|v| v.channel_id.as_deref()) {
            *people.entry(channel).or_default() += 1;
        }
        let gap = row_gap();
        let mut y = LIST_PAD + above;
        let mut plans = Vec::new();
        for (i, (section, channels)) in self.sidebar_sections(guild).into_iter().enumerate() {
            let gone = matches!(&section, Section::Category(c) if folds.get(&c.id).is_some_and(Fold::gone));
            let blocks: Vec<Option<Block>> = channels
                .iter()
                .map(|c| {
                    let threads = if threads.contains_key(c.id.as_str()) { self.shown_threads(c, guild) } else { Vec::new() };
                    // Folded away, only what stays in view is built, however far down it is.
                    if gone {
                        let kept = self.channel_kept(c) || threads.iter().any(|t| self.channel_kept(t));
                        return kept.then_some(Block { height: row_height(), sure: false });
                    }
                    self.channel_block(c, guild, threads.len(), people.get(c.id.as_str()).copied().unwrap_or(0))
                })
                .collect();
            y += match (&section, i) {
                (Section::Uncategorised, 0) => 0.,
                (Section::Uncategorised, _) => SECTION_GAP,
                (_, 0) => HEAD_HEIGHT + gap,
                _ => ui::density_pad(SECTION_GAP) + HEAD_HEIGHT + gap,
            };
            let top = y;
            y += span(&blocks, gap);
            plans.push(Plan { section, channels, blocks, top });
        }
        // A drag measures the rows and slides them aside, so all of them are there for it.
        if cx.has_active_drag() || self.channel_board.dragged().is_some() {
            return (plans, (f32::MIN, f32::MAX));
        }
        // The window's height, not the list's: the list's is last frame's, short while the window grows.
        let view = f32::from(window.viewport_size().height);
        let end = (y - f32::from(self.channels_scroll.bounds().size.height)).max(0.);
        let top = (-f32::from(self.channels_scroll.offset().y)).min(end);
        (plans, (top - OVERSCAN, top + view + OVERSCAN))
    }

    fn channel_block(&self, channel: &Channel, guild: &Guild, threads: usize, people: usize) -> Option<Block> {
        if self.muted_away(channel, guild) {
            return None;
        }
        let row = row_height();
        if channel.kind != ChannelKind::Voice {
            return Some(Block { height: row + threads as f32 * (row_gap() + THREAD_HEIGHT), sure: true });
        }
        let bare = people == 0
            && channel.raw_type != STAGE
            && self.voice_status_of(&channel.id).is_none()
            && !self.can_edit_voice_status(channel)
            && self.activities.in_channel(&channel.id).next().is_none();
        Some(Block { height: row + people as f32 * (row_gap() + VOICE_ROW), sure: bare })
    }

    // Whether a channel's row may stay in view while its category is folded.
    fn channel_kept(&self, channel: &Channel) -> bool {
        let id = &channel.id;
        self.unread(id) || self.mention_count(id) > 0 || self.channel.as_ref().is_some_and(|c| &c.id == id) || self.call.as_ref().is_some_and(|c| &c.channel.id == id)
    }

    // A section's rows, built or stood in for, each placed on the section's sortable list.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn plan_rows(&self, plan: &Plan, list: &crate::sortable::List, keys: &ui::Roving, view: (f32, f32), guild: &Guild, window: &mut Window, cx: &mut Context<Self>) -> Vec<ChannelRow> {
        let mut out = Vec::new();
        for slot in plan.slots(view) {
            let channel = match slot {
                Slot::Spacer(height) => {
                    out.push(ChannelRow { keep: false, element: div().flex_none().h(px(height)).into_any_element() });
                    continue;
                }
                Slot::Build(i) => &plan.channels[i],
            };
            // A channel's first row is the item; its people and threads move with it.
            for (i, row) in self.channel_rows(channel, guild, window, cx).into_iter().enumerate() {
                let element = if i == 0 { list.item(&channel.id, keyed(keys, &channel.id, row.element)) } else { list.follow(&channel.id, row.element) };
                out.push(ChannelRow { keep: row.keep, element });
            }
        }
        out
    }
}

// A channel's row with the keyboard's ring on it when the arrows are there.
pub(crate) fn keyed(keys: &ui::Roving, id: &str, row: AnyElement) -> Div {
    let holder = div().relative().squircle(ui::RADIUS_SM).child(row);
    match keys.place(id) {
        Some(at) => keys.row(at, holder),
        None => holder,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GAP: f32 = 2.;

    fn sure(height: f32) -> Option<Block> {
        Some(Block { height, sure: true })
    }

    // The height a layout of `slots` takes.
    fn laid(blocks: &[Option<Block>], slots: &[Slot]) -> f32 {
        let heights = slots.iter().map(|s| match s {
            Slot::Build(i) => blocks[*i].expect("only what draws is built").height,
            Slot::Spacer(height) => *height,
        });
        heights.map(|h| h + GAP).sum()
    }

    #[test]
    fn builds_what_shows_and_keeps_the_list_s_height_wherever_it_is_scrolled() {
        // 300 channels: every fifth hidden, every seventh with two threads, one busy voice channel far from the view.
        let mut blocks: Vec<_> = (0..300).map(|i| if i % 5 == 0 { None } else { sure(if i % 7 == 0 { 92. } else { 32. }) }).collect();
        blocks[251] = Some(Block { height: 134., sure: false });
        let whole = span(&blocks, GAP);
        for from in [-400., 0., 1000., 5000., whole, whole + 5000.] {
            let slots = slots(&blocks, GAP, 100., (from, from + 700.));
            assert_eq!(laid(&blocks, &slots), whole, "scrolled to {from}");
            assert!(slots.contains(&Slot::Build(251)), "one that can't be sure of its height is always built");
            assert!(slots.iter().filter(|s| matches!(s, Slot::Build(_))).count() < 30);
        }
        let mut y = 100.;
        let built = slots(&blocks, GAP, 100., (1000., 1700.));
        for (i, block) in blocks.iter().enumerate().filter_map(|(i, b)| Some((i, (*b)?))) {
            let shows = y + block.height >= 1000. && y <= 1700.;
            assert!(!shows || built.contains(&Slot::Build(i)), "{i} shows at {y}");
            y += block.height + GAP;
        }
    }

    #[test]
    fn nothing_to_draw_makes_no_spacer() {
        assert_eq!(slots(&[], GAP, 0., (0., 700.)), []);
        assert_eq!(slots(&[None, None], GAP, 0., (0., 700.)), []);
    }
}
