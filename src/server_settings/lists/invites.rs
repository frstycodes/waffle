// The Invites page: every link with who made it, its uses and when it ends, a new one, and pausing them all.
use gpui_kit::{AnyElement, Context, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window, div};

use super::{api, name_of};
use crate::{
    Waffle,
    channel_settings::{Load, expires_label, expiry_clock},
    discord::avatar_url,
    icons::Glyph,
    palette, security_actions,
    server_settings::view::{failed, loading_rows},
    ui::{self, Col, Icon, Notice},
};
use serde_json::Value;

const COLS: [Col; 5] = [Col::Grow { weight: 2., min: 180. }, Col::Grow { weight: 1., min: 110. }, Col::Fixed(80.), Col::Fixed(96.), Col::Fixed(64.)];
const PAUSED: &str = "INVITES_DISABLED";

#[derive(Clone, Debug, PartialEq)]
pub struct Invite {
    pub code: String,
    pub inviter: String,
    pub avatar: Option<String>,
    pub channel: String,
    pub roles: Vec<String>,
    pub uses: u64,
    pub max_uses: u64,
    pub expires_at: Option<String>,
}

pub fn parse_invite(v: &Value) -> Option<Invite> {
    let by = &v["inviter"];
    Some(Invite {
        code: v["code"].as_str()?.to_owned(),
        inviter: name_of(by).unwrap_or_else(|| "Unknown".into()),
        avatar: by["avatar"].as_str().zip(by["id"].as_str()).map(|(hash, id)| avatar_url(id, Some(hash))),
        channel: v["channel"]["name"].as_str().map(|n| format!("#{n}")).unwrap_or_default(),
        roles: v["roles"].as_array().into_iter().flatten().filter_map(|r| r["name"].as_str().map(str::to_owned)).collect(),
        uses: v["uses"].as_u64().unwrap_or(0),
        max_uses: v["max_uses"].as_u64().unwrap_or(0),
        expires_at: v["expires_at"].as_str().map(str::to_owned),
    })
}

// "12 / 25", or just the count on a link with no limit.
fn uses_label(uses: u64, max: u64) -> String {
    if max == 0 { uses.to_string() } else { format!("{uses} / {max}") }
}

