// What the forum computes and draws without the app: arranging and searching posts, snowflake times, the
// picture mosaic, the post body Discord takes, and the small chips and labels.
use super::*;

pub(super) const NO_TITLE: &str = "A title is required";

pub(super) fn insert_previews(state: &mut ForumState, body: &Value) {
    for m in body["first_messages"].as_array().into_iter().flatten().filter_map(parse_message) {
        state.previews.insert(m.channel_id.clone(), m);
    }
}

// Archived posts, the latest active first, 25 at a time; with tags picked, only the ones that carry them.
pub(super) fn archive_path(forum_id: &str, key: &ArchiveKey, offset: usize) -> String {
    let tags = if key.tags.is_empty() { String::new() } else { format!("&tag={}", key.tags.join("%2C")) };
    let matching = if key.match_all { "match_all" } else { "match_some" };
    format!("/channels/{forum_id}/threads/search?archived=true&sort_by=last_message_time&sort_order=desc&limit=25{tags}&tag_setting={matching}&offset={offset}")
}

// Not verified: that the server takes an empty `name` with only tags; Discord's client sends both.
pub(super) fn search_path(forum_id: &str, key: &SearchKey) -> String {
    let mut url = reqwest::Url::parse("https://x/").expect("static URL");
    {
        let mut query = url.query_pairs_mut();
        query.append_pair("name", &key.query);
        if !key.tags.is_empty() {
            query.append_pair("tag", &key.tags.join(","));
        }
        query.append_pair("tag_setting", if key.match_all { "match_all" } else { "match_some" });
    }
    format!("/channels/{forum_id}/threads/search?{}", url.query().unwrap_or_default())
}

// The posts to show, Discord's way: tag filter and sort over everything loaded, pinned first, then
// archived ones under Older Posts. A text search also matches the opening messages we hold, adds
// Discord's own hits, and drops the Older Posts split.
pub(super) fn arrange(posts: Vec<Channel>, found: &[Channel], view: ForumView, filter: &[String], query: &str, previews: &HashMap<String, Message>) -> Listing {
    let words = words(query);
    let mut posts: Vec<Channel> = posts.into_iter().filter(|p| tags_match(p, filter, view.match_all) && words_match(p, previews.get(&p.id), &words)).collect();
    for hit in found.iter().filter(|h| tags_match(h, filter, view.match_all)) {
        if !posts.iter().any(|p| p.id == hit.id) {
            posts.push(hit.clone());
        }
    }
    posts.sort_by_key(|p| Reverse((p.thread.as_ref().is_some_and(|t| t.pinned), sort_key(p, view.by_creation))));
    if !words.is_empty() {
        return Listing { active: posts, older: Vec::new() };
    }
    let (older, active) = posts.into_iter().partition(|p| p.thread.as_ref().is_some_and(|t| t.archived));
    Listing { active, older }
}

// Match Some: any picked tag; Match All: every one. A post without tags never matches a filter.
pub(super) fn tags_match(post: &Channel, filter: &[String], match_all: bool) -> bool {
    if filter.is_empty() {
        return true;
    }
    let applied = post.thread.as_ref().map_or(&[][..], |t| t.applied_tags.as_slice());
    match match_all {
        true => filter.iter().all(|t| applied.contains(t)),
        false => filter.iter().any(|t| applied.contains(t)),
    }
}

pub(super) fn words(query: &str) -> Vec<String> {
    query.split_whitespace().map(str::to_lowercase).collect()
}

pub(super) fn words_match(post: &Channel, first: Option<&Message>, words: &[String]) -> bool {
    let haystack = format!("{} {}", post.name, first.map_or("", |m| m.content.as_str())).to_lowercase();
    words.iter().all(|w| haystack.contains(w.as_str()))
}

// Recently Active: the last message, or the post itself; Date Posted: the post's own id.
pub(super) fn sort_key(post: &Channel, by_creation: bool) -> u64 {
    match by_creation {
        true => snowflake(&post.id),
        false => post.last_message_id.as_deref().map_or_else(|| snowflake(&post.id), snowflake),
    }
}

pub(super) fn snowflake(id: &str) -> u64 {
    id.parse().unwrap_or(0)
}

pub(super) fn snowflake_ms(id: &str) -> i64 {
    (snowflake(id) >> 22) as i64 + DISCORD_EPOCH
}

pub(super) fn ago(id: &str) -> String {
    ui::ago_within_month(chrono::Utc::now().timestamp_millis() - snowflake_ms(id))
}

