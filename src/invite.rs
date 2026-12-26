// Invite friends to a server, Discord's dialog: friends to send the link to, the link, and its settings.
// Waffle opens the settings in place under the link, where Discord swaps to a second page, and says when
// the server's invites are paused, which Discord's dialog doesn't.
use std::{collections::HashMap, time::Duration};

use gpui_kit::{
    AnyElement, App, Context, Entity, FocusHandle, FontWeight, KeyDownEvent, MouseButton, SharedString, Subscription, Window,
    component::{
        input::{InputEvent, InputState as SearchState},
    },
    div,
    prelude::*,
    px,
};
use crate::ui::Icon;
use crate::discord::Method;

use crate::{
    Waffle,
    discord::{ApiError, Channel, ChannelKind, Guild, Relation, Relationship, perm},
    relations::friend_name,
    icons::Glyph,
    layout::avatar_with_status,
    palette,
    profile::profile_key,
    ui::{self, Notice, RADIUS_LG, RADIUS_MD, Squircle as _},
};

const WIDTH: f32 = 480.;
// Friends on the left, the link and its settings on the right.
const WIDE: f32 = 820.;
// Rows listed at most, as Discord caps its suggestions.
const ROW_CAP: usize = 100;
// Four and a half rows; past that the list scrolls.
const LIST_HEIGHT: f32 = 360.;
const FACE: f32 = 32.;
// The link field's skeleton width while the link loads, and the room right of its Copy button.
const LINK_SKELETON: f32 = 180.;
const FIELD_END_PAD: f32 = 5.;
mod options;

const COPIED_FOR: Duration = Duration::from_secs(1);

// Discord's MAX_AGE_OPTIONS (seconds) and max-uses options, minus the experiment-only 14, 30 and 60 days.
const AGES: [(u32, &str); 7] = [(1800, "30 minutes"), (3600, "1 hour"), (21600, "6 hours"), (43200, "12 hours"), (86400, "1 day"), (604_800, "7 days"), (0, "Never")];
const USES: [(u32, &str); 7] = [(0, "No limit"), (1, "1 use"), (5, "5 uses"), (10, "10 uses"), (25, "25 uses"), (50, "50 uses"), (100, "100 uses")];

const FALLBACK_ERROR: &str = "Seems like something's gone wrong. Sorry about that.";
const TOO_MANY_INVITES: &str = "The maximum number of server invites have been generated. Admins can manage the list of invitations.";

