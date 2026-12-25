use super::*;

// Discord markdown outside a message's own content (a Components V2 text block), with its mentions, its
// body at `size`.
pub(crate) fn rich_text(id: &str, text: &str, size: f32, ctx: &RowContext, cx: &App) -> AnyElement {
    ui::col().w_full().children(text_blocks(id, text, size, ctx, cx)).into_any_element()
}

// A body's markdown in order, its "-# " subtext lines small and muted between the rest. `text` is as it was sent.
pub(super) fn text_blocks(id: &str, text: &str, body: f32, ctx: &RowContext, cx: &App) -> Vec<AnyElement> {
    let runs = ctx.prose.get_or_parse(id, text, opened(id, text, ctx), || {
        let hidden = hide_spoilers(&readable(text, ctx), &mut |n| spoiler_url(id, n, ctx));
        split_subtext(&found::mark(&hidden, &ctx.prose.wanted))
            .into_iter()
            .flat_map(|(subtext, part)| ansi::split(&part).into_iter().map(move |(part, inks)| (subtext, part, inks)))
            .map(|(subtext, part, inks)| Run { subtext, code: part.contains("```"), written: part.clone().into(), text: ready(&part, ctx), inks })
            .collect()
    });
    runs.iter()
        .enumerate()
        .map(|(i, run)| {
            let size = if run.subtext { SUBTEXT } else { body };
            // Capped at the row's width so long lines wrap instead of running off the side.
            // A code block spans the message's width, as Discord's do; plain text wraps to its own.
            let block = div().min_w_0().max_w_full().when(run.code, |d| d.w_full());
            let block = block.when(run.subtext, |d| d.text_size(px(SUBTEXT)).text_color(palette::muted(cx)));
            let part = SharedString::from(format!("{id}-{i}"));
            match &run.inks {
                Some(inks) => block.pt_1p5().child(ansi::block(part, run.text.clone(), inks, ctx, cx)),
                None => block.child(view(part, run, size, ctx)),
            }
            .into_any_element()
        })
        .collect()
}

// A stretch of a text, ready for the markdown view.
pub(super) struct Run {
    subtext: bool,
    code: bool,
    // The text as its links were written, to tell whether one shows where it goes.
    written: SharedString,
    text: SharedString,
    // An ansi block's own colours.
    inks: Option<ansi::Inks>,
}

// Texts already read, kept with the lookup tables they were read against (tables.rs): a hover or a scroll redraws
// rows without parsing them again.
#[derive(Default)]
pub(crate) struct ProseCache {
    kept: std::cell::RefCell<HashMap<u64, Rc<Vec<Run>>>>,
    // The words a search was for, lit in its results (found.rs).
    wanted: Vec<String>,
}

impl ProseCache {
    pub(super) fn finding(wanted: Vec<String>) -> Self {
        Self { wanted, ..Self::default() }
    }

    fn get_or_parse(&self, id: &str, text: &str, opened: usize, parse: impl FnOnce() -> Vec<Run>) -> Rc<Vec<Run>> {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::hash::DefaultHasher::new();
        (id, text, opened).hash(&mut hasher);
        let key = hasher.finish();
        if let Some(runs) = self.kept.borrow().get(&key) {
            return runs.clone();
        }
        let runs = Rc::new(parse());
        let mut kept = self.kept.borrow_mut();
        if kept.len() >= MOST_KEPT {
            kept.clear();
        }
        kept.insert(key, runs.clone());
        runs
    }
}

// More texts than the rows on screen a few times over: start the cache again.
const MOST_KEPT: usize = 512;

// Inline marks: a mention's side padding, an option key's side padding and rounded edge, a server tag's height and gap.
pub(super) const MENTION_PAD: f32 = 2.;
const OPTION_KEY_PAD: f32 = 8.;
const OPTION_EDGE: f32 = 4.;
const TAG_HEIGHT: f32 = 16.;

