// What Discord has to say about the account, a server or itself: the notice bars, the required-action screen, the
// code dialog, a refused connection, servers in an outage, and going idle.
use chrono::TimeZone;

use super::*;
use crate::{discord::{CodeChallenge, CodeMethod, MentionRaid}, status_page::Maintenance};

pub(super) fn notice_scenes(waffle: &mut Waffle, scene: &str, cx: &mut Context<Waffle>) {
    match scene {
        "notice-limited" => waffle.my_account.flags |= 1 << 44,
        "notice-email" => {
            waffle.my_account.email_verified = Some(false);
            waffle.my_account.email = Some("ferris@example.com".into());
        }
        "notice-raid" => {
            waffle.notices.raids.insert("1".into(), MentionRaid { decision_id: "1".into(), until: None });
        }
        // AutoMod wants the per-server profile changed.
        "notice-profile" => {
            if let Some(guild) = waffle.guilds.iter_mut().find(|g| g.id == "1") {
                guild.me.flags |= 1 << 7;
                guild.me.pending = false;
            }
        }
        "notice-talk-key" => {
            demo_call(waffle);
            waffle.call_view = false;
            waffle.prefs.push_to_talk = true;
            waffle.prefs.keybinds.clear();
        }
        "notice-spotify" => waffle.notices.spotify.paused = true,
        "notice-activity" | "notice-paused" => {
            let now = chrono::Utc::now();
            waffle.prefs.server_alerts_hidden_until = 0;
            if let Some(guild) = waffle.guilds.iter_mut().find(|g| g.id == "1") {
                let until = (scene == "notice-paused").then(|| now + chrono::Duration::hours(6));
                guild.incidents = crate::security_actions::Incidents { invites_until: until, dms_until: until, raid_at: Some(now), dm_spam_at: None };
            }
        }
        "notice-maintenance" => {
            let starts = chrono::Utc.with_ymd_and_hms(2027, 3, 4, 18, 0, 0).single().unwrap_or_default();
            waffle.notices.maintenance = Some(Maintenance { id: "demo".into(), starts });
        }
        "required-action" => waffle.notices.required = Some("REQUIRE_VERIFIED_EMAIL".into()),
        "mfa-dialog" | "mfa-backup" => {
            let (reply, _) = futures::channel::oneshot::channel();
            waffle.open_mfa(CodeChallenge { ticket: "demo".into(), methods: vec![CodeMethod::App, CodeMethod::Sms, CodeMethod::Backup], reply }, cx);
        }
        "connection-refused" => waffle.on_event(Event::Stopped("4014".into()), cx),
        "server-outage" => {
            waffle.notices.outages.insert("901".into(), None);
            waffle.notices.outages.insert("902".into(), None);
        }
        // The open one goes: its list and page wait for it.
        "server-outage-open" => {
            if let Some(at) = waffle.guilds.iter().position(|g| g.id == "1") {
                let guild = waffle.guilds.remove(at);
                waffle.notices.outages.insert("1".into(), Some(guild));
                waffle.show_no_channel(Some("1".into()), cx);
            }
        }
        "idle-away" => {
            waffle.my_status = crate::discord::Status::Online;
            waffle.idle.pretend_away();
        }
        _ => {}
    }
}
