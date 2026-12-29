// The strip over a forum's posts: the search field that also starts a post, Sort & View, the guidelines, the search's
// status and the tags to filter by.
use super::*;
use crate::ui::{Icon, OnPress as _};

impl Waffle {
    // One field looks posts up and names a new one: Shift+Enter, or New Post, opens the form under it with what's typed
    // as the title.
    pub(super) fn forum_toolbar(&self, forum: &Channel, page: &ForumPage, search: &Entity<InputState>, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let column = ui::col().flex_none().w_full().max_w(px(CONTENT_WIDTH)).px_4().pt_4().pb_1().gap_2p5();
        if page.writing {
            return column.child(self.title_row(search, cx));
        }
        let id = forum.id.clone();
        let sort = ui::Button::new("forum-sort")
            .variant(ui::ButtonVariant::Ghost)
            .child(Icon::new(Glyph::SortDesc).size(ui::ICON_MD))
            .child(if page.media { "Sort" } else { "Sort & View" })
            .on_press(cx.listener(move |this, e: &gpui_kit::ClickEvent, _, cx| {
                let id = id.clone();
                this.open_live_menu(e.position(), move |this, _| this.sort_view_entries(&id), cx);
            }));
        let guidelines = guidelines_text(forum).map(|_| {
            let id = forum.id.clone();
            ui::Button::new("forum-guidelines")
                .variant(ui::ButtonVariant::Ghost)
                .size(ui::ButtonSize::IconSm)
                .icon(Glyph::BookOpen)
                .tooltip_text("Post Guidelines")
                .on_click(cx.listener(move |this, _, window, cx| this.open_guidelines(id.clone(), window, cx)))
        });
        let new_post = page.can_post.then(|| self.new_post_button("forum-new-post", &forum.id, cx));
        let refused = (!page.can_post).then(|| div().text_size(ui::TEXT_SM).text_color(palette::muted(cx)).child("You do not have permission to post in this channel."));
        let read_guidelines = self.forums.get(&forum.id).is_some_and(|s| s.guidelines_open).then(|| self.guidelines_panel(forum, window, cx)).flatten();
        column
            .child(ui::row().gap_2().child(div().flex_1().min_w_0().child(ui::InputGroup::search("forum-search", search, cx))).child(sort).children(guidelines).children(new_post))
            .children(refused)
            .children(self.search_status(forum, page, cx))
            .children(read_guidelines)
            .children((!forum.props.tags.is_empty()).then(|| self.tag_row(forum, &page.filter, cx)))
    }

    pub(super) fn new_post_button(&self, key: &'static str, forum_id: &str, cx: &mut Context<Self>) -> ui::Button {
        let id = forum_id.to_owned();
        ui::Button::new(key).child(Icon::new(Glyph::Plus).size(ui::ICON_MD)).child("New Post").on_click(cx.listener(move |this, _, window, cx| this.open_new_post(id.clone(), window, cx)))
    }

