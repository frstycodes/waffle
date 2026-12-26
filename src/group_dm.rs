// Group DMs (docs/discord-group-dms-re.md, design/explore-dm-social.html §1): Discord's one recipient picker
// in its three flavours (New Message, Add to DM, Invite to Group DM), Edit Group, Leave Group, and the
// owner's member actions. 10 members including you, drawn as a ten-segment meter.
mod edit;
mod invite;
mod invites;
mod picker;

pub(crate) use edit::{EditGroup, IconEdit};

use gpui_kit::{
    AnyElement, Context, Entity, EntityId, Focusable, FontWeight, SharedString, Subscription, Window,
    component::{
        input::{Input, InputEvent, InputState as SearchState},
    },
    div,
    prelude::*,
    px,
};
use crate::ui::Icon;
use crate::discord::Method;
use serde_json::json;

use crate::{
    Waffle,
    chat::emphasised,
    discord::{Channel, Relation, User},
    icons::Glyph,
    overlays::backdrop,
    palette,
    ui::{self, Check},
};

// Members a group DM may hold, you included (Discord's getGroupDMRecipientLimit without Nitro or staff).
pub(crate) const LIMIT: usize = 10;
const NAME_MAX: usize = 100;
const WIDTH: f32 = 440.;
const LIST_HEIGHT: f32 = 288.;
const ROW_AVATAR: f32 = 32.;
// The gap between the segments of the member-limit bar.
const SEGMENT_GAP: f32 = 3.;

pub(crate) enum GroupDialog {
    Picker(Box<Picker>),
    Edit(Box<EditGroup>),
    Leave(LeaveGroup),
    Invites(invites::InviteList),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Flavour {
    // From the Friends page: one pick opens a DM, more make a group.
    New,
    // From a 1:1 DM: a new group with them and the picks; the DM stays as it is.
    AddToDm,
    // From a group: the picks join it.
    Invite,
}

pub(crate) struct Picker {
    flavour: Flavour,
    // The DM or group it was opened from; None for a new message.
    channel: Option<Channel>,
    search: Entity<SearchState>,
    name: Entity<SearchState>,
    picked: Vec<User>,
    // The new group's icon.
    icon: IconEdit,
    invite: invite::Link,
    error: Option<SharedString>,
    busy: bool,
    _subscriptions: [Subscription; 2],
}

pub(crate) struct LeaveGroup {
    channel_id: String,
    name: String,
    silent: bool,
    // Who takes over when you, the owner, leave.
    next_owner: Option<String>,
}

impl Waffle {
    // The open channel when it is a group DM.
    pub(crate) fn open_group(&self) -> Option<&Channel> {
        self.channel.as_ref().filter(|c| c.raw_type == 3)
    }

    pub(crate) fn group_owner_is_me(&self, channel: &Channel) -> bool {
        channel.props.owner_id.as_deref().is_some_and(|owner| owner == self.my_id())
    }

    // The picker for where it was opened: nothing (New Message), a 1:1 DM (Add to DM) or a group (Invite).
    pub(crate) fn open_group_picker(&mut self, channel: Option<Channel>, window: &mut Window, cx: &mut Context<Self>) {
        let flavour = match &channel {
            None => Flavour::New,
            Some(c) if c.raw_type == 3 => Flavour::Invite,
            Some(_) => Flavour::AddToDm,
        };
        let search = cx.new(|cx| SearchState::new(window, cx).placeholder("Search"));
        let name = cx.new(|cx| SearchState::new(window, cx).validate(|text, _| text.chars().count() <= NAME_MAX));
        let _subscriptions = [
            cx.subscribe_in(&search, window, |this, _, _: &InputEvent, _, cx| this.redraw_overlays(cx)),
            cx.subscribe_in(&name, window, |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { .. } => this.submit_group_picker(window, cx),
                _ => this.redraw_overlays(cx),
            }),
        ];
        search.update(cx, |state, cx| state.focus(window, cx));
        self.menu = None;
        self.group_dialog = Some(GroupDialog::Picker(Box::new(Picker { flavour, channel, search, name, picked: Vec::new(), icon: IconEdit::Keep, invite: invite::Link::default(), error: None, busy: false, _subscriptions })));
        if flavour == Flavour::Invite {
            self.make_group_invite(cx);
        }
        self.redraw_overlays(cx);
    }