// A mention as messages draw it; the composer's mention chips wear the same.
// lint-allow(custom-component): ui::Badge is a 20px block, and a mention must run inside a line of text at its size
pub(super) fn mention_badge(label: SharedString, fill: Hsla, ink: Hsla) -> Div {
    div().px(px(MENTION_PAD)).rounded_sm().bg(fill).text_color(ink).font_weight(FontWeight::MEDIUM).whitespace_nowrap().child(label)
}

// The composer's tokens: mentions in the message badge, a slash command's option names as a quieter
// chip, and the blank end of each option's value. The hover fill marks one inside the selection.
pub(super) fn composer_tokens(cx: &App) -> impl Fn(&gpui_kit::component::input::InlineTokenContext, &mut Window, &mut App) -> Div + 'static {
    let (fill, selected, ink) = (palette::accent_soft(cx), palette::accent().opacity(0.26), palette::accent_ink(cx));
    let (key_fill, key_selected, key_ink) = (palette::selected(cx), palette::accent_soft(cx), palette::muted(cx));
    move |token, _, _| {
        let chip = token.token();
        if crate::command_picker::is_end_token(chip) {
            return div().w(px(crate::command_picker::END_CHIP)).h(token.line_height());
        }
        if crate::command_picker::is_option_token(chip) {
            let fill = if token.is_selected() { key_selected } else { key_fill };
            let name = chip.text().trim_end_matches(':').to_owned();
            return option_key(name.into(), token.line_height(), fill, key_ink);
        }
        if let Some(url) = format::custom_emoji(chip.id()).and_then(|(emoji, _)| emoji.url()) {
            return ui::row().h(token.line_height()).when(token.is_selected(), |d| d.bg(selected)).child(img(url).size_5());
        }
        mention_badge(chip.label().clone(), if token.is_selected() { selected } else { fill }, ink).h(token.line_height()).flex().items_center()
    }
}

// An option name in a typed slash command: the muted left segment of the option's box, which
// `Waffle::option_boxes` strokes around it and the value typed after it.
pub(super) fn option_key(label: SharedString, height: Pixels, fill: Hsla, ink: Hsla) -> Div {
    let key = ui::row().h_full().px(px(OPTION_KEY_PAD)).rounded_l(px(OPTION_EDGE)).bg(fill).text_color(ink).text_size(ui::TEXT_SM).font_weight(FontWeight::SEMIBOLD).whitespace_nowrap().child(label);
    ui::row().items_stretch().h(height).pl(px(crate::command_picker::OPTION_GAP)).pr(px(OPTION_EDGE)).child(key)
}

// An embed's text as one block, mentions, spoilers and code buttons included. `text` is as it was sent.
pub(super) fn markdown(id: SharedString, text: &str, body: f32, ctx: &RowContext) -> TextView {
    let runs = ctx.prose.get_or_parse(&id, text, opened(&id, text, ctx), || {
        let text: String = ansi::split(&hide_spoilers(&readable(text, ctx), &mut |n| spoiler_url(&id, n, ctx))).into_iter().map(|(part, _)| part).collect();
        vec![Run { subtext: false, code: false, text: ready(&text, ctx), written: text.into(), inks: None }]
    });
    view(id, &runs[0], body, ctx)
}

// A text on one line, cut where the room ends, its links, mentions and emoji live: the topic in a channel's header.
pub(super) fn topic_line(id: &'static str, text: &str, size: f32, ctx: &RowContext) -> Div {
    let runs = ctx.prose.get_or_parse(id, text, 0, || {
        let line = crate::voice_status::inline_only(&format::linked_line(&readable(text, ctx)));
        vec![Run { subtext: false, code: false, written: line.clone().into(), text: ready(&line, ctx), inks: None }]
    });
    ui::rich_line(view(id.into(), &runs[0], size, ctx).selectable(false))
}

// How many of a text's spoilers are open: lifting one reads the text again, and nothing else.
fn opened(id: &str, text: &str, ctx: &RowContext) -> usize {
    if !text.contains("||") {
        return 0;
    }
    let lead = format!("{}~", spoiler_id(id));
    ctx.revealed.borrow().iter().filter(|key| key.starts_with(&lead)).count()
}

