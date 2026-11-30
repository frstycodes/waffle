// What sits over a stage tile (design/voice-tiles.html): the name line bottom left, the tile's actions on its
// corners, all bare on the picture. A tile with a picture lays them on fades, a foot that comes and goes with the
// stage chrome and a head under the hover actions; a tile without one shows them on the person's colour.
use super::*;
use super::tiles::{COMPACT, NO_FOOT};
use crate::{call_issues::issue_mark, ui};

// The foot's fade holds 65% black from halfway down, so white 14px text stays near 5:1 even over a white picture
// (a fade still ramping where the name sits gives ~4:1, under AA). A compact tile's is shorter.
const FADE_FOOT: f32 = 56.;
const FADE_FOOT_COMPACT: f32 = 40.;
const FADE_HEAD: f32 = 44.;
const FADE_INK: f32 = 0.65;
const FADE_HOLD: f32 = 0.5;
// From this width Stop Watching carries its label; narrower, its glyph alone.
const LABELLED_FROM: f32 = 320.;
// What a status mark keeps behind it once the name beside it has faded with the chrome.
const MARK_DISC: f32 = 0.56;
// The wave beside "Connecting…", as tall as the name's capitals.
const CONNECTING_WAVE: f32 = 12.;
// A bare button under the pointer.
const BARE_HOVER: f32 = 0.14;

// Who a tile shows and what state they're in, gathered by `tile` for its overlay.
pub(super) struct Overlay {
    pub user_id: String,
    pub name: String,
    pub app: Option<String>,
    pub me: bool,
    pub is_stream: bool,
    pub watching: bool,
    pub picture: bool,
    pub w: f32,
    pub radius: f32,
    pub shown: f32,
    pub mark: Option<Mark>,
    pub local_muted: bool,
    pub issues: Vec<u16>,
    pub moderator: bool,
    pub connecting: bool,
    pub group: SharedString,
}

// Why someone can't be heard, as their tile marks it.
#[derive(Clone, Copy)]
pub(super) enum Mark {
    Muted,
    Deafened,
    // Server muted: a red disc, so it never reads as their own choice.
    ServerMuted,
}

impl Waffle {
    // The fades, the name line and the corner actions, front to back.
    pub(super) fn tile_overlay(&self, o: &Overlay, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let compact = o.w <= COMPACT;
        let mut layers = Vec::new();
        if o.picture {
            let foot = if compact { FADE_FOOT_COMPACT } else { FADE_FOOT };
            let ink = gpui_kit::black().opacity(FADE_INK);
            layers.push(ui::edge_fade(false, foot, ink, FADE_HOLD).squircle(o.radius).opacity(o.shown).into_any_element());
            if !compact {
                layers.push(ui::edge_fade(true, FADE_HEAD, ink, FADE_HOLD).squircle(o.radius).opacity(0.).group_hover(o.group.clone(), |s| s.opacity(1.)).into_any_element());
            }
        }
        if o.w <= NO_FOOT {
            layers.extend(self.status_marks(o, true).map(|marks| ui::row().absolute().left_1().bottom_1().child(marks).into_any_element()));
            return layers;
        }
        let lead = ui::row().min_w_0().gap_1p5().children(self.status_marks(o, o.shown < 1.)).child(self.name_line(o).opacity(o.shown));
        let foot = ui::row().absolute().justify_between().gap_1().child(lead);
        let foot = match compact {
            true => foot.left_2().right_2().bottom_1().h_6(),
            false => foot.left_3().right_1().bottom_1().h_8().child(self.foot_actions(o, cx)),
        };
        layers.push(foot.into_any_element());
        if !compact {
            layers.push(self.head_actions(o, cx).into_any_element());
        }
        layers
    }

    // Muted, deafened, muted by us, a connection issue: shown whatever the chrome does, on a disc once the
    // fade behind them is gone.
    fn status_marks(&self, o: &Overlay, disc: bool) -> Option<Div> {
        let size = if o.w <= COMPACT { ui::ICON_SM } else { ui::ICON_MD };
        let mark = o.mark.map(|m| match m {
            Mark::ServerMuted => ui::row().size_5().flex_none().justify_center().rounded_full().bg(palette::danger()).child(Icon::new(Glyph::MicOff).size(ui::ICON_XS).text_color(gpui_kit::white())),
            Mark::Deafened => ui::row().flex_none().child(Icon::new(Glyph::HeadphonesOff).size(size).text_color(stage::muted_ink())),
            Mark::Muted => ui::row().flex_none().child(Icon::new(Glyph::MicOff).size(size).text_color(stage::muted_ink())),
        });
        let local = o.local_muted.then(|| Icon::new(Glyph::VolumeOff).size(size).text_color(stage::muted_ink()));
        let issue = (!o.issues.is_empty()).then(|| issue_mark(SharedString::from(format!("issues-{}-{}", o.user_id, o.is_stream)), o.issues.clone(), size));
        if mark.is_none() && local.is_none() && issue.is_none() {
            return None;
        }
        let marks = ui::row().flex_none().gap_1().children(mark).children(local).children(issue);
        Some(if disc { marks.p_1().rounded_full().bg(gpui_kit::black().opacity(MARK_DISC)) } else { marks })
    }

