use crate::settings::extras::BarButton;
use crate::ui::Icon;
use super::*;

mod drop;
mod emoticon;
mod format_bar;
mod party_invite;
mod tray_keys;
pub(crate) mod live_preview;
mod staged_sticker;
mod plus_menu;
mod reply_bar;
mod spell;
pub(crate) mod suggestions;
mod text_menu;
mod tray_fit;
use tray_fit::{original_switch, size_line};

// Where the typing line and the Jump To Present capsule sit above the composer, raised over the winter cast when
// it stands there.
const TYPING_TOP: f32 = -28.;
// The same line as a piece of glass, 8px clear of the glass composer.
const TYPING_GLASS_TOP: f32 = -32.;
const JUMP_TOP: f32 = -44.;

// The composer row's vertical padding.
const ROW_PAD_Y: f32 = 8.;
// A tray tile's tag gap, picture height and card width.
const TAG_GAP: f32 = 4.;
const WELL_HEIGHT: f32 = 140.;
const TRAY_CARD_WIDTH: f32 = 184.;
// How far the emoticon chip rides above the composer's top edge.
const POPUP_LIFT: f32 = 8.;
// Hold Up!'s side padding.
const HOLD_UP_PAD_X: f32 = 18.;

impl Waffle {
    pub(crate) fn render_composer(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        self.draw_composer(false, window, cx)
    }