// A link's target ends at a space or a bracket.
fn spoiler_id(id: &str) -> String {
    id.replace(|c: char| !(c.is_ascii_alphanumeric() || c == '-'), "-")
}

// `text` in the terms the markdown view knows.
fn ready(text: &str, ctx: &RowContext) -> SharedString {
    let text = discord_underline(&discord_quote_rest(text));
    let text = if ctx.underline_links { underline_links(&text) } else { text };
    blocks::discord_breaks(&text).into()
}

fn view(id: SharedString, run: &Run, body: f32, ctx: &RowContext) -> TextView {
    let this = ctx.this.clone();
    let (copy_target, copied) = (ctx.this.clone(), ctx.copied.clone());
    let (written, titled) = (run.written.clone(), run.written.clone());
    crate::link_preview::markdown(id, run.text.clone())
        // Constant: the plugin only changes how mentions draw, never what parses.
        .markdown_extensions(MarkdownExtensions::default().parser_revision(1).plugin(pills::Pills::new(ctx)))
        // messages.css `.codeblock { margin-top: 6px }`: a block opening a message clears the name row.
        // lint-allow(raw-margin): the text view's code-block style takes the design's `.codeblock` top margin, it has no parent gap to carry it
        .style(gpui_kit::component::text::TextViewStyle { heading_base_font_size: px(body), ..Default::default() }.code_block(gpui_kit::StyleRefinement::default().mt_1p5()).heading_font_size(heading_size))
        .selectable(true)
        // Where a link goes, words over an address included, after the title it was given.
        .link_tooltip(move |url, window, cx| {
            let tip = masked_links::title_of(&titled, url).map_or_else(|| url.to_string(), |title| format!("{title} ({url})"));
            ui::Tooltip::new(tip).build(window, cx)
        })
        .code_block_actions(move |block, _, cx| code_lang::code_actions(block.lang(), block.code().to_string(), copied.as_deref() == Some(block.code().as_ref()), copy_target.clone(), cx))
        .on_link_click(move |url, event, window, cx| {
            let url = url.to_string();
            if event.is_right_click() {
                return this.update(cx, |this, _| this.menu_under.found(url)).unwrap_or(());
            }
            if !url.starts_with("waffle://") {
                let shown = crate::link_preview::shows_destination(&written, &url);
                this.update(cx, |this, cx| this.follow_link(url, shown, window, cx)).ok();
            }
        })
}

// Discord's heading sizes against the body text: # 1.5×, ## 1.25×, ### the body's own size.
pub(super) fn heading_size(level: u8, body: Pixels) -> Pixels {
    match level {
        1 => body * 1.5,
        2 => body * 1.25,
        _ => body,
    }
}

// Runs of body and of "-# " subtext lines, in order (true marks subtext, its marker dropped); fenced
// code stays body.
pub(super) fn split_subtext(text: &str) -> Vec<(bool, String)> {
    let mut runs: Vec<(bool, String)> = Vec::new();
    let mut in_fence = false;
    for line in text.split('\n') {
        let subtext = line.strip_prefix("-# ").filter(|_| !in_fence);
        if line.trim_start().starts_with("```") {
            in_fence = !in_fence;
        }
        let (is_sub, line) = subtext.map_or((false, line), |rest| (true, rest));
        match runs.last_mut() {
            Some((kind, run)) if *kind == is_sub => {
                run.push('\n');
                run.push_str(line);
            }
            _ => runs.push((is_sub, line.to_owned())),
        }
    }
    runs.retain(|(_, run)| !run.trim().is_empty());
    runs
}

// Always underline links: each web link wrapped in `<u>`, since the markdown view never underlines a link
// itself. A bare address becomes `<url>`, which autolinks after the tag where a bare one might not.
// Mentions and emoji, links too, are left alone.
pub(super) fn underline_links(markdown: &str) -> String {
    outside_code(markdown, |text| {
        let mut out = String::with_capacity(text.len() + 16);
        let mut rest = text;
        while let Some((start, end, bare)) = next_link(rest) {
            out.push_str(&rest[..start]);
            let link = &rest[start..end];
            match bare {
                true => out.push_str(&format!("<u><{link}></u>")),
                false => out.push_str(&format!("<u>{link}</u>")),
            }
            rest = &rest[end..];
        }
        out.push_str(rest);
        out
    })
}

