//! Your own status: the one you chose and until when, the one you show while away, and what goes out for it.
use chrono::{DateTime, Local, Utc};
use gpui_kit::Context;
use serde_json::Value;

use crate::{
    Waffle,
    discord::{CustomStatus, Emoji, Guild, Status},
    part::Column,
    settings::proto::status::{StatusSettings, afk_timeout},
};

pub(crate) type ChosenStatus = (Status, Option<DateTime<Utc>>);

// The status to go back to once `refused` wasn't saved; None when something newer took its place. One that ran out
// meanwhile is Online.
fn after_refusal(now_chosen: ChosenStatus, refused: ChosenStatus, before: ChosenStatus, now: DateTime<Utc>) -> Option<ChosenStatus> {
    let ran_out = before.1.is_some_and(|end| end <= now);
    (now_chosen == refused).then_some(if ran_out { (Status::Online, None) } else { before })
}

impl Waffle {
    // The status you show: Idle in place of Online while you're away.
    pub(crate) fn live_status(&self) -> Status {
        match self.my_status {
            Status::Online if self.idle.is_idle() => Status::Idle,
            chosen => chosen,
        }
    }

    pub(crate) fn publish_presence(&self) {
        let Some(client) = &self.client else { return };
        // Invisible shows nothing of what you're doing.
        let activities = if self.my_status == Status::Offline { Vec::new() } else { self.presence_activities() };
        client.send_presence(self.live_status(), self.idle.since(), self.idle.is_afk(), activities);
    }

    // `minutes` None keeps it until changed.
    pub(crate) fn choose_status(&mut self, status: Status, minutes: Option<i64>, cx: &mut Context<Self>) {
        let until = minutes.map(|m| Utc::now() + chrono::TimeDelta::minutes(m));
        let before = self.chosen_status();
        self.my_status = status;
        self.keep_status_until(until, cx);
        self.save_status((status, until), before, cx);
        self.refresh_ringing(cx);
        self.publish_presence();
    }

    // What you chose, and when it ends.
    fn chosen_status(&self) -> ChosenStatus {
        (self.my_status, self.status_until.map(|t| t.with_timezone(&Utc)))
    }

    // Your account didn't take `refused`: back to the status it has, unless you've picked another since.
    pub(crate) fn status_refused(&mut self, refused: ChosenStatus, before: ChosenStatus, cx: &mut Context<Self>) {
        let Some((status, until)) = after_refusal(self.chosen_status(), refused, before, Utc::now()) else { return };
        self.my_status = status;
        self.keep_status_until(until, cx);
        self.own_status_changed(cx);
    }

    // Back to Online when it ends. Discord ends the saved one itself.
    fn keep_status_until(&mut self, until: Option<DateTime<Utc>>, cx: &mut Context<Self>) {
        self.status_until = until.map(|t| t.with_timezone(&Local));
        self.idle.status_end = until.map(|until| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer((until - Utc::now()).to_std().unwrap_or_default()).await;
                this.update(cx, |this, cx| {
                    if this.status_until.take().is_some() {
                        this.my_status = Status::Online;
                        this.own_status_changed(cx);
                    }
                })
                .ok();
            })
        });
    }

    // Your status as the account's settings carry it: a change made on another device, or the end of a status this
    // one wasn't open for. Only ever read here; nothing is written back.
    pub(crate) fn status_synced(&mut self, settings: &[u8], partial: bool, cx: &mut Context<Self>) {
        if let Some(secs) = afk_timeout(settings, partial) {
            self.idle.set_afk_timeout(secs);
        }
        let Some(StatusSettings { status, until, custom }) = StatusSettings::read(settings, partial, Utc::now()) else { return };
        let same_end = until.map(|t| t.timestamp_millis()) == self.status_until.map(|t| t.timestamp_millis());
        if !same_end {
            self.keep_status_until(until, cx);
        }
        self.take_status(Some(status), Some(custom), cx);
    }

    // USER_SETTINGS_UPDATE, the older event for the same: only the keys that changed.
    pub(crate) fn status_updated(&mut self, changed: &Value, cx: &mut Context<Self>) {
        let status = changed["status"].as_str().map(Status::parse);
        let custom = changed.get("custom_status").map(|v| CustomStatus::parse(v, Utc::now()));
        self.take_status(status, custom, cx);
    }

    fn take_status(&mut self, status: Option<Status>, custom: Option<Option<CustomStatus>>, cx: &mut Context<Self>) {
        let status = status.unwrap_or(self.my_status);
        let custom = custom.map_or_else(|| self.custom_status.clone(), |c| c.map(|c| self.with_moving_emoji(c)));
        if status == self.my_status && custom == self.custom_status {
            return;
        }
        self.my_status = status;
        if custom != self.custom_status {
            self.custom_status = custom;
            self.expire_custom_status_later(cx);
        }
        self.own_status_changed(cx);
    }

    fn own_status_changed(&mut self, cx: &mut Context<Self>) {
        self.refresh_ringing(cx);
        self.publish_presence();
        self.redraw(Column::Nav, cx);
        self.redraw_overlays(cx);
    }

    // The saved status names its emoji without saying whether it's animated; the server that has it knows.
    pub(crate) fn with_moving_emoji(&self, mut custom: CustomStatus) -> CustomStatus {
        if let Some(emoji) = &mut custom.emoji {
            emoji.animated = emoji.animated || moves(&self.guilds, emoji);
        }
        custom
    }
}

fn moves(guilds: &[Guild], emoji: &Emoji) -> bool {
    emoji.id.is_some() && guilds.iter().flat_map(|g| &g.emojis).any(|e| e.id == emoji.id && e.animated)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_status_that_wasnt_saved_goes_back() {
        let at = |secs| DateTime::from_timestamp(secs, 0).expect("a valid time");
        let (dnd, idle, online) = ((Status::Dnd, None), (Status::Idle, Some(at(50))), (Status::Online, None));
        assert_eq!(after_refusal(dnd, dnd, idle, at(10)), Some(idle));
        assert_eq!(after_refusal(online, dnd, idle, at(10)), None, "another was picked since");
        assert_eq!(after_refusal(dnd, dnd, idle, at(60)), Some(online), "the old one ran out meanwhile");
    }

    #[test]
    fn an_animated_emoji_is_known_by_its_server() {
        let emoji = |id: &str, animated| Emoji { id: Some(id.into()), name: "bun".into(), animated };
        let guilds = [Guild { emojis: vec![emoji("1", true), emoji("2", false)], ..Default::default() }];
        assert!(moves(&guilds, &emoji("1", false)));
        assert!(!moves(&guilds, &emoji("2", false)));
        assert!(!moves(&guilds, &emoji("3", false)));
        assert!(!moves(&guilds, &Emoji::unicode("🍯")));
    }
}
