// A channel's threads in the list: hung under it on a hairline tree, folded away by the chevron beside its name.
use crate::ui::Icon;
use super::*;
use super::channels::{ChannelRow, RowState, THREAD_HEIGHT, channel_row};

impl Waffle {
    // The threads you've joined (and the one you have open), hung under their channel on a hairline
    // tree: each draws its branch from the row above, and all but the last carry the trunk on.
    pub(super) fn thread_rows(&self, channel: &Channel, guild: &Guild, cx: &mut Context<Self>) -> Vec<ChannelRow> {
        let open = self.channel.as_ref().map(|c| c.id.clone());
        let threads = self.shown_threads(channel, guild);
        let count = threads.len();
        let line = match crate::material::active() {
            true => palette::faint(cx).opacity(0.5),
            false => ui::mix(palette::faint(cx), palette::surface(palette::Level::Sidebar, cx), 0.5),
        };
        threads
            .into_iter()
            .enumerate()
            .map(|(i, thread)| {
                let selected = open.as_ref() == Some(&thread.id);
                let muted = thread.thread.as_ref().is_some_and(|m| m.is_muted());
                let unread = self.unread(&thread.id) && !muted;
                let tally = self.mentions(&thread.id);
                let target = thread.clone();
                let (menu_thread, guild_id) = (thread.clone(), guild.id.clone());
                // The first branch starts just below its parent, never touching the parent's fill.
                let gap = if i == 0 { -4. } else { row_gap() };
                // lint-allow(custom-mark): ui::Separator draws straight rules; this is an elbow that joins the thread to its channel.
                let branch = div().absolute().left_4().top(px(-gap)).w_3().h(px(THREAD_HEIGHT / 2. + gap)).border_l(px(THICK_LINE)).border_b(px(THICK_LINE)).rounded_bl_lg().border_color(line);
                let trunk = (i + 1 < count).then(|| div().absolute().left_4().top(px(THREAD_HEIGHT / 2. - 8.)).bottom_0().w(px(THICK_LINE)).bg(line));
                let state = RowState { selected, unread, muted, strong: false };
                let row = channel_row(SharedString::from(format!("thread-{}", thread.id)), format!("thread-{}", thread.id).into(), state, cx)
                    .h(px(THREAD_HEIGHT))
                    .pl(px(THREAD_INDENT))
                    .child(branch)
                    .children(trunk)
                    .child(ui::truncating(format!("thread-name-{}", thread.id), thread.name.clone()).flex_1())
                    .children((thread.raw_type == 12).then(|| Icon::new(Glyph::HashtagLock).size(ui::ICON_SM).flex_none().text_color(palette::faint(cx))))
                    .children(tally.badge())
                    .on_click(cx.listener(move |this, _, window, cx| this.follow_thread_full(target.clone(), window, cx)))
                    .on_mouse_down(gpui_kit::MouseButton::Right, cx.listener(move |this, e: &gpui_kit::MouseDownEvent, _, cx| this.open_thread_menu(menu_thread.clone(), guild_id.clone(), e.position, cx)));
                ChannelRow { keep: selected || unread || tally.total() > 0, element: ui::icon_area(SharedString::from(format!("thread-icons-{}", thread.id)), row).into_any_element() }
            })
            .collect()
    }

    // The threads listed under a channel, none while they're folded away.
    pub(super) fn shown_threads<'a>(&self, channel: &Channel, guild: &'a Guild) -> Vec<&'a Channel> {
        match self.prefs.folded_threads.contains(&channel.id) {
            true => Vec::new(),
            false => self.listed_threads(channel, guild),
        }
    }

    // The threads you've joined that are still active, last joined first, under the one you have open when you haven't
    // joined that. A muted channel lists only what still wants you, unless you're in it.
    pub(crate) fn listed_threads<'a>(&self, channel: &Channel, guild: &'a Guild) -> Vec<&'a Channel> {
        let open = self.channel.as_ref().map(|c| c.id.as_str());
        let under = || guild.threads.iter().filter(|t| t.parent_id.as_ref() == Some(&channel.id));
        let shown = under().find(|t| open == Some(t.id.as_str()));
        let quiet = shown.is_none() && open != Some(channel.id.as_str()) && self.row_muted(channel, guild);
        let wanted = |t: &&Channel| !quiet || self.mention_count(&t.id) > 0 || t.thread.as_ref().is_some_and(|m| !m.is_muted());
        let mut threads: Vec<&Channel> = under().filter(|t| self.thread_listed(t)).filter(wanted).collect();
        threads.sort_by_key(|t| std::cmp::Reverse(t.thread.as_ref().and_then(|m| m.joined_at)));
        if let Some(shown) = shown.filter(|s| !threads.iter().any(|t| t.id == s.id)) {
            threads.insert(0, shown);
        }
        threads
    }

    // The chevron beside a channel with threads listed under it: down while they show, right once folded.
    pub(super) fn threads_toggle(&self, channel: &Channel, guild: &Guild, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.listed_threads(channel, guild).is_empty() {
            return None;
        }
        let folded = self.prefs.folded_threads.contains(&channel.id);
        let id = channel.id.clone();
        let glyph = if folded { Glyph::ChevronRight } else { Glyph::ChevronDown };
        let toggle = ui::Button::new(SharedString::from(format!("threads-fold-{}", channel.id)))
            .variant(ui::ButtonVariant::Ghost)
            .size(ui::ButtonSize::IconXs)
            .child(Icon::new(glyph).size(ui::ICON_XS))
            .tooltip_text(if folded { "Show threads" } else { "Hide threads" })
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                let folded = &mut this.prefs.folded_threads;
                match folded.iter().position(|c| *c == id) {
                    Some(at) => _ = folded.remove(at),
                    None => folded.push(id.clone()),
                }
                this.prefs.save();
                this.redraw(crate::part::Column::Nav, cx);
            }));
        Some(toggle.flex_none().into_any_element())
    }
}
