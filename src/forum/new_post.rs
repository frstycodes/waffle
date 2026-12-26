// The new post form, in place of the forum's posts: its title over it, its tags, a media channel's thumbnail, the Post
// Guidelines, and at the foot the channel's own composer for its message.
use super::*;
use crate::{chat::format_size, ui::Icon};

// The thumbnail's picture, 16:9 as its card draws it.
const THUMBNAIL: (f32, f32) = (160., 90.);

impl Waffle {
    // The forum's field, now the post's title, with Post and Cancel where Sort & View was.
    pub(super) fn title_row(&self, title: &Entity<InputState>, cx: &mut Context<Self>) -> Div {
        let sending = self.open_composer().is_some_and(|(_, c)| c.sending);
        let nameless = self.open_composer().is_some_and(|(_, c)| c.error.as_deref() == Some(NO_TITLE));
        let focus = title.read(cx).focus_handle(cx);
        let count = title.read(cx).value().chars().count();
        let near = (count + MAX_TITLE / 5 >= MAX_TITLE).then(|| div().flex_none().text_size(ui::TEXT_XS).text_color(palette::muted(cx)).child(format!("{count} / {MAX_TITLE}")));
        let field = ui::Input::new("new-post-title", Input::new(title).appearance(false), &focus).error(nameless).trailing(ui::row().children(near));
        let cancel = ui::Button::new("new-post-cancel").variant(ui::ButtonVariant::Ghost).child("Cancel").on_click(cx.listener(|this, _, _, cx| {
            this.change_composer(|c| c.picking_tags = false, cx);
            this.close_new_post(cx);
        }));
        let post = ui::Button::new("new-post-submit").loading(sending.then_some("Posting")).disabled(self.counting_down()).child("Post").on_click(cx.listener(|this, _, window, cx| {
            this.use_compose(false, cx);
            this.submit(false, window, cx);
        }));
        ui::row().gap_2().child(div().flex_1().min_w_0().child(field)).child(cancel).child(post)
    }

    pub(super) fn new_post_form(&self, forum: &Channel, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some((_, composer)) = self.open_composer() else { return div().into_any_element() };
        let media = forum.raw_type == MEDIA_CHANNEL;
        let guidelines = self.forums.get(&forum.id).is_some_and(|s| s.guidelines_open).then(|| self.guidelines_panel(forum, window, cx)).flatten();
        let error = composer.error.clone().map(|e| ui::FieldError::new(e, cx));
        let tags = (!forum.props.tags.is_empty()).then(|| self.draft_tags(forum, composer, cx));
        let thumbnail = media.then(|| self.thumbnail_field(composer, cx));
        let sticker = composer.sticker.as_ref().map(|sticker| {
            ui::Toggle::new("new-post-sticker").lead(Icon::new(Glyph::Sticker).size(ui::ICON_MD)).child(ui::line(sticker.name.clone())).removable(cx.listener(|this, _, _, cx| this.change_composer(|c| c.sticker = None, cx)))
        });
        let preview = ui::Button::new("new-post-preview")
            .variant(ui::ButtonVariant::Ghost)
            .child(Icon::new(if composer.previewing { Glyph::EyeSlash } else { Glyph::Eye }).size(ui::ICON_MD))
            .child(if composer.previewing { "Exit Preview" } else { "Preview" })
            .on_click(cx.listener(|this, _, _, cx| this.change_composer(|c| c.previewing = !c.previewing, cx)));
        let reopen = (guidelines.is_none() && guidelines_text(forum).is_some()).then(|| {
            let id = forum.id.clone();
            ui::Button::new("new-post-guidelines").variant(ui::ButtonVariant::Ghost).child(Icon::new(Glyph::BookOpen).size(ui::ICON_MD)).child("Post Guidelines").on_click(cx.listener(move |this, _, window, cx| this.open_guidelines(id.clone(), window, cx)))
        });
        let shown = composer.previewing.then(|| self.post_preview(forum, composer, cx));
        let body = ui::col()
            .w_full()
            .max_w(px(CONTENT_WIDTH))
            .px_4()
            .py_3()
            .gap_4()
            .children(error)
            .children(guidelines)
            .children(tags)
            .children(thumbnail)
            .children(sticker.map(|s| ui::row().child(s)))
            .child(ui::row().gap_1().child(preview).children(reopen))
            .children(shown);
        // The composer floats over the foot; the form scrolls clear of it.
        // lint-allow(raw-px): the composer's measured height
        let clear = px(self.composer_height.get());
        div().id("new-post-scroll").size_full().overflow_y_scrollbar().child(ui::col().w_full().items_center().pb(clear).child(body)).into_any_element()
    }

