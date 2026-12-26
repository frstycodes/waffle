// The small ⋯ menus Discord keeps apart from the user menu: an activity card's and a Friends row's.
// Discord draws these items without icons.
use gpui_kit::{Context, Pixels, Point};

use crate::{
    Waffle,
    discord::{ActivityKind, RichPresence, User},
    menu::{Entry, item},
    profile::{FullTab, activity_card::game_of, activity_text::{console, is_spotify}},
    settings::Page,
};

impl Waffle {
    // Discord's activity menu. Its Report Issue sends only an analytics event, which Waffle has nowhere to send.
    pub(crate) fn activity_menu(&self, user: &User, rich: &RichPresence) -> Vec<Entry> {
        if user.bot {
            return Vec::new();
        }
        let mine = self.my_id() == user.id;
        let mut out = Vec::new();
        if self.profile_card.as_ref().is_some_and(|c| c.user.id == user.id && c.full.is_none()) {
            let user = user.clone();
            out.push(item("View All Activity", move |this, _, cx| this.view_full_profile(&user, FullTab::Activity, cx)).entry());
        }
        if let Some((id, name)) = game_of(rich) {
            out.push(item("View Game Profile", move |this, _, cx| this.open_game_profile(id.clone(), name.clone(), cx)).entry());
        }
        let accounts = is_spotify(rich) || rich.name == "Crunchyroll" || console(rich).is_some();
        if !mine && rich.name == "Crunchyroll" {
            out.push(item("Connect Crunchyroll", |this, window, cx| this.open_settings(Page::Connections, window, cx)).entry());
        }
        if mine && (accounts || rich.kind == ActivityKind::Playing) {
            let page = if accounts { Page::Connections } else { Page::ActivityPrivacy };
            out.push(item("Manage Privacy", move |this, window, cx| this.open_settings(page, window, cx)).entry());
        }
        out
    }

    pub(crate) fn open_activity_menu(&mut self, user: User, rich: RichPresence, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.open_live_menu(at, move |this, _| this.activity_menu(&user, &rich), cx);
    }

    // Discord's Friends row ⋯: call them, with or without video, or remove them.
    pub(crate) fn open_friend_row_menu(&mut self, user: User, at: Point<Pixels>, cx: &mut Context<Self>) {
        let (video, voice, removed) = (user.id.clone(), user.id.clone(), user.clone());
        let entries = vec![
            item("Start Video Call", move |this, window, cx| this.ask_start_call(video.clone(), true, window, cx)).entry(),
            item("Start Voice Call", move |this, window, cx| this.ask_start_call(voice.clone(), false, window, cx)).entry(),
            item("Remove Friend", move |this, _, cx| this.ask_remove_friend(&removed, cx)).danger().entry(),
        ];
        self.open_menu(at, entries, cx);
    }
}
