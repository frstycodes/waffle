// The channel's header: where you are, the topic, and the channel's tools (design: navigation.html's chanbar).
use super::*;
use crate::ui::Icon;

impl Waffle {
    // Where you are as breadcrumbs, the topic, then the channel's tools (design: navigation.html's chanbar).
    pub(crate) fn channel_header(&self, channel: &Channel, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (strong, faint) = (palette::strong(cx), palette::faint(cx));
        let parent = self.thread_parent(channel).map(|parent| {
            crumb("thread-parent", cx)
                .child(crate::sidebar::channel_glyph(&parent).size(ui::ICON_SM))
                .child(ui::truncating("header-thread-parent", parent.name.clone()))
                .on_click(cx.listener(move |this, _, window, cx| this.open_channel(parent.clone(), window, cx)))
        });
        let lead = match channel.kind {
            ChannelKind::Dm => ui::dm_face(&channel.face(), ui::AVATAR_SM, crate::material::sidebar_fill(cx)),
            ChannelKind::Thread => Icon::new(if self.is_post(channel) { Glyph::ChatRound } else { Glyph::Thread }).size(ui::ICON_MD).text_color(faint).into_any_element(),
            _ => crate::sidebar::channel_glyph(channel).size(ui::ICON_MD).text_color(faint).into_any_element(),
        };
        let profile = channel.recipient.clone().filter(|_| channel.raw_type == 1);
        // lint-allow(unreachable-click): ui::pressable would add a second Tab stop for one action; the Show User Profile button beside it brings up the same person
        let here = ui::row()
            .id("header-here")
            .when_some(profile, |r, user| r.cursor_pointer().on_click(cx.listener(move |this, _, _, cx| this.open_full_profile(user.clone(), crate::profile::FullTab::Activity, cx))))
            .h_6()
            .px_1p5()
            .gap_1()
            .text_size(ui::TEXT_SM)
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(strong)
            .child(lead)
            .child(ui::truncating("header-channel-name", crate::streamer_mode::dm_name(channel)))
            .when(channel.thread.as_ref().is_some_and(|t| t.locked), |r| {
                r.child(div().id("header-locked").flex_none().tooltip(ui::Tooltip::text("Locked")).child(Icon::new(Glyph::HashtagLock).size(ui::ICON_SM).text_color(faint)))
            })
            .on_mouse_down(gpui_kit::MouseButton::Right, cx.listener({
                let channel = channel.clone();
                move |this, event: &gpui_kit::MouseDownEvent, _, cx| this.open_header_menu(channel.clone(), event.position, cx)
            }));
        let bell = self.header_bell(channel, cx);
        let more = self.guild_id.clone().filter(|_| channel.kind == ChannelKind::Thread).map(|guild_id| {
            let thread = channel.clone();
            ui::Button::new("header-thread-more").variant(ui::ButtonVariant::Toolbar).size(ui::ButtonSize::IconSm).icon(Glyph::More).tooltip_text("More").occlude()
                .on_mouse_down(gpui_kit::MouseButton::Left, cx.listener(move |this, e: &gpui_kit::MouseDownEvent, _, cx| this.open_thread_menu(thread.clone(), guild_id.clone(), e.position, cx)))
        });
        // Thread names are often whole sentences: the crumbs cap at 60% and truncate rather than push the tools off.
        let crumbs = ui::row()
            .max_w(gpui_kit::relative(0.6))
            .gap_0p5()
            .when_some(parent, |c, parent| c.child(parent).child(Icon::new(Glyph::ChevronRight).size(ui::ICON_SM).text_color(faint)))
            .child(here);
        let topic = channel.topic.clone().filter(|t| !t.trim().is_empty()).map(|topic| {
            let (menu, about, this) = (channel.clone(), channel.clone(), cx.entity());
            // Nothing here takes a left press, so the header still drags and zooms by it.
            let line = div()
                .id("header-topic-line")
                .flex_1()
                .min_w_0()
                .pl_3()
                .border_l_1()
                .border_color(palette::line_strong(cx))
                .text_size(ui::TEXT_SM)
                .text_color(palette::muted(cx))
                .child(self.header_topic(&topic, cx))
                .on_mouse_down(gpui_kit::MouseButton::Right, cx.listener(move |this, event: &gpui_kit::MouseDownEvent, _, cx| this.open_topic_menu(menu.clone(), event.position, cx)));
            ui::HoverCard::content(line, move |_, cx| this.update(cx, |this, cx| this.topic_card(&about, &topic, cx)))
        });
        let threads = (crate::panel::has_threads(channel) && self.guild_id.is_some()).then(|| {
            ui::Button::new("threads-button").variant(ui::ButtonVariant::Toolbar).size(ui::ButtonSize::IconSm).icon(Glyph::Thread).tooltip_text("Threads")
                .occlude()
                .toggled(self.panel_showing(|p| matches!(p, crate::RightPanel::Threads(_))))
                .on_click(cx.listener(|this, _, _, cx| this.toggle_threads_panel(cx)))
        });
        let pins = ui::Button::new("pins-button").variant(ui::ButtonVariant::Toolbar).size(ui::ButtonSize::IconSm).icon(Glyph::Pin).tooltip_text("Pinned Messages")
            .occlude()
            .toggled(self.panel_showing(|p| matches!(p, crate::RightPanel::Pins)))
            .on_click(cx.listener(|this, _, _, cx| this.toggle_pins_panel(cx)));
        let new_pins = self.pin_reads.unread(&channel.id);
        // lint-allow(custom-mark): ui::badged marks a face, and this is a toolbar button's corner
        let pins = div().relative().child(pins).when(new_pins, |d| d.child(div().absolute().top_1().right_1().child(ui::Badge::dot())));
        // Discord's two call buttons; hidden once we're in this DM's call (its window holds it), and while a
        // call goes on here without us (the Join pill takes their place).
        let join = self.dm_join_pill(channel, cx);
        let can_call = channel.kind == ChannelKind::Dm && join.is_none() && self.call.as_ref().is_none_or(|c| c.channel.id != channel.id);
        let calls = can_call.then(|| {
            let (voice, video) = (channel.clone(), channel.clone());
            let refused = self.call_refused(channel);
            [
                ui::Button::new("dm-voice-call").variant(ui::ButtonVariant::Toolbar).size(ui::ButtonSize::IconSm).icon(Glyph::Phone).tooltip_text(refused.unwrap_or("Start Voice Call")).disabled(refused.is_some()).occlude().on_click(cx.listener(move |this, e: &gpui_kit::ClickEvent, _, cx| this.start_dm_call_ringing(voice.clone(), false, !e.modifiers().shift, cx))),
                ui::Button::new("dm-video-call").variant(ui::ButtonVariant::Toolbar).size(ui::ButtonSize::IconSm).icon(Glyph::Video).tooltip_text(refused.unwrap_or("Start Video Call")).disabled(refused.is_some()).occlude().on_click(cx.listener(move |this, e: &gpui_kit::ClickEvent, _, cx| this.start_dm_call_ringing(video.clone(), true, !e.modifiers().shift, cx))),
            ]
        });
        let add_members = (channel.kind == ChannelKind::Dm).then(|| {
            let tip = if channel.raw_type == 3 { "Add Members" } else { "Add Friends to DM" };
            let from = channel.clone();
            ui::Button::new("dm-add-members").variant(ui::ButtonVariant::Toolbar).size(ui::ButtonSize::IconSm).icon(Glyph::GroupPlus).tooltip_text(tip).occlude().on_click(cx.listener(move |this, _, window, cx| this.open_group_picker(Some(from.clone()), window, cx)))
        });
        let members = self.members_toggle(channel, cx);
        // Whether the header was wide enough for the open search when last drawn; measured by the bar below.
        let roomy = window.use_keyed_state("header-roomy", cx, |_, _| true);
        let search = Some(self.channel_search(*roomy.read(cx), window, cx));
        // Occludes, like the composer: the feed scrolls under the header and must not take its hover or clicks.
        let bar = ui::row()
            .relative()
            .occlude()
            .h(px(HEADER_HEIGHT))
            .pl_2()
            .pr_2()
            .gap_2()
            // Drag area: every control inside it occludes it, or Windows' caption takes its clicks.
            .window_control_area(WindowControlArea::Drag)
            .child(crumbs)
            // The topic stretches; without one, a spacer keeps the tools at the far end.
            .child(topic.map_or_else(|| div().flex_1().min_w_0().into_any_element(), IntoElement::into_any_element))
            .child(ui::row().flex_none().gap_0p5().children(self.follow_button(channel, cx)).children(join).children(calls.into_iter().flatten()).children(threads).children(bell).children((channel.kind != ChannelKind::Forum).then_some(pins)).children(more).children(add_members).children(members).children(search))
            // The header always reaches the window's right edge, over the side panel too.
            // Only on Windows: an empty clearance would still take a gap and push the tools 8px off the panel's edge.
            .children((self.caption_width() > 0.).then(|| self.caption_clearance(true)))
            .child(self.header_room_probe(roomy, cx))
            .map(|bar| ui::drag_through(bar, Some(self.search_input.read(cx).focus_handle(cx))));
        ui::col().flex_none().child(bar).children(self.notice_bar(cx)).children(self.view_as_bar(cx))
    }

