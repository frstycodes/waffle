//! The one notice bar under a page's header: something about your account, your call, this server or Discord itself.
//! One shows at a time, the most pressing first.
use std::collections::HashMap;

use chrono::{DateTime, Local, TimeZone, Utc};
use gpui_kit::{Context, Div, Entity, FontWeight, Hsla, InteractiveElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Task, Window};
use serde_json::json;

use crate::{
    NoticeWhy, Waffle,
    discord::{Guild, MentionRaid, Method, MyAccount, perm},
    icons::Glyph,
    mfa::Mfa,
    palette,
    part::Column,
    server_settings::access::Page,
    status_page::Maintenance,
    ui,
};

mod safety;
mod voice;

use safety::{Alert, Fix};
pub(crate) use voice::NO_TALK_KEY;

// The account flag for a limited account (Discord's QUARANTINED).
const LIMITED: u64 = 1 << 44;
// Discord's own client is where the way out of a limited account starts.
const REGAIN_ACCESS: &str = "https://discord.com/channels/@me";
// Not verified: the help centre's article on limited accounts.
const LIMITED_HELP: &str = "https://support.discord.com/hc/en-us/search?query=limited+access";

/// What Discord has to say about your account, your servers and itself.
#[derive(Default)]
pub(crate) struct Notices {
    // Servers Discord can't reach, with what we knew of each until it's back.
    // lint-allow(unbounded-growth): at most your servers; each leaves when it comes back
    pub outages: HashMap<String, Option<Guild>>,
    // What the account must do first ("REQUIRE_VERIFIED_EMAIL"…).
    pub required: Option<String>,
    // lint-allow(unbounded-growth): at most your servers; each leaves when it ends or is dismissed
    pub raids: HashMap<String, MentionRaid>,
    pub maintenance: Option<Maintenance>,
    pub maintenance_asked: bool,
    pub email_dismissed: bool,
    // What's wrong with your voice, closed for the call that began then.
    pub voice_closed: Vec<(std::time::Instant, &'static str)>,
    pub spotify: voice::SpotifyPause,
    pub mfa: Option<Entity<Mfa>>,
    pub challenges: Option<Task<()>>,
    // In place of the sign-in: Discord won't let this account be used.
    pub blocked: Option<crate::blocked_account::Screen>,
    // Who was signed out from elsewhere, said over the sign-in until someone signs in.
    pub signed_out: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
enum Notice {
    Limited,
    // AutoMod holds back your messages in the open server until your profile there changes.
    Profile(Fix),
    Email,
    // Asked onto the stage you listen to, seen from elsewhere: its server and channel.
    Stage { guild: String, channel: String },
    Call(NoticeWhy),
    // What's wrong with your voice in the call you're in.
    Voice(&'static str),
    SpotifyPaused,
    // A mention raid held back in the open server, by its id.
    Raid(String),
    // Looking around the open server, by its name.
    Preview(String),
    // Unusual activity in a server you moderate, or the pause you put on it.
    Alert(Alert),
    Maintenance,
}

// What a bar says and offers.
struct Said {
    // Its fill and the ink on it.
    ink: (Hsla, Hsla),
    text: SharedString,
    // lint-allow(unbounded-growth): a bar's own one or two buttons, built fresh for each draw
    actions: Vec<(SharedString, Act)>,
    dismiss: Option<Act>,
}

fn act(label: impl Into<SharedString>, run: impl Fn(&mut Waffle, &mut Window, &mut Context<Waffle>) + 'static) -> (SharedString, Act) {
    (label.into(), Box::new(run))
}

fn danger() -> (Hsla, Hsla) {
    (palette::danger(), gpui_kit::white())
}

fn accent() -> (Hsla, Hsla) {
    (palette::accent(), palette::on_accent())
}

fn unverified(account: &MyAccount) -> bool {
    account.email_verified == Some(false) && account.email.is_some()
}

fn raid_under_way(raid: &MentionRaid, now: DateTime<Utc>) -> bool {
    raid.until.is_none_or(|until| until > now.timestamp_millis())
}

type Act = Box<dyn Fn(&mut Waffle, &mut Window, &mut Context<Waffle>)>;

impl Waffle {
    fn pressing_notice(&self) -> Option<Notice> {
        let raid = self.guild_id.as_ref().filter(|id| self.notices.raids.get(*id).is_some_and(|r| raid_under_way(r, Utc::now())) && self.moderates_raids(id));
        let account = &self.my_account;
        if account.flags & LIMITED != 0 {
            Some(Notice::Limited)
        } else if let Some(fix) = self.profile_to_fix() {
            Some(Notice::Profile(fix))
        } else if unverified(account) && !self.notices.email_dismissed {
            Some(Notice::Email)
        } else if let Some((guild, channel)) = self.asked_on_stage() {
            Some(Notice::Stage { guild, channel })
        } else if let Some(call) = &self.voice_notice {
            Some(Notice::Call(call.why))
        } else if let Some(warning) = self.voice_warning().filter(|w| *w != crate::call::DEGRADED) {
            Some(Notice::Voice(warning))
        } else if self.notices.spotify.paused {
            Some(Notice::SpotifyPaused)
        } else if let Some(guild) = self.guild().filter(|g| g.previewing) {
            Some(Notice::Preview(guild.name.clone()))
        } else if let Some(guild_id) = raid {
            Some(Notice::Raid(guild_id.clone()))
        } else if let Some(alert) = self.server_alert(Utc::now()) {
            Some(Notice::Alert(alert))
        } else {
            self.notices.maintenance.as_ref().map(|_| Notice::Maintenance)
        }
    }

    // The bar over the open page already gives this voice warning, so the voice panel needn't. The call, the inbox
    // and a server with no channel to open have no bar.
    pub(crate) fn bar_says(&self, warning: &'static str) -> bool {
        let has_bar = !self.call_view && !self.inbox_page && (self.guild_id.is_none() || self.guild_page.is_some() || self.channel.is_some());
        has_bar && self.pressing_notice() == Some(Notice::Voice(warning))
    }

    fn moderates_raids(&self, guild_id: &str) -> bool {
        self.guilds.iter().find(|g| g.id == guild_id).is_some_and(|g| g.permissions(self.my_id()) & perm::MANAGE_GUILD != 0)
    }

    pub(crate) fn notice_bar(&self, cx: &mut Context<Self>) -> Option<Div> {
        let Some(notice) = self.pressing_notice() else { return self.streamer_bar(cx) };
        let said = match notice {
            Notice::Limited => Said {
                ink: danger(),
                text: "Hey, something looks off with your account so we limited your access, but sometimes we make mistakes.".into(),
                actions: vec![act("Regain access here", |_, _, cx| cx.open_url(REGAIN_ACCESS)), act("Learn More", |_, _, cx| cx.open_url(LIMITED_HELP))],
                dismiss: None,
            },
            Notice::Profile(fix) => fix.said(),
            Notice::Email => Said {
                ink: accent(),
                text: "Please check your email to verify your account and keep your current username.".into(),
                actions: vec![act("Resend Email", |this, _, cx| this.resend_verification(cx))],
                dismiss: Some(Box::new(|this, _, _| this.notices.email_dismissed = true)),
            },
            Notice::Stage { guild, channel } => voice::asked(guild, channel, self.hidden_listeners()),
            Notice::Voice(warning) => voice::warning(warning),
            Notice::SpotifyPaused => voice::spotify_paused(),
            Notice::Alert(alert) => alert.said(cx),
            Notice::Call(why) => {
                // Losing the call to another client is a fault; a restart's offer is just an offer.
                let (ink, text) = match why {
                    NoticeWhy::Elsewhere => (danger(), "Your voice has been disconnected because you connected at another location.".into()),
                    NoticeWhy::Restarted => (accent(), format!("You were in {} last time you left Waffle.", self.voice_notice.as_ref()?.channel.name).into()),
                };
                Said { ink, text, actions: vec![act("Reconnect", |this, _, cx| this.reconnect_voice(cx))], dismiss: Some(Box::new(|this, _, _| this.voice_notice = None)) }
            }
            Notice::Preview(name) => Said {
                ink: accent(),
                text: "You are currently in preview mode. Join this server to start chatting!".into(),
                actions: vec![act("Back", |this, window, cx| this.leave_preview(window, cx)), act(format!("Join {name}"), |this, _, cx| this.join_previewed(cx))],
                dismiss: None,
            },
            Notice::Raid(guild_id) => {
                let (settings, ends) = (guild_id.clone(), guild_id.clone());
                let actions = vec![
                    act("Remove Restrictions", move |this, _, cx| this.ask_end_mention_raid(guild_id.clone(), cx)),
                    act("Configure Settings", move |this, window, cx| {
                        this.open_server_settings(settings.clone(), window, cx);
                        this.open_server_page(Page::AutoMod, cx);
                    }),
                ];
                Said {
                    ink: accent(),
                    text: "We're restricting some messages due to a potential mention raid".into(),
                    actions,
                    dismiss: Some(Box::new(move |this, _, _| _ = this.notices.raids.remove(&ends))),
                }
            }
            Notice::Maintenance => {
                let planned = self.notices.maintenance.clone()?;
                let url = planned.url();
                let dismiss: Act = Box::new(|this, _, cx| {
                    let seen = this.notices.maintenance.take().map(|m| m.id);
                    this.update_prefs(cx, |p| p.maintenance_seen = seen);
                });
                Said { ink: accent(), text: maintenance_line(planned.starts.with_timezone(&Local)).into(), actions: vec![act("Learn More", move |_, _, cx| cx.open_url(&url))], dismiss: Some(dismiss) }
            }
        };
        Some(bar(said, cx))
    }

    // Lifts what AutoMod holds back, after asking: the raid may still be on.
    fn ask_end_mention_raid(&mut self, guild_id: String, cx: &mut Context<Self>) {
        let Some(raid) = self.notices.raids.get(&guild_id).cloned() else { return };
        self.confirm(
            "Remove Restrictions",
            "Are you sure you want to remove all message restrictions that were placed on this server due to a suspected mention raid?",
            "Remove Restrictions",
            move |this, _, cx| {
                let path = format!("/guilds/{guild_id}/auto-moderation/clear-mention-raid");
                let ended = guild_id.clone();
                this.rest(Method::POST, path, Some(json!({ "decision_id": raid.decision_id })), move |this, cx| {
                    this.notices.raids.remove(&ended);
                    this.redraw(Column::Main, cx);
                }, cx);
            },
            cx,
        );
    }

    pub(crate) fn resend_verification(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        let email = self.my_account.email.clone().unwrap_or_default();
        cx.spawn(async move |this, cx| {
            let sent = client.call(Method::POST, "/auth/verify/resend".into(), None).await;
            this.update(cx, |this, cx| match sent {
                Ok(_) => this.show_toast(format!("We have sent you a new verification email to {email}, please check both your inbox and spam folder."), cx),
                Err(error) => this.show_failure(format!("Error Sending Verification Email: {error}"), cx),
            })
            .ok();
        })
        // lint-allow(detached-task): ends when its one request answers, and holds only a WeakEntity
        .detach();
    }
}

fn maintenance_line<Tz: TimeZone>(starts: DateTime<Tz>) -> String
where
    Tz::Offset: std::fmt::Display,
{
    let time = starts.format(crate::chat::time_format(false));
    format!("Discord will be undergoing scheduled maintenance on {} at {time}.", starts.format("%B %-d, %Y"))
}

fn bar(said: Said, cx: &mut Context<Waffle>) -> Div {
    let Said { ink: (fill, ink), text, actions, dismiss } = said;
    let buttons = actions.into_iter().map(|(label, run)| {
        ui::Button::new(label.clone())
            .variant(ui::ButtonVariant::Ghost)
            .h_6()
            .px_2p5()
            .border_1()
            .border_color(ink.opacity(0.6))
            .text_size(ui::TEXT_SM)
            .text_color(ink)
            .font_weight(FontWeight::SEMIBOLD)
            .hover(move |s| s.bg(ink.opacity(0.12)))
            .child(label)
            .on_click(cx.listener(move |this, _, window, cx| run(this, window, cx)))
    });
    let buttons: Vec<_> = buttons.collect();
    let close = dismiss.map(|run| {
        ui::Button::new("notice-close")
            .variant(ui::ButtonVariant::Ghost)
            .size(ui::ButtonSize::IconXs)
            .icon(Glyph::X)
            .tooltip_text("Dismiss")
            .text_color(ink)
            .hover(move |s| s.bg(ink.opacity(0.12)))
            .on_click(cx.listener(move |this, _, window, cx| {
                run(this, window, cx);
                this.redraw(Column::Main, cx);
            }))
    });
    ui::row()
        .flex_none()
        .h_9()
        .pl_4()
        .pr_2()
        .gap_3()
        .bg(fill)
        .text_color(ink)
        .text_size(ui::TEXT_SM)
        .child(ui::row().flex_1().justify_center().gap_3().child(ui::truncating("notice-text", text)).children(buttons))
        .children(close)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_account_known_to_be_unverified_is_asked() {
        let account = |email_verified, email: Option<&str>| MyAccount { email_verified, email: email.map(str::to_owned), ..Default::default() };
        assert!(unverified(&account(Some(false), Some("bun@example.com"))));
        assert!(!unverified(&account(None, Some("bun@example.com"))), "a cached account says nothing yet");
        assert!(!unverified(&account(Some(false), None)), "phone-only accounts have no email to verify");
    }

    #[test]
    fn a_raid_notice_ends_by_itself() {
        let now = DateTime::from_timestamp_millis(1000).expect("a time");
        let raid = |until| MentionRaid { decision_id: "1".into(), until };
        assert!(raid_under_way(&raid(Some(2000)), now) && raid_under_way(&raid(None), now));
        assert!(!raid_under_way(&raid(Some(1000)), now));
    }

    #[test]
    fn maintenance_names_its_day() {
        let starts = Utc.with_ymd_and_hms(2026, 1, 2, 3, 0, 0).single().expect("a time");
        assert!(maintenance_line(starts).starts_with("Discord will be undergoing scheduled maintenance on January 2, 2026 at "));
    }
}
