// The Permissions page: who may see a private channel, then every permission for each role and member, with the
// ones that aren't yours to give locked and the ones that would shut you out refused.
use super::{member_picker::Adds, *};
use crate::{
    discord::{Guild, VIEW_CHANNEL},
    overwrites::private_bits,
    server_settings::perms,
    ui::Icon,
};
use gpui_kit::prelude::FluentBuilder as _;

// One line on what a permission does.
fn detail_of(bit: u64) -> Option<&'static str> {
    perms::all().find(|p| p.bit == bit).map(|p| p.detail)
}

// Which of `bits` someone has now and would lose.
fn lost(before: u64, after: u64, bits: u64) -> u64 {
    before & !after & bits
}

// Someone on a private channel's list, and why they can't be taken off it.
struct Entrant {
    id: String,
    name: String,
    member: bool,
    fixed: Option<&'static str>,
}

// Roles that see the channel whatever its permissions say, then the roles and members let in, roles highest first.
fn entrants(guild: &Guild, overwrites: &[Overwrite], name_of: impl Fn(&str) -> String) -> Vec<Entrant> {
    let mut roles: Vec<_> = guild.roles.iter().filter(|r| r.id != guild.id).collect();
    roles.sort_by_key(|r| -r.position);
    let let_in = |id: &str| tri(overwrites, id, VIEW_CHANNEL) == ui::Tri::Allow;
    let mut out: Vec<Entrant> = guild.owner_id.iter().map(|id| Entrant { id: id.clone(), name: name_of(id), member: true, fixed: Some("Server owner cannot be removed.") }).collect();
    for role in roles {
        let admin = role.permissions & perm::ADMINISTRATOR != 0;
        if admin || let_in(&role.id) {
            out.push(Entrant { id: role.id.clone(), name: role.name.clone(), member: false, fixed: admin.then_some("Cannot be removed due to Administrator access.") });
        }
    }
    let owner = guild.owner_id.clone();
    out.extend(overwrites.iter().filter(|o| o.member && let_in(&o.id) && Some(&o.id) != owner.as_ref()).map(|o| Entrant { id: o.id.clone(), name: name_of(&o.id), member: true, fixed: None }));
    out
}

