// Text attachments (.txt, .md, .log, code, and the message.txt Discord makes of a long message) read in
// place. A card fetches its file when it first renders, which the chat list does only for rows in view.
use std::{
    collections::{HashMap, HashSet},
    sync::OnceLock,
};

use gpui_kit::{
    AnyElement, App, Context, Div, FontWeight, MouseButton, Overflow, SharedString, Stateful, StyleRefinement, WeakEntity, Window,
    component::{input::{InputEvent, InputState}, text::TextViewStyle},
    div, prelude::*, px, relative,
};

use crate::{
    Waffle,
    discord::{File, runtime},
    icons::Glyph,
    palette::{self, Level},
    part::Column,
    ui::{self, OnPress as _, RADIUS_LG, RADIUS_MD, Squircle},
};

// What a preview reads of the file; the footer says so when the file is longer.
const PREVIEW_BYTES: usize = 100 << 10;
// Copy contents fetches at most this much: past it the clipboard gets the start and a toast says so.
const COPY_BYTES: usize = 16 << 20;
// Collapsed clips here under a fade and never scrolls; expanded scrolls inside the taller cap.
const COLLAPSED: f32 = 200.;
// Lines that show whole in COLLAPSED.
const COLLAPSED_LINES: usize = 7;
const EXPANDED: f32 = 560.;
const FADE: f32 = 88.;
// How long a file whose fetch failed stays a plain card before it's tried again.
const RETRY: std::time::Duration = std::time::Duration::from_secs(30);
// The widest an inline card gets.
const INLINE_MAX: f32 = 640.;

#[derive(Clone)]
pub enum TextFile {
    Loading,
    Ready { text: SharedString, truncated: bool },
    // Binary, not UTF-8, or the fetch failed: it shows as a plain file card.
    Unreadable,
}

#[derive(Default)]
pub struct TextFiles {
    pub files: HashMap<String, TextFile>,
    pub expanded: HashSet<String>,
    // The file open full size over the window.
    pub viewer: Option<File>,
    // Files whose ⋯ turned Wrap Text off, and markdown files switched to Raw.
    pub unwrapped: HashSet<String>,
    pub raw: HashSet<String>,
    // The language picked for a file, where its name's isn't right: a fence tag, "" for plain text.
    // lint-allow(unbounded-growth): one entry per file whose language the user changed by hand
    pub languages: HashMap<String, &'static str>,
}

// How one file's text is drawn: expanded inline, and its ⋯ menu's choices.
#[derive(Clone, Copy, Default)]
pub struct FileView {
    pub expanded: bool,
    pub nowrap: bool,
    pub markdown: bool,
    // The fence tag it's highlighted as.
    pub language: &'static str,
}

impl TextFiles {
    // A markdown file reads rendered until its Raw tab (or ⋯) says otherwise.
    pub fn view(&self, file: &File) -> FileView {
        let url = &file.url;
        FileView { expanded: self.expanded.contains(url), nowrap: self.unwrapped.contains(url), markdown: is_markdown(&file.name) && !self.raw.contains(url), language: self.languages.get(url).copied().unwrap_or_else(|| language_of(&file.name)) }
    }
}

// The highlighter's tag for a file's extension, "" for one it doesn't know.
fn language_of(name: &str) -> &'static str {
    let ext = name.rsplit_once('.').map(|(_, ext)| ext.to_ascii_lowercase()).unwrap_or_default();
    crate::chat::code_lang::tag_for(&ext).unwrap_or_default()
}

// Rendering, and its Rendered/Raw tabs, are for markdown files only.
fn is_markdown(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".md") || lower.ends_with(".markdown")
}

pub fn is_text_name(name: &str) -> bool {
    let Some((_, ext)) = name.rsplit_once('.') else { return false };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "txt" | "md" | "markdown" | "log" | "csv" | "tsv" | "json" | "jsonc" | "yaml" | "yml" | "toml" | "ini" | "cfg" | "conf" | "env" | "xml" | "html" | "htm" | "css" | "scss"
            | "js" | "mjs" | "cjs" | "jsx" | "ts" | "tsx" | "rs" | "py" | "rb" | "go" | "java" | "kt" | "kts" | "swift" | "c" | "h" | "cc" | "cpp" | "hpp" | "cs" | "php"
            | "lua" | "sh" | "bash" | "zsh" | "fish" | "ps1" | "bat" | "sql" | "diff" | "patch" | "gradle" | "vue" | "svelte" | "dart" | "zig" | "nix" | "ex" | "exs"
            | "hs" | "ml" | "r" | "pl" | "tex" | "srt" | "vtt"
    )
}