// Discord's `__text__` underlines; CommonMark would make it bold. An address keeps its own underscores.
pub(super) fn discord_underline(text: &str) -> String {
    outside_code(text, |part| {
        let links: Vec<_> = wire::links_in(part)
            .into_iter()
            .map(|(link, bare)| if bare { link } else { link.start + part[link.clone()].rfind("](").unwrap_or(0)..link.end })
            .collect();
        let mark = |from: usize| part[from..].match_indices("__").map(|(i, _)| from + i).find(|at| !links.iter().any(|link| link.contains(at)));
        let mut out = String::with_capacity(part.len());
        let mut at = 0;
        while let Some(open) = mark(at) {
            let inner = open + 2;
            let close = mark(inner).filter(|&close| !part[inner..close].trim().is_empty() && !part[inner..close].contains('\n'));
            at = match close {
                Some(close) => {
                    out.push_str(&format!("{}<u>{}</u>", &part[at..open], &part[inner..close]));
                    close + 2
                }
                None => {
                    out.push_str(&part[at..inner]);
                    inner
                }
            };
        }
        out.push_str(&part[at..]);
        out
    })
}

// Discord's `>>> `: everything from that line to the end of the message is one quote.
pub(super) fn discord_quote_rest(text: &str) -> String {
    let mut fenced = false;
    let mut out: Vec<String> = Vec::new();
    let mut lines = text.split('\n');
    while let Some(line) = lines.next() {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
        }
        if let Some(first) = line.strip_prefix(">>> ").filter(|_| !fenced) {
            out.push(format!("> {first}"));
            out.extend(lines.map(|l| format!("> {l}")));
            break;
        }
        out.push(line.to_owned());
    }
    out.join("\n")
}

// A game's address, which Discord links as it does the web's.
pub(super) const STEAM: &str = "steam://";

// The next web link in `text`: its byte range and whether it's a bare address. A masked `[label](url)`
// and an `<url>` keep their own syntax; a bare one ends at whitespace, less trailing punctuation.
pub(super) fn next_link(text: &str) -> Option<(usize, usize, bool)> {
    let mut from = 0;
    loop {
        let at = from + [text[from..].find("http"), text[from..].find(STEAM)].into_iter().flatten().min()?;
        let after = &text[at..];
        from = at + 4;
        if !(after.starts_with("https://") || after.starts_with("http://") || after.starts_with(STEAM)) {
            continue;
        }
        let before = &text[..at];
        if let Some(label) = before.strip_suffix("](").or_else(|| before.strip_suffix("](<")) {
            let (Some(open), Some(close)) = (label.rfind('['), after.find(')')) else { continue };
            let close = at + close + 1;
            if label[..open].ends_with('!') {
                from = close;
                continue;
            }
            return Some((open, close, false));
        }
        if let Some(end) = after.find('>').filter(|_| before.ends_with('<')) {
            return Some((at - 1, at + end + 1, false));
        }
        if !before.chars().next_back().is_none_or(|c| c.is_whitespace() || "*_~(".contains(c)) {
            continue;
        }
        let word = &after[..after.find(|c: char| c.is_whitespace() || c == '<').unwrap_or(after.len())];
        let mut url = word;
        while let Some(last) = url.chars().next_back() {
            // A bracket the address opened is its own: "/wiki/Rust_(film)".
            let trailing = if last == ')' { url.matches(')').count() > url.matches('(').count() } else { ".,!?;:*_~|'\"".contains(last) };
            if !trailing {
                break;
            }
            url = &url[..url.len() - last.len_utf8()];
        }
        return Some((at, at + url.len(), true));
    }
}

