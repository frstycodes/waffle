use super::*;

/// Discord's wire syntax made readable: mentions become links the transcript styles and routes, custom emoji
/// pictures in the line, and what markdown knows but Discord doesn't stays as typed.
pub(super) fn readable(content: &str, ctx: &RowContext) -> String {
    wired(&blocks::as_typed(&blocks::fences(content)), ctx, wire::Faces::Pictures { animate: ctx.media.emoji })
}

// `inline_emoji` false keeps custom emoji as `:name:`, for one-line plain text such as reply quotes.
pub(super) fn readable_with(content: &str, ctx: &RowContext, inline_emoji: bool) -> String {
    wired(content, ctx, if inline_emoji { wire::Faces::Pictures { animate: ctx.media.emoji } } else { wire::Faces::Names })
}

// Code keeps what was typed.
fn wired(content: &str, ctx: &RowContext, emoji: wire::Faces) -> String {
    let look = wire::Lookup { names: &ctx.names, roles: &ctx.role_names, channels: &ctx.channel_names, marks: &ctx.channel_marks, emoji };
    outside_code(&masked_links::defused(content), |text| wire::prose(text, &look))
}

// A message's text without markdown, mentions named: for surfaces that set their own ink.
pub(crate) fn plain_text(content: &str, ctx: &RowContext) -> String {
    plain(&readable_with(content, ctx, false))
}

// The same with its markdown and custom emoji kept: mentions named, nothing linked.
pub(crate) fn named_text(content: &str, ctx: &RowContext) -> String {
    unlinked(&readable_with(content, ctx, true))
}

// Waffle's own links (`[@Mira](waffle://user/1)`) down to their labels.
fn unlinked(markdown: &str) -> String {
    let mut out = String::with_capacity(markdown.len());
    let mut rest = markdown;
    while let Some(at) = rest.find("](waffle://") {
        out.push_str(&rest[..at]);
        if let Some(open) = out.rfind('[') {
            out.remove(open);
        }
        let target = &rest[at..];
        // A custom emoji goes back to what was sent, for whoever draws it at its own size.
        if let Some(sent) = sent_emoji(target, &out) {
            out.truncate(out.len() - sent.0);
            out.push_str(&sent.1);
        }
        rest = target.find(')').map_or("", |end| &target[end + 1..]);
    }
    out.push_str(rest);
    out
}

// `](waffle://emoji/a/42)` after `:name:`: how long that label is, and `<a:name:42>`.
fn sent_emoji(target: &str, before: &str) -> Option<(usize, String)> {
    let (kind, id) = target.strip_prefix("](waffle://emoji/")?.split_once(')')?.0.split_once('/')?;
    // A default emoji's label is the emoji itself.
    let label = &before[before.strip_suffix(':')?.rfind(':')?..];
    let lead = match kind {
        "a" => "a",
        "s" => "",
        _ => return None,
    };
    Some((label.len(), format!("<{lead}{}{id}>", label.replace('\\', ""))))
}

// The same text with its markdown kept, on one line: spoilers covered, what opens a block dropped.
pub(super) fn styled_line(markdown: &str) -> String {
    unlinked(&linked_line(markdown))
}

// `styled_line` with Waffle's own links kept, so its mentions and emoji still draw and open.
pub(super) fn linked_line(markdown: &str) -> String {
    let markdown = one_line(markdown);
    let parts = spoiler_parts(&markdown);
    let paired = if parts.len().is_multiple_of(2) { parts.len() - 1 } else { parts.len() };
    parts.iter().enumerate().map(|(i, part)| match i % 2 == 1 && i < paired {
        true => "█".repeat(unmarked(part).chars().count().clamp(1, MOST_COVERED)),
        false if i >= paired => format!("||{part}"),
        false => (*part).to_owned(),
    })
    .collect()
}

