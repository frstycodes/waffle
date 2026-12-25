// `ansi` code blocks: the colour codes inside them come out of the text and back on as ink, as a terminal shows them.
use std::{ops::Range, sync::Arc};

use gpui_kit::{
    AnyElement, App, FontWeight, HighlightStyle, Hsla, IntoElement, SharedString, UnderlineStyle,
    base::text::{CodeBlock, TextView},
};

use super::{RowContext, attachments::code_lang};
use crate::{palette, ui};

const OPEN: &str = "```ansi\n";
const CLOSE: &str = "```";

type Highlighter = Arc<dyn Fn(&CodeBlock) -> Vec<(Range<usize>, HighlightStyle)> + Send + Sync>;

// The inks of one text's ansi blocks, in the light theme and the dark one. Kept with the text, since a code block
// colours itself again whenever its highlighter is a new one.
pub(super) struct Inks([Highlighter; 2]);

impl Inks {
    fn of(&self, dark: bool) -> Highlighter {
        self.0[usize::from(dark)].clone()
    }
}

// The kit's own text view takes its colours from a language; the one under it takes ours.
pub(super) fn block(id: SharedString, text: SharedString, inks: &Inks, ctx: &RowContext, cx: &App) -> AnyElement {
    let (target, copied) = (ctx.this(), ctx.copied.clone());
    TextView::markdown(id, text)
        .shared_code_block_highlighter(inks.of(palette::is_dark(cx)))
        .code_block_actions(move |block, _, cx| code_lang::code_actions(block.lang(), block.code().to_string(), copied.as_deref() == Some(block.code().as_ref()), target.clone(), cx))
        .into_any_element()
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Look {
    // 0 to 7, black to white, and whether it's the bright one.
    ink: Option<(u8, bool)>,
    ground: Option<u8>,
    bold: bool,
    underline: bool,
}

impl Look {
    fn apply(&mut self, codes: &str) {
        let mut codes = codes.split(';').map(|c| c.parse::<u8>().unwrap_or(0));
        while let Some(code) = codes.next() {
            match code {
                0 => *self = Look::default(),
                1 => self.bold = true,
                4 => self.underline = true,
                22 => self.bold = false,
                24 => self.underline = false,
                30..=37 => self.ink = Some((code - 30, false)),
                90..=97 => self.ink = Some((code - 90, true)),
                39 => self.ink = None,
                40..=47 => self.ground = Some(code - 40),
                100..=107 => self.ground = Some(code - 100),
                49 => self.ground = None,
                // A colour by number or by its parts, which Discord doesn't draw: its numbers aren't codes of their own.
                38 | 48 => match codes.next() {
                    Some(5) => _ = codes.next(),
                    Some(2) => _ = codes.nth(2),
                    _ => {}
                },
                _ => {}
            }
        }
    }

    fn style(self, dark: bool) -> HighlightStyle {
        HighlightStyle {
            color: self.ink.map(|(n, bright)| ink(n, bright, dark)),
            background_color: self.ground.map(|n| ground(n, dark)),
            font_weight: self.bold.then_some(FontWeight::BOLD),
            underline: self.underline.then(|| UnderlineStyle { thickness: ui::HAIRLINE, ..Default::default() }),
            ..Default::default()
        }
    }
}

// The hue of each colour between black and white.
const HUES: [f32; 6] = [25., 150., 85., 255., 330., 200.];

// Every ink reads on the code block's own ground, "black" on dark and "white" on light included.
fn ink(n: u8, bright: bool, dark: bool) -> Hsla {
    let lift = if bright { 0.08 } else { 0. };
    match (n, dark) {
        (0, true) => palette::oklch(0.58 + lift, 0., 0.),
        (0, false) => palette::oklch(0.2 + lift * 3., 0., 0.),
        (7, true) => palette::oklch(0.9 + lift, 0., 0.),
        (7, false) => palette::oklch(0.5 - lift, 0., 0.),
        (_, true) => palette::oklch(0.74 + lift, 0.14, HUES[usize::from(n - 1)]),
        (_, false) => palette::oklch(0.5 - lift, 0.14, HUES[usize::from(n - 1)]),
    }
}

fn ground(n: u8, dark: bool) -> Hsla {
    let (l, c) = if dark { (0.36, 0.07) } else { (0.88, 0.07) };
    match n {
        0 => palette::oklch(if dark { 0.12 } else { 0.78 }, 0., 0.),
        7 => palette::oklch(if dark { 0.45 } else { 0.94 }, 0., 0.),
        _ => palette::oklch(l, c, HUES[usize::from(n - 1)]),
    }
}

type Painted = (String, Vec<(Range<usize>, Look)>);

// A block's text without its codes, and how each stretch of it looked.
fn paint(code: &str) -> Painted {
    let (mut text, mut looks, mut look) = (String::with_capacity(code.len()), Vec::new(), Look::default());
    let mut push = |text: &mut String, piece: &str, look: Look| {
        let start = text.len();
        text.push_str(piece);
        if look != Look::default() && !piece.is_empty() {
            looks.push((start..text.len(), look));
        }
    };
    let mut rest = code;
    while let Some(at) = rest.find("\u{1b}[") {
        let after = &rest[at + 2..];
        let len = after.find(|c: char| !(c.is_ascii_digit() || c == ';')).unwrap_or(after.len());
        push(&mut text, &rest[..at], look);
        // Only colours are kept; a code that moves a cursor just goes.
        match after[len..].chars().next() {
            Some(end) if end.is_ascii_alphabetic() => {
                if end == 'm' {
                    look.apply(&after[..len]);
                }
                rest = &after[len + 1..];
            }
            _ => rest = &after[len..],
        }
    }
    push(&mut text, rest, look);
    (text, looks)
}

// `text` cut so each ansi block that carries codes stands alone, its codes taken out.
pub(super) fn split(text: &str) -> Vec<(String, Option<Inks>)> {
    let mut out: Vec<(String, Option<Inks>)> = Vec::new();
    let mut plain = String::new();
    let mut rest = text;
    while let Some(open) = rest.find(OPEN) {
        let body = &rest[open + OPEN.len()..];
        let Some(close) = body.find(CLOSE) else { break };
        let (code, end) = (&body[..close], open + OPEN.len() + close + CLOSE.len());
        if !code.contains("\u{1b}[") {
            plain.push_str(&rest[..end]);
        } else {
            plain.push_str(&rest[..open]);
            if !plain.trim().is_empty() {
                out.push((std::mem::take(&mut plain), None));
            }
            plain.clear();
            let (clean, looks) = paint(code);
            out.push((format!("{OPEN}{clean}{CLOSE}"), Some(inks(looks))));
        }
        rest = &rest[end..];
    }
    plain.push_str(rest);
    if out.is_empty() || !plain.trim().is_empty() {
        out.push((plain, None));
    }
    out
}

fn inks(looks: Vec<(Range<usize>, Look)>) -> Inks {
    let looks = Arc::new(looks);
    let themed = |dark: bool| -> Highlighter {
        let looks = looks.clone();
        // The view drops the line break before the closing fence, so a run may reach one past its end.
        Arc::new(move |block| {
            let len = block.code().len();
            looks.iter().filter(|(range, _)| range.start < len).map(|(range, look)| (range.start..range.end.min(len), look.style(dark))).collect()
        })
    };
    Inks([themed(false), themed(true)])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_leave_the_text_and_colour_it() {
        let (text, looks) = paint("a\u{1b}[1;31mred\u{1b}[0m b\u{1b}[2K\u{1b}[44mc");
        assert_eq!(text, "ared bc");
        assert_eq!(looks, [(1..4, Look { ink: Some((1, false)), bold: true, ..Default::default() }), (6..7, Look { ground: Some(4), ..Default::default() })]);
    }

    #[test]
    fn a_numbered_colour_isnt_read_as_other_codes() {
        let (text, looks) = paint("\u{1b}[38;5;1mplain\u{1b}[48;2;1;4;7m too\u{1b}[93m!");
        assert_eq!(text, "plain too!");
        assert_eq!(looks, [(9..10, Look { ink: Some((3, true)), ..Default::default() })]);
    }

    #[test]
    fn each_coloured_block_stands_alone() {
        let parts = split("before\n```ansi\n\u{1b}[32mok\u{1b}[0m\n```\nafter");
        assert_eq!(parts.iter().map(|(t, inks)| (t.as_str(), inks.is_some())).collect::<Vec<_>>(), [("before\n", false), ("```ansi\nok\n```", true), ("\nafter", false)]);
        let whole = "```ansi\nno codes\n```";
        assert_eq!(split(whole).len(), 1);
        assert_eq!(split(whole)[0].0, whole);
        assert_eq!(split("```ansi\n\u{1b}[1mopen").len(), 1, "a block nobody closed");
    }
}
