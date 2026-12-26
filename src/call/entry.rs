// Discord's ways into a voice channel's stage: the entry tile at the grid's end (Start An Activity with company,
// Invite to Voice alone) and the join screen of a voice channel you're looking at but not in.
use super::*;
use crate::ui::Icon;
use crate::{illustration::Illustration, ui};

// Under this width the entry tile is just its one button.
const ENTRY_FULL: f32 = 250.;
// The join screen shows at most this many faces.
const JOIN_FACES: usize = 5;
// A face on the join screen: the avatar inside its speaking ring's room.
const JOIN_FACE: f32 = 48.;
// A live stream's thumbnail on the join screen, 16:9.
const JOIN_STREAM: f32 = 320.;
// The alone stage: our tile, the art under it, and room above the control bar.
const ALONE_TILE: f32 = 240.;
const ALONE_ART: f32 = 160.;
const ALONE_FOOT: f32 = 88.;

impl Waffle {
    // Which entry tile the grid ends with: `Some(true)` alone (Invite to Voice), `Some(false)` with company and no
    // game running (Start An Activity, until dismissed). Server voice only.
    pub(super) fn entry_kind(&self) -> Option<bool> {
        let call = self.call.as_ref()?;
        call.guild_id.as_ref()?;
        let alone = self.participants().len() <= 1;
        let playing = !self.activity_tiles().is_empty();
        match (alone, playing || self.stage_ui.entry_hidden || !self.prefs.activity_card) {
            (true, _) => Some(true),
            (false, false) => Some(false),
            (false, true) => None,
        }
    }

    pub(super) fn entry_tile(&self, alone: bool, w: f32, cx: &mut Context<Self>) -> AnyElement {
        let ground = gpui_kit::linear_gradient(180., gpui_kit::linear_color_stop(palette::stage::accent().opacity(0.22), 0.), gpui_kit::linear_color_stop(gpui_kit::transparent_black(), 0.8));
        let card = ui::col().id("call-entry").relative().w(px(w)).h(px(w * 9. / 16.)).flex_none().squircle(RADIUS_LG).overflow_hidden().bg(stage::ended()).items_center().justify_center().gap_2p5().p_3().text_center();
        let card = card.child(div().absolute().inset_0().bg(ground));
        let invite = self.call.as_ref().and_then(|c| Some((c.guild_id.clone()?, c.channel.id.clone())));
        let invite_button = move |cx: &mut Context<Self>| {
            let invite = invite.clone();
            ui::Button::new("entry-invite").scope(ui::ButtonScope::Art).child("Invite to Voice").on_click(cx.listener(move |this, _, window, cx| {
                if let Some((guild, channel)) = invite.clone() {
                    this.show_invite(guild, channel, window, cx);
                }
            }))
        };
        let choose = |scope: ui::ButtonScope, cx: &mut Context<Self>| {
            ui::Button::new("entry-activity").scope(scope).child("Choose Activity").on_click(cx.listener(|this, e: &gpui_kit::ClickEvent, window, cx| this.toggle_launcher(e.position(), window, cx)))
        };
        let pitch = div().text_size(ui::TEXT_SM).text_color(stage::muted()).child("Looking for something to do? Start a game or video playlist instantly.");
        if w < ENTRY_FULL {
            return match alone {
                true => card.child(invite_button(cx)),
                false => card.child(ui::Button::new("entry-activity").scope(ui::ButtonScope::Art).child("Start An Activity").on_click(cx.listener(|this, e: &gpui_kit::ClickEvent, window, cx| this.toggle_launcher(e.position(), window, cx)))),
            }
            .into_any_element();
        }
        if alone {
            return card
                .child(Icon::new(Glyph::ActivitiesFill).size_8().text_color(palette::logo()))
                .child(pitch)
                .child(ui::row().gap_2().child(invite_button(cx)).child(choose(ui::ButtonScope::Stage, cx)))
                .into_any_element();
        }
        let dismiss = |this: &mut Self, cx: &mut Context<Self>| {
            this.stage_ui.entry_hidden = true;
            this.redraw(Column::Main, cx);
        };
        card.child(div().absolute().top_2().right_2().child(stage_icon_button("entry-close", Glyph::X, "Close", false, cx).on_click(cx.listener(move |this, _, _, cx| dismiss(this, cx)))))
            .child(div().text_size(ui::TEXT_MD).font_weight(FontWeight::SEMIBOLD).text_color(stage::strong()).child("Start An Activity"))
            .child(pitch)
            .child(choose(ui::ButtonScope::Art, cx))
            .child(ui::Button::new("entry-never").variant(ui::ButtonVariant::Ghost).scope(ui::ButtonScope::Stage).child("Don't show again").on_click(cx.listener(|this, _, _, cx| this.update_prefs(cx, |p| p.activity_card = false))))
            .into_any_element()
    }

