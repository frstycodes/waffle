// The Direct Messages list's rows.
use std::collections::{HashMap, HashSet};

use gpui_kit::{AnyElement, Context, Div, FontWeight, SharedString, div, prelude::*, px};

use super::{RowState, channel_row, draft_mark, row_action, row_gap};
use crate::ui::Icon;
use crate::{
    Waffle,
    active_now::voice_seats,
    discord::{Channel, Guild, VoiceState},
    icons::Glyph,
    layout::{decorated_avatar, playing_avatar},
    palette,
    panel::{PlateRow, avatar_mark, row_nameplate},
    ui,
};

// Two lines beside a 32px avatar.
pub(super) fn dm_row_height() -> f32 {
    ui::by_density(40., 44., 50.)
}
// The face of someone muted, ignored or blocked.
const DIMMED: f32 = 0.5;
// How far past each edge of the view rows are built, so a fast scroll doesn't outrun them before the next frame.
const OVERSCAN: f32 = 400.;
// How much of the list is built before it has been laid out once and its position is known.
const FIRST_PAINT: f32 = 1200.;

impl Waffle {
    // The DM list's rows from child `first` of the channel list on: only those in view (and `OVERSCAN` either
    // side) are built, with spacers holding the rest's height. The list can run to hundreds, and every scroll
    // step redraws the sidebar, so building every row made scrolling choppy. Every row is the same height,
    // so the range follows from the scroll offset and where the block sat in the last layout.
    pub(super) fn dm_rows(&self, dms: &[Channel], list: &crate::sortable::List, keys: &ui::Roving, first: usize, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let heights = vec![dm_row_height(); dms.len()];
        let scroll = &self.channels_scroll;
        let (range, before, after) = match scroll.bounds_for_item(first) {
            // Child bounds are laid out unscrolled; the offset runs negative as the list scrolls down.
            Some(block) => ui::visible_rows(&heights, row_gap(), f32::from(block.top() - scroll.bounds().top()), -f32::from(scroll.offset().y), f32::from(scroll.bounds().size.height), OVERSCAN),
            None => ui::visible_rows(&heights, row_gap(), 0., 0., FIRST_PAINT, 0.),
        };
        let spacer = |height: f32| (height > 0.).then(|| div().flex_none().h(px(height)).into_any_element());
        let voice = voice_by_user(&self.guilds, &self.dm_voice, &dms[range.clone()], &self.dms);
        spacer(before).into_iter().chain(dms[range].iter().map(|c| list.item(&c.id, super::windowed::keyed(keys, &c.id, self.dm_row(c, &voice, cx))))).chain(spacer(after)).collect()
    }