    // The channel's composer, or the thread pane's (`thread`), which keeps the pane's 8px inset and leaves the
    // channel's jump and Server Guide bars to the channel.
    pub(crate) fn composer_view(&mut self, thread: bool, height: Rc<std::cell::Cell<f32>>, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (strong, muted) = (palette::strong(cx), palette::muted(cx));
        let focused = self.composer.read(cx).focus_handle(cx).is_focused(window);
        let open_picker = self.composer_picker();
        // The draft stays in `composer` underneath; the input row comes back when the guard lifts.
        let locked = self.locked_row(cx);
        let guide_bar = self.channel.clone().filter(|_| !thread).and_then(|channel| self.guide_action_bar(&channel, cx));
        // What opens over the composer, where the winter cast stands: the cast is drawn over the columns, so it steps
        // aside for these, and for a new post's form, which fills the feed.
        let (suggestions, command, emoticon, hold_up) = match locked.is_none() {
            true => (self.autocomplete_popup(cx), self.command_popup(cx), self.emoticon_popup(cx), self.hold_up_popout(cx)),
            false => (None, None, None, None),
        };
        let covered = suggestions.is_some() || command.is_some() || emoticon.is_some() || hold_up.is_some();
        let cast = !thread && !covered && !self.composing_post();
        let catch_up = self.channel.clone().filter(|_| !thread).and_then(|channel| self.skim(cx).and_then(|skim| self.catch_up_bar(&skim, &channel.id, cast, cx)));
        // The winter cast stands on whatever tops the stack over the composer: the catch-up banner (which marks itself),
        // else the Server Guide bar, else the card.
        let guide_bar = match catch_up.is_some() {
            true => guide_bar,
            false => guide_bar.map(|bar| div().relative().child(bar).children(cast.then(crate::winter::anchor)).into_any_element()),
        };
        let card_anchor = (cast && catch_up.is_none() && guide_bar.is_none()).then(crate::winter::anchor);
        let bar = self.prefs.extras.chat_bar;
        let open = locked.is_none();
        let taken = locked.or_else(|| self.voice_note_row(cx));
        let mut plus = self.plus_button(cx);
        // On glass the + is a button of its own beside the bar, while there's a message to write.
        let apart = plus.take_if(|_| ui::glass_on() && taken.is_none());
        let row = if apart.is_some() { pill_row() } else { composer_row() }
            .children(plus)
            // XSmall gives the editor 0/4px padding of its own; with these, the design's 4/6.
            .child(self.composer_editor(strong, cx))
            .children(self.slowmode_timer(cx))
            .child(ui::CharCount::new("composer-count", self.wire_length(cx), crate::discord::message_limit(self.my_account.premium_type)))
            .children((bar.shows(BarButton::Apps) && !self.composing_post()).then(|| ui::Button::new("composer-apps").variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::IconSm).icon(Glyph::Apps).tooltip_text("Apps").toggled(self.command_picker.is_open()).on_click(cx.listener(|this, _, window, cx| this.toggle_command_picker(window, cx)))))
            .children([(BarButton::Gif, ComposerPicker::Gifs, "composer-gif", Glyph::Gif, "Open GIF picker"), (BarButton::Sticker, ComposerPicker::Stickers, "composer-sticker", Glyph::Sticker, "Open sticker picker"), (BarButton::Emoji, ComposerPicker::Emoji, "composer-emoji", Glyph::Emoji, "Select Emoji")].into_iter().filter(|b| bar.shows(b.0)).map(|(_, picker, id, glyph, label)| {
                ui::Button::new(id).variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::IconSm).icon(glyph).tooltip_text(label).toggled(open_picker == Some(picker)).on_click(cx.listener(move |this, _, window, cx| this.show_composer_picker(picker, window, cx)))
            }))
            // Not verified: the tooltip; Discord's chat box shows its button only when this setting is on.
            .when(self.prefs.send_button, |r| r.child(ui::Button::new("composer-send").variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::IconSm).icon(Glyph::PaperPlane).tooltip_text("Send Message").disabled(!self.has_draft).on_click(cx.listener(|this, _, window, cx| this.submit(false, window, cx)))))
            .children((!self.composing_post()).then(|| self.composer_activities_button(cx)));
        let card = if apart.is_some() { pill_ends(composer_card(cx)) } else { composer_card(cx) }
            .when(open, |card| {
                card.children(suggestions)
                    .children(command)
                    .children(emoticon)
                    .children(hold_up)
                    .children(self.format_bar(focused, cx))
                    .children(self.request_bar(cx))
                    .children(self.thread_bar(cx))
                    .children(self.queued_bar(cx))
                    .children(self.schedule_bar(cx))
                    .children(self.composer_bar(cx))
                    .children(self.sticker_tray(cx)).children(self.attachment_tray(cx))
            })
            .child(taken.unwrap_or_else(|| row.into_any_element()))
            .children(card_anchor);
        // Enter on a command that can't run yet.
        let shake = self.command_picker.shake;
        let card = match shake {
            0 => card.into_any_element(),
            n => card.with_animation(("composer-shake", n), Animation::new(crate::motion::SHAKE), |card, t| card.left(px(crate::motion::shake(t)))).into_any_element(),
        };
        let card = match apart {
            Some(plus) => beside_plus(plus, card),
            None => ui::col().child(card),
        };
        // The card's side inset, as padding of the box that holds it (outside the shake, which moves the card itself).
        let card = ui::col().map(|c| if thread { c.px_2() } else { c.px_4() }).child(card);
        let typers = self.typers();
        let names: Vec<&str> = typers.iter().map(|t| self.friend_nickname(&t.user_id).filter(|_| self.guild_id.is_none()).unwrap_or(&t.name)).collect();
        // A line just above the composer, out of the flow, so the box never moves when someone types. It has no fill of
        // its own over the feed's fade (feed_edge.rs); where the feed runs on under the composer it is glass too.
        // Out of the way while suggestions, Hold Up! or the command picker are open, which rise over the same spot.
        let typing = (!names.is_empty() && self.autocomplete.is_none() && self.hold_up.is_none() && !self.command_picker.is_open() && !self.command_typed(cx)).then(|| {
            let glass = ui::glass_on();
            // lint-allow(custom-mark): ui::badged pins a mark to a face's corner, and this is the typing line over the feed
            ui::springy(ui::row()).when(glass, |line| ui::glazed(line, ui::GlassVariant::Panel, cx).rounded_full()).absolute().left_7().top(px(if glass { TYPING_GLASS_TOP } else { TYPING_TOP } - crate::winter::shelf())).max_w(gpui_kit::relative(0.6)).h_6().px_2p5().gap_2()
                .text_size(ui::TEXT_XS)
                .text_color(muted)
                .child(ui::scribble("typing", palette::accent_ink(cx), cx))
                .child(ui::rich_line(emphasised(&typing_parts(&names), strong)))
        });
        let this = cx.weak_entity();
        let column = if thread { crate::part::Column::Panel } else { crate::part::Column::Main };
        let measure = gpui_kit::canvas(
            move |bounds, _, cx| {
                let h = f32::from(bounds.size.height);
                if (h - height.get()).abs() > 0.5 {
                    height.set(h);
                    // The feed's bottom padding and the jump button follow the composer's height: the main column's.
                    this.update(cx, |this, cx| this.redraw(column, cx)).ok();
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0();
        let note = self.send_error.clone().map(|error| div().px_4().pt_1p5().text_size(ui::TEXT_XS).text_color(palette::danger_ink(cx)).child(error));
        ui::col()
            .absolute()
            .left_0()
            .right_0()
            .bottom_0()
            .capture_key_down(cx.listener(Self::on_composer_key))
            // Before the text field's own Tab, which indents and would never reach on_composer_key.
            .capture_action(cx.listener(|this, _: &gpui_kit::component::input::IndentInline, window, cx| {
                if this.on_command_tab(false, window, cx) {
                    return cx.stop_propagation();
                }
                if this.autocomplete.is_some() {
                    this.accept_completion(window, cx);
                    return cx.stop_propagation();
                }
                if this.accept_emoticon(window, cx) || this.indent_composer(false, window, cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|this, _: &gpui_kit::component::input::OutdentInline, window, cx| {
                if this.on_command_tab(true, window, cx) || this.indent_composer(true, window, cx) {
                    cx.stop_propagation();
                }
            }))
            // A slash command's boxes change what Backspace and Delete take; otherwise the field deletes.
            .capture_action(cx.listener(|this, _: &gpui_kit::component::input::Backspace, window, cx| {
                if this.on_command_delete(true, window, cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|this, _: &gpui_kit::component::input::Delete, window, cx| {
                if this.on_command_delete(false, window, cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|this, enter: &gpui_kit::component::input::Enter, window, cx| {
                if enter.shift && this.put_find_link(window, cx) {
                    cx.stop_propagation();
                }
            }))
            // Before the text field's own Paste, which drops anything that isn't text.
            .capture_action(cx.listener(|this, _: &gpui_kit::component::input::Paste, window, cx| {
                if this.paste_files(window, cx) {
                    cx.stop_propagation();
                }
            }))
            .child(measure)
            .children(self.jump_to_present(thread, cx))
            // Occludes: the composer sits over the foot of the chat column, which must not take the hover or the click under it.
            // A Server Guide to-do bar rides on top, inside the measured stack so the feed leaves room for it.
            .child(ui::col().relative().occlude().capture_any_mouse_down(cx.listener(move |this, _, _, cx| this.use_compose(thread, cx))).gap_2().children(catch_up).children(guide_bar).child(card).children(typing))
            .children(note)
            // 8px off the window's foot, level with the user card in the left column.
            .child(div().h_2())
            .into_any_element()
    }

    pub(super) fn composer_editor(&self, ink: Hsla, cx: &mut Context<Self>) -> AnyElement {
        let waffle = cx.weak_entity();
        // An empty OS menu shows nothing; Waffle draws its own in its place.
        let menu = move |_, window: &mut Window, cx: &mut App| {
            let at = window.mouse_position();
            waffle.update(cx, |this, cx| this.open_text_box_menu(at, cx)).ok();
            gpui_kit::component::native_menu::NativeMenu::new()
        };
        let field = Textarea::new(&self.composer).context_menu(menu).appearance(false).with_size(Size::XSmall).text_size(ui::TEXT_MD).line_height(ui::LINE_LEAD).text_color(ink).token(composer_tokens(cx));
        // XSmall gives the editor 0/4px padding of its own; with these, the design's 4/6.
        // The option boxes paint after the field: they read where its text landed this frame.
        div().relative().flex_1().min_w_0().on_mouse_up(gpui_kit::MouseButton::Left, cx.listener(|this, _, _, cx| this.offer_format_bar(cx))).on_mouse_up_out(gpui_kit::MouseButton::Left, cx.listener(|this, _, _, cx| if !this.extras.format_bar && !this.composer.read(cx).selected_range().is_empty() { this.offer_format_bar(cx) })).on_scroll(cx.listener(|this, _, _, cx| if std::mem::take(&mut this.extras.format_bar) { this.redraw_main(cx) })).child(field.py_1().px_0p5()).children(self.option_boxes(cx)).children(self.spelling_squiggles(cx)).into_any_element()
    }

    // A mention badge's click: a person's profile at the click, a role's card at `beside` (just off the
    // badge's right edge), or the channel it names.
    pub(super) fn open_mention(&mut self, url: &str, at: gpui_kit::Point<Pixels>, beside: gpui_kit::Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = url.strip_prefix("waffle://user/") {
            return match self.known_users(cx).into_iter().find(|u| u.id == id) {
                Some(user) => self.open_profile(user, at, cx),
                None => self.open_unknown_profile(id.to_owned(), at, cx),
            };
        }
        if let Some(id) = url.strip_prefix("waffle://role/") {
            return self.open_role_popout(Some(id.to_owned()), beside, cx);
        }
        if url == "waffle://everyone" {
            return self.open_role_popout(None, beside, cx);
        }
        if let Some((id, name)) = url.strip_prefix("waffle://command/").and_then(|c| c.split_once('/')) {
            return self.compose_command(id, &name.replace('+', " "), window, cx);
        }
        if let Some(page) = url.strip_prefix("waffle://page/").and_then(wire::Page::parse) {
            return self.open_named_page(page, cx);
        }
        if let Some(place) = url.strip_prefix("waffle://message/") {
            return self.open_link(&format!("https://discord.com/channels/{place}"), window, cx);
        }
        let Some(id) = url.strip_prefix("waffle://channel/") else { return };
        let Some(guild) = self.guild().filter(|g| g.channels.iter().chain(&g.threads).any(|c| c.id == id)) else {
            return self.open_channel_elsewhere(id, window, cx);
        };
        if let Some(channel) = guild.channels.iter().find(|c| c.id == id).cloned() {
            self.open_channel(channel, window, cx);
        } else if let Some(thread) = guild.threads.iter().find(|t| t.id == id).cloned() {
            self.open_thread_panel(thread, window, cx);
        }
    }

    // Right-clicking a mention: a user's member menu, as on their name; a channel's or role's own menu.
    pub(super) fn open_mention_menu(&mut self, url: &str, at: gpui_kit::Point<Pixels>, cx: &mut Context<Self>) {
        let channel = url.strip_prefix("waffle://channel/").or_else(|| url.strip_prefix("waffle://message/")?.split('/').nth(1));
        if let Some(id) = channel.map(str::to_owned) {
            return self.open_live_menu(at, move |this, _| this.channel_mention_menu(&id), cx);
        }
        if let Some(id) = url.strip_prefix("waffle://role/").map(str::to_owned) {
            return self.open_live_menu(at, move |this, _| this.role_mention_menu(&id), cx);
        }
        let Some(id) = url.strip_prefix("waffle://user/") else { return };
        // A mention of someone not loaded yet still gets the menu; its items need only the id.
        let user = self.known_users(cx).into_iter().find(|u| u.id == id).unwrap_or_else(|| crate::discord::User {
            id: id.to_owned(),
            name: self.user_name(id, cx),
            avatar: crate::discord::avatar_url(id, None),
            ..Default::default()
        });
        self.open_author_menu(user, at, cx);
    }

    // The thread pane offers it only from the past: its list says nothing of how far it is scrolled.
    fn shows_jump_to_present(&self, thread: bool) -> bool {
        match thread {
            true => self.thread_pane().and_then(|p| self.feeds.get(&p.thread.id)).is_some_and(|f| f.has_newer),
            false => self.scrolled_up && self.list.item_count() > 0,
        }
    }

    // A small capsule 12px above the composer, out of the flow, so it never opens a gap. While newer messages aren't
    // loaded it says so first.
    fn jump_to_present(&self, thread: bool, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        if !self.shows_jump_to_present(thread) {
            return None;
        }
        let older = (thread || self.in_old_window()).then(|| ui::line("You're Viewing Older Messages").font_weight(FontWeight::NORMAL).text_color(palette::muted(cx)));
        let shelf = if thread { 0. } else { crate::winter::shelf() };
        let hover = ui::over(ui::float_ground(cx), palette::strong(cx).opacity(0.06));
        // Occludes what's under it, or a click would land on the message behind as well.
        let capsule = ui::pressable(div().id("jump-to-present"), 0.97)
            .elastic()
            .occlude()
            .h_8()
            .px_3p5()
            .flex()
            .items_center()
            .gap_2()
            .rounded_full()
            .map(|c| ui::glazed(c, ui::GlassVariant::Regular, cx))
            .cursor_pointer()
            .whitespace_nowrap()
            .text_size(ui::TEXT_SM)
            .font_weight(FontWeight::MEDIUM)
            .text_color(palette::strong(cx))
            .hover(move |s| s.bg(hover))
            .children(older)
            .child(Icon::new(Glyph::ArrowDown).size(ui::ICON_MD).flex_none())
            .child("Jump To Present")
            .on_click(cx.listener(move |this, _, _, cx| match thread {
                true => this.return_pane_to_present(cx),
                false => this.glide(crate::glide::Glide::End, cx),
            }));
        Some(ui::row().items_stretch().absolute().left_0().right_0().top(px(JUMP_TOP - shelf)).justify_center().child(capsule).with_animation(
            "jump-to-present-in",
            Animation::new(ui::DUR_POP).with_easing(gpui_kit::ease_out_quint()),
            // lint-allow(raw-margin, raw-px): the entrance slides 8px as it fades, a margin computed from the animation's progress
            |d, t| d.opacity(t).mt(px((1. - t) * 8.)),
        ))
    }

    // Files waiting to send, as cards in a borderless well inside the composer (design: direction A): the
    // picture on top (the OS's thumbnail, else the type's icon), its name and size under it. Discord's
    // three actions float at the picture's corner while the card is hovered.
    pub(super) fn attachment_tray(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        if self.pending_files.is_empty() {
            return None;
        }
        let cards: Vec<AnyElement> = self.pending_files.iter().enumerate().map(|(i, file)| self.tray_card(i, file, cx)).collect();
        Some(ui::row().id("composer-tray").items_end().gap_2().p_2p5().overflow_x_scroll().children(cards))
    }

    pub(super) fn tray_card(&self, i: usize, file: &crate::attachments::PendingFile, cx: &mut Context<Self>) -> AnyElement {
        let key = format!("tray-{i}");
        let hovered = self.hovered_tile.as_deref() == Some(key.as_str());
        let track = track_tile_hover(cx.weak_entity(), key);
        let picture = self.file_previews.get(&file.path).cloned().flatten();
        // A link or a Waffle P2P card carries neither alt text nor a spoiler, and shows no picture to veil.
        let elsewhere = file.fit.elsewhere();
        let spoiler = file.spoiler && !elsewhere;
        let veiled = spoiler && file.kind() != crate::attachments::FileKind::Other;
        let has_alt = !elsewhere && file.description.as_deref().is_some_and(|d| !d.is_empty());
        let tags = ui::row().items_stretch()
            .absolute()
            .left_1p5()
            .bottom_1p5()
            .gap(px(TAG_GAP))
            .when(has_alt, |t| t.child(media_label("Alt")))
            .when(spoiler, |t| t.child(media_label("Spoiler")));
        let well = ui::row()
            .relative()
            .h(px(WELL_HEIGHT))
            .flex_none()
            .overflow_hidden()
            .squircle(RADIUS_LG)
            .bg(palette::surface(Level::Raised, cx))
            .text_color(palette::muted(cx))
            .justify_center()
            .map(|w| match picture {
                // Thumbnails fill the well; icons keep their own transparent margins.
                Some(image) => w.child(gpui_kit::img(image).size_full().object_fit(gpui_kit::ObjectFit::Cover)),
                None => w.child(Icon::new(file.kind().glyph()).size_10()),
            })
            .when(veiled, |w| w.child(spoiler_veil()))
            .child(tags);
        let meta = ui::col()
            .px_1p5()
            .pb_0p5()
            .gap_px()
            .child(ui::line(file.name.clone()).text_size(ui::TEXT_SM).font_weight(FontWeight::SEMIBOLD).text_color(palette::strong(cx)))
            .child(self.cloud_line(i, file, cx).unwrap_or_else(|| size_line(i, file, self.upload_limit(), cx)));
        let (spoiler_glyph, spoiler_tip) = match file.spoiler {
            true => (Glyph::EyeSlash, "Remove Spoiler"),
            false => (Glyph::Eye, "Spoiler Attachment"),
        };
        let clippable = crate::attachments::clippable(&file.source) && !file.fit.compressing();
        let switch = original_switch(i, file, cx);
        let actions = hovered.then(|| {
            // The composer under it is glass already.
            ui::solid_toolbar(SharedString::from(format!("tray-actions-{i}")), cx)
                .items_stretch()
                .absolute()
                .top_3()
                .right_3()
                .on_hover(track_tile_hover(cx.weak_entity(), format!("tray-{i}")))
                .when(!elsewhere, |bar| bar.child(ui::Button::new(SharedString::from(format!("spoiler-file-{i}"))).variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::IconXs).icon(spoiler_glyph).tooltip_text(spoiler_tip).on_click(cx.listener(move |this, _, _, cx| this.toggle_spoiler(i, cx)))))
                .children(switch)
                .when(clippable, |bar| bar.child(ui::Button::new(SharedString::from(format!("clip-file-{i}"))).variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::IconXs).icon(Glyph::Scissors).tooltip_text("Clip Video").on_click(cx.listener(move |this, _, window, cx| this.open_clip(i, window, cx)))))
                .child(ui::Button::new(SharedString::from(format!("modify-file-{i}"))).variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::IconXs).icon(Glyph::Pen).tooltip_text("Modify Attachment").on_click(cx.listener(move |this, _, window, cx| this.open_modify_pending(i, window, cx))))
                .child(ui::Button::new(SharedString::from(format!("remove-file-{i}"))).variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::IconXs).icon(Glyph::X).tooltip_text("Remove Attachment").on_click(cx.listener(move |this, _, _, cx| this.remove_file(i, cx))))
        });
        ui::pressable(ui::col().id(SharedString::from(format!("tray-card-{i}"))).track_focus(&self.tray_focus(i, cx)), 1.)
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| this.on_tray_key(i, event, window, cx)))
            .relative()
            .w(px(TRAY_CARD_WIDTH))
            .flex_none()
            .p_1p5()
            .gap_1p5()
            .squircle(RADIUS_LG)
            .bg(palette::selected(cx))
            .on_hover(track)
            .child(well)
            .child(meta)
            .children(actions)
            .into_any_element()
    }

    // Arrows drive the suggestion list (Tab and Enter accept elsewhere); Esc cancels a reply, then clears the files; Up in an empty box edits your last message.
    pub(super) fn on_composer_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        // Discord's slash lists also move on Ctrl-P / Ctrl-N.
        let command_key = match (event.keystroke.modifiers.control, key) {
            (true, "p") => "ctrl-p",
            (true, "n") => "ctrl-n",
            _ => key,
        };
        if self.on_command_key(command_key, cx) {
            return cx.stop_propagation();
        }
        let modifiers = event.keystroke.modifiers;
        let secondary = if cfg!(target_os = "macos") { modifiers.platform } else { modifiers.control };
        if let Some(mark) = crate::composer::format_mark(key, modifiers.shift).filter(|_| secondary && !modifiers.alt) {
            crate::composer::toggle_format(&self.composer.clone(), mark, window, cx);
            return cx.stop_propagation();
        }
        let combo = crate::feed_keys::combo(&event.keystroke);
        if (combo == crate::voice_message::RECORD_KEY || combo == "alt+r") && self.start_voice_note(window, cx) {
            return cx.stop_propagation();
        }
        // The box itself knows only Shift+Enter.
        if combo == "alt+enter" && !self.command_typed(cx) && self.composer.focus_handle(cx).is_focused(window) {
            crate::composer::lines::break_line(&self.composer.clone(), window, cx);
            return cx.stop_propagation();
        }
        if self.autocomplete.is_some() {
            match key {
                "up" => self.move_suggestion(-1, cx),
                "down" => self.move_suggestion(1, cx),
                "escape" => self.autocomplete = None,
                _ => return,
            }
            return cx.stop_propagation();
        }
        match key {
            "escape" if self.hold_up.is_some() => self.hold_up = None,
            "escape" if self.replying.is_some() => self.cancel_reply(cx),
            "escape" if !self.pending_files.is_empty() => self.clear_files(cx),
            "up" if self.enter_tray(window, cx) || (!self.has_draft && self.edit_last(window, cx)) => {}
            _ => return,
        }
        cx.stop_propagation();
    }

    // Discord's "Hold Up!" before a mass ping, anchored above the composer: Esc edits, Enter sends.
    pub(super) fn hold_up_popout(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let hold_up = self.hold_up.as_ref()?;
        let (strong, muted) = (palette::strong(cx), palette::muted(cx));
        let body = emphasised(&hold_up.parts(), strong);
        let ping = matches!(hold_up, crate::send_options::HoldUp::Mention { .. });
        let edit = ui::Button::new("hold-up-edit").variant(ui::ButtonVariant::Secondary).gap_2().child("Edit Message").child(ui::Kbd::new("Esc")).on_click(cx.listener(|this, _, window, cx| {
            this.hold_up = None;
            this.composer.update(cx, |state, cx| state.focus(window, cx));
            this.redraw_main(cx);
        }));
        let send = ui::Button::new("hold-up-send").gap_2().child("Send Now").child(ui::Kbd::new("Enter")).on_click(cx.listener(|this, _, window, cx| this.submit(true, window, cx)));
        Some(
            ui::PopoverContent::rising(
                ui::PopoverContent::above("hold-up", cx)
                .py_4()
                .px(px(HOLD_UP_PAD_X))
                .gap_2p5()
                .text_color(palette::text(cx))
                .child(
                    ui::row().gap_2().text_size(ui::TEXT_MD).font_weight(FontWeight::SEMIBOLD).text_color(strong)
                        .child(div().text_color(palette::accent_ink(cx)).child(Icon::new(if ping { Glyph::Megaphone } else { Glyph::Shield }).size(ui::ICON_XL)))
                        .child("Hold Up!"),
                )
                .child(div().line_height(ui::LINE_SM).child(body))
                .children(ping.then(|| ui::row().gap_1p5().text_size(ui::TEXT_XS).text_color(muted).child(Icon::new(Glyph::Info).size(ui::ICON_SM)).child("Maybe try mentioning a role or individual users instead?")))
                .child(ui::row().items_stretch().flex_wrap().gap_2().child(edit).child(send)),
                "hold-up",
            ),
        )
    }

}

