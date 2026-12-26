// Server settings › Welcome screen: the greeting new members see, with its "Top things to do" channels. Like
// Discord's own page, the description is read-only here (onboarding replaced it), and every change saves at once.
use gpui_kit::{AnyElement, Context, FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, div, img};
use serde_json::{Value, json};

use super::{
    access::Page,
    api::Call,
    view::{failed, loading_rows},
};
use crate::ui::Icon;
use crate::{
    Waffle,
    channel_settings::Load,
    discord::Method,
    icons::Glyph,
    joining::OptionEmoji,
    palette,
    ui::{self, Notice},
};

// The guild feature Discord flips with the Enable button.
const ENABLED_FEATURE: &str = "WELCOME_SCREEN_ENABLED";
// Channels Discord lets the screen recommend.
const CHANNEL_LIMIT: usize = 5;

#[derive(Clone, Debug, PartialEq)]
pub struct WelcomeChannel {
    pub channel_id: String,
    pub description: String,
    pub emoji_id: Option<String>,
    pub emoji_name: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Welcome {
    pub description: String,
    pub channels: Vec<WelcomeChannel>, // lint-allow(unbounded-growth): Discord allows five channels on the screen, and they only leave or reorder here
    pub enabled: bool,
}

impl Welcome {
    // `enabled` is what the guild's features said when the answer carries no flag of its own.
    pub fn parse(v: &Value, enabled: bool) -> Self {
        let channels = v["welcome_channels"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|c| {
                Some(WelcomeChannel {
                    channel_id: c["channel_id"].as_str()?.to_owned(),
                    description: c["description"].as_str().unwrap_or_default().to_owned(),
                    emoji_id: c["emoji_id"].as_str().map(str::to_owned),
                    emoji_name: c["emoji_name"].as_str().map(str::to_owned),
                })
            })
            .take(CHANNEL_LIMIT)
            .collect();
        Welcome { description: v["description"].as_str().unwrap_or_default().to_owned(), channels, enabled: v["enabled"].as_bool().unwrap_or(enabled) }
    }
}

fn channels_body(channels: &[WelcomeChannel]) -> Value {
    let list: Vec<Value> = channels.iter().map(|c| json!({ "channel_id": c.channel_id, "description": c.description, "emoji_id": c.emoji_id, "emoji_name": c.emoji_name })).collect();
    json!(list)
}

// The list with entry `from` moved `by` places, or the list unchanged when it would leave the ends.
fn moved(channels: &[WelcomeChannel], from: usize, by: isize) -> Vec<WelcomeChannel> {
    let mut out = channels.to_vec();
    let Some(to) = from.checked_add_signed(by).filter(|to| *to < out.len() && from < out.len()) else { return out };
    out.swap(from, to);
    out
}

impl Waffle {
    pub(super) fn load_welcome(&mut self, cx: &mut Context<Self>) {
        let Some(view) = self.server_settings.as_ref() else { return };
        let guild_id = view.guild_id.clone();
        let enabled = matches!(&view.info, Load::Ready(info) if info.features.iter().any(|f| f == ENABLED_FEATURE));
        let call = Call::new(Method::GET, format!("/guilds/{guild_id}/welcome-screen"), None);
        self.settings_call(call, move |this, result, _| {
            let loaded = match result {
                Ok(v) => Load::Ready(Welcome::parse(&v, enabled)),
                Err(e) => Load::Failed(e),
            };
            _ = this.lists().map(|l| l.welcome = loaded);
        }, cx);
    }

    pub(super) fn ss_welcome_page(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(view) = self.server_settings.as_ref() else { return Vec::new() };
        let welcome = match &view.lists.welcome {
            Load::Loading => return vec![loading_rows()],
            Load::Failed(e) => return vec![failed("Couldn't load the Welcome Screen", e, cx)],
            Load::Ready(w) => w.clone(),
        };
        let Some(guild) = self.guilds.iter().find(|g| g.id == view.guild_id) else { return Vec::new() };
        let go = ui::Button::new("ss-welcome-onboarding").variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::Sm).child("Open Onboarding").on_click(cx.listener(|this, _, _, cx| this.open_server_page(Page::Onboarding, cx)));
        let notice = ui::Alert::new(
            Notice::Info,
            Glyph::Info,
            "Changes to the Welcome Screen are disabled",
            "The Welcome Screen will still appear for your members. A new and improved version is now available through onboarding, and will replace Welcome Screen if enabled.",
            cx,
        )
        .child(div().flex_none().child(go));