impl Waffle {
    pub(super) fn permissions_page(&self, channel: &Channel, guild_id: &str, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let view = self.channel_settings.as_ref().expect("channel settings are open");
        let Some(guild) = self.guilds.iter().find(|g| g.id == guild_id) else { return Vec::new() };
        let overwrites = view.draft.overwrites.clone();
        let mut out = Vec::new();

        let parent = guild.channels.iter().find(|c| Some(&c.id) == channel.parent_id.as_ref());
        // Only for someone who may set permissions there too.
        if let Some(parent) = parent.filter(|p| self.channel_perms(guild_id, p) & perm::MANAGE_ROLES != 0) {
            let notice = if synced(&overwrites, &parent.overwrites) {
                ui::Alert::new(Notice::Info, Glyph::Link, format!("Permissions synced with category: {}", parent.name), "Changes to the category apply here too.", cx)
            } else {
                let category = parent.clone();
                let sync = ui::Button::new("cs-sync").variant(ui::ButtonVariant::Secondary).child("Sync Now").on_click(cx.listener(move |this, _, _, cx| this.ask_sync(&category, cx)));
                ui::Alert::new(Notice::Warning, Glyph::Link, format!("Permissions not synced with category: {}", parent.name), "Syncing replaces what is set here with the category's permissions.", cx).child(div().flex_none().child(sync))
            };
            out.push(notice.into_any_element());
        }

        let private_on = private(&overwrites, &guild.id);
        let private_row = ui::settings_switch("cs-private", "Private Channel", "By making a channel private, only select members and roles will be able to view this channel.", private_on, false, window, cx)
            .on_click(cx.listener(move |this, _, _, cx| this.ask_private(!private_on, cx)));
        out.push(ui::Card::new(cx).child(private_row).into_any_element());
        if guild.roles.iter().any(|r| r.id == guild.id && r.permissions & perm::ADMINISTRATOR != 0) {
            out.push(ui::Alert::new(Notice::Warning, Glyph::Warning, "Everyone is an administrator", "All members can view this channel because @everyone has Administrator permissions.", cx).into_any_element());
        }
        if private_on {
            out.push(self.access_group(guild, channel, &overwrites, cx));
        }

        let advanced = view.advanced;
        let fold = ui::Button::new("cs-advanced")
            .variant(ui::ButtonVariant::Ghost)
            .child(Icon::new(if advanced { Glyph::ChevronDown } else { Glyph::ChevronRight }).size(ui::ICON_MD))
            .child("Advanced permissions")
            .on_click(cx.listener(|this, _, _, cx| {
                if let Some(view) = &mut this.channel_settings {
                    view.advanced = !view.advanced;
                }
                cx.notify(); // lint-allow(global-notify): the dialog is built by render_root, not by a column
            }));
        out.push(ui::row().child(fold).into_any_element());
        if !advanced {
            return out;
        }

        // Targets: @everyone first, then roles highest first, then members.
        let role = |id: &str| guild.roles.iter().find(|r| r.id == id);
        // Discord always lists @everyone, overwrite or not; editing it creates one.
        let mut shown = overwrites.clone();
        if !shown.iter().any(|o| o.id == guild.id) {
            shown.push(Overwrite { id: guild.id.clone(), ..Default::default() });
        }
        let mut targets: Vec<&Overwrite> = shown.iter().collect();
        targets.sort_by_key(|o| (o.member, if o.id == guild.id { i64::MIN } else { -role(&o.id).map_or(0, |r| r.position) }));
        let selected = view.target.clone().filter(|t| shown.iter().any(|o| &o.id == t)).or_else(|| targets.first().map(|o| o.id.clone()));
        let name_of = |o: &Overwrite, cx: &gpui_kit::App| -> String {
            match role(&o.id) {
                Some(r) => r.name.clone(),
                None if o.member => self.overwrite_member_name(guild_id, &o.id, cx),
                None => "Unknown role".into(),
            }
        };
        let dark = cx.theme().is_dark();
        let rows: Vec<AnyElement> = targets
            .iter()
            .map(|o| {
                let id = o.id.clone();
                let color = role(&o.id).filter(|r| r.color != 0).map_or(palette::faint(cx), |r| palette::role_ink(r.color, dark));
                let mark = if o.member { div().child(Icon::new(Glyph::User).size(ui::ICON_MD)).text_color(palette::muted(cx)) } else { div().size_3().m_0p5().rounded_full().bg(color) }; // lint-allow(raw-margin): centres the 12px role dot on the 16px icon column, an optical nudge
                ui::DropdownMenuItem::new(SharedString::from(format!("cs-target-{id}")), cx)
                    .toggled(selected.as_deref() == Some(o.id.as_str()), cx)
                    .child(mark.flex_none())
                    .child(ui::line(name_of(o, cx)).flex_1())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(view) = &mut this.channel_settings {
                            view.target = Some(id.clone());
                        }
                        cx.notify(); // lint-allow(global-notify): the dialog is built by render_root, not by a column
                    }))
                    .into_any_element()
            })
            .collect();
        let list = ui::col()
            .w(px(TARGET_LIST_WIDTH))
            .flex_none()
            .gap_0p5()
            .child(div().px_1().pb_1().font_weight(FontWeight::MEDIUM).text_color(palette::strong(cx)).child("Roles and members"))
            .children(rows)
            .child(div().pt_2().child(self.target_adder("cs-add-target", "Add a role or member", guild, &overwrites, Adds::Overwrite, cx)));

        let editor = selected.and_then(|id| shown.iter().find(|o| o.id == id).cloned()).map(|target| {
            let who = name_of(&target, cx);
            let query = view.perm_search.read(cx).value().trim().to_lowercase();
            let held = self.channel_perms(guild_id, channel);
            let above = !target.member && target.id != guild.id && !self.outranks_role(guild, &target.id);
            let groups: Vec<AnyElement> = if view.effective { self.effective_groups(guild, channel, &overwrites, &target, &query, cx) } else { permission_groups(channel.raw_type)
                .into_iter()
                .filter_map(|(title, perms)| {
                    let shown: Vec<(u64, &'static str)> = perms.iter().copied().filter(|(bit, label)| query.is_empty() || label.to_lowercase().contains(&query) || detail_of(*bit).is_some_and(|d| d.to_lowercase().contains(&query))).collect();
                    if shown.is_empty() {
                        return None;
                    }
                    let rows = shown.into_iter().enumerate().map(|(i, (bit, label))| {
                        let (id, member, who) = (target.id.clone(), target.member, who.clone());
                        let lock = match () {
                            _ if above => Some("You can't change a role at or above your highest role."),
                            _ if held & bit == 0 => Some("You cannot modify this permission because none of your roles have it."),
                            _ => None,
                        };
                        ui::Item::setting(SharedString::from(format!("cs-perm-{title}-{bit}")), i > 0, cx)
                            .when(lock.is_some(), |r| r.opacity(crate::admin_dialog::RESTING).tooltip(move |window, cx| ui::Tooltip::new(lock.unwrap_or_default()).build(window, cx)))
                            .child(ui::settings_text(label, detail_of(bit), cx))
                            .child(ui::tri_state(SharedString::from(format!("cs-tri-{title}-{bit}")), tri(&overwrites, &target.id, bit), {
                                let this = cx.entity();
                                move |value, _, cx| {
                                    if lock.is_none() {
                                        this.update(cx, |this, cx| this.set_channel_permission(&id, member, &who, bit, value, cx));
                                    }
                                }
                            }, cx))
                    });
                    Some(ui::settings_group(title, cx).child(ui::Card::new(cx).children(rows)).into_any_element())
                })
                .collect() };
            let remove_id = target.id.clone();
            let remove = (target.id != guild.id && !above).then(|| {
                let whom = who.clone();
                ui::Button::new("cs-remove-target").variant(ui::ButtonVariant::Ghost).child(Icon::new(Glyph::Trash).size(ui::ICON_MD)).child(format!("Remove {who}")).on_click(cx.listener(move |this, _, _, cx| this.ask_remove_target(remove_id.clone(), &whom, cx)))
            });
            let none = groups.is_empty().then(|| ui::settings_caption("No permissions match.", cx));
            ui::col().min_h_0().flex_1().gap_6().child(self.effective_tabs(view.effective, cx)).child(ui::InputGroup::search("cs-perm-search", &view.perm_search, cx)).children(groups).children(none).child(ui::row().items_stretch().justify_end().children(remove))
        });
        out.push(ui::row().items_start().gap_6().child(list).children(editor).into_any_element());
        out
    }

    fn overwrite_member_name(&self, guild_id: &str, user_id: &str, cx: &gpui_kit::App) -> String {
        self.members.read(cx).by_guild.get(guild_id).and_then(|m| m.get(user_id)).map_or_else(|| "Member".into(), |u| u.name.clone())
    }

    // Whether these overwrites would take any of `bits` from us that we have in the channel as it stands.
    pub(super) fn overwrites_cost_me(&self, overwrites: &[Overwrite], bits: u64) -> bool {
        let (Some(me), Some(channel)) = (self.me.as_ref(), self.settings_channel()) else { return false };
        let Some(guild) = self.guilds.iter().find(|g| g.channel(&channel.id).is_some()) else { return false };
        let changed = Channel { overwrites: overwrites.to_vec(), ..channel.clone() };
        lost(guild.channel_permissions(&me.id, channel), guild.channel_permissions(&me.id, &changed), bits) != 0
    }

    fn outranks_role(&self, guild: &Guild, role_id: &str) -> bool {
        let Some(me) = self.me.as_ref() else { return false };
        guild.owner_id.as_deref() == Some(me.id.as_str()) || guild.roles.iter().find(|r| r.id == role_id).is_some_and(|r| r.position < guild.top_position(&me.id))
    }

    fn set_channel_permission(&mut self, id: &str, member: bool, who: &str, bit: u64, value: ui::Tri, cx: &mut Context<Self>) {
        let Some(mut next) = self.channel_settings.as_ref().map(|v| v.draft.overwrites.clone()) else { return };
        set_tri(&mut next, id, member, bit, value);
        if self.overwrites_cost_me(&next, bit) {
            return self.alert("Pretty sure you don't want to do this", format!("You cannot deny this permission to {who} because it will deny it to you as well. Allow another role or yourself before trying again."), cx);
        }
        self.edit_draft(cx, |d| d.overwrites = next);
    }

    // Who can access this channel?: everyone a private channel lets in, and adding more.
    fn access_group(&self, guild: &Guild, channel: &Channel, overwrites: &[Overwrite], cx: &mut Context<Self>) -> AnyElement {
        let people = entrants(guild, overwrites, |id| self.overwrite_member_name(&guild.id, id, cx));
        let raw_type = channel.raw_type;
        let store = self.members.read(cx);
        let faces: Vec<Option<String>> = people.iter().map(|p| store.by_guild.get(&guild.id).filter(|_| p.member).and_then(|m| m.get(&p.id)).map(|u| u.avatar.clone())).collect();
        let username = |id: &str| store.by_guild.get(&guild.id).and_then(|m| m.get(id)).map(|u| u.username.clone()).filter(|n| !n.is_empty());
        let (members, roles): (Vec<_>, Vec<_>) = people.into_iter().zip(faces).partition(|(who, _)| who.member);
        let mut row = |(i, (who, face)): (usize, (Entrant, Option<String>))| {
                let mark: AnyElement = match face {
                    Some(url) => ui::Avatar::new(url, ui::AVATAR_MD).flex_none().into_any_element(),
                    None => div().flex_none().text_color(palette::muted(cx)).child(Icon::new(if who.member { Glyph::User } else { Glyph::Shield }).size(ui::ICON_LG)).into_any_element(),
                };
                let (id, member) = (who.id.clone(), who.member);
                let remove = ui::Button::new(SharedString::from(format!("cs-access-x-{id}")))
                    .variant(ui::ButtonVariant::Ghost)
                    .size(ui::ButtonSize::IconXs)
                    .icon(Glyph::X)
                    .disabled(who.fixed.is_some())
                    .tooltip_text(who.fixed.map_or_else(|| format!("Remove {}", who.name), str::to_owned))
                    .on_click(cx.listener(move |this, _, _, cx| this.set_channel_access(&id, member, raw_type, false, cx)));
                let kind = match who.fixed {
                    Some(_) if who.member => "Server Owner".to_owned(),
                    Some(_) => "Administrator".to_owned(),
                    None if who.member => username(&who.id).unwrap_or_else(|| "Member".into()),
                    None => "Role".to_owned(),
                };
                ui::Item::setting(SharedString::from(format!("cs-access-{}", who.id)), i > 0, cx).child(mark).child(ui::line(who.name).flex_1()).child(div().flex_none().text_size(ui::TEXT_XS).text_color(palette::muted(cx)).child(kind)).child(remove).into_any_element()
        };
        let roles: Vec<AnyElement> = roles.into_iter().enumerate().map(&mut row).collect();
        let members: Vec<AnyElement> = members.into_iter().enumerate().map(&mut row).collect();
        let section = |title: &'static str, rows: Vec<AnyElement>, cx: &gpui_kit::App| (!rows.is_empty()).then(|| ui::col().gap_2().child(ui::section_label(title, ui::Heading::Muted, cx)).child(ui::Card::new(cx).children(rows)));
        let (roles, members) = (section("Roles", roles, cx), section("Members", members, cx));
        let title = if raw_type == 4 { "Who can access this category?" } else { "Who can access this channel?" };
        let add = self.target_adder("cs-add-access", "Add members or roles", guild, overwrites, Adds::Access, cx);
        ui::settings_group(title, cx).child(ui::col().gap_4().child(ui::row().child(add)).children(roles).children(members)).into_any_element()
    }

    // Lets a role or member into a private channel, or takes them off its list again.
    pub(super) fn set_channel_access(&mut self, id: &str, member: bool, raw_type: u8, on: bool, cx: &mut Context<Self>) {
        let Some(mut next) = self.channel_settings.as_ref().map(|v| v.draft.overwrites.clone()) else { return };
        set_tri(&mut next, id, member, private_bits(raw_type), if on { ui::Tri::Allow } else { ui::Tri::Inherit });
        if !on {
            next.retain(|o| o.id != id || o.allow | o.deny != 0);
        }
        if !on && self.overwrites_cost_me(&next, VIEW_CHANNEL) {
            return self.alert("Pretty sure you don't want to do this", "This would take the channel away from you as well. Add another of your roles, or yourself, before trying again.", cx);
        }
        self.edit_draft(cx, |d| d.overwrites = next);
    }

    // The private channel being edited, by type; None while it is open to everyone.
    pub(super) fn private_channel_type(&self) -> Option<u8> {
        let view = self.channel_settings.as_ref()?;
        private(&view.draft.overwrites, &view.guild_id).then(|| self.settings_channel().map(|c| c.raw_type)).flatten()
    }
}

