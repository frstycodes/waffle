// Authorized Apps: which apps the account let in, what each may do, and taking it back.
use gpui_kit::{Context, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window, div};

use super::{
    Page, Section,
    access::{Fetched, failed, loading},
};
use crate::{
    Waffle,
    discord::{AuthorizedApp, Method},
    icons::Glyph,
    menu::{Entry, item},
    report::ReportTarget,
    ui::{self, OnPress as _},
};

const INTRO: &str = "Enhance your Discord experience by authorizing and integrating third-party services";
// More scopes than this read as a count, since a bot can hold dozens.
const SCOPES_LISTED: usize = 3;

fn matches(app: &AuthorizedApp, query: &str) -> bool {
    let query = query.trim().to_lowercase();
    query.is_empty() || app.name.to_lowercase().contains(&query)
}

impl Waffle {
    pub(super) fn authorized_apps_page(&self, _window: &mut Window, cx: &mut Context<Self>) -> Vec<Section> {
        let Some(view) = &self.settings else { return Vec::new() };
        let is_empty = std::matches!(&view.access.apps, Fetched::Ready(apps) if apps.is_empty());
        let body = match &view.access.apps {
            Fetched::Loading => loading("apps", cx),
            Fetched::Failed(error) => failed("apps", "your authorized apps", error, Page::AuthorizedApps, cx),
            Fetched::Ready(_) if is_empty => ui::Empty::new("authorized-apps-empty", crate::illustration::Illustration::InboxEmpty, "No Authorized Apps", INTRO, cx).into_any_element(),
            Fetched::Ready(apps) => self.apps_list(apps, cx),
        };
        let search = (!is_empty).then(|| self.find_field(Page::AuthorizedApps, cx)).flatten();
        vec![Section::keyed("Authorized Apps", ui::col().gap_4().children((!is_empty).then(|| ui::settings_caption(INTRO, cx))).children(search).child(body))]
    }

    fn apps_list(&self, apps: &[AuthorizedApp], cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let query = self.found_in(Page::AuthorizedApps, cx);
        let mut newest: Vec<&AuthorizedApp> = apps.iter().filter(|app| matches(app, &query)).collect();
        // lint-allow(render-work): a person's authorized apps, a few dozen at most
        newest.sort_by_key(|a| std::cmp::Reverse(a.token_id.parse::<u64>().unwrap_or(0)));
        if newest.is_empty() {
            return ui::settings_caption("No apps match", cx).into_any_element();
        }
        let mut card = ui::Card::new(cx);
        for (i, app) in newest.into_iter().enumerate() {
            let open = self.settings.as_ref().is_some_and(|v| v.open_apps.contains(&app.token_id));
            let (token, name) = (app.token_id.clone(), app.name.clone());
            let deauthorize = ui::Button::new(SharedString::from(format!("deauthorize-{token}"))).variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::Sm).child("Deauthorize").on_click(cx.listener(move |this, _, _, cx| this.ask_deauthorize(token.clone(), name.clone(), cx)));
            let token = app.token_id.clone();
            let more = ui::Button::new(SharedString::from(format!("app-more-{token}")))
                .variant(ui::ButtonVariant::Ghost)
                .size(ui::ButtonSize::IconSm)
                .icon(if open { Glyph::ChevronUp } else { Glyph::ChevronDown })
                .tooltip_text(if open { "Hide details" } else { "Show details" })
                .on_click(cx.listener(move |this, _, _, cx| this.unfold_app(&token, cx)));
            let menu_app = app.clone();
            let menu = ui::Button::new(SharedString::from(format!("app-menu-{}", app.token_id)))
                .variant(ui::ButtonVariant::Ghost)
                .size(ui::ButtonSize::IconSm)
                .icon(Glyph::More)
                .tooltip_text("More")
                .on_press(cx.listener(move |this, e: &gpui_kit::ClickEvent, _, cx| this.open_menu(e.position(), app_menu(&menu_app), cx)));
            let icon = app.icon.as_deref().map(|hash| crate::discord::app_icon_url(&app.app_id, hash));
            let row = ui::Item::setting(SharedString::from(format!("app-{}", app.token_id)), i > 0, cx)
                .child(div().flex_none().child(ui::app_tile(icon.as_deref(), &app.name, &app.app_id, ui::AVATAR_LG, cx)))
                .child(ui::settings_text(app.name.clone(), Some(app_detail(app)), cx))
                .child(menu)
                .child(more)
                .child(deauthorize);
            card = card.child(row).children(open.then(|| app_details(app, cx)));
        }
        card.into_any_element()
    }

    fn unfold_app(&mut self, token_id: &str, cx: &mut Context<Self>) {
        if let Some(view) = &mut self.settings
            && !view.open_apps.remove(token_id)
        {
            view.open_apps.insert(token_id.to_owned());
        }
        // lint-allow(global-notify): the settings window is built in Waffle's own render_root, not in a column, so only an app redraw shows this change
        cx.notify();
    }

    pub(crate) fn ask_deauthorize(&mut self, token_id: String, name: String, cx: &mut Context<Self>) {
        let listed = match self.settings.as_ref().map(|v| &v.access.apps) {
            Some(Fetched::Ready(apps)) => apps.iter().find(|a| a.token_id == token_id),
            _ => None,
        };
        let app = listed.or_else(|| self.authorized_apps.iter().flatten().find(|a| a.token_id == token_id));
        let (title, body, notes) = leaving(app, &name);
        self.confirm(title, body, "Deauthorize", move |this, _, cx| {
            let gone = token_id.clone();
            this.rest(
                Method::DELETE,
                format!("/oauth2/tokens/{token_id}"),
                None,
                move |this, cx| {
                    this.authorized_apps.iter_mut().for_each(|list| list.retain(|a| a.token_id != gone));
                    this.redraw_main(cx);
                    if let Some(Fetched::Ready(list)) = this.settings.as_mut().map(|v| &mut v.access.apps) {
                        list.retain(|a| a.token_id != gone);
                    }
                },
                cx,
            );
        }, cx);
        if !notes.is_empty() {
            self.set_dialog_note(notes);
        }
    }
}

