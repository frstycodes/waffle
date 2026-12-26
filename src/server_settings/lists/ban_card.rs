// One ban opened from the list: who it is, why they were banned, and the way back.
use gpui_kit::{AppContext as _, Context, IntoElement, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, WeakEntity, Window, div};

use super::{Page, Person, api};
use crate::{Waffle, admin_dialog, channel_settings::Load, discord::perm, palette, ui};

struct BanCard {
    waffle: WeakEntity<Waffle>,
    guild_id: String,
    ban: Person,
    // Reading the audit log is enough to see the list; lifting a ban takes Ban Members.
    can_revoke: bool,
    busy: bool,
    error: Option<SharedString>,
}

impl BanCard {
    fn revoke(&mut self, cx: &mut Context<Self>) {
        (self.busy, self.error) = (true, None);
        cx.notify();
        let (view, guild_id, ban) = (cx.weak_entity(), self.guild_id.clone(), self.ban.clone());
        self.waffle
            .update(cx, |this, cx| {
                this.server_call(api::unban(&guild_id, &ban.id), move |this, result, cx| match result {
                    Ok(_) => {
                        if view.upgrade().is_some() {
                            this.close_admin_dialog(cx);
                        }
                        let Some(l) = this.server_settings.as_mut().filter(|v| v.guild_id == guild_id).map(|v| &mut v.lists) else { return };
                        if let Load::Ready(bans) = &mut l.bans {
                            bans.retain(|b| b.id != ban.id);
                        }
                        l.ban_hits.found.retain(|b| b.id != ban.id);
                        this.offer_undo(format!("Unbanned {}", ban.name), api::ban(&guild_id, &ban.id, 0).reason(ban.note.clone()), cx);
                    }
                    Err(error) => admin_dialog::refused(&view, error, |card: &mut Self, error| (card.busy, card.error) = (false, Some(error)), this, cx),
                }, cx);
            })
            .ok();
    }
}

impl Render for BanCard {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("BanCard");
        let reason = self.ban.note.clone().filter(|r| !r.trim().is_empty());
        let ink = if reason.is_some() { palette::text(cx) } else { palette::muted(cx) };
        let waffle = self.waffle.clone();
        let cancel = ui::Button::new("ban-card-cancel").variant(ui::ButtonVariant::Secondary).autofocus(true).child(if self.can_revoke { "Cancel" } else { "Close" }).on_click(move |_, _, cx| admin_dialog::close(&waffle, cx));
        let revoke = self.can_revoke.then(|| ui::Button::new("ban-card-revoke").variant(ui::ButtonVariant::Destructive).disabled(self.busy).loading(self.busy.then_some("Revoking")).child("Revoke Ban").on_click(cx.listener(|card, _, _, cx| card.revoke(cx))));
        ui::col()
            .gap_4()
            .child(admin_dialog::head(self.ban.name.clone(), "", cx))
            .child(ui::Field::new("Ban Reason", cx).child(div().text_color(ink).child(reason.unwrap_or_else(|| "No reason given".into()))))
            .children(self.error.clone().map(|e| ui::FieldError::new(e, cx)))
            .child(ui::DialogFooter::new().child(cancel).children(revoke))
    }
}

impl Waffle {
    pub(super) fn open_ban_card(&mut self, ban: Person, cx: &mut Context<Self>) {
        let Some(guild_id) = self.server_settings.as_ref().map(|v| v.guild_id.clone()) else { return };
        let can_revoke = self.with_access(&guild_id, |me| me.has(perm::BAN_MEMBERS)).unwrap_or(false);
        let waffle = cx.weak_entity();
        let card = cx.new(|_| BanCard { waffle, guild_id, ban, can_revoke, busy: false, error: None });
        self.open_admin_dialog(card, ui::DIALOG_SM, cx);
    }

    #[cfg(debug_assertions)]
    pub(crate) fn demo_ban_card(&mut self, cx: &mut Context<Self>) {
        let first = match self.server_settings.as_ref().map(|v| &v.lists.bans) {
            Some(Load::Ready(bans)) => bans.first().cloned(),
            _ => None,
        };
        if let Some(ban) = first {
            self.open_ban_card(ban, cx);
        }
    }

    // The next thousand bans, once the list has shown all it holds.
    pub(super) fn more_bans(&mut self, cx: &mut Context<Self>) {
        let Some(view) = &mut self.server_settings else { return };
        let pages = &mut view.lists.ban_pages;
        pages.shown += super::bans::SHOWN;
        let held = if let Load::Ready(bans) = &view.lists.bans { bans.len() } else { 0 };
        let Some(after) = pages.after.clone().filter(|_| !pages.loading && pages.shown > held) else {
            return cx.notify(); // lint-allow(global-notify): the server settings window is built by the root render over the columns, so every column's draw reads it
        };
        pages.loading = true;
        let call = api::bans(&view.guild_id, Some(&after));
        self.settings_call(call, |this, result, cx| {
            let Some(l) = this.lists() else { return };
            l.ban_pages.loading = false;
            match result {
                Ok(body) => l.add_bans(&body),
                Err(error) => this.show_failure(error, cx),
            }
        }, cx);
        cx.notify(); // lint-allow(global-notify): the server settings window is built by the root render over the columns, so every column's draw reads it
    }

    pub(super) fn load_bans(&mut self, cx: &mut Context<Self>) {
        let Some(guild_id) = self.server_settings.as_ref().map(|v| v.guild_id.clone()) else { return };
        self.settings_call(api::bans(&guild_id, None), |this, result, _| {
            let Some(l) = this.lists() else { return };
            match result {
                Ok(body) => {
                    (l.bans, l.ban_pages) = (Load::Ready(Vec::new()), Default::default());
                    l.add_bans(&body);
                }
                Err(error) => l.bans = Load::Failed(error),
            }
        }, cx);
    }

    // The template's page is read as the window opens, so the menu can say it is out of date.
    pub(in crate::server_settings) fn load_template_state(&mut self, cx: &mut Context<Self>) {
        let Some(guild_id) = self.server_settings.as_ref().map(|v| v.guild_id.clone()) else { return };
        if self.with_access(&guild_id, |me| me.can_open(Page::Template)).unwrap_or(false) && self.server_settings.as_mut().is_some_and(|v| v.loaded.insert(Page::Template)) {
            self.load_server_page(Page::Template, cx);
        }
    }
}
