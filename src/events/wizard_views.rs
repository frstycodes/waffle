// The event wizard as it's drawn: where, what, a preview, then the link to share.
use super::*;
use crate::ui::Icon;

// The cover's height in its field, and the stepper's line weight.
const WIZARD_COVER_HEIGHT: f32 = 120.;
const STEP_LINE: f32 = 1.5;

impl Waffle {
    pub(super) fn event_wizard_dialog(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let w = self.events.wizard.as_ref()?;
        let (title, subtitle) = match (w.step, &w.occurrence) {
            (_, Some(_)) => ("Edit this Event", Some("Only this event in the series changes.")),
            (Step::Location, None) => ("Where is your event?", Some("So no one gets lost on where to go.")),
            (Step::Info, None) => ("What's your event about?", Some("Fill out the details of your event.")),
            (Step::Review, None) => ("Here's a preview of your event.", None),
            (Step::Success, None) => ("All set. Now share your event!", None),
        };
        let head = ui::row()
            .items_start()
            .gap_3()
            .child(
                ui::col().min_h_0()
                    .flex_1()
                    .gap_0p5()
                    .child(div().text_size(ui::TEXT_LG).line_height(ui::LINE_LG).font_weight(FontWeight::SEMIBOLD).text_color(palette::strong(cx)).child(title))
                    .children(subtitle.map(|s| div().text_size(ui::TEXT_SM).text_color(palette::muted(cx)).child(s))),
            )
            .child(ui::Button::new("event-wizard-close").variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::IconSm).icon(Glyph::X).tooltip_text("Close").on_click(cx.listener(|this, _, _, cx| this.close_event_layer(cx))));
        let problems = self.wizard_problems(cx);
        let step = match (w.step, w.occurrence.is_some()) {
            (_, true) => self.wizard_times_fields(w, &problems, window, cx),
            (Step::Location, false) => self.wizard_location(w, &problems, cx),
            (Step::Info, false) => self.wizard_info(w, &problems, window, cx),
            (Step::Review, false) => self.wizard_review(w, cx),
            (Step::Success, false) => wizard_success(w, cx),
        };
        let ok = problems.step_ok(if w.occurrence.is_some() { Step::Review } else { w.step });
        let body = ui::DialogContent::new()
            .child(head)
            .when(w.step != Step::Success && w.occurrence.is_none(), |d| d.child(stepper(w.step, cx)))
            .child(ui::DialogContent::scroll("event-wizard-fields", [step], window, cx))
            .when(w.step != Step::Success, |d| d.child(wizard_foot(w, ok, cx)));
        let backdrop = div().id("event-wizard-backdrop").absolute().inset_0().occlude().on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| this.close_event_layer(cx)));
        let made = (w.step == Step::Success).then(|| ui::Confetti::once(SharedString::from(format!("event-confetti-{}", w.form)), cx)).flatten();
        let dialog = ui::Dialog::modal(backdrop, ui::Dialog::new("event-wizard", WIZARD_WIDTH, body, window, cx), cx);
        Some(div().absolute().inset_0().child(dialog).children(made).into_any_element())
    }

    pub(super) fn wizard_location(&self, w: &Wizard, problems: &Problems, cx: &mut Context<Self>) -> AnyElement {
        let guild = self.event_guild(&w.guild_id);
        let community = guild.is_some_and(|g| g.features.iter().any(|f| f == "COMMUNITY"));
        let me = self.my_id();
        let options = [
            (ScheduledEvent::STAGE, Icon::new(Glyph::Stage), "Stage Channel", "Great for larger community audio events."),
            (ScheduledEvent::VOICE, Icon::new(Glyph::VolumeHigh), "Voice Channel", "Hang out with voice, video, screenshare, and Go Live."),
            (ScheduledEvent::EXTERNAL, Icon::new(Glyph::MapPoint), "Somewhere Else", "Text channel, external link, or in-person location."),
        ];
        let rows: Vec<AnyElement> = options.into_iter().filter(|(kind, ..)| *kind != ScheduledEvent::STAGE || community).map(|(kind, icon, name, hint)| {
            let on = w.entity_type == kind;
            let off = if on { None } else { guild.and_then(|g| kind_off(g, me, kind)) };
            let (empty, detail) = (off.is_some(), off.unwrap_or(hint));
            ui::pick_row_icon(SharedString::from(format!("event-kind-{kind}")), ui::RadioGroupItem::mark(on), icon, name, Some(detail.into()), cx)
                .disabled(empty || w.started)
                .on_click(cx.listener(move |this, _, _, cx| {
                    let first = this.events.wizard.as_ref().and_then(|w| this.event_guild(&w.guild_id)).and_then(|g| event_channels(g, this.my_id(), kind).first().map(|c| c.0.clone()));
                    this.set_wizard(cx, |w| {
                        if w.entity_type != kind {
                            w.channel_id = first;
                        }
                        w.entity_type = kind;
                    });
                }))
                .into_any_element()
        }).collect();
        let place: AnyElement = match w.entity_type {
            ScheduledEvent::EXTERNAL => {
                let focus = w.location.read(cx).focus_handle(cx);
                ui::Field::new("Enter a location", cx).child(ui::Input::new("event-location", Input::new(&w.location).appearance(false), &focus)).into_any_element()
            }
            kind => {
                let name = w.channel_id.as_deref().and_then(|c| guild?.channel(c)).map_or("Select a channel".to_owned(), |c| c.name.clone());
                let glyph = (kind == ScheduledEvent::VOICE).then_some(Glyph::VolumeHigh);
                let no_stage = community && kind == ScheduledEvent::VOICE && !guild.is_some_and(|g| g.channels.iter().any(is_stage));
                ui::Field::new("Select a channel", cx)
                    .when(no_stage, |f| f.child(ui::FieldDescription::new("Try using a Stage channel!", None, cx)))
                    .child(ui::Select::new("event-channel", glyph, name, false, cx).on_click(cx.listener(|this, _, window, cx| this.open_event_channel_menu(window, cx))))
                    .child(ui::FieldDescription::new("Events in private channels will only be visible to people who can access that channel.", None, cx))
                    .into_any_element()
            }
        };
        ui::col()
            .gap_3()
            .when(w.started, |d| d.child(ui::Alert::new(ui::Notice::Info, Glyph::Info, "Location", "You cannot edit the location type of an event after it starts.", cx)))
            .child(ui::col().gap_0p5().children(rows))
            .child(place)
            .when(w.step == Step::Location && w.entity_type == ScheduledEvent::EXTERNAL, |d| d.children(problems.location.filter(|_| !w.location.read(cx).value().is_empty()).map(|p| ui::FieldError::new(p, cx))))
            .into_any_element()
    }

    pub(super) fn wizard_info(&self, w: &Wizard, problems: &Problems, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let typed_topic = !w.topic.read(cx).value().trim().is_empty();
        let focus = w.topic.read(cx).focus_handle(cx);
        let topic_field = ui::Input::new("event-topic", Input::new(&w.topic).appearance(false), &focus).error(problems.topic.is_some() && typed_topic);
        let topic = ui::Field::new("Event Topic", cx).child(topic_field).children(problems.topic.filter(|_| typed_topic).map(|p| ui::FieldError::new(p, cx)));
        let (start_at, _) = self.wizard_times(cx);
        let day = start_at.map_or_else(|| Local::now().date_naive(), |s| s.with_timezone(&Local).date_naive());
        let frequency = ui::Field::new("Event Frequency", cx).child(ui::Select::new("event-frequency", Some(Glyph::Repeat), w.frequency.label(day), false, cx).on_click(cx.listener(|this, _, window, cx| this.open_frequency_menu(window, cx))));
        let focus = w.description.read(cx).focus_handle(cx);
        let length = w.description.read(cx).value().chars().count();
        let description = ui::Field::new("Description", cx)
            .child(ui::Textarea::new("event-description", Textarea::new(&w.description).appearance(false).px_0().text_size(ui::TEXT_SM), &focus).error(length > DESCRIPTION_MAX))
            .child(ui::FieldDescription::new("", Some(format!("{length} / {DESCRIPTION_MAX}").into()), cx));
        ui::col()
            .gap_3p5()
            .child(topic)
            .child(self.wizard_times_fields(w, problems, window, cx))
            .child(frequency)
            .child(description)
            .child(self.wizard_cover(w, cx))
            .into_any_element()
    }

    // Start Date and Start Time, then End Date and End Time for somewhere else, each pair's error under it.
    pub(super) fn wizard_times_fields(&self, w: &Wizard, problems: &Problems, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let pair = |a: AnyElement, b: AnyElement| ui::row().items_stretch().gap_3().child(div().flex_1().min_w_0().child(a)).child(div().flex_1().min_w_0().child(b));
        let start = pair(
            ui::Field::new("Start Date", cx).child(ui::DatePicker::date("event-start-date", &w.start_date, problems.start.is_some(), window, cx)).into_any_element(),
            ui::Field::new("Start Time", cx).child(ui::DatePicker::time("event-start-time", &w.start_time, problems.start.is_some(), window, cx)).into_any_element(),
        );
        let external = w.entity_type == ScheduledEvent::EXTERNAL;
        let toggle = (!external).then(|| {
            let (label, glyph) = if w.has_end { ("Remove end date and time", Glyph::X) } else { ("Add end date and time", Glyph::Plus) };
            ui::row().child(ui::Button::new("event-end-toggle").variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::Sm).icon(glyph).child(label).on_click(cx.listener(|this, _, window, cx| this.toggle_event_end(window, cx))))
        });
        let end = (external || w.has_end).then(|| {
            pair(
                ui::Field::new("End Date", cx).child(ui::DatePicker::date("event-end-date", &w.end_date, problems.end.is_some(), window, cx)).into_any_element(),
                ui::Field::new("End Time", cx).child(ui::DatePicker::time("event-end-time", &w.end_time, problems.end.is_some(), window, cx)).into_any_element(),
            )
        });
        ui::col()
            .gap_3p5()
            .child(start)
            .children(problems.start.map(|p| ui::FieldError::new(p, cx)))
            .children(end)
            .children(problems.end.map(|p| ui::FieldError::new(p, cx)))
            .children(toggle)
            .into_any_element()
    }

    // "Cover Image": Upload Cover Image, or the picked or current cover with Change Image and Remove Image.
    pub(super) fn wizard_cover(&self, w: &Wizard, cx: &mut Context<Self>) -> AnyElement {
        let kept = w.editing.as_deref().and_then(|id| self.scheduled_event(&w.guild_id, id)).and_then(|e| e.image.clone());
        let preview = ScheduledEvent { id: w.editing.clone().unwrap_or_default(), image: wizard_image(&w.cover, kept), ..Default::default() };
        let hint = ui::FieldDescription::new("We recommend an image that's at least 800px wide and 320px tall.", None, cx);
        let field = ui::Field::new("Cover Image", cx);
        let picked = match &w.cover {
            Cover::Picked { cut: Some(image), .. } => Some(ImageSource::from(image.clone())),
            _ => cover_source(&preview),
        };
        let Some(source) = picked else {
            let upload = ui::Button::new("event-cover-upload").variant(ui::ButtonVariant::Secondary).child(Icon::new(Glyph::Upload).size(ui::ICON_MD)).child("Upload Cover Image").on_click(cx.listener(|this, _, _, cx| this.pick_cover(cx)));
            return field.child(ui::row().items_stretch().child(upload)).child(hint).into_any_element();
        };
        let change = ui::Button::new("event-cover-change").variant(ui::ButtonVariant::Secondary).child("Change Image").on_click(cx.listener(|this, _, _, cx| this.pick_cover(cx)));
        let remove = ui::Button::new("event-cover-remove").variant(ui::ButtonVariant::Ghost).child("Remove Image").on_click(cx.listener(|this, _, _, cx| this.set_wizard(cx, |w| w.cover = Cover::Removed)));
        field
            .child(ui::media(source, ui::all(ui::RADIUS_MD)).w_full().h(px(WIZARD_COVER_HEIGHT)))
            .child(ui::row().items_stretch().gap_2().child(change).child(remove))
            .child(hint)
            .into_any_element()
    }

    pub(super) fn wizard_review(&self, w: &Wizard, cx: &mut Context<Self>) -> AnyElement {
        let (start, end) = self.wizard_times(cx);
        let external = w.entity_type == ScheduledEvent::EXTERNAL;
        let kept = w.editing.as_deref().and_then(|id| self.scheduled_event(&w.guild_id, id)).and_then(|e| e.image.clone());
        let preview = ScheduledEvent {
            id: w.editing.clone().unwrap_or_else(|| "preview".into()),
            image: wizard_image(&w.cover, kept),
            guild_id: w.guild_id.clone(),
            channel_id: if external { None } else { w.channel_id.clone() },
            creator_id: self.me.as_ref().map(|m| m.id.clone()),
            creator: self.me.clone(),
            name: w.topic.read(cx).value().trim().to_owned(),
            description: Some(w.description.read(cx).value().trim().to_owned()).filter(|d| !d.is_empty()),
            start: start.map(|s| s.to_rfc3339()).unwrap_or_default(),
            end: end.filter(|_| external || w.has_end).map(|e| e.to_rfc3339()),
            status: ScheduledEvent::SCHEDULED,
            entity_type: w.entity_type,
            location: external.then(|| w.location.read(cx).value().trim().to_owned()),
            recurrence: start.and_then(|s| w.frequency.rule(s, s.with_timezone(&Local).date_naive())),
            ..Default::default()
        };
        let channel = self.event_place(&preview);
        let note = match external {
            true => div().child("This event will auto start when it's time."),
            false => ui::row().items_stretch().flex_wrap().gap_1().child("When it's time, visit").child(div().font_weight(FontWeight::SEMIBOLD).text_color(palette::strong(cx)).child(format!("#{channel}"))).child("to start the event!"),
        };
        ui::col().gap_3().child(self.event_card(&preview, &Local::now(), false, cx)).child(note.text_size(ui::TEXT_SM).text_color(palette::muted(cx))).into_any_element()
    }
}

