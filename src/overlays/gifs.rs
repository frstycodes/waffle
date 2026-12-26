// The GIF tab of the composer's picker: category tiles until you search or open Trending GIFs, then results.
use super::*;
use crate::discord::{Gif, GifCategory};

// A category tile's height, and the fade that grounds its name over the picture.
const TILE_HEIGHT: f32 = 84.;
const TILE_FADE: f32 = 48.;

#[derive(Default)]
pub(crate) struct GifPicker {
    // None while loading.
    pub(crate) results: Option<Result<Vec<Gif>, SharedString>>,
    pub(crate) categories: Option<Result<Vec<GifCategory>, SharedString>>,
    // The Trending GIFs tile is open: results for an empty search.
    pub(crate) trending: bool,
}

impl Waffle {
    pub(crate) fn open_gifs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.gif_picker = Some(GifPicker::default());
        self.picker_tab = crate::stickers::PickerTab::Gifs;
        self.gif_search.update(cx, |state, cx| {
            state.set_value("", window, cx);
            state.focus(window, cx);
        });
        self.fetch_gif_categories(cx);
    }

    pub(crate) fn on_gif_search(&mut self, state: &Entity<SearchState>, event: &InputEvent, _: &mut Window, cx: &mut Context<Self>) {
        let InputEvent::Change = event else { return };
        let query = state.read(cx).value().to_string();
        // Waits for a pause in typing, then searches if the text is still the same.
        let input = state.clone();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(300)).await;
            this.update(cx, |this, cx| {
                if input.read(cx).value() == query.as_str() {
                    this.search_gifs(query, cx);
                }
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): a one-shot debounce that ends after its timer fires, holding a WeakEntity
    }

    // An empty query goes back to the categories; anything else searches.
    fn search_gifs(&mut self, query: String, cx: &mut Context<Self>) {
        let query = query.trim().to_owned();
        let Some(picker) = self.gif_picker.as_mut() else { return };
        picker.results = None;
        picker.trending = false;
        if query.is_empty() {
            return self.redraw_overlays(cx);
        }
        self.fetch_gifs(query, cx);
    }

    fn open_trending_gifs(&mut self, cx: &mut Context<Self>) {
        let Some(picker) = self.gif_picker.as_mut() else { return };
        picker.results = None;
        picker.trending = true;
        self.fetch_gifs(String::new(), cx);
    }

    // A category tile: its name fills the search and runs it.
    fn open_gif_category(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        if name == crate::discord::TRENDING {
            return self.open_trending_gifs(cx);
        }
        self.gif_search.update(cx, |state, cx| {
            state.set_value(name, window, cx);
            state.focus(window, cx);
        });
        self.search_gifs(name.to_owned(), cx);
    }

    // Back from Trending GIFs to the categories.
    fn close_trending_gifs(&mut self, cx: &mut Context<Self>) {
        let Some(picker) = self.gif_picker.as_mut() else { return };
        picker.trending = false;
        picker.results = None;
        self.redraw_overlays(cx);
    }

    fn fetch_gifs(&mut self, query: String, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        self.redraw_overlays(cx);
        cx.spawn(async move |this, cx| {
            let result = client.gifs(&query).await;
            this.update(cx, |this, cx| {
                // A search that was cleared or replaced while this was in flight no longer applies.
                let current = this.gif_search.read(cx).value().trim().to_owned();
                if let Some(picker) = this.gif_picker.as_mut().filter(|p| current == query && (p.trending || !query.is_empty())) {
                    picker.results = Some(result.map_err(Into::into));
                }
                this.redraw_overlays(cx);
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): a one-shot search that ends when the request returns, holding a WeakEntity
    }

    fn fetch_gif_categories(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        cx.spawn(async move |this, cx| {
            let result = client.gif_categories().await;
            this.update(cx, |this, cx| {
                if let Some(picker) = this.gif_picker.as_mut() {
                    picker.categories = Some(result.map_err(Into::into));
                }
                this.redraw_overlays(cx);
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): a one-shot fetch that ends when the request returns, holding a WeakEntity
    }

    pub(super) fn gif_tab(&self, picker: &GifPicker, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let searching = !self.gif_search.read(cx).value().trim().is_empty();
        let body = match (&picker.results, picker.trending || searching) {
            (_, false) => self.gif_categories_view(picker.categories.as_ref(), cx),
            (None, true) => div().p_4().child(ui::Skeleton::tiles("gif-wait", 8, column_width() - 16.)).into_any_element(),
            (Some(Err(error)), true) => div().p_4().text_color(cx.theme().danger).child(error.clone()).into_any_element(),
            (Some(Ok(gifs)), true) => self.gif_results(gifs, cx),
        };
        let back = picker.trending.then(|| {
            ui::row().gap_1().pb_1p5().child(ui::Button::new("gif-trending-back").variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::IconSm).icon(Glyph::ArrowLeft).tooltip_text("Back").on_click(cx.listener(|this, _, _, cx| this.close_trending_gifs(cx)))).child(ui::section_label(crate::discord::TRENDING, ui::Heading::Strong, cx))
        });
        vec![
            div().p_2p5().child(ui::InputGroup::search("gif-search", &self.gif_search, cx)).into_any_element(),
            div().id("gif-scroll").flex_1().min_h_0().overflow_y_scrollbar().px_2().pb_2().children(back).child(body).into_any_element(),
        ]
    }

    fn gif_categories_view(&self, categories: Option<&Result<Vec<GifCategory>, SharedString>>, cx: &mut Context<Self>) -> AnyElement {
        match categories {
            None => div().p_2().child(ui::Skeleton::tiles("gif-categories-wait", 6, TILE_HEIGHT)).into_any_element(),
            Some(Err(error)) => div().p_4().text_color(cx.theme().danger).child(error.clone()).into_any_element(),
            Some(Ok(categories)) => ui::row().items_stretch().flex_wrap().gap_1().children(categories.iter().enumerate().map(|(i, category)| category_tile(i, category, cx))).into_any_element(),
        }
    }

    fn gif_results(&self, gifs: &[Gif], cx: &mut Context<Self>) -> AnyElement {
        let column_width = column_width();
        ui::row().items_stretch()
            .flex_wrap()
            .gap_1()
            .children(gifs.iter().enumerate().map(|(i, g)| {
                let (url, link) = (g.url.clone(), g.url.clone());
                let height = column_width * g.height / g.width.max(1.);
                ui::pressable(div().id(SharedString::from(format!("gif-{i}"))), 0.97)
                    .w(px(column_width))
                    .h(px(height))
                    .squircle(RADIUS_MD)
                    .overflow_hidden()
                    .bg(cx.theme().background)
                    .cursor_pointer()
                    .hover(|s| s.opacity(0.85))
                    .child(img(g.preview.clone()).size_full().object_fit(gpui_kit::ObjectFit::Cover).squircle(RADIUS_MD))
                    // Discord's GIF menu: Copy Link, only.
                    .on_mouse_down(gpui_kit::MouseButton::Right, cx.listener(move |this, e: &gpui_kit::MouseDownEvent, _, cx| {
                        let link = link.clone();
                        this.open_menu(e.position, vec![crate::menu::item("Copy Link", move |this, _, cx| {
                            this.copy_text(link.clone(), cx);
                            this.show_toast("Link Copied!", cx);
                        }).icon(Glyph::Link).entry()], cx);
                    }))
                    // Shift keeps the link in the draft instead of sending it, as Discord does.
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if window.modifiers().shift {
                            this.insert_gif_link(&url, window, cx);
                        } else {
                            this.send_gif(url.clone(), window, cx);
                        }
                    }))
            }))
            .into_any_element()
    }
}

fn column_width() -> f32 {
    (PICKER_SIZE.0 - 28.) / 2.
}

// Two to a row: the category's picture, its name on a fade at the foot.
fn category_tile(i: usize, category: &GifCategory, cx: &mut Context<Waffle>) -> AnyElement {
    let name = category.name.clone();
    ui::pressable(div().id(("gif-category", i)), 0.97)
        .relative()
        .w(px(column_width()))
        .h(px(TILE_HEIGHT))
        .squircle(RADIUS_MD)
        .overflow_hidden()
        .bg(palette::surface(palette::Level::Raised, cx))
        .cursor_pointer()
        .hover(|s| s.opacity(0.85))
        .child(img(category.preview.clone()).size_full().object_fit(gpui_kit::ObjectFit::Cover))
        .child(ui::edge_fade(false, TILE_FADE, palette::media_scrim().opacity(0.8), 0.))
        .child(ui::row().absolute().left_2p5().bottom_2().text_size(ui::TEXT_SM).font_weight(FontWeight::SEMIBOLD).text_color(gpui_kit::white()).child(ui::line(category.name.clone())))
        .on_click(cx.listener(move |this, _, window, cx| this.open_gif_category(&name, window, cx)))
        .into_any_element()
}
