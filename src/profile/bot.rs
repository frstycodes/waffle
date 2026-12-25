// What a bot's full profile has that a person's doesn't: Add App, its links, and what its app can read.
use gpui_kit::{Context, Div, FontWeight, MouseButton, MouseDownEvent, div, prelude::*};

use super::Ink;
use crate::{
    Waffle,
    discord::BotApp,
    icons::Glyph,
    menu::item,
    ui::{self, Icon},
};

// The app's privileged access, granted outright or within the limit for small apps.
// Not verified: the flag bits, from memory of Discord's application flags.
const PRESENCE: u64 = 1 << 12 | 1 << 13;
const MEMBERS: u64 = 1 << 14 | 1 << 15;
const CONTENT: u64 = 1 << 18 | 1 << 19;

const EMBEDDED: u64 = 1 << 17;

const HELP: &str = "https://support.discord.com/hc/articles/7933951485975";

fn access(flags: u64) -> Vec<(Glyph, &'static str, &'static str)> {
    [
        (CONTENT, Glyph::ChatRound, "Read Messages", "Can access messages in this server and read their contents."),
        (PRESENCE, Glyph::Game, "Presence", "Can see online status of server members and what they are playing, watching, or listening to."),
        (MEMBERS, Glyph::Users, "Members", "Can see who's in the server and their roles, nicknames, and permission changes."),
    ]
    .into_iter()
    .filter(|(bits, ..)| flags & bits != 0)
    .map(|(_, glyph, title, line)| (glyph, title, line))
    .collect()
}

fn install_url(app: &BotApp) -> Option<String> {
    app.install_url.clone().or_else(|| app.installable.then(|| format!("https://discord.com/oauth2/authorize?client_id={}", app.id)))
}

impl Waffle {
    // Starts the app's activity in your call, or over the chat you have open.
    pub(crate) fn open_app_here(&mut self, app_id: String, cx: &mut Context<Self>) {
        let Some(place) = self.call_place().or_else(|| self.chat_place()) else { return self.show_failure("Open a chat or join a call to start this activity", cx) };
        if let Some(blocked) = self.activities_blocked(&place) {
            return self.show_failure(blocked, cx);
        }
        self.profile_card = None;
        self.fetch_app(&app_id, cx);
        self.launch_activity_at(app_id, place, cx);
        self.redraw_overlays(cx);
    }

    // Open App and Add App, the ones this app has.
    pub(super) fn app_buttons(&self, app: &BotApp, cx: &mut Context<Self>) -> Vec<ui::Button> {
        let open = (app.flags & EMBEDDED != 0).then(|| {
            let id = app.id.clone();
            ui::Button::new("profile-open-app").child(Icon::new(Glyph::Play).size(ui::ICON_MD)).child("Open App").on_click(cx.listener(move |this, _, _, cx| this.open_app_here(id.clone(), cx)))
        });
        let add = self.add_app_button(app, cx).map(|add| if open.is_some() { add.variant(ui::ButtonVariant::Secondary) } else { add });
        open.into_iter().chain(add).collect()
    }

    fn add_app_button(&self, app: &BotApp, cx: &mut Context<Self>) -> Option<ui::Button> {
        let url = install_url(app)?;
        let away = app.install_url.as_deref().is_some_and(|u| crate::link_preview::web_host(u).is_none_or(|host| host != "discord.com"));
        let copied = url.clone();
        let button = ui::Button::new("full-profile-add-app").child(Icon::new(if away { Glyph::Open } else { Glyph::Plus }).size(ui::ICON_MD)).child("Add App");
        Some(
            button
                .on_click(cx.listener(move |this, _, window, cx| match away {
                    true => this.open_link_button(url.clone(), window, cx),
                    false => match crate::add_app::Request::read(&url) {
                        Some(request) => this.open_add_app(request, cx),
                        None => crate::link_preview::open_web(&url, cx),
                    },
                }))
                .on_mouse_down(MouseButton::Right, cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    let copied = copied.clone();
                    this.open_live_menu(event.position, move |_, _| vec![item("Copy Add App URL", { let url = copied.clone(); move |this, _, cx| this.copy_link(url.clone(), cx) }).icon(Glyph::Link).entry()], cx);
                })),
        )
    }

    pub(super) fn data_access_tab(&self, app: Option<&BotApp>, ink: Ink) -> Div {
        let rows = access(app.map_or(0, |a| a.flags)).into_iter().map(|(glyph, title, line)| {
            let words = ui::col().flex_1().gap_0p5().child(div().font_weight(FontWeight::SEMIBOLD).text_color(ink.strong).child(title)).child(div().text_size(ui::TEXT_SM).text_color(ink.text).child(line));
            ui::row().items_start().gap_3().child(Icon::new(glyph).size(ui::ICON_LG).flex_none().text_color(ink.muted)).child(words)
        });
        let help = ui::Button::new("full-profile-data-help").variant(ui::ButtonVariant::Link).child("Visit the Help Center to learn more").on_click(|_, _, cx| crate::link_preview::open_web(HELP, cx));
        let foot = ui::col().items_start().gap_1().text_size(ui::TEXT_SM).text_color(ink.muted).child("All apps can access a set of baseline data.").child(help);
        ui::col().gap_5().children(rows).child(foot)
    }
}

// Its terms and privacy policy, the ones it names.
pub(super) fn app_links(app: &BotApp, cx: &mut Context<Waffle>) -> Option<Div> {
    let links: Vec<_> = [("Terms of Service", app.terms.clone()), ("Privacy Policy", app.privacy.clone())]
        .into_iter()
        .filter_map(|(label, url)| {
            let url = url?;
            Some(ui::Button::new(label).variant(ui::ButtonVariant::Link).child(label).on_click(cx.listener(move |this, _, window, cx| this.open_link_button(url.clone(), window, cx))))
        })
        .collect();
    (!links.is_empty()).then(|| ui::col().items_start().gap_1().children(links))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn access_follows_the_apps_flags() {
        assert!(access(0).is_empty());
        assert_eq!(access(1 << 19 | 1 << 14).iter().map(|a| a.1).collect::<Vec<_>>(), ["Read Messages", "Members"]);
    }

    #[test]
    fn an_app_that_cant_be_installed_offers_nothing() {
        let app = BotApp { id: "7".into(), ..Default::default() };
        assert_eq!(install_url(&app), None);
        assert_eq!(install_url(&BotApp { installable: true, ..app.clone() }).as_deref(), Some("https://discord.com/oauth2/authorize?client_id=7"));
        assert_eq!(install_url(&BotApp { install_url: Some("https://bot.example/add".into()), ..app }).as_deref(), Some("https://bot.example/add"));
    }
}