    // Alone in a server's voice channel: our tile, the spot art, and the ways to company (Invite to Voice leads).
    pub(super) fn alone_stage(&self, own: &Tile, shown: f32, cx: &mut Context<Self>) -> AnyElement {
        let invite = self.call.as_ref().and_then(|c| Some((c.guild_id.clone()?, c.channel.id.clone())));
        let invite_button = ui::Button::new("alone-invite").icon(Glyph::GroupPlus).child("Invite to Voice").on_click(cx.listener(move |this, _, window, cx| {
            if let Some((guild, channel)) = invite.clone() {
                this.show_invite(guild, channel, window, cx);
            }
        }));
        let choose = ui::Button::new("alone-activity").scope(ui::ButtonScope::Stage).icon(Glyph::ActivitiesFill).child("Choose Activity").on_click(cx.listener(|this, e: &gpui_kit::ClickEvent, window, cx| this.toggle_launcher(e.position(), window, cx)));
        ui::col()
            .id("call-alone")
            .size_full()
            .items_center()
            .justify_center()
            .gap_3()
            .p_6()
            .pb(px(ALONE_FOOT))
            .text_center()
            .child(self.tile(own, TileSize::Card(ALONE_TILE), shown, cx))
            .child(gpui_kit::img(Illustration::FriendsOnline.path(cx)).w(px(ALONE_ART)).h(px(ALONE_ART * crate::illustration::SHAPE)).flex_none())
            .child(div().text_size(ui::TEXT_LG).font_weight(FontWeight::BOLD).text_color(stage::strong()).child("No one's around to hang out with"))
            .child(div().text_size(ui::TEXT_SM).text_color(stage::muted()).child("Invite friends in, or start an activity while you wait."))
            .child(ui::row().gap_2().child(invite_button).child(choose))
            .into_any_element()
    }

    // A live stage picked from the channel list: looked at first, joined from its button. In another call the
    // click joins as any voice channel's does, since that call has the stage view.
    pub(crate) fn preview_stage(&mut self, channel: &discord::Channel, cx: &mut Context<Self>) -> bool {
        let live = self.voice_guild(channel).and_then(|id| self.guilds.iter().find(|g| g.id == id)).is_some_and(|g| g.stage(&channel.id).is_some());
        if !live || self.call.is_some() {
            return false;
        }
        self.stage_ui.join = Some(channel.clone());
        self.call_view = true;
        cx.notify(); // lint-allow(global-notify): call_view swaps the main column and the nav selection
        true
    }

