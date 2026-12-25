// The cards under an invite link: what you were asked into and by whom, and what's left of an invite that died.
use chrono::DateTime;
use gpui_kit::{AnyElement, App, FontWeight, SharedString, div, img, prelude::*, px};

use super::{CardContext, card, grouped};
use crate::{
    discord::{Invite, InviteTarget, Status},
    icons::Glyph,
    palette,
    ui::{self, Icon, RADIUS_MD, Squircle},
};

pub(super) const WIDTH: f32 = 400.;
pub(super) const ICON: f32 = 48.;
// The mark in a dead invite's tile, and a server's banner over its card.
const DEAD_ICON: f32 = 22.;
const BANNER: f32 = 96.;

fn caption(kind: InviteTarget, mine: bool, app: Option<&str>) -> String {
    let into = match kind {
        InviteTarget::Server => "join a server",
        InviteTarget::Voice => "join a voice channel",
        InviteTarget::Stage => "join a stage channel",
        InviteTarget::Stream => "watch a stream",
        InviteTarget::Group => "join a group DM",
        InviteTarget::Play => match app {
            Some(app) if mine => return format!("You sent an invite to play {app}"),
            Some(app) => return format!("You've been invited to play {app}"),
            None => "play",
        },
        InviteTarget::Friend => return if mine { "You sent a friend link" } else { "You've got a friend link" }.into(),
    };
    if mine { format!("You sent an invite to {into}") } else { format!("You've been invited to {into}") }
}

// "Est. May 2019", from the day the server's id was made.
pub(crate) fn established(guild_id: &str) -> Option<String> {
    guild_id.parse::<u64>().ok()?;
    let made = DateTime::from_timestamp_millis(crate::server_settings::view::snowflake_ms(guild_id))?;
    Some(format!("Est. {}", made.format("%b %Y")))
}

fn button(id: &str, label: &'static str) -> ui::Button {
    ui::Button::new(SharedString::from(format!("{id}-act"))).child(label)
}

pub(super) fn invite_card(id: String, code: &str, invite: &Invite, ctx: &CardContext, cx: &App) -> AnyElement {
    let joined = ctx.joined.contains(&invite.guild_id);
    let paused = !joined && invite.features.iter().any(|f| f == "INVITES_DISABLED");
    let person = invite.kind == InviteTarget::Friend;
    let small = |text: String| div().text_size(ui::TEXT_XS).line_height(ui::LINE_XS).text_color(palette::muted(cx)).child(text);
    let count = |n: Option<u64>, label: &'static str, dot: gpui_kit::Hsla| n.map(|n| ui::row().gap_1p5().child(div().size_2().rounded_full().bg(dot)).child(format!("{} {label}", grouped(n))));
    let counts = ui::row()
        .items_stretch()
        .flex_wrap()
        .gap_x_3()
        .text_size(ui::TEXT_XS)
        .text_color(palette::muted(cx))
        .children(count(invite.online, "Online", palette::status_in(Status::Online, cx)))
        .children(count(invite.members, if invite.members == Some(1) { "Member" } else { "Members" }, palette::faint(cx)))
        .children(established(&invite.guild_id));
    let glyph = match invite.kind {
        InviteTarget::Voice | InviteTarget::Stream => Some(Glyph::VolumeHigh),
        InviteTarget::Stage => Some(Glyph::Stage),
        _ => None,
    };
    let place = glyph.zip(invite.channel.clone()).map(|(glyph, name)| ui::row().gap_1().text_size(ui::TEXT_XS).text_color(palette::text(cx)).child(Icon::new(glyph).size(ui::ICON_SM).flex_none()).child(ui::line(name)));
    let icon = match (&invite.icon, person) {
        (Some(url), true) => ui::Avatar::new(url.clone(), ICON).flex_none().into_any_element(),
        _ => ui::server_tile(invite.icon.as_deref(), &invite.name, ICON, cx).into_any_element(),
    };
    let this = ctx.this.clone();
    let action = match joined {
        true => {
            let guild_id = invite.guild_id.clone();
            Some(button(&id, "Go to Server").variant(ui::ButtonVariant::Secondary).on_click(move |_, window, cx| {
                cx.stop_propagation();
                let guild_id = guild_id.clone();
                this.update(cx, |this, cx| this.open_guild(Some(guild_id), window, cx)).ok();
            }))
        }
        // Your own friend link, or a server that isn't taking anyone: nothing to press.
        false if paused || person && ctx.mine => None,
        false => {
            let code = code.to_owned();
            let label = if person { "Add Friend" } else { "Join" };
            Some(button(&id, label).on_click(move |_, _, cx| {
                cx.stop_propagation();
                let code = code.clone();
                this.update(cx, |this, cx| this.join_invite(code, cx)).ok();
            }))
        }
    };
    let name = ui::line(invite.name.clone()).text_size(ui::TEXT_MD).font_weight(FontWeight::MEDIUM).text_color(palette::strong(cx));
    let text = ui::col().min_h_0().flex_1().gap_0p5().child(name).children(place).child(counts);
    let row = ui::row().gap_3().child(icon).child(text).children(action.map(|a| div().flex_none().child(a)));
    let banner = invite.banner.clone().map(|url| img(url).w_full().h(px(BANNER)).squircle(RADIUS_MD).object_fit(gpui_kit::ObjectFit::Cover));
    let about = invite.description.clone().filter(|_| !paused).map(|text| small(text).line_clamp(3));
    let closed = paused.then(|| small("Invites are currently paused for this server. Please try again later.".into()));
    frame(id, caption(invite.kind, ctx.mine, invite.app.as_deref()), cx).children(banner).child(row).children(about).children(closed).into_any_element()
}

