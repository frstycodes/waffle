// Safety Setup: who may chat, image scanning, raid alerts, and the permissions worth keeping from everyone.
use gpui_kit::{AnyElement, Context, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window, div, px};

use super::{
    api,
    perms::{self, ADMINISTRATOR, MANAGE_GUILD},
    view::{SELECT_WIDTH, Select},
};
use crate::{
    Waffle,
    discord::{ChannelKind, perm},
    ui,
};

const ALERTS_OFF: &str = "RAID_ALERTS_DISABLED";
const MEMBERS_LISTED: &str = "ENABLED_MODERATION_EXPERIENCE_FOR_NON_COMMUNITY";
const PRUNE_LOCK: &str = "PRUNE_REQUIRES_ADMIN";
const MENTION_EVERYONE: u64 = 1 << 17;

// The powers Discord warns about when many people, or anyone who asks, can hold them.
pub const RISKY: u64 = ADMINISTRATOR | MANAGE_GUILD | perm::MANAGE_CHANNELS | perm::MANAGE_ROLES | perm::KICK_MEMBERS | perm::BAN_MEMBERS | perm::MANAGE_MESSAGES | MENTION_EVERYONE;

impl Waffle {
    pub(super) fn ss_safety_page(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let view = self.server_settings.as_ref().expect("server settings are open");
        let draft = view.draft.clone();
        let levels = [(0u8, "Anyone", "No checks"), (1, "Verified email", "Their account has a confirmed email"), (2, "Verified email, on Discord 5 minutes", "Their account is older than five minutes"), (3, "Verified email, here 10 minutes", "They've been a member for ten minutes; slows raids the most"), (4, "Verified phone", "Their account has a confirmed phone number")];
        let level_rows = levels.map(|(value, title, detail)| {
            let row = ui::Item::setting(SharedString::from(format!("ss-verify-{value}")), value > 0, cx).child(ui::RadioGroupItem::mark(draft.verification_level == value)).child(ui::settings_text(title, Some(detail), cx));
            ui::settings_choice(row, cx).on_click(cx.listener(move |this, _, _, cx| this.edit_server_draft(cx, |d| d.verification_level = value))).into_any_element()
        });
        let filters = [(0u8, "Don't scan", "Images aren't checked"), (1, "Members without a role", "Images from members with no role are scanned"), (2, "Everyone", "Every image is scanned before it posts")];
        let filter_rows = filters.map(|(value, title, detail)| {
            let row = ui::Item::setting(SharedString::from(format!("ss-filter-{value}")), value > 0, cx).child(ui::RadioGroupItem::mark(draft.explicit_content_filter == value)).child(ui::settings_text(title, Some(detail), cx));
            ui::settings_choice(row, cx).on_click(cx.listener(move |this, _, _, cx| this.edit_server_draft(cx, |d| d.explicit_content_filter = value))).into_any_element()
        });
        let channels = self.text_channels(&view.guild_id, ChannelKind::Text);
        let mut alerts = vec![(String::new(), "No alerts channel".to_owned())];
        alerts.extend(channels);
        let alerts_row = ui::Item::setting("ss-safety-alerts", true, cx).child(ui::settings_text("Safety alerts channel", Some("Where Discord sends raid and spam alerts to moderators"), cx)).child(div().w(px(SELECT_WIDTH)).flex_none().child(self.ss_select(Select::SafetyChannel, &alerts, draft.safety_alerts_channel_id.as_deref().unwrap_or_default(), cx)));
        let guild_id = view.guild_id.clone();
        let guild = self.guilds.iter().find(|g| g.id == guild_id);
        let has = |feature: &str| guild.is_some_and(|g| g.has_feature(feature));
        let quiet = has(ALERTS_OFF);
        let gid = guild_id.clone();
        let raid = ui::settings_switch("ss-raid-alerts", "Activity Alerts", "Discord tells moderators about unusual joins and messages in the channel below", !quiet, false, window, cx).on_click(cx.listener(move |this, _, _, cx| this.set_guild_feature(gid.clone(), ALERTS_OFF, !quiet, cx)));
        // Discord offers the prune lock to the owner of a server that isn't a Community one.
        let owner = guild.is_some_and(|g| self.me.as_ref().is_some_and(|me| g.owner_id.as_deref() == Some(me.id.as_str())));
        let prune = (owner && !has(crate::joining::features::COMMUNITY)).then(|| {
            let (locked, gid) = (has(PRUNE_LOCK), guild_id.clone());
            ui::settings_switch("ss-prune-lock", "Restrict member prune to admins", "Only administrators and the server owner can prune inactive members when this setting is enabled.", locked, true, window, cx).on_click(cx.listener(move |this, _, _, cx| this.set_guild_feature(gid.clone(), PRUNE_LOCK, !locked, cx)))
        });
        let risky = guild.and_then(|g| g.roles.iter().find(|r| r.id == g.id)).map_or(0, |r| r.permissions & RISKY);
        let everyone = ui::Item::setting("ss-risky-everyone", prune.is_some(), cx)
            .child(ui::settings_text("Disable risky permissions for @everyone", Some(if risky == 0 { "@everyone has none of them.".to_owned() } else { format!("This will remove the following permissions from the @everyone role: {}.", perms::names(risky).join(", ")) }), cx))
            .child(ui::Button::new("ss-risky-off").variant(ui::ButtonVariant::Secondary).disabled(risky == 0).child("Disable").on_click(cx.listener(move |this, _, _, cx| this.clear_risky_permissions(cx))));
        let everyone = self.with_access(&guild_id, |me| me.has(perm::MANAGE_ROLES)).unwrap_or(false).then_some(everyone);
        let two_factor = self.ss_two_factor_row(&guild_id, window, cx);
        let powers = ui::settings_group("Permissions", cx).child(ui::Card::new(cx).children(prune).children(everyone).child(two_factor)).into_any_element();
        // A Community server always has the row.
        let listed = (!has(crate::joining::features::COMMUNITY)).then(|| {
            let (on, gid) = (has(MEMBERS_LISTED), guild_id.clone());
            let detail = "Enabling this will show the members page in the channel list, allowing you to quickly see who's recently joined your server, and find any users flagged for unusual activity. Becoming a community will automatically enable this experience for you.";
            let row = ui::settings_switch("ss-members-listed", "Show Members In Channel List", detail, on, false, window, cx).on_click(cx.listener(move |this, _, _, cx| this.set_guild_feature(gid.clone(), MEMBERS_LISTED, !on, cx)));
            ui::settings_group("Members", cx).child(ui::Card::new(cx).child(row)).into_any_element()
        });
        let mut out = vec![
            ui::settings_group("Who can chat", cx).child(ui::Card::new(cx).children(level_rows)).child(ui::settings_caption("Members with a role skip these checks.", cx)).into_any_element(),
            ui::settings_group("Sensitive images", cx).child(ui::Card::new(cx).children(filter_rows)).into_any_element(),
            ui::settings_group("Alerts", cx).child(ui::Card::new(cx).child(raid).child(alerts_row)).into_any_element(),
        ];
        out.push(powers);
        out.extend(super::safety_facts::groups(cx));
        out.extend(listed);
        out
    }

