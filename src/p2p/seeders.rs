// The People sharing it dialog's list: everyone in a transfer, who posted it first.
use gpui_kit::{AnyView, App, AppContext, Context, Entity, InteractiveElement as _, IntoElement, ParentElement, Render, ScrollHandle, SharedString, Styled, Subscription, Window};

use super::transfer::Transfer;
use crate::ui::prelude::*;

const LIST_MAX_HEIGHT: f32 = 360.;

pub fn view(transfer: Entity<Transfer>, cx: &mut App) -> AnyView {
    cx.new(|cx: &mut Context<Seeders>| {
        let watch = cx.observe(&transfer, |_, _, cx| cx.notify());
        Seeders { transfer, scroll: ScrollHandle::new(), _watch: watch }
    })
    .into()
}

pub struct Seeders {
    transfer: Entity<Transfer>,
    scroll: ScrollHandle,
    _watch: Subscription,
}

impl Render for Seeders {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("P2pSeeders");
        let transfer = self.transfer.read(cx);
        let rows = transfer.faces.iter().enumerate().map(|(i, face)| {
            let what = if face.proven { "Posted it" } else { "Sharing what they've downloaded" };
            ui::Item::new(SharedString::from(format!("p2p-seeder-{i}")), face.name.clone(), cx).lead(ui::Avatar::new(face.avatar.clone(), ui::AVATAR_MD)).subtitle(what)
        });
        // lint-allow(unvirtualized-list): the people in one transfer, a few dozen at most
        ui::ScrollArea::faded(ui::col().id("p2p-seeders").max_h(gpui_kit::px(LIST_MAX_HEIGHT)).gap_0p5().children(rows), &self.scroll, palette::surface(palette::Level::Raised, cx))
    }
}
