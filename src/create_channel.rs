// Create Channel, Discord's dialog: the type, the name with the type's glyph in front, and Private channel,
// which hides it from @everyone. A private channel, or a Stage, then asks for its members and roles (its
// moderators) in a second step, as Discord does. Opened from a category's + (in that category) or the server menu (uncategorised). Copy, gating, normalization and overwrites follow
// docs/discord-create-channel-re.md.
use std::{cmp::Reverse, collections::HashSet};

use gpui_kit::{
    AnyElement, AppContext as _, Context, Entity, FontWeight, InteractiveElement, IntoElement, KeyDownEvent, MouseButton, ParentElement, SharedString, StatefulInteractiveElement, Styled, Subscription, Window,
    component::{
        ActiveTheme as _, 
        input::{Input, InputEvent, InputState as SearchState},
    },
    div,
    prelude::FluentBuilder as _,
    px,
};
use crate::ui::Icon;
use serde_json::{Value, json};

use crate::{
    Waffle,
    discord::{Guild, ListItem, User, VIEW_CHANNEL, perm},
    icons::Glyph,
    palette,
    ui::{self, Check, Squircle as _},
};

mod duplicate;
mod submit;

// Discord's API channel types.
pub(crate) const TEXT: u64 = 0;
const VOICE: u64 = 2;
const ANNOUNCEMENT: u64 = 5;
const STAGE: u64 = 13;
const FORUM: u64 = 15;
const MEDIA: u64 = 16;
pub(crate) const CATEGORY: u64 = 4;

// In Discord's order; `offered_types` drops the ones the server doesn't allow.
const TYPES: [(u64, &str, &str); 6] = [
    (TEXT, "Text", "Send messages, images, GIFs, emoji, opinions, and puns"),
    (VOICE, "Voice", "Hang out together with voice, video, and screen share"),
    (FORUM, "Forum", "Create a space for organized discussions"),
    (MEDIA, "Media", "Share videos, photos, and files with your members."),
    (ANNOUNCEMENT, "Announcement", "Important updates for people in and out of the server"),
    (STAGE, "Stage", "Host events, panels, and Q&As for an audience"),
];

// Discord's `maxLength`. Not verified: it counts UTF-16 units; this counts chars.
const NAME_MAX: usize = 100;
const STAGE_MODERATOR: u64 = perm::MANAGE_CHANNELS | perm::MUTE_MEMBERS | perm::MOVE_MEMBERS;
// GAP: rows past this many members aren't listed; searching narrows to the rest.
const MEMBER_CAP: usize = 100;
const ACCESS_LIST_HEIGHT: f32 = 320.;
// The leading of the small notes under a section.
const NOTE_LEADING: f32 = 17.;
// A picked member's or role's pill height.
const PILL_HEIGHT: f32 = 26.;

pub(crate) struct CreateChannel {
    guild_id: String,
    parent: Option<String>,
    category: Option<String>,
    kind: u64,
    private: bool,
    picked: Vec<Pick>,
    // On the second step: who may see it, or Stage's moderators.
    choosing_access: bool,
    // This opening of the dialog, which its answer is checked against.
    session: u64,
    busy: bool,
    error: Option<SharedString>,
    search: Entity<SearchState>,
    _subscriptions: [Subscription; 2],
}

// Overwrite target types on the wire.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    Role = 0,
    Member = 1,
}

#[derive(Clone, Debug, PartialEq)]
struct Pick {
    id: String,
    target: Target,
    name: String,
}

// A row in the access picker.
struct Candidate {
    pick: Pick,
    mark: Mark,
    detail: SharedString,
}

enum Mark {
    Role(u32),
    Avatar(String),
}

// Who is creating the channel, for whether they need an overwrite of their own to see it.
struct Creator<'a> {
    id: &'a str,
    roles: &'a [String],
    // Owner or Administrator: sees every channel anyway.
    elevated: bool,
}