pub(super) fn post_age(post: &Channel) -> String {
    ago(&post.id)
}

// The card's time: last activity, or the post's age when sorted by Date Posted. Its tooltip says when it was posted.
pub(super) fn post_time(post: &Channel, by_creation: bool) -> Stateful<Div> {
    let since = if by_creation { post.id.as_str() } else { post.last_message_id.as_deref().unwrap_or(&post.id) };
    let posted = chrono::DateTime::from_timestamp_millis(snowflake_ms(&post.id)).map(|t| crate::chat::format_stamp(&t.to_rfc3339())).unwrap_or_default();
    div().id(SharedString::from(format!("post-time-{}", post.id))).child(ago(since)).tooltip(move |window, cx| ui::Tooltip::new(format!("Posted {posted}")).build(window, cx))
}

// A picture on a card, and whether it stays covered: a spoiler, or something the reader's filters hide.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Tile {
    pub(super) url: String,
    pub(super) covered: bool,
}

// The first message's pictures, four at most: its images and videos' posters, else an embed's thumbnail.
pub(super) fn post_media(first: &Message, hides: impl Fn(&crate::discord::Media) -> bool) -> Vec<Tile> {
    let still = |media: &crate::discord::Media| match &media.kind {
        MediaKind::Image => media.url.clone(),
        MediaKind::Video { poster } | MediaKind::Gif { poster } => poster.clone(),
    };
    if !first.media.is_empty() {
        return first.media.iter().take(MOSAIC_MAX).map(|m| Tile { url: still(m), covered: hides(m) }).collect();
    }
    first.embeds.iter().find_map(|e| e.images.first().or(e.thumbnail.as_ref())).map(|m| Tile { url: m.url.clone(), covered: hides(m) }).into_iter().collect()
}

// How a card lays out its pictures: one, two side by side, one beside a stack of two, or two by two.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Mosaic {
    One,
    Pair,
    OneTwo,
    Grid,
}

impl Mosaic {
    pub(super) fn of(count: usize) -> Option<Self> {
        match count {
            0 => None,
            1 => Some(Self::One),
            2 => Some(Self::Pair),
            3 => Some(Self::OneTwo),
            _ => Some(Self::Grid),
        }
    }
}

pub(super) fn mosaic_view(tiles: &[Tile], height: f32, gap: f32, cx: &Context<Waffle>) -> Option<Div> {
    let layout = Mosaic::of(tiles.len())?;
    let radius = if layout == Mosaic::One { ui::RADIUS_MD } else { ui::RADIUS_XS };
    let fill = palette::selected(cx);
    let muted = palette::muted(cx);
    let tile = |tile: &Tile| {
        let frame = div().flex_1().min_w_0().min_h_0();
        match tile.covered {
            // Never loaded: nothing of the picture shows.
            true => frame.squircle(radius).bg(fill).child(ui::row().size_full().justify_center().text_size(ui::TEXT_XS).font_weight(FontWeight::SEMIBOLD).text_color(muted).child(ui::line("Spoiler"))),
            false => frame.child(ui::media(tile.url.clone(), ui::all(radius)).size_full().bg(fill).object_fit(gpui_kit::ObjectFit::Cover)),
        }
    };
    let row = |tiles: &[Tile]| ui::row().items_stretch().flex_1().min_h_0().gap(px(gap)).children(tiles.iter().map(tile));
    let frame = ui::row().items_stretch().h(px(height)).gap(px(gap));
    Some(match layout {
        Mosaic::One | Mosaic::Pair => frame.children(tiles.iter().map(tile)),
        Mosaic::OneTwo => frame.child(tile(&tiles[0])).child(ui::col().min_h_0().flex_1().gap(px(gap)).children(tiles[1..3].iter().map(tile))),
        Mosaic::Grid => frame.flex_col().child(row(&tiles[0..2])).child(row(&tiles[2..4])),
    })
}

// Discord's "(N New)" count: capped at 25+, and 1+ while the count is unknown.
pub(super) fn new_count_label(count: Option<u32>) -> String {
    match count {
        Some(n) if n >= UNREAD_CAP => format!("{UNREAD_CAP}+"),
        Some(n) if n > 0 => n.to_string(),
        _ => "1+".to_owned(),
    }
}

pub(super) fn new_posts_label(count: usize) -> String {
    match count {
        1 => "1 New Post".to_owned(),
        n => format!("{n} New Posts"),
    }
}

pub(super) fn guidelines_text(forum: &Channel) -> Option<&str> {
    forum.topic.as_deref().map(str::trim).filter(|t| !t.is_empty())
}

