// What the events feature draws: the list, an event's card and details, and the Start dialog.
use crate::ui::{Icon, OnPress as _};
use super::*;

// The events list's tallest scroll, a card's cover height, an event's title size, the
// small people and repeat glyphs, and the Interested list's tallest scroll.
const LIST_HEIGHT: f32 = 560.;
const COVER_HEIGHT: f32 = 140.;
const TITLE_SIZE: f32 = 18.;
const COUNT_ICON: f32 = 13.;
const INTERESTED_HEIGHT: f32 = 360.;

// Rendering
impl Waffle {
    pub(crate) fn events_overlay(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut out = Vec::new();
        out.extend(self.events_list_dialog(window, cx));
        out.extend(self.event_details_dialog(window, cx));
        out.extend(self.event_wizard_dialog(window, cx));
        out.extend(self.start_event_dialog(window, cx));
        out
    }

    // The sidebar's top: what's live, then the Events row (shown when there's something to see or
    // you could add one).
    pub(crate) fn event_rows(&self, guild: &Guild, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let me = self.my_id();
        let count = upcoming_count(guild, me);
        let mut out: Vec<AnyElement> = self.live_card(guild, cx).into_iter().collect();
        if count == 0 && !can_create(guild, me) {
            return out;
        }
        let (gid, gid2) = (guild.id.clone(), guild.id.clone());
        let (unread, mentions) = self.events_unread(guild);
        let muted = self.settings_for(&guild.id).mute_scheduled_events;
        let state = crate::sidebar::RowState { selected: self.events.list.as_deref() == Some(guild.id.as_str()), unread, muted, strong: false };
        let row = crate::sidebar::channel_row(SharedString::from(format!("upcoming-events-{}", guild.id)), "events-row".into(), state, cx)
            .child(Icon::new(Glyph::Calendar).size(ui::ICON_XL).flex_none())
            .child(ui::line(events_title(count)).flex_1())
            .when(mentions > 0, |r| r.child(ui::Badge::count(mentions)))
            .on_mouse_down(MouseButton::Right, cx.listener(move |this, _, window, cx| this.open_events_row_menu(gid2.clone(), window, cx)))
            .on_click(cx.listener(move |this, _, _, cx| this.open_events(gid.clone(), cx)));
        out.push(ui::icon_area("upcoming-events", row).into_any_element());
        out
    }

