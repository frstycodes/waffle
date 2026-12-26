// What the overlay draws while you play: the pinned roster and chat, bare over the game, and the toasts in
// their corner. Nothing here takes the pointer; the window lets it through.
use gpui_kit::{AnyElement, App, Context, IntoElement, ParentElement, SharedString, Styled, Window, div, prelude::*, px, transparent_black};

use super::{Corner, GameOverlay, Line, Member, OverlayPrefs, RosterView, Toast, Voice};
use crate::{palette::stage, ui::prelude::*};

// A quiet member dims so the talkers stand out.
const QUIET: f32 = 0.62;
// The roster's sizes at 100%; the Voice roster size setting multiplies them.
const NAME_MAX: f32 = 220.;
const ROW_GAP: f32 = 6.;
const FACE_GAP: f32 = 8.;
const NAME_PAD: f32 = 8.;
const PINNED_WIDTH: f32 = 340.;
const TOAST_WIDTH: f32 = 340.;
// Toasts in a top corner sit under the toolbar while the overlay is open.
const UNDER_TOOLBAR: f32 = 64.;

impl GameOverlay {
    pub(super) fn locked_layers(&self, window: &Window, cx: &App) -> Vec<AnyElement> {
        let prefs = &self.snap.prefs;
        let scale = prefs.voice_scale.clamp(super::VOICE_SCALE_MIN, super::VOICE_SCALE_MAX);
        let roster = self.snap.voice.as_ref().filter(|_| prefs.pin_voice).map(|voice| roster(voice, prefs, scale, cx));
        let chat = (prefs.pin_chat && !self.snap.chat.is_empty()).then(|| pinned_chat(&self.snap.chat));
        self.locked_video(window, cx).into_iter().chain(roster).chain(chat).collect()
    }

    pub(super) fn toasts_layer(&self, cx: &mut Context<Self>) -> AnyElement {
        let corner = self.snap.prefs.corner;
        let top = matches!(corner, Corner::TopLeft | Corner::TopRight);
        let left = matches!(corner, Corner::TopLeft | Corner::BottomLeft);
        let ringing = self.snap.ringing.as_ref().map(|r| self.call_toast(r.channel_id.clone(), r.caller.clone(), cx));
        let toasts = self.toasts.iter().map(|(toast, _)| self.toast(toast, cx));
        ui::col()
            .absolute()
            .w(px(TOAST_WIDTH))
            .p_3()
            .gap_2()
            .map(|d| match top {
                true if self.open => d.top(px(UNDER_TOOLBAR)),
                true => d.top_0(),
                false => d.bottom_0(),
            })
            .map(|d| if left { d.left_0().items_start() } else { d.right_0().items_end() })
            .children(ringing)
            .children(toasts)
            .into_any_element()
    }

    fn toast(&self, toast: &Toast, cx: &mut Context<Self>) -> AnyElement {
        match toast {
            Toast::Ready => {
                let detail = match self.snap.keys.is_empty() {
                    true => "Set a Toggle Overlay Lock keybind to open it".to_owned(),
                    false => format!("Press {} to open the overlay", self.snap.keys),
                };
                ui::Sonner::toast("overlay-ready", Glyph::Game, palette::muted(cx), "Waffle is ready", Some(detail.into()), cx)
            }
            Toast::SendFailed => ui::Sonner::toast("overlay-send-failed", Glyph::Warning, palette::danger_ink(cx), "Couldn't send your message", Some("It's back in the field to try again.".into()), cx),
            Toast::Message { id, author, line, .. } => ui::Sonner::toast(SharedString::from(format!("overlay-msg-{id}")), Glyph::ChatRound, palette::muted(cx), author.clone(), Some(line.clone()), cx),
            Toast::Stream { id, name } => {
                let detail = match (self.open, self.snap.keys.is_empty()) {
                    (false, false) => Some(format!("Press {} to watch", self.snap.keys).into()),
                    _ => None,
                };
                let streamer = id.clone();
                let watch = ui::Button::new(SharedString::from(format!("overlay-watch-{id}"))).child("Watch Stream").on_click(cx.listener(move |this, _, _, cx| this.watch_from_toast(streamer.clone(), cx)));
                ui::Sonner::toast_with(SharedString::from(format!("overlay-stream-{id}")), Glyph::Stream, palette::muted(cx), format!("{name} is live!"), detail, self.open.then(|| watch.into_any_element()), cx)
            }
            Toast::Playing { id, name, game } => ui::Sonner::toast(SharedString::from(format!("overlay-playing-{id}")), Glyph::Game, palette::muted(cx), format!("{name} is playing {game}"), None, cx),
            Toast::GoLive(line) => ui::Sonner::toast("overlay-go-live", Glyph::Stream, palette::muted(cx), line.clone(), None, cx),
            Toast::AlsoPlay(line) => ui::Sonner::toast("overlay-also-play", Glyph::Game, palette::muted(cx), line.clone(), None, cx),
        }
    }