impl Waffle {
    pub(super) fn ss_invites_page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(view) = self.server_settings.as_ref() else { return Vec::new() };
        let guild_id = view.guild_id.clone();
        let mut out = vec![self.invites_head(&guild_id, cx)];
        out.extend(self.invites_paused_note(&guild_id, cx));
        let Some(view) = self.server_settings.as_ref() else { return out };
        out.push(match &view.lists.invites {
            Load::Loading => loading_rows(),
            Load::Failed(error) => failed("Couldn't load invites", error, cx),
            Load::Ready(list) if list.is_empty() => ui::Empty::new("ss-invites-empty", crate::mascot::Mood::Idle, "No Invites Yet", "Create an invite link anyone can use to join, or invite friends directly.", cx).into_any_element(),
            Load::Ready(list) => self.invites_table(&list.clone(), window, cx),
        });
        out
    }

    fn invites_head(&self, guild_id: &str, cx: &mut Context<Self>) -> AnyElement {
        // lint-allow(render-scan): one lookup of the open server per redraw, only while its settings page is open
        let off = self.guilds.iter().any(|g| g.id == guild_id && g.has_feature(PAUSED));
        let (make, pause) = (guild_id.to_owned(), guild_id.to_owned());
        let create = ui::Button::new("ss-invite-new").disabled(off).child(Icon::new(Glyph::Plus).size(ui::ICON_MD)).child("Create Invite Link").on_click(cx.listener(move |this, _, window, cx| this.open_invite_dialog(make.clone(), String::new(), window, cx)));
        let toggle = ui::Button::new("ss-invites-pause").variant(ui::ButtonVariant::Secondary).child(if off { "Enable Invites" } else { "Pause Invites" }).on_click(cx.listener(move |this, _, _, cx| {
            let guild_id = pause.clone();
            if off {
                return this.set_guild_feature(guild_id, PAUSED, false, cx);
            }
            this.confirm("Pause Invites", "Invite links, embeds, and vanity urls will still be visible, but new users will no longer be able to join this server.", "Pause Invites", move |this, _, cx| this.set_guild_feature(guild_id.clone(), PAUSED, true, cx), cx);
        }));
        ui::row().justify_end().gap_2().child(toggle).child(create).into_any_element()
    }

    // Paused for good (INVITES_DISABLED), or for a while from Security Actions.
    fn invites_paused_note(&self, guild_id: &str, cx: &mut Context<Self>) -> Option<AnyElement> {
        // lint-allow(render-scan): one lookup of the open server per redraw, only while its settings page is open
        if self.guilds.iter().any(|g| g.id == guild_id && g.has_feature(PAUSED)) {
            return Some(ui::Alert::new(Notice::Warning, Glyph::Pause, "Invites are paused", "Nobody can join until you enable them again.", cx).into_any_element());
        }
        let now = chrono::Utc::now();
        let incidents = self.incidents(guild_id);
        let until = incidents.invites_until.filter(|t| *t > now)?;
        let guild_id = guild_id.to_owned();
        let resume = ui::Button::new("ss-invites-resume").variant(ui::ButtonVariant::Secondary).child("Resume Invites").on_click(cx.listener(move |this, _, _, cx| {
            let gid = guild_id.clone();
            let current = this.incidents(&gid);
            this.settings_call(security_actions::pause_invites(&gid, chrono::Utc::now(), &current, None), move |this, result, cx| match result {
                Ok(_) => this.incidents_changed(&gid, security_actions::Incidents { invites_until: None, ..this.incidents(&gid) }),
                Err(error) => this.show_toast(error, cx),
            }, cx);
        }));
        let left = expires_label(Some(&until.to_rfc3339()), now);
        Some(ui::Alert::with_actions(Notice::Warning, Glyph::Pause, "Invites are paused", format!("Security Actions resumes them {left}."), ui::row().justify_end().child(resume), cx).into_any_element())
    }

    fn invites_table(&self, invites: &[Invite], window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let head = ui::Table::head(&COLS, ["Inviter", "Invite Code", "Uses", "Expires", ""].map(|t| div().child(t).into_any_element()), cx);
        let rows: Vec<AnyElement> = invites
            .iter()
            .map(|invite| {
                let face: AnyElement = match &invite.avatar {
                    Some(url) => ui::Avatar::new(url.clone(), ui::AVATAR_LG).flex_none().into_any_element(),
                    None => ui::AvatarFallback::new(&invite.inviter, ui::AVATAR_LG).flex_none().into_any_element(),
                };
                let detail = if invite.roles.is_empty() { invite.channel.clone() } else { format!("{} · {}", invite.channel, invite.roles.join(", ")) };
                let who = ui::row().gap_2().w_full().child(face).child(
                    ui::col()
                        .flex_1()
                        .child(ui::line(invite.inviter.clone()).text_color(palette::strong(cx)))
                        .child(ui::truncating(format!("ss-invite-in-{}", invite.code), detail).text_size(ui::TEXT_XS).text_color(palette::muted(cx))),
                );
                let link = format!("https://discord.gg/{}", invite.code);
                let copy = ui::Button::new(SharedString::from(format!("ss-invite-copy-{}", invite.code))).variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::IconXs).icon(Glyph::Copy).tooltip_text("Copy link").on_click(cx.listener(move |this, _, _, cx| this.copy_text(link.clone(), cx)));
                let code = invite.code.clone();
                let revoke = ui::Button::new(SharedString::from(format!("ss-invite-revoke-{}", invite.code))).variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::IconXs).icon(Glyph::X).tooltip_text("Revoke").on_click(cx.listener(move |this, _, _, cx| {
                    let code = code.clone();
                    this.revoke_server_invite(code, cx);
                }));
                let group = SharedString::from(format!("ss-invite-row-{}", invite.code));
                let actions = ui::row().gap_1().invisible().group_hover(group.clone(), |d| d.visible()).child(copy).child(revoke);
                let cells = [
                    who.into_any_element(),
                    ui::truncating(format!("ss-invite-code-{}", invite.code), crate::streamer_mode::invite_code(&invite.code).to_owned()).into_any_element(),
                    div().child(uses_label(invite.uses, invite.max_uses)).into_any_element(),
                    div().text_color(palette::muted(cx)).child(expiry_clock(&invite.code, invite.expires_at.as_deref(), window, cx)).into_any_element(),
                    actions.into_any_element(),
                ];
                ui::Table::row(SharedString::from(format!("ss-invite-{}", invite.code)), &COLS, cells, cx).group(group).into_any_element()
            })
            .collect();
        ui::Table::new("ss-invites", ui::table_min_width(&COLS), head, rows, cx).into_any_element()
    }

    // Gone from the list at once; back where it was when Discord refuses.
    fn revoke_server_invite(&mut self, code: String, cx: &mut Context<Self>) {
        let Some(Load::Ready(list)) = self.lists().map(|l| &mut l.invites) else { return };
        let Some(at) = list.iter().position(|i| i.code == code) else { return };
        let invite = list.remove(at);
        cx.notify(); // lint-allow(global-notify): the server settings window is built by the root render over the columns, so every column's draw reads it
        self.settings_call(api::revoke_invite(&code), move |this, result, cx| {
            let Err(error) = result else { return };
            if let Some(Load::Ready(list)) = this.lists().map(|l| &mut l.invites) {
                list.insert(at.min(list.len()), invite);
            }
            this.show_toast(error, cx);
        }, cx);
    }

    // Turns one of the server's switches (a feature flag) on or off. Discord takes the whole list, so it is
    // read from the newest one here.
    pub(crate) fn set_guild_feature(&mut self, guild_id: String, feature: &'static str, on: bool, cx: &mut Context<Self>) {
        let Some(guild) = self.guilds.iter().find(|g| g.id == guild_id) else { return };
        let call = api::set_feature(&guild_id, &guild.features, feature, on);
        self.server_call(call, move |this, result, cx| match result {
            Ok(body) => this.guild_answered(&guild_id, &body, cx),
            Err(error) => this.show_toast(error, cx),
        }, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn an_invite_reads_who_where_and_for_which_roles() {
        let invite = parse_invite(&json!({ "code": "abc", "inviter": { "id": "1", "username": "wren" }, "channel": { "name": "general" }, "uses": 3, "max_uses": 10, "roles": [{ "id": "9", "name": "Artists" }] })).unwrap();
        assert_eq!((invite.inviter.as_str(), invite.channel.as_str(), invite.roles.as_slice()), ("wren", "#general", ["Artists".to_owned()].as_slice()));
        assert_eq!((uses_label(3, 10), uses_label(3, 0)), ("3 / 10".into(), "3".into()));
        assert_eq!(parse_invite(&json!({})), None);
    }
}