// The most-used reaction on the opening message, super reactions counted in, else the forum's default one with none.
pub(super) fn top_reaction(first: &Message, forum: &Channel) -> Option<(Emoji, Option<Reaction>)> {
    // The first of equals leads, as they're ordered on the message.
    match first.reactions.iter().rev().max_by_key(|r| r.count + r.burst_count) {
        Some(r) => Some((r.emoji.clone(), Some(r.clone()))),
        None => forum.props.default_reaction.clone().map(|e| (e, None)),
    }
}

// Title, two lines at most; search words light up.
pub(super) fn post_title(post: &Channel, words: &[String], ink: gpui_kit::Hsla, size: f32, cx: &Context<Waffle>) -> Div {
    let hit = HighlightStyle { background_color: Some(palette::accent_soft(cx)), color: Some(palette::accent_ink(cx)), ..Default::default() };
    let ranges = hits(&post.name, words);
    // lint-allow(raw-truncate): ui::line clamps to one line; a post's title clamps to two
    div().line_clamp(2).text_ellipsis().text_size(px(size)).font_weight(FontWeight::MEDIUM).text_color(ink).child(StyledText::new(post.name.clone()).with_highlights(ranges.into_iter().map(|r| (r, hit))))
}

// Byte ranges of each search word in `text`, case-insensitively. Lowercasing can change a letter's length, so
// each byte of the lowered text remembers the letter it came from.
pub(super) fn hits(text: &str, words: &[String]) -> Vec<Range<usize>> {
    let mut lower = String::with_capacity(text.len());
    let mut from: Vec<Range<usize>> = Vec::with_capacity(text.len());
    for (at, c) in text.char_indices() {
        let before = lower.len();
        lower.extend(c.to_lowercase());
        from.extend(std::iter::repeat_n(at..at + c.len_utf8(), lower.len() - before));
    }
    let found = words.iter().filter(|w| !w.is_empty()).flat_map(|w| lower.match_indices(w.as_str()).map(|(at, m)| from[at].start..from[at + m.len() - 1].end).collect::<Vec<_>>());
    let mut ranges: Vec<Range<usize>> = found.collect();
    ranges.sort_by_key(|r| r.start);
    ranges.dedup_by(|next, kept| next.start < kept.end);
    ranges
}

// `new` into `posts`, leaving out the ones already there: pages overlap when posts archive between them.
pub(super) fn add_unheld(posts: &mut Vec<Channel>, new: Vec<Channel>) {
    for post in new {
        if !posts.iter().any(|p| p.id == post.id) {
            posts.push(post);
        }
    }
}

// A message landing in a post: the newest one is its last activity, and all but the opening one are replies.
pub(super) fn bump(post: &mut Channel, message_id: &str) {
    if post.last_message_id.as_deref().map_or(0, snowflake) >= snowflake(message_id) {
        return;
    }
    post.last_message_id = Some(message_id.to_owned());
    if message_id != post.id
        && let Some(meta) = post.thread.as_mut()
    {
        meta.message_count += 1;
    }
}

// Discord's media layout: columns = max(floor(t + (w/320 − t)/2), 1) where t = w/450.
pub(super) fn gallery_columns(width: f32) -> usize {
    let t = width / 450.;
    ((t + (width / 320. - t) / 2.).floor() as usize).max(1)
}

// `has_message`: text, files or a sticker.
pub(super) fn post_error(name: &str, has_message: bool, missing_tag: bool) -> Option<&'static str> {
    match () {
        _ if name.is_empty() => Some(NO_TITLE),
        _ if !has_message => Some("A message is required"),
        _ if missing_tag => Some("A tag is required to create a post in this channel"),
        _ => None,
    }
}

// Discord's create-post body; files go alongside as `files[n]`, each named here by its index.
pub(super) fn post_body(name: &str, content: &str, tags: &[String], files: &[crate::discord::Upload], sticker: Option<&str>, archive_after: u32) -> Value {
    let mut message = json!({ "content": content });
    if let Some(sticker) = sticker {
        message["sticker_ids"] = json!([sticker]);
    }
    if !files.is_empty() {
        message["attachments"] = files.iter().enumerate().map(|(i, f)| attachment_entry(i, f)).collect();
    }
    json!({ "name": name, "auto_archive_duration": archive_after, "applied_tags": tags, "message": message })
}