// None for anything that isn't UTF-8 text. `truncated` bytes stop at a cap, which can cut the last character in half.
pub fn decode(bytes: &[u8], truncated: bool) -> Option<String> {
    if bytes.contains(&0) {
        return None;
    }
    let text = match std::str::from_utf8(bytes) {
        Ok(text) => text,
        Err(e) if truncated && e.error_len().is_none() => std::str::from_utf8(&bytes[..e.valid_up_to()]).ok()?,
        Err(_) => return None,
    };
    Some(text.trim_start_matches('\u{feff}').replace("\r\n", "\n"))
}

// The first `cap` bytes of the file, and whether there was more.
async fn fetch(url: String, cap: usize) -> Result<(Vec<u8>, bool), String> {
    static HTTP: OnceLock<reqwest::Client> = OnceLock::new();
    let mut res = HTTP.get_or_init(reqwest::Client::new).get(&url).send().await.and_then(|r| r.error_for_status()).map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    while let Some(chunk) = res.chunk().await.map_err(|e| e.to_string())? {
        bytes.extend_from_slice(&chunk);
        if bytes.len() > cap {
            bytes.truncate(cap);
            return Ok((bytes, true));
        }
    }
    Ok((bytes, false))
}

// The file as one fenced code block, so TextView gives it the mono face, wrapping, selection and its own
// scroll. The fence is longer than any run of backticks inside, so nothing in the file can close it.
fn fenced(text: &str, language: &str) -> String {
    let longest = text.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let fence = "`".repeat(longest.max(2) + 1);
    format!("{fence}{language}\n{}\n{fence}", text.trim_end_matches('\n'))
}

impl Waffle {
    pub(crate) fn load_text_file(&mut self, url: String, cx: &mut Context<Self>) {
        if self.text_files.borrow().files.contains_key(&url) {
            return;
        }
        self.text_files.borrow_mut().files.insert(url.clone(), TextFile::Loading);
        let task = runtime().spawn(fetch(url.clone(), PREVIEW_BYTES));
        cx.spawn(async move |this, cx| {
            let fetched = task.await.ok().and_then(Result::ok);
            let failed = fetched.is_none();
            let text = fetched.and_then(|(bytes, truncated)| Some((decode(&bytes, truncated)?, truncated)));
            let state = text.map_or(TextFile::Unreadable, |(text, truncated)| TextFile::Ready { text: text.into(), truncated });
            this.update(cx, |this, cx| this.set_text_file(&url, Some(state), cx)).ok();
            if failed {
                // The connection's fault, not the file's: a card still on screen after a while asks again.
                cx.background_executor().timer(RETRY).await;
                this.update(cx, |this, cx| this.set_text_file(&url, None, cx)).ok();
            }
        })
        // lint-allow(detached-task): ends when the fetch finishes (after one RETRY wait if it failed), or at once if the app is gone
        .detach();
    }

    fn set_text_file(&mut self, url: &str, state: Option<TextFile>, cx: &mut Context<Self>) {
        {
            let files = &mut self.text_files.borrow_mut().files;
            match state {
                Some(state) => files.insert(url.to_owned(), state),
                None => files.remove(url),
            };
        }
        // The card is drawn in the feed and in the panel's search hits.
        self.redraw(Column::Main, cx);
        self.redraw(Column::Panel, cx);
    }

