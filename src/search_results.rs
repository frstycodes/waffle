// Search results in the side panel (design/overlays.html#search): the count with Filters and Sort, hits
// grouped by channel and drawn as the feed draws them, and the pages. Filters opens every filter at once
// (search_filters.rs).
use gpui_kit::{AnyElement, App, Context, Div, FontWeight, SharedString, Window, div, prelude::*};

use crate::ui::Icon;
use crate::{
    RightPanel, Waffle,
    discord::{Channel, ChannelKind, Message, Relation, User, perm},
    hidden::Hidden,
    icons::Glyph,
    menu, palette,
    search::{self, ALL_DMS, Answer, SearchPage, Sort},
    ui::{self, OnPress as _},
};
use crate::part::Column;

// Wider than the member list: results carry pictures.
pub(crate) const PANEL_WIDTH: f32 = 420.;
// The hits' content column: the panel less its padding, the card's, and the avatar beside it.
pub(crate) const HIT_COLUMN: f32 = PANEL_WIDTH - 16. - 24. - 48.;

pub(crate) struct Results {
    scope: String,
    content: String,
    // lint-allow(unbounded-growth): the filters of one search query, a handful at most, replaced with each new search
    params: Vec<(String, String)>,
    filters: usize,
    page: usize,
    sort: Sort,
    hits: Option<Result<SearchPage, SharedString>>,
    // Discord is still building the index this search needs: it's asked again until it answers.
    indexing: bool,
    // Counts the requests, so only the newest one's answer is shown.
    asked: u64,
    // Where each page after the first starts, in a search through every DM.
    // lint-allow(unbounded-growth): one per page paged through, replaced with each new search
    cursors: Vec<serde_json::Value>,
}

impl Results {
    pub(crate) fn new(scope: String, query: &str, parsed: search::Query, sort: Sort) -> Self {
        let filters = search::filter_count(query);
        Self { scope, content: parsed.content, params: parsed.params, filters, page: 1, sort, hits: None, indexing: false, asked: 0, cursors: Vec::new() }
    }

    // Demo scenes: a page already back.
    #[cfg(debug_assertions)]
    pub(crate) fn demo(messages: Vec<Message>, total: u32, filters: usize) -> Self {
        let mut demo = Self::new(String::new(), "", search::Query { content: "photo night ridge".into(), ..Default::default() }, Sort::Newest);
        (demo.filters, demo.hits) = (filters, Some(Ok(SearchPage { messages, total, ..Default::default() })));
        demo
    }

    #[cfg(debug_assertions)]
    pub(crate) fn demo_waiting(failed: bool) -> Self {
        let mut demo = Self::demo(Vec::new(), 0, 0);
        (demo.indexing, demo.hits) = (!failed, failed.then(|| Err("Discord didn't answer".into())));
        demo
    }

    // Demo results have no scope and stay wherever they're shown.
    pub(crate) fn searched(&self, scope: &str) -> bool {
        self.scope.is_empty() || self.scope == scope || (self.scope == ALL_DMS && scope.starts_with("channels/"))
    }

    fn hit_mut(&mut self, id: &str) -> Option<&mut Message> {
        self.hits.as_mut()?.as_mut().ok()?.messages.iter_mut().find(|m| m.id == id)
    }

    // The pages there are to go to: a search through every DM only knows where the next one starts.
    fn reach(&self, count: usize) -> usize {
        if self.scope == ALL_DMS { count.min(self.cursors.len() + 1) } else { count }
    }

    pub(crate) fn sort(&self) -> Sort {
        self.sort
    }
}

impl Waffle {
    fn results(&mut self) -> Option<&mut Results> {
        match &mut self.right_panel {
            RightPanel::Search(results) => Some(results),
            _ => None,
        }
    }

    pub(crate) fn show_search(&mut self, results: Results, cx: &mut Context<Self>) {
        self.right_panel = RightPanel::Search(Box::new(results));
        self.panel_open = true;
        self.fetch_search(cx);
    }