// One line of plain text for a reply quote or a topic: markdown markers and link targets dropped, spoilers covered.
pub(super) fn plain(markdown: &str) -> String {
    let markdown = one_line(markdown);
    let parts = spoiler_parts(&markdown);
    let paired = if parts.len().is_multiple_of(2) { parts.len() - 1 } else { parts.len() };
    let mut out = String::with_capacity(markdown.len());
    for (i, part) in parts.iter().enumerate() {
        if i >= paired {
            out.push_str("||");
        }
        let words = unmarked(part);
        match i % 2 == 1 && i < paired {
            true => out.extend(std::iter::repeat_n('█', words.chars().count().clamp(1, MOST_COVERED))),
            false => out.push_str(&words),
        }
    }
    out
}

// The lines run together, without what marks a heading, subtext or a quote at their start; a code block keeps its own.
fn one_line(markdown: &str) -> String {
    let mut fenced = false;
    let lines = markdown.lines().filter_map(|line| {
        let block = fenced;
        fenced ^= line.matches("```").count() % 2 == 1;
        let words = match block {
            true => line,
            false => {
                let line = [">>> ", "> "].iter().find_map(|mark| line.strip_prefix(mark)).unwrap_or(line);
                ["# ", "## ", "### ", "-# "].iter().find_map(|mark| line.strip_prefix(mark)).unwrap_or(line)
            }
        };
        (!words.trim().is_empty()).then_some(words)
    });
    lines.collect::<Vec<_>>().join(" ")
}

// A covered spoiler in a one-line quote runs no longer than this.
const MOST_COVERED: usize = 24;

// Markdown's words without its marks: escapes undone, link targets gone.
pub(super) fn unmarked(markdown: &str) -> String {
    let mut out = String::with_capacity(markdown.len());
    let (mut skipping_target, mut after_bracket) = (false, false);
    let mut chars = markdown.chars().peekable();
    while let Some(c) = chars.next() {
        let bracket = std::mem::replace(&mut after_bracket, c == ']');
        match c {
            '(' if bracket => skipping_target = true,
            ')' if skipping_target => skipping_target = false,
            _ if skipping_target => {}
            '\\' if chars.peek().is_some_and(char::is_ascii_punctuation) => out.extend(chars.next()),
            // Inside a word an underscore is the word's own.
            '_' if out.ends_with(char::is_alphanumeric) && chars.peek().is_some_and(|c| c.is_alphanumeric()) => out.push(c),
            '*' | '_' | '`' | '~' | '[' | ']' => {}
            _ => out.push(c),
        }
    }
    out
}

// Custom emoji as inline images and nothing else changed: markdown outside a message (a profile bio).
pub(crate) fn inline_emoji(text: &str) -> String {
    inline_emoji_sized(text, EMOJI_SIZE)
}

// `inline_emoji` with the images `size` px square, for text smaller than a message's.
pub(crate) fn inline_emoji_sized(text: &str, size: f32) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('<') {
        let tail = &rest[start..];
        out.push_str(&rest[..start]);
        let found = tail.find('>').and_then(|end| Some((emoji_image(&tail[1..end], true, size)?, end + 1)));
        let (piece, len) = found.unwrap_or_else(|| ("<".to_owned(), 1));
        out.push_str(&piece);
        rest = &tail[len..];
    }
    out.push_str(rest);
    out
}

pub(super) const EMOJI_SIZE: f32 = 22.;