    // A conversation: the person, then one line on what they're doing.
    pub(super) fn dm_row(&self, channel: &Channel, voice: &HashMap<String, (bool, Channel)>, cx: &mut Context<Self>) -> AnyElement {
        let selected = self.channel.as_ref().is_some_and(|c| c.id == channel.id);
        let settings = self.guild_settings.get("@me");
        let muted = settings.is_some_and(|s| s.channel_muted(&channel.id));
        let unread = self.unread(&channel.id) && !muted;
        let person = channel.recipient.as_ref();
        let blocked = person.is_some_and(|u| self.relation(&u.id) == Some(crate::discord::Relation::Blocked));
        let ignored = person.is_some_and(|u| self.ignored.contains(&u.id));
        let presence = channel.recipient.as_ref().and_then(|u| self.presence_of(&u.id, cx));
        let hovered = self.hovered_row.as_deref() == Some(channel.id.as_str());
        // The presence ring is the row's own fill, solid even over the window's backdrop, so the mark keeps its contrast.
        let sidebar = palette::surface(palette::Level::Sidebar, cx);
        let ring = match (selected, hovered) {
            (true, _) => ui::over(sidebar, palette::selected(cx)),
            (false, true) => ui::over(sidebar, palette::hover(cx)),
            (false, false) => sidebar,
        };
        // Discord plays the avatar, decoration and nameplate while the row is hovered or open.
        let animate = (selected || hovered) && crate::presence::may_animate();
        let typing = !self.typers_in(&channel.id).is_empty();
        // In a 1:1 DM Discord shows typing on the avatar, as its presence mark turned into the typing pill.
        let dm_typing = typing && channel.recipient.is_some();
        let mark = avatar_mark(presence.as_ref(), dm_typing);
        let face = match &channel.recipient {
            Some(user) if animate => playing_avatar(&format!("dm-{}", channel.id), &user.avatar, user.decoration.as_deref(), 32., mark, ring).morph(format!("dm-presence-{}", channel.id)).into_any_element(),
            Some(user) => decorated_avatar(&user.avatar, user.decoration.as_deref(), 32., mark, ring).morph(format!("dm-presence-{}", channel.id)).into_any_element(),
            None => ui::dm_face(&channel.face(), 32., ring),
        };
        let faint = palette::faint(cx);
        let call_line = self.dm_call_line(&channel.id, cx);
        // Built twice on a nameplated row: the second, invisible, sizes the nameplate's mask (`key` keeps ids apart).
        // Discord's second line: only what they're doing (the member list's activity line), never the status
        // word; a group counts its members.
        let line = |key: &str, cx: &gpui_kit::App| -> Option<Div> {
            let official = channel.recipient.as_ref().is_some_and(|u| u.official).then(|| div().child("Official Discord Message"));
            let line = match (typing && !dm_typing, presence.clone(), channel.recipient.as_ref()) {
                (true, _, _) => Some(div().child(ui::Spinner::new(SharedString::from(format!("dm-typing-{}{key}", channel.id)), faint, 10.)).child("Typing…")),
                (false, Some(p), Some(user)) => crate::panel::activity_status(user, &p, voice.get(&user.id).cloned()).map(|status| div().child(status.line(cx))),
                (false, Some(_), None) => None,
                // A group always counts us and at least one other, so never "1 Member".
                (false, None, _) => (!channel.recipients.is_empty()).then(|| div().child(format!("{} Members", channel.recipients.len() + 1))),
            };
            call_line.map(|(glyph, label, ink)| div().child(Icon::new(glyph).size(ui::ICON_SM).flex_none().text_color(ink)).child(div().text_color(ink).child(label))).or(official).or(line)
        };
        let this = cx.weak_entity();
        let name_style = person.and_then(|u| u.name_style.as_ref()).filter(|_| self.prefs.display_name_styles);
        let name = |key: &str| {
            let show = if animate { crate::profile::NameShow::Playing(format!("dm-effect-{}{key}", channel.id).into()) } else { crate::profile::NameShow::Plain };
            crate::profile::styled_name(&crate::streamer_mode::dm_name(channel), name_style, ring, show)
        };
        let names = |key: &str, cx: &gpui_kit::App| {
            ui::col().min_h_0()
                .flex_1()
                .child(
                    ui::row()
                        .gap_1()
                        .child(ui::row().text_size(ui::TEXT_MD).line_height(ui::LINE_SM).font_weight(FontWeight::MEDIUM).child(name(key)))
                        .children(channel.recipient.as_ref().and_then(|u| u.tag.as_ref()).map(|tag| crate::profile::tag_chip(tag, &format!("dm-{}{key}", channel.id), this.clone())))
                        .when(channel.recipient.as_ref().is_some_and(|u| u.official), |r| r.child(ui::Badge::new("OFFICIAL").variant(ui::BadgeVariant::Accent).icon(Glyph::Checkmark))),
                )
                .children(line(key, cx).map(|l| l.flex().items_center().gap_1().min_w_0().text_size(ui::TEXT_XS).text_color(faint)))
        };
        // The open conversation keeps its nameplate, still; it moves only under the pointer.
        let plate = channel.recipient.as_ref().and_then(|u| u.nameplate.as_ref()).filter(|_| selected || hovered).map(|plate| {
            // The row's fills laid solid on the sidebar's own surface, as the user panel's nameplate is.
            let surface = palette::surface(palette::Level::Sidebar, cx);
            let fill = |wash: gpui_kit::Hsla| ui::mix(surface, wash.opacity(1.), wash.a);
            let fills = if selected { (fill(palette::selected(cx)), None) } else { (surface, Some(fill(palette::hover(cx)))) };
            let row = PlateRow { group: format!("dm-{}", channel.id).into(), height: dm_row_height(), width: self.channels_width - 16., fills, selected, animate: hovered && animate, dark: palette::is_dark(cx) };
            row_nameplate(plate, names("-mask", cx).flex_initial(), row)
        });
        let state = RowState { selected, unread, muted: muted || blocked || ignored, strong: false };
        let (open, close_id) = (channel.clone(), channel.id.clone());
        let group: SharedString = format!("dm-{}", channel.id).into();
        let pinned = settings.is_some_and(|s| s.pinned(&channel.id));
        let group_dm = channel.raw_type == 3;
        // Hovered, the close button takes the count's and the pin's place.
        let close = row_action(SharedString::from(format!("dm-close-{}", channel.id)), Icon::new(Glyph::X), if group_dm { "Leave Group" } else { "Close DM" })
            .flex_none()
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                match group_dm {
                    true => this.ask_leave_group(close_id.clone(), cx),
                    false => this.close_dm(&close_id, cx),
                }
            }));
        let row = channel_row(SharedString::from(channel.id.clone()), group.clone(), state, cx);
        let status = presence.as_ref().zip(channel.recipient.as_ref()).and_then(|(p, user)| crate::panel::activity_status(user, p, voice.get(&user.id).cloned()));
        let look = crate::drag::Look::Dm { channel: Box::new(channel.clone()), mark, status };
        let row = self.dm_draggable(row, channel, look, pinned, dm_row_height(), cx);
        let row = self.opens_for_files(row, channel, cx);
        // What the row says about them, in place of the pin when they're blocked or ignored.
        let kept = match (blocked, ignored) {
            (true, _) => Some(Glyph::Prohibit),
            (_, true) => Some(Glyph::EyeSlash),
            _ => pinned.then_some(Glyph::Pin),
        };
        let mentions = self.mention_count(&channel.id);
        let row = self.track_row_hover(row, &channel.id, cx)
            .h(px(dm_row_height()))
            .gap_3()
            .font_weight(FontWeight::NORMAL)
            .children(plate)
            .child(div().relative().when((muted || blocked || ignored) && !selected && !hovered, |d| d.opacity(DIMMED)).child(face))
            .child(names("", cx).relative())
            .when(!selected && !hovered && self.drafts.has(&channel.id), |r| r.child(ui::row().items_stretch().flex_none().text_color(faint).child(draft_mark())))
            .children(kept.filter(|_| !hovered).map(|glyph| ui::row().items_stretch().flex_none().text_color(faint).child(Icon::new(glyph).size(ui::ICON_SM))))
            .when(mentions > 0 && !hovered && !selected, |r| r.child(ui::Badge::count(mentions)))
            .when(hovered, |r| r.child(self.wave_button(channel, cx).unwrap_or(close.into_any_element())))
            .on_click(cx.listener(move |this, _, window, cx| this.open_channel(open.clone(), window, cx)))
            .on_mouse_down(gpui_kit::MouseButton::Right, {
                let channel = channel.clone();
                cx.listener(move |this, e: &gpui_kit::MouseDownEvent, _, cx| this.open_dm_menu(channel.clone(), e.position, cx))
            });
        ui::icon_area(SharedString::from(format!("dm-icons-{}", channel.id)), row).into_any_element()
    }
}