    fn fetch_search(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        // Left out, Discord leaves age-restricted channels' hits out without a word.
        let grown = self.guild_id.as_ref().is_some_and(|g| self.age_gate.agreed_in(g)) && self.my_account.nsfw_allowed != Some(false);
        let Some(results) = self.results() else { return };
        (results.hits, results.indexing) = (None, false);
        results.asked += 1;
        let asked = results.asked;
        let (page, sort) = (results.page, results.sort);
        let mut params = results.params.clone();
        params.extend(sort.params());
        if grown && !params.iter().any(|(name, _)| name == "include_nsfw") {
            params.push(("include_nsfw".into(), "true".into()));
        }
        if page > 1 {
            params.push(("offset".into(), search::offset(page).to_string()));
        }
        let cursor = page.checked_sub(2).and_then(|i| results.cursors.get(i)).cloned();
        let (scope, content) = (results.scope.clone(), results.content.clone());
        self.redraw(Column::Panel, cx);
        cx.spawn(async move |this, cx| {
            loop {
                let result = client.search(&scope, &content, &params, cursor.clone()).await;
                let wait = this.update(cx, |this, cx| {
                    // Another search, page or order asked for since wins over this answer.
                    let results = this.results().filter(|r| r.asked == asked && r.scope == scope && r.content == content && r.page == page)?;
                    let wait = match result {
                        Ok(Answer::Indexing(wait)) => {
                            results.indexing = true;
                            Some(wait)
                        }
                        Ok(Answer::Page(found)) => {
                            if results.cursors.len() < page {
                                results.cursors.extend(found.cursor.clone());
                            }
                            results.hits = Some(Ok(found));
                            None
                        }
                        Err(error) => {
                            eprintln!("[search] {error}");
                            results.hits = Some(Err(error.into()));
                            None
                        }
                    };
                    this.redraw(Column::Panel, cx);
                    wait
                });
                let Ok(Some(wait)) = wait else { return };
                cx.background_executor().timer(wait).await;
            }
        })
        .detach(); // lint-allow(detached-task): ends when the search answers with a page or an error, another search replaces it, or Waffle is dropped
    }

    // A listed hit edited, reacted to or deleted changes in place, as in the feed.
    pub(crate) fn search_hit_changed(&mut self, id: &str, change: impl FnOnce(&mut Message), cx: &mut Context<Self>) {
        let Some(hit) = self.results().and_then(|r| r.hit_mut(id)) else { return };
        change(hit);
        self.redraw(Column::Panel, cx);
    }

    pub(crate) fn search_hit_deleted(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(Ok(page)) = self.results().and_then(|r| r.hits.as_mut()) else { return };
        let before = page.messages.len();
        page.messages.retain(|m| m.id != id);
        if page.messages.len() < before {
            page.total = page.total.saturating_sub(1);
            self.redraw(Column::Panel, cx);
        }
    }

    fn set_search_page(&mut self, page: usize, cx: &mut Context<Self>) {
        let Some(results) = self.results() else { return };
        results.page = page;
        self.fetch_search(cx);
    }

    fn set_search_sort(&mut self, sort: Sort, cx: &mut Context<Self>) {
        let Some(results) = self.results() else { return };
        (results.sort, results.page) = (sort, 1);
        results.cursors.clear();
        self.fetch_search(cx);
    }