    fn close_group_dialog(&mut self, cx: &mut Context<Self>) {
        self.group_dialog = None;
        self.redraw_overlays(cx);
    }

    fn picker(&self) -> Option<&Picker> {
        match &self.group_dialog {
            Some(GroupDialog::Picker(p)) => Some(p),
            _ => None,
        }
    }

    fn picker_mut(&mut self) -> Option<&mut Picker> {
        match &mut self.group_dialog {
            Some(GroupDialog::Picker(p)) => Some(p),
            _ => None,
        }
    }

    // You and everyone already in the DM or group it adds to.
    fn picker_members(picker: &Picker) -> usize {
        1 + picker.channel.as_ref().map_or(0, |c| c.recipients.len())
    }

    pub(crate) fn toggle_group_pick(&mut self, user: User, window: &mut Window, cx: &mut Context<Self>) {
        let Some(picker) = self.picker_mut() else { return };
        let left = remaining(Self::picker_members(picker), picker.picked.len());
        match picker.picked.iter().position(|u| u.id == user.id) {
            Some(at) => _ = picker.picked.remove(at),
            None if left > 0 => picker.picked.push(user),
            None => return,
        }
        picker.error = None;
        let (search, name) = (picker.search.clone(), picker.name.clone());
        let placeholder = if picker.picked.is_empty() { "Search" } else { "" };
        let auto = picker.picked.iter().map(|u| u.name.as_str()).collect::<Vec<_>>().join(", ");
        search.update(cx, |state, cx| {
            state.set_value("", window, cx);
            state.set_placeholder(placeholder, window, cx);
            state.focus(window, cx);
        });
        name.update(cx, |state, cx| state.set_placeholder(auto, window, cx));
        self.redraw_overlays(cx);
    }