impl Waffle {
    pub(crate) fn open_create_channel(&mut self, guild_id: String, kind: u64, parent: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(guild) = self.guilds.iter().find(|g| g.id == guild_id) else { return };
        let category = parent.as_ref().and_then(|p| guild.channels.iter().find(|c| &c.id == p)).map(|c| c.name.clone());
        let kind = if kind == CATEGORY || offered_types(guild, self.my_id()).contains(&kind) { kind } else { TEXT };
        self.menu = None;
        self.dialog_input.update(cx, |state, cx| {
            state.set_value("", window, cx);
            state.set_placeholder(placeholder(kind), window, cx);
            state.focus(window, cx);
        });
        let search = cx.new(|cx| SearchState::new(window, cx).placeholder("Search members and roles"));
        let subscriptions = [
            cx.subscribe_in(&self.dialog_input, window, |this, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::Change) {
                    this.shape_channel_name(window, cx);
                }
            }),
            cx.subscribe_in(&search, window, |this, _, _: &InputEvent, _, cx| this.redraw_overlays(cx)),
        ];
        self.create_channel = Some(CreateChannel { guild_id, parent, category, kind, private: false, picked: Vec::new(), choosing_access: false, session: crate::server_settings::session::next_id(), busy: false, error: None, search, _subscriptions: subscriptions });
        self.redraw_overlays(cx);
    }

    fn close_create_channel(&mut self, cx: &mut Context<Self>) {
        self.create_channel = None;
        self.redraw_overlays(cx);
    }

    // Normalizes the name as typed, as Discord does on every keystroke.
    fn shape_channel_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(kind) = self.create_channel.as_ref().map(|f| f.kind) else { return };
        self.dialog_input.update(cx, |state, cx| reshape(state, kind, window, cx));
        self.redraw_overlays(cx);
    }

    fn set_channel_kind(&mut self, kind: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = self.create_channel.as_mut() else { return };
        form.kind = kind;
        if !allows_private(kind) {
            form.private = false;
        }
        self.dialog_input.update(cx, |state, cx| {
            state.set_placeholder(placeholder(kind), window, cx);
            reshape(state, kind, window, cx);
        });
        self.redraw_overlays(cx);
    }

    fn toggle_create_private(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = self.create_channel.as_mut() else { return };
        form.private = !form.private;
        let to_text = form.private && form.kind == ANNOUNCEMENT;
        if to_text {
            return self.set_channel_kind(TEXT, window, cx);
        }
        self.redraw_overlays(cx);
    }

    fn toggle_access(&mut self, pick: Pick, cx: &mut Context<Self>) {
        let Some(form) = self.create_channel.as_mut() else { return };
        match form.picked.iter().position(|p| p.id == pick.id) {
            Some(at) => _ = form.picked.remove(at),
            None => form.picked.push(pick),
        }
        self.redraw_overlays(cx);
    }

    // The first step's primary action: Next into the access step for a private channel or a Stage,
    // otherwise create.
    pub(crate) fn advance_create_channel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let named = !self.dialog_input.read(cx).value().trim().is_empty();
        let Some(form) = self.create_channel.as_mut().filter(|_| named) else { return };
        if form.choosing_access || !needs_access_step(form) {
            return self.submit_create_channel(cx);
        }
        form.choosing_access = true;
        form.search.update(cx, |state, cx| state.focus(window, cx));
        self.redraw_overlays(cx);
    }

    fn back_to_channel_info(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = self.create_channel.as_mut().filter(|f| !f.busy) else { return };
        form.choosing_access = false;
        self.dialog_input.update(cx, |state, cx| state.focus(window, cx));
        self.redraw_overlays(cx);
    }

    // Roles you can hand access to (not @everyone, not a bot's), highest first, then the members Waffle
    // has seen here, by name.
    fn access_candidates(&self, guild: &Guild, query: &str, cx: &gpui_kit::App) -> Vec<Candidate> {
        let query = query.trim().to_lowercase();
        let hit = |name: &str| query.is_empty() || name.to_lowercase().contains(&query);
        let me = self.my_id();
        let mut roles: Vec<_> = guild.roles.iter().filter(|r| r.id != guild.id && !r.managed && hit(&r.name)).collect();
        roles.sort_by_key(|r| Reverse(r.position));
        let listed = self.members.read(cx).lists.get(&guild.id).into_iter().flatten().filter_map(|item| match item {
            ListItem::Member(m) => Some(&m.user),
            ListItem::Group { .. } => None,
        });
        let known = self.members.read(cx).by_guild.get(&guild.id).into_iter().flat_map(|m| m.values());
        let mut seen = HashSet::new();
        let mut users: Vec<&User> = listed.chain(known).filter(|u| u.id != me && hit(&u.name) && seen.insert(u.id.as_str())).collect();
        users.sort_by_cached_key(|u| u.name.to_lowercase());
        users.truncate(MEMBER_CAP);
        let roles = roles.into_iter().map(|r| Candidate { pick: Pick { id: r.id.clone(), target: Target::Role, name: r.name.clone() }, mark: Mark::Role(r.color), detail: "Role".into() });
        let users = users.into_iter().map(|u| Candidate { pick: Pick { id: u.id.clone(), target: Target::Member, name: u.name.clone() }, mark: Mark::Avatar(u.avatar.clone()), detail: if u.username.is_empty() { "Member".into() } else { u.username.clone().into() } });
        roles.chain(users).collect()
    }

    pub(crate) fn render_create_channel(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let form = self.create_channel.as_ref()?;
        let guild = self.guilds.iter().find(|g| g.id == form.guild_id)?;
        let step = match form.choosing_access {
            true => self.access_step(form, guild, window, cx),
            false => self.info_step(form, guild, window, cx),
        };
        let body = ui::DialogContent::new()
            .gap_5()
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| match e.keystroke.key.as_str() {
                "enter" => this.advance_create_channel(window, cx),
                "escape" => this.close_create_channel(cx),
                _ => {}
            }))
            .children(step);
        let backdrop = div().id("create-channel-backdrop").absolute().inset_0().occlude().on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| this.close_create_channel(cx)));
        Some(ui::Dialog::modal(backdrop, ui::Dialog::new("create-channel", ui::DIALOG_SM, body, window, cx), cx))
    }

    // Step one: the type, the name, and Private channel.
    fn info_step(&self, form: &CreateChannel, guild: &Guild, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let rows: Vec<AnyElement> = offered_types(guild, self.my_id()).into_iter().map(|kind| type_row(kind, form.private, kind == form.kind, window, cx).into_any_element()).collect();
        let empty = self.dialog_input.read(cx).value().trim().is_empty();
        let focus = gpui_kit::Focusable::focus_handle(self.dialog_input.read(cx), cx);
        let name = ui::Input::new("create-channel-name", Input::new(&self.dialog_input).appearance(false), &focus).leading(type_icon(form.kind, form.private).size_4());
        let category_form = form.kind == CATEGORY;
        let create = if category_form { "Create category" } else { "Create channel" };
        let primary = if needs_access_step(form) { "Next" } else { create };
        let actions = ui::DialogFooter::new()
            .child(ui::Button::new("create-channel-cancel").variant(ui::ButtonVariant::Secondary).child("Cancel").on_click(cx.listener(|this, _, _, cx| this.close_create_channel(cx))))
            .child(ui::Button::new("create-channel-submit").disabled(empty || form.busy).loading(form.busy.then_some("Creating")).child(primary).on_click(cx.listener(|this, _, window, cx| this.advance_create_channel(window, cx))));
        let category = form.category.clone().map(|c| SharedString::from(format!("in {c}")));
        let mut step = vec![dialog_head(create, None, category, cx).into_any_element()];
        if !category_form {
            step.push(group(section_label("Channel type", cx)).child(ui::col().gap_0p5().children(rows)).into_any_element());
        }
        step.push(
            group(section_label(if category_form { "Category name" } else { "Channel name" }, cx)).child(name).when(form.kind == ANNOUNCEMENT, |g| g.child(announcement_note(cx))).into_any_element(),
        );
        if allows_private(form.kind) {
            step.push(private_row(form.kind, form.private, guild.permissions(self.my_id()) & VIEW_CHANNEL != 0, window, cx).into_any_element());
        }
        step.extend(form.error.clone().map(|e| ui::FieldError::new(e, cx).into_any_element()));
        step.push(actions.into_any_element());
        step
    }

    // Step two: who may see the private channel, or the Stage's moderators. Nothing picked is allowed
    // (Discord's Skip): the channel is then yours alone, or a Stage with no extra moderators.
    fn access_step(&self, form: &CreateChannel, guild: &Guild, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let stage = form.kind == STAGE;
        let title = if stage { "Add Stage moderators" } else { "Add members or roles" };
        let name: SharedString = self.dialog_input.read(cx).value().trim().to_owned().into();
        let primary = if form.picked.is_empty() { "Skip" } else if form.kind == CATEGORY { "Create category" } else { "Create channel" };
        let actions = ui::DialogFooter::new()
            .child(ui::Button::new("create-channel-back").variant(ui::ButtonVariant::Secondary).child("Back").on_click(cx.listener(|this, _, window, cx| this.back_to_channel_info(window, cx))))
            .child(ui::Button::new("create-channel-create").disabled(form.busy).loading(form.busy.then_some("Creating")).child(primary).on_click(cx.listener(|this, _, _, cx| this.submit_create_channel(cx))));
        vec![
            dialog_head(title, Some(type_icon(form.kind, form.private)), Some(name), cx).into_any_element(),
            self.access_picker(form, guild, window, cx),
        ]
        .into_iter()
        .chain(form.error.clone().map(|e| ui::FieldError::new(e, cx).into_any_element()))
        .chain([actions.into_any_element()])
        .collect()
    }

    // Who may see a private channel, or Stage's moderators: the count, a search, the picks as pills, and
    // every role and member to tick.
    fn access_picker(&self, form: &CreateChannel, guild: &Guild, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let stage = form.kind == STAGE;
        let query = form.search.read(cx).value().to_string();
        let candidates = self.access_candidates(guild, &query, cx);
        let muted = palette::muted(cx);
        let head = section_label(if stage { "Moderators" } else { "Members and roles" }, cx)
            .flex()
            .items_baseline()
            .justify_between()
            .child(div().text_size(ui::TEXT_XS).font_weight(FontWeight::NORMAL).text_color(muted).child(access_count(form.picked.len(), stage)));
        let explainer = stage.then(|| {
            div().text_size(ui::TEXT_XS).line_height(px(NOTE_LEADING)).text_color(muted).child("Stage moderators are Speakers who can add and remove other Speakers. They can also start the Stage event. Stage moderators don't have to be mods of the server.")
        });
        let pills = (!form.picked.is_empty()).then(|| ui::row().items_stretch().flex_wrap().gap_1p5().children(form.picked.iter().map(|p| pick_pill(p, cx).into_any_element())));
        let list: AnyElement = match candidates.is_empty() {
            true => div().py_4().text_center().text_color(muted).child(format!("No members or roles match “{}”", query.trim())).into_any_element(),
            // lint-allow(unvirtualized-list): at most 100 members plus the server's roles, a few hundred rows
            false => {
                let rows: Vec<_> = candidates
                    .into_iter()
                    .map(|c| {
                        let on = form.picked.iter().any(|p| p.id == c.pick.id);
                        candidate_row(c, on, window, cx)
                    })
                    .collect();
                let fill = palette::surface(palette::Level::Raised, cx);
                ui::ScrollArea::fading("create-channel-access", ui::col().gap_0p5().max_h(px(ACCESS_LIST_HEIGHT)).children(rows), fill).into_any_element()
            }
        };
        group(head).children(explainer).child(ui::InputGroup::search("create-channel-search", &form.search, cx)).children(pills).child(list).into_any_element()
    }
}