    // The panel's header row: the count, Filters with how many are on, Sort, and the way back to members.
    pub(crate) fn search_head(&self, results: &Results, close: impl IntoElement, cx: &mut Context<Self>) -> Div {
        let indexed = results.hits.as_ref().and_then(|h| h.as_ref().ok()?.indexed);
        let title = match &results.hits {
            _ if results.indexing || indexed.is_some() => "Indexing".to_owned(),
            None => "Searching…".to_owned(),
            Some(Err(_)) => "Search failed".to_owned(),
            Some(Ok(page)) if page.total == 1 => "1 Result".to_owned(),
            Some(Ok(page)) => format!("{} Results", page.total),
        };
        let title = div().id("search-title").flex_1().min_w_0().child(ui::line(title)).when_some(indexed, |t, n| t.tooltip(ui::Tooltip::text(format!("{n} messages indexed so far. We’re still indexing older messages."))));
        let filters_label = if results.filters == 0 { "Filters".to_owned() } else { format!("Filters ({})", results.filters) };
        let filters = ui::Button::new("search-filters").variant(ui::ButtonVariant::Secondary)
            .child(Icon::new(Glyph::Filter).size(ui::ICON_SM))
            .child(filters_label)
            .on_click(cx.listener(|this, _, window, cx| this.open_search_filters(window, cx)));
        let sort = ui::Button::new("search-sort").variant(ui::ButtonVariant::Secondary).child(Icon::new(Glyph::ArrowDown).size(ui::ICON_SM)).child(results.sort.label()).on_press(cx.listener(|this, event: &gpui_kit::ClickEvent, _, cx| {
            let current = this.results().map(|r| r.sort).unwrap_or_default();
            let entries = Sort::ALL.into_iter().map(|sort| menu::Entry::Item(menu::item(sort.label(), move |this, _, cx| this.set_search_sort(sort, cx)).radio(sort == current))).collect();
            this.open_menu(event.position(), entries, cx);
        }));
        ui::row()
            .relative()
            .flex_1()
            .gap_1p5()
            .child(title.font_weight(FontWeight::SEMIBOLD).text_color(palette::strong(cx)))
            .child(filters)
            .child(sort)
            .child(close)
    }

    pub(crate) fn search_body(&self, results: &Results, cx: &mut Context<Self>) -> AnyElement {
        let page = match &results.hits {
            None if results.indexing => {
                let place = if self.guild_id.is_some() { "server" } else { "DM" };
                return ui::Empty::new("search-indexing", crate::illustration::Illustration::SearchEmpty, "Indexing", format!("Before searching, we need to index this {place}. Give us a bit."), cx).into_any_element();
            }
            None => return ui::Skeleton::rows("search-wait", 5, true).into_any_element(),
            Some(Err(_)) => {
                return ui::Empty::new("search-failed", crate::illustration::Illustration::LoadFailed, "Search failed", "We dropped the magnifying glass. Can you try searching again?", cx)
                    .child(ui::Button::retry("search-retry").on_click(cx.listener(|this, _, _, cx| this.fetch_search(cx))))
                    .into_any_element();
            }
            Some(Ok(page)) if page.messages.is_empty() => return ui::Empty::new("search-empty", crate::illustration::Illustration::SearchEmpty, "We searched far and wide.", "Unfortunately, no results were found.", cx).into_any_element(),
            Some(Ok(page)) => page,
        };
        let ctx = self.row_context(&page.messages, None, false, HIT_COLUMN, cx).finding(&results.content);
        // One DM's hits are all from it: no headings.
        let headed = self.guild_id.is_some() || results.scope == ALL_DMS;
        let folds = crate::hidden::runs(&page.messages, |id| self.hidden_author(id));
        let mut out: Vec<AnyElement> = Vec::new();
        out.extend((results.page == 1 && mostly_bots(&page.messages)).then(|| self.bot_hint(cx)));
        for (i, hit) in page.messages.iter().enumerate() {
            if headed && (i == 0 || page.messages[i - 1].channel_id != hit.channel_id) {
                out.push(self.hit_channel(hit, page, cx));
            }
            if let Some(run) = crate::hidden::run_at(&folds, i) {
                let first = &page.messages[run.start].id;
                let shown = self.shown_folds.contains(first);
                if run.start == i {
                    out.push(hidden_hits(first, run.len, self.hidden_author(&hit.author.id), shown, cx));
                }
                if !shown {
                    continue;
                }
            }
            out.push(self.hit_card(hit, page, &ctx, cx));
        }
        let capped = results.page == search::MAX_PAGES && page.total as usize > search::MAX_PAGES * search::PAGE_SIZE;
        out.extend(capped.then(|| {
            let text = format!("We can only return up to {} pages of results. Try making your search more specific!", search::MAX_PAGES);
            div().px_1().text_color(palette::muted(cx)).child(text).into_any_element()
        }));
        // flex_none: in the panel's scrolling column, cards would otherwise shrink to fit and clip their pictures.
        ui::col().flex_none().gap_2().children(out.into_iter().map(|el| div().flex_none().child(el))).into_any_element()
    }

