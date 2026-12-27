// A forum's posts as one virtualized list: cards a row at a time (one, or as many as the gallery is wide), with Older
// Posts between the active and the archived ones. Older pages load as the end comes near.
use std::{
    cell::Cell,
    hash::{DefaultHasher, Hash, Hasher},
};

use gpui_kit::{ListAlignment, ListState, list};

use super::*;
use crate::ui::Icon;

const OVERDRAW: f32 = 600.;
// The next page is asked for this many rows before the end.
const PREFETCH: usize = 6;
// The column's side padding and the gallery's gap.
const PADDING: f32 = 16.;
const GAP: f32 = 16.;

pub(super) struct PostFeed {
    list: ListState,
    // What each row last held that decides its height, so only rows that changed are measured again.
    drawn: Vec<u64>, // lint-allow(unbounded-growth): one number per row of the posts loaded, replaced whole
    width: Rc<Cell<f32>>,
}

impl Default for PostFeed {
    fn default() -> Self {
        Self { list: ListState::new(0, ListAlignment::Top, px(OVERDRAW)), drawn: Vec::new(), width: Rc::new(Cell::new(0.)) }
    }
}

impl PostFeed {
    fn follow(&mut self, rows: Vec<u64>) {
        if let Some((old, new)) = changed(&self.drawn, &rows) {
            self.list.splice(old, new);
            self.drawn = rows;
        }
    }
}

// The rows of `old` to replace, and by how many: all but what both share at the start and the end.
pub(super) fn changed(old: &[u64], new: &[u64]) -> Option<(Range<usize>, usize)> {
    if old == new {
        return None;
    }
    let head = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let tail = old[head..].iter().rev().zip(new[head..].iter().rev()).take_while(|(a, b)| a == b).count();
    Some((head..old.len() - tail, new.len() - tail - head))
}

pub(super) enum PostRow {
    Failed(SharedString),
    Held(usize),
    Cards(Vec<Channel>),
    Older,
    NoHistory,
    Loading,
}

pub(super) fn post_rows(listing: &mut Listing, columns: usize) -> Vec<PostRow> {
    let cards = |posts: Vec<Channel>| posts.chunks(columns.max(1)).map(|c| PostRow::Cards(c.to_vec())).collect::<Vec<_>>();
    let mut rows = cards(std::mem::take(&mut listing.active));
    if !listing.older.is_empty() {
        rows.push(PostRow::Older);
        rows.extend(cards(std::mem::take(&mut listing.older)));
    }
    rows
}

impl Waffle {
    pub(super) fn forum_feed(&mut self, forum: &Channel, mut page: ForumPage, cx: &mut Context<Self>) -> AnyElement {
        let state = self.forums.entry(forum.id.clone()).or_default();
        let (error, held, more) = (state.error.clone(), state.held_back.len(), state.has_more && !state.loading && state.error.is_none() && page.words.is_empty());
        let (width, loading) = (state.feed.width.clone(), state.loading && state.loaded);
        let nothing = page.listing.active.is_empty() && page.listing.older.is_empty();
        if nothing && !page.settled && held == 0 {
            return column_box().pt_2().gap_2().children((0..4).map(|i| post_skeleton(i, cx))).map(centred);
        }
        let mut rows: Vec<PostRow> = Vec::new();
        rows.extend(error.map(PostRow::Failed));
        rows.extend((held > 0).then_some(PostRow::Held(held)));
        if nothing && !page.searching {
            let notes: Vec<AnyElement> = rows.iter().map(|row| self.feed_note(forum, row, cx)).collect();
            let no_history = (!page.history && page.words.is_empty()).then(|| no_history_notice(forum, cx));
            return column_box().pt_2().gap_3().children(notes).child(self.forum_empty(forum, &page, cx)).children(no_history).map(centred);
        }
        let inner = (width.get().min(CONTENT_WIDTH) - PADDING * 2.).max(0.);
        let gallery = page.view.gallery || page.media;
        let columns = if gallery && inner > 0. { gallery_columns(inner) } else { 1 };
        rows.extend(post_rows(&mut page.listing, columns));
        rows.extend((!page.history && page.words.is_empty()).then_some(PostRow::NoHistory));
        rows.extend(loading.then_some(PostRow::Loading));
        let keys = rows.iter().map(|row| self.row_key(forum, &page, row, columns)).collect();
        let Some(feed) = self.forums.get_mut(&forum.id).map(|s| &mut s.feed) else { return div().into_any_element() };
        feed.follow(keys);
        let (state, app, weak) = (feed.list.clone(), cx.entity(), cx.weak_entity());
        let (forum, page, card) = (forum.clone(), page, gallery.then_some((inner - GAP * (columns - 1) as f32) / columns as f32));
        let count = rows.len();
        let posts = list(state.clone(), move |ix, window, cx| {
            if more && ix + PREFETCH >= count {
                let (app, id) = (weak.clone(), forum.id.clone());
                cx.defer(move |cx| drop(app.update(cx, |this, cx| this.load_forum(id, cx))));
            }
            let Some(row) = rows.get(ix) else { return div().into_any_element() };
            app.query(cx, |this, cx| this.post_row(&forum, &page, row, ix, card, columns, window, cx))
        })
        .size_full();
        div().relative().size_full().child(ui::ScrollArea::list(posts, &state).size_full()).child(width_probe(width, cx)).into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn post_row(&self, forum: &Channel, page: &ForumPage, row: &PostRow, ix: usize, card: Option<f32>, columns: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let row = match (row, card) {
            (PostRow::Cards(posts), Some(width)) => {
                let cards: Vec<AnyElement> = posts.iter().map(|post| div().flex_1().min_w_0().child(self.gallery_card(forum, page, post, width, window, cx)).into_any_element()).collect();
                // A last row short of cards keeps the others' width.
                let blank = (posts.len()..columns).map(|_| div().flex_1().min_w_0().into_any_element()).collect::<Vec<_>>();
                ui::row().w_full().items_stretch().gap_4().children(cards).children(blank).into_any_element()
            }
            (PostRow::Cards(posts), None) => ui::col().children(posts.iter().map(|post| self.post_card(forum, page, post, window, cx))).into_any_element(),
            (note, _) => self.feed_note(forum, note, cx),
        };
        let column = column_box().map(|c| if ix == 0 { c.pt_2() } else { c }).map(|c| if card.is_some() { c.pb_4() } else { c.pb_2() });
        ui::col().w_full().items_center().child(column.child(row)).into_any_element()
    }

    fn feed_note(&self, forum: &Channel, row: &PostRow, cx: &mut Context<Self>) -> AnyElement {
        let id = forum.id.clone();
        match row {
            PostRow::Failed(error) => {
                let retry = ui::Button::new("forum-retry").variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::Sm).child("Try Again").on_click(cx.listener(move |this, _, _, cx| this.load_forum(id.clone(), cx)));
                ui::row().gap_3().text_size(ui::TEXT_SM).text_color(palette::danger_ink(cx)).child(div().flex_1().min_w_0().child(error.clone())).child(retry).into_any_element()
            }
            PostRow::Held(count) => {
                let button = ui::Button::new("forum-new-posts").child(Icon::new(Glyph::ArrowUp).size(ui::ICON_SM)).child(new_posts_label(*count));
                ui::row().justify_center().child(button.on_click(cx.listener(move |this, _, _, cx| this.show_held_back(&id, cx)))).into_any_element()
            }
            PostRow::Older => ui::Separator::new().label("Older Posts").into_any_element(),
            PostRow::NoHistory => no_history_notice(forum, cx).into_any_element(),
            PostRow::Loading => ui::row().justify_center().py_2().child(ui::Spinner::new("forum-loading", palette::muted(cx), 16.)).into_any_element(),
            PostRow::Cards(_) => div().into_any_element(),
        }
    }