// `f` applied to the text outside code: a run of backticks opens a span or block that the next run of the
// same length closes, as in markdown; a run never closed is plain text.
pub(crate) fn outside_code(text: &str, mut f: impl FnMut(&str) -> String) -> String {
    let mut out = String::with_capacity(text.len());
    let mut plain = 0;
    for code in code_spans(text) {
        out.push_str(&f(&text[plain..code.start]));
        out.push_str(&text[code.clone()]);
        plain = code.end;
    }
    out.push_str(&f(&text[plain..]));
    out
}

pub(super) fn code_spans(text: &str) -> Vec<std::ops::Range<usize>> {
    let (mut spans, mut at) = (Vec::new(), 0);
    while let Some(open) = text[at..].find('`').map(|i| at + i) {
        let len = backtick_run(&text[open..]);
        at = match closing_run(text, open + len, len) {
            Some(end) => {
                spans.push(open..end);
                end
            }
            None => open + len,
        };
    }
    spans
}

// `text` split at each `||` outside code, where it is an operator and not a spoiler.
pub(super) fn spoiler_parts(text: &str) -> Vec<&str> {
    let code = code_spans(text);
    let (mut parts, mut from, mut at) = (Vec::new(), 0, 0);
    while let Some(mark) = text[at..].find("||").map(|i| at + i) {
        if let Some(span) = code.iter().find(|span| span.contains(&mark)) {
            at = span.end;
            continue;
        }
        parts.push(&text[from..mark]);
        (from, at) = (mark + 2, mark + 2);
    }
    parts.push(&text[from..]);
    parts
}

pub(super) fn backtick_run(text: &str) -> usize {
    text.bytes().take_while(|&b| b == b'`').count()
}

// Where the next run of exactly `len` backticks at or after `from` ends.
pub(super) fn closing_run(text: &str, mut from: usize, len: usize) -> Option<usize> {
    while let Some(open) = text[from..].find('`').map(|i| from + i) {
        let run = backtick_run(&text[open..]);
        if run == len {
            return Some(open + run);
        }
        from = open + run;
    }
    None
}

// Where the secret numbered `n` of the text under `id` points: `shut` until it's clicked, then `open`. The same
// `id#n` marks it revealed.
fn spoiler_url(id: &str, n: usize, ctx: &RowContext) -> (String, bool) {
    let key = format!("{}~{n}", spoiler_id(id));
    let open = ctx.spoilers_revealed(&key);
    (format!("{}{key}", if open { pills::SPOILER_OPEN } else { pills::SPOILER_SHUT }), open)
}

// Each closed `||secret||` as a link `pills.rs` draws as a veil as wide as the words under it, one per line of the
// secret. Open, a secret that holds links, breaks or code draws as itself, for a link can't hold those.
pub(super) fn hide_spoilers(text: &str, url: &mut dyn FnMut(usize) -> (String, bool)) -> String {
    let parts = spoiler_parts(text);
    // An odd number of `||` leaves the last one unmatched: it stays literal text.
    let paired = if parts.len().is_multiple_of(2) { parts.len() - 1 } else { parts.len() };
    let mut out = String::with_capacity(text.len());
    for (i, part) in parts.iter().enumerate() {
        if i % 2 == 0 || i >= paired {
            if i >= paired && i > 0 {
                out.push_str("||");
            }
            out.push_str(part);
            continue;
        }
        let (url, open) = url(i / 2);
        let simple = !part.trim().is_empty() && !part.contains(['\n', '[', ']', '<']);
        if open {
            out.push_str(&if simple { format!("[{part}]({url})") } else { (*part).to_owned() });
            continue;
        }
        let words = unmarked(part);
        for (n, line) in words.split('\n').enumerate() {
            if n > 0 {
                out.push('\n');
            }
            if !line.trim().is_empty() || words.trim().is_empty() {
                out.push_str(&format!("[{}]({url})", if line.trim().is_empty() { "\u{a0}\u{a0}".to_owned() } else { wire::escape(line.trim()) }));
            }
        }
    }
    out
}

