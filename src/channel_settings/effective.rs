// What a role or member can really do here, and which role or permission override decides it.
use super::*;
use crate::discord::{Guild, VIEW_CHANNEL};

// Whoever has the last word on one permission.
#[derive(Debug, PartialEq)]
enum Decider {
    Owner,
    Administrator(Vec<String>),
    // Roles whose server-wide permissions give it.
    Roles(Vec<String>),
    // No role gives it and nothing here does.
    Nobody,
    EveryoneHere,
    // Overrides of roles they hold; an allow on any beats a deny on the others.
    RolesHere { by: Vec<String>, beats: Vec<String> },
    MemberHere,
    // Without View Channel nothing else counts.
    Hidden,
}

// The answer for `bit`, in the order Discord works it out: server roles, then @everyone's override, then all the
// held roles' overrides together, then the member's own.
fn decide(guild: &Guild, overwrites: &[Overwrite], user: Option<&str>, held: &[String], bit: u64) -> (bool, Decider) {
    if user.is_some() && guild.owner_id.as_deref() == user {
        return (true, Decider::Owner);
    }
    let holds = |id: &str| id == guild.id || held.iter().any(|h| h == id);
    let giving = |bits: u64| guild.roles.iter().filter(|r| holds(&r.id) && r.permissions & bits != 0).map(|r| r.id.clone()).collect::<Vec<_>>();
    let admins = giving(perm::ADMINISTRATOR);
    if !admins.is_empty() {
        return (true, Decider::Administrator(admins));
    }
    if bit != VIEW_CHANNEL && !decide(guild, overwrites, user, held, VIEW_CHANNEL).0 {
        return (false, Decider::Hidden);
    }
    if let Some(own) = overwrites.iter().find(|o| o.member && Some(o.id.as_str()) == user && (o.allow | o.deny) & bit != 0) {
        return (own.allow & bit != 0, Decider::MemberHere);
    }
    let here = |bits: fn(&Overwrite) -> u64| overwrites.iter().filter(|o| !o.member && o.id != guild.id && holds(&o.id) && bits(o) & bit != 0).map(|o| o.id.clone()).collect::<Vec<_>>();
    let (allow, deny) = (here(|o| o.allow), here(|o| o.deny));
    if !allow.is_empty() {
        return (true, Decider::RolesHere { by: allow, beats: deny });
    }
    if !deny.is_empty() {
        return (false, Decider::RolesHere { by: deny, beats: Vec::new() });
    }
    if let Some(everyone) = overwrites.iter().find(|o| o.id == guild.id && (o.allow | o.deny) & bit != 0) {
        return (everyone.allow & bit != 0, Decider::EveryoneHere);
    }
    let roles = giving(bit);
    if roles.is_empty() { (false, Decider::Nobody) } else { (true, Decider::Roles(roles)) }
}

fn names(guild: &Guild, ids: &[String]) -> String {
    let named: Vec<&str> = ids.iter().map(|id| guild.roles.iter().find(|r| &r.id == id).map_or("a deleted role", |r| r.name.as_str())).collect();
    named.join(", ")
}

fn why(guild: &Guild, on: bool, decider: &Decider) -> String {
    match decider {
        Decider::Owner => "Owns the server.".into(),
        Decider::Administrator(roles) => format!("Administrator, from {}. Overrides here don't apply.", names(guild, roles)),
        Decider::Roles(roles) => format!("From the server permissions of {}.", names(guild, roles)),
        Decider::Nobody => "None of their roles give it.".into(),
        Decider::EveryoneHere => format!("{} here for @everyone.", if on { "Allowed" } else { "Denied" }),
        Decider::RolesHere { by, beats } if !beats.is_empty() => format!("Allowed here for {}, which beats the deny for {}.", names(guild, by), names(guild, beats)),
        Decider::RolesHere { by, .. } => format!("{} here for {}.", if on { "Allowed" } else { "Denied" }, names(guild, by)),
        Decider::MemberHere => format!("{} here for this member.", if on { "Allowed" } else { "Denied" }),
        Decider::Hidden => "They can't view this channel.".into(),
    }
}