        let (first, second) = match welcome.enabled {
            true => ("Your Welcome Screen is up and running.", "New members will be greeted by this screen when they join!"),
            false => ("Your changes are saved automatically.", "Don't forget to enable when you're finished!"),
        };
        let can_toggle = welcome.enabled || !welcome.channels.is_empty();
        let toggle = ui::Button::new("ss-welcome-toggle")
            .variant(if welcome.enabled { ui::ButtonVariant::Destructive } else { ui::ButtonVariant::Default })
            .size(ui::ButtonSize::Sm)
            .disabled(!can_toggle)
            .child(if welcome.enabled { "Disable" } else { "Enable" })
            .on_click(cx.listener(move |this, _, _, cx| this.set_welcome_enabled(!welcome.enabled, cx)));
        let status = ui::Item::setting("ss-welcome-status", false, cx)
            .child(Icon::new(if welcome.enabled { Glyph::CheckCircle } else { Glyph::Pen }).size(ui::ICON_LG))
            .child(ui::settings_text(first, Some(second), cx))
            .child(toggle);

        let heading = format!("Welcome to {}!", guild.name);
        let about = if welcome.description.is_empty() { "What's this server about? What do people do here?".to_owned() } else { welcome.description.clone() };
        let preview = ui::Card::new(cx).p_4().gap_1().child(div().font_weight(FontWeight::SEMIBOLD).text_color(palette::strong(cx)).child(heading)).child(div().text_color(palette::muted(cx)).child(about));

        let rows: Vec<AnyElement> = welcome.channels.iter().enumerate().map(|(i, c)| self.welcome_row(i, c, welcome.channels.len(), guild.channels.iter().find(|ch| ch.id == c.channel_id).map(|ch| ch.name.clone()), cx)).collect();
        let list = match rows.is_empty() {
            true => ui::settings_caption("No channels are on the Welcome Screen.", cx).into_any_element(),
            false => ui::Card::new(cx).id("ss-welcome-channels").children(rows).into_any_element(),
        };
        vec![
            notice.into_any_element(),
            ui::settings_caption("If enabled, this Welcome Screen appears for new members when they join your server. This screen helps new members discover all the cool things they can do in your server!", cx).into_any_element(),
            ui::Card::new(cx).child(status).into_any_element(),
            preview.into_any_element(),
            ui::settings_group("Top things to do", cx)
                .child(list)
                .child(ui::settings_caption("Select up to 5 recommended channels. We suggest channels where people can interact, like channels for discussions, asking questions, reading news, or selecting roles.", cx))
                .into_any_element(),
        ]
    }