    pub(super) fn events_list_dialog(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let guild_id = self.events.list.as_deref()?;
        let guild = self.event_guild(guild_id)?;
        let me = self.my_id();
        let events = listed(guild, me);
        let title = events_title(upcoming_count(guild, me));
        let gid = guild_id.to_owned();
        let create = can_create(guild, me).then(|| {
            ui::row().gap_3().child(ui::Separator::new().orientation(ui::Orientation::Vertical)).child(
                ui::Button::new("events-create").child(Icon::new(Glyph::Plus).size(ui::ICON_MD)).child("Create Event").on_click(cx.listener(move |this, _, window, cx| this.open_event_wizard(gid.clone(), None, window, cx))),
            )
        });
        let head = ui::row()
            .gap_2p5()
            .child(div().text_color(palette::muted(cx)).child(Icon::new(Glyph::Calendar).size(ui::ICON_XL)))
            .child(ui::line(title).flex_1().text_size(ui::TEXT_LG).line_height(ui::LINE_LG).font_weight(FontWeight::SEMIBOLD).text_color(palette::strong(cx)))
            .children(create)
            .child(ui::Button::new("events-close").variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::IconSm).icon(Glyph::X).tooltip_text("Close").on_click(cx.listener(|this, _, _, cx| this.close_event_layer(cx))));
        let now = Local::now();
        let body: AnyElement = match events.is_empty() {
            true => self.events_empty(guild, cx),
            // lint-allow(unvirtualized-list): one server's scheduled events, at most 100
            false => ui::col()
                .id("events-list")
                .max_h(px(LIST_HEIGHT))
                .overflow_y_scroll()
                .scroll_fade(ui::SCROLL_FADE)
                .gap_3()
                .children(events.into_iter().map(|e| self.event_card(e, &now, true, cx)))
                .into_any_element(),
        };
        let backdrop = div().id("events-backdrop").absolute().inset_0().occlude().on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| this.close_event_layer(cx)));
        Some(ui::Dialog::modal(backdrop, ui::Dialog::new("events", LIST_WIDTH, ui::DialogContent::new().child(head).child(body), window, cx), cx))
    }

    pub(super) fn events_empty(&self, guild: &Guild, cx: &mut Context<Self>) -> AnyElement {
        let gid = guild.id.clone();
        let roles = guild.can(self.my_id(), perm::MANAGE_ROLES).then(|| {
            let link = div()
                .id("events-roles-link")
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(palette::accent_ink(cx))
                .cursor_pointer()
                .hover(|s| s.underline())
                .child("Server Settings > Roles")
                .on_click(cx.listener(move |this, _, window, cx| this.open_roles_settings(gid.clone(), window, cx)));
            ui::row().items_stretch().max_w_80().text_center().flex_wrap().justify_center().gap_x_1().text_size(ui::TEXT_XS).text_color(palette::faint(cx)).child("You can give other people permission to create events in").child(link).child(".")
        });
        ui::Empty::new("events-empty", Mood::Idle, "There are no upcoming events.", "Schedule an event for any planned activity in your server.", cx).children(roles).into_any_element()
    }

    // One card (`.ev2`): when, who and how many; the name and two lines of description; where, and the actions.
    // `actions` off draws the wizard's preview.
    pub(super) fn event_card(&self, event: &ScheduledEvent, now: &DateTime<Local>, actions: bool, cx: &mut Context<Self>) -> AnyElement {
        let at = current(event, now.with_timezone(&Utc));
        let when = when(&at, now);
        let ink = phase_ink(when.phase, cx);
        let (strong, muted) = (palette::strong(cx), palette::muted(cx));
        let canceled = when.phase == Phase::Canceled;
        let cover = cover_source(event).map(|source| div().pb_1p5().child(ui::media(source, ui::all(ui::RADIUS_MD)).w_full().h(px(COVER_HEIGHT))));
        let head = ui::row()
            .items_start()
            .gap_2()
            .child(div().pt_px().text_color(ink).child(Icon::new(if canceled { Glyph::CalendarX } else { Glyph::Calendar }).size(ui::ICON_LG)))
            .child(when_column(&when, repeat_label(event), ink, cx))
            .when(actions && self.is_new_event(event), |d| d.child(ui::Badge::new("New")))
            .child(self.who(event, cx));
        let card = ui::col()
            .id(SharedString::from(format!("event-card-{}", event.id)))
            .gap_1p5()
            .p_4()
            .flex_none()
            .squircle(ui::RADIUS_LG)
            .bg(palette::surface(palette::Level::Page, cx))
            .border_1()
            .border_color(palette::line(cx))
            .children(cover)
            .child(head)
            .child(div().pt_0p5().text_size(px(TITLE_SIZE)).line_height(ui::LINE_LEAD).font_weight(FontWeight::SEMIBOLD).text_color(if canceled { muted } else { strong }).child(event.name.clone()))
            .children(event.description.as_deref().map(|d| description_view(&format!("event-card-md-{}", event.id), d, cx).max_h_10().overflow_hidden()))
            .children(self.event_speakers(event, cx))
            .child(self.card_foot(event, actions, cx));
        if !actions {
            return card.into_any_element();
        }
        let (g, e) = (event.guild_id.clone(), event.id.clone());
        let (g2, e2) = (g.clone(), e.clone());
        let hover = palette::line_strong(cx);
        let card = card.on_mouse_down(MouseButton::Right, cx.listener(move |this, _, window, cx| {
            cx.stop_propagation();
            this.open_event_menu(g2.clone(), e2.clone(), window, cx);
        }));
        card.cursor_pointer().hover(move |s| s.border_color(hover)).on_click(cx.listener(move |this, _, _, cx| this.open_event_details(g.clone(), e.clone(), cx))).into_any_element()
    }

    // The creator's avatar and the Interested count, with the tooltip naming both.
    pub(super) fn who(&self, event: &ScheduledEvent, cx: &mut Context<Self>) -> AnyElement {
        let creator = self.event_creator(event, cx);
        let count = self.interested_now(event);
        let tip = match &creator {
            Some(user) => format!("Created by {} · {}", user.name, interested_label(count)),
            None => interested_label(count),
        };
        ui::row()
            .id(SharedString::from(format!("event-who-{}", event.id)))
            .flex_none()
            .h_5()
            .gap_1()
            .text_size(ui::TEXT_XS)
            .text_color(palette::muted(cx))
            .children(creator.map(|u| div().pr_1().child(ui::Avatar::new(u.avatar, 20.))))
            .child(Icon::new(Glyph::Users).size(px(COUNT_ICON)))
            .child(count.to_string())
            .tooltip(move |window, cx| ui::Tooltip::new(tip.clone()).build(window, cx))
            .into_any_element()
    }

    pub(super) fn card_foot(&self, event: &ScheduledEvent, actions: bool, cx: &mut Context<Self>) -> AnyElement {
        div()
            .pt_1p5()
            .child(
                ui::row()
                    .pt_3()
                    .border_t_1()
                    .border_color(palette::line(cx))
                    .gap_2()
                    .child(self.event_location(event, actions, cx))
                    .when(actions, |d| d.children(self.event_actions(event, true, cx))),
            )
            .into_any_element()
    }

    // The channel (opens it) or the place (a link opens in the browser).
    pub(super) fn event_location(&self, event: &ScheduledEvent, live: bool, cx: &mut Context<Self>) -> AnyElement {
        let channel = event.channel_id.as_deref().and_then(|c| self.event_guild(&event.guild_id)?.channel(c)).cloned();
        let icon = match &channel {
            Some(c) => crate::sidebar::channel_glyph(c),
            None => Icon::new(Glyph::MapPoint),
        };
        let place = self.event_place(event);
        let link = place.starts_with("http://") || place.starts_with("https://");
        let text = palette::text(cx);
        let locked = channel.as_ref().is_some_and(|c| !self.may_join(c));
        ui::row()
            .id(SharedString::from(format!("event-place-{}", event.id)))
            .when(live && locked, |d| d.tooltip(|window, cx| ui::Tooltip::new("Missing permission to connect.").build(window, cx)))
            .flex_1()
            .gap_1p5()
            .text_size(ui::TEXT_SM)
            .text_color(text)
            .child(div().flex_none().text_color(palette::muted(cx)).child(icon.size(ui::ICON_LG)))
            .child(ui::line(place.clone()))
            .when(live && (channel.is_some() || link), |d| {
                d.cursor_pointer().hover(|s| s.underline()).on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    match channel.clone() {
                        Some(c) => {
                            this.leave_events();
                            this.open_channel(c, window, cx);
                        }
                        None => crate::link_preview::open_web(&place, cx),
                    }
                }))
            })
            .into_any_element()
    }

    // The footer's buttons (`428978.Zq`): more, then Interested, Start, Join or End Event as the state allows.
    pub(super) fn event_actions(&self, event: &ScheduledEvent, more: bool, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let manage = self.may_manage(event);
        let (active, canceled) = (event.status == ScheduledEvent::ACTIVE, event.status == ScheduledEvent::CANCELED);
        let external = event.entity_type == ScheduledEvent::EXTERNAL;
        let key = |part: &str| SharedString::from(format!("event-{part}-{}-{}", event.id, more));
        let ids = || (event.guild_id.clone(), event.id.clone());
        if self.previewing(Some(&event.guild_id)) {
            return vec![self.join_previewed_button("event-join-server", cx).into_any_element()];
        }
        let mut out: Vec<AnyElement> = Vec::new();
        if more {
            let (g, e) = ids();
            out.push(
                ui::Button::new(key("more")).variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::IconSm).icon(Glyph::MoreVertical).tooltip_text("More event options")
                    .on_press(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.open_event_menu(g.clone(), e.clone(), window, cx);
                    }))
                    .into_any_element(),
            );
        }
        if canceled {
            return out;
        }
        if more {
            let (shared, copied) = (event.clone(), self.events.copied.as_ref() == Some(&event.id));
            let (glyph, tip) = if copied { (Glyph::Checkmark, "Copied") } else { (Glyph::Link, "Copy Link") };
            out.push(
                ui::Button::new(key("link")).variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::IconSm).icon(glyph).tooltip_text(tip)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.share_event(&shared, window, cx);
                    }))
                    .into_any_element(),
            );
        }
        if !active {
            let (g, e) = ids();
            let series = event.recurrence.is_some();
            let next = series.then(|| next_occurrence(event, Utc::now())).flatten();
            let on = next.as_ref().map_or(event.me_interested, |o| self.occurrence_interested(event, &o.recurrence_id));
            out.push(
                ui::Button::new(key("interested")).variant(ui::ButtonVariant::Secondary)
                    .toggled(on)
                    .child(Icon::new(if on { Glyph::BellRinging } else { Glyph::Bell }).size(ui::ICON_MD))
                    .child("Interested")
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        match series {
                            true => this.open_series_interested(g.clone(), e.clone(), window, cx),
                            false => this.toggle_interested(g.clone(), e.clone(), cx),
                        }
                    }))
                    .into_any_element(),
            );
        }
        if !active && manage && within_start_window(event, Utc::now()) {
            let (g, e) = ids();
            out.push(
                ui::Button::new(key("start"))
                    .child("Start")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.open_start_event(g.clone(), e.clone(), cx);
                    }))
                    .into_any_element(),
            );
        }
        let channel = event.channel_id.as_deref().and_then(|c| self.event_guild(&event.guild_id)?.channel(c)).cloned();
        if let Some(channel) = channel.filter(|_| active && !external) {
            let joined = self.call.as_ref().is_some_and(|c| c.channel.id == channel.id);
            let locked = !joined && !self.may_join(&channel);
            let label = match (joined, is_stage(&channel)) {
                _ if locked => "Channel Locked",
                (true, _) => "Go To Channel",
                (false, true) => "Listen In",
                (false, false) => "Join",
            };
            out.push(
                ui::Button::new(key("join"))
                    .disabled(locked)
                    .child(label)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.leave_events();
                        match joined {
                            true => this.open_channel(channel.clone(), window, cx),
                            false => this.join_voice(channel.clone(), cx),
                        }
                    }))
                    .into_any_element(),
            );
        }
        if active && external && manage {
            let (g, e) = ids();
            out.push(
                ui::Button::new(key("end")).variant(ui::ButtonVariant::Secondary)
                    .child("End Event")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.confirm_end_event(g.clone(), e.clone(), cx);
                    }))
                    .into_any_element(),
            );
        }
        out
    }

    pub(super) fn event_details_dialog(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let details = self.events.details.as_ref()?;
        let event = self.scheduled_event(&details.guild_id, &details.event_id)?;
        let cover = cover_source(event).map(|source| ui::media(source, ui::all(ui::RADIUS_LG)).w_full().h_40());
        let head = ui::row()
            .items_start()
            .gap_3()
            .child(div().flex_1().min_w_0().text_size(ui::TEXT_LG).line_height(ui::LINE_LG).font_weight(FontWeight::SEMIBOLD).text_color(palette::strong(cx)).child(event.name.clone()))
            .child(ui::Button::new("event-details-close").variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::IconSm).icon(Glyph::X).tooltip_text("Close").on_click(cx.listener(|this, _, _, cx| this.close_event_layer(cx))));
        let items = [ui::Tab::new("Event Info"), ui::Tab::new(format!("{} Interested", self.interested_now(event)))];
        let this = cx.entity().downgrade();
        let tabs = ui::Tabs::new("event-details-tabs").variant(ui::TabsVariant::Line).tabs(&items).value(details.tab).on_value_change(move |i, _, cx| {
            this.update(cx, |this, cx| this.set_details_tab(i, cx)).ok();
        });
        let body = match details.tab {
            0 => self.event_info(event, cx),
            _ => self.interested_list(event, details.users.as_ref(), cx),
        };
        let foot = ui::row().justify_end().gap_2().children(self.event_actions(event, true, cx));
        let body = ui::DialogContent::new().children(cover).child(head).child(tabs).child(body).child(foot);
        let backdrop = div().id("event-details-backdrop").absolute().inset_0().occlude().on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| this.close_event_layer(cx)));
        Some(ui::Dialog::modal(backdrop, ui::Dialog::new("event-details", DETAILS_WIDTH, body, window, cx), cx))
    }

    pub(super) fn event_info(&self, event: &ScheduledEvent, cx: &mut Context<Self>) -> AnyElement {
        let now = Local::now();
        let at = current(event, Utc::now());
        let when = when(&at, &now);
        let ink = phase_ink(when.phase, cx);
        let (start, end) = (parse_time(&at.start).map(|t| t.with_timezone(&Local)), at.end.as_deref().and_then(parse_time).map(|t| t.with_timezone(&Local)));
        let dates = start.map(|s| range_line(&s, end.as_ref(), &now)).unwrap_or_default();
        let location = self.event_location(event, true, cx);
        let fact = |icon: AnyElement, text: String| ui::row().gap_2p5().child(ui::row().items_stretch().flex_none().w_5().justify_center().text_color(palette::muted(cx)).child(icon)).child(div().min_w_0().child(text));
        let creator = self.event_creator(event, cx);
        ui::col()
            .gap_3()
            .child(ui::row().items_start().gap_2().child(div().pt_px().text_color(ink).child(Icon::new(Glyph::Calendar).size(ui::ICON_LG))).child(when_column(&when, repeat_label(event), ink, cx)))
            .children(event.description.as_deref().map(|d| description_view(&format!("event-info-md-{}", event.id), d, cx)))
            .child(
                ui::col()
                    .gap_2()
                    .text_size(ui::TEXT_SM)
                    .text_color(palette::text(cx))
                    .child(fact(Icon::new(Glyph::Clock).size(ui::ICON_LG).into_any_element(), dates))
                    .child(ui::row().items_stretch().child(location))
                    .children(creator.map(|u| fact(ui::Avatar::new(u.avatar.clone(), 20.).into_any_element(), format!("Created by {}", u.name))))
                    .child(fact(Icon::new(Glyph::Users).size(ui::ICON_LG).into_any_element(), interested_label(self.interested_now(event)))),
            )
            .children(self.event_speakers(event, cx))
            .children(self.occurrence_rows(event, cx))
            .into_any_element()
    }

    // A series' next occurrences, each with its menu; canceled ones stay, marked, so they can be restored.
    pub(super) fn occurrence_rows(&self, event: &ScheduledEvent, cx: &mut Context<Self>) -> Option<AnyElement> {
        let list = occurrences(event, Utc::now(), OCCURRENCES_SHOWN);
        if list.is_empty() {
            return None;
        }
        let now = Local::now();
        let rows = list.into_iter().map(|o| {
            let (g, e, r) = (event.guild_id.clone(), event.id.clone(), o.recurrence_id.clone());
            let start = o.start.with_timezone(&Local);
            let interested = !o.canceled && self.occurrence_interested(event, &o.recurrence_id);
            let more = ui::Button::new(SharedString::from(format!("event-occurrence-more-{}", o.recurrence_id))).variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::IconSm).icon(Glyph::MoreVertical).tooltip_text("More event options").on_press(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.open_occurrence_menu(g.clone(), e.clone(), r.clone(), window, cx);
            }));
            ui::row()
                .gap_2p5()
                .py_1()
                .child(div().flex_none().text_color(if o.canceled { palette::danger_ink(cx) } else { palette::muted(cx) }).child(Icon::new(if o.canceled { Glyph::CalendarX } else { Glyph::Calendar }).size(ui::ICON_MD)))
                .child(ui::line(date_line(&start, &now)).flex_1().text_color(if o.canceled { palette::muted(cx) } else { palette::text(cx) }).when(o.canceled, |d| d.line_through()))
                .when(o.canceled, |d| d.child(div().flex_none().text_size(ui::TEXT_XS).font_weight(FontWeight::SEMIBOLD).text_color(palette::danger_ink(cx)).child("Canceled")))
                .when(interested, |d| d.child(div().flex_none().text_color(palette::accent_ink(cx)).child(Icon::new(Glyph::BellRinging).size(ui::ICON_SM))))
                .when(!o.canceled, |d| {
                    let count = self.date_interested(event, &o.recurrence_id);
                    d.child(
                        ui::row().id(SharedString::from(format!("event-occurrence-count-{}", o.recurrence_id))).flex_none().gap_1().text_size(ui::TEXT_XS).text_color(palette::muted(cx)).child(Icon::new(Glyph::Users).size(px(COUNT_ICON))).child(count.to_string())
                            .tooltip(move |window, cx| ui::Tooltip::new(interested_label(count)).build(window, cx)),
                    )
                })
                .child(more)
        });
        let head = div().text_size(ui::TEXT_XS).font_weight(FontWeight::MEDIUM).text_color(palette::muted(cx)).child("Events in this series");
        Some(ui::col().gap_0p5().pt_1().child(head).children(rows).into_any_element())
    }

    pub(super) fn interested_list(&self, event: &ScheduledEvent, users: Option<&Result<Vec<User>, String>>, cx: &mut Context<Self>) -> AnyElement {
        let note = |text: String| div().py_6().text_center().text_color(palette::muted(cx)).child(text).into_any_element();
        let users = match users {
            None => return ui::col().gap_2().children((0..3).map(|i| ui::Skeleton::new(SharedString::from(format!("event-user-skeleton-{i}"))).radius(ui::RADIUS_SM).h_9())).into_any_element(),
            Some(Err(_)) => return note("We are having problems looking up who is interested in this event. Please try again later.".into()),
            Some(Ok(users)) if users.is_empty() => return note("No one's interested in this event yet.".into()),
            Some(Ok(users)) => users,
        };
        let more = (event.interested as usize).saturating_sub(users.len());
        let rows = users.iter().map(|u| {
            let user = u.clone();
            ui::Item::new(SharedString::from(format!("event-interested-{}", u.id)), u.name.clone(), cx)
                .lead(ui::Avatar::new(u.avatar.clone(), ui::AVATAR_LG))
                .on_click(cx.listener(move |this, _, window, cx| this.open_profile(user.clone(), window.mouse_position(), cx)))
        });
        ui::col()
            .id("event-interested")
            .max_h(px(INTERESTED_HEIGHT))
            .overflow_y_scroll()
            .scroll_fade(ui::SCROLL_FADE)
            .gap_0p5()
            .children(rows)
            .when(more > 0, |d| d.child(div().px_2().pt_2().text_size(ui::TEXT_XS).text_color(palette::muted(cx)).child(schedule::more_interested(more))))
            .into_any_element()
    }

    // How many are interested in what the card shows: the event, or a series' next date.
    fn interested_now(&self, event: &ScheduledEvent) -> u32 {
        let next = (event.recurrence.is_some() && event.status == ScheduledEvent::SCHEDULED).then(|| next_occurrence(event, Utc::now())).flatten();
        next.map_or(event.interested, |o| self.date_interested(event, &o.recurrence_id))
    }

    pub(super) fn may_join(&self, channel: &discord::Channel) -> bool {
        self.can_in(&channel.id, perm::CONNECT)
    }

    fn event_speakers(&self, event: &ScheduledEvent, cx: &App) -> Option<AnyElement> {
        if event.status != ScheduledEvent::ACTIVE || event.entity_type != ScheduledEvent::STAGE {
            return None;
        }
        super::live_card::speakers(self.event_guild(&event.guild_id)?, event.channel_id.as_deref()?, palette::surface(palette::Level::Page, cx), cx)
    }

    pub(super) fn start_event_dialog(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let start = self.events.start.as_ref()?;
        let event = self.scheduled_event(&start.guild_id, &start.event_id)?;
        let public = self.event_guild(&event.guild_id).is_some_and(|g| is_public(g, event));
        let notify = (event.entity_type == ScheduledEvent::STAGE).then(|| {
            let mark = ui::Checkbox::mark(if start.notify { ui::Check::On } else { ui::Check::Off });
            ui::pick_row("event-start-notify", mark, "Notify @everyone", None, cx).on_click(cx.listener(|this, _, _, cx| {
                if let Some(start) = this.events.start.as_mut() {
                    start.notify = !start.notify;
                }
                this.redraw_overlays(cx);
            }))
        });
        let foot = ui::row().items_stretch()
            .justify_end()
            .gap_2()
            .child(ui::Button::new("event-start-cancel").variant(ui::ButtonVariant::Secondary).child("Cancel").on_click(cx.listener(|this, _, _, cx| this.close_event_layer(cx))))
            .child(ui::Button::new("event-start-go").child("Start Event").on_click(cx.listener(|this, _, _, cx| this.start_event(cx))));
        let body = ui::DialogContent::new()
            .child(div().text_size(ui::TEXT_LG).line_height(ui::LINE_LG).font_weight(FontWeight::SEMIBOLD).text_color(palette::strong(cx)).child(event.name.clone()))
            .child(div().text_color(palette::muted(cx)).child(format!("You are about to start this {} event", if public { "Public" } else { "Private" })))
            .children(notify)
            .child(foot);
        let backdrop = div().id("event-start-backdrop").absolute().inset_0().occlude().on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| this.close_event_layer(cx)));
        Some(ui::Dialog::modal(backdrop, ui::Dialog::new("event-start", 420., body, window, cx), cx))
    }
}

