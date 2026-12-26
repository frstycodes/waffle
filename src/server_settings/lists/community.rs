// The Community overview: turning it on, then its channels, language, and turning it off again.
use gpui_kit::{AnyElement, Context, InteractiveElement, IntoElement, ParentElement, Styled, StatefulInteractiveElement, Window, div, px};

use super::api;
use crate::{
    Waffle,
    channel_settings::Load,
    discord::ChannelKind,
    server_settings::view::SELECT_WIDTH,
    ui,
};

// The languages a server can say it speaks, by Discord's locale codes.
const LOCALES: [(&str, &str); 32] = [
    ("en-US", "English, US"),
    ("en-GB", "English, UK"),
    ("bg", "Български"),
    ("zh-CN", "中文"),
    ("zh-TW", "繁體中文"),
    ("hr", "Hrvatski"),
    ("cs", "Čeština"),
    ("da", "Dansk"),
    ("nl", "Nederlands"),
    ("fi", "Suomi"),
    ("fr", "Français"),
    ("de", "Deutsch"),
    ("el", "Ελληνικά"),
    ("hi", "हिन्दी"),
    ("hu", "Magyar"),
    ("id", "Bahasa Indonesia"),
    ("it", "Italiano"),
    ("ja", "日本語"),
    ("ko", "한국어"),
    ("lt", "Lietuviškai"),
    ("no", "Norsk"),
    ("pl", "Polski"),
    ("pt-BR", "Português do Brasil"),
    ("ro", "Română"),
    ("ru", "Русский"),
    ("es-ES", "Español"),
    ("es-419", "Español, LATAM"),
    ("sv-SE", "Svenska"),
    ("th", "ไทย"),
    ("tr", "Türkçe"),
    ("uk", "Українська"),
    ("vi", "Tiếng Việt"),
];

impl Waffle {
    pub(super) fn ss_community_page(&mut self, _: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(view) = self.server_settings.as_ref() else { return Vec::new() };
        let guild_id = view.guild_id.clone();
        let Load::Ready(info) = &view.info else { return Vec::new() };
        if !info.features.iter().any(|f| f == "COMMUNITY") {
            let about = "Community Servers are larger spaces built around shared interests. Enabling Community requires setting up safety settings, an Updates channel, and moderation settings.";
            let mut out = vec![ui::Card::new(cx).id("ss-community").child(ui::Item::setting("ss-community-head", false, cx).child(ui::settings_text("Are you building a community?", Some(about), cx))).into_any_element()];
            out.push(self.ss_enable_community(&guild_id, cx));
            return out;
        }
        let (draft, discovery) = (view.draft.clone(), guild_id.clone());
        let channels = self.text_channels(&guild_id, ChannelKind::Text);
        let mut safety = vec![(String::new(), "None".to_owned())];
        safety.extend(channels.iter().cloned());
        let locales: Vec<(String, String)> = LOCALES.map(|(id, name)| (id.to_owned(), name.to_owned())).to_vec();
        let chosen = |id: &Option<String>| id.clone().unwrap_or_default();
        let rules = self.ss_picker("community-rules", &channels, &chosen(&draft.rules_channel_id), "Pick a channel", |this, id, cx| this.edit_server_draft(cx, |d| d.rules_channel_id = Some(id)), cx);
        let updates = self.ss_picker("community-updates", &channels, &chosen(&draft.updates_channel_id), "Pick a channel", |this, id, cx| this.edit_server_draft(cx, |d| d.updates_channel_id = Some(id)), cx);
        let alerts = self.ss_picker("community-safety", &safety, &chosen(&draft.safety_alerts_channel_id), "None", |this, id, cx| this.edit_server_draft(cx, |d| d.safety_alerts_channel_id = (!id.is_empty()).then_some(id)), cx);
        let locale = self.ss_picker("community-locale", &locales, draft.preferred_locale.as_deref().unwrap_or("en-US"), "English, US", |this, id, cx| this.edit_server_draft(cx, |d| d.preferred_locale = Some(id)), cx);
        let row = |id: &'static str, title: &'static str, detail: &'static str, picker: AnyElement, line: bool, cx: &Context<Self>| ui::Item::setting(id, line, cx).child(ui::settings_text(title, Some(detail), cx)).child(div().w(px(SELECT_WIDTH)).flex_none().child(picker));
        let picks = ui::Card::new(cx)
            .id("ss-community")
            .child(row("ss-rules", "Rules channel", "Where members read the rules", rules, false, cx))
            .child(row("ss-updates", "Community updates channel", "Where Discord sends notices to moderators", updates, true, cx))
            .child(row("ss-safety-alerts", "Safety notifications channel", "Where raid and spam alerts arrive", alerts, true, cx));
        let language = ui::Card::new(cx).child(row("ss-locale", "Primary language", "What Discord writes its notices to moderators in", locale, false, cx));
        let disable = ui::Button::new("ss-community-disable").variant(ui::ButtonVariant::Destructive).child("Disable Community").on_click(cx.listener(move |this, _, _, cx| {
            let guild_id = guild_id.clone();
            this.confirm_delete("Are you sure you want to disable Community?", "This will remove specific features for Community Servers, like Server Discovery and Server Insights.", "Disable Community", move |this, _, cx| this.disable_community(guild_id.clone(), cx), cx);
        }));
        vec![
            ui::settings_group("Channels", cx).child(picks).into_any_element(),
            ui::settings_group("Language", cx).child(language).into_any_element(),
            self.discovery_row(&discovery, cx),
            ui::Card::new(cx).child(ui::Item::setting("ss-community-off", false, cx).child(ui::settings_text("Disable Community", Some("Onboarding, insights and Discovery switch off."), cx)).child(disable)).into_any_element(),
        ]
    }

    fn disable_community(&mut self, guild_id: String, cx: &mut Context<Self>) {
        let Some(guild) = self.guilds.iter().find(|g| g.id == guild_id) else { return };
        self.server_call(api::disable_community(&guild_id, &guild.features), move |this, result, cx| match result {
            Ok(body) => this.guild_answered(&guild_id, &body, cx),
            Err(error) => this.show_toast(error, cx),
        }, cx);
    }
}
