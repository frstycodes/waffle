// What a server's verification level still asks of you before you may write there, and the bar over a locked
// thread's composer.
use chrono::{DateTime, Utc};
use gpui_kit::{AnyElement, Context, prelude::*};

use crate::{
    Waffle,
    discord::{Guild, MyAccount},
    icons::Glyph,
    ui,
};

const ACCOUNT_MINUTES: i64 = 5;
const MEMBER_MINUTES: i64 = 10;
const ACCOUNT_PAGE: &str = "https://discord.com/channels/@me";

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Gate {
    Unclaimed,
    Phone,
    Email,
    // Each until when.
    NewMember(DateTime<Utc>),
    NewAccount(DateTime<Utc>),
}

impl Gate {
    pub(super) fn says(self) -> String {
        match self {
            Gate::Unclaimed => "You must claim and verify your account before you can send messages in this server.".into(),
            Gate::Phone => "You must verify your identity by phone before you can send messages in this server.".into(),
            Gate::Email => "You must verify your account before you can send messages in this server.".into(),
            Gate::NewMember(_) => format!("You must be a member for at least {MEMBER_MINUTES} minutes to send messages in this server."),
            Gate::NewAccount(_) => format!("Your account must be at least {ACCOUNT_MINUTES} minutes old to send messages in this server."),
        }
    }

    // The same, for joining voice.
    fn silences(self) -> String {
        match self {
            Gate::Unclaimed => "You must claim and verify your account before you can speak in this server.".into(),
            Gate::Phone => "You must verify your identity by phone before you can speak in this server.".into(),
            Gate::Email => "You must verify your account before you can speak in this server.".into(),
            Gate::NewMember(_) => format!("You must be a member for at least {MEMBER_MINUTES} minutes to speak in this server."),
            Gate::NewAccount(_) => format!("Your account must be at least {ACCOUNT_MINUTES} minutes old to speak in this server."),
        }
    }

    // What the way past it is called; time alone lifts the rest.
    fn action(self) -> Option<&'static str> {
        match self {
            Gate::Unclaimed => Some("Claim Account"),
            Gate::Phone => Some("Verify Phone"),
            Gate::Email => Some("Resend Verification Email"),
            Gate::NewMember(_) | Gate::NewAccount(_) => None,
        }
    }

    pub(super) fn until(self) -> Option<DateTime<Utc>> {
        match self {
            Gate::NewMember(at) | Gate::NewAccount(at) => Some(at),
            Gate::Unclaimed | Gate::Phone | Gate::Email => None,
        }
    }
}

// The first thing `guild` still asks for. A role lifts it all, unless onboarding hands those out; what the account
// has is only held against you once Discord has said so.
pub(super) fn gate(guild: &Guild, me: &str, account: &MyAccount, now: DateTime<Utc>) -> Option<Gate> {
    let level = guild.verification_level;
    let trusted = !guild.my_roles.is_empty() && !guild.has_feature("GUILD_ONBOARDING");
    let writes_anyway = guild.owner_id.as_deref() == Some(me) || guild.can(me, crate::discord::perm::ADMINISTRATOR);
    if level == 0 || trusted || writes_anyway {
        return None;
    }
    let after = |start: DateTime<Utc>, minutes: i64| Some(start + chrono::Duration::minutes(minutes)).filter(|at| *at > now);
    let joined = || DateTime::parse_from_rfc3339(guild.me.joined_at.as_deref()?).ok().map(|t| t.with_timezone(&Utc));
    let made = || DateTime::from_timestamp_millis(crate::system_message::snowflake_ms(me) as i64);
    let has_phone = account.has_phone == Some(true);
    if account.email_verified.is_some() && account.email.is_none() && !has_phone {
        return Some(Gate::Unclaimed);
    }
    if level >= 4 && account.has_phone == Some(false) {
        return Some(Gate::Phone);
    }
    if account.email_verified == Some(false) && !has_phone {
        return Some(Gate::Email);
    }
    if level >= 3
        && let Some(until) = joined().and_then(|at| after(at, MEMBER_MINUTES))
    {
        return Some(Gate::NewMember(until));
    }
    if level >= 2 {
        return made().and_then(|at| after(at, ACCOUNT_MINUTES)).map(Gate::NewAccount);
    }
    None
}

