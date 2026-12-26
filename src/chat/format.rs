use crate::ui::Icon;
use super::*;

/// Discord's wire syntax made readable: mentions become links the transcript styles and routes,
/// custom emoji become inline images at Discord's 1.375em (animated ones play).
pub(super) fn readable(content: &str, ctx: &RowContext) -> String {
    readable_with(content, ctx, true)
}

// `inline_emoji` false keeps custom emoji as `:name:`, for one-line plain text such as reply quotes.
// Code keeps what was typed.
pub(super) fn readable_with(content: &str, ctx: &RowContext, inline_emoji: bool) -> String {
    outside_code(content, |text| readable_prose(text, ctx, inline_emoji))
}

fn readable_prose(content: &str, ctx: &RowContext, inline_emoji: bool) -> String {
    let mut out = String::with_capacity(content.len());
    let mut rest = content;
    while let Some(start) = rest.find('<') {
        out.push_str(&rest[..start]);
        let tail = &rest[start..];
        let Some(end) = tail.find('>') else {
            out.push_str(tail);
            return out;
        };
        let token = &tail[1..end];
        let replacement = if let Some(id) = token.strip_prefix("@&") {
            Some(ctx.role_names.get(id).map_or_else(|| "@unknown-role".to_owned(), |n| format!("[@{n}](waffle://role/{id})")))
        } else if let Some(id) = token.strip_prefix("@!").or_else(|| token.strip_prefix('@')) {
            Some(format!("[@{}](waffle://user/{id})", ctx.names.get(id).map_or("unknown-user", String::as_str)))
        } else if let Some(id) = token.strip_prefix('#') {
            ctx.channel_names.get(id).map(|n| format!("[#{n}](waffle://channel/{id})"))
        } else if let Some(stamp) = token.strip_prefix("t:") {
            discord_timestamp(stamp)
        } else if let Some(name) = token.strip_prefix("a:").or_else(|| token.strip_prefix(':')) {
            match (inline_emoji, emoji_image(token, ctx.media.emoji, EMOJI_SIZE)) {
                (true, Some(html)) => Some(html),
                _ => name.split(':').next().map(|n| format!(":{n}:")),
            }
        } else {
            None
        };
        match replacement {
            Some(r) => out.push_str(&r),
            None => out.push_str(&tail[..=end]),
        }
        rest = &tail[end + 1..];
    }
    out.push_str(rest);
    let out = crate::link_preview::channel_chips(&out, &ctx.channel_names);
    link_everyone(&out)
}

// `@everyone` and `@here` as links, but not the one in an address like `me@here.com`.
pub(super) fn link_everyone(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for (i, part) in text.split('@').enumerate() {
        let word = ["everyone", "here"].into_iter().find(|w| part.starts_with(w)).filter(|_| i > 0 && !out.ends_with(char::is_alphanumeric));
        match word {
            Some(word) => out.push_str(&format!("[@{word}](waffle://{word}){}", &part[word.len()..])),
            None if i > 0 => out.extend(["@", part]),
            None => out.push_str(part),
        }
    }
    out
}

// A message's text without markdown, mentions named: for surfaces that set their own ink.
pub(crate) fn plain_text(content: &str, ctx: &RowContext) -> String {
    plain(&readable_with(content, ctx, false))
}

// One line of plain text for the reply quote: markdown markers and link targets dropped.
pub(super) fn plain(markdown: &str) -> String {
    let mut out = String::with_capacity(markdown.len());
    let (mut skipping_target, mut after_bracket) = (false, false);
    for c in markdown.chars() {
        match c {
            '(' if after_bracket => skipping_target = true,
            ')' if skipping_target => skipping_target = false,
            _ if skipping_target => {}
            '*' | '_' | '`' | '~' | '[' | ']' => {}
            '\n' => out.push(' '),
            _ => out.push(c),
        }
        after_bracket = c == ']';
    }
    out
}

// `<t:1731590400:R>` and friends, rendered in the reader's time zone like Discord does.
pub(super) fn discord_timestamp(stamp: &str) -> Option<String> {
    let (secs, style) = stamp.split_once(':').unwrap_or((stamp, "f"));
    let time = DateTime::from_timestamp(secs.parse().ok()?, 0)?.with_timezone(&Local);
    let (clock, date) = (time.format(time_format(false)), time.format("%B %-d, %Y"));
    Some(format!("`{}`", match style {
        "t" => clock.to_string(),
        "T" if CLOCK_24.load(std::sync::atomic::Ordering::Relaxed) => time.format("%H:%M:%S").to_string(),
        "T" => time.format("%-I:%M:%S %p").to_string(),
        "d" => time.format("%-m/%-d/%Y").to_string(),
        "D" => date.to_string(),
        "F" => format!("{}, {date} {clock}", time.format("%A")),
        "R" => relative(Local::now().signed_duration_since(time)),
        _ => format!("{date} {clock}"),
    }))
}

