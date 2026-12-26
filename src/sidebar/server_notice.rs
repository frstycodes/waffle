// The one thing a server has to tell whoever runs it, on a card over its channels.
use super::*;
use crate::{discord::perm, server_settings::access::Page};

const COMMUNITY_FROM: u32 = 1000;
const LIMIT_NEAR: u32 = 10_000;
const LIMIT_HELP: &str = "https://support.discord.com/hc/en-us/search?query=server+member+limit";
// The account's two-factor settings are on Discord's site.
const ACCOUNT_SITE: &str = "https://discord.com/app";
// A notice's height before it's laid out: its text at the list's usual width and its button.
const NOTICE_HEIGHT: f32 = 168.;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Notice {
    Community,
    NearLimit(u32),
    TwoFactor,
    Alone,
}

impl Notice {
    // What it's kept closed under; None can't be closed.
    fn key(self) -> Option<&'static str> {
        match self {
            Self::Community => Some("community"),
            Self::NearLimit(_) => Some("limit"),
            Self::TwoFactor => None,
            Self::Alone => Some("alone"),
        }
    }

    fn text(self) -> String {
        match self {
            Self::Community => "Get custom features and tools that can help you run your community.".into(),
            Self::NearLimit(most) => format!("Your server is approaching its member size limit. To grow past {} members, you need to send in a request.", crate::link_preview::grouped(most.into())),
            Self::TwoFactor => "This server requires members with moderation powers to have Multi-Factor Authentication. You cannot take any moderation actions until you enable it.".into(),
            Self::Alone => "An adventure begins. Let's add some friends!".into(),
        }
    }

    fn action(self) -> &'static str {
        match self {
            Self::Community | Self::NearLimit(_) => "Learn More",
            Self::TwoFactor => "Resolve",
            Self::Alone => "Invite to Server",
        }
    }
}

// The first that applies, in Discord's order. `two_factor`: whether your account has it, None while unknown.
fn notice_for(guild: &Guild, me: &str, two_factor: Option<bool>, closed: impl Fn(&str) -> bool) -> Option<Notice> {
    let runs = guild.can(me, perm::MANAGE_GUILD);
    let owns = guild.owner_id.as_deref() == Some(me);
    let community = guild.can(me, perm::ADMINISTRATOR) && guild.member_count >= COMMUNITY_FROM && !guild.has_feature("COMMUNITY");
    let near = runs && guild.max_members > 0 && guild.member_count + LIMIT_NEAR >= guild.max_members;
    let locked = guild.mfa_level == 1 && two_factor == Some(false) && guild.granted(me) & perm::TWO_FACTOR != 0;
    [
        (community, Notice::Community),
        (near, Notice::NearLimit(guild.max_members)),
        (locked, Notice::TwoFactor),
        (owns && guild.member_count == 1, Notice::Alone),
    ]
    .into_iter()
    .find(|(applies, notice)| *applies && !notice.key().is_some_and(&closed))
    .map(|(_, notice)| notice)
}

impl Waffle {
    pub(crate) fn notice_closed(&self, kind: &str, id: &str) -> bool {
        self.prefs.notices_closed.iter().any(|n| n.split_once(':') == Some((kind, id)))
    }

    /// The × that closes a notice over the channel list for good.
    pub(crate) fn notice_close(&self, kind: &'static str, id: &str, cx: &mut Context<Self>) -> ui::Button {
        let key = format!("{kind}:{id}");
        let close = ui::Button::new(SharedString::from(format!("notice-close-{key}"))).variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::IconXs).icon(Glyph::X).tooltip_text("Dismiss");
        close.on_click(cx.listener(move |this, _, _, cx| {
            cx.stop_propagation();
            let key = key.clone();
            this.update_prefs(cx, move |p| p.notices_closed.push(key));
        }))
    }

    pub(super) fn server_notice(&self, guild: &Guild, cx: &mut Context<Self>) -> Option<(AnyElement, f32)> {
        let notice = notice_for(guild, self.my_id(), self.my_account.mfa_enabled, |kind| self.notice_closed(kind, &guild.id))?;
        let guild_id = guild.id.clone();
        let act = ui::Button::new("server-notice-act").size(ui::ButtonSize::Sm).variant(ui::ButtonVariant::Secondary).child(notice.action()).on_click(cx.listener(move |this, _, window, cx| match notice {
            Notice::Community => {
                this.open_server_settings(guild_id.clone(), window, cx);
                this.open_server_page(Page::Community, cx);
            }
            Notice::NearLimit(_) => cx.open_url(LIMIT_HELP),
            Notice::TwoFactor => cx.open_url(ACCOUNT_SITE),
            Notice::Alone => this.invite_to_server(guild_id.clone(), window, cx),
        }));
        let head = ui::row()
            .items_start()
            .gap_1()
            .child(div().flex_1().min_w_0().text_color(palette::text(cx)).child(notice.text()))
            .children(notice.key().map(|kind| self.notice_close(kind, &guild.id, cx)));
        Some((ui::Card::new(cx).flex_none().p_3().gap_2().child(head).child(ui::row().child(act)).into_any_element(), NOTICE_HEIGHT))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::discord::Role;

    fn guild(permissions: u64, member_count: u32) -> Guild {
        Guild { id: "g".into(), roles: vec![Role { id: "g".into(), permissions, ..Default::default() }], member_count, ..Default::default() }
    }

    #[test]
    fn a_server_says_one_thing_at_a_time() {
        let mut big = guild(perm::ADMINISTRATOR, 495_000);
        big.max_members = 500_000;
        assert_eq!(notice_for(&big, "me", None, |_| false), Some(Notice::Community));
        assert_eq!(notice_for(&big, "me", None, |kind| kind == "community"), Some(Notice::NearLimit(500_000)));
        assert_eq!(notice_for(&big, "me", None, |_| true), None);
        assert_eq!(notice_for(&guild(0, 495_000), "me", None, |_| false), None, "only for who runs it");
    }

    #[test]
    fn moderating_without_two_factor_can_t_be_waved_away() {
        let mut strict = guild(perm::KICK_MEMBERS, 40);
        strict.mfa_level = 1;
        assert_eq!(notice_for(&strict, "me", Some(false), |_| true), Some(Notice::TwoFactor));
        assert_eq!(notice_for(&strict, "me", Some(true), |_| false), None);
        assert_eq!(notice_for(&strict, "me", None, |_| false), None, "not known yet");
    }

    #[test]
    fn alone_in_your_own_server() {
        let mine = Guild { owner_id: Some("me".into()), ..guild(0, 1) };
        assert_eq!(notice_for(&mine, "me", None, |_| false), Some(Notice::Alone));
        assert_eq!(notice_for(&Guild { member_count: 2, ..mine }, "me", None, |_| false), None);
    }
}
