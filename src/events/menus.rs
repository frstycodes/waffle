// An event's menus: from its card, and from one date of a series.
use super::*;

impl Waffle {
    pub(super) fn event_menu(&self, guild_id: &str, event_id: &str) -> Vec<Entry> {
        let Some(event) = self.scheduled_event(guild_id, event_id) else { return Vec::new() };
        let manage = self.may_manage(event);
        let (active, canceled) = (event.status == ScheduledEvent::ACTIVE, event.status == ScheduledEvent::CANCELED);
        let ids = || (guild_id.to_owned(), event_id.to_owned());
        let mut out = Vec::new();
        if !active {
            let calendar = |label: &'static str, glyph: Glyph, kind: Calendar| {
                let (g, e) = ids();
                item(label, move |this, _, cx| this.add_to_calendar(&g, &e, kind, cx)).icon(glyph).entry()
            };
            out.push(submenu("Add to Calendar", vec![calendar("Google", Glyph::Open, Calendar::Google), calendar("Download ICS", Glyph::Download, Calendar::Ics), calendar("Outlook", Glyph::Open, Calendar::Outlook), calendar("Yahoo", Glyph::Open, Calendar::Yahoo)]).icon(Glyph::CalendarAdd).entry());
        }
        if manage && !active && !canceled {
            let (g, e) = ids();
            out.push(item("Start Event", move |this, _, cx| this.open_start_event(g.clone(), e.clone(), cx)).icon(Glyph::Play).entry());
        }
        // A series' items split into this (the next occurrence) and all of it.
        let next = event.recurrence.as_ref().and_then(|_| next_occurrence(event, Utc::now())).map(|o| o.recurrence_id);
        let next_id = next.clone();
        if manage && !canceled {
            let (g, e) = ids();
            let all = item(if next.is_some() { "Edit all Events in this Series" } else { "Edit Event" }, move |this, window, cx| this.open_event_wizard(g.clone(), Some(e.clone()), window, cx));
            out.push(match next.clone() {
                Some(occurrence) => {
                    let (g, e) = ids();
                    let this_one = item("Edit this Event", move |this, window, cx| this.open_occurrence_editor(g.clone(), e.clone(), occurrence.clone(), window, cx)).entry();
                    submenu("Edit Event", vec![this_one, all.entry()]).icon(Glyph::Pen).entry()
                }
                None => all.icon(Glyph::Pen).entry(),
            });
        }
        let link = event_link(event);
        let copy_all = item(if next.is_some() { "Copy Link for all Events" } else { "Copy Event Link" }, move |this, _, cx| this.copy_event_link(link.clone(), cx));
        out.push(match next.clone() {
            Some(occurrence) => {
                let link = occurrence_link(event, &occurrence);
                let only = item("Copy Link for Only this Event", move |this, _, cx| this.copy_event_link(link.clone(), cx)).entry();
                submenu("Copy Event Link", vec![only, copy_all.entry()]).icon(Glyph::Link).entry()
            }
            None => copy_all.icon(Glyph::Link).entry(),
        });
        if manage && !active && !canceled {
            let (g, e) = ids();
            out.push(Entry::Separator);
            let all = item(if next.is_some() { "Cancel all Events in this Series" } else { "Cancel Event" }, move |this, _, cx| this.confirm_cancel_event(g.clone(), e.clone(), cx)).danger();
            out.push(match next {
                Some(occurrence) => {
                    let (g, e) = ids();
                    let this_one = item("Cancel this Event", move |this, _, cx| this.confirm_cancel_occurrence(g.clone(), e.clone(), occurrence.clone(), cx)).danger().entry();
                    submenu("Cancel Event", vec![this_one, all.entry()]).danger().icon(Glyph::CalendarX).entry()
                }
                None => all.icon(Glyph::CalendarX).entry(),
            });
        }
        if manage && active && event.entity_type != ScheduledEvent::EXTERNAL {
            let (g, e) = ids();
            out.push(Entry::Separator);
            out.push(item("End Event", move |this, _, cx| this.confirm_end_event(g.clone(), e.clone(), cx)).danger().icon(Glyph::CalendarX).entry());
        }
        if let Some(creator) = event.creator_id.clone().filter(|id| id != self.my_id()) {
            let user = event.creator.clone().unwrap_or(User { id: creator, ..User::default() });
            let (g, e) = ids();
            out.push(Entry::Separator);
            out.push(item("Report Event", move |this, _, cx| this.open_report(crate::report::ReportTarget::Event { creator: Box::new(user.clone()), guild_id: g.clone(), event_id: e.clone() }, cx)).danger().icon(Glyph::Flag).entry());
        }
        out.extend(self.event_ids(event, next_id));
        out
    }

    // The cover's link, and in developer mode the ids: the event's, and the date's it stands at.
    fn event_ids(&self, event: &ScheduledEvent, recurrence_id: Option<String>) -> Vec<Entry> {
        let copy = |label: &'static str, text: String, glyph: Glyph| item(label, move |this: &mut Waffle, _, cx| this.copy_text(text.clone(), cx)).icon(glyph).entry();
        let mut out = Vec::new();
        out.extend(event.image.as_ref().map(|hash| copy("Copy Image Link", format!("https://cdn.discordapp.com/guild-events/{}/{hash}?size=2048", event.id), Glyph::Link)));
        if self.developer_mode {
            out.push(copy("Copy Event ID", event.id.clone(), Glyph::Id));
            out.extend(recurrence_id.map(|id| copy("Copy Recurrence ID", id, Glyph::Id)));
        }
        if !out.is_empty() {
            out.insert(0, Entry::Separator);
        }
        out
    }

    // An occurrence row's menu (`924037` on a recurrence): edit or cancel this one, Restore a canceled one,
    // its link, and its Interested.
    pub(super) fn occurrence_menu(&self, guild_id: &str, event_id: &str, recurrence_id: &str) -> Vec<Entry> {
        let Some(event) = self.scheduled_event(guild_id, event_id) else { return Vec::new() };
        let Some(occurrence) = occurrences(event, Utc::now(), usize::MAX).into_iter().find(|o| o.recurrence_id == recurrence_id) else { return Vec::new() };
        let manage = self.may_manage(event) && event.status != ScheduledEvent::CANCELED;
        let ids = || (guild_id.to_owned(), event_id.to_owned(), recurrence_id.to_owned());
        let mut out = Vec::new();
        if manage && !occurrence.canceled {
            let (g, e, r) = ids();
            out.push(item("Edit this Event", move |this, window, cx| this.open_occurrence_editor(g.clone(), e.clone(), r.clone(), window, cx)).icon(Glyph::Pen).entry());
        }
        if manage && occurrence.canceled {
            let (g, e, r) = ids();
            out.push(item("Restore Event", move |this, _, cx| this.restore_occurrence(&g, &e, &r, cx)).icon(Glyph::Calendar).entry());
        }
        let link = occurrence_link(event, recurrence_id);
        out.push(item("Copy Event Link", move |this, _, cx| this.copy_event_link(link.clone(), cx)).icon(Glyph::Link).entry());
        if !occurrence.canceled {
            let label = if self.occurrence_interested(event, recurrence_id) { "Mark as Not Interested" } else { "Mark as Interested" };
            out.push(submenu(label, self.interested_entries(guild_id, event_id, Some(recurrence_id))).icon(Glyph::Bell).entry());
        }
        if manage && !occurrence.canceled {
            let (g, e, r) = ids();
            out.push(Entry::Separator);
            out.push(item("Cancel this Event", move |this, _, cx| this.confirm_cancel_occurrence(g.clone(), e.clone(), r.clone(), cx)).danger().icon(Glyph::CalendarX).entry());
        }
        out.extend(self.event_ids(event, Some(recurrence_id.to_owned())));
        out
    }

    pub(super) fn open_occurrence_menu(&mut self, guild_id: String, event_id: String, recurrence_id: String, window: &mut Window, cx: &mut Context<Self>) {
        let at = window.mouse_position();
        self.open_live_menu(at, move |this, _| this.occurrence_menu(&guild_id, &event_id, &recurrence_id), cx);
    }

    pub(super) fn open_event_menu(&mut self, guild_id: String, event_id: String, window: &mut Window, cx: &mut Context<Self>) {
        let at = window.mouse_position();
        self.open_live_menu(at, move |this, _| this.event_menu(&guild_id, &event_id), cx);
    }
}