    fn submit_group_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(picker) = self.picker() else { return };
        if picker.picked.is_empty() || picker.busy {
            return;
        }
        let picks: Vec<String> = picker.picked.iter().map(|u| u.id.clone()).collect();
        let name = picker.name.read(cx).value().trim().to_owned();
        match (picker.flavour, picker.channel.clone()) {
            (Flavour::New, _) if picks.len() == 1 => {
                self.group_dialog = None;
                self.message_user(picks[0].clone(), window, cx);
            }
            (Flavour::Invite, Some(group)) => {
                let members = group.recipients.iter().map(|u| u.id.clone()).chain(picks.iter().cloned()).collect();
                let group_id = group.id.clone();
                let (friends, strangers) = self.split_picks(&picker.picked);
                self.confirm_new_group(members, Some(group.id), move |this, _, cx| this.add_to_group(group_id.clone(), friends.clone(), strangers.clone(), cx), window, cx);
            }
            (flavour, dm) => {
                let mut recipients: Vec<String> = dm.filter(|_| flavour == Flavour::AddToDm).and_then(|d| d.recipient).map(|r| r.id).into_iter().collect();
                recipients.extend(picks);
                let (_, strangers) = self.split_picks(&picker.picked);
                let icon = picker.icon.clone();
                let name = (flavour == Flavour::New).then_some(name).filter(|n| !n.is_empty());
                self.confirm_new_group(recipients.clone(), None, move |this, window, cx| this.create_group(recipients.clone(), strangers.clone(), edit::edit_patch("", name.as_deref().unwrap_or_default(), &icon), window, cx), window, cx);
            }
        }
        self.redraw_overlays(cx);
    }

    // Discord's "Confirm New Group": when a group with exactly these people exists, offer it before making another.
    fn confirm_new_group(&mut self, members: Vec<String>, skip: Option<String>, proceed: impl Fn(&mut Waffle, &mut Window, &mut Context<Waffle>) + 'static, window: &mut Window, cx: &mut Context<Self>) {
        let Some(existing) = existing_groups(&self.dms, &members, skip.as_deref()).into_iter().next().cloned() else { return proceed(self, window, cx) };
        self.confirm("Confirm New Group", "You already have a group with these people! Are you sure you want to create a new one?", "Create Group", proceed, cx);
        let name = if existing.name.is_empty() { auto_name(&existing) } else { existing.name.clone() };
        self.set_dialog_instead(format!("Open {name}"), move |this, window, cx| {
            this.group_dialog = None;
            this.open_channel(existing.clone(), window, cx);
        });
        if let Some(dialog) = &mut self.dialog {
            dialog.danger = false;
        }
    }

    // `dialog` is the picker that asked (its search field): a refusal that outlives it is a toast instead.
    fn picker_failed(&mut self, dialog: Option<EntityId>, error: String, cx: &mut Context<Self>) {
        match self.picker_mut().filter(|p| Some(p.search.entity_id()) == dialog) {
            Some(picker) => (picker.busy, picker.error) = (false, Some(error.into())),
            None => self.show_failure(error, cx),
        }
        self.redraw_overlays(cx);
    }

    // A new group, named if a name was given, then opened.
    fn create_group(&mut self, mut recipients: Vec<String>, strangers: Vec<User>, look: Option<serde_json::Value>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        recipients.retain(|id| !strangers.iter().any(|s| &s.id == id));
        let dialog = self.picker_mut().map(|p| {
            p.busy = true;
            p.search.entity_id()
        });
        cx.spawn_in(window, async move |this, cx| {
            let created = client.open_private(&recipients).await;
            let mut group = match created {
                Ok(group) => group,
                Err(error) => {
                    this.update(cx, |this, cx| this.picker_failed(dialog, error, cx)).ok();
                    return;
                }
            };
            // The group exists by now: a name or icon that's refused leaves it under its members' names, and says so.
            let mut trouble = None;
            if let Some(look) = look {
                match client.call(Method::PATCH, format!("/channels/{}", group.id), Some(look.clone())).await {
                    Ok(saved) => {
                        group.name = look["name"].as_str().map_or(group.name, str::to_owned);
                        group.icon = saved["icon"].as_str().map(str::to_owned).or(group.icon);
                    }
                    Err(error) => trouble = Some(error),
                }
            }
            let missed = picker::invite_strangers(&client, &group.id, &strangers).await;
            let trouble = trouble.or_else(|| (!missed.is_empty()).then(|| picker::missed_text(&missed)));
            this.update_in(cx, |this, window, cx| {
                if let Some(trouble) = trouble {
                    this.show_failure(trouble, cx);
                }
                this.upsert_dm(group.clone(), cx);
                if !this.picker().is_some_and(|p| Some(p.search.entity_id()) == dialog) {
                    return;
                }
                this.group_dialog = None;
                this.guild_id = None;
                this.open_channel(group, window, cx);
            })
            .ok();
        })
        // lint-allow(detached-task): ends when the group is made, and holds only a WeakEntity.
        .detach();
    }

    // One PUT per person, in turn, as Discord's client does; the first refusal stops the rest and shows.
    fn add_to_group(&mut self, channel_id: String, friends: Vec<User>, strangers: Vec<User>, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        let dialog = self.picker_mut().map(|p| {
            p.busy = true;
            p.search.entity_id()
        });
        cx.spawn(async move |this, cx| {
            for User { id: user_id, name, .. } in friends {
                if let Err(error) = client.call(Method::PUT, format!("/channels/{channel_id}/recipients/{user_id}"), None).await {
                    this.update(cx, |this, cx| this.picker_failed(dialog, error, cx)).ok();
                    return;
                }
                this.update(cx, |this, cx| this.show_toast(format!("Added {name} to group"), cx)).ok();
            }
            let missed = picker::invite_strangers(&client, &channel_id, &strangers).await;
            this.update(cx, |this, cx| {
                match strangers.is_empty() {
                    _ if !missed.is_empty() => this.show_failure(picker::missed_text(&missed), cx),
                    false => this.show_toast("Invites sent", cx),
                    true => {}
                }
                if this.picker().is_some_and(|p| Some(p.search.entity_id()) == dialog) {
                    this.close_group_dialog(cx);
                }
            })
            .ok();
        })
        // lint-allow(detached-task): ends after the last person is added (or the first refusal), and holds only a WeakEntity.
        .detach();
    }

    pub(crate) fn ask_leave_group(&mut self, channel_id: String, cx: &mut Context<Self>) {
        let Some(group) = self.dms.iter().chain(self.channel.iter()).find(|c| c.id == channel_id) else { return };
        // Not verified: which member Discord makes owner when the owner leaves; this names the first one listed.
        let next_owner = self.group_owner_is_me(group).then(|| group.recipients.first().map(|u| u.name.clone())).flatten();
        self.menu = None;
        self.group_dialog = Some(GroupDialog::Leave(LeaveGroup { channel_id, name: group.name.clone(), silent: false, next_owner }));
        self.redraw_overlays(cx);
    }

    // Gone from the list at once, as Discord dispatches its CHANNEL_DELETE before the request.
    fn leave_group(&mut self, cx: &mut Context<Self>) {
        let Some(GroupDialog::Leave(leave)) = self.group_dialog.take() else { return };
        let at = self.dms.iter().position(|d| d.id == leave.channel_id);
        let group = at.map(|at| (at, self.dms.remove(at)));
        if self.channel.as_ref().is_some_and(|c| c.id == leave.channel_id) {
            self.open_home(cx);
        }
        self.redraw(crate::part::Column::Nav, cx);
        self.redraw_overlays(cx);
        let put_back = move |this: &mut Waffle, cx: &mut Context<Waffle>| {
            if let Some((at, group)) = group {
                this.put_dm_back(group, at, cx);
            }
        };
        self.rest_optimistic(Method::DELETE, format!("/channels/{}?silent={}", leave.channel_id, leave.silent), None, |_, _| {}, put_back, cx);
    }

    // The member leaves through the gateway's CHANNEL_RECIPIENT_REMOVE; Discord asks nothing first.
    pub(crate) fn remove_from_group(&mut self, channel_id: String, user_id: String, cx: &mut Context<Self>) {
        let name = self.name_of(&user_id, cx);
        let done = move |this: &mut Waffle, cx: &mut Context<Waffle>| this.show_toast(format!("Removed {name} from group"), cx);
        self.rest(Method::DELETE, format!("/channels/{channel_id}/recipients/{user_id}"), None, done, cx);
    }

    pub(crate) fn ask_make_group_owner(&mut self, channel_id: String, user: User, cx: &mut Context<Self>) {
        self.confirm("Transfer Group Ownership", format!("Transfer ownership of this group to {}?", user.name), "Confirm", move |this, _, cx| {
            let (id, owner) = (channel_id.clone(), user.id.clone());
            this.rest(Method::PATCH, format!("/channels/{id}"), Some(json!({ "owner": owner })), move |this, _| this.set_group_owner(&id, &owner), cx);
        }, cx);
    }

    fn set_group_owner(&mut self, channel_id: &str, owner: &str) {
        for group in self.dms.iter_mut().chain(self.channel.as_mut()).filter(|c| c.id == channel_id) {
            group.props.owner_id = Some(owner.to_owned());
        }
    }

    pub(crate) fn group_overlay(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (id, body) = match self.group_dialog.as_ref()? {
            GroupDialog::Picker(picker) => ("group-picker", self.picker_body(picker, cx)),
            GroupDialog::Edit(edit) => ("group-edit", self.edit_body(edit, cx)),
            GroupDialog::Leave(leave) => ("group-leave", leave_body(leave, window, cx)),
            GroupDialog::Invites(list) => ("group-invites", self.group_invites_body(list, cx)),
        };
        Some(ui::Dialog::modal(backdrop("group-backdrop", cx), ui::Dialog::new(id, WIDTH, body, window, cx), cx))
    }

    fn picker_body(&self, picker: &Picker, cx: &mut Context<Self>) -> gpui_kit::Div {
        let members = Self::picker_members(picker);
        let picked = picker.picked.len();
        let friends = self.pickable_friends("");
        let peer = picker.channel.as_ref().and_then(|c| c.recipient.clone()).filter(|_| picker.flavour == Flavour::AddToDm);
        let stranger = peer.clone().filter(|p| self.relation(&p.id) != Some(Relation::Friend));
        let title = picker_title(picker.flavour, members, stranger.is_some());
        let subtitle = picker_subtitle(picker.flavour, members, picked, friends.len(), stranger.as_ref().map(|s| s.name.as_str()));
        let body = ui::DialogContent::new().child(dialog_head(title, Some(subtitle), cx));
        if picker.flavour == Flavour::Invite && members >= LIMIT {
            let close = ui::Button::new("group-picker-done").variant(ui::ButtonVariant::Secondary).child("Close").on_click(cx.listener(|this, _, _, cx| this.close_group_dialog(cx)));
            return body.child(member_meter(members, 0, cx)).child(ui::row().items_stretch().justify_end().child(close));
        }
        if let Some(stranger) = stranger {
            return body.child(self.stranger_footer(stranger, cx));
        }
        let rows = self.picker_rows(picker, members, cx);
        let list = match (rows.is_empty(), friends.is_empty()) {
            (false, _) => ui::ScrollArea::fading("group-picker-list", ui::col().gap_0p5().max_h(px(LIST_HEIGHT)).children(rows), ui::theme::popover(cx)).into_any_element(),
            (true, true) if picker.search.read(cx).value().trim().is_empty() => div().into_any_element(),
            (true, _) => self.picker_no_results(picker, cx),
        };
        let add = (picker.flavour == Flavour::Invite).then(|| {
            ui::Button::new("group-picker-add")
                .h_10()
                .disabled(picked == 0)
                .loading(picker.busy.then_some("Adding"))
                .child(create_label(picker.flavour, picked))
                .on_click(cx.listener(|this, _, window, cx| this.submit_group_picker(window, cx)))
        });
        let to = ui::row().items_start().gap_2().child(div().flex_1().min_w_0().child(self.to_field(picker, cx))).children(add);
        let name = (picker.flavour == Flavour::New && picked > 1).then(|| {
            let focus = picker.name.read(cx).focus_handle(cx);
            let field = ui::Field::new("Group Name (optional)", cx).child(ui::Input::new("group-picker-name", Input::new(&picker.name).appearance(false), &focus));
            ui::row().items_end().gap_3().child(self.new_group_icon(picker, cx)).child(div().flex_1().min_w_0().child(field))
        });
        let footer = (picker.flavour != Flavour::Invite).then(|| {
            let create = ui::Button::new("group-picker-create")
                .disabled(picked == 0)
                .loading(picker.busy.then_some("Creating"))
                .child(create_label(picker.flavour, picked))
                .on_click(cx.listener(|this, _, window, cx| this.submit_group_picker(window, cx)));
            ui::row().items_stretch().justify_end().gap_2().child(cancel_button("group-picker-cancel", cx)).child(create)
        });
        body.child(to)
            .child(member_meter(members, picked, cx))
            .child(list)
            .children(self.stranger_note(picker, cx))
            .children(name)
            .children(picker.error.clone().map(|e| ui::FieldError::new(e, cx)))
            .children(self.invite_footer(members, cx))
            .children(footer)
    }

}