// Text, voice and forum always; media for monetized community servers; announcement with NEWS; stage
// for community servers where you can manage roles and channels. Store, LFG and App aren't offered.
fn offered_types(guild: &Guild, me: &str) -> Vec<u64> {
    let community = guild.has_feature("COMMUNITY");
    let monetized = guild.has_feature("CREATOR_MONETIZABLE") || guild.has_feature("CREATOR_MONETIZABLE_PROVISIONAL");
    let stage_bits = perm::MANAGE_ROLES | perm::MANAGE_CHANNELS;
    TYPES
        .iter()
        .map(|t| t.0)
        .filter(|&kind| match kind {
            MEDIA => community && monetized,
            ANNOUNCEMENT => guild.has_feature("NEWS"),
            STAGE => community && guild.permissions(me) & stage_bits == stage_bits,
            _ => true,
        })
        .collect()
}

fn needs_access_step(form: &CreateChannel) -> bool {
    form.private || form.kind == STAGE
}

fn allows_private(kind: u64) -> bool {
    !matches!(kind, ANNOUNCEMENT | STAGE)
}

// Discord's LIMITED_CHANNEL_NAME types (of the ones offered): their names are slugs.
fn is_text_like(kind: u64) -> bool {
    matches!(kind, TEXT | ANNOUNCEMENT | FORUM | MEDIA)
}