// Where each row's person is in voice, built once per list draw: a server's voice channel (`voice_seats`, so AFK
// and hidden channels don't count), else a call in one of our DMs. `shown` is the rows being built.
fn voice_by_user(guilds: &[Guild], dm_voice: &[VoiceState], shown: &[Channel], dms: &[Channel]) -> HashMap<String, (bool, Channel)> {
    let people: HashSet<&str> = shown.iter().filter_map(|c| c.recipient.as_ref()).map(|u| u.id.as_str()).collect();
    let by_guild: HashMap<&str, &Guild> = guilds.iter().map(|g| (g.id.as_str(), g)).collect();
    let in_calls = dm_voice.iter().filter(|v| people.contains(v.user_id.as_str())).filter_map(|v| {
        let channel = dms.iter().find(|c| v.channel_id.as_ref() == Some(&c.id))?;
        Some((v.user_id.clone(), (v.streaming, channel.clone())))
    });
    let in_servers = voice_seats(guilds).into_iter().filter(|seat| people.contains(seat.user_id.as_str())).filter_map(|seat| {
        let channel = by_guild.get(seat.guild_id.as_str())?.channels.iter().find(|c| c.id == seat.channel_id)?;
        Some((seat.user_id, (seat.streaming, channel.clone())))
    });
    // Collected in order, so a server seat replaces a call.
    in_calls.chain(in_servers).collect()
}

#[cfg(test)]
mod tests {
    use super::voice_by_user;
    use crate::discord::{Guild, User, VoiceState, parse_channel};

    #[test]
    fn voice_is_found_for_shown_people_only_and_a_server_seat_wins() {
        let channel = |id: &str, kind: u8| parse_channel(&serde_json::json!({ "id": id, "type": kind }), "g").unwrap();
        let mut dm = channel("dm", 1);
        dm.recipient = Some(User { id: "ana".into(), ..Default::default() });
        let seat = |user: &str, at: &str| VoiceState { user_id: user.into(), channel_id: Some(at.into()), ..Default::default() };
        let guild = Guild { id: "g".into(), channels: vec![channel("lounge", 2)], voice_states: vec![seat("ana", "lounge"), seat("bo", "lounge")], ..Default::default() };
        let dms = vec![dm];
        let voice = voice_by_user(std::slice::from_ref(&guild), &[seat("ana", "dm")], &dms, &dms);
        assert_eq!(voice.len(), 1, "bo has no row");
        assert_eq!(voice["ana"].1.id, "lounge");
        let voice = voice_by_user(&[], &[seat("ana", "dm")], &dms, &dms);
        assert_eq!(voice["ana"].1.id, "dm");
    }
}
