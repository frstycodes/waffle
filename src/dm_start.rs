// The top of a DM's history (design: messages.html#dm-start): who this is, what you share, and the one
// next step. It is the feed's first item once the beginning is loaded, so it stays as messages arrive and
// scrolls away with the history, as Discord's does.
use gpui_kit::{AnyElement, App, Context, FontWeight, SharedString, WeakEntity, Window, div, prelude::*, px, relative};

use crate::{
    Waffle,
    chat::emphasised,
    discord::{Channel, ChannelKind, DmFace, Mark, Relation, User},
    layout::decorated_avatar,
    palette::{self, Level},
    profile::{FullTab, profile_key},
    ui::{self},
};

mod safety;
pub(crate) mod channel_start;
mod server_start;

const FACE: f32 = 80.;
const MUTUAL_FACES: usize = 3;

#[derive(Clone)]
pub(crate) struct DmStart {
    face: DmFace,
    status: Option<Mark>,
    name: SharedString,
    // A person's username, or a group's member count.
    subtitle: Option<SharedString>,
    line: Vec<(String, bool)>,
    mutual: Option<Mutual>,
    person: Option<User>,
    channel: Channel,
    // Report Spam waits for a message to report.
    reportable: bool,
    muted: bool,
    // The link an app holds to your account: its token's id and its name.
    linked: Option<(String, String)>,
    next: Next,
}

// The servers you share: up to three of their faces, and how many there are.
#[derive(Clone)]
struct Mutual {
    faces: Vec<(Option<String>, String)>,
    label: SharedString,
}

// What the header offers a person, by where you stand with them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Next {
    Group,
    Befriend,
    Accept,
    Pending,
    Friends,
    Blocked,
    // A bot can't be friended, only muted or blocked.
    Bot,
}

// The header leads a DM's feed once nothing older is left to load.
pub(crate) fn shows(kind: ChannelKind, has_more: bool) -> bool {
    kind == ChannelKind::Dm && !has_more
}

pub(crate) fn next_step(relation: Option<Relation>, bot: bool) -> Next {
    match relation {
        Some(Relation::Friend) => Next::Friends,
        Some(Relation::Blocked) => Next::Blocked,
        Some(Relation::Incoming) => Next::Accept,
        Some(Relation::Outgoing) => Next::Pending,
        None if bot => Next::Bot,
        None => Next::Befriend,
    }
}

impl Waffle {
    // A 1:1 DM's username and mutual servers come from the person's profile: read from disk or fetched
    // once as the DM opens.
    pub(crate) fn load_dm_profile(&mut self, channel: &Channel, cx: &mut Context<Self>) {
        let Some(person) = channel.recipient.clone() else { return };
        if person.bot && self.authorized_apps.is_none() {
            self.fetch_authorized_apps(cx);
        }
        if self.profiles.cached(&profile_key(&person.id, None)).is_none() {
            self.fetch_profile(person, None, cx);
        }
    }