// Discord's serializer, as for chat uploads: alt text only when set, `is_spoiler` only when true.
pub(super) fn attachment_entry(index: usize, file: &crate::discord::Upload) -> Value {
    let mut entry = json!({ "id": index.to_string(), "filename": file.name });
    if let Some(description) = &file.description {
        entry["description"] = json!(description);
    }
    if file.spoiler {
        entry["is_spoiler"] = json!(true);
    }
    entry
}

// Why these files can't start a post: a post can't carry a Waffle P2P file or a link to your storage in place of its files.
pub(super) fn files_error(files: &[PendingFile], limit: u64) -> Option<String> {
    if files.iter().any(|f| f.fit.compressing()) {
        return Some("Your files are being prepared. Please wait.".to_owned());
    }
    let limit = crate::chat::format_size(limit);
    if let Some(file) = files.iter().find(|f| f.fit == Fit::TooLong) {
        return Some(format!("{} is too long to fit your {limit} upload limit. Clip it to post.", file.name));
    }
    files.iter().find(|f| f.fit.elsewhere()).map(|file| format!("{} is over your {limit} upload limit.", file.name))
}

// A media post's thumbnail is its first file.
pub(super) fn thumbnail_first(files: &mut Vec<PendingFile>, thumbnail: Option<&std::path::Path>) {
    if let Some(at) = files.iter().position(|f| Some(f.source.as_path()) == thumbnail) {
        let file = files.remove(at);
        files.insert(0, file);
    }
}

// The tags whose name holds `typed`; a moderator's tag only for someone who may apply it.
pub(super) fn tag_matches<'a>(tags: &'a [ForumTag], typed: &str, moderator: bool) -> Vec<&'a ForumTag> {
    let typed = typed.trim().to_lowercase();
    tags.iter().filter(|t| (moderator || !t.moderated) && t.name.to_lowercase().contains(&typed)).collect()
}

pub(super) fn tag_chip(id: SharedString, tag: &ForumTag, on: bool) -> ui::Toggle {
    ui::Toggle::new(id).pressed(on).when_some(tag.emoji.as_ref().map(|e| emoji_face(e, 16.)), |t, l| t.lead(l)).child(tag.name.clone())
}

pub(super) fn tag_item(tag: &ForumTag, act: impl Fn(&mut Waffle, &mut Window, &mut Context<Waffle>) + 'static) -> crate::menu::Item {
    let row = item(tag.name.clone(), act);
    match tag.emoji.clone() {
        Some(emoji) => row.emoji(emoji),
        None => row,
    }
}

// A tag on a card; one being filtered by takes the accent.
pub(super) fn post_tag_badge(emoji: Option<&Emoji>, name: impl Into<SharedString>, hit: bool, cx: &Context<Waffle>) -> ui::Badge {
    let (fill, ink) = if hit { (palette::accent_soft(cx), palette::accent_ink(cx)) } else { (palette::selected(cx), palette::text(cx)) };
    ui::Badge::empty().colors(fill, ink).h(px(TAG_HEIGHT)).gap_1().children(emoji.map(|e| emoji_face(e, 14.))).child(name.into())
}

pub(super) fn no_history_notice(forum: &Channel, cx: &Context<Waffle>) -> Div {
    let name = format!("#{}", forum.name);
    let text = format!("You do not have permission to view the post history of {name}.");
    let bold = HighlightStyle { font_weight: Some(FontWeight::SEMIBOLD), color: Some(palette::strong(cx)), ..Default::default() };
    let at = text.find(&name).unwrap_or(0);
    ui::col()
        .gap_2()
        .child(ui::Separator::new().label("Older Posts"))
        .child(div().text_center().text_size(ui::TEXT_SM).text_color(palette::muted(cx)).child(StyledText::new(text.clone()).with_highlights([(at..at + name.len(), bold)])))
}

// A post card still loading: title, two lines of its opening message, and the foot.
pub(super) fn post_skeleton(i: usize, cx: &gpui_kit::App) -> AnyElement {
    let line = |part: &str, width: f32| ui::Skeleton::new(SharedString::from(format!("post-skel-{part}-{i}"))).radius(4.).h_3().w(gpui_kit::relative(width));
    ui::col()
        .p_4()
        .gap_2p5()
        .squircle(ui::RADIUS_LG)
        .bg(palette::surface(Level::Sidebar, cx))
        .child(line("title", [0.5, 0.35, 0.6, 0.42][i % 4]).h_4())
        .child(line("body", 0.9))
        .child(line("body2", 0.7))
        .child(line("foot", 0.25))
        .into_any_element()
}
