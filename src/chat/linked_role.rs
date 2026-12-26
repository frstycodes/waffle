// A linked role beside a name, where the channel treats it apart, and the card it opens: the accounts the role asks for.
use gpui_kit::{AnyElement, App, Context, Pixels, Point, ScrollHandle, SharedString, WeakEntity, div, prelude::*, px};

use crate::{
    Waffle,
    channel_settings::Load,
    discord::{Channel, Method, Role, User, VIEW_CHANNEL, perm},
    icons::Glyph,
    joining::linked_roles::{Groups, account_lines, accounts, parse_groups},
    palette,
    server_settings::api::Call,
    ui::{self, Icon},
};

const CARD_WIDTH: f32 = 280.;
const LIST_HEIGHT: f32 = 240.;
// A role's name, before it's cut short.
const NAME_WIDTH: f32 = 160.;

pub(crate) struct OpenLinkedRole {
    guild_id: String,
    role: Role,
    user: User,
    at: Point<Pixels>,
    asked: Load<Groups>,
    scroll: ScrollHandle,
}

// The linked roles `channel` lets in on their own terms, highest first.
pub(super) fn linked_here<'a>(roles: &'a [Role], channel: &Channel) -> Vec<&'a Role> {
    let shut = VIEW_CHANNEL | perm::SEND_MESSAGES;
    let named = |role: &Role| channel.overwrites.iter().any(|o| !o.member && o.id == role.id && o.deny & shut == 0);
    let mut here: Vec<&Role> = roles.iter().filter(|r| r.linked && named(r)).collect();
    here.sort_by_key(|r| std::cmp::Reverse(r.position));
    here
}

pub(super) fn chip(role: &Role, user: &User, message_id: &str, this: WeakEntity<Waffle>, cx: &App) -> AnyElement {
    let ink = if role.color == 0 { palette::muted(cx) } else { palette::data_color(role.color) };
    let (role, user) = (role.clone(), user.clone());
    let name = role.name.clone();
    ui::Button::new(SharedString::from(format!("linked-role-{message_id}")))
        .variant(ui::ButtonVariant::Secondary)
        .size(ui::ButtonSize::Sm)
        .flex_none()
        .tooltip_text("Click to view")
        .child(Icon::new(Glyph::Link).size(ui::ICON_SM).text_color(ink))
        .child(ui::line(name).max_w(px(NAME_WIDTH)))
        .on_click(move |event, _, cx| {
            cx.stop_propagation();
            this.update(cx, |this, cx| this.open_linked_role(role.clone(), user.clone(), event.position(), cx)).ok();
        })
        .into_any_element()
}

fn heading(groups: &Groups) -> &'static str {
    match (groups.len(), groups.first().map_or(0, Vec::len)) {
        (1, 1) => "Has linked the following account:",
        (1, _) => "Has linked all of the following accounts:",
        _ => "Has linked at least one of the following accounts:",
    }
}

impl Waffle {
    pub(crate) fn open_linked_role(&mut self, role: Role, user: User, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(guild_id) = self.guild_id.clone() else { return };
        let call = Call::new(Method::GET, format!("/guilds/{guild_id}/roles/{}/connections/eligibility", role.id), None);
        let id = role.id.clone();
        self.linked_role = Some(OpenLinkedRole { guild_id, role, user, at, asked: Load::Loading, scroll: ScrollHandle::new() });
        self.redraw_overlays(cx);
        self.server_call(call, move |this, result, cx| {
            let Some(open) = this.linked_role.as_mut().filter(|open| open.role.id == id) else { return };
            open.asked = match result {
                Ok(body) => Load::Ready(parse_groups(&body)),
                Err(error) => Load::Failed(error),
            };
            this.redraw_overlays(cx);
        }, cx);
    }

