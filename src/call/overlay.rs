// What sits over a stage tile (design/explore-stage-tiles.html, Two pills): the name and state marks on one dark chip
// bottom left, readable over any picture, LIVE top left, and the tile's actions on its other corners; the actions are
// bare, on fades at the head and foot that come with them under the pointer.
use super::*;
use super::tiles::{COMPACT, NO_FOOT};
use crate::ui::Icon;
use crate::{call_issues::issue_mark, sidebar::VoiceMark, ui};

// The fades hold 65% black halfway in, so the white controls read even on a white picture.
const FADE_FOOT: f32 = 56.;
const FADE_HEAD: f32 = 44.;
const FADE_INK: f32 = 0.65;
const FADE_HOLD: f32 = 0.5;
// From this width the name line also names the app being shared, and a stream its quality.
const LABELLED_FROM: f32 = 320.;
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
    // Their mute and deafen, as their voice-list row shows them (no camera or LIVE).
    pub marks: Vec<VoiceMark>,
    pub local_muted: bool,
    pub issues: Vec<u16>,
    pub moderator: bool,
    pub connecting: bool,
    pub group: SharedString,
}


impl Waffle {
    // The fades, the name line and the corner actions, front to back.
    pub(super) fn tile_overlay(&self, o: &Overlay, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let compact = o.w <= COMPACT;
        let mut layers = Vec::new();
        if o.picture && !compact {
            let ink = gpui_kit::black().opacity(FADE_INK);
            for (top, depth) in [(false, FADE_FOOT), (true, FADE_HEAD)] {
                layers.push(ui::edge_fade(top, depth, ink, FADE_HOLD).squircle(o.radius).opacity(0.).group_hover(o.group.clone(), |s| s.opacity(1.)).into_any_element());
            }
        }
        if o.w <= NO_FOOT {
            layers.extend(self.status_marks(o).map(|marks| ui::row().absolute().left_1().bottom_1().child(marks).into_any_element()));
            return layers;
        }
        // The marks sit in the name's chip, after it. While the stage's chrome is away the name goes and they stay, in
        // the same corner: the two chips cross-fade there.
        let quiet = (o.shown < 1.).then(|| self.status_marks(o)).flatten().map(|marks| div().id("quiet-marks").absolute().left_0().bottom_0().opacity(1. - o.shown).child(marks));
        let name = (o.shown > 0.).then(|| ui::row().id("name-chip").min_w_0().opacity(o.shown).child(self.name_line(o)));
        let lead = ui::row().relative().min_w_0().flex_1().h_full().children(quiet).children(name);
        let foot = ui::row().absolute().justify_between().gap_1().child(lead);
        let foot = match compact {
            true => foot.left_1p5().right_1p5().bottom_1p5(),
            false => foot.left_2().right_1p5().bottom_1p5().h_8().child(self.foot_actions(o, cx)),
        };
        layers.push(foot.into_any_element());
        if !compact {
            layers.push(self.head_actions(o, cx).into_any_element());
        }
        layers
    }

    // The marks alone on their chip, for a tile with no name on it.
    fn status_marks(&self, o: &Overlay) -> Option<Div> {
        self.tile_marks(o).map(|marks| ui::media_chip(o.w <= COMPACT).flex_none().child(marks))
    }

    // Muted, deafened, muted by us, a connection issue: shown whatever the chrome does, the same at rest and hovered.
    fn tile_marks(&self, o: &Overlay) -> Option<Div> {
        let size = if o.w <= COMPACT { ui::ICON_SM } else { ui::ICON_MD };
        // A moderator's mute or deafen is a red disc, so it never reads as their own choice.
        let server = |glyph| ui::row().size_5().flex_none().justify_center().rounded_full().bg(palette::danger()).child(Icon::new(glyph).size(ui::ICON_XS).text_color(gpui_kit::white()));
        let own = |glyph| ui::row().flex_none().child(Icon::new(glyph).size(size).text_color(stage::muted_ink()));
        let mark = o.marks.iter().filter_map(|m| match m {
            VoiceMark::ServerMuted => Some(m.with_tip(&o.user_id, server(Glyph::MicOff))),
            VoiceMark::ServerDeafened => Some(m.with_tip(&o.user_id, server(Glyph::HeadphonesOff))),
            VoiceMark::Muted => Some(m.with_tip(&o.user_id, own(Glyph::MicOff))),
            VoiceMark::Deafened => Some(m.with_tip(&o.user_id, own(Glyph::HeadphonesOff))),
            VoiceMark::MutedForMe | VoiceMark::Camera | VoiceMark::Live => None,
        }).collect::<Vec<_>>();
        let local = o.local_muted.then(|| {
            ui::row().id(SharedString::from(format!("mark-local-{}", o.user_id))).flex_none().child(Icon::new(Glyph::VolumeOff).size(size).text_color(stage::muted_ink())).tooltip(|window, cx| ui::Tooltip::new("Muted for me").build(window, cx))
        });
        let issue = (!o.issues.is_empty()).then(|| issue_mark(SharedString::from(format!("issues-{}-{}", o.user_id, o.is_stream)), o.issues.clone(), size));
        if mark.is_empty() && local.is_none() && issue.is_none() {
            return None;
        }
        Some(ui::row().flex_none().gap_1p5().children(mark).children(local).children(issue))
    }