// A user's server tag (Discord's guild tag): its badge and text, as it follows their name.
pub(crate) fn guild_tag(tag: &crate::discord::GuildTag) -> ui::Badge {
    // Discord's chip: 16px tall, 4px in, its 14px badge 2px before 12px semibold text in the default ink.
    ui::Badge::empty().variant(ui::BadgeVariant::Secondary).h(px(TAG_HEIGHT)).px_1().gap_0p5().text_size(ui::TEXT_XS).font_weight(gpui_kit::FontWeight::SEMIBOLD).children(tag.badge.clone().map(|b| img(b).size_3p5())).child(tag.text.clone())
}

// A display name in its Discord style's colours, one run per character, each colour stepped in lightness
// until it reads on `ground` as Discord's client does (3:1, 2.5:1 for the multi-colour fills). GAP: gpui
// text has no gradient fill, stroke or glow, so gradients and prisms step per character and neon, toon
// and pop draw in their main colour; the style's font isn't drawn yet.
pub(crate) fn name_runs(name: &str, style: &NameStyle, ground: Hsla) -> Vec<(std::ops::Range<usize>, HighlightStyle)> {
    let colors = match style.colors.is_empty() {
        true => default_name_colors(style.effect),
        false => style.colors.as_slice(),
    };
    let ratio = if matches!(style.effect, NameEffect::Gradient | NameEffect::Glow | NameEffect::Prism) { 2.5 } else { 3. };
    let inks: Vec<Hsla> = colors.iter().map(|c| readable_on(palette::data_color(*c), ground, ratio)).collect();
    if inks.is_empty() {
        return Vec::new();
    }
    let count = name.chars().count().max(1) as f32;
    let mut letter = 0;
    name.char_indices()
        .enumerate()
        .map(|(i, (at, ch))| {
            let along = (i as f32 + 0.5) / count;
            let ink = match style.effect {
                NameEffect::Gummy => inks[letter % inks.len()],
                // Stops spread over 10%..90%, as Discord lays them.
                NameEffect::Gradient | NameEffect::Glow => along_stops(&inks, ((along - 0.1) / 0.8).clamp(0., 1.)),
                // One cycle through every colour and back to the first.
                NameEffect::Prism => along_stops(&[inks.as_slice(), &inks[..1]].concat(), along),
                NameEffect::Solid | NameEffect::Neon | NameEffect::Toon | NameEffect::Pop => inks[0],
            };
            letter += usize::from(!ch.is_whitespace());
            (at..at + ch.len_utf8(), HighlightStyle { color: Some(ink), ..Default::default() })
        })
        .collect()
}

// A style sent without colours draws its effect's defaults (Discord's web client, 2026-11-19); solid's is
// the theme's own text colour.
pub(super) fn default_name_colors(effect: NameEffect) -> &'static [u32] {
    match effect {
        NameEffect::Solid => &[],
        NameEffect::Gradient | NameEffect::Glow => &[0x2AAEA6, 0xFFC490],
        NameEffect::Gummy => &[0xE9A9D5, 0xA9DDF0, 0xB9A7EE, 0xB9EACB],
        NameEffect::Prism => &[0xFE9242, 0x35EC7E, 0xFFE047, 0xFF4CD2, 0x5865F2],
        NameEffect::Toon => &[0xF42098],
        NameEffect::Neon => &[0x691DED],
        NameEffect::Pop => &[0x0FCF86],
    }
}

// The colour at `t` (0..1) along evenly spaced stops.
pub(super) fn along_stops(stops: &[Hsla], t: f32) -> Hsla {
    let span = t * (stops.len() - 1) as f32;
    let from = (span.floor() as usize).min(stops.len() - 1);
    ui::mix(stops[from], stops[(from + 1).min(stops.len() - 1)], span - from as f32)
}

// Discord's clamp: 0.05 lighter (on a dark ground) or darker per step, at most ten steps.
pub(super) fn readable_on(mut ink: Hsla, ground: Hsla, ratio: f32) -> Hsla {
    let lighten = palette::luminance(ground) <= 0.5;
    for _ in 0..10 {
        if palette::contrast(ink, ground) >= ratio || (lighten && ink.l >= 0.95) || (!lighten && ink.l <= 0.05) {
            break;
        }
        ink.l += if lighten { 0.05 } else { -0.05 };
    }
    ink
}
