// A Waffle P2P file in a message: what it is, who's sharing it, and the one thing to do with it now. Drawn as
// its own cached view at a fixed height, so a transfer's ticks redraw the card alone.
use gpui_kit::{AnyElement, InteractiveElement as _, AnyView, App, Context, FontWeight, IntoElement, ParentElement, Render, SharedString, StatefulInteractiveElement as _, StyleRefinement, Styled, Window, component::Icon, div, prelude::FluentBuilder as _, px};

use super::transfer::{Phase, Transfer};
use crate::{attachments::FileKind, chat::format_size, palette::Level, ui::prelude::*};

// Two lines and a bar beside a 40px tile, inside 12px padding.
const CARD_HEIGHT: f32 = 66.;
// Wider than an upload's card: it carries who's sharing, Contribute and its own actions.
const CARD_WIDTH: f32 = 520.;
const TILE: f32 = 40.;
const SHOWN_FACES: usize = 3;
#[cfg(target_os = "macos")]
const SHOW_SAVED: &str = "Show in Finder";
#[cfg(not(target_os = "macos"))]
const SHOW_SAVED: &str = "Show in Explorer";

/// The card for `transfer`, cached at its fixed size.
pub fn view(transfer: gpui_kit::Entity<Transfer>) -> AnyElement {
    AnyView::from(transfer).cached(StyleRefinement::default().w_full().max_w(px(CARD_WIDTH)).h(px(CARD_HEIGHT))).into_any_element()
}

impl Render for Transfer {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("P2pCard");
        let (strong, faint) = (palette::strong(cx), palette::faint(cx));
        let id = super::disk::id(&self.manifest.root);
        let kind = FileKind::of(std::path::Path::new(&self.manifest.name));
        let tile = ui::row().size(px(TILE)).flex_none().justify_center().squircle(ui::RADIUS_XS).bg(palette::surface(Level::Raised, cx)).text_color(palette::muted(cx)).child(Icon::new(kind.glyph()).size(ui::ICON_XL));
        let mark = div().id(SharedString::from(format!("p2p-mark-{id}"))).flex_none().text_color(palette::accent_ink(cx)).tooltip(ui::Tooltip::text("Waffle P2P: shared from people's computers, not uploaded")).child(Icon::new(Glyph::P2p).size(ui::ICON_SM));
        let meta = ui::row().gap_1p5().text_size(ui::TEXT_XS).text_color(faint).child(div().flex_none().child(format_size(self.manifest.size))).child(mark).child(ui::line(self.status()).flex_1());
        let fetching = matches!(self.phase, Phase::Fetching);
        let body = ui::col()
            .flex_1()
            .gap_1p5()
            .child(ui::line(self.manifest.name.clone()).text_size(ui::TEXT_SM).font_weight(FontWeight::MEDIUM).text_color(strong))
            .child(meta)
            .when(fetching, |b| b.child(ui::Progress::new(self.fraction()).thin()));
        let faces = self.faces_stack(&id, cx);
        ui::panel(cx)
            .size_full()
            .p_3()
            .child(
                ui::row()
                    .size_full()
                    .gap_3()
                    .child(tile)
                    .child(body)
                    .children(faces)
                    .children(self.contribute_toggle(&id, cx))
                    .children(self.action(&id, cx))
                    .children(self.more_button(&id, cx)),
            )
    }
}

impl Transfer {
    // Who's sharing it, hovered for their names; Show all opens the dialog. A saved file's card leaves them out
    // to make room for its actions.
    fn faces_stack(&self, id: &str, cx: &mut Context<Self>) -> Option<gpui_kit::Stateful<gpui_kit::Div>> {
        if self.faces.is_empty() || matches!(self.phase, Phase::Saved(_)) {
            return None;
        }
        let people: Vec<ui::Entry> = self.faces.iter().map(|f| ui::Entry::person(f.avatar.clone(), f.name.clone())).collect();
        let raised = palette::surface(Level::Raised, cx);
        let stack = div().id(SharedString::from(format!("p2p-faces-{id}"))).flex_none().child(ui::AvatarGroup::capped(&people, SHOWN_FACES, ui::AVATAR_SM, raised, raised, palette::muted(cx)));
        let (waffle, me) = (self.waffle.clone(), cx.entity());
        Some(ui::HoverCard::with_dialog(stack, "Sharing it", people, move |_, cx| {
            let me = me.clone();
            waffle.update(cx, |this, cx| this.p2p_seeders(me, cx)).ok();
        }))
    }

