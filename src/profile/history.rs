// Taking something you did out of your history, from its row in your own profile, and the rest of a row's menu.
use gpui_kit::{AppContext as _, Context, FontWeight, IntoElement, ObjectFit, ParentElement, Render, SharedString, Styled, StyledImage as _, Window, px};

use crate::{
    Waffle,
    discord::{Method, RecentEntry, RecentKind},
    menu::{Entry, item},
    palette::{self, Level},
    ui::{self, Squircle},
};

const ENTRY_ART: f32 = 48.;

pub(super) fn clear_label(kind: RecentKind) -> &'static str {
    match kind {
        RecentKind::Played | RecentKind::Launched => "Clear Game History",
        RecentKind::Watched => "Clear Watch History",
        RecentKind::Listened => "Clear Listening History",
        RecentKind::Status => "Clear Status History",
    }
}

impl Waffle {
    pub(super) fn recent_menu(&self, entry: &RecentEntry, mine: bool) -> Vec<Entry> {
        let mut out = Vec::new();
        match (entry.kind, &entry.app_id, &entry.url) {
            (RecentKind::Played, Some(id), _) => {
                let (id, name) = (id.clone(), entry.title.clone());
                out.push(item("View Game Profile", move |this, _, cx| this.open_game_profile(id.clone(), name.clone(), cx)).entry());
            }
            (RecentKind::Listened, _, Some(_)) if self.spotify_unlinked() => out.push(item("Connect Spotify", |this, window, cx| this.open_settings(crate::settings::Page::Connections, window, cx)).entry()),
            (RecentKind::Listened, _, Some(url)) => {
                let track = url.rsplit('/').next().unwrap_or_default().to_owned();
                out.push(item("Play on Spotify", move |this, _, cx| this.open_song(&track, cx)).entry());
            }
            (RecentKind::Watched, _, Some(url)) => {
                let url = url.clone();
                let label = if url.contains("crunchyroll.com") { "Watch on Crunchyroll" } else { "View Activity" };
                out.push(item(label, move |_, _, cx| crate::link_preview::open_web(&url, cx)).entry());
            }
            (RecentKind::Launched, Some(id), _) => {
                let id = id.clone();
                out.push(item("View Activity", move |this, _, cx| this.open_app_here(id.clone(), cx)).entry());
            }
            _ => {}
        }
        if mine {
            out.push(item("Manage Privacy", |this, window, cx| this.open_settings(crate::settings::Page::ActivityPrivacy, window, cx)).entry());
            let entry = entry.clone();
            out.push(item(clear_label(entry.kind), move |this, _, cx| this.ask_clear_history(entry.clone(), cx)).danger().entry());
        }
        out
    }

    pub(super) fn ask_clear_history(&mut self, entry: RecentEntry, cx: &mut Context<Self>) {
        self.clear_history_dialog(clear_label(entry.kind), "Clear", entry, cx);
    }

    fn clear_history_dialog(&mut self, title: &'static str, button: &'static str, entry: RecentEntry, cx: &mut Context<Self>) {
        let body = "This will remove this activity from your history across all surfaces on Discord. You can also manage your activity privacy in settings.";
        let icon = entry.image.clone().or_else(|| entry.app_id.as_deref().and_then(|id| self.app_icon(id, cx)));
        let view = cx.new(|_| Cleared { icon, title: entry.title.clone().into(), subtitle: entry.subtitle.clone().map(Into::into) });
        self.confirm(title, body, button, move |this, _, cx| this.clear_history(entry.clone(), cx), cx);
        self.set_dialog_view(view.into());
    }

    #[cfg(debug_assertions)]
    pub(crate) fn demo_clear_history(&mut self, cx: &mut Context<Self>) {
        let entry = RecentEntry { id: "1".into(), kind: RecentKind::Watched, title: "Frieren: Beyond Journey's End".into(), subtitle: Some("The Journey's End, episode 1 of a very long season".into()), image: Some("brand/icons/peek.png".into()), ..Default::default() };
        self.clear_history_dialog("Clear failed", "Retry", entry, cx);
    }

    // Off the list at once; a refusal puts it back and asks whether to try again.
    fn clear_history(&mut self, entry: RecentEntry, cx: &mut Context<Self>) {
        let (Some(client), mine) = (self.client.clone(), self.my_id().to_owned()) else { return };
        let Some(list) = self.profile_card.as_mut().filter(|c| c.user.id == mine).and_then(|c| c.recent.as_mut()) else { return };
        let Some(at) = list.iter().position(|e| e.id == entry.id) else { return };
        list.remove(at);
        self.redraw_overlays(cx);
        let path = format!("/content-inventory/users/@me/outbox/entries/id/{}/history", entry.id);
        cx.spawn(async move |this, cx| {
            let result = client.call(Method::DELETE, path, None).await;
            this.update(cx, |this, cx| {
                if result.is_ok() {
                    return;
                }
                if let Some(list) = this.profile_card.as_mut().filter(|c| c.user.id == mine).and_then(|c| c.recent.as_mut()) {
                    list.insert(at.min(list.len()), entry.clone());
                }
                this.redraw_overlays(cx);
                this.clear_history_dialog("Clear failed", "Retry", entry, cx);
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): one request, ended by its answer, holding a WeakEntity
    }
}

// The entry a "Clear History" question is about.
struct Cleared {
    icon: Option<String>,
    title: SharedString,
    subtitle: Option<SharedString>,
}

impl Render for Cleared {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("Cleared");
        let words = ui::col().flex_1().min_w_0().child(ui::line(self.title.clone()).font_weight(FontWeight::SEMIBOLD).text_color(palette::strong(cx))).children(self.subtitle.clone().map(|s| ui::line(s).text_size(ui::TEXT_XS).text_color(palette::muted(cx))));
        ui::row().gap_3().p_3().squircle(ui::RADIUS_LG).bg(palette::surface(Level::Page, cx)).children(self.icon.clone().map(|url| ui::media(url, ui::all(ui::RADIUS_SM)).size(px(ENTRY_ART)).flex_none().object_fit(ObjectFit::Cover))).child(words)
    }
}