    // A voice channel left while looking at it: who's in it (up to five faces), and Join Voice, or Channel Locked
    // when we can't connect.
    pub(crate) fn join_screen(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let channel = self.stage_ui.join.clone()?;
        let guild = self.voice_guild(&channel).and_then(|id| self.guilds.iter().find(|g| g.id == id));
        let people: Vec<VoiceState> = guild.into_iter().flat_map(|g| g.voice_states.iter()).filter(|v| v.channel_id.as_deref() == Some(channel.id.as_str())).cloned().collect();
        // A live stage shows its topic and who speaks on it; its audience is only counted.
        let topic = guild.and_then(|g| g.stage(&channel.id)).map(|s| s.topic.clone());
        let heads = people.len();
        let people: Vec<VoiceState> = people.into_iter().filter(|p| topic.is_none() || p.on_stage() == discord::OnStage::Speaker).collect();
        let line = match topic {
            Some(_) => format!("{} speaking · {} in audience", people.len(), heads - people.len()),
            None => in_voice_line(&people.iter().map(|p| self.voice_name(p, cx).to_string()).collect::<Vec<_>>()),
        };
        let faces = people.iter().take(JOIN_FACES).map(|p| {
            let avatar = p.user.as_ref().map(|u| u.avatar.clone()).unwrap_or_else(|| self.user_avatar(&p.user_id, cx));
            ui::row().size(px(JOIN_FACE)).flex_none().justify_center().child(ui::Avatar::new(avatar, ui::AVATAR_XL))
        }).collect::<Vec<_>>();
        let streams = people.iter().filter(|p| p.streaming).map(|p| self.join_stream(&p.user_id, cx)).collect::<Vec<_>>();
        let locked = !self.can_in(&channel.id, crate::discord::perm::CONNECT);
        let join = channel.clone();
        let button = ui::Button::new("join-voice").scope(ui::ButtonScope::Art).child(match (locked, topic.is_some()) {
            (true, _) => "Channel Locked",
            (false, true) => "Join Stage",
            (false, false) => "Join Voice",
        }).disabled(locked).on_click(cx.listener(move |this, _, _, cx| {
            this.join_voice(join.clone(), cx);
        }));
        let glow = gpui_kit::linear_gradient(180., gpui_kit::linear_color_stop(palette::stage::accent().opacity(0.18), 0.), gpui_kit::linear_color_stop(gpui_kit::transparent_black(), 0.6));
        let head = ui::row().h(px(FOCUS_HEAD)).gap_2().text_color(stage::strong()).child(Icon::new(if topic.is_some() { Glyph::Stage } else { Glyph::VolumeHigh }).size(ui::ICON_XL).text_color(stage::muted())).child(ui::line(channel.name.clone()).text_size(ui::TEXT_MD).font_weight(FontWeight::SEMIBOLD));
        Some(
            ui::col()
                .id("call-join")
                .relative()
                .size_full()
                .bg(stage::bg())
                .text_color(stage::text())
                .child(div().absolute().inset_0().bg(glow))
                // Not in the call: its chat can't be open beside this screen.
                .child(self.stage_head(head, true))
                .child(
                    ui::col()
                        .flex_1()
                        .items_center()
                        .justify_center()
                        .gap_2()
                        .p_6()
                        .text_center()
                        .when(!streams.is_empty(), |c| c.child(ui::row().flex_wrap().justify_center().gap_3().pb_2().children(streams)))
                        .child(ui::row().flex_wrap().justify_center().gap_2().children(faces))
                        .child(ui::line(topic.unwrap_or_else(|| channel.name.clone())).max_w_full().text_size(ui::TEXT_LG).font_weight(FontWeight::SEMIBOLD).text_color(stage::strong()))
                        .child(div().text_size(ui::TEXT_SM).child(line))
                        .child(button),
                )
                .into_any_element(),
        )
    }
}

impl Waffle {
    // Someone live in the channel: their stream's latest thumbnail under LIVE, their name below it.
    fn join_stream(&self, streamer: &str, cx: &mut Context<Self>) -> Div {
        let thumb = div()
            .relative()
            .w(px(JOIN_STREAM))
            .aspect_ratio(16. / 9.)
            .flex_none()
            .child(super::stream_fill(ui::RADIUS_MD).absolute().inset_0())
            .children(self.stream_preview(streamer).map(|url| ui::media(url, ui::all(ui::RADIUS_MD)).absolute().inset_0().size_full().object_fit(gpui_kit::ObjectFit::Cover)))
            .child(ui::Badge::live().absolute().top_2().left_2());
        ui::col().w(px(JOIN_STREAM)).gap_1().child(thumb).child(ui::line(self.user_name(streamer, cx)).text_size(ui::TEXT_SM).text_color(stage::strong()))
    }
}

// Discord's line under the join screen's title.
fn in_voice_line(names: &[String]) -> String {
    match names {
        [] => "No one is currently in voice".into(),
        [a] => format!("{a} is currently in voice"),
        [a, b] => format!("{a} and {b} are currently in voice"),
        [a, b, rest @ ..] => format!("{a}, {b}, and {} other{} are currently in voice", rest.len(), if rest.len() == 1 { "" } else { "s" }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_join_line_names_who_is_in_voice() {
        let names = |n: &[&str]| n.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(in_voice_line(&[]), "No one is currently in voice");
        assert_eq!(in_voice_line(&names(&["Mira"])), "Mira is currently in voice");
        assert_eq!(in_voice_line(&names(&["Mira", "Bao"])), "Mira and Bao are currently in voice");
        assert_eq!(in_voice_line(&names(&["Mira", "Bao", "Yuzu"])), "Mira, Bao, and 1 other are currently in voice");
        assert_eq!(in_voice_line(&names(&["Mira", "Bao", "Yuzu", "Kenji"])), "Mira, Bao, and 2 others are currently in voice");
    }
}