// Why an event can't be held in this kind of place: you may not make one there, or there's no such channel.
fn kind_off(guild: &Guild, me: &str, kind: u8) -> Option<&'static str> {
    if kind == ScheduledEvent::EXTERNAL {
        return (!guild.can(me, perm::CREATE_EVENTS | perm::MANAGE_EVENTS)).then_some(NOT_ALLOWED);
    }
    if !event_channels(guild, me, kind).is_empty() {
        return None;
    }
    let any = guild.channels.iter().any(|c| c.kind == discord::ChannelKind::Voice && is_stage(c) == (kind == ScheduledEvent::STAGE));
    Some(if any { NOT_ALLOWED } else { "There are no available channels." })
}

const NOT_ALLOWED: &str = "You do not have the required server or channel permission.";

// `.cm-stepper`: Location, Event Info, Review; done steps take a tick, the current one the accent.
// lint-allow(custom-component): ui::Tabs switches between views; this is a numbered progress of steps done, current and next
pub(super) fn stepper(step: Step, cx: &gpui_kit::App) -> AnyElement {
    let at = match step {
        Step::Location => 0,
        Step::Info => 1,
        _ => 2,
    };
    let items = ["Location", "Event Info", "Review"].into_iter().enumerate().map(|(i, label)| {
        let (done, current) = (i < at, i == at);
        let mark = ui::row()
            .size_5()
            .flex_none()
            .rounded_full()
            .justify_center()
            .text_size(ui::TEXT_XXS)
            .map(|d| match (done, current) {
                (true, _) => d.bg(palette::selected(cx)).text_color(palette::strong(cx)).child(Icon::new(Glyph::Checkmark).size(ui::ICON_XS)),
                (_, true) => d.bg(palette::accent()).text_color(palette::on_accent()).child((i + 1).to_string()),
                _ => d.border(px(STEP_LINE)).border_color(palette::line_strong(cx)).child((i + 1).to_string()),
            });
        let ink = if current { palette::strong(cx) } else if done { palette::muted(cx) } else { palette::faint(cx) };
        ui::row()
            .gap_1p5()
            .text_size(ui::TEXT_XS)
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(ink)
            .when(i > 0, |d| d.child(ui::Separator::new().color(palette::line_strong(cx)).w_5()))
            .child(mark)
            .child(label)
    });
    ui::row().gap_2().children(items).into_any_element()
}