    // "Want to filter out search results from bots?", over a page that's mostly theirs.
    fn bot_hint(&self, cx: &mut Context<Self>) -> AnyElement {
        let add = ui::Button::new("search-no-bots").variant(ui::ButtonVariant::Link).child("authorType: user").on_click(cx.listener(|this, _, window, cx| this.toggle_search_filter("authorType:user", false, window, cx)));
        ui::row()
            .flex_wrap()
            .px_1()
            .gap_1()
            .text_color(palette::muted(cx))
            .child("Want to filter out search results from bots? Try adding")
            .child(add)
            .child("to your search.")
            .into_any_element()
    }

    // Where a hit is: its server, or None for a DM, and the channel or thread, archived ones from the answer itself.
    fn hit_place(&self, hit: &Message, page: &SearchPage) -> Option<(Option<String>, Channel)> {
        let guild = self.guild().map(|g| g.id.clone());
        self.place_of(guild.as_deref(), &hit.channel_id).or_else(|| {
            let thread = page.threads.iter().find(|t| t.id == hit.channel_id)?;
            Some((guild, thread.clone()))
        })
    }

    // A run of hits from one channel opens with its name, and its category at the right: for a thread, the channel
    // it's in.
    fn hit_channel(&self, hit: &Message, page: &SearchPage, cx: &App) -> AnyElement {
        let channel = self.hit_place(hit, page).map(|(_, c)| c);
        let parent = channel.as_ref().and_then(|c| c.parent_id.as_ref()).and_then(|p| self.guild()?.channels.iter().find(|c| &c.id == p));
        let muted = palette::muted(cx);
        let lead = match &channel {
            Some(dm) if dm.kind == ChannelKind::Dm => Icon::new(Glyph::ChatRound),
            Some(channel) => crate::sidebar::channel_glyph(channel),
            None => Icon::new(Glyph::Hashtag),
        };
        let parent = parent.map(|p| {
            let glyph = if p.kind == ChannelKind::Category { Icon::new(Glyph::Folder) } else { crate::sidebar::channel_glyph(p) };
            ui::row().flex_none().max_w_1_2().gap_1().text_size(ui::TEXT_XS).font_weight(FontWeight::NORMAL).text_color(muted).child(glyph.size(ui::ICON_SM)).child(ui::line(p.name.clone()))
        });
        ui::row()
            .pt_2()
            .px_1()
            .gap_1p5()
            .text_color(palette::strong(cx))
            .font_weight(FontWeight::SEMIBOLD)
            .child(div().flex_none().text_color(muted).child(lead.size(ui::ICON_MD)))
            .child(ui::line(channel.map_or_else(|| "Unknown channel".to_owned(), |c| c.name)).flex_1())
            .children(parent)
            .into_any_element()
    }

    fn hit_card(&self, hit: &Message, page: &SearchPage, ctx: &std::rc::Rc<crate::chat::RowContext>, cx: &mut Context<Self>) -> AnyElement {
        let place = self.hit_place(hit, page);
        let (message_id, author) = (hit.id.clone(), hit.author.clone());
        ui::Card::interactive(SharedString::from(format!("hit-{}", hit.id)), cx)
            .bordered(cx)
            .flex_col()
            .items_stretch()
            .justify_start()
            .child(crate::chat::search_hit(hit, ctx, cx).flex_none())
            .on_click(cx.listener(move |this, _, window, cx| {
                let Some((guild_id, channel)) = place.clone() else { return this.show_failure("You don't have access to that channel anymore.", cx) };
                this.press_hit(&author, guild_id, channel, message_id.clone(), window, cx);
            }))
            .into_any_element()
    }

    // A hit clicked: someone blocked, ignored or likely a spammer asks first, or stays out of reach.
    fn press_hit(&mut self, author: &User, guild_id: Option<String>, channel: Channel, message_id: String, window: &mut Window, cx: &mut Context<Self>) {
        let trusted = channel.kind == ChannelKind::Dm || self.can_in(&channel.id, perm::MODERATE_MEMBERS);
        let open = move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| this.open_hit(guild_id.clone(), channel.clone(), message_id.clone(), window, cx);
        self.guarded_jump(author, &author.name, trusted, open, window, cx);
    }

