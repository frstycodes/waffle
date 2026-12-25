// Changes made elsewhere while a server's or channel's settings are open: the lists they touch are asked for
// again in place, and windows over something that is gone close.
use gpui_kit::Context;
use serde_json::Value;

use super::{access::Page, view::Info};
use crate::{Waffle, channel_settings::Load};

// The page whose list an event makes stale.
fn stale_page(kind: &str) -> Option<Page> {
    match kind {
        "WEBHOOKS_UPDATE" | "GUILD_INTEGRATIONS_UPDATE" | "INTEGRATION_CREATE" | "INTEGRATION_UPDATE" | "INTEGRATION_DELETE" => Some(Page::Integrations),
        "INVITE_CREATE" | "INVITE_DELETE" => Some(Page::Invites),
        "AUTO_MODERATION_RULE_CREATE" | "AUTO_MODERATION_RULE_UPDATE" | "AUTO_MODERATION_RULE_DELETE" => Some(Page::AutoMod),
        _ => None,
    }
}

// How a bulk ban ended, and whether that is a failure. None when it touched nobody.
fn bulk_ban_result(data: &Value) -> Option<(bool, &'static str)> {
    let count = |key: &str| data["bulk_ban"][key].as_array().map_or(0, Vec::len);
    match (count("banned_users"), count("failed_users")) {
        (0, 0) => None,
        (0, _) => Some((true, "Mass ban failed")),
        _ => Some((false, "Mass ban successful")),
    }
}

// A prune that ran to its end, by how many it removed. The estimates Discord sends while counting are previews.
fn pruned(data: &Value) -> Option<u64> {
    let prune = &data["prune"];
    let count = prune["prune_count"].as_u64().or_else(|| prune["prune_count"].as_str()?.parse().ok());
    (prune["is_finished"] == true && prune["is_preview"] != true).then(|| count.unwrap_or(0))
}

impl Waffle {
    pub(crate) fn server_info_changed(&mut self, guild_id: &str, update: &Value) {
        if self.server_settings.as_ref().is_some_and(|v| v.guild_id == guild_id && matches!(v.info, Load::Ready(_))) {
            self.server_info_arrived(Info::parse(update));
        }
    }

    pub(crate) fn server_admin_event(&mut self, guild_id: &str, kind: &str, data: &Value, cx: &mut Context<Self>) {
        match kind {
            "GUILD_BULK_BAN_UPDATE" => {
                if let Some(v) = self.server_settings.as_mut().filter(|v| v.guild_id == guild_id) {
                    v.lists.members.banning = false;
                }
                match bulk_ban_result(data) {
                    Some((true, text)) => self.show_failure(text, cx),
                    Some((false, text)) => self.show_toast(text, cx),
                    None => {}
                }
                return self.refresh_server_page(guild_id, Page::Members, cx);
            }
            "GUILD_PRUNE_UPDATE" => {
                if let Some(count) = pruned(data) {
                    self.show_toast(format!("Pruned {}", super::view::plural(count, "member", "members")), cx);
                    self.refresh_server_page(guild_id, Page::Members, cx);
                }
                return;
            }
            _ => {}
        }
        if let Some(page) = stale_page(kind) {
            self.refresh_server_page(guild_id, page, cx);
        }
        if matches!(kind, "WEBHOOKS_UPDATE" | "INVITE_CREATE" | "INVITE_DELETE") {
            self.refresh_channel_lists(guild_id, data["channel_id"].as_str(), cx);
        }
    }

    // Asks again for a list that has already loaded: now if it's on show, else when it's next opened.
    fn refresh_server_page(&mut self, guild_id: &str, page: Page, cx: &mut Context<Self>) {
        let Some(view) = self.server_settings.as_mut().filter(|v| v.guild_id == guild_id) else { return };
        if view.page == page {
            self.load_server_page(page, cx);
        } else {
            view.loaded.remove(&page);
        }
    }

    pub(crate) fn close_views_of_channel(&mut self, channel_id: &str, cx: &mut Context<Self>) {
        if self.channel_settings.as_ref().is_some_and(|v| v.is_for(channel_id)) {
            self.close_channel_settings(true, cx);
        }
        if self.create_channel.as_ref().is_some_and(|f| f.is_under(channel_id)) {
            self.create_channel = None;
            self.redraw_overlays(cx);
        }
    }

    // Everything open about a server belongs to the account that opened it.
    pub(crate) fn close_account_views(&mut self) {
        self.server_settings = None;
        self.channel_settings = None;
        self.invite = None;
        self.notification_settings = None;
        self.create_channel = None;
        self.create_server = None;
        self.admin_dialog = None;
        self.report_dialog = None;
        self.dialog = None;
        self.menu = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_a_finished_prune_is_told() {
        assert_eq!(pruned(&json!({ "prune": { "is_finished": true, "is_preview": false, "prune_count": "12" } })), Some(12));
        assert_eq!(pruned(&json!({ "prune": { "is_finished": true, "is_preview": true, "prune_count": 12 } })), None);
        assert_eq!(pruned(&json!({ "prune": { "is_finished": false, "prune_count": 3 } })), None);
    }

    #[test]
    fn a_bulk_ban_fails_only_when_nobody_was_banned() {
        let result = |banned: &[&str], failed: &[&str]| bulk_ban_result(&json!({ "bulk_ban": { "banned_users": banned, "failed_users": failed } })).map(|(failed, _)| failed);
        assert_eq!((result(&["1"], &["2"]), result(&[], &["2"]), result(&[], &[])), (Some(false), Some(true), None));
    }
}