    // Everything about a row that can change how tall it is.
    fn row_key(&self, forum: &Channel, page: &ForumPage, row: &PostRow, columns: usize) -> u64 {
        let mut hasher = DefaultHasher::new();
        columns.hash(&mut hasher);
        (page.view.gallery, std::mem::discriminant(row)).hash(&mut hasher);
        match row {
            PostRow::Failed(error) => error.hash(&mut hasher),
            PostRow::Cards(posts) => {
                let state = self.forums.get(&forum.id);
                for post in posts {
                    let tags = post.thread.as_ref().map(|t| (&t.applied_tags, t.pinned));
                    let first = state.and_then(|s| s.previews.get(&post.id));
                    (&post.id, &post.name, tags, self.is_new_post(&forum.id, post)).hash(&mut hasher);
                    (first.map(|m| (&m.content, m.media.len(), m.embeds.len(), m.reactions.is_empty())), first.map(|m| self.hidden_author(&m.author.id))).hash(&mut hasher);
                    state.is_some_and(|s| s.gone.contains(&post.id)).hash(&mut hasher);
                }
            }
            PostRow::Held(_) | PostRow::Older | PostRow::NoHistory | PostRow::Loading => {}
        }
        hasher.finish()
    }

    // No posts, none with these tags, or none matching the search.
    fn forum_empty(&self, forum: &Channel, page: &ForumPage, cx: &mut Context<Self>) -> Div {
        if !page.query.is_empty() {
            return ui::Empty::new("forum-empty", Illustration::SearchEmpty, "No matching posts", "Search looks at post titles and the opening messages loaded so far.", cx);
        }
        if !page.filter.is_empty() {
            let (title, body) = match page.filter.len() {
                1 => ("There are no posts with this tag yet!", "Be the first to start a conversation with this tag"),
                _ => ("There are no posts with these tags yet!", "Be the first to start a conversation with these tags"),
            };
            let id = forum.id.clone();
            let clear = ui::Button::new("forum-empty-clear").variant(ui::ButtonVariant::Secondary).child("Clear all").on_click(cx.listener(move |this, _, _, cx| this.clear_forum_filter(&id, cx)));
            return ui::Empty::new("forum-empty", Illustration::ForumEmpty, title, body, cx).child(div().pt_2().child(clear));
        }
        let new_post = page.can_post.then(|| div().pt_2().child(self.new_post_button("forum-empty-new", &forum.id, cx)));
        ui::Empty::new("forum-empty", Illustration::ForumEmpty, "Make the first post!", "Be the first to start the conversation!", cx).children(new_post)
    }
}

fn column_box() -> Div {
    ui::col().w_full().max_w(px(CONTENT_WIDTH)).px_4()
}

fn centred(column: Div) -> AnyElement {
    ui::ScrollArea::fading("forum-scroll", div().size_full().child(ui::col().w_full().items_center().child(column))).size_full().into_any_element()
}

// The list's width as it paints, which decides the gallery's columns; the column redraws only when it changes.
fn width_probe(width: Rc<Cell<f32>>, cx: &Context<Waffle>) -> impl IntoElement + use<> {
    let this = cx.weak_entity();
    gpui_kit::canvas(
        move |bounds, _, cx| {
            let now = f32::from(bounds.size.width);
            if (now - width.get()).abs() > 0.5 {
                width.set(now);
                this.update(cx, |this, cx| this.redraw(Column::Main, cx)).ok();
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0()
}