    // Shares it from this computer, fetching it into the cache first when it isn't here; pressed again, stops and
    // drops the cached copy. Your own file is always shared, so it has none.
    fn contribute_toggle(&self, id: &str, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.is_sender() {
            return None;
        }
        let on = self.contributing();
        let tip = match on {
            true => "Stop sharing it from your computer, and delete the copy Waffle keeps to share",
            false => "Help share it: Waffle downloads it to share from your computer, without saving it to Downloads",
        };
        let (waffle, me) = (self.waffle.clone(), cx.entity());
        let toggle = ui::Toggle::new(SharedString::from(format!("p2p-contribute-{id}"))).size(ui::ToggleSize::Sm).pressed(on).child("Contribute").tooltip(ui::Tooltip::text(tip));
        Some(
            toggle
                .on_click(move |_, _, cx: &mut App| {
                    cx.stop_propagation();
                    let me = me.clone();
                    match on {
                        true => me.update(cx, |t, cx| t.stop_contributing(cx)),
                        false => _ = waffle.update(cx, |this, cx| this.p2p_contribute(me, cx)),
                    }
                })
                .into_any_element(),
        )
    }

    // The card's menu: whose files download on their own, named, so it never reads as this file's setting.
    fn more_button(&self, id: &str, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.is_sender() {
            return None;
        }
        let (waffle, me) = (self.waffle.clone(), cx.entity());
        let more = ui::Button::new(SharedString::from(format!("p2p-more-{id}"))).variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::IconSm).icon(Glyph::More).tooltip_text("More");
        Some(
            more.on_click(move |event, _, cx: &mut App| {
                cx.stop_propagation();
                let (me, at) = (me.clone(), event.position());
                waffle.update(cx, |this, cx| this.p2p_card_menu(me, at, cx)).ok();
            })
            .into_any_element(),
        )
    }

    fn fraction(&self) -> f32 {
        self.have as f32 / self.count().max(1) as f32
    }

    fn status(&self) -> String {
        let others = self.faces.iter().filter(|f| !f.proven).count();
        match &self.phase {
            Phase::Offered if self.sender_name.is_empty() => "From someone's computer".into(),
            Phase::Offered => format!("From {}'s computer", self.sender_name),
            Phase::Fetching if self.faces.is_empty() => "Looking for someone sharing it…".into(),
            Phase::Fetching => format!("{}% · from {}", (self.fraction() * 100.).floor(), people(self.faces.len())),
            Phase::Saving => "Saving…".into(),
            Phase::Saved(_) => "Saved".into(),
            Phase::Sharing if others == 0 => "Sharing from your computer".into(),
            Phase::Sharing => format!("Sharing with {}", people(others)),
            Phase::Stopped => "You stopped sharing it".into(),
            Phase::Failed(why) => why.clone(),
        }
    }

    fn action(&self, id: &str, cx: &mut Context<Self>) -> Option<AnyElement> {
        let button = |key: &str, glyph: Glyph, tip: &'static str| ui::Button::new(SharedString::from(format!("p2p-{key}-{id}"))).variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::IconSm).icon(glyph).tooltip_text(tip);
        match &self.phase {
            Phase::Offered | Phase::Failed(_) | Phase::Fetching | Phase::Sharing if !self.is_sender() && (self.share_only || !self.contributing()) => {
                let (waffle, me) = (self.waffle.clone(), cx.entity().downgrade());
                Some(
                    button("download", Glyph::Download, "Download")
                        .on_click(move |_, _, cx: &mut App| {
                            cx.stop_propagation();
                            let Some(me) = me.upgrade() else { return };
                            waffle.update(cx, |this, cx| this.p2p_download(me, cx)).ok();
                        })
                        .into_any_element(),
                )
            }
            Phase::Saved(path) => {
                let path = path.clone();
                Some(button("show", Glyph::Folder, SHOW_SAVED).on_click(move |_, _, cx: &mut App| cx.reveal_path(&path)).into_any_element())
            }
            // Your own file: stopping ends its link, as deleting its message does.
            Phase::Sharing if self.is_sender() => Some(self.stopping(button("stop", Glyph::Stop, "Stop sharing"), cx)),
            Phase::Fetching if !self.share_only => Some(self.stopping(button("cancel", Glyph::X, "Cancel download"), cx)),
            _ => None,
        }
    }
}

impl Transfer {
    fn stopping(&self, button: ui::Button, cx: &mut Context<Self>) -> AnyElement {
        let me = cx.entity().downgrade();
        button
            .on_click(move |_, _, cx: &mut App| {
                cx.stop_propagation();
                me.update(cx, |t, cx| t.stop_contributing(cx)).ok();
            })
            .into_any_element()
    }
}

fn people(n: usize) -> String {
    match n {
        1 => "1 person".into(),
        n => format!("{n} people"),
    }
}