impl Waffle {
    // The draft's length as Discord counts it: mentions and emoji by the marks they're sent as.
    fn wire_length(&self, cx: &App) -> usize {
        crate::completion::wire_text(&self.composer.read(cx).content()).chars().count()
    }
}

// Discord's channel- and role-mention menus: Mention (into the draft), then Copy link or Open in Server
// Settings, then the ID.
impl Waffle {
    fn channel_mention_menu(&self, id: &str) -> Vec<crate::menu::Entry> {
        use crate::menu::{Entry, item};
        let Some((guild, channel)) = self.guilds.iter().find_map(|g| g.channels.iter().chain(&g.threads).find(|c| c.id == id).map(|c| (g, c))) else { return Vec::new() };
        let mut out = Vec::new();
        if self.can_mention_here() {
            let (raw, shown) = (format!("<#{id}>"), format!("#{}", channel.name));
            out.push(item("Mention", move |this, window, cx| this.insert_mention(raw.clone(), shown.clone(), window, cx)).entry());
            out.push(Entry::Separator);
        }
        let link = format!("https://discord.com/channels/{}/{id}", guild.id);
        out.push(item("Copy Link", move |this, _, cx| this.copy_link(link.clone(), cx)).icon(Glyph::Link).entry());
        if self.developer_mode {
            let id = id.to_owned();
            out.push(item("Copy Channel ID", move |this, _, cx| this.copy_text(id.clone(), cx)).icon(Glyph::Id).entry());
        }
        out
    }