fn leave_body(leave: &LeaveGroup, _window: &mut Window, cx: &mut Context<Waffle>) -> gpui_kit::Div {
    let (strong, muted) = (palette::strong(cx), palette::muted(cx));
    let name = leave.name.clone();
    let warning = [("Are you sure you want to leave ".to_owned(), false), (name.clone(), true), ("? You won't be able to rejoin this group unless you are re-invited.".to_owned(), false)];
    let owner = leave.next_owner.clone().map(|next| {
        let line = [("You own this group. ".to_owned(), false), (next, true), (" becomes the owner.".to_owned(), false)];
        ui::row()
            .gap_1p5()
            .text_color(muted)
            .child(div().flex_none().text_color(palette::warning_ink(cx)).child(Icon::new(Glyph::Crown).size(ui::ICON_MD)))
            .child(emphasised(&line, strong))
    });
    let silent = ui::pick_row("group-leave-silent", ui::Checkbox::new("group-leave-silent-check").checked(if leave.silent { Check::On } else { Check::Off }), "Leave without notifying other members", None, cx).on_click(
        cx.listener(|this, _, _, cx| {
            if let Some(GroupDialog::Leave(leave)) = this.group_dialog.as_mut() {
                leave.silent = !leave.silent;
            }
            this.redraw_overlays(cx);
        }),
    );
    let confirm = ui::Button::new("group-leave-confirm").variant(ui::ButtonVariant::Destructive).child("Leave Group").on_click(cx.listener(|this, _, _, cx| this.leave_group(cx)));
    ui::DialogContent::new()
        .child(dialog_head(format!("Leave '{name}'"), None, cx))
        .child(div().text_color(muted).child(emphasised(&warning, strong)))
        .children(owner)
        .child(silent)
        .child(ui::row().items_stretch().justify_end().gap_2().child(cancel_button("group-leave-cancel", cx).autofocus(true)).child(confirm))
}