    // The whole file, fetched again when the preview stopped short.
    // GAP: no progress shown while a long file downloads for copying.
    fn copy_text_file(&mut self, url: String, cx: &mut Context<Self>) {
        let whole = match self.text_files.borrow().files.get(&url) {
            Some(TextFile::Ready { text, truncated: false }) => Some(text.to_string()),
            _ => None,
        };
        if let Some(text) = whole {
            return self.copy_code(text, url, cx);
        }
        let task = runtime().spawn(fetch(url.clone(), COPY_BYTES));
        cx.spawn(async move |this, cx| {
            let fetched = task.await.ok().and_then(Result::ok).and_then(|(bytes, truncated)| Some((decode(&bytes, truncated)?, truncated)));
            this.update(cx, |this, cx| {
                let Some((text, truncated)) = fetched else {
                    return this.show_toast("Couldn't copy the file. Check your connection and try again.", cx);
                };
                if truncated {
                    this.show_toast("Copied the first 16 MB. Download the file for the rest.", cx);
                }
                this.copy_code(text, url, cx);
            })
            .ok();
        })
        // lint-allow(detached-task): ends when the fetch finishes, or at once if the app is gone
        .detach();
    }

    // The preview over the whole window at its full height; Esc or a click outside closes it.
    pub(crate) fn text_viewer_overlay(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let file = self.text_files.borrow().viewer.clone()?;
        let TextFile::Ready { text, truncated } = self.text_files.borrow().files.get(&file.url)?.clone() else { return None };
        let viewport = window.viewport_size();
        let width = (f32::from(viewport.width) - 160.).clamp(320., 960.);
        let max_h = f32::from(viewport.height) - 208.;
        let copied = self.copied.as_deref() == Some(file.url.as_str());
        let view = self.text_files.borrow().view(&file);
        let card = card(Card { id: "text-viewer".into(), file: &file, text: Some((&text, truncated)), max_h: Some(max_h), expanded: None, copied, full: true, view, this: cx.weak_entity() }, cx)
            .w(px(width))
            .shadow(ui::shadow_pop(cx))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        // The card keeps the 8px of room above it that inline cards have.
        Some(ui::Dialog::modal(crate::overlays::backdrop("text-viewer-backdrop", cx), ui::Dialog::bare("text-viewer-dialog", div().pt_2().child(card)), cx))
    }
}

pub fn inline(id: String, file: &File, state: Option<&TextFile>, view: FileView, copied: bool, this: WeakEntity<Waffle>, cx: &App) -> AnyElement {
    let text = match state {
        Some(TextFile::Ready { text, truncated }) => Some((text, *truncated)),
        _ => None,
    };
    // Roughly what fits in the collapsed height; anything shorter has nothing to expand.
    let long = text.is_some_and(|(t, _)| t.lines().count() > COLLAPSED_LINES || t.len() > 600);
    let card = card(Card { id: id.into(), file, text, max_h: long.then_some(if view.expanded { EXPANDED } else { COLLAPSED }), expanded: long.then_some(view.expanded), copied, full: false, view, this }, cx);
    div().pt_2().child(card).into_any_element()
}

struct Card<'a> {
    id: SharedString,
    file: &'a File,
    // None while loading.
    text: Option<(&'a SharedString, bool)>,
    // None: short enough to show whole.
    max_h: Option<f32>,
    // Some(open) when the card can expand: inline, and long enough to need it.
    expanded: Option<bool>,
    copied: bool,
    full: bool,
    view: FileView,
    this: WeakEntity<Waffle>,
}

