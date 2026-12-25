//! The bars about safety in your servers: unusual activity in one you moderate, the pause you put on it, and a
//! profile AutoMod wants changed.
use chrono::{DateTime, Duration, Local, Utc};
use gpui_kit::{App, SharedString};

use super::{Act, Said, accent, act, danger};
use crate::{
    Waffle,
    discord::{Guild, perm},
    palette,
    security_actions::Incidents,
};

// How long closing an alert keeps the bar away.
const HIDDEN_FOR: Duration = Duration::hours(3);
// GuildMember flags: AutoMod found a blocked word in the name, in the bio, in the server tag.
const NAME_BLOCKED: u64 = 1 << 7;
const BIO_BLOCKED: u64 = 1 << 8;
const TAG_BLOCKED: u64 = 1 << 10;

/// What has to change before you can write in a server again.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Fix {
    ServerProfile(String),
    Username,
    Tag,
}

impl Fix {
    fn of(guild: &Guild, me: &str) -> Option<Self> {
        if guild.me.pending || guild.me.flags & (NAME_BLOCKED | BIO_BLOCKED | TAG_BLOCKED) == 0 {
            return None;
        }
        if guild.me.flags & (NAME_BLOCKED | BIO_BLOCKED) == 0 {
            return Some(Self::Tag);
        }
        Some(if guild.can(me, perm::CHANGE_NICKNAME) { Self::ServerProfile(guild.id.clone()) } else { Self::Username })
    }

    pub(super) fn said(self) -> Said {
        let profile = |this: &mut Waffle, window: &mut gpui_kit::Window, cx: &mut gpui_kit::Context<Waffle>| this.open_settings(crate::settings::Page::Profiles, window, cx);
        let (text, action) = match self {
            Self::ServerProfile(guild) => (
                "Please update your per-server profile to start chatting in this community.",
                act("Update Per-server Profile", move |this, window, cx| this.edit_server_profile(guild.clone(), window, cx)),
            ),
            Self::Username => ("Please update your username to start chatting in this community.", act("Update Username", profile)),
            Self::Tag => ("Please update your Server Tag to start chatting in this community.", act("Update Profile", profile)),
        };
        Said { ink: danger(), text: text.into(), actions: vec![action], dismiss: None }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Joins,
    Dms,
    Paused { joins: Option<DateTime<Utc>>, dms: Option<DateTime<Utc>> },
}

/// A server's alert, by its id and name.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Alert {
    guild: String,
    name: String,
    kind: Kind,
}

impl Alert {
    // A pause leads, and only in its own server; an alert follows you everywhere.
    fn of(guild: &Guild, open: bool, now: DateTime<Utc>) -> Option<Self> {
        let Incidents { invites_until, dms_until, .. } = guild.incidents;
        let ahead = |until: Option<DateTime<Utc>>| until.filter(|t| *t > now);
        let kind = match (guild.incidents.any_paused(now), guild.incidents.joins_unusual(now), guild.incidents.dms_unusual(now)) {
            (true, ..) if open => Kind::Paused { joins: ahead(invites_until), dms: ahead(dms_until) },
            (true, ..) | (_, false, false) => return None,
            (_, true, _) => Kind::Joins,
            (_, _, true) => Kind::Dms,
        };
        Some(Self { guild: guild.id.clone(), name: guild.name.clone(), kind })
    }

    fn text(&self) -> String {
        let name = &self.name;
        let until = |at: DateTime<Utc>| {
            let at = at.with_timezone(&Local);
            format!("{}, {}", at.format("%b %-d"), at.format(crate::chat::time_format(false)))
        };
        match self.kind {
            Kind::Joins => format!("Unusual join activity detected in {name}"),
            Kind::Dms => format!("Unusual DM activity detected in {name}"),
            Kind::Paused { joins: Some(_), dms: Some(dms) } => format!("DMs and joins are paused for {name} until {}", until(dms)),
            Kind::Paused { dms: Some(dms), .. } => format!("Direct messages are paused for {name} until {}", until(dms)),
            Kind::Paused { joins: Some(joins), .. } => format!("Joins are paused for {name} until {}", until(joins)),
            Kind::Paused { .. } => String::new(),
        }
    }