    // One clipped line of tag chips, then "All" or "N selected", which opens every tag.
    fn tag_row(&self, forum: &Channel, filter: &[String], cx: &mut Context<Self>) -> Div {
        let chips: Vec<AnyElement> = forum
            .props
            .tags
            .iter()
            .map(|tag| {
                let (forum_id, tag_id) = (forum.id.clone(), tag.id.clone());
                tag_chip(SharedString::from(format!("forum-tag-{}", tag.id)), tag, filter.contains(&tag.id))
                    .flex_none()
                    .on_mouse_down(MouseButton::Right, open_tag_menu(tag, cx))
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle_forum_filter(&forum_id, &tag_id, cx)))
                    .into_any_element()
            })
            .collect();
        let id = forum.id.clone();
        let all = ui::Button::new("forum-tags-all").variant(ui::ButtonVariant::Ghost)
            .flex_none()
            .child(if filter.is_empty() { "All".to_owned() } else { format!("{} selected", filter.len()) })
            .child(Icon::new(Glyph::ChevronDown).size(ui::ICON_SM))
            .on_press(cx.listener(move |this, e: &gpui_kit::ClickEvent, _, cx| {
                let id = id.clone();
                this.open_live_menu(e.position(), move |this, _| this.tag_filter_entries(&id), cx);
            }));
        ui::row()
            .gap_2()
            .child(ui::row().items_stretch().gap_1p5().overflow_hidden().children(chips))
            .child(ui::Separator::new().orientation(ui::Orientation::Vertical).bg(palette::line_strong(cx)))
            .child(all)
    }

    // Select Tags: every tag you could pick (moderated ones only for Manage Threads), then Clear all.
    fn tag_filter_entries(&self, forum_id: &str) -> Vec<Entry> {
        let Some(forum) = self.forum_channel(forum_id) else { return Vec::new() };
        let filter = self.forums.get(forum_id).map(|s| s.filter.clone()).unwrap_or_default();
        let manage = self.can_in(forum_id, perm::MANAGE_THREADS);
        let mut out = vec![label(if filter.is_empty() { "Select Tags".to_owned() } else { format!("Select Tags ({})", filter.len()) })];
        out.extend(forum.props.tags.iter().filter(|t| manage || !t.moderated).map(|tag| {
            let (id, tag_id) = (forum_id.to_owned(), tag.id.clone());
            tag_item(tag, move |this, _, cx| this.toggle_forum_filter(&id, &tag_id, cx)).checked(filter.contains(&tag.id)).entry()
        }));
        out.push(Entry::Separator);
        let id = forum_id.to_owned();
        let clear = item("Clear All", move |this, _, cx| this.clear_forum_filter(&id, cx)).icon(Glyph::X);
        out.push(if filter.is_empty() { clear.disabled() } else { clear }.entry());
        out
    }

    // Sort & View: Discord's three groups and Reset to default. Media channels are always a gallery.
    pub(super) fn sort_view_entries(&self, forum_id: &str) -> Vec<Entry> {
        let Some(forum) = self.forum_channel(forum_id) else { return Vec::new() };
        let view = self.forum_view(forum);
        let choice = |text: &'static str, glyph: Glyph, on: bool, change: fn(&mut ForumView)| {
            let id = forum_id.to_owned();
            item(text, move |this, _, cx| this.change_forum_view(&id, change, cx)).icon(glyph).radio(on)
        };
        let mut out = vec![
            label("Sort by"),
            choice("Recently Active", Glyph::Recent, !view.by_creation, |v| v.by_creation = false).entry(),
            choice("Date Posted", Glyph::Calendar, view.by_creation, |v| v.by_creation = true).entry(),
            Entry::Separator,
        ];
        if forum.raw_type != MEDIA_CHANNEL {
            out.extend([
                label("View as"),
                choice("List", Glyph::Rows, !view.gallery, |v| v.gallery = false).entry(),
                choice("Gallery", Glyph::Gallery, view.gallery, |v| v.gallery = true).entry(),
                Entry::Separator,
            ]);
        }
        if !forum.props.tags.is_empty() {
            out.extend([
                label("Tag Matching"),
                choice("Match Some", Glyph::Tag, !view.match_all, |v| v.match_all = false).hint("Posts with any picked tag").entry(),
                choice("Match All", Glyph::Filter, view.match_all, |v| v.match_all = true).hint("Posts with every picked tag").entry(),
                Entry::Separator,
            ]);
        }
        let id = forum_id.to_owned();
        out.push(item("Reset to Default", move |this, _, cx| this.reset_forum_view(&id, cx)).icon(Glyph::Retry).entry());
        out
    }

    // Discord's line under the search: "Searching...", "No matching posts" or the count, then Clear.
    fn search_status(&self, forum: &Channel, page: &ForumPage, cx: &mut Context<Self>) -> Option<Div> {
        if page.query.is_empty() {
            return None;
        }
        let count = page.listing.active.len() + page.listing.older.len();
        let text = match count {
            0 if page.searching => "Searching...".to_owned(),
            0 if page.failed => "The search didn't go through. Try again in a moment.".to_owned(),
            0 => "No matching posts".to_owned(),
            1 => format!("1 post with \u{201c}{}\u{201d}", page.query),
            n => format!("{n} posts with \u{201c}{}\u{201d}", page.query),
        };
        let id = forum.id.clone();
        let clear = ui::Button::new("forum-search-clear").variant(ui::ButtonVariant::Link).child("Clear").on_click(cx.listener(move |this, _, window, cx| {
            if let Some(search) = this.forums.get(&id).and_then(|s| s.search.clone()) {
                search.update(cx, |s, cx| s.set_value("", window, cx));
            }
            this.queue_forum_search(&id, cx);
        }));
        let start = page.can_post.then(|| div().flex_1().text_right().child("Shift + Enter to create a new post"));
        Some(ui::row().gap_2().text_size(ui::TEXT_SM).text_color(palette::muted(cx)).child(ui::line(text)).child(clear).children(start))
    }
}