impl Waffle {
    // The permission list as it works out for `target`, unsaved edits included.
    pub(super) fn effective_groups(&self, guild: &Guild, channel: &Channel, overwrites: &[Overwrite], target: &Overwrite, query: &str, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let known = if target.member { self.members.read(cx).roles.get(&guild.id).and_then(|m| m.get(&target.id)).cloned() } else { Some(vec![target.id.clone()]) };
        let mine = target.member && target.id == self.my_id();
        let Some(held) = known.or_else(|| mine.then(|| guild.my_roles.clone())) else {
            return vec![ui::settings_caption("Waffle hasn't seen this member's roles yet. Open their profile, then come back.", cx).into_any_element()];
        };
        let user = target.member.then_some(target.id.as_str());
        permission_groups(channel.raw_type)
            .into_iter()
            .filter_map(|(title, perms)| {
                let shown: Vec<(u64, &'static str)> = perms.iter().copied().filter(|(_, label)| query.is_empty() || label.to_lowercase().contains(query)).collect();
                if shown.is_empty() {
                    return None;
                }
                let rows = shown.into_iter().enumerate().map(|(i, (bit, label))| {
                    let (on, decider) = decide(guild, overwrites, user, &held, bit);
                    let (glyph, ink) = if on { (Glyph::Checkmark, palette::status_in(crate::discord::Status::Online, cx)) } else { (Glyph::X, palette::danger_ink(cx)) };
                    ui::Item::setting(SharedString::from(format!("cs-effective-{title}-{bit}")), i > 0, cx).child(ui::settings_text(label, Some(why(guild, on, &decider)), cx)).child(div().flex_none().text_color(ink).child(Icon::new(glyph).size(ui::ICON_LG)))
                });
                Some(ui::settings_group(title, cx).child(ui::Card::new(cx).children(rows)).into_any_element())
            })
            .collect()
    }

    pub(super) fn effective_tabs(&self, on: bool, cx: &mut Context<Self>) -> AnyElement {
        let this = cx.entity();
        ui::ToggleGroup::new("cs-perm-view")
            .items(&["Permissions", "What they can do"].map(ui::Tab::new))
            .value(usize::from(on))
            .on_value_change(move |i, _, cx| this.update(cx, |this, cx| this.show_effective(i == 1, cx)))
            .into_any_element()
    }

    pub(super) fn show_effective(&mut self, on: bool, cx: &mut Context<Self>) {
        if let Some(view) = &mut self.channel_settings {
            view.effective = on;
        }
        cx.notify(); // lint-allow(global-notify): the dialog is built by render_root, not by a column
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::discord::Role;

    const SEND: u64 = 1 << 11;

    fn guild(everyone: u64) -> Guild {
        let role = |id: &str, permissions| Role { id: id.into(), name: id.into(), permissions, ..Default::default() };
        Guild { id: "g".into(), owner_id: Some("boss".into()), roles: vec![role("g", everyone), role("low", 0), role("high", 0), role("admins", perm::ADMINISTRATOR)], ..Default::default() }
    }

    fn over(id: &str, member: bool, allow: u64, deny: u64) -> Overwrite {
        Overwrite { id: id.into(), member, allow, deny }
    }

    #[test]
    fn an_allow_on_any_role_beats_a_deny_on_a_higher_one() {
        let guild = guild(VIEW_CHANNEL);
        let list = [over("high", false, 0, SEND), over("low", false, SEND, 0)];
        let (on, decider) = decide(&guild, &list, Some("u"), &["low".into(), "high".into()], SEND);
        assert!(on);
        assert_eq!(why(&guild, on, &decider), "Allowed here for low, which beats the deny for high.");
    }

    #[test]
    fn the_answer_matches_the_permission_check() {
        let guild = guild(VIEW_CHANNEL | SEND);
        let mut channel = crate::discord::parse_channel(&json!({ "id": "c", "type": 0, "name": "c" }), "g").unwrap();
        for list in [vec![], vec![over("g", false, 0, SEND)], vec![over("g", false, 0, SEND), over("low", false, SEND, 0)], vec![over("low", false, SEND, 0), over("u", true, 0, SEND)]] {
            channel.overwrites = list.clone();
            for held in [vec![], vec!["low".to_owned()], vec!["admins".to_owned()]] {
                let real = guild.channel_permissions_with("u", &held, &channel) & SEND != 0;
                assert_eq!(decide(&guild, &list, Some("u"), &held, SEND).0, real, "{list:?} {held:?}");
            }
        }
    }

    #[test]
    fn nothing_counts_in_a_channel_they_cant_see() {
        assert_eq!(decide(&guild(SEND), &[], Some("u"), &[], SEND), (false, Decider::Hidden));
        assert_eq!(decide(&guild(0), &[], Some("boss"), &[], SEND), (true, Decider::Owner));
    }
}