    fn welcome_row(&self, index: usize, channel: &WelcomeChannel, count: usize, name: Option<String>, cx: &mut Context<Self>) -> AnyElement {
        let detail = match name {
            Some(name) => format!("#{name}"),
            None => "This channel is no longer in Welcome Screen because it does not exist or is not viewable by @everyone".to_owned(),
        };
        let step = |id: &'static str, glyph: Glyph, label: &'static str, by: isize, disabled: bool, cx: &mut Context<Self>| {
            ui::Button::new(SharedString::from(format!("{id}-{index}"))).variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::IconSm).icon(glyph).tooltip_text(label).disabled(disabled).on_click(cx.listener(move |this, _, _, cx| this.move_welcome_channel(index, by, cx)))
        };
        let up = step("ss-welcome-up", Glyph::ArrowUp, "Move up", -1, index == 0, cx);
        let down = step("ss-welcome-down", Glyph::ArrowDown, "Move down", 1, index + 1 >= count, cx);
        let remove = ui::Button::new(SharedString::from(format!("ss-welcome-remove-{index}"))).variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::IconSm).icon(Glyph::Trash).tooltip_text("Remove Channel").on_click(cx.listener(move |this, _, _, cx| this.remove_welcome_channel(index, cx)));
        ui::Item::setting(SharedString::from(format!("ss-welcome-{}", channel.channel_id)), index > 0, cx)
            .child(self.welcome_emoji(channel, cx))
            .child(ui::settings_text(channel.description.clone(), Some(detail), cx))
            .child(up)
            .child(down)
            .child(remove)
            .into_any_element()
    }

    fn welcome_emoji(&self, channel: &WelcomeChannel, cx: &mut Context<Self>) -> AnyElement {
        let emoji = OptionEmoji { id: channel.emoji_id.clone(), name: channel.emoji_name.clone(), animated: false };
        let tile = ui::row().size_9().flex_none().justify_center();
        match (emoji.url(), channel.emoji_name.clone()) {
            (Some(url), _) => tile.child(img(url).size_5()),
            (None, Some(name)) => tile.text_size(ui::TEXT_LG).child(name),
            (None, None) => tile.text_color(palette::faint(cx)).child(Icon::new(Glyph::Hashtag).size(ui::ICON_LG)),
        }
        .into_any_element()
    }

    fn set_welcome_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.edit_welcome(|w| w.enabled = enabled, json!({ "enabled": enabled }), Some(enabled), cx);
    }

    fn move_welcome_channel(&mut self, index: usize, by: isize, cx: &mut Context<Self>) {
        let Some(Load::Ready(w)) = self.server_settings.as_ref().map(|v| &v.lists.welcome) else { return };
        let channels = moved(&w.channels, index, by);
        let body = json!({ "welcome_channels": channels_body(&channels) });
        self.edit_welcome(move |w| w.channels = channels, body, None, cx);
    }

    // Taking the last channel off also turns the screen off, as Discord does.
    fn remove_welcome_channel(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(Load::Ready(w)) = self.server_settings.as_ref().map(|v| &v.lists.welcome) else { return };
        let mut channels = w.channels.clone();
        if index >= channels.len() {
            return;
        }
        channels.remove(index);
        let turn_off = channels.is_empty() && w.enabled;
        let body = json!({ "welcome_channels": channels_body(&channels) });
        self.edit_welcome(move |w| w.channels = channels, body, None, cx);
        if turn_off {
            self.set_welcome_enabled(false, cx);
        }
    }

    // Shows the change at once and sends it; a refusal puts the page back as Discord has it. `turned` is the
    // screen's switch, which the server's features carry once Discord has taken it.
    fn edit_welcome(&mut self, change: impl FnOnce(&mut Welcome), body: Value, turned: Option<bool>, cx: &mut Context<Self>) {
        let Some(view) = self.server_settings.as_mut() else { return };
        if let Load::Ready(w) = &mut view.lists.welcome {
            change(w);
        }
        let call = Call::new(Method::PATCH, format!("/guilds/{}/welcome-screen", view.guild_id), Some(body));
        self.settings_call(call, move |this, result, cx| {
            if let (Ok(_), Some(on), Some(Load::Ready(info))) = (&result, turned, this.server_settings.as_mut().map(|v| &mut v.info)) {
                set_enabled(&mut info.features, on);
            }
            if let Err(e) = result {
                this.show_toast(e, cx);
                this.reload_server_page(Page::Welcome, cx);
            }
        }, cx);
    }
}

fn set_enabled(features: &mut Vec<String>, on: bool) {
    features.retain(|f| f != ENABLED_FEATURE);
    if on {
        features.push(ENABLED_FEATURE.to_owned());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_switch_is_one_feature() {
        let mut features = vec!["COMMUNITY".to_owned()];
        set_enabled(&mut features, true);
        set_enabled(&mut features, true);
        assert_eq!(features, ["COMMUNITY", ENABLED_FEATURE]);
        set_enabled(&mut features, false);
        assert_eq!(features, ["COMMUNITY"]);
    }

    fn channel(id: &str) -> WelcomeChannel {
        WelcomeChannel { channel_id: id.into(), description: format!("About {id}"), emoji_id: None, emoji_name: Some("👋".into()) }
    }

    #[test]
    fn parses_the_screen() {
        let v = json!({ "description": "Hi", "welcome_channels": [{ "channel_id": "1", "description": "Rules", "emoji_id": "9", "emoji_name": "waffle" }, { "description": "no channel" }] });
        let w = Welcome::parse(&v, true);
        assert_eq!((w.description.as_str(), w.enabled, w.channels.len()), ("Hi", true, 1));
        assert_eq!(w.channels[0].emoji_id.as_deref(), Some("9"));
        assert!(!Welcome::parse(&json!({ "enabled": false }), true).enabled);
    }

    #[test]
    fn body_keeps_emoji_fields() {
        let body = channels_body(&[channel("1")]);
        assert_eq!(body[0]["channel_id"], "1");
        assert_eq!(body[0]["emoji_name"], "👋");
        assert!(body[0]["emoji_id"].is_null());
    }

    #[test]
    fn moving_swaps_and_stops_at_the_ends() {
        let list = [channel("a"), channel("b"), channel("c")];
        let ids = |l: Vec<WelcomeChannel>| l.into_iter().map(|c| c.channel_id).collect::<Vec<_>>();
        assert_eq!(ids(moved(&list, 0, 1)), ["b", "a", "c"]);
        assert_eq!(ids(moved(&list, 2, 1)), ["a", "b", "c"]);
        assert_eq!(ids(moved(&list, 0, -1)), ["a", "b", "c"]);
        assert_eq!(ids(moved(&list, 9, -1)), ["a", "b", "c"]);
    }
}