    pub(crate) fn linked_role_overlay(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let open = self.linked_role.as_ref()?;
        let body = match &open.asked {
            Load::Loading => ui::col().gap_2().child(ui::Skeleton::new("linked-role-a").h_3().w_full()).child(ui::Skeleton::new("linked-role-b").h_3().w_3_4()).into_any_element(),
            Load::Failed(error) => {
                let (role, user, at) = (open.role.clone(), open.user.clone(), open.at);
                let retry = ui::Button::retry("linked-role-retry").on_click(cx.listener(move |this, _, _, cx| this.open_linked_role(role.clone(), user.clone(), at, cx)));
                ui::row().gap_3().child(div().flex_1().min_w_0().child(ui::FieldError::new(error.clone(), cx))).child(retry).into_any_element()
            }
            Load::Ready(groups) => {
                // lint-allow(unvirtualized-list): the accounts one role asks for, a handful
                let list = ui::col().id("linked-role-accounts").gap_3().max_h(px(LIST_HEIGHT)).children(accounts(groups).iter().map(|account| account_lines(account, cx)));
                ui::col().gap_3().child(div().text_size(ui::TEXT_SM).text_color(palette::muted(cx)).child(heading(groups))).child(ui::ScrollArea::new(list, &open.scroll)).into_any_element()
            }
        };
        // lint-allow(render-scan): one server found by id, only while this card is open
        let held = self.guilds.iter().find(|g| g.id == open.guild_id).is_some_and(|g| g.my_roles.contains(&open.role.id));
        let (guild_id, user) = (open.guild_id.clone(), open.user.clone());
        let get = (!held).then(|| {
            ui::Button::new("linked-role-get").w_full().justify_center().child("Get Linked Roles").on_click(cx.listener(move |this, _, _, cx| {
                this.linked_role = None;
                this.redraw_overlays(cx);
                this.open_linked_roles(&guild_id, cx);
            }))
        });
        let view = ui::Button::new("linked-role-view").variant(ui::ButtonVariant::Secondary).w_full().justify_center().child("View Connections").on_click(cx.listener(move |this, _, _, cx| {
            this.linked_role = None;
            this.redraw_overlays(cx);
            this.open_full_profile(user.clone(), crate::profile::FullTab::Activity, cx);
        }));
        let card = ui::PopoverContent::new(cx)
            .on_mouse_down(gpui_kit::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(ui::col().w(px(CARD_WIDTH)).p_2().gap_3().child(body).child(ui::col().gap_2().children(get).child(view)));
        Some(crate::overlays::backdrop("linked-role-backdrop", cx).child(ui::Popover::floating_at("linked-role-card", open.at, gpui_kit::Anchor::TopLeft, card)).into_any_element())
    }
}

#[cfg(debug_assertions)]
impl Waffle {
    // Demo scene: the card open on made-up accounts.
    pub(crate) fn demo_linked_role(&mut self, role: Role, user: User, at: Point<Pixels>, asked: &serde_json::Value, cx: &mut Context<Self>) {
        let guild_id = self.guild_id.clone().unwrap_or_default();
        self.linked_role = Some(OpenLinkedRole { guild_id, role, user, at, asked: Load::Ready(parse_groups(asked)), scroll: ScrollHandle::new() });
        self.redraw_overlays(cx);
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::discord::Overwrite;

    #[test]
    fn only_the_roles_this_channel_lets_in() {
        let role = |id: &str, position: i64, linked: bool| Role { id: id.into(), position, linked, ..Default::default() };
        let roles = [role("low", 1, true), role("high", 5, true), role("plain", 9, false), role("shut", 7, true), role("elsewhere", 8, true)];
        let over = |id: &str, deny: u64| Overwrite { id: id.into(), deny, ..Default::default() };
        let mut channel = crate::discord::parse_channel(&json!({ "id": "1", "type": 0, "name": "a" }), "g").expect("a channel");
        channel.overwrites = vec![over("low", 0), over("high", 0), over("plain", 0), over("shut", perm::SEND_MESSAGES)];
        assert_eq!(linked_here(&roles, &channel).iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["high", "low"]);
    }

    #[test]
    fn the_heading_says_how_many_are_needed() {
        let ask = |kind: &str| json!({ "connection_type": kind, "result": true });
        assert_eq!(heading(&parse_groups(&json!([[ask("steam")]]))), "Has linked the following account:");
        assert_eq!(heading(&parse_groups(&json!([[ask("steam"), ask("reddit")]]))), "Has linked all of the following accounts:");
        assert_eq!(heading(&parse_groups(&json!([[ask("steam")], [ask("reddit")]]))), "Has linked at least one of the following accounts:");
    }
}