    // A call stays until it's answered; its buttons work once the overlay is open, which the detail says while it's locked.
    fn call_toast(&self, channel_id: String, caller: SharedString, cx: &mut Context<Self>) -> AnyElement {
        let detail: SharedString = match (self.open, self.snap.keys.is_empty()) {
            (false, false) => format!("Incoming call · press {} to answer", self.snap.keys).into(),
            _ => "Incoming call".into(),
        };
        let (accept_id, decline_id) = (channel_id.clone(), channel_id);
        let decline = ui::Button::new("overlay-call-decline")
            .variant(ui::ButtonVariant::Secondary)
            .size(ui::ButtonSize::IconSm)
            .icon(Glyph::CallEnd)
            .tooltip_text("Decline")
            .text_color(palette::danger_ink(cx))
            .on_click(cx.listener(move |this, _, _, cx| this.with_waffle(cx, |w, cx| w.decline_dm_call(decline_id.clone(), cx))));
        let accept = ui::Button::new("overlay-call-accept").child("Accept").on_click(cx.listener(move |this, _, _, cx| this.with_waffle(cx, |w, cx| w.answer_dm_call(&accept_id, cx))));
        let actions = ui::row().flex_none().gap_1().child(decline).child(accept).into_any_element();
        ui::Sonner::toast_with("overlay-call", Glyph::Phone, palette::status_in(crate::discord::Status::Online, cx), format!("{caller} is calling"), Some(detail), Some(actions), cx)
    }
}

// Who's in voice, top left: speakers ringed, quiet members dimmed, mute and deafen on the avatar's corner.
fn roster(voice: &Voice, prefs: &OverlayPrefs, scale: f32, cx: &App) -> AnyElement {
    let view = prefs.roster;
    let (members, hidden) = shown(&voice.members, prefs.only_talking, usize::from(prefs.max_users));
    let more = (hidden > 0).then(|| ui::Badge::new(format!("+{hidden}")).variant(ui::BadgeVariant::Secondary).text_size(ui::TEXT_XS * scale));
    ui::col()
        .absolute()
        .top_0()
        .left_0()
        .p_3()
        .gap(px(ROW_GAP * scale))
        .text_size(ui::TEXT_SM * scale)
        .children(members.into_iter().map(|m| member_row(m, view, scale, cx)))
        .children(more)
        .into_any_element()
}

// Join order while everyone fits; past `cap` (0 for none), or when only talkers show, talkers first (in join
// order), and past it the last slot counts the rest.
fn shown(members: &[Member], only_talking: bool, cap: usize) -> (Vec<&Member>, usize) {
    let overflow = cap > 0 && members.len() > cap;
    let mut order: Vec<&Member> = members.iter().collect();
    if overflow || only_talking {
        order.sort_by_key(|m| !m.talking);
    }
    let keep = match (only_talking, overflow) {
        (true, _) => order.iter().filter(|m| m.talking).count(),
        (false, true) => cap - 1,
        (false, false) => order.len(),
    };
    order.truncate(keep);
    let hidden = members.len() - order.len();
    (order, hidden)
}