pub(crate) struct Invite {
    // This opening of the dialog, which every answer is checked against.
    id: u64,
    pub(crate) guild_id: String,
    channel_id: String,
    // The link made for this dialog; None until the first one comes back.
    code: Option<String>,
    // The server's custom code, used while we may not create invites.
    vanity: Option<String>,
    // The scheduled event the link opens on.
    pub(crate) event: Option<String>,
    settings: LinkSettings,
    // The settings being edited under the link; nothing changes until Generate.
    draft: Option<LinkSettings>,
    // Roles the link gives; the live link's own are kept so Cancel can put them back.
    roles: Vec<String>,
    live_roles: Vec<String>,
    select: Option<Select>,
    creating: bool,
    error: Option<String>,
    // Keyed by row (`Row::key`): absent is Invite.
    sends: HashMap<String, Delivery>,
    // Bumped by each copy, so only the latest one's timer puts "Copy" back.
    copied: Option<u32>,
    copies: u32,
    search: Entity<SearchState>,
    friends_scroll: gpui_kit::ScrollHandle,
    focus: FocusHandle,
    _subscription: Subscription,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct LinkSettings {
    max_age: u32,
    max_uses: u32,
    temporary: bool,
    // Past join applications, on a server that has them.
    bypass: bool,
}

impl Default for LinkSettings {
    fn default() -> Self {
        Self { max_age: 604_800, max_uses: 0, temporary: false, bypass: false }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Select {
    Age,
    Uses,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Delivery {
    Sending,
    Sent,
}

// Where a row's invite goes: a DM or group DM we have, or a friend whose DM opens first.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Target {
    Channel(String),
    User(String),
}

#[derive(Clone, Debug)]
struct Row {
    key: String,
    target: Target,
    name: String,
    // A person's id (for their avatar, status and username); None for a group DM.
    user_id: Option<String>,
    avatar: String,
    // A group DM's channel, for its faces and member count.
    group: Option<Channel>,
}

impl Waffle {
    pub(crate) fn open_invite_dialog(&mut self, guild_id: String, channel_id: String, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        let me = self.my_id().to_owned();
        let Some(guild) = self.guilds.iter().find(|g| g.id == guild_id) else { return };
        let Some(channel) = target_channel(guild, &channel_id, &me) else { return self.invite_permission_required(cx) };
        let can_create = guild.channel_permissions(&me, channel) & perm::CREATE_INSTANT_INVITE != 0;
        let vanity = guild.vanity_url_code.clone().filter(|_| !can_create);
        if !can_create && vanity.is_none() {
            return self.invite_permission_required(cx);
        }
        let channel_id = channel.id.clone();
        let search = cx.new(|cx| SearchState::new(window, cx).placeholder("Search for friends"));
        let subscription = cx.subscribe_in(&search, window, |this, _, _: &InputEvent, _, cx| this.redraw_overlays(cx));
        let focus = cx.focus_handle();
        match self.invite_rows("").is_empty() {
            true => window.focus(&focus, cx),
            false => search.update(cx, |state, cx| state.focus(window, cx)),
        }
        self.invite = Some(Invite {
            id: crate::server_settings::session::next_id(),
            guild_id,
            channel_id,
            code: None,
            vanity,
            event: None,
            settings: LinkSettings::default(),
            draft: None,
            roles: Vec::new(),
            live_roles: Vec::new(),
            select: None,
            creating: false,
            error: None,
            sends: HashMap::new(),
            copied: None,
            copies: 0,
            search,
            friends_scroll: gpui_kit::ScrollHandle::new(),
            focus,
            _subscription: subscription,
        });
        if can_create {
            self.create_invite(LinkSettings::default(), cx);
        }
        self.redraw_overlays(cx);
    }

    // Discord's answer for someone who may not invite and has no custom link to hand out.
    fn invite_permission_required(&mut self, cx: &mut Context<Self>) {
        self.confirm("Invite permission required", "To add a friend to this server, ask someone with invite permissions for help.", "Got It", |_, _, _| {}, cx);
        if let Some(dialog) = &mut self.dialog {
            dialog.danger = false;
        }
    }

    fn close_invite_dialog(&mut self, cx: &mut Context<Self>) {
        self.invite = None;
        self.redraw_overlays(cx);
    }

    // Discord sends `validate` (the last code for the channel) on open so the server can hand it back; we
    // keep no codes between dialogs, so each open makes a fresh link.
    fn create_invite(&mut self, settings: LinkSettings, cx: &mut Context<Self>) {
        let Some(invite) = self.invite.as_mut() else { return };
        if invite.vanity.is_some() && settings == LinkSettings::NEVER && invite.roles.is_empty() {
            (invite.code, invite.settings, invite.draft, invite.error) = (None, settings, None, None);
            return self.redraw_overlays(cx);
        }
        let Some(client) = self.client.clone() else { return };
        (invite.creating, invite.error) = (true, None);
        let (id, channel_id) = (invite.id, invite.channel_id.clone());
        let roles = invite.roles.clone();
        let body = options::body(settings, &roles);
        cx.spawn(async move |this, cx| {
            let result = client.thread_call(Method::POST, format!("/channels/{channel_id}/invites"), Some(body)).await;
            this.update(cx, |this, cx| {
                let Some(invite) = this.invite.as_mut().filter(|i| i.id == id) else { return };
                invite.creating = false;
                match result.map(|v| v["code"].as_str().map(str::to_owned)) {
                    Ok(Some(code)) => (invite.code, invite.vanity, invite.settings, invite.draft, invite.live_roles) = (Some(code), None, settings, None, roles),
                    Ok(None) => invite.error = Some(FALLBACK_ERROR.into()),
                    Err(error) => invite.error = Some(invite_error(&error)),
                }
                this.redraw_overlays(cx);
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): ends itself once its request or timer resolves, and holds only a weak handle
        self.redraw_overlays(cx);
    }

    // Opens the friend's DM first when there isn't one, then posts the link as a plain message.
    fn send_invite(&mut self, row: Row, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        let Some(invite) = self.invite.as_mut() else { return };
        let Some(url) = invite.url() else { return };
        invite.sends.insert(row.key.clone(), Delivery::Sending);
        let id = invite.id;
        let known = match &row.target {
            Target::Channel(id) => Some(id.clone()),
            Target::User(user) => self.dms.iter().find(|d| d.recipient.as_ref().is_some_and(|r| &r.id == user)).map(|d| d.id.clone()),
        };
        cx.spawn(async move |this, cx| {
            let result = async {
                let (dm, opened) = match (known, &row.target) {
                    (Some(id), _) => (id, None),
                    (None, Target::User(user)) => {
                        let dm = client.open_dm(user).await?;
                        (dm.id.clone(), Some(dm))
                    }
                    (None, Target::Channel(id)) => (id.clone(), None),
                };
                client.send_message(&dm, &url, &crate::nonce(), None, false, Default::default()).await?;
                Ok::<_, String>(opened)
            }
            .await;
            this.update(cx, |this, cx| {
                if let Ok(Some(dm)) = &result
                    && !this.dms.iter().any(|d| d.id == dm.id)
                {
                    this.dms.insert(0, dm.clone());
                }
                let failed = result.is_err();
                if let Some(invite) = this.invite.as_mut().filter(|i| i.id == id) {
                    match failed {
                        false => invite.sends.insert(row.key.clone(), Delivery::Sent),
                        true => invite.sends.remove(&row.key),
                    };
                }
                if let Err(error) = result {
                    this.show_failure(format!("Couldn't invite {}: {error}", row.name), cx);
                }
                this.redraw_overlays(cx);
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): ends itself once its request or timer resolves, and holds only a weak handle
        self.redraw_overlays(cx);
    }

    fn copy_invite(&mut self, cx: &mut Context<Self>) {
        let Some(invite) = self.invite.as_mut() else { return };
        let Some(url) = invite.url() else { return };
        invite.copies += 1;
        let copy = invite.copies;
        invite.copied = Some(copy);
        self.copy_text(url, cx);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(COPIED_FOR).await;
            this.update(cx, |this, cx| {
                if let Some(invite) = this.invite.as_mut().filter(|i| i.copied == Some(copy)) {
                    invite.copied = None;
                    this.redraw_overlays(cx);
                }
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): ends itself once its request or timer resolves, and holds only a weak handle
        self.redraw_overlays(cx);
    }

    fn edit_invite_dialog(&mut self, edit: impl FnOnce(&mut Invite), cx: &mut Context<Self>) {
        if let Some(invite) = self.invite.as_mut() {
            edit(invite);
        }
        self.redraw_overlays(cx);
    }

    // DMs with messages (newest first), then group DMs, then the remaining friends; bots and blocked people left out.
    fn invite_rows(&self, query: &str) -> Vec<Row> {
        let mut rows = invite_rows(&self.dms, &self.relationships);
        let query = query.trim().to_lowercase();
        if !query.is_empty() {
            rows.retain(|r| r.name.to_lowercase().contains(&query) || self.username(r).is_some_and(|u| u.to_lowercase().contains(&query)));
        }
        rows.truncate(ROW_CAP);
        rows
    }

    // A person's handle, once their profile has been read; `User` keeps only the display name.
    fn username(&self, row: &Row) -> Option<String> {
        let id = row.user_id.as_deref()?;
        self.profiles.peek(&profile_key(id, None)).map(|p| p.username).filter(|u| !u.is_empty())
    }

    pub(crate) fn render_invite(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let invite = self.invite.as_ref()?;
        let guild = self.guilds.iter().find(|g| g.id == invite.guild_id)?;
        let channel = guild.channel(&invite.channel_id)?;
        let paused = guild.has_feature("INVITES_DISABLED") || self.incidents(&guild.id).invites_paused(chrono::Utc::now());
        let friends = self.friends_section(invite, paused, cx);
        // The wide layout has room for the link's settings, so they show without Edit invite link.
        let always = friends.is_some() && invite.url().is_some();
        let draft = invite.draft.or(always.then_some(invite.settings));
        let roles = draft.and_then(|_| self.invite_roles_field(invite, cx));
        let temporary = !options::by_application(guild);
        let bypass = self.invite_bypass_row(invite, window, cx).filter(|_| !paused);
        let link = ui::col().gap_5().child(link_section(invite, paused, !always, cx)).children(bypass).children(draft.map(|draft| settings_panel(invite, draft, always, roles, temporary, window, cx)));
        let (columns, width) = match friends {
            Some(friends) => (ui::row().items_start().gap_8().child(div().flex_1().min_w_0().child(friends)).child(link.flex_1().min_w_0()), WIDE),
            None => (link, WIDTH),
        };
        let body = ui::DialogContent::new()
            .gap_5()
            .track_focus(&invite.focus)
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, _, cx| {
                if e.keystroke.key == "escape" {
                    this.close_invite_dialog(cx);
                }
            }))
            .child(invite_head(guild, channel, invite.event.is_some(), cx))
            .when(channel.private, |d| d.child(private_warning(cx)))
            .when(paused, |d| d.child(ui::Alert::new(Notice::Accent, Glyph::Pause, "Invites are paused for this server.", "Nobody can join with a link until they're resumed in Server settings.", cx)))
            .child(columns);
        let backdrop = div().id("invite-backdrop").absolute().inset_0().occlude().on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| this.close_invite_dialog(cx)));
        Some(ui::Dialog::modal(backdrop, ui::Dialog::new("invite", width, body, window, cx), cx))
    }

    // The search and the rows; nothing at all when there's nobody to invite.
    fn friends_section(&self, invite: &Invite, paused: bool, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.invite_rows("").is_empty() {
            return None;
        }
        let query = invite.search.read(cx).value().to_string();
        let rows = self.invite_rows(&query);
        let can_send = !paused && invite.url().is_some();
        let list: AnyElement = match rows.is_empty() {
            true => div().py_4().text_center().text_color(palette::muted(cx)).child("No results found").into_any_element(),
            false => {
                let items: Vec<AnyElement> = rows.into_iter().map(|row| self.invite_friend_row(row, invite, can_send, cx)).collect();
                let list = ui::col().id("invite-friends").gap_0p5().max_h(px(LIST_HEIGHT)).children(items);
                ui::ScrollArea::faded(list, &invite.friends_scroll, palette::surface(palette::Level::Raised, cx)).into_any_element()
            }
        };
        Some(ui::col().gap_2().child(ui::InputGroup::search("invite-search", &invite.search, cx)).child(list).into_any_element())
    }

    fn invite_friend_row(&self, row: Row, invite: &Invite, can_send: bool, cx: &mut Context<Self>) -> AnyElement {
        let surface = palette::surface(palette::Level::Raised, cx);
        let face = match &row.group {
            Some(group) => ui::dm_face(&group.face(), FACE, surface),
            None => avatar_with_status(&row.avatar, FACE, row.user_id.as_ref().and_then(|id| self.presences.read(cx).get(id)).map(|p| p.mark()), surface),
        };
        let detail = match &row.group {
            Some(group) => Some(members(group.recipients.len() + 1)),
            None => self.username(&row).map(|u| crate::streamer_mode::username(&u).into_owned()),
        };
        let text = ui::col().min_h_0()
            .flex_1()
            .child(ui::truncating(format!("invite-name-{}", row.key), row.name.clone()).font_weight(FontWeight::MEDIUM).text_color(palette::strong(cx)))
            .children(detail.map(|d| ui::line(d).text_size(ui::TEXT_XS).text_color(palette::muted(cx))));
        let send = invite.sends.get(&row.key).copied();
        let bell = self.invite_bell(&row, invite, cx);
        let button = invite_button(row, send, can_send, cx);
        ui::row()
            .gap_3()
            .px_2()
            .py_1p5()
            .squircle(RADIUS_MD)
            .child(face)
            .child(text)
            .children(bell)
            .child(button)
            .into_any_element()
    }

    // Rings them into the voice channel the invite is for, while we're in it.
    fn invite_bell(&self, row: &Row, invite: &Invite, cx: &mut Context<Self>) -> Option<ui::Button> {
        let id = row.user_id.clone()?;
        let channel = self.call.as_ref().filter(|c| c.connected && c.channel.id == invite.channel_id)?.channel.id.clone();
        if self.participants().iter().any(|p| p.user_id == id) {
            return None;
        }
        let ringing = self.dm_calls.get(&channel).is_some_and(|rung| rung.contains(&id));
        let friend = self.relationships.iter().any(|r| r.user.id == id && r.kind == Relation::Friend);
        let busy = self.presences.read(cx).get(&id).is_some_and(|p| p.status == crate::discord::Status::Dnd);
        let (tip, able) = match (ringing, friend, busy) {
            (true, _, _) => ("Stop Ringing", true),
            (_, false, _) => ("You can only ring Friends", false),
            (_, _, true) => ("Do Not Disturb", false),
            _ => ("Ring to Voice", true),
        };
        let bell = ui::Button::new(SharedString::from(format!("invite-ring-{id}"))).variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::IconSm).icon(Glyph::BellRinging).toggled(ringing).disabled(!able).tooltip_text(tip);
        Some(bell.when(able, |b| b.on_click(cx.listener(move |this, _, _, cx| this.ring_person(channel.clone(), id.clone(), !ringing, cx)))))
    }
}

impl Invite {
    fn url(&self) -> Option<String> {
        self.code.as_deref().or(self.vanity.as_deref()).map(|code| format!("https://discord.gg/{code}{}", self.event.as_ref().map(|e| format!("?event={e}")).unwrap_or_default()))
    }
}

impl LinkSettings {
    const NEVER: Self = Self { max_age: 0, max_uses: 0, temporary: false, bypass: false };
}

// The channel recipients land in: the one asked for (a thread's parent) if we can see it, else the
// first we may invite from.
fn target_channel<'a>(guild: &'a Guild, channel_id: &str, me: &str) -> Option<&'a Channel> {
    let asked = guild.channel(channel_id).map(|c| match (&c.thread, &c.parent_id) {
        (Some(_), Some(parent)) => guild.channel(parent).unwrap_or(c),
        _ => c,
    });
    asked.filter(|c| c.kind != ChannelKind::Category && guild.can_view(me, c)).or_else(|| guild.invite_channel(me))
}

fn invite_rows(dms: &[Channel], relationships: &[Relationship]) -> Vec<Row> {
    let blocked = |id: &str| relationships.iter().any(|r| r.user.id == id && r.kind == Relation::Blocked);
    let newest = |c: &Channel| std::cmp::Reverse(c.last_message_id.as_deref().and_then(|id| id.parse::<u64>().ok()).unwrap_or(0));
    let mut people: Vec<&Channel> = dms.iter().filter(|c| c.last_message_id.is_some() && c.recipient.as_ref().is_some_and(|u| !u.bot && !blocked(&u.id))).collect();
    people.sort_by_key(|c| newest(c));
    let mut groups: Vec<&Channel> = dms.iter().filter(|c| c.kind == ChannelKind::Dm && c.recipient.is_none() && !c.recipients.is_empty()).collect();
    groups.sort_by_key(|c| newest(c));
    let mut rows: Vec<Row> = people
        .into_iter()
        .filter_map(|c| {
            let user = c.recipient.as_ref()?;
            Some(Row { key: user.id.clone(), target: Target::Channel(c.id.clone()), name: friend_name(relationships, user).to_owned(), user_id: Some(user.id.clone()), avatar: user.avatar.clone(), group: None })
        })
        .chain(groups.into_iter().map(|c| Row { key: c.id.clone(), target: Target::Channel(c.id.clone()), name: c.name.clone(), user_id: None, avatar: String::new(), group: Some(c.clone()) }))
        .collect();
    let friends: Vec<Row> = relationships
        .iter()
        .filter(|r| r.kind == Relation::Friend && !r.user.bot && !rows.iter().any(|row| row.key == r.user.id))
        .map(|r| Row { key: r.user.id.clone(), target: Target::User(r.user.id.clone()), name: friend_name(relationships, &r.user).to_owned(), user_id: Some(r.user.id.clone()), avatar: r.user.avatar.clone(), group: None })
        .collect();
    rows.extend(friends);
    rows
}

// "Invite friends to Night Owls", then the channel they'll land in with its glyph.
fn invite_head(guild: &Guild, channel: &Channel, event: bool, cx: &mut Context<Waffle>) -> AnyElement {
    let (strong, muted) = (palette::strong(cx), palette::muted(cx));
    let land = ui::row()
        .gap_1()
        .text_size(ui::TEXT_SM)
        .text_color(muted)
        .child(crate::sidebar::channel_glyph(channel).size_4())
        .child(div().flex_none().child("Recipients will land in"))
        .child(ui::line(channel.name.clone()).font_weight(FontWeight::SEMIBOLD).text_color(strong));
    ui::row()
        .items_start()
        .gap_3()
        .child(
            ui::col().min_h_0()
                .flex_1()
                .gap_1()
                .child(div().text_size(ui::TEXT_LG).line_height(ui::LINE_LG).font_weight(FontWeight::SEMIBOLD).text_color(strong).child(if event { "Invite friends to event".into() } else { format!("Invite friends to {}", guild.name) }))
                .child(land),
        )
        .child(ui::Button::close("invite-close").on_click(cx.listener(|this, _, _, cx| this.close_invite_dialog(cx))))
        .into_any_element()
}

fn private_warning(cx: &App) -> AnyElement {
    ui::row()
        .items_start()
        .gap_2()
        .text_size(ui::TEXT_SM)
        .text_color(palette::text(cx))
        .child(div().flex_none().pt_px().text_color(palette::warning_ink(cx)).child(Icon::new(Glyph::WarningCircle).size(ui::ICON_LG)))
        .child(div().flex_1().min_w_0().child("This channel is private, only select members and roles can view this channel."))
        .into_any_element()
}

// Invite, a wave while it sends, then Sent with a check; a failed send comes back as Invite.
fn invite_button(row: Row, send: Option<Delivery>, can_send: bool, cx: &mut Context<Waffle>) -> AnyElement {
    let button = ui::Button::new(SharedString::from(format!("invite-send-{}", row.key))).variant(ui::ButtonVariant::Secondary);
    match send {
        Some(Delivery::Sent) => button.disabled(true).child(Icon::new(Glyph::Checkmark).size(ui::ICON_MD)).child("Sent").into_any_element(),
        Some(Delivery::Sending) => button.loading(Some("Invite")).into_any_element(),
        None if !can_send => button.disabled(true).child("Invite").into_any_element(),
        None => button.child("Invite").on_click(cx.listener(move |this, _, _, cx| this.send_invite(row.clone(), cx))).into_any_element(),
    }
}

// The link to copy, the line saying how long it lasts with Edit invite link, and what went wrong.
fn link_section(invite: &Invite, paused: bool, editable: bool, cx: &mut Context<Waffle>) -> AnyElement {
    let url = invite.url();
    let (strong, faint) = (palette::strong(cx), palette::faint(cx));
    let value: AnyElement = match &url {
        Some(url) => ui::line(if crate::streamer_mode::hides(crate::streamer_mode::Hide::Invites) { crate::streamer_mode::INVITES_HIDDEN.to_owned() } else { url.clone() }).flex_1().text_color(if paused { faint } else { strong }).into_any_element(),
        None if invite.error.is_some() => ui::line("No link yet").flex_1().text_color(faint).into_any_element(),
        None => div().flex_1().min_w_0().child(ui::Skeleton::new("invite-link-loading").radius(ui::RADIUS_XS).h_3p5().w(px(LINK_SKELETON))).into_any_element(),
    };
    let copy_off = paused || url.is_none();
    let copy = ui::Button::new("invite-copy")
        .disabled(copy_off)
        .child(if invite.copied.is_some() { "Copied" } else { "Copy" })
        .when(!copy_off, |b| b.on_click(cx.listener(|this, _, _, cx| this.copy_invite(cx))));
    let copy = match url.is_none() && invite.error.is_some() {
        true => ui::Button::retry("invite-retry").loading(invite.creating.then_some("Trying")).on_click(cx.listener(|this, _, _, cx| {
            if let Some(settings) = this.invite.as_ref().filter(|i| !i.creating).map(|i| i.draft.unwrap_or(i.settings)) {
                this.create_invite(settings, cx);
            }
        })),
        false => copy,
    };
    let field = ui::Input::frame(cx).pr(px(FIELD_END_PAD)).text_size(ui::TEXT_SM).when(paused, |d| d.bg(palette::selected(cx))).child(value).child(copy);
    let line = match (&invite.code, &invite.vanity) {
        (None, Some(_)) => "Using this server's custom invite link.".to_owned(),
        _ => expiry_line(invite.settings.max_age, invite.settings.max_uses),
    };
    let edit = div()
        .id("invite-edit")
        .flex_none()
        .cursor_pointer()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(palette::accent_ink(cx))
        .hover(|s| s.underline())
        .child("Edit invite link")
        .on_click(cx.listener(|this, _, _, cx| this.edit_invite_dialog(|i| (i.draft, i.select) = (Some(i.settings), None), cx)));
    let hint = ui::row().items_stretch().flex_wrap().gap_x_1().text_size(ui::TEXT_DETAIL).line_height(ui::LINE_DETAIL).text_color(palette::muted(cx)).child(line).when(url.is_some() && editable, |d| d.child(edit));
    ui::col()
        .gap_2()
        .child(div().text_size(ui::TEXT_SM).font_weight(FontWeight::SEMIBOLD).text_color(strong).child("Or, send a server invite link to a friend"))
        .child(field)
        .when(invite.draft.is_none() || !editable, |d| d.child(hint))
        .children(invite.error.clone().map(|e| ui::FieldError::new(e, cx)))
        .into_any_element()
}

// The link's settings under it: a draft until Generate a new link. Opened by Edit invite link, or `always`
// shown in the wide layout, where Cancel appears only once the draft differs from the live link.
fn settings_panel(invite: &Invite, draft: LinkSettings, always: bool, roles: Option<AnyElement>, offers_temporary: bool, window: &mut Window, cx: &mut Context<Waffle>) -> AnyElement {
    let cancellable = !always || draft != invite.settings || invite.roles != invite.live_roles;
    let with_roles = !invite.roles.is_empty();
    let age = settings_select(Select::Age, &AGES, draft.max_age, invite.select, cx);
    let uses = settings_select(Select::Uses, &USES, draft.max_uses, invite.select, cx);
    let temporary = ui::toggle_row(
        "invite-temporary",
        "Grant temporary membership",
        Some("Temporary members are automatically kicked when they disconnect unless a role has been assigned.".into()),
        draft.temporary && !with_roles,
        window,
        cx,
    )
    .on_click(cx.listener(move |this, _, _, cx| {
        this.edit_invite_dialog(
            move |i| {
                let d = i.draft.get_or_insert(i.settings);
                d.temporary = !d.temporary && !with_roles;
            },
            cx,
        )
    }));
    let actions = ui::row().items_stretch()
        .justify_end()
        .gap_2()
        .when(cancellable, |d| d.child(ui::Button::new("invite-settings-cancel").variant(ui::ButtonVariant::Secondary).child("Cancel").on_click(cx.listener(|this, _, _, cx| this.edit_invite_dialog(|i| (i.draft, i.select, i.roles) = (None, None, i.live_roles.clone()), cx)))))
        .child(
            ui::Button::new("invite-generate")
                .loading(invite.creating.then_some("Generating"))
                .child("Generate a new link")
                .on_click(cx.listener(move |this, _, _, cx| {
                    if this.invite.as_ref().is_some_and(|i| !i.creating) {
                        this.create_invite(draft, cx);
                    }
                })),
        );
    ui::col()
        .gap_4()
        .p_4()
        .squircle(RADIUS_LG)
        .bg(palette::hover(cx))
        .child(ui::row().items_stretch().gap_3().child(div().flex_1().min_w_0().child(ui::Field::new("Expire after", cx).child(age))).child(div().flex_1().min_w_0().child(ui::Field::new("Max number of uses", cx).child(uses))))
        .children(roles)
        // lint-allow(raw-margin): pulls the toggle row's hover fill out to the card's edge, past the card's padding
        .children(offers_temporary.then(|| temporary.when(with_roles, |d| d.opacity(crate::admin_dialog::RESTING)).mx_neg_3()))
        .child(actions)
        .into_any_element()
}

// One of the two dropdowns: its trigger, and its list rising from it while open.
fn settings_select(select: Select, options: &[(u32, &str)], chosen: u32, open: Option<Select>, cx: &mut Context<Waffle>) -> AnyElement {
    let open = open == Some(select);
    let label = options.iter().find(|(v, _)| *v == chosen).map_or("", |(_, l)| l);
    let trigger = ui::Select::new(SharedString::from(format!("invite-select-{select:?}")), None, label.to_owned(), open, cx)
        .on_click(cx.listener(move |this, _, _, cx| this.edit_invite_dialog(|i| i.select = if i.select == Some(select) { None } else { Some(select) }, cx)));
    let list = open.then(|| {
        let options: Vec<(String, String)> = options.iter().map(|(v, l)| (v.to_string(), (*l).to_owned())).collect();
        let (pick, close) = (cx.entity(), cx.entity());
        let dismiss = move |_: &mut Window, cx: &mut App| close.update(cx, |this, cx| this.edit_invite_dialog(|i| i.select = None, cx));
        let on_choose = move |value: String, _: &mut Window, cx: &mut App| {
            let value = value.parse().unwrap_or(0);
            pick.update(cx, |this, cx| {
                this.edit_invite_dialog(
                    |i| {
                        let d = i.draft.get_or_insert(i.settings);
                        match select {
                            Select::Age => d.max_age = value,
                            Select::Uses => d.max_uses = value,
                        }
                        i.select = None;
                    },
                    cx,
                )
            })
        };
        ui::Select::options(SharedString::from(format!("invite-options-{select:?}")), &options, &chosen.to_string(), 40., on_choose, dismiss, cx)
    });
    div().relative().w_full().child(trigger).children(list).into_any_element()
}

fn members(count: usize) -> String {
    count_of(count as u32, "member", "members")
}

fn count_of(n: u32, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

// Discord's expiry line under the link (module 735547 `Be(maxAge, maxUses)`).
fn expiry_line(max_age: u32, max_uses: u32) -> String {
    let uses = count_of(max_uses, "use", "uses");
    if max_age == 0 {
        return match max_uses {
            0 => "Your invite link will never expire.".into(),
            _ => format!("Your invite link expires after {uses}."),
        };
    }
    let span = match max_age {
        a if a < 3600 => count_of(a / 60, "minute", "minutes"),
        a if a < 86400 => count_of(a / 3600, "hour", "hours"),
        a => count_of(a / 86400, "day", "days"),
    };
    match max_uses {
        0 => format!("Your invite link expires in {span}."),
        _ => format!("Your invite link expires in {span}, or after {uses}."),
    }
}

// Discord's words for a server that has all the invites it may, else its own message.
fn invite_error(error: &ApiError) -> String {
    const TOO_MANY: u64 = 30016;
    match error.code {
        Some(TOO_MANY) => TOO_MANY_INVITES.into(),
        _ if error.text.trim().is_empty() => FALLBACK_ERROR.into(),
        _ => error.text.clone(),
    }
}

pub(crate) fn demo(waffle: &mut Waffle, scene: &str, window: &mut Window, cx: &mut Context<Waffle>) {
    demo_friends(waffle);
    if let Some(guild) = waffle.guilds.iter_mut().find(|g| g.id == "1") {
        match scene {
            "invite-vanity" => {
                (guild.owner_id, guild.vanity_url_code) = (Some("0".into()), Some("nightowls".into()));
                let everyone = guild.id.clone();
                guild.roles.iter_mut().filter(|r| r.id == everyone).for_each(|r| r.permissions = crate::discord::VIEW_CHANNEL);
            }
            "invite-paused" => guild.features.push("INVITES_DISABLED".into()),
            "invite-roles" => guild.features.extend(["MEMBER_VERIFICATION_MANUAL_APPROVAL".into(), "MEMBER_VERIFICATION_GATE_ENABLED".into()]),
            _ => {}
        }
    }
    waffle.open_invite_dialog("1".into(), "general".into(), window, cx);
    let keys: Vec<String> = waffle.invite_rows("").into_iter().take(2).map(|r| r.key).collect();
    let Some(invite) = waffle.invite.as_mut() else { return };
    if invite.vanity.is_none() {
        invite.code = Some("hTKzmak".into());
    }
    match scene {
        "invite-sent" => invite.sends.extend(keys.into_iter().map(|k| (k, Delivery::Sent))),
        // In that voice channel already: a bell on each friend rings them into it.
        #[cfg(debug_assertions)]
        "ring-friends" => {
            invite.channel_id = "lounge".into();
            crate::demo::invite_from_call(waffle);
        }
        "invite-settings" | "invite-roles" => invite.draft = Some(LinkSettings { max_age: 86400, max_uses: 5, ..invite.settings }),
        _ => {}
    }
}

// The fixtures hold one DM and two friends: add DMs with history, a group, a few more friends (one
// with a very long name) and their usernames.
fn demo_friends(waffle: &mut Waffle) {
    use crate::discord::{Profile, User, avatar_url};
    let person = |id: &str, name: &str| User { id: id.into(), name: name.into(), avatar: avatar_url(id, None), ..Default::default() };
    let dm = |id: &str, user: User, last: &str| Channel {
        id: id.into(),
        name: user.name.clone(),
        kind: ChannelKind::Dm,
        parent_id: None,
        position: 0,
        topic: None,
        last_message_id: Some(last.into()),
        private: false,
        recipient: Some(user.clone()),
        recipients: vec![user],
        icon: None,
        thread: None,
        raw_type: 1,
        overwrites: Vec::new(),
        props: Default::default(),
    };
    let friends = [
        ("29360128", "Juniper Vale"),
        ("33554432", "Bartholomew Featherstonehaugh-Montgomery the Third of Lower Wensleydale"),
        ("37748736", "pixel"),
        ("41943040", "Rosa"),
        ("46137344", "Tsubasa"),
        ("50331648", "Ines"),
        ("54525952", "Mochi"),
        ("58720256", "Odette"),
        ("62914560", "Kofi"),
        ("67108864", "Lark"),
    ];
    for (id, name) in friends {
        waffle.relationships.push(Relationship { user: person(id, name), kind: Relation::Friend, since: None, ..Default::default() });
    }
    if let Some(wren) = waffle.dms.iter_mut().find(|d| d.id == "dm") {
        wren.last_message_id = Some("950".into());
    }
    waffle.dms.push(dm("dm-rosa", person("41943040", "Rosa"), "990"));
    let mut group = dm("group", person("37748736", "pixel"), "980");
    (group.name, group.recipient, group.raw_type) = ("weekend raid".into(), None, 3);
    group.recipients.push(person("29360128", "Juniper Vale"));
    waffle.dms.push(group);
    let usernames = [("8388608", "wren"), ("12582912", "mosslantern"), ("29360128", "juniper.vale"), ("33554432", "bart"), ("37748736", "pixel_"), ("41943040", "rosa.m")];
    for (id, username) in usernames {
        waffle.profiles.seed(&profile_key(id, None), Profile { username: username.into(), ..Default::default() });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expiry_line_reads_like_discord() {
        assert_eq!(expiry_line(1800, 0), "Your invite link expires in 30 minutes.");
        assert_eq!(expiry_line(3600, 0), "Your invite link expires in 1 hour.");
        assert_eq!(expiry_line(21600, 1), "Your invite link expires in 6 hours, or after 1 use.");
        assert_eq!(expiry_line(86400, 5), "Your invite link expires in 1 day, or after 5 uses.");
        assert_eq!(expiry_line(604_800, 0), "Your invite link expires in 7 days.");
        assert_eq!(expiry_line(0, 0), "Your invite link will never expire.");
        assert_eq!(expiry_line(0, 1), "Your invite link expires after 1 use.");
        assert_eq!(expiry_line(0, 100), "Your invite link expires after 100 uses.");
    }

    #[test]
    fn too_many_invites_reads_as_discord_words_it() {
        let refused = |code, text: &str| invite_error(&ApiError { status: 400, code, text: text.into() });
        assert_eq!(refused(Some(30016), "in any language"), TOO_MANY_INVITES);
        assert_eq!(refused(Some(50013), "Missing Permissions"), "Missing Permissions");
        assert_eq!(refused(None, ""), FALLBACK_ERROR);
    }

    #[test]
    fn rows_put_recent_dms_then_groups_then_friends() {
        use crate::discord::User;
        let user = |id: &str| User { id: id.into(), name: id.into(), ..Default::default() };
        let dm = |id: &str, who: Option<&str>, last: Option<&str>| Channel {
            id: id.into(),
            name: id.into(),
            kind: ChannelKind::Dm,
            parent_id: None,
            position: 0,
            topic: None,
            last_message_id: last.map(Into::into),
            private: false,
            recipient: who.map(user),
            recipients: vec![user("x")],
            icon: None,
            thread: None,
            raw_type: 1,
            overwrites: Vec::new(),
            props: Default::default(),
        };
        let dms = [dm("d-old", Some("a"), Some("5")), dm("d-new", Some("b"), Some("9")), dm("d-quiet", Some("c"), None), dm("g", None, Some("1"))];
        let rel = |id: &str, kind| Relationship { user: user(id), kind, since: None, ..Default::default() };
        let relationships = [rel("a", Relation::Friend), rel("c", Relation::Friend), rel("d", Relation::Friend), rel("e", Relation::Blocked)];
        let keys: Vec<String> = invite_rows(&dms, &relationships).into_iter().map(|r| r.key).collect();
        assert_eq!(keys, ["b", "a", "g", "c", "d"]);
    }
}