fn placeholder(kind: u64) -> &'static str {
    match kind {
        VOICE | STAGE => "New Channel",
        CATEGORY => "New Category",
        FORUM => "forum-discussion",
        _ => "new-channel",
    }
}

fn type_icon(kind: u64, private: bool) -> Icon {
    match (kind, private) {
        (VOICE, false) => Icon::new(Glyph::VolumeHigh),
        (VOICE, true) => Icon::new(Glyph::VoiceLocked),
        (FORUM, false) => Icon::new(Glyph::Forum),
        (FORUM, true) => Icon::new(Glyph::ForumLocked),
        (MEDIA, false) => Icon::new(Glyph::Gallery),
        (MEDIA, true) => Icon::new(Glyph::MediaLocked),
        (ANNOUNCEMENT, false) => Icon::new(Glyph::Megaphone),
        (ANNOUNCEMENT, true) => Icon::new(Glyph::AnnouncementLocked),
        (STAGE, false) => Icon::new(Glyph::Stage),
        (STAGE, true) => Icon::new(Glyph::StageLocked),
        (CATEGORY, _) => Icon::new(Glyph::Folder),
        (_, false) => Icon::new(Glyph::Hashtag),
        (_, true) => Icon::new(Glyph::TextLocked),
    }
}

fn type_label(kind: u64) -> (&'static str, &'static str) {
    TYPES.iter().find(|t| t.0 == kind).map_or(("", ""), |t| (t.1, t.2))
}