// The file's text over one hairline and a footer: expand, name, size, then Copy contents, Open full size, Download.
fn card(card: Card, cx: &App) -> Stateful<Div> {
    let Card { id, file, text, max_h, expanded, copied, full, view, this } = card;
    let line = palette::line(cx);
    // Two tones: the frame and footer in the file card's tone, the text in an inset well of its own.
    let (frame, well) = (palette::surface(Level::Sidebar, cx), palette::surface(Level::Raised, cx));
    let clipped = expanded == Some(false);
    let body = match text {
        Some((text, _)) => {
            let mut block = StyleRefinement::default().p_3().pl_3p5().border_0().bg(gpui_kit::transparent_black()).text_size(ui::TEXT_SM).line_height(relative(1.5)).text_color(palette::text(cx));
            if let Some(max_h) = max_h {
                block = block.max_h(px(max_h));
                // TextView scrolls the block inside its own height only when asked this way, and keeps the wheel from the chat.
                block.overflow.y = Some(if clipped { Overflow::Hidden } else { Overflow::Scroll });
            }
            if view.nowrap {
                block = block.whitespace_nowrap();
                block.overflow.x = Some(Overflow::Scroll);
            }
            let text_view = |source: String, style: TextViewStyle| crate::link_preview::markdown(SharedString::from(format!("{id}-text")), source).selectable(true).style(style);
            let content = if view.markdown {
                // Rendered markdown scrolls (or clips) in a box of its own; its code blocks keep the view's own look.
                let page = div().id(SharedString::from(format!("{id}-page"))).p_3().pl_3p5().text_size(ui::TEXT_SM).text_color(palette::text(cx)).when_some(max_h, |d, max_h| d.max_h(px(max_h)).when(clipped, |d| d.overflow_hidden()).when(!clipped, |d| d.overflow_y_scroll().scroll_fade(ui::SCROLL_FADE)));
                page.child(text_view(text.to_string(), TextViewStyle::default())).into_any_element()
            } else {
                text_view(fenced(text, view.language), TextViewStyle::default().code_block(block)).into_any_element()
            };
            div().relative().size_full().child(content).when(clipped, |d| d.child(ui::edge_fade(false, FADE, well, 0.).squircle(RADIUS_MD))).into_any_element()
        }
        None => div().h_16().into_any_element(),
    };
    // Inset 6px inside the frame's 20px corner, so 14px keeps the corners concentric.
    let body = div().px_1p5().pt_1p5().when(full, |d| d.on_mouse_down(MouseButton::Right, crate::message_menu::open_selection_menu)).child(div().squircle(RADIUS_MD).overflow_hidden().bg(well).child(body));
    let lines = text.map_or(0, |(text, _)| text.lines().count());
    let size = match text {
        Some((text, true)) => format!("{} ({} left)", crate::chat::format_size(file.size), crate::chat::format_size(file.size.saturating_sub(text.len() as u64))),
        _ if clipped && lines > COLLAPSED_LINES => format!("{} ({} lines left)", crate::chat::format_size(file.size), lines - COLLAPSED_LINES),
        _ => crate::chat::format_size(file.size),
    };
    let (open, menu_file, copy_url, viewer_file) = (file.url.clone(), file.clone(), file.url.clone(), file.clone());
    let (expand_this, copy_this, open_this, menu_this, tabs_this, close_this) = (this.clone(), this.clone(), this.clone(), this.clone(), this.clone(), this);
    let button = |name: &str, glyph: Glyph, tip: &str| ui::Button::new(SharedString::from(format!("{id}-{name}"))).variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::IconXs).icon(glyph).tooltip_text(tip.to_owned());
    ui::col()
        .id(id.clone())
        .w_full()
        .when(!full, |d| d.max_w(px(INLINE_MAX)))
        .squircle(RADIUS_LG)
        .overflow_hidden()
        .bg(frame)
        .border_1()
        .border_color(line)
        .child(body)
        .child(
            ui::row()
                .gap_2()
                .px_2()
                .py_1p5()
                .children(expanded.map(|open| {
                    let url = file.url.clone();
                    button("expand", if open { Glyph::ChevronUp } else { Glyph::ChevronDown }, &if open { "Collapse".to_owned() } else { format!("Expand ({lines} lines)") }).on_click(move |_, _, cx| { cx.stop_propagation();
                        expand_this
                            .update(cx, |this, cx| {
                                let mut files = this.text_files.borrow_mut();
                                if !files.expanded.remove(&url) {
                                    files.expanded.insert(url.clone());
                                }
                                drop(files);
                                cx.notify();
                            })
                            .ok();
                    })
                }))
                .child(
                    ui::line(file.name.clone())
                        .id(SharedString::from(format!("{id}-name")))
                        .cursor_pointer()
                        .text_size(ui::TEXT_SM)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(palette::strong(cx))
                        .hover(|s| s.underline())
                        .on_mouse_down(MouseButton::Right, crate::message_menu::point_at_file(file.clone()))
                        .on_click(move |_, _, cx| { cx.stop_propagation(); cx.open_url(&open) }),
                )
                .child(ui::line(size).flex_1().text_size(ui::TEXT_XS).text_color(palette::faint(cx)))
                .when(is_markdown(&file.name) && text.is_some(), |d| {
                    let (this, url) = (tabs_this, file.url.clone());
                    d.child(ui::Tabs::new(SharedString::from(format!("{id}-view"))).labels(&["Rendered", "Raw"]).value(usize::from(!view.markdown)).on_value_change(move |i, _, cx| {
                        this.update(cx, |this, cx| set_raw(this, &url, i == 1, cx)).ok();
                    }))
                })
                .when(text.is_some(), |d| {
                    d.child(
                        button("copy", if copied { Glyph::Checkmark } else { Glyph::Copy }, if copied { "Copied" } else { "Copy contents" })
                            .when(copied, |b| b.text_color(palette::positive_ink(cx)))
                            .on_click(move |_, _, cx| { cx.stop_propagation();
                                copy_this.update(cx, |this, cx| this.copy_text_file(copy_url.clone(), cx)).ok();
                            }),
                    )
                })
                .when(!full && text.is_some(), |d| {
                    d.child(button("open", Glyph::Fullscreen, "View whole file").on_click(move |_, _, cx| { cx.stop_propagation();
                        open_this
                            .update(cx, |this, cx| {
                                this.text_files.borrow_mut().viewer = Some(viewer_file.clone());
                                cx.notify();
                            })
                            .ok();
                    }))
                })
                .child(button("more", Glyph::More, "More").on_press(move |event, _, cx| { cx.stop_propagation();
                    let at = event.position();
                    menu_this.update(cx, |this, cx| this.open_menu(at, text_file_menu(&menu_file, view), cx)).ok();
                }))
                .when(full, |d| {
                    d.child(button("close", Glyph::X, "Close").on_click(move |_, _, cx| { cx.stop_propagation();
                        close_this
                            .update(cx, |this, cx| {
                                this.text_files.borrow_mut().viewer = None;
                                cx.notify();
                            })
                            .ok();
                    }))
                }),
        )
}