fn dialog_head(title: impl Into<SharedString>, subtitle: Option<SharedString>, cx: &mut Context<Waffle>) -> gpui_kit::Div {
    let text = ui::col().min_h_0()
        .flex_1()
        .gap_1()
        .child(div().text_size(ui::TEXT_LG).line_height(ui::LINE_LG).font_weight(FontWeight::SEMIBOLD).text_color(palette::strong(cx)).child(title.into()))
        .children(subtitle.map(|s| div().text_color(palette::muted(cx)).child(s)));
    ui::row().items_start().gap_3().child(text).child(ui::Button::close("group-dialog-close").on_click(cx.listener(|this, _, _, cx| this.close_group_dialog(cx))))
}

fn cancel_button(id: &'static str, cx: &mut Context<Waffle>) -> ui::Button {
    ui::Button::new(id).variant(ui::ButtonVariant::Secondary).child("Cancel").on_click(cx.listener(|this, _, _, cx| this.close_group_dialog(cx)))
}

// Ten segments: those already in (you first) in grey, the picks in the accent, then "N of 10".
fn member_meter(members: usize, picked: usize, cx: &Context<Waffle>) -> gpui_kit::Div {
    let total = members + picked;
    let (held, pick, empty) = (palette::muted(cx), palette::accent_mark(), palette::line_strong(cx));
    let segments = (0..LIMIT).map(|i| {
        let fill = match i {
            _ if i < members => held,
            _ if i < total => pick,
            _ => empty,
        };
        div().flex_1().h_1().rounded_xs().bg(fill)
    });
    let ink = if total >= LIMIT { palette::danger_ink(cx) } else { palette::muted(cx) };
    ui::row()
        .gap_2p5()
        .child(ui::row().items_stretch().flex_1().gap(px(SEGMENT_GAP)).children(segments))
        .child(div().flex_none().text_size(ui::TEXT_XS).text_color(ink).child(format!("{} of {LIMIT}", total.min(LIMIT))))
}