    // Goes to a message of `author`, known here as `name`, by `open`.
    pub(crate) fn guarded_jump(&mut self, author: &User, name: &str, trusted: bool, open: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static, window: &mut Window, cx: &mut Context<Self>) {
        let friend = self.my_id() == author.id || self.relationships.iter().any(|r| r.kind == Relation::Friend && r.user.id == author.id);
        match guard(self.hidden_author(&author.id), author.spammer && !friend, trusted) {
            Guard::Open => open(self, window, cx),
            Guard::Refuse(Refusal::Blocked) => self.alert("Soo... you blocked this person", format!("You'll need to unblock {name} before you can jump to their message."), cx),
            Guard::Refuse(Refusal::Ignored) => self.alert("Soo... you ignored this person", format!("You'll need to unignore {name} before you can jump to their message."), cx),
            Guard::Refuse(Refusal::Spammer) => self.alert("This person is likely a spammer", format!("You cannot jump to {name}'s message."), cx),
            Guard::Ask => {
                let body = format!("{name} is likely a spammer. Are you sure you want to jump to their message?");
                self.confirm("Are you sure?", body, "Jump to Message", open, cx);
            }
        }
    }

    fn open_hit(&mut self, guild_id: Option<String>, channel: Channel, message_id: String, window: &mut Window, cx: &mut Context<Self>) {
        // An archived thread the answer brought along: its server has to know it for its permissions to hold.
        if let Some(guild) = self.guilds.iter_mut().find(|g| channel.kind == ChannelKind::Thread && guild_id.as_ref() == Some(&g.id))
            && !guild.threads.iter().any(|t| t.id == channel.id)
        {
            guild.threads.push(channel.clone());
        }
        if self.channel.as_ref().is_none_or(|c| c.id != channel.id) {
            self.open_channel(channel, window, cx);
        }
        self.jump_to(message_id, cx);
    }

    // Previous, the page buttons, Next; nothing for a single page.
    pub(crate) fn search_pager(&self, results: &Results, cx: &mut Context<Self>) -> Option<AnyElement> {
        let total = results.hits.as_ref()?.as_ref().ok()?.total;
        let count = search::page_count(total);
        if count <= 1 {
            return None;
        }
        let (current, reach) = (results.page, results.reach(count));
        let step = |id: &'static str, label: &'static str, back: bool, to: usize, enabled: bool, cx: &mut Context<Self>| {
            let chevron = Icon::new(if back { Glyph::ChevronLeft } else { Glyph::ChevronRight }).size(ui::ICON_SM);
            let button = ui::Button::new(id).variant(ui::ButtonVariant::Ghost).disabled(!enabled);
            let button = if back { button.child(chevron).child(label) } else { button.child(label).child(chevron) };
            button.on_click(cx.listener(move |this, _, _, cx| {
                if enabled {
                    this.set_search_page(to, cx);
                }
            }))
        };
        let (selected, strong, hover, text, faint) = (palette::selected(cx), palette::strong(cx), palette::hover(cx), palette::text(cx), palette::faint(cx));
        let numbers = search::pages(current, count).into_iter().filter(|page| page.is_some_and(|p| p <= reach) || (page.is_none() && reach == count)).enumerate().map(|(i, page)| {
            let cell = ui::Squircle::squircle(ui::row().min_w_7().h_7().px_1().justify_center().text_size(ui::TEXT_SM), ui::RADIUS_SM);
            match page {
                None => cell.id(("search-gap", i)).text_color(faint).child("…").into_any_element(),
                Some(page) if page == current => cell.id(("search-page", page)).bg(selected).text_color(strong).font_weight(FontWeight::SEMIBOLD).child(page.to_string()).into_any_element(),
                Some(page) => cell.id(("search-page", page)).text_color(text).cursor_pointer().hover(move |s| s.bg(hover)).child(page.to_string()).on_click(cx.listener(move |this, _, _, cx| this.set_search_page(page, cx))).into_any_element(),
            }
        }).collect::<Vec<_>>();
        let (previous, next) = (step("search-previous", "Previous", true, current.saturating_sub(1), current > 1, cx), step("search-next", "Next", false, current + 1, current < reach, cx));
        Some(
            ui::row()
                .justify_center()
                .gap_0p5()
                .child(previous)
                .children(numbers)
                .child(next)
                .into_any_element(),
        )
    }

