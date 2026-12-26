//! `/gif` and `/sticker`: what the words after them find, in a strip over the box to send from.
use super::*;
use crate::discord::{Gif, Sticker};

const GIFS_SHOWN: usize = 20;
const STICKERS_SHOWN: usize = 8;
// The pause after a keystroke before GIFs are searched for.
const SEARCH_AFTER: Duration = Duration::from_millis(300);
const STRIP_HEIGHT: f32 = 100.;
// A very wide or very tall GIF is cropped to this many times the strip's height.
const WIDEST: f32 = 2.;
const NARROWEST: f32 = 0.5;
const STICKER_PICTURE: f32 = 84.;
const WAITING_TILES: usize = 4;

#[derive(Default)]
pub(super) struct Finds {
    query: String,
    // None while they load.
    gifs: Option<Result<Vec<Gif>, SharedString>>,
    // Dropped with the search it waits for.
    search: Option<Task<()>>,
    scroll: ScrollHandle,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Gif,
    Sticker,
}

#[derive(Clone)]
enum Found {
    Gif(Gif),
    Sticker(Sticker),
}

impl Found {
    fn width(&self) -> f32 {
        match self {
            Found::Gif(gif) => STRIP_HEIGHT * (gif.width / gif.height.max(1.)).clamp(NARROWEST, WIDEST),
            Found::Sticker(_) => STRIP_HEIGHT,
        }
    }
}

// What `typed` looks for, when it's one of the two and says something.
fn asked(typed: &Typed) -> Option<(Kind, String)> {
    let command = typed.command();
    if command.application_id != crate::builtin_commands::APP {
        return None;
    }
    let kind = match command.name().as_str() {
        "gif" => Kind::Gif,
        "sticker" => Kind::Sticker,
        _ => return None,
    };
    let query = typed.text()[typed.line.args.first()?.inner()].trim();
    (!query.is_empty()).then(|| (kind, query.to_owned()))
}