fn member_row(m: &Member, view: RosterView, scale: f32, cx: &App) -> AnyElement {
    let face = (view != RosterView::Names).then(|| face(m, ui::AVATAR_MD * scale, cx));
    let named = match view {
        RosterView::Avatars => false,
        RosterView::NamesTalking => m.talking,
        RosterView::Both | RosterView::Names => true,
    };
    let name = named.then(|| name(m, view == RosterView::Names, scale, cx));
    ui::row().gap(px(FACE_GAP * scale)).max_w(px(NAME_MAX * scale)).when(!m.talking, |r| r.opacity(QUIET)).children(face).children(name).into_any_element()
}

fn off_glyph(m: &Member) -> Option<Glyph> {
    match (m.ears_off, m.mic_off) {
        (true, _) => Some(Glyph::HeadphonesOff),
        (false, true) => Some(Glyph::MicOffFill),
        _ => None,
    }
}

fn face(m: &Member, size: f32, cx: &App) -> AnyElement {
    let avatar = ui::Avatar::new(m.avatar.clone(), size);
    let mut face = ui::badged(avatar, size, ui::Shape::Round, stage::bg());
    if let Some(glyph) = off_glyph(m) {
        face = face.icon(ui::Spot::BottomRight, Icon::new(glyph), ui::MarkFill::Solid(palette::danger()));
    }
    face.speaking(m.talking.then(|| palette::status_in(crate::discord::Status::Online, cx))).into_any_element()
}

// With avatars hidden, the ring wraps the name and the mute mark sits beside it.
fn name(m: &Member, ringed: bool, scale: f32, cx: &App) -> AnyElement {
    let label = ui::line(m.name.clone()).text_color(stage::strong()).font_weight(gpui_kit::FontWeight::SEMIBOLD);
    if !ringed {
        return label.flex_1().into_any_element();
    }
    let online = palette::status_in(crate::discord::Status::Online, cx);
    let pill = label.px(px(NAME_PAD * scale)).rounded_full().border_2().border_color(if m.talking { online } else { transparent_black() });
    let mark = off_glyph(m).map(|g| Icon::new(g).size(ui::ICON_MD * scale).text_color(palette::danger_ink(cx)));
    ui::row().gap_1().min_w_0().child(pill).children(mark).into_any_element()
}

// The last few lines of the call's chat, bottom left, older ones fading.
fn pinned_chat(lines: &[Line]) -> AnyElement {
    let start = lines.len().saturating_sub(super::PINNED_LINES);
    let fade = [0.55, 0.8, 1.];
    let shown = lines[start..].iter().rev().zip(fade.iter().rev()).collect::<Vec<_>>();
    ui::col()
        .absolute()
        .bottom_0()
        .left_0()
        .w(px(PINNED_WIDTH))
        .p_3()
        .gap_1()
        .children(shown.into_iter().rev().map(|(line, &alpha)| {
            div()
                .opacity(alpha)
                .text_color(stage::strong())
                .child(div().font_weight(gpui_kit::FontWeight::SEMIBOLD).child(line.author.clone()))
                .child(div().text_color(stage::text()).child(line.text.clone()))
        }))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn member(id: &str, talking: bool) -> Member {
        Member { id: id.into(), name: id.to_owned().into(), avatar: SharedString::default(), talking, mic_off: false, ears_off: false }
    }

    #[test]
    fn everyone_in_join_order_while_they_fit() {
        let members: Vec<Member> = (0..6).map(|i| member(&i.to_string(), i == 3)).collect();
        let (shown, hidden) = shown(&members, false, 6);
        assert_eq!(shown.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["0", "1", "2", "3", "4", "5"]);
        assert_eq!(hidden, 0);
    }

    #[test]
    fn talkers_first_and_the_rest_counted_past_the_cap() {
        let members: Vec<Member> = (0..9).map(|i| member(&i.to_string(), i == 5 || i == 7)).collect();
        let (shown, hidden) = shown(&members, false, 6);
        assert_eq!(shown.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["5", "7", "0", "1", "2"]);
        assert_eq!(hidden, 4);
        assert_eq!(super::shown(&members, false, 0).0.len(), 9, "no limit");
    }

    #[test]
    fn only_talkers_counts_everyone_else() {
        let members: Vec<Member> = (0..4).map(|i| member(&i.to_string(), i == 2)).collect();
        let (shown, hidden) = shown(&members, true, 6);
        assert_eq!(shown.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["2"]);
        assert_eq!(hidden, 3);
    }
}