// The group DMs whose members, besides you, are exactly `members`, most recently active first.
fn existing_groups<'a>(dms: &'a [Channel], members: &[String], skip: Option<&str>) -> Vec<&'a Channel> {
    let mut wanted: Vec<&str> = members.iter().map(String::as_str).collect();
    wanted.sort_unstable();
    wanted.dedup();
    let mut found: Vec<&Channel> = dms
        .iter()
        .filter(|g| g.raw_type == 3 && Some(g.id.as_str()) != skip)
        .filter(|g| {
            let mut have: Vec<&str> = g.recipients.iter().map(|u| u.id.as_str()).collect();
            have.sort_unstable();
            have == wanted
        })
        .collect();
    // Snowflakes: a longer id is a later one.
    found.sort_by_key(|g| {
        let last = g.last_message_id.clone().unwrap_or_else(|| g.id.clone());
        std::cmp::Reverse((last.len(), last))
    });
    found
}

// A group's name when it has none of its own: its members', as Discord shows it.
fn auto_name(group: &Channel) -> String {
    group.recipients.iter().map(|u| u.name.as_str()).collect::<Vec<_>>().join(", ")
}

pub(crate) fn remaining(members: usize, picked: usize) -> usize {
    LIMIT.saturating_sub(members + picked)
}

// Discord's getTitle: `stranger` is a 1:1 DM peer who isn't a friend.
pub(crate) fn picker_title(flavour: Flavour, members: usize, stranger: bool) -> &'static str {
    match flavour {
        Flavour::AddToDm if stranger => "Add Friends to DM",
        Flavour::Invite if members >= LIMIT => "The party is full!",
        Flavour::New => "New Message",
        Flavour::Invite => "Invite to Group DM",
        Flavour::AddToDm => "Add to DM",
    }
}