    pub(super) fn said(self, cx: &App) -> Said {
        let paused = matches!(self.kind, Kind::Paused { .. });
        let text: SharedString = self.text().into();
        let guild = self.guild;
        let open = act(if paused { "Edit Security Actions" } else { "Review the Alert" }, move |this, _, cx| this.open_security_actions(guild.clone(), cx));
        let close: Act = Box::new(|this, _, cx| {
            let until = (Utc::now() + HIDDEN_FOR).timestamp();
            this.update_prefs(cx, |p| p.server_alerts_hidden_until = until);
        });
        let ink = if paused { (palette::surface(palette::Level::Raised, cx), palette::strong(cx)) } else { accent() };
        Said { ink, text, actions: vec![open], dismiss: Some(close) }
    }
}

impl Waffle {
    pub(super) fn profile_to_fix(&self) -> Option<Fix> {
        Fix::of(self.guild()?, self.my_id())
    }

    // The first server you moderate that has something to say, unless you closed this bar lately or told that
    // server's alerts to stay off it.
    pub(super) fn server_alert(&self, now: DateTime<Utc>) -> Option<Alert> {
        if self.prefs.server_alerts_hidden_until > now.timestamp() {
            return None;
        }
        self.guilds
            .iter()
            .filter_map(|g| Some((g, Alert::of(g, self.guild_id.as_ref() == Some(&g.id), now)?)))
            .find(|(g, _)| crate::security_actions::can_secure(g, self.my_id()))
            .filter(|(g, _)| !self.account_settings.alert_bars_off.contains(&g.id))
            .map(|(_, alert)| alert)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(hours: i64) -> DateTime<Utc> {
        DateTime::from_timestamp(1_700_000_000, 0).expect("a valid time") + Duration::hours(hours)
    }

    fn guild(incidents: Incidents) -> Guild {
        Guild { id: "g".into(), name: "Den".into(), incidents, ..Default::default() }
    }

    #[test]
    fn an_alert_lasts_two_hours_and_a_pause_leads_it_at_home() {
        let raided = guild(Incidents { raid_at: Some(at(0)), dm_spam_at: Some(at(0)), ..Default::default() });
        assert_eq!(Alert::of(&raided, false, at(1)).map(|a| a.text()).as_deref(), Some("Unusual join activity detected in Den"));
        assert_eq!(Alert::of(&raided, false, at(3)), None);
        let spammed = guild(Incidents { dm_spam_at: Some(at(0)), ..Default::default() });
        assert_eq!(Alert::of(&spammed, false, at(1)).map(|a| a.text()).as_deref(), Some("Unusual DM activity detected in Den"));
        let paused = guild(Incidents { invites_until: Some(at(4)), dms_until: Some(at(4)), raid_at: Some(at(0)), ..Default::default() });
        assert!(Alert::of(&paused, true, at(1)).is_some_and(|a| a.text().starts_with("DMs and joins are paused for Den until ")));
        assert_eq!(Alert::of(&paused, false, at(1)), None, "another server's pause is told only there");
        let joins = guild(Incidents { invites_until: Some(at(4)), dms_until: Some(at(0)), ..Default::default() });
        assert!(Alert::of(&joins, true, at(1)).is_some_and(|a| a.text().starts_with("Joins are paused for Den until ")), "a pause that ended isn't named");
    }

    #[test]
    fn a_blocked_profile_names_what_you_can_change() {
        let member = |flags, pending| {
            let mut guild = guild(Incidents::default());
            guild.me.flags = flags;
            guild.me.pending = pending;
            guild.owner_id = Some("me".into());
            guild
        };
        assert_eq!(Fix::of(&member(NAME_BLOCKED, false), "me"), Some(Fix::ServerProfile("g".into())));
        assert_eq!(Fix::of(&member(TAG_BLOCKED, false), "me"), Some(Fix::Tag));
        assert_eq!(Fix::of(&member(NAME_BLOCKED, true), "me"), None, "not a member yet");
        assert_eq!(Fix::of(&member(2, false), "me"), None);
    }
}
