// The card that opens on hovering a transfer's status: how fast it moves, how long is left, and who it's moving
// with, so a slow download explains itself. Show all opens People sharing it.
use gpui_kit::{AnyView, App, AppContext, Context, Entity, FontWeight, InteractiveElement as _, IntoElement, ParentElement, Render, SharedString, StatefulInteractiveElement as _, Styled, Subscription, Window, div, prelude::FluentBuilder as _, px};

use super::{
    swarm::{PeerSummary, SEALED},
    transfer::{Face, Phase, Transfer},
};
use crate::ui::prelude::*;

const WIDTH: f32 = 340.;
// People listed before "+N more".
const SHOWN: usize = 4;

pub fn view(transfer: Entity<Transfer>, cx: &mut App) -> AnyView {
    cx.new(|cx: &mut Context<Details>| {
        let watch = cx.observe(&transfer, |_, _, cx| cx.notify());
        Details { transfer, _watch: watch }
    })
    .into()
}

pub struct Details {
    transfer: Entity<Transfer>,
    _watch: Subscription,
}

impl Render for Details {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("P2pDetails");
        let t = self.transfer.read(cx);
        let fetching = t.phase == Phase::Fetching;
        let (muted, strong, faint) = (palette::muted(cx), palette::strong(cx), palette::faint(cx));
        let stats: Vec<(&str, String)> = match fetching {
            true => vec![("Downloading", speed(t.down.label())), ("Time left", time_left(t)), ("Sharing on", speed(t.up.label()))],
            false => vec![("Sharing at", speed(t.up.label())), ("Connected", t.peers.len().to_string())],
        };
        let stat = |(label, value): (&str, String)| ui::col().flex_1().gap_0p5().child(ui::line(label.to_string()).text_size(ui::TEXT_XS).text_color(muted)).child(ui::line(value).text_size(ui::TEXT_SM).font_weight(FontWeight::SEMIBOLD).text_color(strong));
        let history = if fetching { t.down.history() } else { t.up.history() };
        let mut people: Vec<(&PeerSummary, &Face, f64)> = t.peers.iter().zip(&t.faces).map(|(p, f)| (p, f, t.from.get(&p.user_id).map_or(0., |r| r.per_sec()))).collect();
        // lint-allow(render-work): sorts one transfer's peers, at most 48 (node::MAX_PEERS), while the card is open
        people.sort_by(|a, b| b.2.total_cmp(&a.2));
        let count = t.count().max(1);
        let rows = people.iter().take(SHOWN).enumerate().map(|(i, (p, f, _))| {
            let how = ui::line(if p.relayed { "Relayed" } else { "Direct" }).text_size(ui::TEXT_XS).text_color(if p.relayed { palette::warning_ink(cx) } else { faint });
            let name = ui::row().gap_1p5().child(ui::line(f.name.clone()).text_size(ui::TEXT_SM).font_weight(FontWeight::MEDIUM).text_color(strong)).when(p.is_sender, |r| r.child(ui::Badge::new("Sender").variant(ui::BadgeVariant::Accent).flex_none()));
            let trailing = match fetching {
                true => speed(t.from.get(&p.user_id).and_then(|r| r.label())),
                false => format!("Has {}%", p.pieces * 100 / count),
            };
            ui::row()
                .id(SharedString::from(format!("p2p-detail-{i}")))
                .gap_2p5()
                .py_1p5()
                .when(i > 0, |r| r.border_t(ui::HAIRLINE).border_color(palette::line(cx)))
                .child(ui::Avatar::new(f.avatar.clone(), ui::AVATAR_MD).flex_none())
                .child(ui::col().flex_1().child(name).child(how))
                .child(ui::line(trailing).flex_none().text_size(ui::TEXT_SM).text_color(strong))
        });
        let more = people.len().saturating_sub(SHOWN);
        let relayed = people.iter().filter(|(p, ..)| p.relayed).count();
        let (waffle, me) = (t.waffle.clone(), self.transfer.clone());
        let show_all = ui::Button::new("p2p-detail-all").variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::Sm).child("Show all").on_click(move |_, _, cx: &mut App| {
            let me = me.clone();
            waffle.update(cx, |this, cx| this.p2p_seeders(me, cx)).ok();
        });
        let foot = (more > 0).then(|| {
            ui::row().justify_between().gap_2().pt_2().border_t(ui::HAIRLINE).border_color(palette::line(cx)).child(ui::line(footnote(more, relayed)).text_size(ui::TEXT_XS).text_color(faint)).child(show_all)
        });
        ui::PopoverContent::new(cx)
            .id("p2p-details")
            .occlude()
            .w(px(WIDTH))
            .p_3()
            .gap_2()
            .child(ui::row().gap_2().items_start().children(stats.into_iter().map(stat)))
            .child(div().h_6().w_full().child(ui::sparkline(history, palette::accent_ink(cx)).size_full()))
            .child(ui::col().children(rows))
            .children(foot)
    }
}

fn speed(label: Option<&str>) -> String {
    label.unwrap_or("Idle").to_string()
}

fn time_left(t: &Transfer) -> String {
    let per_sec = t.down.per_sec();
    if t.down.label().is_none() {
        return "Unknown".into();
    }
    let left = u64::from(t.count().saturating_sub(t.have)) * SEALED;
    match (left as f64 / per_sec) as u64 {
        s if s < 60 => "Under a minute".into(),
        s if s < 3600 => format!("About {} min", s.div_ceil(60)),
        s => format!("About {} h", s.div_ceil(3600)),
    }
}

fn footnote(more: usize, relayed: usize) -> String {
    match relayed {
        0 => format!("+{more} more"),
        n => format!("+{more} more, {n} relayed"),
    }
}