#[cfg(debug_assertions)]
impl Waffle {
    // Demo scene: what the picked role can do.
    pub(crate) fn show_channel_effective(&mut self, cx: &mut Context<Self>) {
        self.show_effective(true, cx);
    }

    // Demo scene: the channel shut to all but one role.
    pub(crate) fn demo_channel_private(&mut self, cx: &mut Context<Self>) {
        let Some((raw_type, guild_id)) = self.settings_channel().map(|c| c.raw_type).zip(self.channel_settings.as_ref().map(|v| v.guild_id.clone())) else { return };
        self.edit_draft(cx, |d| set_private(&mut d.overwrites, &guild_id, raw_type, true));
        if let Some(view) = &mut self.channel_settings {
            view.advanced = false;
        }
        self.set_channel_access("r2", false, raw_type, true, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::discord::Role;

    #[test]
    fn every_channel_permission_says_what_it_does() {
        for kind in [0, 2, 4, 13] {
            for (_, perms) in permission_groups(kind) {
                for (bit, name) in perms {
                    assert!(detail_of(*bit).is_some(), "{name} has no description");
                }
            }
        }
    }

    #[test]
    fn only_what_you_had_can_be_lost() {
        assert_eq!(lost(0b11, 0b01, 0b10), 0b10);
        assert_eq!(lost(0b01, 0b00, 0b10), 0);
    }

    #[test]
    fn a_private_list_starts_with_who_always_gets_in() {
        let role = |id: &str, position, permissions| Role { id: id.into(), name: id.into(), position, permissions, ..Default::default() };
        let guild = Guild { id: "g".into(), owner_id: Some("boss".into()), roles: vec![role("g", 0, 0), role("mods", 1, 0), role("admins", 5, perm::ADMINISTRATOR), role("others", 2, 0)], ..Default::default() };
        let allow = |id: &str, member| Overwrite { id: id.into(), member, allow: VIEW_CHANNEL, deny: 0 };
        let list = entrants(&guild, &[allow("mods", false), allow("wren", true), allow("boss", true)], str::to_owned);
        assert_eq!(list.iter().map(|e| (e.id.as_str(), e.fixed.is_some())).collect::<Vec<_>>(), [("boss", true), ("admins", true), ("mods", false), ("wren", false)]);
    }
}
