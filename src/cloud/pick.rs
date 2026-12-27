//! Choosing the storage big files go to: for all of them, for one that's waiting, or for one that didn't get through.
use std::path::PathBuf;

use gpui_kit::{AnyElement, ClickEvent, Context, IntoElement, ParentElement, Pixels, Point, SharedString, StatefulInteractiveElement as _, Styled, px};

use super::{
    Kept, Provider,
    choice::{Pick, Tried},
    kept::{hidden, now, room},
    logo::{logo, picture},
};
use crate::{
    Waffle,
    attachments::{Fit, PendingFile},
    discord::Message,
    icons::Glyph,
    menu::{Entry, item},
    palette,
    ui,
};

const MENU_WIDTH: f32 = 316.;

/// What a choice is for.
#[derive(Clone)]
pub(crate) enum For {
    Every,
    // The waiting file made from this one.
    File(PathBuf),
    Resend(Box<Message>),
}

impl Waffle {
    pub(crate) fn open_cloud_choice(&mut self, at: Point<Pixels>, what: For, cx: &mut Context<Self>) {
        self.open_live_menu(at, move |this, _| this.cloud_choices(&what), cx);
        self.set_menu_width(MENU_WIDTH);
    }

    // The storage chosen now, and how big the file is.
    fn cloud_chosen(&self, what: &For) -> (Pick, u64) {
        let file = match what {
            For::Every => None,
            For::File(source) => self.pending_files.iter().find(|f| f.source == *source).map(|f| (f.cloud.clone(), f.size)),
            For::Resend(message) => message.nonce.as_ref().and_then(|n| self.uploads.get(n)).and_then(|job| job.cloud.iter().find(|f| f.placed.is_none())).map(|f| (f.pick.clone(), f.upload.size)),
        };
        file.unwrap_or_default()
    }

    fn cloud_choices(&self, what: &For) -> Vec<Entry> {
        let Some(cloud) = self.cloud() else { return Vec::new() };
        let (pick, size) = self.cloud_chosen(what);
        let chosen = cloud.chosen(&pick).map(|kept| kept.id.as_str());
        let choose = |id: Option<String>| {
            let what = what.clone();
            move |this: &mut Waffle, _: &mut gpui_kit::Window, cx: &mut Context<Waffle>| this.choose_cloud(&what, id.clone(), cx)
        };
        let mut entries = vec![item("Automatic", choose(None)).icon(Glyph::Cloud).hint("One with enough room").radio(chosen.is_none()).entry()];
        for provider in Provider::ALL {
            let mine: Vec<&Kept> = cloud.storages.iter().filter(|kept| kept.provider() == provider).collect();
            if mine.is_empty() {
                continue;
            }
            entries.push(Entry::Brand { picture: picture(provider), name: provider.label().into() });
            entries.extend(mine.into_iter().map(|kept| {
                let row = item(if hidden() { provider.label() } else { kept.title() }.to_owned(), choose(Some(kept.id.clone()))).radio(chosen == Some(kept.id.as_str()));
                let row = match kept.space {
                    Some(space) => row.end(format!("{} free", room(space.free))),
                    None => row,
                };
                if kept.has_room(size) { row } else { row.disabled() }.entry()
            }));
        }
        if !matches!(what, For::Every) {
            entries.push(Entry::Separator);
            entries.push(item("Link another storage", |this, window, cx| this.open_cloud_setup(Vec::new(), window, cx)).icon(Glyph::Plus).entry());
        }
        entries
    }

    fn choose_cloud(&mut self, what: &For, id: Option<String>, cx: &mut Context<Self>) {
        let pick = id.clone().map_or(Pick::Any, Pick::Only);
        match what {
            For::Every => self.change_my_cloud(|cloud| cloud.always = id, cx),
            For::File(source) => {
                if let Some(file) = self.pending_files.iter_mut().find(|f| f.source == *source) {
                    file.cloud = pick;
                }
                self.redraw_main(cx);
            }
            For::Resend(message) => {
                let job = message.nonce.as_ref().and_then(|nonce| self.uploads.get_mut(nonce));
                for file in job.into_iter().flat_map(|job| &mut job.cloud).filter(|file| file.placed.is_none()) {
                    file.pick = pick.clone();
                }
                self.retry((**message).clone(), cx);
            }
        }
    }

    /// A waiting file's second line when it goes to your storage: which one, and the menu that changes it.
    pub(crate) fn cloud_line(&self, i: usize, file: &PendingFile, cx: &mut Context<Self>) -> Option<AnyElement> {
        let cloud = self.cloud().filter(|_| file.fit == Fit::Cloud)?;
        let next = cloud.next(&file.cloud, file.size, &Tried::default(), now()).filter(|kept| kept.has_room(file.size));
        let id = SharedString::from(format!("tray-cloud-{i}"));
        let size = room(file.size);
        let source = file.source.clone();
        let limit = room(self.upload_limit());
        let (lead, text, tip) = match next {
            Some(kept) => {
                let called = cloud.called(kept);
                let tip = format!("Over your {limit} upload limit, so it goes to {called} on {} and the message carries a link.", kept.provider().label());
                (logo(kept.provider(), ui::ICON_SM), format!("{size} · {called}"), tip)
            }
            None => {
                let tip = "None of your storages has enough room for it. Link another one, or free some space.".to_owned();
                (ui::Icon::new(Glyph::Warning).size(ui::ICON_SM).into_any_element(), format!("{size} · no room"), tip)
            }
        };
        let line = ui::Button::new(id)
            .variant(ui::ButtonVariant::Ghost)
            .size(ui::ButtonSize::Sm)
            .w_full()
            .px_1()
            .gap_1p5()
            .text_size(ui::TEXT_XS)
            .font_weight(gpui_kit::FontWeight::NORMAL)
            .text_color(if next.is_some() { palette::muted(cx) } else { palette::warning_ink(cx) })
            .tooltip_text(tip)
            .child(lead)
            .child(ui::line(text).flex_1().text_left())
            .child(ui::Icon::new(Glyph::ChevronDown).size(ui::ICON_XS).flex_none())
            .on_click(cx.listener(move |this, e: &ClickEvent, _, cx| {
                cx.stop_propagation();
                this.open_cloud_choice(e.position(), For::File(source.clone()), cx);
            }));
        // lint-allow(raw-margin, raw-px): optical, so the logo sits on the file name's text edge and only the hover fill reaches past it
        Some(ui::row().h(ui::LINE_SM).mx(px(-4.)).child(line).into_any_element())
    }
}