// Discord's name rule (module 842937): runs of whitespace, `-` or `~` become one `-`, leading dashes go,
// ASCII punctuation is dropped, then lowercase. In that order, so punctuation dropped after the first two
// steps can leave a leading or doubled dash, as in Discord.
fn slug(name: &str) -> String {
    const PUNCTUATION: &str = "\\'!\"#$%&()*+,./:;<=>?@[]^`{|}~";
    let mut collapsed = String::with_capacity(name.len());
    let mut in_run = false;
    for c in name.chars() {
        // JS `\s` also matches the BOM, which Rust's whitespace doesn't.
        let joins = c.is_whitespace() || c == '\u{feff}' || c == '-' || c == '~';
        if joins && !in_run {
            collapsed.push('-');
        }
        if !joins {
            collapsed.push(c);
        }
        in_run = joins;
    }
    collapsed.trim_start_matches('-').chars().filter(|c| !PUNCTUATION.contains(*c)).collect::<String>().to_lowercase()
}

pub(crate) fn shape_name(kind: u64, name: &str) -> String {
    let shaped = if is_text_like(kind) { slug(name) } else { name.to_owned() };
    shaped.chars().take(NAME_MAX).collect()
}

// Re-shapes the field's text and keeps the caret after what was typed before it.
pub(crate) fn reshape(state: &mut SearchState, kind: u64, window: &mut Window, cx: &mut Context<SearchState>) {
    let value = state.value();
    let shaped = shape_name(kind, &value);
    if shaped == value.as_ref() {
        return;
    }
    let before = value.get(..state.cursor()).unwrap_or(&value);
    let mut caret = shape_name(kind, before).len().min(shaped.len());
    while !shaped.is_char_boundary(caret) {
        caret -= 1;
    }
    state.set_value(shaped, window, cx);
    state.set_selected_range(caret..caret, cx);
}

fn create_body(name: &str, kind: u64, private: bool, parent: Option<&str>, guild_id: &str, picked: &[Pick], creator: &Creator) -> Value {
    let mut body = json!({ "name": name, "type": kind, "permission_overwrites": permission_overwrites(kind, private, guild_id, picked, creator) });
    if let Some(parent) = parent {
        body["parent_id"] = json!(parent);
    }
    body
}

// Discord's overwrites (module 147036): @everyone (the server's id) loses what the picks gain. The creator
// gets their own unless a role of theirs was picked or they're owner or Administrator. Not verified: that
// Discord appends the creator for Stage too; the doc observed it for private channels.
fn permission_overwrites(kind: u64, private: bool, guild_id: &str, picked: &[Pick], creator: &Creator) -> Vec<Value> {
    let grant = match kind {
        ANNOUNCEMENT => return vec![overwrite(guild_id, Target::Role, 0, perm::SEND_MESSAGES)],
        STAGE => STAGE_MODERATOR,
        VOICE if private => VIEW_CHANNEL | perm::CONNECT,
        _ if private => VIEW_CHANNEL,
        _ => return Vec::new(),
    };
    let everyone = (kind != STAGE).then(|| overwrite(guild_id, Target::Role, 0, grant));
    let picks = picked.iter().map(|p| overwrite(&p.id, p.target, grant, 0));
    let covered = creator.elevated || picked.iter().any(|p| p.id == creator.id || (p.target == Target::Role && creator.roles.contains(&p.id)));
    let creator = (!covered).then(|| overwrite(creator.id, Target::Member, grant, 0));
    everyone.into_iter().chain(picks).chain(creator).collect()
}