    fn role_mention_menu(&self, id: &str) -> Vec<crate::menu::Entry> {
        use crate::menu::{Entry, item};
        let Some((guild, role)) = self.guilds.iter().find_map(|g| g.roles.iter().find(|r| r.id == id).map(|r| (g, r))) else { return Vec::new() };
        let mut out = Vec::new();
        if self.can_mention_here() {
            let (raw, shown) = (format!("<@&{id}>"), format!("@{}", role.name));
            out.push(item("Mention", move |this, window, cx| this.insert_mention(raw.clone(), shown.clone(), window, cx)).entry());
            out.push(Entry::Separator);
        }
        if guild.can(self.my_id(), crate::discord::perm::MANAGE_ROLES) {
            let (gid, rid) = (guild.id.clone(), id.to_owned());
            out.push(item("Open in Server Settings", move |this, window, cx| {
                this.open_server_settings(gid.clone(), window, cx);
                this.open_server_page(crate::server_settings::access::Page::Roles, cx);
                if let Some(view) = this.server_settings.as_mut() {
                    view.roles.pending_open = Some(rid.clone());
                }
            }).entry());
            out.push(Entry::Separator);
        }
        if self.developer_mode {
            let id = id.to_owned();
            out.push(item("Copy Role ID", move |this, _, cx| this.copy_text(id.clone(), cx)).icon(Glyph::Id).entry());
        }
        out
    }