// Discord's text preview ⋯: Download, Wrap Text, and Render Markdown for a markdown file.
fn text_file_menu(file: &File, view: FileView) -> Vec<crate::menu::Entry> {
    use crate::menu::item;
    let (url, name) = (file.url.clone(), file.name.clone());
    let mut out = vec![item("Download", move |this, _, cx| {
        let name = name.clone();
        this.save_download(url.clone(), move |_| name.clone(), cx);
    })
    .icon(Glyph::Download)
    .entry()];
    let url = file.url.clone();
    out.push(item("Wrap Text", move |this, _, cx| toggle_view(this, &url, |f| &mut f.unwrapped, cx)).checked(!view.nowrap).entry());
    if !view.markdown {
        let url = file.url.clone();
        out.push(item("Change language", move |this, window, cx| open_languages(this, url.clone(), view.language, window.mouse_position(), window, cx)).entry());
    }
    if is_markdown(&file.name) {
        let url = file.url.clone();
        out.push(item("Render Markdown", move |this, _, cx| set_raw(this, &url, view.markdown, cx)).checked(view.markdown).entry());
    }
    out
}

// What the preview is highlighted as, under a field that narrows the list.
pub(crate) fn open_languages(this: &mut Waffle, url: String, current: &'static str, at: gpui_kit::Point<gpui_kit::Pixels>, window: &mut Window, cx: &mut Context<Waffle>) {
    let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search"));
    cx.subscribe(&search, |_, _, event: &InputEvent, cx| {
        if matches!(event, InputEvent::Change) {
            cx.notify(); // lint-allow(waffle-notify): the open menu is drawn by the root's overlays, over every column
        }
    })
    .detach(); // lint-allow(detached-task): the subscription ends when the menu drops its field
    this.open_live_menu(at, move |_, cx| {
        let mut entries = language_menu(&url, current, search.read(cx).value().trim());
        if entries.is_empty() {
            entries.push(crate::menu::item("No results found", |_, _, _| {}).disabled().entry());
        }
        entries.insert(0, crate::menu::Entry::Search(search.clone()));
        entries
    }, cx);
}