pub(crate) fn relative(delta: chrono::TimeDelta) -> String {
    let (secs, future) = (delta.num_seconds().abs(), delta.num_seconds() < 0);
    let (n, unit) = match secs {
        s if s < 60 => (s, "second"),
        s if s < 3600 => (s / 60, "minute"),
        s if s < 86_400 => (s / 3600, "hour"),
        s if s < 2_592_000 => (s / 86_400, "day"),
        s if s < 31_536_000 => (s / 2_592_000, "month"),
        s => (s / 31_536_000, "year"),
    };
    let unit = if n == 1 { unit.to_string() } else { format!("{unit}s") };
    if future { format!("in {n} {unit}") } else { format!("{n} {unit} ago") }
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
        let Some(end) = tail.find('>') else { break };
        out.push_str(&rest[..start]);
        match emoji_image(&tail[1..end], true, size) {
            Some(html) => out.push_str(&html),
            None => out.push_str(&tail[..=end]),
        }
        rest = &tail[end + 1..];
    }
    out.push_str(rest);
    out
}

const EMOJI_SIZE: f32 = 22.;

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

pub(super) fn custom_emoji(content: &str) -> Vec<Emoji> {
    let mut out = Vec::new();
    let mut rest = content;
    while let Some(start) = rest.find('<') {
        let tail = &rest[start..];
        let Some(end) = tail.find('>') else { break };
        let token = &tail[1..end];
        let animated = token.starts_with("a:");
        let parts: Vec<&str> = token.trim_start_matches("a:").trim_start_matches(':').split(':').collect();
        if (token.starts_with(':') || animated) && parts.len() == 2 {
            out.push(Emoji { id: Some(parts[1].to_owned()), name: parts[0].to_owned(), animated });
        }
        rest = &tail[end + 1..];
    }
    out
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
            let end = rest.find('>')?;
            out.push(JumboPart::Custom(custom_emoji(&rest[..=end]).pop()?));
            rest = &rest[end + 1..];
        } else {
            // Longest prefix that is one emoji, so ZWJ families and flags stay whole.
            let len = (1..=rest.len().min(48)).rev().filter(|&n| rest.is_char_boundary(n)).find(|&n| emojis::get(&rest[..n]).is_some())?;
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

// How faint the Nitro row's emoji sit: you can see them, not pick them.
const UPSELL_DIM: f32 = 0.55;

// A keycap and what it does, for the edit bar.
// A suggestion's face: an avatar, a channel's #, an emoji.
pub(crate) fn suggest_lead(lead: &crate::SuggestLead, cx: &App) -> AnyElement {
    match lead {
        crate::SuggestLead::Avatar(url) => ui::Avatar::new(url.clone(), 28.).into_any_element(),
        crate::SuggestLead::Channel => ui::row().size_7().flex_none().rounded_full().bg(palette::selected(cx)).text_color(palette::muted(cx)).justify_center().child(Icon::new(Glyph::Hashtag).size(ui::ICON_MD)).into_any_element(),
        crate::SuggestLead::Emoji(emoji) => ui::row().size_7().flex_none().justify_center().child(crate::menu::emoji_face(emoji, 22.)).into_any_element(),
        crate::SuggestLead::Upsell(emojis) => ui::row().h_7().flex_none().gap_1().opacity(UPSELL_DIM).children(emojis.iter().map(|e| crate::menu::emoji_face(e, 22.))).child(Icon::new(Glyph::HashtagLock).size(ui::ICON_SM)).into_any_element(),
        crate::SuggestLead::Command(glyph) => ui::row().size_7().flex_none().justify_center().text_color(palette::muted(cx)).child(Icon::new(*glyph).size(ui::ICON_XL)).into_any_element(),
    }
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
                    .child(ui::Skeleton::new(("skeleton-line", i)).radius(SKELETON_RADIUS).w(px(w)).h_3()),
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

pub(super) fn time_format(gutter: bool) -> &'static str {
    match (CLOCK_24.load(std::sync::atomic::Ordering::Relaxed), gutter) {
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
        b if b >= 1 << 30 => format!("{:.1} GB", b as f64 / (1 << 30) as f64),
        b if b >= 1 << 20 => format!("{:.1} MB", b as f64 / (1 << 20) as f64),
        b if b >= 1 << 10 => format!("{:.0} KB", b as f64 / (1 << 10) as f64),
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