    // Discord offers Mention while the open channel takes messages from us.
    fn can_mention_here(&self) -> bool {
        self.compose_channel().is_some_and(|c| c.kind == crate::discord::ChannelKind::Dm || self.can_in(&c.id, crate::discord::perm::SEND_MESSAGES))
    }
}

// The composer's card, which a thread beside its channel replies in too: glass over the feed, or a soft fill with no edge
// and no shadow.
// lint-allow(custom-component): ui::Card is a pressable card padded round its content; this one holds a text field and takes the user panel's height
#[track_caller]
pub(crate) fn composer_card(cx: &App) -> ui::Springy<gpui_kit::Div> {
    ui::glazed_or(ui::springy(ui::col()), ui::GlassVariant::Panel, cx, |card| card.bg(crate::material::on_frame(palette::surface(Level::Group, cx), cx)))
        .relative()
        // The user panel's height and corners, so the two cards at the window's foot match; the input row centred.
        .min_h(px(crate::layout::PANEL_HEIGHT))
        .justify_center()
        .squircle(RADIUS_LG)
}

// The composer's card on glass with its + beside it: a pill one line tall that keeps its ends as it grows.
pub(crate) fn pill_ends(card: ui::Springy<Div>) -> ui::Springy<Div> {
    card.rounded(px(crate::layout::PANEL_HEIGHT / 2.)).corner_shape(gpui_kit::CornerShape::Round)
}

// The input row in that pill: its text clear of the round end, its buttons as far from theirs as from the foot.
pub(crate) fn pill_row() -> Div {
    composer_row().pl_4().pr_2p5()
}

// A composer's pill with its + to the left, a round glass button that stays at the foot as the pill grows.
pub(crate) fn beside_plus(plus: ui::Button, bar: impl IntoElement) -> Div {
    let plus = plus.variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::Square(crate::layout::PANEL_HEIGHT)).glass_as(ui::GlassVariant::Panel).round().icon(Glyph::Plus);
    ui::row().items_end().gap_2().child(plus).child(ui::col().flex_1().child(bar))
}

// The composer's input row: its height and padding around whatever it holds.
pub(crate) fn composer_row() -> Div {
    ui::row().min_h_12().py(px(ROW_PAD_Y)).px_1p5().items_end().gap_1()
}