    // The tags picked, and the list to pick them from: five at most, and a moderator's only for one.
    fn draft_tags(&self, forum: &Channel, composer: &Composer, cx: &mut Context<Self>) -> Div {
        let picked = composer.tags.iter().filter_map(|id| forum.props.tags.iter().find(|t| &t.id == id));
        let chips: Vec<AnyElement> = picked
            .map(|tag| {
                let id = tag.id.clone();
                tag_chip(SharedString::from(format!("new-post-tag-{}", tag.id)), tag, true).removable(cx.listener(move |this, _, _, cx| this.toggle_post_draft_tag(&id, cx))).on_mouse_down(MouseButton::Right, open_tag_menu(tag, cx)).into_any_element()
            })
            .collect();
        let add = ui::Button::new("new-post-add-tags").variant(ui::ButtonVariant::Secondary).child(Icon::new(Glyph::Tag).size(ui::ICON_MD)).child("Add tags").toggled(composer.picking_tags).on_click(cx.listener(|this, _, window, cx| {
            let Some(composer) = this.composer_mut() else { return };
            composer.picking_tags = !composer.picking_tags;
            let search = composer.tag_search.clone();
            search.update(cx, |state, cx| {
                state.set_value("", window, cx);
                state.focus(window, cx);
            });
            this.redraw(Column::Main, cx);
        }));
        let picker = div().relative().flex_none().child(add).when(composer.picking_tags, |d| d.child(self.tag_list(forum, composer, cx)));
        ui::Field::new("Tags", cx).child(ui::row().flex_wrap().gap_1p5().children(chips).child(picker))
    }

