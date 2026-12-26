// Invites: every link to a group you own, how often it was used and when it runs out, each with a revoke.
use gpui_kit::{AnyElement, Context, Div, SharedString, div, prelude::*, px};
use serde_json::Value;

use super::{GroupDialog, LIST_HEIGHT, dialog_head};
use crate::{
    Waffle,
    channel_settings::expires_label,
    discord::Method,
    icons::Glyph,
    palette,
    ui::{self},
};

pub(crate) struct InviteList {
    channel_id: String,
    links: Links,
}

enum Links {
    Loading,
    Failed(SharedString),
    Ready(Vec<GroupInvite>),
}

#[derive(Clone, Debug, PartialEq)]
struct GroupInvite {
    code: String,
    by: String,
    uses: u64,
    expires_at: Option<String>,
}

fn parse(v: &Value) -> Option<GroupInvite> {
    let by = &v["inviter"];
    Some(GroupInvite {
        code: v["code"].as_str()?.to_owned(),
        by: by["global_name"].as_str().or(by["username"].as_str()).unwrap_or_default().to_owned(),
        uses: v["uses"].as_u64().unwrap_or(0),
        expires_at: v["expires_at"].as_str().map(str::to_owned),
    })
}

// "Wren · 3 uses · expires in 5h".
fn detail(invite: &GroupInvite, now: chrono::DateTime<chrono::Utc>) -> String {
    let uses = if invite.uses == 1 { "1 use".to_owned() } else { format!("{} uses", invite.uses) };
    let expires = match expires_label(invite.expires_at.as_deref(), now).as_str() {
        "Never" => "never expires".to_owned(),
        "Expired" => "expired".to_owned(),
        left => format!("expires {left}"),
    };
    [invite.by.as_str(), &uses, &expires].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ")
}

impl Waffle {
    pub(crate) fn open_group_invites(&mut self, channel_id: String, cx: &mut Context<Self>) {
        self.menu = None;
        self.group_dialog = Some(GroupDialog::Invites(InviteList { channel_id: channel_id.clone(), links: Links::Loading }));
        self.redraw_overlays(cx);
        let Some(client) = self.client.clone() else { return };
        cx.spawn(async move |this, cx| {
            let result = client.call(Method::GET, format!("/channels/{channel_id}/invites"), None).await;
            this.update(cx, |this, cx| {
                let Some(list) = this.invite_list_mut().filter(|l| l.channel_id == channel_id) else { return };
                list.links = match result {
                    Ok(body) => Links::Ready(body.as_array().into_iter().flatten().filter_map(parse).collect()),
                    Err(error) => Links::Failed(error.into()),
                };
                this.redraw_overlays(cx);
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): ends itself once its request resolves, and holds only a weak handle
    }

    fn invite_list_mut(&mut self) -> Option<&mut InviteList> {
        match &mut self.group_dialog {
            Some(GroupDialog::Invites(list)) => Some(list),
            _ => None,
        }
    }

    fn revoke_group_invite(&mut self, code: String, cx: &mut Context<Self>) {
        let Some(list) = self.invite_list_mut() else { return };
        let channel_id = list.channel_id.clone();
        let Links::Ready(links) = &mut list.links else { return };
        let Some(at) = links.iter().position(|l| l.code == code) else { return };
        let gone = links.remove(at);
        let put_back = move |this: &mut Waffle, cx: &mut Context<Waffle>| {
            if let Some(InviteList { links: Links::Ready(links), .. }) = this.invite_list_mut().filter(|l| l.channel_id == channel_id) {
                links.insert(at.min(links.len()), gone);
            }
            this.redraw_overlays(cx);
        };
        self.rest_optimistic(Method::DELETE, format!("/invites/{code}"), None, |_, _| {}, put_back, cx);
        self.redraw_overlays(cx);
    }

    pub(super) fn group_invites_body(&self, list: &InviteList, cx: &mut Context<Self>) -> Div {
        let quiet = |text: &'static str, cx: &Context<Self>| div().py_4().text_color(palette::muted(cx)).child(text).into_any_element();
        let body: AnyElement = match &list.links {
            Links::Loading => ui::row().py_4().justify_center().child(ui::Spinner::new("group-invites-loading", palette::faint(cx), 16.)).into_any_element(),
            Links::Failed(error) => {
                let id = list.channel_id.clone();
                ui::Alert::load_failed("Couldn't load invites", error.clone(), cx).child(ui::Button::retry("group-invites-retry").on_click(cx.listener(move |this, _, _, cx| this.open_group_invites(id.clone(), cx)))).into_any_element()
            }
            Links::Ready(links) if links.is_empty() => quiet("No invites yet!", cx),
            Links::Ready(links) => {
                let now = chrono::Utc::now();
                // lint-allow(unvirtualized-list): the live links of a ten-person group, a handful
                ui::ScrollArea::fading("group-invites-list", ui::col().gap_0p5().max_h(px(LIST_HEIGHT)).children(links.iter().map(|link| invite_row(link, now, cx))), ui::theme::popover(cx)).into_any_element()
            }
        };
        ui::DialogContent::new().child(dialog_head("Invites", None, cx)).child(body)
    }
}

fn invite_row(link: &GroupInvite, now: chrono::DateTime<chrono::Utc>, cx: &mut Context<Waffle>) -> AnyElement {
    let (copy, revoke) = (link.code.clone(), link.code.clone());
    let button = |name: &str, glyph: Glyph, tip: &'static str| ui::Button::new(SharedString::from(format!("group-invite-{name}-{}", link.code))).variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::IconSm).icon(glyph).tooltip_text(tip);
    ui::Item::new(SharedString::from(format!("group-invite-{}", link.code)), format!("discord.gg/{}", link.code), cx)
        .subtitle(detail(link, now))
        .trailing(button("copy", Glyph::Copy, "Copy Link").on_click(cx.listener(move |this, _, _, cx| this.copy_text(format!("https://discord.gg/{copy}"), cx))))
        .trailing(button("revoke", Glyph::Trash, "Revoke").danger().on_click(cx.listener(move |this, _, _, cx| this.revoke_group_invite(revoke.clone(), cx))))
        .into_any_element()
}

#[cfg(debug_assertions)]
impl Waffle {
    pub(crate) fn demo_group_invites(&mut self, channel_id: String, cx: &mut Context<Self>) {
        let soon = (chrono::Utc::now() + chrono::Duration::hours(5) + chrono::Duration::minutes(5)).to_rfc3339();
        let link = |code: &str, by: &str, uses, expires_at| GroupInvite { code: code.into(), by: by.into(), uses, expires_at };
        let links = vec![link("wafflehouse", "Wren", 3, Some(soon)), link("q7Kd2", "Featherstonehaugh Bartholomew the Third of Many Names", 1, None)];
        self.group_dialog = Some(GroupDialog::Invites(InviteList { channel_id, links: Links::Ready(links) }));
        self.redraw_overlays(cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_says_who_made_it_its_uses_and_its_end() {
        let now = chrono::DateTime::parse_from_rfc3339("2026-01-01T00:00:00Z").unwrap().with_timezone(&chrono::Utc);
        let link = parse(&serde_json::json!({ "code": "abc", "uses": 2, "expires_at": "2026-01-01T05:30:00Z", "inviter": { "username": "wren", "global_name": "Wren" } })).unwrap();
        assert_eq!(detail(&link, now), "Wren · 2 uses · expires in 5h");
        assert_eq!(detail(&GroupInvite { uses: 1, expires_at: None, ..link }, now), "Wren · 1 use · never expires");
    }
}
