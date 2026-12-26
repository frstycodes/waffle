// The server widget: on or off and where its invite leads, then what a website needs to show it.
use gpui_kit::{AnyElement, Context, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window, div, px};

use super::{
    api,
    view::{SELECT_WIDTH, Select},
};
use crate::{Waffle, channel_settings::Load, icons::Glyph, ui};

// The address of the server's widget data, and Discord's own ready-made widget as HTML.
fn json_api(guild_id: &str) -> String {
    format!("https://discord.com/api/guilds/{guild_id}/widget.json")
}

fn premade(guild_id: &str) -> String {
    format!(r#"<iframe src="https://discord.com/widget?id={guild_id}&theme=dark" width="350" height="500" allowtransparency="true" frameborder="0" sandbox="allow-popups allow-popups-to-escape-sandbox allow-same-origin allow-scripts"></iframe>"#)
}

impl Waffle {
    // The widget saves at once: it's a separate endpoint from the server's own settings.
    pub(super) fn ss_widget_group(&self, channels: &[(String, String)], window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let view = self.server_settings.as_ref().expect("server settings are open");
        let card = match &view.widget {
            Load::Loading => ui::Card::new(cx).child(ui::Item::setting("ss-widget-loading", false, cx).child(ui::Skeleton::new("ss-widget-skel").h_3().w(gpui_kit::relative(0.4)))),
            Load::Failed(error) => ui::Card::new(cx).child(ui::Item::setting("ss-widget-error", false, cx).child(ui::settings_text("Couldn't load the widget", Some(error.clone()), cx)).child(ui::Button::retry("ss-widget-retry").on_click(cx.listener(|this, _, _, cx| this.retry_server_page(cx))))),
            Load::Ready((enabled, channel)) => {
                let (enabled, channel) = (*enabled, channel.clone());
                let toggle = {
                    let channel = channel.clone();
                    ui::settings_switch("ss-widget", "Show a widget on your website", "Online members, voice channels and an invite", enabled, false, window, cx).on_click(cx.listener(move |this, _, _, cx| this.set_widget(!enabled, channel.clone(), cx)))
                };
                let mut options = vec![(String::new(), "No invite".to_owned())];
                options.extend(channels.iter().cloned());
                let invite = ui::Item::setting("ss-widget-channel", true, cx).child(ui::settings_text("Invite channel", Some("Where people who join from the widget land"), cx)).child(div().w(px(SELECT_WIDTH)).flex_none().child(self.ss_select(Select::WidgetChannel, &options, channel.as_deref().unwrap_or_default(), cx)));
                ui::Card::new(cx).child(toggle).child(invite).children(self.widget_codes(&view.guild_id, cx))
            }
        };
        ui::settings_group("Server widget", cx).child(card).into_any_element()
    }

    pub(crate) fn set_widget(&mut self, enabled: bool, channel: Option<String>, cx: &mut Context<Self>) {
        let Some(view) = &mut self.server_settings else { return };
        let before = std::mem::replace(&mut view.widget, Load::Ready((enabled, channel.clone())));
        let call = api::edit_widget(&view.guild_id, enabled, channel.as_deref());
        self.settings_call(call, move |this, result, cx| {
            if let Err(error) = result {
                if let Some(view) = &mut this.server_settings {
                    view.widget = before;
                }
                this.show_toast(error, cx);
            }
        }, cx);
        cx.notify(); // lint-allow(global-notify): the server settings window is built by the root render over the columns, so every column's draw reads it
    }

    fn widget_codes(&self, guild_id: &str, cx: &mut Context<Self>) -> Vec<AnyElement> {
        [("id", "Server ID", guild_id.to_owned()), ("json", "JSON API", json_api(guild_id)), ("html", "Premade Widget", premade(guild_id))]
            .into_iter()
            .map(|(key, title, text)| {
                let id = SharedString::from(format!("ss-widget-{key}"));
                let copied = text.clone();
                let copy = ui::Button::new(SharedString::from(format!("{id}-copy"))).variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::IconSm).icon(Glyph::Copy).tooltip_text("Copy").on_click(cx.listener(move |this, _, _, cx| this.copy_text(copied.clone(), cx)));
                ui::Item::setting(id, true, cx).child(ui::settings_text(title, None::<&str>, cx)).child(div().w(px(SELECT_WIDTH)).flex_none().child(ui::line(text).text_size(ui::TEXT_SM).text_color(crate::palette::muted(cx)))).child(copy).into_any_element()
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_website_gets_this_servers_widget() {
        assert_eq!(json_api("7"), "https://discord.com/api/guilds/7/widget.json");
        assert!(premade("7").contains("widget?id=7&theme=dark"));
    }
}