// Bitfields go as strings, as Discord's HTTP layer sends them.
fn overwrite(id: &str, target: Target, allow: u64, deny: u64) -> Value {
    json!({ "id": id, "type": target as u8, "allow": allow.to_string(), "deny": deny.to_string() })
}

fn access_count(picked: usize, stage: bool) -> String {
    match picked {
        0 if stage => "Just you, so far".into(),
        0 => "Only you, so far".into(),
        n => format!("{n} added"),
    }
}

// The title, and under it where the channel goes ("in General") or, on the access step, the channel itself.
fn dialog_head(title: &'static str, icon: Option<Icon>, sub: Option<SharedString>, cx: &mut Context<Waffle>) -> impl IntoElement {
    let (strong, muted) = (palette::strong(cx), palette::muted(cx));
    let sub = sub.map(|text| ui::row().gap_1().text_size(ui::TEXT_SM).text_color(muted).children(icon.map(|i| i.size(ui::ICON_SM))).child(text));
    ui::row()
        .items_start()
        .child(ui::col().min_h_0().flex_1().gap_0p5().child(div().text_size(ui::TEXT_LG).line_height(ui::LINE_LG).font_weight(FontWeight::SEMIBOLD).text_color(strong).child(title)).children(sub))
        .child(ui::Button::close("create-channel-close").on_click(cx.listener(|this, _, _, cx| this.close_create_channel(cx))))
}

fn group(label: gpui_kit::Div) -> gpui_kit::Div {
    ui::col().gap_2().child(label)
}

fn section_label(text: &'static str, cx: &Context<Waffle>) -> gpui_kit::Div {
    ui::row().items_stretch().gap_1p5().text_size(ui::TEXT_SM).font_weight(FontWeight::SEMIBOLD).text_color(palette::strong(cx)).child(text)
}

fn announcement_note(cx: &Context<Waffle>) -> impl IntoElement {
    div().text_size(ui::TEXT_XS).line_height(px(NOTE_LEADING)).text_color(palette::muted(cx)).child("Users can Follow this channel in their own servers. Posts you \"Publish\" from this channel will appear in those servers.")
}

// One type: radio, then the glyph inline with its name and its line under; the chosen one carries the selected fill.
fn type_row(kind: u64, private: bool, on: bool, _window: &mut Window, cx: &mut Context<Waffle>) -> impl IntoElement {
    let (name, hint) = type_label(kind);
    let radio = ui::RadioGroupItem::new(SharedString::from(format!("create-channel-radio-{kind}"))).checked(on);
    ui::pick_row_icon(SharedString::from(format!("create-channel-type-{kind}")), radio, type_icon(kind, private && allows_private(kind)), name, Some(hint.into()), cx)
        .toggled(on, cx)
        .on_click(cx.listener(move |this, _, window, cx| this.set_channel_kind(kind, window, cx)))
}

fn private_row(kind: u64, on: bool, allowed: bool, _window: &mut Window, cx: &mut Context<Waffle>) -> impl IntoElement {
    let (strong, muted) = (palette::strong(cx), palette::muted(cx));
    let (title, detail) = match kind {
        CATEGORY => ("Private category", "By making a category private, only select members and roles will be able to view this category. Linked channels in this category will automatically match to this setting."),
        _ => ("Private channel", "Only selected members and roles will be able to view this channel."),
    };
    let detail = if allowed { detail } else { "View Channels permission required to create this private channel." };
    ui::row()
        .id("create-channel-private")
        .gap_4()
        .child(
            ui::col().min_h_0()
                .flex_1()
                .gap_0p5()
                .child(ui::row().gap_1p5().text_color(strong).child(Icon::new(Glyph::HashtagLock).size(ui::ICON_MD)).child(div().font_weight(FontWeight::MEDIUM).child(title)))
                .child(div().text_size(ui::TEXT_XS).line_height(px(NOTE_LEADING)).text_color(muted).child(detail)),
        )
        .child(ui::Switch::new("create-channel-private-switch").checked(on))
        .map(|row| match allowed {
            true => row.cursor_pointer().on_click(cx.listener(|this, _, window, cx| this.toggle_create_private(window, cx))),
            false => row.opacity(crate::admin_dialog::RESTING),
        })
}