impl Waffle {
    pub(super) fn verification_gate(&self) -> Option<Gate> {
        // The rules' own bar comes first (joining/rules.rs).
        let guild = self.guild().filter(|g| !g.me.pending)?;
        gate(guild, self.my_id(), &self.my_account, Utc::now())
    }

    pub(super) fn gate_button(&self, gate: Gate, cx: &mut Context<Self>) -> Option<AnyElement> {
        let label = gate.action()?;
        let button = ui::Button::new("guard-verify").variant(ui::ButtonVariant::Secondary).child(label);
        Some(match gate {
            Gate::Email => button.on_click(cx.listener(|this, _, _, cx| this.resend_verification(cx))).into_any_element(),
            // The account's own security is Discord's page to change.
            _ => button.on_click(|_, _, cx| cx.open_url(ACCOUNT_PAGE)).into_any_element(),
        })
    }

    /// Says why voice in `guild_id` isn't open to you yet; whether it said so.
    pub(crate) fn refuse_unverified(&mut self, guild_id: &str, cx: &mut Context<Self>) -> bool {
        let Some(gate) = self.guilds.iter().find(|g| g.id == guild_id).and_then(|g| gate(g, self.my_id(), &self.my_account, Utc::now())) else { return false };
        let title = "You can't join voice channels yet!";
        match gate.action() {
            None => self.notice(title, gate.silences(), "Okay", cx),
            Some(action) => {
                self.confirm(title, gate.silences(), action, move |this, _, cx| if gate == Gate::Email { this.resend_verification(cx) } else { cx.open_url(ACCOUNT_PAGE) }, cx);
                self.set_dialog_plain();
            }
        }
        true
    }

    /// The bar over a locked thread's composer: why it's locked, and a moderator's way to open it.
    pub(crate) fn thread_bar(&self, cx: &mut Context<Self>) -> Option<gpui_kit::Div> {
        let thread = self.compose_channel()?;
        let notice = self.thread_notice(thread)?;
        let id = thread.id.clone();
        let button = notice.action.map(|action| {
            ui::Button::new("thread-notice").variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::Sm).child(action.label()).on_click(cx.listener(move |this, _, _, cx| this.act_on_notice(&id, action, cx)))
        });
        let lead = ui::Icon::new(Glyph::HashtagLock).size(ui::ICON_MD);
        Some(crate::chat::bar_row(cx).child(lead).child(ui::line(notice.text).flex_1()).children(button))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn account(email: bool, phone: bool) -> MyAccount {
        MyAccount { email: Some("me@example.com".into()), email_verified: Some(email), has_phone: Some(phone), ..Default::default() }
    }

    #[test]
    fn each_level_asks_for_more_and_a_role_lifts_it() {
        let now = Utc::now();
        let old_me = crate::system_message::snowflake_at(now.timestamp_millis() - 86_400_000).to_string();
        let new_me = crate::system_message::snowflake_at(now.timestamp_millis() - 60_000).to_string();
        let mut guild = Guild { id: "g".into(), ..Default::default() };
        guild.me.joined_at = Some((now - chrono::Duration::minutes(4)).to_rfc3339());
        let mut at = |level: u8, me: &str, account: &MyAccount| {
            guild.verification_level = level;
            gate(&guild, me, account, now)
        };
        assert_eq!(at(0, &new_me, &account(false, false)), None);
        assert_eq!(at(1, &old_me, &account(false, false)), Some(Gate::Email));
        assert_eq!(at(1, &old_me, &account(false, true)), None, "a phone stands for the email");
        assert_eq!(at(4, &old_me, &account(true, false)), Some(Gate::Phone));
        assert!(matches!(at(3, &old_me, &account(true, false)), Some(Gate::NewMember(_))));
        assert!(matches!(at(2, &new_me, &account(true, false)), Some(Gate::NewAccount(_))));
        assert_eq!(at(2, &old_me, &account(true, false)), None);
        assert_eq!(at(1, &old_me, &MyAccount { email_verified: Some(false), ..Default::default() }), Some(Gate::Unclaimed));
        assert_eq!(at(4, &old_me, &MyAccount::default()), Some(Gate::NewMember(now + chrono::Duration::minutes(6))), "nothing held against an account not loaded yet");
        guild.my_roles = vec!["r".into()];
        assert_eq!(gate(&guild, &new_me, &account(false, false), now), None);
    }
}