impl Waffle {
    // The command changed: searches once the words rest.
    pub(super) fn follow_finds(&mut self, cx: &mut Context<Self>) {
        let query = match self.typed_command(cx).as_ref().and_then(asked) {
            Some((Kind::Gif, query)) => query,
            Some((Kind::Sticker, query)) => {
                if std::mem::replace(&mut self.command_picker.finds.query, query).is_empty() {
                    self.want_sticker_packs(cx);
                }
                return;
            }
            None => return self.command_picker.finds = Finds::default(),
        };
        if self.command_picker.finds.query == query {
            return;
        }
        let words = query.clone();
        let search = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SEARCH_AFTER).await;
            let Ok(Some(client)) = this.update(cx, |this, _| this.client.clone()) else { return };
            let found = client.gifs(&words).await;
            this.update(cx, |this, cx| {
                this.command_picker.finds.gifs = Some(found.map_err(Into::into));
                this.redraw_main(cx);
            })
            .ok();
        });
        self.command_picker.finds = Finds { query, search: Some(search), ..Default::default() };
    }

    // None while they load.
    fn finds_named(&self, kind: Kind, query: &str) -> Option<Vec<Found>> {
        match kind {
            Kind::Gif => match self.command_picker.finds.gifs.as_ref()? {
                Ok(gifs) => Some(gifs.iter().take(GIFS_SHOWN).cloned().map(Found::Gif).collect()),
                Err(_) => Some(Vec::new()),
            },
            Kind::Sticker => Some(self.stickers_named(query, STICKERS_SHOWN).into_iter().map(Found::Sticker).collect()),
        }
    }

    // Up and Down along the strip; false when there's none.
    pub(super) fn move_find(&mut self, typed: &Typed, delta: isize, cx: &mut Context<Self>) -> bool {
        let Some((kind, query)) = asked(typed) else { return false };
        let count = self.finds_named(kind, &query).map_or(0, |found| found.len());
        if count == 0 {
            return true;
        }
        let picker = &mut self.command_picker;
        picker.highlighted = (picker.highlighted as isize + delta).rem_euclid(count as isize) as usize;
        picker.finds.scroll.scroll_to_item(picker.highlighted);
        self.redraw_main(cx);
        true
    }

    // Enter: sends the highlighted one. True when the command is one of these, found or not.
    pub(super) fn send_find(&mut self, typed: &Typed, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some((kind, query)) = asked(typed) else { return false };
        let at = self.command_picker.highlighted;
        if let Some(found) = self.finds_named(kind, &query).and_then(|found| found.into_iter().nth(at)) {
            self.send_found(found, window, cx);
        }
        true
    }

    fn send_found(&mut self, found: Found, window: &mut Window, cx: &mut Context<Self>) {
        // It couldn't go now, and the words that found it would be gone.
        if self.composer_guard().is_some() || self.counting_down() {
            return;
        }
        self.empty_command(window, cx);
        match found {
            Found::Gif(gif) => self.send_gif(gif.url, window, cx),
            Found::Sticker(sticker) => self.pick_sticker(sticker, cx),
        }
    }

    /// Shift+Enter in `/gif`: the highlighted one's link goes in the box instead. False when there's none.
    pub(crate) fn put_find_link(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some((kind @ Kind::Gif, query)) = self.typed_command(cx).as_ref().and_then(asked) else { return false };
        let at = self.command_picker.highlighted;
        let Some(Found::Gif(gif)) = self.finds_named(kind, &query).and_then(|found| found.into_iter().nth(at)) else { return false };
        self.empty_command(window, cx);
        self.insert_gif_link(&gif.url, window, cx);
        true
    }

    fn empty_command(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.command_picker.reset();
        self.composer.update(cx, |state, cx| state.set_value("", window, cx));
        self.has_draft = !self.pending_files.is_empty();
    }

    pub(super) fn finds_popup(&self, typed: &Typed, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (kind, query) = asked(typed)?;
        let failed = matches!((kind, &self.command_picker.finds.gifs), (Kind::Gif, Some(Err(_))));
        let body = match self.finds_named(kind, &query) {
            None => ui::row().gap_1p5().p_2().children((0..WAITING_TILES).map(|n| ui::Skeleton::new(SharedString::from(format!("find-wait-{n}"))).radius(ui::RADIUS_MD).flex_1().h(px(STRIP_HEIGHT)))).into_any_element(),
            Some(_) if failed => render::list_note("Something went wrong, try again later", cx).into_any_element(),
            Some(found) if found.is_empty() => render::list_note(if kind == Kind::Gif { "No GIFs match your search." } else { "No stickers match your search" }, cx).into_any_element(),
            Some(found) => self.finds_strip(found, cx),
        };
        let foot = render::popup_foot(cx)
            .child(ui::key_hint(ui::row().items_stretch().gap_1().child(ui::Kbd::glyph(Glyph::ArrowUp)).child(ui::Kbd::glyph(Glyph::ArrowDown)), "Move", cx))
            .child(div().flex_1())
            .when(kind == Kind::Gif, |d| d.child(ui::key_hint(ui::Kbd::new("Shift+Enter"), "Add link", cx)))
            .child(ui::key_hint(ui::Kbd::new("Enter"), "Send", cx));
        Some(render::popup("command-finds", [self.hint_bar(typed, cx).into_any_element(), body, foot.into_any_element()], cx))
    }

    fn finds_strip(&self, found: Vec<Found>, cx: &mut Context<Self>) -> AnyElement {
        let on = self.command_picker.highlighted;
        let motion = self.media_prefs().stickers;
        let cells: Vec<AnyElement> = found
            .into_iter()
            .enumerate()
            .map(|(i, found)| {
                let picture = match &found {
                    Found::Gif(gif) => gpui_kit::img(gif.preview.clone()).size_full().object_fit(gpui_kit::ObjectFit::Cover).squircle(ui::RADIUS_MD).into_any_element(),
                    Found::Sticker(sticker) => crate::stickers::picture(sticker, STICKER_PICTURE, motion.plays(i == on)),
                };
                let edge = if i == on { ui::theme::ring() } else { gpui_kit::transparent_black() };
                ui::pressable(div().id(("find", i)), 0.97)
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .w(px(found.width()))
                    .h(px(STRIP_HEIGHT))
                    .squircle(ui::RADIUS_MD)
                    .overflow_hidden()
                    .border_2()
                    .border_color(edge)
                    .cursor_pointer()
                    .child(picture)
                    .on_click(cx.listener(move |this, _, window, cx| this.send_found(found.clone(), window, cx)))
                    .into_any_element()
            })
            .collect();
        // lint-allow(unvirtualized-list): twenty GIFs or eight stickers at most
        ui::row().id("command-finds-strip").gap_1p5().p_2().overflow_x_scroll().track_scroll(&self.command_picker.finds.scroll).children(cells).into_any_element()
    }

    #[cfg(debug_assertions)]
    pub(crate) fn demo_finds(&mut self, gifs: Vec<Gif>, cx: &mut Context<Self>) {
        self.command_picker.finds.search = None;
        self.command_picker.finds.gifs = Some(Ok(gifs));
        self.redraw_main(cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(text: &str) -> Typed {
        let index = Arc::new(crate::builtin_commands::with_built_ins(CommandIndex::default(), true));
        let content = InputContent::new(text.to_owned());
        let line = command_line::parse(content.text(), &[], &index.commands, None).unwrap();
        Typed { index, line, caret: text.len(), content }
    }

    #[test]
    fn only_gif_and_sticker_look_for_pictures() {
        assert_eq!(asked(&typed("/gif query:happy cat ")), Some((Kind::Gif, "happy cat".into())));
        assert_eq!(asked(&typed("/sticker query:wave")), Some((Kind::Sticker, "wave".into())));
        assert_eq!(asked(&typed("/gif query:")), None);
        assert_eq!(asked(&typed("/spoiler message:cat")), None);
    }

    #[test]
    fn a_strip_crops_what_is_far_from_square() {
        let gif = |width, height| Found::Gif(Gif { url: String::new(), preview: String::new(), width, height });
        assert_eq!([gif(100., 100.), gif(1000., 100.), gif(10., 100.)].map(|g| g.width()), [100., 200., 50.]);
    }
}