    fn tag_list(&self, forum: &Channel, composer: &Composer, cx: &mut Context<Self>) -> AnyElement {
        let typed = composer.tag_search.read(cx).value().to_string();
        let full = composer.tags.len() >= MAX_TAGS;
        let rows = tag_matches(&forum.props.tags, &typed, self.can_in(&forum.id, perm::MANAGE_THREADS))
            .into_iter()
            .map(|tag| {
                let (on, id) = (composer.tags.contains(&tag.id), tag.id.clone());
                ui::DropdownMenuItem::new(SharedString::from(format!("new-post-pick-{}", tag.id)), cx)
                    .disabled(full && !on)
                    .children(tag.emoji.as_ref().map(|e| div().flex_none().child(emoji_face(e, 16.))))
                    .child(ui::line(tag.name.clone()).flex_1())
                    .child(ui::Checkbox::mark(if on { ui::Check::On } else { ui::Check::Off }))
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle_post_draft_tag(&id, cx)))
                    .into_any_element()
            })
            .collect();
        let this = cx.weak_entity();
        let close = move |_: &mut Window, cx: &mut gpui_kit::App| {
            this.update(cx, |this, cx| this.change_composer(|c| c.picking_tags = false, cx)).ok();
        };
        ui::Combobox::list("new-post-tags", &composer.tag_search, rows, "No tags found", ui::CONTROL_MD, close)
    }

    // A media channel's post leads with one picture, sent first; the rest go through the composer.
    fn thumbnail_field(&self, composer: &Composer, cx: &mut Context<Self>) -> Div {
        let file = composer.thumbnail.as_ref().and_then(|path| self.pending_files.iter().find(|f| &f.source == path));
        let picture = file.map(|f| match self.file_previews.get(&f.path).cloned().flatten() {
            Some(image) => gpui_kit::img(image).size_full().object_fit(gpui_kit::ObjectFit::Cover).into_any_element(),
            None => ui::row().size_full().justify_center().child(Icon::new(Glyph::Video).size(ui::ICON_XL).text_color(palette::muted(cx))).into_any_element(),
        });
        let frame = picture.map(|p| div().flex_none().w(px(THUMBNAIL.0)).h(px(THUMBNAIL.1)).squircle(ui::RADIUS_MD).overflow_hidden().bg(palette::selected(cx)).child(p));
        let upload = ui::Button::new("new-post-thumbnail")
            .variant(ui::ButtonVariant::Secondary)
            .child(Icon::new(Glyph::Image).size(ui::ICON_MD))
            .child(if file.is_some() { "Change thumbnail" } else { "Upload thumbnail" })
            .on_click(cx.listener(|this, _, window, cx| this.pick_thumbnail(window, cx)));
        ui::Field::new("Thumbnail", cx).child(ui::row().gap_3().children(frame).child(upload)).child(ui::FieldDescription::new("Add any video, photo, and files to share with members.", None, cx))
    }

    // The post as its card will read: tags, title, the message rendered, and its files.
    fn post_preview(&self, forum: &Channel, composer: &Composer, cx: &mut Context<Self>) -> AnyElement {
        let (title, content) = (self.forum_query(&forum.id, cx), self.composer.read(cx).value().to_string());
        let tags: Vec<ui::Badge> = forum.props.tags.iter().filter(|t| composer.tags.contains(&t.id)).map(|t| post_tag_badge(t.emoji.as_ref(), t.name.clone(), false, cx)).collect();
        let (heading, ink) = match title.is_empty() {
            true => ("Untitled post".to_owned(), palette::faint(cx)),
            false => (title, palette::strong(cx)),
        };
        let files = self.pending_files.iter().map(|f| ui::row().gap_1p5().child(Icon::new(Glyph::File).size(ui::ICON_SM)).child(ui::line(f.name.clone())).child(div().flex_none().text_color(palette::faint(cx)).child(format_size(f.size))));
        ui::Card::new(cx)
            .p_4()
            .gap_2()
            .child(ui::row().items_stretch().flex_wrap().gap_1p5().children(tags))
            .child(div().text_size(px(PREVIEW_HEADING)).font_weight(FontWeight::SEMIBOLD).text_color(ink).child(heading))
            .child(crate::link_preview::markdown("new-post-preview-body", crate::chat::discord_breaks(&content)).selectable(true))
            .children(files)
            .into_any_element()
    }

    // Post Guidelines: the forum's topic as markdown, 220px tall until expanded; its pencil opens the forum's settings
    // for Manage Channels.
    pub(super) fn guidelines_panel(&self, forum: &Channel, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        let topic = guidelines_text(forum)?;
        let full = self.forums.get(&forum.id).is_some_and(|s| s.guidelines_full);
        let edit = self.can_in(&forum.id, perm::MANAGE_CHANNELS).then(|| {
            let (channel, guild_id) = (forum.clone(), self.guild_id.clone().unwrap_or_default());
            ui::Button::new("post-guidelines-edit")
                .variant(ui::ButtonVariant::Secondary)
                .size(ui::ButtonSize::IconSm)
                .icon(Glyph::Pen)
                .tooltip_text("Edit Post Guidelines")
                .on_click(cx.listener(move |this, _, window, cx| this.open_channel_settings(channel.clone(), guild_id.clone(), window, cx)))
        });
        let id = forum.id.clone();
        let close = ui::Button::new("post-guidelines-close").variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::IconSm).icon(Glyph::X).tooltip_text("Close").on_click(cx.listener(move |this, _, _, cx| {
            this.forums.entry(id.clone()).or_default().guidelines_open = false;
            this.redraw(Column::Main, cx);
        }));
        let measured = window.use_keyed_state(SharedString::from(format!("post-guidelines-{}", forum.id)), cx, |_, _| 0f32);
        let overflows = *measured.read(cx) > GUIDELINES_HEIGHT;
        let measure = measured.clone();
        let text = div()
            .max_h(px(if full { GUIDELINES_HEIGHT * 2. } else { GUIDELINES_HEIGHT }))
            .child(div().child(crate::link_preview::markdown("post-guidelines-markdown", crate::chat::discord_breaks(topic)).selectable(true)))
            .on_children_prepainted(move |bounds, _, cx| {
                let Some(content) = bounds.first() else { return };
                let next = f32::from(content.size.height);
                measure.update(cx, |h, cx| {
                    if (*h - next).abs() > 0.5 {
                        *h = next;
                        cx.notify(); // lint-allow(global-notify): notifies the measured height's own entity, not Waffle
                    }
                });
            })
            .id("post-guidelines-text")
            .overflow_y_scrollbar();
        let id = forum.id.clone();
        let expand = overflows.then(|| {
            ui::Button::new("post-guidelines-expand").variant(ui::ButtonVariant::Link).child(if full { "Collapse" } else { "Expand" }).on_click(cx.listener(move |this, _, _, cx| {
                this.forums.entry(id.clone()).or_default().guidelines_full = !full;
                this.redraw(Column::Main, cx);
            }))
        });
        let head = ui::row()
            .gap_1()
            .child(Icon::new(Glyph::BookOpen).size(ui::ICON_MD).text_color(palette::muted(cx)))
            .child(ui::line("Post Guidelines").flex_1().pl_1().font_weight(FontWeight::SEMIBOLD).text_color(palette::strong(cx)))
            .children(edit)
            .child(close);
        Some(ui::Card::new(cx).p_3().gap_2().child(head).child(text).children(expand))
    }
}