    // LIVE, the name (with "(you)", or "Your stream"), the app they're sharing, Mod, and our stream's quality.
    fn name_line(&self, o: &Overlay) -> Div {
        let roomy = o.w >= LABELLED_FROM;
        let name = match (o.is_stream && o.me, o.connecting, &o.app) {
            (true, _, _) => "Your stream".to_owned(),
            (false, true, _) => "Connecting…".to_owned(),
            (false, false, Some(app)) if o.is_stream && roomy => format!("{} · {app}", o.name),
            _ => o.name.clone(),
        };
        let you = o.me && !o.is_stream && !o.connecting;
        let quality = (o.is_stream && o.me && roomy).then(|| ui::Badge::new(quality_label(self.prefs.stream_resolution, self.prefs.stream_fps)).colors(gpui_kit::black().opacity(MARK_DISC), stage::text()));
        let moderator = o.moderator.then(|| ui::Badge::new("Mod").icon(Glyph::Shield).colors(palette::accent().opacity(0.2), palette::accent()));
        ui::row()
            .min_w_0()
            .gap_1p5()
            .text_size(if o.w <= COMPACT { ui::TEXT_XS } else { ui::TEXT_SM })
            .text_color(gpui_kit::white())
            .when(o.is_stream, |d| d.child(ui::Badge::live()))
            .when(o.connecting, |d| d.child(ui::Spinner::new(SharedString::from(format!("connecting-{}", o.user_id)), gpui_kit::white(), CONNECTING_WAVE)))
            .child(ui::line(name))
            .when(you, |d| d.child(div().flex_none().text_color(stage::text()).child("(you)")))
            .children(moderator)
            .children(quality)
    }

    // Bottom right on hover: the tile's one action (Mute on a stream we watch, Turn Off Camera on ours, Hide
    // Preview on our stream), then Options.
    fn foot_actions(&self, o: &Overlay, cx: &mut Context<Self>) -> Div {
        let id = o.user_id.clone();
        let action = match (o.is_stream, o.me) {
            (true, false) if o.watching => Some(self.stream_mute_button(&o.user_id, cx)),
            (true, true) => Some(bare_button(SharedString::from(format!("tile-hide-{id}")), Glyph::EyeSlash, "Hide Preview").on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.toggle_self_stream_hidden(cx);
            }))),
            (false, true) if o.picture => Some(bare_button(SharedString::from(format!("tile-camera-{id}")), Glyph::VideoOff, "Turn Off Camera").on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.toggle_camera(cx);
            }))),
            _ => None,
        };
        ui::row().flex_none().gap_0p5().opacity(0.).group_hover(o.group.clone(), |s| s.opacity(1.)).children(action).child(self.tile_options(&o.user_id, o.is_stream, cx))
    }

    // Top right: who's watching a stream, always; on hover Pop Out on a picture we could pop out, and stopping it.
    fn head_actions(&self, o: &Overlay, cx: &mut Context<Self>) -> Div {
        let viewers = if o.is_stream { self.viewers(&o.user_id) } else { Vec::new() };
        let viewers = (!viewers.is_empty()).then(|| div().pr_1p5().child(viewer_chip(viewers, &o.user_id)));
        let poppable = o.picture && !o.me && (!o.is_stream || o.watching);
        let key = if o.is_stream { format!("stream:{}", o.user_id) } else { format!("user:{}", o.user_id) };
        let pop = poppable.then(|| {
            bare_button(SharedString::from(format!("tile-pop-{key}")), Glyph::Open, "Pop Out").on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.pop_out_feed(&key, cx);
            }))
        });
        let streamer = o.user_id.clone();
        let stop = match (o.is_stream, o.me) {
            (true, false) if o.watching => {
                let button = bare_button(SharedString::from(format!("tile-stop-{streamer}")), Glyph::ScreenOff, "Stop Watching");
                let button = if o.w >= LABELLED_FROM { button.size(ui::ButtonSize::Sm).child("Stop Watching") } else { button };
                Some(button.on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.unwatch_stream(&streamer, cx);
                })))
            }
            (true, true) => Some(ui::Button::new(SharedString::from(format!("tile-stop-{streamer}"))).variant(ui::ButtonVariant::Destructive).size(ui::ButtonSize::Sm).icon(Glyph::ScreenOff).child("Stop Streaming").on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.toggle_screen_share(cx);
            }))),
            _ => None,
        };
        let hover = ui::row().gap_0p5().opacity(0.).group_hover(o.group.clone(), |s| s.opacity(1.)).children(pop).children(stop);
        ui::row().absolute().top_1().right_1().h_8().children(viewers).child(hover)
    }
}

// A control over a tile with no fill of its own: white ink, a light wash under the pointer.
pub(super) fn bare_button(id: SharedString, glyph: Glyph, tip: &'static str) -> ui::Button {
    let scope = ui::ButtonScope::Themed { rest: gpui_kit::transparent_black(), hover: stage::wash(BARE_HOVER), ink: gpui_kit::white(), ink_hover: gpui_kit::white() };
    ui::Button::new(id).variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::IconSm).scope(scope).icon(glyph).tooltip_text(tip)
}