// `a:name:id` or `:name:id` as an inline image the markdown view lays out in the text flow. Its
// images carry element ids, so animated emoji play unless `animate` is off. 22px is Discord's 1.375em at 16px text.
pub(super) fn emoji_image(token: &str, animate: bool, size: f32) -> Option<String> {
    let animated = animate && token.starts_with("a:");
    let mut parts = token.trim_start_matches("a:").trim_start_matches(':').split(':');
    let (name, id) = (parts.next()?, parts.next()?);
    if parts.next().is_some() || name.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let url = Emoji { id: Some(id.to_owned()), name: name.to_owned(), animated }.url()?;
    Some(format!(r#"<img src="{url}" alt=":{name}:" width="{size}" height="{size}" />"#))
}

// The custom emoji `text` opens with, and its length.
pub(super) fn custom_emoji(text: &str) -> Option<(Emoji, usize)> {
    let end = text.find('>')?;
    let token = text.strip_prefix('<')?.get(..end - 1)?;
    emoji_image(token, true, EMOJI_SIZE)?;
    let animated = token.starts_with("a:");
    let (name, id) = token.trim_start_matches("a:").trim_start_matches(':').split_once(':')?;
    Some((Emoji { id: Some(id.to_owned()), name: name.to_owned(), animated }, end + 1))
}

// Discord's jumbo rule: a message of nothing but emoji (unicode or custom) and whitespace, at most 30, shows them large.
pub(super) enum JumboPart {
    Custom(Emoji),
    Unicode(String),
}

pub(super) fn jumbo_parts(content: &str) -> Option<Vec<JumboPart>> {
    let mut out = Vec::new();
    let mut rest = content.trim_start();
    while !rest.is_empty() {
        if rest.starts_with('<') {
            let (emoji, len) = custom_emoji(rest)?;
            out.push(JumboPart::Custom(emoji));
            rest = &rest[len..];
        } else {
            let len = wire::emoji_at(rest)?;
            out.push(JumboPart::Unicode(rest[..len].to_owned()));
            rest = &rest[len..];
        }
        if out.len() > 30 {
            return None;
        }
        rest = rest.trim_start();
    }
    (!out.is_empty()).then_some(out)
}

// Who is typing, names emphasised: "Mira is typing…", "Mira and Theo are typing…", then "Several people".
pub(super) fn typing_parts(names: &[&str]) -> Vec<(String, bool)> {
    let name = |n: &str| (n.to_owned(), true);
    let word = |w: &str| (w.to_owned(), false);
    match names {
        [] => Vec::new(),
        [one] => vec![name(one), word(" is typing…")],
        [a, b] => vec![name(a), word(" and "), name(b), word(" are typing…")],
        [a, b, c] => vec![name(a), word(", "), name(b), word(" and "), name(c), word(" are typing…")],
        _ => vec![word("Several people are typing…")],
    }
}

// A strip at the top of the composer: replying, editing, or a send waiting out slowmode.
pub(crate) fn bar_row(cx: &App) -> Div {
    ui::row()
        .min_h_10()
        .py_1()
        .pl_3p5()
        .pr_1p5()
        .gap_1p5()
        .border_b_1()
        .border_color(palette::line(cx))
        .text_size(ui::TEXT_SM)
        .text_color(palette::muted(cx))
}

// A reply or queued bar's label: it takes the bar's room and truncates. It carries bold runs, which ui::line's plain text can't.
pub(crate) fn bar_label(label: StyledText) -> Div {
    // lint-allow(raw-truncate): ui::line takes plain text, and this label carries bold runs
    div().min_w_0().truncate().child(label).flex_1()
}

// A placeholder name bar's width and the bars' corner.
const SKELETON_NAME: f32 = 120.;
const SKELETON_RADIUS: f32 = 6.;
// Space either side of the unread line, before the gap the next message brings.
const UNREAD_PAD: f32 = 8.;

// Placeholders shaped like the real transcript.
pub(super) fn skeleton(_cx: &App) -> AnyElement {
    let row = |(i, w): (usize, f32)| {
        ui::row()
            .items_stretch()
            .gap_4()
            .child(ui::Skeleton::circle(("skeleton-avatar", i), AVATAR))
            .child(
                ui::col().min_h_0()
                    .flex_1()
                    .gap_2()
                    .pt_1()
                    .child(ui::Skeleton::new(("skeleton-name", i)).radius(SKELETON_RADIUS).w(px(SKELETON_NAME)).h_3())
                    .child(ui::Skeleton::new(("skeleton-line", i)).radius(SKELETON_RADIUS).w(px(w)).max_w_full().h_3()),
            )
    };
    ui::col()
        .size_full()
        .px_6()
        .pb_4()
        .justify_end()
        .gap_6()
        .children([360., 220., 420., 280.].into_iter().enumerate().map(row))
        .into_any_element()
}

// The unread line: a fine red wave either side of a red dog long enough to carry "18 new", each wave growing from the
// dog so both meet it flat. `gap_below` is the space the next row adds above itself (a new group's gap), added on top so
// the line sits midway between the two messages.
pub(super) fn unread_line(label: SharedString, gap_below: f32) -> AnyElement {
    let wave = |from| ui::Separator::new().wavy(from).color(palette::alert()).flex_1();
    let row = ui::row().w_full().px_4().gap_2().child(wave(ui::WaveFrom::End)).child(crate::mascot::marks::UnreadDog::new(label)).child(wave(ui::WaveFrom::Start));
    div().pt(px(UNREAD_PAD + gap_below)).pb(px(UNREAD_PAD)).child(row).into_any_element()
}

// Between dates, inside the feed's gutters, never edge to edge.
pub(super) fn day_divider(timestamp: &str, cx: &App) -> AnyElement {
    let label = day(timestamp).map(|d| d.format("%A, %B %-d, %Y").to_string()).unwrap_or_default();
    div().pt(px(DIVIDER_PAD.0)).pb(px(DIVIDER_PAD.1)).px(px(GUTTER)).child(ui::Separator::new().label(label).ink(palette::faint(cx)).color(palette::line(cx))).into_any_element()
}

pub(super) fn empty_state(id: &'static str, art: impl Into<ui::Art>, title: &'static str, detail: impl Into<SharedString>, cx: &App) -> AnyElement {
    ui::row().size_full().justify_center().child(ui::Empty::new(id, art, title, detail, cx)).into_any_element()
}

pub(super) fn continues(previous: &Message, message: &Message) -> bool {
    let (Ok(a), Ok(b)) = (DateTime::parse_from_rfc3339(&previous.timestamp), DateTime::parse_from_rfc3339(&message.timestamp)) else {
        return false;
    };
    // An app's answer to a command keeps its own header and "used /command" line.
    let answers_command = message.interaction.as_ref().is_some_and(|i| i.command.is_some());
    // A webhook posts every message under one id; Discord starts a new group when its username changes.
    let same_author = previous.author.id == message.author.id && previous.author.name == message.author.name;
    // Discord also breaks a group where the ephemeral flag flips.
    let same_kind = components::is_ephemeral(previous) == components::is_ephemeral(message);
    same_author && same_kind && !answers_command && (b - a).num_seconds() < GROUP_GAP_SECS
}

pub(crate) fn local(timestamp: &str) -> Option<DateTime<Local>> {
    Some(DateTime::parse_from_rfc3339(timestamp).ok()?.with_timezone(&Local))
}

pub(crate) fn day(timestamp: &str) -> Option<NaiveDate> {
    Some(local(timestamp)?.date_naive())
}

// Settings › Chat › Use a 24-hour clock. A global, not a parameter: the formatters sit deep under
// rendering code that has no prefs to hand.
pub(super) static CLOCK_24: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(crate) fn set_clock_24(on: bool) {
    CLOCK_24.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub(super) fn clock_24() -> bool {
    CLOCK_24.load(std::sync::atomic::Ordering::Relaxed)
}

pub(crate) fn time_format(gutter: bool) -> &'static str {
    match (clock_24(), gutter) {
        (true, _) => "%H:%M",
        (false, false) => "%-I:%M %p",
        (false, true) => "%-I:%M",
    }
}

// A message's header stamp: "9:41 PM" today and "Yesterday at 11:58 PM" as Discord has them; older ones name the
// month in words instead of Discord's "11/14/2026 9:41 PM": "Nov 14 at 9:41 PM", with the year only once it
// isn't this one ("Nov 14, 2025 at 9:41 PM").
pub(crate) fn format_stamp(timestamp: &str) -> String {
    let Some(time) = local(timestamp) else { return String::new() };
    stamp_on(time, Local::now().date_naive())
}

pub(super) fn stamp_on(time: chrono::DateTime<Local>, today: chrono::NaiveDate) -> String {
    let clock = time.format(time_format(false));
    match (today - time.date_naive()).num_days() {
        0 => clock.to_string(),
        1 => format!("Yesterday at {clock}"),
        _ if chrono::Datelike::year(&time) == chrono::Datelike::year(&today) => format!("{} at {clock}", time.format("%b %-d")),
        _ => format!("{} at {clock}", time.format("%b %-d, %Y")),
    }
}

// "9:41 PM", or "21:41".
// What's unread in a feed after `read`: how many, whether there may be more than are loaded (Discord's count then reads
// "N+": the oldest loaded message is still unread), and the first. What you sent yourself is never news to you.
pub(super) fn fresh<'a>(feed: &'a crate::Feed, read: u64, me: &str) -> (usize, bool, Option<&'a Message>) {
    let mut unread = feed.messages.iter().filter(|m| crate::order(&m.id) > read && m.author.id != me);
    let first = unread.next();
    let estimated = feed.has_more && feed.messages.first().is_some_and(|m| crate::order(&m.id) > read);
    (first.is_some() as usize + unread.count(), estimated, first)
}

// "3 new", "50+ new", "99+ new"; a long unread line would stretch the dog across the column.
pub(super) fn unread_badge(count: usize, estimated: bool) -> SharedString {
    match (count, estimated) {
        (100.., _) => "99+ new".into(),
        (0, _) => "New".into(),
        (n, true) => format!("{n}+ new").into(),
        (n, false) => format!("{n} new").into(),
    }
}

// Discord's bar text: "21 new messages since 4:08 PM", "50+ new messages since…" when not all are loaded,
// and " on November 3, 2026" after the time when the first unread is from another day.
pub(super) fn unread_label(count: usize, estimated: bool, since: &str) -> String {
    let messages = match (estimated, count) {
        (true, n) => format!("{n}+ new messages"),
        (false, 1) => "1 new message".to_owned(),
        (false, n) => format!("{n} new messages"),
    };
    format!("{messages} {}", since_when(since))
}

// "since 9:08 AM", or "since 9:08 AM on November 20, 2026" before today.
pub(super) fn since_when(since: &str) -> String {
    let today = chrono::Local::now().date_naive();
    match day(since).filter(|d| *d != today) {
        Some(d) => format!("since {} on {}", clock(since), d.format("%B %-d, %Y")),
        None => format!("since {}", clock(since)),
    }
}

pub(crate) fn clock(timestamp: &str) -> String {
    local(timestamp).map(|t| t.format(time_format(false)).to_string()).unwrap_or_default()
}

// The continuation gutter's "9:41": the half of the day is the header's to say.
pub(super) fn gutter_clock(timestamp: &str) -> String {
    local(timestamp).map(|t| t.format(time_format(true)).to_string()).unwrap_or_default()
}

pub(crate) fn format_size(bytes: u64) -> String {
    match bytes {
        b if b >= 1 << 30 => format!("{:.2} GB", b as f64 / (1 << 30) as f64),
        b if b >= 1 << 20 => format!("{:.2} MB", b as f64 / (1 << 20) as f64),
        b if b >= 1 << 10 => format!("{:.2} KB", b as f64 / (1 << 10) as f64),
        b => format!("{b} bytes"),
    }
}

// A breadcrumb back up the hierarchy: muted until hovered.
pub(super) fn crumb(id: &'static str, cx: &App) -> Stateful<Div> {
    let (hover, strong) = (palette::hover(cx), palette::strong(cx));
    // lint-allow(custom-button): ui::Button has no breadcrumb look (ui::Breadcrumb, once it exists, is the home), muted ink that strengthens on hover and takes the surrounding type
    ui::row()
        .id(id)
        .occlude()
        .h_8()
        .px_1p5()
        .gap_1p5()
        .squircle(RADIUS_SM)
        .cursor_pointer()
        .whitespace_nowrap()
        .font_weight(FontWeight::NORMAL)
        .text_color(palette::muted(cx))
        .hover(move |s| s.bg(hover).text_color(strong))
}