    // Once a session, for the bots you talk to; a failure leaves Deauthorize to Settings.
    fn fetch_authorized_apps(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        self.authorized_apps = Some(Vec::new());
        cx.spawn(async move |this, cx| {
            let Ok(body) = client.call(crate::discord::Method::GET, "/oauth2/tokens".into(), None).await else { return };
            this.update(cx, |this, cx| {
                this.authorized_apps = Some(crate::discord::parse_authorized_apps(&body));
                this.redraw_main(cx);
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): ends itself once its request resolves, and holds only a weak handle
    }

    pub(crate) fn dm_start(&self, channel: &Channel, has_more: bool, cx: &gpui_kit::App) -> Option<DmStart> {
        if !shows(channel.kind, has_more) {
            return None;
        }
        let Some(person) = channel.recipient.clone() else {
            return Some(DmStart {
                face: channel.face(),
                status: None,
                name: channel.name.clone().into(),
                subtitle: Some(format!("{} members", channel.recipients.len() + 1).into()),
                line: vec![("Welcome to the beginning of the ".into(), false), (channel.name.clone(), true), (" group.".into(), false)],
                mutual: None,
                person: None,
                channel: channel.clone(),
                reportable: false,
                muted: false,
                linked: None,
                next: Next::Group,
            });
        };
        let profile = self.profiles.peek(&profile_key(&person.id, None));
        let app_id = profile.as_ref().and_then(|p| p.app.as_ref()).map(|a| a.id.clone());
        let next = next_step(self.relation(&person.id), person.bot);
        // Discord names the handle here, the display name above it.
        let handle = profile.as_ref().map(|p| crate::streamer_mode::username(&p.username).into_owned()).filter(|u| !u.is_empty()).unwrap_or_else(|| person.name.clone());
        Some(DmStart {
            face: channel.face(),
            status: self.presences.read(cx).get(&person.id).map(|p| p.mark()),
            name: self.friend_name(&person).to_owned().into(),
            subtitle: profile.as_ref().map(|p| crate::streamer_mode::username(&p.username).into_owned()).filter(|u| !u.is_empty()).map(Into::into),
            line: match next {
                Next::Accept => vec![(handle, true), (" sent you a friend request.".into(), false)],
                _ => vec![("This is the beginning of your direct message history with ".into(), false), (handle, true), (".".into(), false)],
            },
            mutual: profile.map(|p| Mutual {
                faces: self.guilds.iter().filter(|g| p.mutual_guilds.iter().any(|m| m.id == g.id)).take(MUTUAL_FACES).map(|g| (g.icon.clone(), g.name.clone())).collect(),
                label: mutual_servers(p.mutual_server_count).into(),
            }),
            channel: channel.clone(),
            reportable: self.has_message(&channel.id),
            muted: self.guild_settings.get("@me").is_some_and(|s| s.channel_muted(&channel.id)),
            linked: self.authorized_apps.iter().flatten().find(|a| person.bot && (a.app_id == person.id || app_id.as_ref() == Some(&a.app_id))).map(|a| (a.token_id.clone(), a.name.clone())),
            next,
            person: Some(person),
        })
    }
}

fn mutual_servers(count: usize) -> String {
    match count {
        0 => "No servers in common".into(),
        1 => "1 Mutual Server".into(),
        n => format!("{n} Mutual Servers"),
    }
}

pub(crate) fn dm_start_header(start: &DmStart, this: WeakEntity<Waffle>, cx: &App) -> AnyElement {
    let page = palette::surface(Level::Page, cx);
    let face = match (&start.face, start.person.is_some()) {
        (DmFace::One(url), true) => decorated_avatar(url, None, FACE, start.status, page).into_any_element(),
        (face, _) => ui::dm_face(face, FACE, page),
    };
    let face = match start.next {
        // A group's picture is where you change it.
        Next::Group => {
            let (this, id) = (this.clone(), start.channel.id.clone());
            div().pb_2().child(ui::pressable(div().id("dm-start-face"), 0.97).cursor_pointer().child(face).tooltip(ui::Tooltip::text("Edit Group")).on_click(move |_, window, cx| {
                this.update(cx, |this, cx| this.open_edit_group(id.clone(), window, cx)).ok();
            }))
        }
        _ => div().pb_2().child(face),
    };
    ui::col()
        .w_full()
        .px(px(crate::chat::GUTTER))
        .pt_2()
        .pb_4()
        .items_start()
        .gap_1()
        .child(face)
        .child(ui::line(start.name.clone()).max_w_full().text_size(ui::TEXT_XL).line_height(relative(1.2)).font_weight(FontWeight::BOLD).text_color(palette::strong(cx)))
        .children(start.subtitle.clone().map(|s| ui::line(s).max_w_full().text_size(ui::TEXT_MD).text_color(palette::muted(cx))))
        .child(div().pt_1p5().text_size(ui::TEXT_MD).text_color(palette::muted(cx)).child(emphasised(&start.line, palette::strong(cx))))
        .children(mutual_line(start, this.clone(), cx))
        .children(actions(start, this, cx))
        .into_any_element()
}

// The shared servers, which open the full profile's list of them.
fn mutual_line(start: &DmStart, this: WeakEntity<Waffle>, cx: &App) -> Option<AnyElement> {
    let (mutual, person) = (start.mutual.as_ref()?, start.person.clone()?);
    if mutual.faces.is_empty() {
        return Some(div().pt_0p5().text_size(ui::TEXT_SM).text_color(palette::muted(cx)).child(mutual.label.clone()).into_any_element());
    }
    let faces = mutual.faces.iter().map(|(icon, name)| ui::server_tile(icon.as_deref(), name, ui::AVATAR_SM, cx));
    let label = ui::Button::new("dm-start-mutual").variant(ui::ButtonVariant::Link).child(mutual.label.clone()).on_click(move |_, _, cx| {
        this.update(cx, |this, cx| this.open_full_profile(person.clone(), FullTab::MutualServers, cx)).ok();
    });
    Some(ui::row().pt_0p5().gap_1p5().child(ui::row().flex_none().gap_1().children(faces)).child(label).into_any_element())
}

// Up to four buttons, by where you stand with them.
fn actions(start: &DmStart, this: WeakEntity<Waffle>, _cx: &App) -> Option<AnyElement> {
    use ui::ButtonVariant::{Default as Accent, Secondary};
    let channel = start.channel.clone();
    let act = |id: &'static str, variant: ui::ButtonVariant, label: &'static str, run: fn(&mut Waffle, User, &Channel, &mut Window, &mut Context<Waffle>)| {
        let (this, person, channel) = (this.clone(), start.person.clone().unwrap_or_default(), channel.clone());
        ui::Button::new(id).variant(variant).child(label).on_click(move |_, window, cx| {
            this.update(cx, |this, cx| run(this, person.clone(), &channel, window, cx)).ok();
        })
    };
    // Discord asks nothing here: the conversation is right under it.
    let block = || act("dm-start-block", Secondary, "Block", |this, user, _, _, cx| this.block(user, cx));
    let report = || act("dm-start-report", Secondary, "Report Spam", |this, _, channel, _, cx| this.report_spam(channel.id.clone(), cx)).danger().disabled(!start.reportable);
    let buttons = match start.next {
        Next::Group => vec![
            act("dm-start-invite", Accent, "Invite to Group DM", |this, _, channel, window, cx| this.open_group_picker(Some(channel.clone()), window, cx)),
            act("dm-start-edit", Secondary, "Edit Group", |this, _, channel, window, cx| this.open_edit_group(channel.id.clone(), window, cx)),
        ],
        Next::Friends => vec![act("dm-start-remove", Secondary, "Remove Friend", |this, user, _, _, cx| this.ask_remove_friend(&user, cx)), block()],
        Next::Befriend => vec![act("dm-start-add", Accent, "Add Friend", |this, user, _, _, cx| this.befriend(user, cx)), block(), report()],
        Next::Accept => vec![
            act("dm-start-accept", Accent, "Accept Request", |this, user, _, _, cx| this.befriend(user, cx)),
            act("dm-start-ignore", Secondary, "Ignore Request", |this, user, _, _, cx| this.drop_relation(&user.id, cx)),
            block(),
            report(),
        ],
        Next::Pending => vec![act("dm-start-pending", Secondary, "Friend Request Sent", |_, _, _, _, _| {}).disabled(true), block()],
        Next::Blocked => vec![act("dm-start-unblock", Secondary, "Unblock", |this, user, _, _, cx| this.drop_relation(&user.id, cx)), report()],
        Next::Bot => vec![act("dm-start-mute", Secondary, if start.muted { "Unmute" } else { "Mute" }, |this, _, channel, _, cx| this.toggle_dm_mute(channel, cx)), block()],
    };
    let linked = start.linked.clone().filter(|_| start.next != Next::Blocked).map(|(token, name)| {
        let this = this.clone();
        ui::Button::new("dm-start-deauthorize").variant(Secondary).child("Deauthorize").on_click(move |_, _, cx| {
            this.update(cx, |this, cx| this.ask_deauthorize(token.clone(), name.clone(), cx)).ok();
        })
    });
    Some(ui::row().pt_3().flex_wrap().gap_2().children(buttons).children(linked).into_any_element())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leads_only_a_dm_whose_start_is_loaded() {
        assert!(shows(ChannelKind::Dm, false));
        assert!(!shows(ChannelKind::Dm, true));
        assert!(!shows(ChannelKind::Text, false));
    }

    #[test]
    fn offers_the_next_step_by_relation() {
        assert_eq!(next_step(None, false), Next::Befriend);
        assert_eq!(next_step(None, true), Next::Bot);
        assert_eq!(next_step(Some(Relation::Incoming), false), Next::Accept);
        assert_eq!(next_step(Some(Relation::Outgoing), false), Next::Pending);
        assert_eq!(next_step(Some(Relation::Friend), false), Next::Friends);
        assert_eq!(next_step(Some(Relation::Blocked), false), Next::Blocked);
    }
}