    // The header's search: open while the header has room, else the search box's icon alone until focused or filled.
    // Measures the header as it paints and redraws the main column only when the search's room flips.
    fn header_room_probe(&self, roomy: gpui_kit::Entity<bool>, cx: &mut Context<Self>) -> impl IntoElement {
        // Below this the open field would squeeze the channel name: the search folds to its icon.
        const ROOM_FOR_SEARCH: f32 = 820.;
        let this = cx.weak_entity();
        gpui_kit::canvas(
            move |bounds, _, cx| {
                let fits = f32::from(bounds.size.width) >= ROOM_FOR_SEARCH;
                if *roomy.read(cx) != fits {
                    roomy.update(cx, |r, _| *r = fits);
                    this.update(cx, |this, cx| this.redraw(crate::part::Column::Main, cx)).ok();
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0()
    }

    fn channel_search(&self, roomy: bool, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        // Closed it's the small box's icon alone: 10px padding either side of the 16px glyph.
        const CLOSED: f32 = 36.;
        const OPEN: f32 = 240.;
        // How far under the field the popover hangs.
        const SEARCH_POPOVER_TOP: f32 = 46.;
        let handle = self.search_input.read(cx).focus_handle(cx);
        let focused = handle.is_focused(window);
        let open = roomy || focused || !self.search_input.read(cx).value().is_empty();
        // (open when last drawn, how many times it has changed): the count keys the animation, so one change
        // plays once and later frames keep its end state.
        let state = window.use_keyed_state("search-open-state", cx, |_, _| (open, 0usize));
        let (was_open, changes) = *state.read(cx);
        if was_open != open {
            state.update(cx, |s, _| *s = (open, changes + 1));
        }
        let changes = state.read(cx).1;
        let hover = palette::hover(cx);
        let avatars = self.search_avatars(cx);
        let el = div()
            .id("search-field")
            .w(px(if open { OPEN } else { CLOSED }))
            // lint-allow(raw-margin): an optical 4px past the tool buttons, which the row's own gap_0p5 can't give one child
            .ml_1()
            .flex_none()
            .occlude()
            .squircle(RADIUS_MD)
            .child(
                ui::InputGroup::search_around("channel-search", Input::new(&self.search_input).text_size(ui::TEXT_SM).token(move |token, _, cx| crate::search_menu::render_token(token, &avatars, cx)), &handle)
                    .size(ui::InputSize::Sm)
                    .quiet(!open),
            )
            .capture_key_down(cx.listener(Self::on_search_key))
            // Before the field's own Tab, which indents nothing here and lets the window move focus on.
            .capture_action(cx.listener(|this, _: &gpui_kit::component::input::IndentInline, window, cx| this.on_search_tab(window, cx)))
            .capture_action(cx.listener(|_, _: &gpui_kit::component::input::OutdentInline, _, cx| cx.stop_propagation()))
            .when(!open, |d| {
                d.cursor_pointer().hover(move |s| s.bg(hover)).on_click(cx.listener(move |this, _, window, cx| {
                    window.focus(&handle, cx);
                    this.redraw(crate::part::Column::Main, cx);
                }))
            });
        let el = if changes == 0 {
            el.into_any_element()
        } else {
            let (from, to) = if open { (CLOSED, OPEN) } else { (OPEN, CLOSED) };
            el.with_animation(SharedString::from(format!("search-{changes}")), Animation::new(Duration::from_millis(150)).with_easing(gpui_kit::ease_out_quint()), move |el, t| el.w(px(from + (to - from) * t)))
                .into_any_element()
        };
        // The popover hangs from the field's right edge and rises from that corner.
        // Deferred and absolute, the popover lies outside this element's bounds, so mouse-down-out fires on a
        // press inside it too; its last drawn bounds let that press through instead of blurring and unmounting it.
        let popover_bounds = window.use_keyed_state("search-popover-bounds", cx, |_, _| None::<Bounds<Pixels>>);
        let popover = focused.then(|| self.search_popover(cx)).flatten().map(|card| {
            let bounds = popover_bounds.clone();
            let card = div().absolute().top(px(SEARCH_POPOVER_TOP)).right_0().on_children_prepainted(move |children, _, cx| bounds.update(cx, |b, _| *b = children.first().copied())).child(card);
            // lint-allow(raw-floating): hangs at absolute offsets from the field, not anchored; the card occludes itself.
            gpui_kit::deferred(ui::rise(card.transform_origin(ui::corner(true, false)), "search-popover-in", Duration::ZERO)).with_priority(2)
        });
        if popover.is_none() {
            popover_bounds.update(cx, |b, _| *b = None);
        }
        div()
            .relative()
            .flex_none()
            .on_mouse_down_out(cx.listener(move |_, _, window, cx| {
                let in_popover = popover_bounds.read(cx).is_some_and(|b| b.contains(&window.mouse_position()));
                if focused && !in_popover {
                    window.blur(cx);
                }
            }))
            .child(el)
            .children(popover)
            .into_any_element()
    }

    // The slashed bell: muted, or set to less than every message. A thread's opens its own menu, which holds its level.
    fn header_bell(&self, channel: &Channel, cx: &mut Context<Self>) -> Option<ui::Button> {
        let guild_id = self.guild_id.clone()?;
        let settings = self.settings_for(&guild_id);
        let thread = channel.thread.clone().filter(|_| channel.kind == ChannelKind::Thread);
        let muted = thread.as_ref().map_or_else(|| settings.channel_muted(&channel.id), |t| t.is_muted());
        let level_of = |id: &str| settings.channels.get(id).map_or(3, |c| c.notifications);
        let level = [channel.parent_id.as_deref().map_or(3, level_of), level_of(&channel.id)].into_iter().fold(settings.notifications, |up, own| crate::channel_menu::effective(own, up));
        // Thread member flags: 4 is only mentions, 8 nothing.
        let quiet = thread.as_ref().map_or(level != 0, |t| t.flags & (4 | 8) != 0);
        let glyph = if muted || quiet { Glyph::BellSlash } else { Glyph::Bell };
        let open = channel.clone();
        let bell = ui::Button::new("notify-button").variant(ui::ButtonVariant::Toolbar).size(ui::ButtonSize::IconSm).icon(glyph).tooltip_text("Notification Settings");
        // Shift+click mutes or unmutes without the menu, as Discord's does.
        Some(bell.occlude().on_mouse_down(gpui_kit::MouseButton::Left, cx.listener(move |this, e: &gpui_kit::MouseDownEvent, _, cx| {
            if thread.is_some() && e.modifiers.shift {
                this.mute_thread(&open.id, !muted, cx);
                return this.show_toast(if muted { "Thread unmuted" } else { "Thread muted" }, cx);
            }
            if thread.is_some() {
                return this.open_thread_notify_menu(open.id.clone(), e.position, cx);
            }
            if !e.modifiers.shift {
                return this.open_notify_menu(open.clone(), guild_id.clone(), e.position, cx);
            }
            this.patch_channel_override(guild_id.clone(), &open.id, serde_json::json!({ "muted": !muted }), cx);
            this.show_toast(if muted { "Channel unmuted" } else { "Channel muted" }, cx);
        })))
    }

    // The name's right-click: the channel's own menu, as in the channel list.
    fn open_header_menu(&mut self, channel: Channel, at: gpui_kit::Point<Pixels>, cx: &mut Context<Self>) {
        let Some(guild_id) = self.guild_id.clone() else { return };
        match channel.kind {
            ChannelKind::Thread => self.open_thread_menu(channel, guild_id, at, cx),
            _ => self.open_channel_menu(channel, guild_id, at, cx),
        }
    }

    // The topic's: the same with the topic to copy first.
    fn open_topic_menu(&mut self, channel: Channel, at: gpui_kit::Point<Pixels>, cx: &mut Context<Self>) {
        let copy = |topic: String| crate::menu::item("Copy Topic", move |this, _, cx| this.copy_text(topic.clone(), cx)).icon(Glyph::Copy).entry();
        self.open_live_menu(at, move |this, _| {
            let mut entries: Vec<_> = channel.topic.clone().map(copy).into_iter().collect();
            if let Some(guild_id) = &this.guild_id {
                entries.push(crate::menu::Entry::Separator);
                entries.extend(this.channel_menu(&channel, guild_id));
            }
            entries
        }, cx);
    }

    // The topic on one line, read against the tables the feed under it has already built.
    fn header_topic(&self, topic: &str, cx: &mut Context<Self>) -> Div {
        let messages = self.channel.as_ref().and_then(|c| self.feeds.get(&c.id)).map(|f| f.messages.clone()).unwrap_or_default();
        let ctx = self.row_context(&messages, None, false, COLUMN, cx);
        topic_line("header-topic", topic, f32::from(ui::TEXT_SM), &ctx)
    }

    fn topic_card(&self, channel: &Channel, topic: &str, cx: &mut Context<Self>) -> gpui_kit::AnyView {
        // The topic names channels of its own, so its lookups are its own too.
        let named = [Message { content: topic.to_owned(), ..Default::default() }];
        let ctx = self.row_context(&named, None, false, COLUMN, cx);
        cx.new(|_| TopicCard { channel: channel.clone(), topic: topic.to_owned(), ctx, scroll: Default::default() }).into()
    }
}

// The whole topic, on hovering its line in the header.
struct TopicCard {
    channel: Channel,
    topic: String,
    ctx: Rc<RowContext>,
    scroll: gpui_kit::ScrollHandle,
}

const TOPIC_WIDTH: f32 = 420.;
// The topic scrolls past this in its card.
const TOPIC_HEIGHT: f32 = 320.;

impl gpui_kit::Render for TopicCard {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("TopicCard");
        let text = ui::col().id("channel-topic").text_size(ui::TEXT_SM).line_height(gpui_kit::relative(ui::LEADING_BODY)).child(rich_text("channel-topic", &self.topic, f32::from(ui::TEXT_SM), &self.ctx, cx));
        let of = ui::row()
            .gap_1()
            .text_size(ui::TEXT_XS)
            .text_color(palette::muted(cx))
            .child(crate::sidebar::channel_glyph(&self.channel).size(ui::ICON_SM))
            .child(ui::line(self.channel.name.clone()));
        ui::PopoverContent::new(cx)
            .id("topic-card")
            .occlude()
            .w(px(TOPIC_WIDTH))
            .p_3()
            .gap_2()
            .child(of)
            .child(ui::col().max_h(px(TOPIC_HEIGHT)).child(ui::ScrollArea::new(text, &self.scroll)))
    }
}