// Xbox and PlayStation are apps here and accounts on Connections at once.
fn is_connection(app_id: &str) -> bool {
    ["622174530214821906", "984193235868065795", "1008890872156405890"].contains(&app_id)
}

// What taking an app's access back says: a game tied to your account loses more than a link.
fn leaving(app: Option<&AuthorizedApp>, name: &str) -> (String, String, String) {
    let linked = app.is_some_and(AuthorizedApp::links_accounts);
    let (title, body) = match linked {
        true => (format!("Disconnect {name}"), format!("You will no longer be able to access the features of {name} on your Discord account.")),
        false => ("Deauthorize Application".to_owned(), format!("This action will remove the link between your Discord account and {name}")),
    };
    let friends = linked.then(|| "If you disconnect your accounts, your direct messages will stay on Discord and your in-game friends will remain in the game.".to_owned());
    let connection = app.is_some_and(|a| is_connection(&a.app_id)).then(|| format!("{name} is also a Connected Account. Disconnecting will also remove it from Connected Accounts."));
    (title, body, friends.into_iter().chain(connection).collect::<Vec<_>>().join(" "))
}

fn disclosure(kind: u64) -> Option<&'static str> {
    match kind {
        1 => Some("Developer may see your IP address while you use this application."),
        2 => Some("Developer may show ads while you use this application."),
        _ => None,
    }
}

// Discord's: blocking its bot, reporting it, and its ID.
fn app_menu(app: &AuthorizedApp) -> Vec<Entry> {
    let block = app.bot.clone().map(|bot| item("Block", move |this, _, cx| this.ask_block(bot.clone(), cx)).danger().icon(Glyph::Prohibit).entry());
    let (id, name) = (app.app_id.clone(), app.name.clone());
    let report = item("Report", move |this, _, cx| this.open_report(ReportTarget::App { id: id.clone(), name: name.clone(), entrypoint: "authorized_apps_settings" }, cx)).danger().icon(Glyph::Flag).entry();
    let id = app.app_id.clone();
    let copy = item("Copy App ID", move |this, _, cx| this.copy_text(id.clone(), cx)).icon(Glyph::Id).entry();
    block.into_iter().chain([report, Entry::Separator, copy]).collect()
}

// What the app says about itself, every permission it holds, and where its terms are.
fn app_details(app: &AuthorizedApp, cx: &mut Context<Waffle>) -> gpui_kit::Stateful<gpui_kit::Div> {
    let key = |part: &str| SharedString::from(format!("app-{part}-{}", app.token_id));
    let links = [("terms", "Terms of Service", &app.terms_url), ("privacy", "Privacy Policy", &app.privacy_url)];
    let links = links.into_iter().filter_map(|(id, label, url)| {
        let url = url.clone().filter(|url| url.starts_with("https://"))?;
        Some(ui::Button::new(key(id)).variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::Sm).child(label).on_click(move |_, _, cx| crate::link_preview::open_web(&url, cx)))
    });
    let also = match (app.is_publisher(), is_connection(&app.app_id)) {
        (true, _) => Some(format!("{} is also a publisher that connects multiple games under a single account experience.", app.name)),
        (false, true) => Some(format!("{} is also a connected account. Visit Connections for more information.", app.name)),
        (false, false) => None,
    };
    let about = app.description.clone().filter(|d| !d.trim().is_empty()).map(|d| ui::settings_caption(d, cx));
    let scopes = app.scopes.iter().map(|scope| scope_label(scope)).chain(app.disclosures.iter().filter_map(|kind| disclosure(*kind)));
    let scopes = scopes.map(|line| ui::settings_caption(format!("\u{2022} {line}"), cx)).collect::<Vec<_>>();
    ui::Item::setting(key("details"), false, cx).child(ui::col().flex_1().gap_2().children(about).child(ui::col().gap_1().children(scopes)).children(also.map(|line| ui::settings_caption(line, cx))).child(ui::row().flex_wrap().gap_2().children(links.collect::<Vec<_>>())))
}