fn pick_pill(pick: &Pick, cx: &mut Context<Waffle>) -> impl IntoElement {
    let remove = pick.clone();
    // lint-allow(custom-badge): ui::Toggle's removable look is an outlined chip, not this filled selected-tone pill
    ui::row()
        .h(px(PILL_HEIGHT))
        .pl_2()
        .pr_px()
        .gap_0p5()
        .squircle(ui::RADIUS_XS)
        .bg(palette::selected(cx))
        .text_color(palette::strong(cx))
        .text_size(ui::TEXT_XS)
        .font_weight(FontWeight::MEDIUM)
        .whitespace_nowrap()
        .child(pick.name.clone())
        .child(
            ui::Button::new(SharedString::from(format!("create-channel-unpick-{}", pick.id))).variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::IconXs).icon(Glyph::X).tooltip_text(format!("Remove {}", pick.name))
                .on_click(cx.listener(move |this, _, _, cx| this.toggle_access(remove.clone(), cx))),
        )
}

fn candidate_row(candidate: Candidate, on: bool, _window: &mut Window, cx: &mut Context<Waffle>) -> AnyElement {
    let id = candidate.pick.id.clone();
    let mark: AnyElement = match &candidate.mark {
        Mark::Avatar(url) => ui::Avatar::new(url.clone(), 32.).into_any_element(),
        Mark::Role(color) => {
            let dot = if *color == 0 { palette::faint(cx) } else { palette::role_ink(*color, cx.theme().is_dark()) };
            ui::row().size_8().flex_none().rounded_full().bg(palette::selected(cx)).justify_center().child(div().size_3().rounded_full().bg(dot)).into_any_element()
        }
    };
    let text = ui::col().min_h_0()
        .flex_1()
        .child(ui::line(candidate.pick.name.clone()).font_weight(FontWeight::MEDIUM).text_color(palette::strong(cx)))
        .child(ui::line(candidate.detail).text_size(ui::TEXT_XS).text_color(palette::muted(cx)));
    let pick = candidate.pick;
    ui::DropdownMenuItem::new(SharedString::from(format!("create-channel-access-{id}")), cx)
        .child(ui::Checkbox::new(SharedString::from(format!("create-channel-check-{id}"))).checked(if on { Check::On } else { Check::Off }))
        .child(mark)
        .child(text)
        .on_click(cx.listener(move |this, _, _, cx| this.toggle_access(pick.clone(), cx)))
        .into_any_element()
}