    fn toggle_search_filter(&mut self, token: &str, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        let content = self.search_input.read(cx).content();
        let label = token.split_once(':').map_or(token, |(_, v)| v);
        let next = if on { search::without_token(&content, token) } else { search::with_token(&content, token, label) };
        self.search_input.update(cx, |state, cx| state.set_value(next, window, cx));
        self.run_search(window, cx);
    }
}

#[derive(Debug, PartialEq)]
enum Guard {
    Open,
    Ask,
    Refuse(Refusal),
}

#[derive(Debug, PartialEq)]
enum Refusal {
    Blocked,
    Ignored,
    Spammer,
}

// Whether a hit opens. `trusted`: in a DM, or where you may time people out, a spammer's message can be opened.
fn guard(hidden: Option<Hidden>, spammer: bool, trusted: bool) -> Guard {
    match (hidden, spammer, trusted) {
        (Some(Hidden::Blocked), ..) => Guard::Refuse(Refusal::Blocked),
        (Some(Hidden::Ignored), ..) => Guard::Refuse(Refusal::Ignored),
        (None, true, true) => Guard::Ask,
        (None, true, false) => Guard::Refuse(Refusal::Spammer),
        (None, false, _) => Guard::Open,
    }
}

// Discord's threshold for suggesting `authorType: user`: ten hits or more, three quarters of them by bots.
fn mostly_bots(hits: &[Message]) -> bool {
    hits.len() >= 10 && hits.iter().filter(|m| m.author.bot).count() * 4 >= hits.len() * 3
}

// Someone you blocked or ignored: their hits fold into one row that shows and hides them.
fn hidden_hits(first: &str, count: usize, why: Option<Hidden>, shown: bool, cx: &mut Context<Waffle>) -> AnyElement {
    let why = if why == Some(Hidden::Ignored) { "ignored" } else { "blocked" };
    let label = if count == 1 { format!("1 {why} message") } else { format!("{count} {why} messages") };
    let first = first.to_owned();
    let toggle = ui::Button::new(SharedString::from(format!("hit-fold-{first}"))).variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::Sm).child(if shown { "Hide" } else { "Show" });
    ui::row()
        .px_1()
        .gap_2()
        .text_color(palette::muted(cx))
        .child(ui::line(label).flex_1())
        .child(toggle.on_click(cx.listener(move |this, _, _, cx| {
            this.toggle_fold(first.clone(), cx);
            this.redraw(Column::Panel, cx);
        })))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_newest_search_is_the_one_shown_for_its_place() {
        let results = |scope: &str| Results::new(scope.into(), "from:8 dodge", search::Query::default(), Sort::Newest);
        assert_eq!(results("guilds/1").filters, 1);
        assert!(results("guilds/1").searched("guilds/1") && !results("guilds/1").searched("guilds/2"));
        assert!(results(ALL_DMS).searched("channels/7") && !results(ALL_DMS).searched("guilds/1"));
    }

    #[test]
    fn a_spammer_s_hit_opens_only_for_who_may_deal_with_them() {
        assert_eq!(guard(None, false, false), Guard::Open);
        assert_eq!(guard(None, true, true), Guard::Ask);
        assert_eq!(guard(None, true, false), Guard::Refuse(Refusal::Spammer));
        assert_eq!(guard(Some(Hidden::Blocked), true, true), Guard::Refuse(Refusal::Blocked));
    }

    #[test]
    fn every_dm_pages_only_as_far_as_it_has_been() {
        let mut results = Results::new(ALL_DMS.into(), "", search::Query::default(), Sort::Newest);
        assert_eq!(results.reach(9), 1);
        results.cursors.push(serde_json::json!({ "timestamp": "1" }));
        assert_eq!(results.reach(9), 2);
        results.scope = "guilds/1".into();
        assert_eq!(results.reach(9), 9);
    }
}