    // LIVE, on its own in the tile's top left corner: a badge inside the name's chip read as a pill in a pill.
    pub(super) fn live_mark(&self, o: &Overlay) -> Option<ui::Badge> {
        (o.is_stream && o.w > NO_FOOT).then(|| ui::Badge::live().opacity(o.shown).when(o.w <= COMPACT, |live| live.h_4().px_1p5().text_size(ui::TEXT_XXS)))
    }

    // The name (with "(you)", or "Your stream"), the app they're sharing, Mod, a stream's quality and the state marks:
    // one chip, and nothing in it has a fill of its own.
    fn name_line(&self, o: &Overlay) -> Div {
        let roomy = o.w >= LABELLED_FROM;
        let name = match (o.is_stream && o.me, o.connecting, &o.app) {
            (true, _, _) => "Your stream".to_owned(),
            (false, true, _) => "Connecting…".to_owned(),
            (false, false, Some(app)) if o.is_stream && roomy => format!("{} · {app}", o.name),
            _ => o.name.clone(),
        };
        let you = o.me && !o.is_stream && !o.connecting;
        let quality = roomy.then(|| self.stream_quality(o)).flatten().map(|quality| div().flex_none().text_color(stage::text()).child(quality));
        let moderator = o.moderator.then(|| ui::row().flex_none().gap_1().text_color(palette::stage::accent()).child(Icon::new(Glyph::Shield).size(ui::ICON_XS)).child("Mod"));
        ui::media_chip(o.w <= COMPACT)
            .when(o.connecting, |d| d.child(ui::Spinner::new(SharedString::from(format!("connecting-{}", o.user_id)), gpui_kit::white(), CONNECTING_WAVE)))
            .child(ui::line(name))
            .when(you, |d| d.child(div().flex_none().text_color(stage::text()).child("(you)")))
            .children(moderator)
            .children(quality)
            .children(self.tile_marks(o))
    }

    // Our stream's chosen quality, or what someone else's is coming in at.
    fn stream_quality(&self, o: &Overlay) -> Option<String> {
        match (o.is_stream, o.me) {
            (false, _) => None,
            (true, true) => Some(quality_label(self.prefs.stream_resolution, self.prefs.stream_fps)),
            (true, false) => self.call.as_ref()?.watched(&o.user_id).and_then(super::header::arriving_quality),
        }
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

    // Top right: who's watching a stream, always; on hover Pop Out on someone else's picture, and stopping it.
    fn head_actions(&self, o: &Overlay, cx: &mut Context<Self>) -> Div {
        let viewers = if o.is_stream { self.viewers(&o.user_id, cx) } else { Vec::new() };
        let viewers = (!viewers.is_empty()).then(|| div().pr_1p5().child(viewer_chip(viewers, &o.user_id)));
        let streamer = o.user_id.clone();
        let stop = match (o.is_stream, o.me) {
            (true, false) if o.watching => {
                Some(bare_button(SharedString::from(format!("tile-stop-{streamer}")), Glyph::ScreenOff, "Stop Watching").on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.unwatch_stream(&streamer, cx);
                })))
            }
            (true, true) => Some(ui::Button::new(SharedString::from(format!("tile-stop-{streamer}"))).variant(ui::ButtonVariant::Destructive).icon(Glyph::ScreenOff).child("Stop Streaming").on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.toggle_screen_share(cx);
            }))),
            _ => None,
        };
        let poppable = o.picture && !o.me && (!o.is_stream || o.watching);
        let key = if o.is_stream { format!("stream:{}", o.user_id) } else { format!("user:{}", o.user_id) };
        let pop = poppable.then(|| {
            bare_button(SharedString::from(format!("tile-pop-{key}")), Glyph::Open, "Pop Out").on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.pop_out_feed(key.clone(), cx);
            }))
        });
        let hover = ui::row().gap_0p5().opacity(0.).group_hover(o.group.clone(), |s| s.opacity(1.)).children(pop).children(stop);
        ui::row().absolute().top_1().right_1().h_8().children(viewers).child(hover)
    }
}

// A control over a tile with no fill of its own: white ink, a light wash under the pointer.
pub(super) fn bare_button(id: SharedString, glyph: Glyph, tip: &'static str) -> ui::Button {
    let scope = ui::ButtonScope::Themed { rest: gpui_kit::transparent_black(), hover: stage::wash(BARE_HOVER), ink: gpui_kit::white(), ink_hover: gpui_kit::white() };
    ui::Button::new(id).variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::IconSm).scope(scope).icon(glyph).tooltip_text(tip)
}