fn app_detail(app: &AuthorizedApp) -> String {
    let labels: Vec<&str> = app.scopes.iter().map(|s| scope_label(s)).collect();
    let permissions = match labels.len() {
        0 => None,
        n if n > SCOPES_LISTED => Some(format!("{n} permissions enabled")),
        _ => Some(labels.join(" · ")),
    };
    let date = app.authorized_at().map(|at| format!("Authorized on {}", at.format("%b %-d, %Y")));
    permissions.into_iter().chain(date).collect::<Vec<_>>().join(" · ")
}

// Discord's wording for the OAuth scopes apps ask for; one it hasn't a line for shows as its own name.
fn scope_label(scope: &str) -> &str {
    match scope {
        "identify" => "Access your username, avatar, and banner",
        "identify.premium" => "Access your Nitro status",
        "openid" => "Access your profile information",
        "email" => "Access your email address",
        "bot" => "Add a bot to a server",
        "connections" => "Access your third-party connections",
        "messages.read" => "Read all messages",
        "guilds" => "Know what servers you're in",
        "guilds.join" => "Join servers for you",
        "guilds.members.read" => "Read your member info (nickname, avatar, roles, etc...) for servers you belong to",
        "guilds.channels.read" => "Read the channel list for servers you belong to and some channel info (name, type, sort order, etc...)",
        "gdm.join" => "Join group DMs for you",
        "rpc" => "Interface with your Discord client",
        "rpc.notifications.read" => "Listen to notifications over your Discord client",
        "rpc.voice.read" => "Read your voice settings and listen for voice events",
        "rpc.voice.write" => "Alter your voice settings and use soundboard",
        "rpc.video.read" => "Read your video state",
        "rpc.video.write" => "Alter your video settings and start video",
        "rpc.screenshare.read" => "Read your screenshare state",
        "rpc.screenshare.write" => "Alter your screenshare settings and start screenshare",
        "rpc.activities.write" => "Set your current activity",
        "applications.commands" => "Create commands",
        "applications.commands.update" => "Update commands",
        "applications.builds.upload" => "Upload and manage builds",
        "applications.builds.read" => "Read build information",
        "applications.entitlements" => "Manage entitlements",
        "activities.read" => "Access your Active Now activities",
        "activities.write" => "Update your current activity",
        "activities.invites.write" => "Send activity invites",
        "relationships.read" => "See your friends, pending friend requests, and blocked users",
        "voice" => "Connect to voice on your behalf and see others who are in any voice channel or call",
        "dm_channels.read" => "See information about the DMs and GDMs you are in",
        "role_connections.write" => "Update your connection and metadata for this application",
        "presences.read" => "See who is online",
        "presences.write" => "Set your online status and current activity",
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(scopes: &[&str]) -> AuthorizedApp {
        AuthorizedApp { token_id: "1".into(), app_id: "2".into(), name: "Night Bot".into(), icon: None, description: None, terms_url: None, privacy_url: None, scopes: scopes.iter().map(|s| s.to_string()).collect(), disclosures: Vec::new(), bot: None, flags: 0 }
    }

    #[test]
    fn many_permissions_read_as_a_count() {
        assert!(app_detail(&app(&["identify", "email"])).starts_with("Access your username, avatar, and banner · Access your email address"));
        assert!(app_detail(&app(&["identify", "email", "guilds", "bot"])).starts_with("4 permissions enabled"));
        assert!(app_detail(&app(&["made.up"])).starts_with("made.up"));
    }

    #[test]
    fn leaving_says_what_goes_with_the_app() {
        assert_eq!(leaving(None, "Kettle").0, "Deauthorize Application");
        let game = AuthorizedApp { flags: u64::MAX, ..app(&["sdk.social_layer"]) };
        let (title, _, note) = leaving(Some(&game), "Kettle");
        assert_eq!(title, "Disconnect Kettle");
        assert!(note.starts_with("If you disconnect") && !note.contains("Connected Account"));
        let xbox = AuthorizedApp { app_id: "622174530214821906".into(), ..app(&["identify"]) };
        assert!(leaving(Some(&xbox), "Xbox").2.starts_with("Xbox is also a Connected Account."));
    }

    #[test]
    fn an_app_is_found_by_part_of_its_name() {
        assert!(matches(&app(&[]), " night") && matches(&app(&[]), ""));
        assert!(!matches(&app(&[]), "day"));
    }
}