// A description as Discord renders it: markdown, line breaks kept, custom emoji as images (the profile bio's way).
pub(super) fn description_view(id: &str, text: &str, cx: &App) -> gpui_kit::Div {
    let view = crate::link_preview::markdown(SharedString::from(id.to_owned()), crate::chat::inline_emoji(&crate::chat::discord_breaks(text)));
    div().min_w_0().text_size(ui::TEXT_SM).line_height(ui::LINE_SM).text_color(palette::text(cx)).child(view)
}

// The status line's column: the coloured lead and the rest on one line, the repeat under it.
pub(super) fn when_column(when: &When, repeat: Option<String>, ink: Hsla, cx: &gpui_kit::App) -> AnyElement {
    let muted = palette::muted(cx);
    let line = ui::row().items_stretch()
        .flex_wrap()
        .gap_1()
        .children(when.lead.clone().map(|lead| div().font_weight(FontWeight::SEMIBOLD).text_color(ink).child(lead)))
        .when(when.lead.is_some() && when.rest.is_some(), |d| d.child("·"))
        .children(when.rest.clone());
    ui::col().min_h_0()
        .flex_1()
        .text_size(ui::TEXT_SM)
        .line_height(ui::LINE_SM)
        .text_color(muted)
        .child(line)
        .children(repeat.map(|r| ui::row().gap_1().text_size(ui::TEXT_XS).line_height(ui::LINE_DETAIL).child(Icon::new(Glyph::Repeat).size(px(COUNT_ICON))).child(r)))
        .into_any_element()
}