// Discord's getSubtitle, counting the picks so far.
pub(crate) fn picker_subtitle(flavour: Flavour, members: usize, picked: usize, friends: usize, stranger: Option<&str>) -> SharedString {
    if let Some(name) = stranger {
        return format!("You need to be friends with {name} to start a group DM.").into();
    }
    if friends == 0 {
        return "Add friends to start messaging.".into();
    }
    match (flavour, remaining(members, picked)) {
        (_, 0) => format!("This group has a {LIMIT} member limit.").into(),
        (Flavour::Invite, 1) => "You can add 1 more person.".into(),
        (Flavour::Invite, left) => format!("You can add {left} more people.").into(),
        _ => format!("Group DMs can have up to {LIMIT} members.").into(),
    }
}

pub(crate) fn create_label(flavour: Flavour, picked: usize) -> &'static str {
    match (flavour, picked) {
        (Flavour::Invite, _) => "Add",
        (Flavour::New, 0 | 1) => "Create Message",
        _ => "Create Group Message",
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remaining_counts_you_the_members_and_the_picks() {
        assert_eq!(remaining(1, 0), 9);
        assert_eq!(remaining(4, 3), 3);
        assert_eq!(remaining(10, 0), 0);
        assert_eq!(remaining(9, 2), 0);
    }

    #[test]
    fn titles_follow_discords_get_title() {
        assert_eq!(picker_title(Flavour::New, 1, false), "New Message");
        assert_eq!(picker_title(Flavour::AddToDm, 2, false), "Add to DM");
        assert_eq!(picker_title(Flavour::AddToDm, 2, true), "Add Friends to DM");
        assert_eq!(picker_title(Flavour::Invite, 5, false), "Invite to Group DM");
        assert_eq!(picker_title(Flavour::Invite, 10, false), "The party is full!");
    }

    #[test]
    fn subtitles_count_what_is_left() {
        assert_eq!(picker_subtitle(Flavour::New, 1, 2, 5, None), "Group DMs can have up to 10 members.");
        assert_eq!(picker_subtitle(Flavour::New, 1, 9, 12, None), "This group has a 10 member limit.");
        assert_eq!(picker_subtitle(Flavour::Invite, 5, 0, 5, None), "You can add 5 more people.");
        assert_eq!(picker_subtitle(Flavour::Invite, 8, 1, 5, None), "You can add 1 more person.");
        assert_eq!(picker_subtitle(Flavour::Invite, 10, 0, 5, None), "This group has a 10 member limit.");
        assert_eq!(picker_subtitle(Flavour::New, 1, 0, 0, None), "Add friends to start messaging.");
        assert_eq!(picker_subtitle(Flavour::AddToDm, 2, 0, 3, Some("ferris")), "You need to be friends with ferris to start a group DM.");
    }

    #[test]
    fn one_pick_makes_a_message_more_make_a_group() {
        assert_eq!(create_label(Flavour::New, 1), "Create Message");
        assert_eq!(create_label(Flavour::New, 2), "Create Group Message");
        assert_eq!(create_label(Flavour::AddToDm, 1), "Create Group Message");
        assert_eq!(create_label(Flavour::Invite, 3), "Add");
    }

    #[test]
    fn finds_the_groups_with_exactly_these_people() {
        let group = |id: &str, last: &str, people: &[&str], raw_type: u8| {
            let mut channel = crate::discord::parse_channel(&json!({ "id": id, "type": 0 }), "g").unwrap();
            channel.raw_type = raw_type;
            channel.last_message_id = Some(last.into());
            channel.recipients = people.iter().map(|p| User { id: (*p).into(), ..Default::default() }).collect();
            channel
        };
        let dms = [group("1", "100", &["a", "b"], 3), group("2", "900", &["b", "a"], 3), group("3", "500", &["a", "b", "c"], 3), group("4", "999", &["a", "b"], 1)];
        let ids = |found: Vec<&Channel>| found.into_iter().map(|g| g.id.clone()).collect::<Vec<_>>();
        let members = ["a".to_owned(), "b".to_owned()];
        assert_eq!(ids(existing_groups(&dms, &members, None)), ["2", "1"]);
        assert_eq!(ids(existing_groups(&dms, &members, Some("2"))), ["1"]);
        assert!(existing_groups(&dms, &["a".to_owned()], None).is_empty());
    }
}