pub(super) fn invalid_invite(id: String, ctx: &CardContext, cx: &App) -> AnyElement {
    let (above, under) = match ctx.mine {
        true => ("You sent an invite, but...", "Try sending a new invite!".to_owned()),
        false => ("You received an invite, but...", format!("Ask {} for a new invite!", ctx.from)),
    };
    let tile = ui::row().size(px(ICON)).flex_none().squircle(RADIUS_MD).bg(palette::selected(cx)).justify_center().text_color(palette::faint(cx)).child(Icon::new(Glyph::Prohibit).size(px(DEAD_ICON)));
    let text = ui::col()
        .min_h_0()
        .flex_1()
        .gap_0p5()
        .child(div().text_size(ui::TEXT_MD).font_weight(FontWeight::MEDIUM).text_color(palette::strong(cx)).child("Invalid Invite"))
        .child(ui::line(under).text_size(ui::TEXT_XS).text_color(palette::muted(cx)));
    frame(id, above.to_owned(), cx).child(ui::row().gap_3().child(tile).child(text)).into_any_element()
}

// The caption over whatever the invite has to show.
fn frame(id: String, caption: String, cx: &App) -> gpui_kit::Stateful<gpui_kit::Div> {
    card(id, WIDTH, cx).flex_col().gap_2p5().child(ui::line(caption).text_size(ui::TEXT_XS).text_color(palette::faint(cx)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_caption_reads_from_your_side() {
        assert_eq!(caption(InviteTarget::Server, false, None), "You've been invited to join a server");
        assert_eq!(caption(InviteTarget::Stream, true, None), "You sent an invite to watch a stream");
        assert_eq!(caption(InviteTarget::Friend, true, None), "You sent a friend link");
        assert_eq!(caption(InviteTarget::Play, false, Some("Trivia")), "You've been invited to play Trivia");
        assert_eq!(caption(InviteTarget::Play, false, None), "You've been invited to play");
    }

    #[test]
    fn a_server_says_when_it_began() {
        assert_eq!(established("81384788765712384").as_deref(), Some("Est. Aug 2015"));
        assert_eq!(established(""), None);
    }
}
