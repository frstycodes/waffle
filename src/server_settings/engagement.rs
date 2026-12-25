// The Engagement page's default notifications, with their warnings for a large server, and its activity feed.
use gpui_kit::{AnyElement, Context, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Window};

use super::api;
use crate::{
    Waffle, activity_feed,
    joining::features::COMMUNITY,
    notification_settings::NO_PUSH_FROM,
    ui,
};

const ALL_MESSAGES: u8 = 0;

impl Waffle {
    pub(super) fn ss_default_notifications(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let view = self.server_settings.as_ref()?;
        let level = view.draft.default_message_notifications;
        let guild = self.guilds.iter().find(|g| g.id == view.guild_id); // lint-allow(render-scan): one lookup by id while the settings window is open, over 200 servers at most
        let (community, large) = (guild.is_some_and(|g| g.has_feature(COMMUNITY)), guild.is_some_and(|g| g.member_count >= NO_PUSH_FROM));
        let all = if large { "Due to this server's size, members will not get mobile push notifications for non-@mention messages." } else { "Every new message counts as unread" };
        let rows = [(ALL_MESSAGES, "All messages", all), (1, "Only @mentions", "Recommended once a server has more than a few dozen people")].map(|(value, title, detail)| {
            let row = ui::Item::setting(SharedString::from(format!("ss-notify-{value}")), value > 0, cx).child(ui::RadioGroupItem::mark(level == value)).child(ui::settings_text(title, Some(detail), cx));
            ui::settings_choice(row, cx).on_click(cx.listener(move |this, _, _, cx| this.pick_default_notifications(value, large, cx))).into_any_element()
        });
        let caption = if community && level == ALL_MESSAGES { "We highly recommend setting this to only @mentions for a Community Server." } else { "New members start here; anyone can change it for themselves." };
        Some(ui::settings_group("Default notifications", cx).child(ui::Card::new(cx).children(rows)).child(ui::settings_caption(caption, cx)).into_any_element())
    }

    // Every message to everyone, on a server this size, is asked about first.
    fn pick_default_notifications(&mut self, level: u8, large: bool, cx: &mut Context<Self>) {
        let Some(now) = self.server_settings.as_ref().map(|v| v.draft.default_message_notifications) else { return };
        if now == level {
            return;
        }
        if level != ALL_MESSAGES || !large {
            return self.edit_server_draft(cx, |d| d.default_message_notifications = level);
        }
        self.confirm("Are you sure?", "Members of this server will be notified of every message by default. We highly recommend setting this to only @mentions for a server this size.", "Yes", move |this, _, cx| this.edit_server_draft(cx, |d| d.default_message_notifications = level), cx);
        self.set_dialog_plain();
    }

    pub(super) fn ss_activity_feed(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let view = self.server_settings.as_ref()?;
        let guild = self.guilds.iter().find(|g| g.id == view.guild_id).filter(|g| g.member_count > 0)?; // lint-allow(render-scan): one lookup by id while the settings window is open, over 200 servers at most
        let (on, guild_id) = (activity_feed::feed_enabled(guild), guild.id.clone());
        let row = ui::settings_switch("ss-activity-feed", "Display Activity Feed in this server", "Shows a feed of activity from games and connected apps in this server.", on, false, window, cx).on_click(cx.listener(move |this, _, _, cx| this.turn_activity_feed(guild_id.clone(), !on, cx)));
        Some(ui::settings_group("Activity Feed Settings", cx).child(ui::Card::new(cx).child(row)).into_any_element())
    }

    fn turn_activity_feed(&mut self, guild_id: String, on: bool, cx: &mut Context<Self>) {
        let Some(guild) = self.guilds.iter_mut().find(|g| g.id == guild_id) else { return };
        let next = activity_feed::feed_features(&guild.features, on);
        let before = std::mem::replace(&mut guild.features, next);
        let call = api::set_features(&guild_id, &guild.features);
        cx.notify(); // lint-allow(global-notify): the feed shows or leaves in the chat behind the settings window
        self.server_call(call, move |this, result, cx| match result {
            Ok(body) => this.guild_answered(&guild_id, &body, cx),
            Err(error) => {
                if let Some(guild) = this.guilds.iter_mut().find(|g| g.id == guild_id) {
                    guild.features = before;
                }
                this.show_failure(error, cx);
            }
        }, cx);
    }
}
