// What stands in a profile's place: the question before opening someone you blocked or ignored, the line for
// one that wouldn't load, and the one for a profile kept to friends.
use gpui_kit::{Context, Div, FontWeight, SharedString, prelude::*};

use super::{AVATAR, Ink, LoadFailure, ProfileCard, decorated_avatar, profile_key, profile_skeleton};
use crate::{
    Waffle,
    discord::{Profile, Relation},
    icons::Glyph,
    ui::{self, Icon, Squircle},
};

// Discord's line under "Show Profile?".
fn gate_line(name: &str, blocked: bool) -> String {
    let done = if blocked { "blocked" } else { "ignored" };
    format!("You {done} {name}, so just making sure. They won't be notified, and will still be {done}")
}

impl Waffle {
    pub(super) fn asks_before_showing(&self, user_id: &str) -> bool {
        self.relation(user_id) == Some(Relation::Blocked) || (self.ignored.contains(user_id) && !self.prefs.show_ignored_profiles)
    }

    pub(super) fn profile_gate(&self, card: &ProfileCard, ink: Ink, cx: &mut Context<Self>) -> Div {
        let blocked = self.relation(&card.user.id) == Some(Relation::Blocked);
        let show = ui::Button::new("profile-gate-show").variant(ui::ButtonVariant::Secondary).w_full().justify_center().child("Yes, show profile").on_click(cx.listener(|this, _, _, cx| {
            if let Some(card) = this.profile_card.as_mut() {
                card.gated = false;
            }
            this.redraw_overlays(cx);
        }));
        let never = (!blocked).then(|| {
            ui::Button::new("profile-gate-never").variant(ui::ButtonVariant::Link).child("Don't show again").on_click(cx.listener(|this, _, _, cx| {
                this.update_prefs(cx, |p| p.show_ignored_profiles = true);
                if let Some(card) = this.profile_card.as_mut() {
                    card.gated = false;
                }
                this.redraw_overlays(cx);
            }))
        });
        ui::col()
            .items_center()
            .p_6()
            .gap_3()
            .text_center()
            .child(decorated_avatar(&card.user.avatar, None, AVATAR, None, ink.top))
            .child(gpui_kit::div().text_size(ui::TEXT_LG).font_weight(FontWeight::SEMIBOLD).text_color(ink.strong).child("Show Profile?"))
            .child(gpui_kit::div().text_size(ui::TEXT_SM).text_color(ink.text).child(gate_line(&card.user.name, blocked)))
            .child(show)
            .children(never)
    }

    // Where the fetched sections go before there are any: a skeleton while they load, else why they won't come.
    pub(super) fn profile_pending(&self, card: &ProfileCard, ink: Ink, cx: &mut Context<Self>) -> Option<Div> {
        if card.profile.is_some() {
            return None;
        }
        let Some(failed) = card.failed else { return Some(profile_skeleton(cx)) };
        let line = ui::row().gap_2().text_size(ui::TEXT_SM).text_color(ink.muted).child(Icon::new(Glyph::WarningCircle).size(ui::ICON_MD).flex_none()).child(ui::col().flex_1().child("Unable to load parts of profile"));
        let retry = (failed == LoadFailure::Retry).then(|| ui::Button::new("profile-retry").variant(ui::ButtonVariant::Link).child("Retry").on_click(cx.listener(|this, _, _, cx| this.retry_profile(cx))));
        Some(line.children(retry))
    }

    fn retry_profile(&mut self, cx: &mut Context<Self>) {
        let Some(card) = self.profile_card.as_mut() else { return };
        card.failed = None;
        let (user, guild_id) = (card.user.clone(), card.guild_id.clone());
        self.profiles.retry(&profile_key(&user.id, guild_id.as_deref()));
        self.fetch_profile(user, guild_id, cx);
        cx.notify(); // lint-allow(global-notify): the retry draws in the popout and in the DM panel
    }

    pub(super) fn private_notice(&self, card: &ProfileCard, profile: &Profile, ink: Ink) -> Option<Div> {
        if !profile.private || self.my_id() == card.user.id {
            return None;
        }
        let who = if profile.username.is_empty() { &card.user.name } else { &profile.username };
        let text = SharedString::from(format!("{who}'s profile is private, so some info is hidden. Add them as a friend to see more."));
        let words = ui::col().flex_1().gap_0p5().child(gpui_kit::div().font_weight(FontWeight::SEMIBOLD).text_color(ink.strong).child("Private Profile")).child(text);
        // lint-allow(custom-badge): ui::Alert takes a palette fill; this notice wears the profile theme's tint (Ink), as the card's other tiles do.
        Some(ui::row().items_start().p_3().gap_2().squircle(ui::RADIUS_LG).bg(ink.tile).text_size(ui::TEXT_SM).text_color(ink.text).child(Icon::new(Glyph::EyeSlash).size(ui::ICON_MD).flex_none().text_color(ink.muted)).child(words))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_gate_says_which_it_was() {
        assert_eq!(gate_line("Mira", true), "You blocked Mira, so just making sure. They won't be notified, and will still be blocked");
        assert_eq!(gate_line("Mira", false), "You ignored Mira, so just making sure. They won't be notified, and will still be ignored");
    }
}