pub(crate) fn demo(waffle: &mut Waffle, scene: &str, window: &mut Window, cx: &mut Context<Waffle>) {
    let (features, kind, name): (&[&str], u64, &str) = match scene {
        "create-channel-community" => (&["COMMUNITY", "NEWS", "CREATOR_MONETIZABLE"], ANNOUNCEMENT, "announcements"),
        "create-channel-stage" => (&["COMMUNITY"], STAGE, "Town Hall"),
        "create-channel-private" => (&[], TEXT, "staff-lounge"),
        "create-category" => (&[], CATEGORY, "Behind the bar"),
        _ => (&[], TEXT, ""),
    };
    if let Some(guild) = waffle.guilds.iter_mut().find(|g| g.id == "1") {
        guild.features = features.iter().map(|f| f.to_string()).collect();
    }
    waffle.open_create_channel("1".into(), kind, (kind != CATEGORY).then(|| "c0".into()), window, cx);
    waffle.dialog_input.update(cx, |state, cx| state.set_value(name, window, cx));
    let Some(guild) = waffle.guilds.iter().find(|g| g.id == "1") else { return };
    let candidates = waffle.access_candidates(guild, "", cx);
    let role = candidates.iter().find(|c| c.pick.target == Target::Role).map(|c| c.pick.clone());
    let member = candidates.iter().find(|c| c.pick.target == Target::Member).map(|c| c.pick.clone());
    let Some(form) = waffle.create_channel.as_mut() else { return };
    match scene {
        "create-channel-private" => {
            form.private = true;
            form.picked = role.into_iter().chain(member).collect();
            form.choosing_access = true;
        }
        "create-category" => (form.private, form.error) = (true, Some("Missing Permissions".into())),
        "create-channel-stage" => {
            form.picked = member.into_iter().collect();
            form.choosing_access = true;
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pick(id: &str, target: Target) -> Pick {
        Pick { id: id.into(), target, name: id.into() }
    }

    fn ow(id: &str, target: u8, allow: u64, deny: u64) -> Value {
        json!({ "id": id, "type": target, "allow": allow.to_string(), "deny": deny.to_string() })
    }

    const MEMBER: Creator<'static> = Creator { id: "me", roles: &[], elevated: false };

    #[test]
    fn slug_follows_discords_rule() {
        assert_eq!(slug("Hello World"), "hello-world");
        assert_eq!(slug("  --a  ~ b--"), "a-b-");
        assert_eq!(slug("What's up?! #1"), "whats-up-1");
        assert_eq!(slug("!-a"), "-a");
        assert_eq!(slug("a - ! - b"), "a--b");
        assert_eq!(slug("Café 🎮 Ünïcode"), "café-🎮-ünïcode");
        assert_eq!(slug("a\tb\u{feff}c"), "a-b-c");
        assert_eq!(shape_name(VOICE, "Lounge Room!"), "Lounge Room!");
        assert_eq!(shape_name(CATEGORY, "Lounge Rooms"), "Lounge Rooms");
        assert_eq!(shape_name(TEXT, &"x".repeat(150)).len(), NAME_MAX);
    }

    #[test]
    fn private_text_hides_from_everyone_and_shows_to_picks_and_creator() {
        let picks = [pick("mods", Target::Role), pick("ana", Target::Member)];
        let got = permission_overwrites(TEXT, true, "g", &picks, &MEMBER);
        assert_eq!(got, vec![ow("g", 0, 0, VIEW_CHANNEL), ow("mods", 0, VIEW_CHANNEL, 0), ow("ana", 1, VIEW_CHANNEL, 0), ow("me", 1, VIEW_CHANNEL, 0)]);
    }

    #[test]
    fn private_voice_adds_connect() {
        let bits = VIEW_CHANNEL | perm::CONNECT;
        let got = permission_overwrites(VOICE, true, "g", &[pick("ana", Target::Member)], &MEMBER);
        assert_eq!(got, vec![ow("g", 0, 0, bits), ow("ana", 1, bits, 0), ow("me", 1, bits, 0)]);
    }

    #[test]
    fn announcement_stops_everyone_sending() {
        assert_eq!(permission_overwrites(ANNOUNCEMENT, false, "g", &[], &MEMBER), vec![ow("g", 0, 0, perm::SEND_MESSAGES)]);
        assert!(permission_overwrites(TEXT, false, "g", &[pick("ana", Target::Member)], &MEMBER).is_empty());
    }

    #[test]
    fn stage_makes_picks_moderators_and_leaves_everyone() {
        let got = permission_overwrites(STAGE, false, "g", &[pick("ana", Target::Member)], &MEMBER);
        assert_eq!(got, vec![ow("ana", 1, STAGE_MODERATOR, 0), ow("me", 1, STAGE_MODERATOR, 0)]);
    }

    #[test]
    fn creator_needs_no_overwrite_when_covered() {
        let roles = ["mods".to_owned()];
        let in_role = Creator { id: "me", roles: &roles, elevated: false };
        assert_eq!(permission_overwrites(TEXT, true, "g", &[pick("mods", Target::Role)], &in_role).len(), 2);
        let admin = Creator { id: "me", roles: &[], elevated: true };
        assert_eq!(permission_overwrites(TEXT, true, "g", &[], &admin), vec![ow("g", 0, 0, VIEW_CHANNEL)]);
    }

    #[test]
    fn body_sends_parent_only_from_a_category() {
        let body = create_body("news", TEXT, false, Some("cat"), "g", &[], &MEMBER);
        assert_eq!(body, json!({ "name": "news", "type": 0, "permission_overwrites": [], "parent_id": "cat" }));
        assert!(create_body("news", TEXT, false, None, "g", &[], &MEMBER).get("parent_id").is_none());
    }
}