pub(super) fn wizard_foot(w: &Wizard, ok: bool, cx: &mut Context<Waffle>) -> AnyElement {
    let primary = match (w.step, &w.editing) {
        _ if w.occurrence.is_some() => "Save Event",
        (Step::Review, Some(_)) => "Save Event",
        (Step::Review, None) => "Create Event",
        _ => "Next",
    };
    let occurrence = w.occurrence.is_some();
    let review = w.step == Step::Review || occurrence;
    let busy = w.busy.then_some(if w.editing.is_some() { "Saving…" } else { "Creating…" });
    ui::row()
        .gap_2()
        .when(w.step != Step::Location && !occurrence, |d| d.child(ui::Button::new("event-wizard-back").variant(ui::ButtonVariant::Secondary).child("Back").on_click(cx.listener(|this, _, _, cx| this.wizard_step(false, cx)))))
        .child(div().flex_1())
        .child(ui::Button::new("event-wizard-cancel").variant(ui::ButtonVariant::Secondary).child("Cancel").on_click(cx.listener(|this, _, _, cx| this.close_event_layer(cx))))
        .child(ui::Button::new("event-wizard-next").disabled(!ok || w.busy).loading(busy).child(primary).on_click(cx.listener(move |this, _, _, cx| match review {
            true => this.wizard_submit(cx),
            false => this.wizard_step(true, cx),
        })))
        .into_any_element()
}

pub(super) fn wizard_success(w: &Wizard, cx: &mut Context<Waffle>) -> AnyElement {
    let link = w.link.clone().unwrap_or_default();
    let field = ui::Input::frame(cx)
        .pr_1()
        .child(ui::line(link.clone()).flex_1().text_size(ui::TEXT_SM))
        .child(ui::Button::new("event-link-copy").child("Copy").on_click(cx.listener(move |this, _, _, cx| this.copy_event_link(link.clone(), cx))));
    ui::col()
        .gap_3()
        .child(div().text_color(palette::muted(cx)).child("Copy the event link below to invite people to your event. This also acts as a server invite link."))
        .child(field)
        .into_any_element()
}