// Plain text first, then every language the highlighter names, as far as `typed` is in the name or the tag.
fn language_menu(url: &str, current: &str, typed: &str) -> Vec<crate::menu::Entry> {
    matching_languages(typed)
        .map(|(tag, name)| {
            let url = url.to_owned();
            crate::menu::item(name, move |this, _, cx| {
                this.text_files.borrow_mut().languages.insert(url.clone(), tag);
                redraw_files(this, cx);
            })
            .radio(tag == current)
            .entry()
        })
        .collect()
}

fn matching_languages(typed: &str) -> impl Iterator<Item = (&'static str, &'static str)> {
    let typed = typed.to_lowercase();
    std::iter::once(("", "Plain Text")).chain(crate::chat::code_lang::languages()).filter(move |(tag, name)| name.to_lowercase().contains(&typed) || !typed.is_empty() && *tag == typed)
}

fn set_raw(this: &mut Waffle, url: &str, raw: bool, cx: &mut Context<Waffle>) {
    let mut files = this.text_files.borrow_mut();
    if raw {
        files.raw.insert(url.to_owned());
    } else {
        files.raw.remove(url);
    }
    drop(files);
    redraw_files(this, cx);
}

fn toggle_view(this: &mut Waffle, url: &str, set: impl Fn(&mut TextFiles) -> &mut HashSet<String>, cx: &mut Context<Waffle>) {
    let mut files = this.text_files.borrow_mut();
    let set = set(&mut files);
    if !set.remove(url) {
        set.insert(url.to_owned());
    }
    drop(files);
    redraw_files(this, cx);
}

// The card is drawn in the feed and in the overlay over the window.
fn redraw_files(this: &mut Waffle, cx: &mut Context<Waffle>) {
    this.redraw(Column::Main, cx);
    cx.notify(); // lint-allow(waffle-notify): the full-size viewer is drawn by the root, over the columns
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn languages_narrow_as_you_type() {
        assert_eq!(matching_languages("").next(), Some(("", "Plain Text")));
        assert!(matching_languages(" ".trim()).count() > 10);
        assert!(matching_languages("RUST").any(|(_, name)| name == "Rust"));
        assert_eq!(matching_languages("no such language").count(), 0);
    }

    #[test]
    fn text_names() {
        assert!(is_text_name("message.txt"));
        assert!(is_text_name("Main.RS"));
        assert!(!is_text_name("clip.mp4"));
        assert!(!is_text_name("Makefile"), "no extension stays a file card");
    }

    #[test]
    fn decodes_text_and_refuses_binary() {
        assert_eq!(decode(b"\xef\xbb\xbfhi\r\nthere", false).as_deref(), Some("hi\nthere"), "BOM and CRLF dropped");
        assert_eq!(decode(b"PK\x03\x04\x00\x00", false), None, "a NUL means binary");
        assert_eq!(decode(b"caf\xe9", false), None, "Latin-1 isn't UTF-8");
    }

    #[test]
    fn a_cap_through_a_character_keeps_what_came_before() {
        let bytes = "naïve".as_bytes();
        assert_eq!(decode(&bytes[..3], true).as_deref(), Some("na"), "ï cut in half at the cap");
        assert_eq!(decode(&bytes[..3], false), None, "a whole file ending mid-character is broken");
    }

    #[test]
    fn markdown_reads_rendered_until_raw() {
        let file = |name: &str| File { name: name.into(), url: name.into(), ..Default::default() };
        let mut files = TextFiles::default();
        assert!(files.view(&file("notes.md")).markdown);
        assert!(!files.view(&file("a.txt")).markdown, "only markdown files render");
        files.raw.insert("notes.md".into());
        assert!(!files.view(&file("notes.md")).markdown);
    }

    #[test]
    fn a_file_is_highlighted_by_its_name_until_changed() {
        let file = File { name: "main.rs".into(), url: "u".into(), ..Default::default() };
        let mut files = TextFiles::default();
        assert_eq!(files.view(&file).language, "rust");
        assert_eq!(files.view(&File { name: "server.log".into(), ..file.clone() }).language, "");
        files.languages.insert("u".into(), "go");
        assert_eq!(files.view(&file).language, "go");
    }

    #[test]
    fn fence_outlasts_backticks_inside() {
        assert_eq!(fenced("a", "rust"), "```rust\na\n```");
        assert_eq!(fenced("x ```` y", ""), "`````\nx ```` y\n`````");
    }
}