    // Takes the risky permissions off @everyone, once asked: there is no saved copy to put back.
    fn clear_risky_permissions(&mut self, cx: &mut Context<Self>) {
        let Some(guild) = self.server_settings.as_ref().and_then(|v| self.guilds.iter().find(|g| g.id == v.guild_id)) else { return };
        let Some(everyone) = guild.roles.iter().find(|r| r.id == guild.id) else { return };
        let (gid, keep) = (guild.id.clone(), everyone.permissions & !RISKY);
        let body = format!("This will remove the following permissions from the @everyone role: {}.", perms::names(everyone.permissions & RISKY).join(", "));
        self.confirm("Disable risky permissions for @everyone", body, "Disable", move |this, _, cx| {
            // Discord's ROLE_UPDATE brings the change back to every column.
            this.settings_call(api::set_role_permissions(&gid, &gid, keep), |this, result, cx| match result {
                Ok(_) => this.show_toast("@everyone no longer has risky permissions.", cx),
                Err(error) => this.show_failure(error, cx),
            }, cx);
        }, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn risky_is_the_eight_powers_discord_names() {
        assert_eq!(perms::names(RISKY).len(), 8);
        assert_eq!(RISKY & crate::discord::VIEW_CHANNEL, 0);
        assert_eq!(api::set_role_permissions("1", "1", 0b1).body.unwrap(), serde_json::json!({ "permissions": "1" }));
    }
}
