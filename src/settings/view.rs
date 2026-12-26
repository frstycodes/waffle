// What the registry draws: the groups of rows for its own settings, the search results that stand in for
// the nav while you type, and the jump from a result to its row.
use std::time::Duration;

use gpui_kit::{AnyElement, App, Context, InteractiveElement, IntoElement, KeyDownEvent, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window, div};
use serde_json::json;

use super::{
    RoleStyle, Section, Spoilers,
    proto::picks::Pick,
    registry::{self, Choice, Control, Setting, Toggle},
};
use super::{ThemePref, extras::{BarButton, OfficialStyle, Own, PickerFormat}};
use crate::ui::Icon;
use crate::{
    Waffle,
    game_overlay::{Corner, RosterView},
    icons::Glyph,
    palette, ui,
};

// How long a jumped-to row keeps its highlight.
const HIGHLIGHT_FOR: Duration = Duration::from_millis(1600);

impl Waffle {
    // A section per group on `page` whose rows the registry draws (no `Custom` setting in it).
    pub(super) fn registry_sections(&mut self, page: super::Page, window: &mut Window, cx: &mut Context<Self>) -> Vec<Section> {
        let mut out = Vec::new();
        for group in registry::groups(registry::SETTINGS, page) {
            let settings: Vec<&'static Setting> = registry::SETTINGS.iter().filter(|s| s.page == page && s.group == group).collect();
            if settings.iter().any(|s| s.control == Control::Custom) {
                continue;
            }
            let mut card = ui::Card::new(cx);
            for (i, setting) in settings.iter().enumerate() {
                card = match setting.control {
                    Control::Choice(choice) => card.child(self.choice_rows(setting, choice, cx)),
                    _ => card.child(self.registry_row(setting, i > 0, window, cx)),
                };
            }
            let caption = match settings.first().map(|s| s.control) {
                Some(Control::Choice(_)) => settings[0].caption,
                Some(Control::Link(url)) if url.starts_with("https://discord.com") => Some("These open Discord in your browser."),
                _ => None,
            };
            out.push(Section::keyed(group, ui::settings_group(group, cx).child(card).children(caption.map(|c| ui::settings_caption(c, cx)))));
        }
        out
    }

    pub(super) fn registry_row(&self, setting: &'static Setting, line: bool, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if let Control::Switch(toggle) = setting.control {
            return self.toggle_row(setting, toggle, line, window, cx);
        }
        let row = ui::Item::setting(setting.id, line, cx).child(ui::settings_text(setting.title, setting.caption, cx));
        match setting.control {
            Control::Link(url) => ui::settings_choice(row, cx)
                .child(div().text_color(palette::faint(cx)).child(Icon::new(Glyph::ChevronRight).size(ui::ICON_MD)))
                .on_click(move |_, _, cx: &mut App| cx.open_url(url))
                .into_any_element(),
            Control::Switch(_) | Control::Choice(_) | Control::Custom => row.into_any_element(),
        }
    }

    // A switch row bound to `toggle`, for registry switches and the custom rows that hold one. A blocked
    // one dims its switch and says why under its title.
    pub(super) fn toggle_row(&self, setting: &'static Setting, toggle: Toggle, line: bool, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let blocked = self.toggle_blocked(toggle);
        let row = ui::Item::setting(setting.id, line, cx).child(ui::settings_text(setting.title, blocked.or(setting.caption), cx));
        let switch = ui::Switch::new(SharedString::from(format!("{}-switch", setting.id))).checked(self.toggle_value(toggle));
        if blocked.is_some() {
            return row.child(switch.opacity(0.45)).into_any_element();
        }
        ui::settings_choice(row, cx).child(switch).on_click(cx.listener(move |this, _, _, cx| this.flip(toggle, cx))).into_any_element()
    }

    // A choice fills its card with one radio row per option.
    fn choice_rows(&self, setting: &'static Setting, choice: Choice, cx: &mut Context<Self>) -> impl IntoElement {
        let current = self.choice_value(choice);
        ui::col().id(setting.id).children(choice.options().iter().enumerate().map(|(i, &(value, title, detail))| {
            let row = ui::Item::setting(SharedString::from(format!("{}-{value}", setting.id)), i > 0, cx).child(ui::RadioGroupItem::mark(current == value)).child(ui::settings_text(title, detail, cx));
            ui::settings_choice(row, cx).on_click(cx.listener(move |this, _, _, cx| this.choose_setting(choice, value, cx)))
        }))
    }

    pub(super) fn toggle_value(&self, toggle: Toggle) -> bool {
        let account = &self.account_settings;
        match toggle {
            Toggle::DesktopNotifications => self.prefs.desktop_notifications,
            Toggle::DockBadge => self.prefs.dock_badge,
            Toggle::TaskbarFlash => self.prefs.taskbar_flash,
            Toggle::CloseToTray => self.prefs.close_to_tray,
            Toggle::AllSoundsOff => self.prefs.all_sounds_off,
            Toggle::Streamer(part) => *part.of(&mut self.prefs.streamer_mode.clone()),
            Toggle::Notify(flag) => *flag.of(&mut account.clone()),
            Toggle::OpenAtLogin => self.prefs.open_at_login,
            Toggle::StartMinimized => self.prefs.start_minimized,
            Toggle::ImageDescriptions => self.prefs.show_image_descriptions,
            Toggle::AutoDownloadUpdates => self.prefs.auto_download_updates,
            Toggle::RenderEmbeds => account.render_embeds,
            Toggle::RenderReactions => account.render_reactions,
            Toggle::TtsCommand => self.prefs.tts_command,
            Toggle::DeveloperMode => account.developer_mode,
            Toggle::ShareActivity => account.show_current_game,
            Toggle::Pick(pick) => account.pick(pick) != 0,
            Toggle::PickOff(pick) => account.pick(pick) == 0,
            Toggle::OnePingPerDm => self.prefs.extras.one_ping_per_dm,
            Toggle::ReplyPings => self.prefs.extras.reply_pings,
            Toggle::Bar(button) => *self.prefs.extras.chat_bar.clone().part(button),
            Toggle::NewServerEveryone => self.prefs.extras.new_servers.suppress_everyone,
            Toggle::NewServerRoles => self.prefs.extras.new_servers.suppress_roles,
            Toggle::ContrastSync => self.prefs.extras.contrast_sync,
            Toggle::Own(own) => *own.of(&mut self.prefs.extras.clone()),
            Toggle::FriendsAll => account.friends_all,
            Toggle::FriendsMutualFriends => account.friends_mutual_friends,
            Toggle::FriendsMutualGuilds => account.friends_mutual_guilds,
            Toggle::InlineEmbedMedia => account.inline_embed_media,
            Toggle::InlineAttachmentMedia => account.inline_attachment_media,
            // Compact shows it on whatever's stored; cozy always has avatars, as in Discord.
            Toggle::CompactAvatars => !account.message_display_compact || self.prefs.compact_avatars,
            Toggle::ConvertEmoticons => account.pick(Pick::ConvertEmoticons) != 0,
            Toggle::SendButton => self.prefs.send_button,
            Toggle::CleanLinks => self.prefs.clean_links,
            Toggle::UnderlineLinks => self.prefs.underline_links,
            Toggle::DisplayNameStyles => self.prefs.display_name_styles,
            Toggle::DesaturateUserColors => self.prefs.desaturate_user_colors,
            Toggle::HighContrast => self.prefs.contrasts(),
            Toggle::SwitchIcons => self.prefs.switch_icons,
            Toggle::ShowFps => self.prefs.show_fps,
            Toggle::GameOverlay => self.prefs.game_overlay.enabled,
            Toggle::OverlayChatToasts => self.prefs.game_overlay.chat_toasts,
            Toggle::OverlayOnlyTalking => self.prefs.game_overlay.only_talking,
            Toggle::OverlayNotice(notice) => *notice.of(&mut self.prefs.game_overlay.clone()),
            Toggle::ReduceMotion => self.prefs.reduces_motion(),
            Toggle::ReduceMotionSync => self.prefs.reduce_motion_sync,
            // Reduced motion turns these off without touching what's stored, as Discord does.
            Toggle::GifAutoPlay => account.gif_auto_play && !self.prefs.reduces_motion(),
            Toggle::AnimateEmoji => account.animate_emoji && !self.prefs.reduces_motion(),
        }
    }

    // Why a switch can't be flipped right now, shown under its title; None when it can.
    pub(super) fn toggle_blocked(&self, toggle: Toggle) -> Option<&'static str> {
        match toggle {
            Toggle::CompactAvatars if !self.account_settings.message_display_compact => Some("To hide avatars, go to Accessibility and select Compact under Chat message display."),
            Toggle::StartMinimized if !self.prefs.open_at_login => Some("Turn on Open Waffle first"),
            Toggle::ReduceMotion if self.prefs.reduce_motion_sync => Some("Following your computer's setting"),
            Toggle::Bar(button) if button != BarButton::Apps && self.prefs.extras.chat_bar.format != PickerFormat::Flexible => Some("Choose Flexible under Expression picker format to use this."),
            Toggle::Pick(Pick::DarkSidebar) if self.prefs.theme == ThemePref::Dark => Some("This only affects light themes."),
            Toggle::Own(Own::ThemeSync) if self.prefs.theme == ThemePref::System => Some("Following your computer's setting"),
            Toggle::HighContrast if self.prefs.extras.contrast_sync => Some("Following your computer's setting"),
            Toggle::GifAutoPlay | Toggle::AnimateEmoji if self.prefs.reduces_motion() => Some("This setting has been automatically disabled because of your reduced motion setting."),
            _ => None,
        }
    }

    fn flip(&mut self, toggle: Toggle, cx: &mut Context<Self>) {
        let on = !self.toggle_value(toggle);
        let before = self.account_settings.clone();
        let account = &mut self.account_settings;
        let patch = match toggle {
            Toggle::DesktopNotifications => return self.update_prefs(cx, |p| p.desktop_notifications = on),
            Toggle::DockBadge => {
                self.update_prefs(cx, |p| p.dock_badge = on);
                return self.update_badge();
            }
            Toggle::TaskbarFlash => return self.update_prefs(cx, |p| p.taskbar_flash = on),
            Toggle::CloseToTray => return self.update_prefs(cx, |p| p.close_to_tray = on),
            Toggle::AllSoundsOff => return self.update_prefs(cx, |p| p.all_sounds_off = on),
            Toggle::Streamer(part) => return self.update_prefs(cx, |p| *part.of(&mut p.streamer_mode) = on),
            Toggle::Notify(flag) => {
                *flag.of(account) = on;
                return self.save_settings_proto(before, super::proto::flag(flag, on), cx);
            }
            Toggle::OpenAtLogin | Toggle::StartMinimized => {
                self.update_prefs(cx, |p| match toggle {
                    Toggle::OpenAtLogin => p.open_at_login = on,
                    _ => p.start_minimized = on,
                });
                return crate::autostart::apply(self.prefs.open_at_login, self.prefs.start_minimized);
            }
            Toggle::ImageDescriptions => {
                // Captions under single pictures change row heights.
                self.list.remeasure();
                return self.update_prefs(cx, |p| p.show_image_descriptions = on);
            }
            Toggle::TtsCommand => return self.update_prefs(cx, |p| p.tts_command = on),
            Toggle::AutoDownloadUpdates => return self.set_auto_download(on, cx),
            Toggle::CompactAvatars => return self.update_prefs(cx, |p| p.compact_avatars = on),
            Toggle::SendButton => return self.update_prefs(cx, |p| p.send_button = on),
            Toggle::CleanLinks => return self.update_prefs(cx, |p| p.clean_links = on),
            Toggle::UnderlineLinks => return self.update_prefs(cx, |p| p.underline_links = on),
            Toggle::DisplayNameStyles => return self.update_prefs(cx, |p| p.display_name_styles = on),
            Toggle::DesaturateUserColors => return self.update_prefs(cx, |p| p.desaturate_user_colors = on),
            Toggle::HighContrast => return self.update_prefs(cx, |p| p.high_contrast = on),
            Toggle::Own(own) => return self.update_prefs(cx, |p| *own.of(&mut p.extras) = on),
            Toggle::SwitchIcons => return self.update_prefs(cx, |p| p.switch_icons = on),
            Toggle::ShowFps => return self.update_prefs(cx, |p| p.show_fps = on),
            Toggle::GameOverlay => return self.update_prefs(cx, |p| p.game_overlay.enabled = on),
            Toggle::OverlayChatToasts => return self.update_prefs(cx, |p| p.game_overlay.chat_toasts = on),
            Toggle::OverlayOnlyTalking => return self.update_prefs(cx, |p| p.game_overlay.only_talking = on),
            Toggle::OverlayNotice(notice) => return self.update_prefs(cx, |p| *notice.of(&mut p.game_overlay) = on),
            Toggle::ReduceMotion => return self.update_prefs(cx, |p| p.reduce_motion = on),
            // Turning sync off keeps what the computer had, as Discord copies the OS value.
            Toggle::ReduceMotionSync => {
                return self.update_prefs(cx, |p| {
                    if !on {
                        p.reduce_motion = p.reduces_motion();
                    }
                    p.reduce_motion_sync = on;
                });
            }
            Toggle::InlineEmbedMedia => {
                account.inline_embed_media = on;
                json!({ "inline_embed_media": on })
            }
            Toggle::InlineAttachmentMedia => {
                account.inline_attachment_media = on;
                json!({ "inline_attachment_media": on })
            }
            Toggle::ConvertEmoticons => return self.save_pick(Pick::ConvertEmoticons, on.into(), cx),
            Toggle::GifAutoPlay => {
                account.gif_auto_play = on;
                json!({ "gif_auto_play": on })
            }
            Toggle::AnimateEmoji => {
                account.animate_emoji = on;
                json!({ "animate_emoji": on })
            }
            Toggle::RenderEmbeds => {
                account.render_embeds = on;
                json!({ "render_embeds": on })
            }
            Toggle::RenderReactions => {
                account.render_reactions = on;
                json!({ "render_reactions": on })
            }
            Toggle::DeveloperMode => {
                account.developer_mode = on;
                self.set_developer_mode(on);
                json!({ "developer_mode": on })
            }
            Toggle::ShareActivity => {
                account.show_current_game = on;
                self.publish_presence();
                json!({ "show_current_game": on })
            }
            Toggle::Pick(pick) | Toggle::PickOff(pick) => return self.save_pick(pick, (on == matches!(toggle, Toggle::Pick(_))).into(), cx),
            Toggle::OnePingPerDm => return self.update_prefs(cx, |p| p.extras.one_ping_per_dm = on),
            Toggle::ReplyPings => return self.update_prefs(cx, |p| p.extras.reply_pings = on),
            Toggle::Bar(button) => return self.update_prefs(cx, |p| *p.extras.chat_bar.part(button) = on),
            Toggle::NewServerEveryone => return self.update_prefs(cx, |p| p.extras.new_servers.suppress_everyone = on),
            Toggle::NewServerRoles => return self.update_prefs(cx, |p| p.extras.new_servers.suppress_roles = on),
            // Turning sync off keeps the contrast the computer had, as reduced motion does.
            Toggle::ContrastSync => {
                return self.update_prefs(cx, |p| {
                    if !on {
                        p.high_contrast = p.contrasts();
                    }
                    p.extras.contrast_sync = on;
                });
            }
            // Everyone covers the other two, as in Discord: turning it on turns them on.
            Toggle::FriendsAll => {
                account.friends_all = on;
                if on {
                    (account.friends_mutual_friends, account.friends_mutual_guilds) = (true, true);
                }
                json!({ "friend_source_flags": account.friend_sources() })
            }
            Toggle::FriendsMutualFriends | Toggle::FriendsMutualGuilds => {
                if toggle == Toggle::FriendsMutualFriends {
                    account.friends_mutual_friends = on;
                } else {
                    account.friends_mutual_guilds = on;
                }
                account.friends_all &= on;
                json!({ "friend_source_flags": account.friend_sources() })
            }
        };
        self.save_account_settings(before, patch, cx);
    }

    fn choice_value(&self, choice: Choice) -> u8 {
        match choice {
            Choice::ProfileVisibility => self.account_settings.pick(Pick::ProfileVisibility) as u8,
            Choice::SearchScope => self.account_settings.search_all_dms.into(),
            Choice::PickerFormat => self.prefs.extras.chat_bar.format as u8,
            Choice::Spoilers => self.prefs.spoilers as u8,
            Choice::ReactionNotifications => self.account_settings.reaction_notifications,
            Choice::TimeFormat => self.account_settings.hour_cycle,
            Choice::SpeakAll => self.prefs.speak_all,
            Choice::RoleStyle => self.prefs.role_style as u8,
            Choice::OfficialMessages => self.prefs.extras.official_style as u8,
            Choice::StickerAnimation => self.account_settings.animate_stickers,
            // GAP: unset, Discord derives the filter from age and the explicit-content setting; we show its usual result.
            Choice::SpamFilter => match self.account_settings.dm_spam_filter {
                0 => super::proto::SPAM_FILTER_NON_FRIENDS,
                set => set,
            },
            Choice::OverlayCorner => Corner::ALL.iter().position(|c| *c == self.prefs.game_overlay.corner).unwrap_or(0) as u8,
            Choice::OverlayRoster => RosterView::ALL.iter().position(|r| *r == self.prefs.game_overlay.roster).unwrap_or(0) as u8,
        }
    }

    fn choose_setting(&mut self, choice: Choice, value: u8, cx: &mut Context<Self>) {
        let before = self.account_settings.clone();
        let patch = match choice {
            Choice::ProfileVisibility => return self.choose_profile_visibility(value, cx),
            Choice::SearchScope => {
                self.account_settings.search_all_dms = value == 1;
                return self.save_settings_proto(before, super::proto::search_all_dms(value == 1), cx);
            }
            Choice::PickerFormat => {
                let format = [PickerFormat::Flexible, PickerFormat::Condensed, PickerFormat::Hidden][value.min(2) as usize];
                return self.update_prefs(cx, |p| p.extras.chat_bar.format = format);
            }
            Choice::Spoilers => {
                let spoilers = [Spoilers::OnClick, Spoilers::IfModerator, Spoilers::Always][value.min(2) as usize];
                return self.update_prefs(cx, |p| p.spoilers = spoilers);
            }
            Choice::ReactionNotifications => {
                self.account_settings.reaction_notifications = value;
                return self.save_settings_proto(before, super::proto::reaction_notifications(value), cx);
            }
            Choice::TimeFormat => {
                // Times under every message change width.
                self.list.remeasure();
                return self.set_hour_cycle(value, cx);
            }
            Choice::SpeakAll => return self.update_prefs(cx, |p| p.speak_all = value),
            Choice::RoleStyle => {
                let style = [RoleStyle::InNames, RoleStyle::NextToNames, RoleStyle::Hidden][value.min(2) as usize];
                return self.update_prefs(cx, |p| p.role_style = style);
            }
            Choice::OfficialMessages => {
                let style = [OfficialStyle::Default, OfficialStyle::NoTextColor, OfficialStyle::NoFill, OfficialStyle::Plain][value.min(3) as usize];
                return self.update_prefs(cx, |p| p.extras.official_style = style);
            }
            Choice::StickerAnimation => {
                self.account_settings.animate_stickers = value;
                json!({ "animate_stickers": value })
            }
            Choice::OverlayCorner => {
                let Some(&corner) = Corner::ALL.get(value as usize) else { return };
                return self.update_prefs(cx, |p| p.game_overlay.corner = corner);
            }
            Choice::OverlayRoster => {
                let Some(&roster) = RosterView::ALL.get(value as usize) else { return };
                return self.update_prefs(cx, |p| p.game_overlay.roster = roster);
            }
            Choice::SpamFilter => {
                self.account_settings.dm_spam_filter = value;
                return self.save_settings_proto(before, super::proto::spam_filter(value), cx);
            }
        };
        self.save_account_settings(before, patch, cx);
    }

    // The search results that replace the nav while there's a query: title, then where it lives.
    pub(super) fn setting_results(&self, query: &str, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let hits: Vec<_> = registry::search(registry::SETTINGS, query).into_iter().filter(|s| self.developer_mode || s.page != super::Page::Experiments).collect();
        let selected = self.settings.as_ref().map_or(0, |s| s.result).min(hits.len().saturating_sub(1));
        if hits.is_empty() {
            return vec![div().px_2p5().py_2().text_color(palette::muted(cx)).child("No settings match").into_any_element()];
        }
        hits.into_iter()
            .enumerate()
            .map(|(i, setting)| {
                let place = format!("{} \u{203a} {}", setting.page.label(), setting.group);
                ui::DropdownMenuItem::new(SharedString::from(format!("result-{}", setting.id)), cx)
                    .highlighted(i == selected)
                    .h_auto()
                    .py_1p5()
                    .child(
                        ui::col().min_h_0()
                            .flex_1()
                            .child(ui::line(setting.title).text_color(palette::strong(cx)))
                            .child(ui::line(place).text_size(ui::TEXT_XS).text_color(palette::muted(cx))),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| this.jump_to_setting(setting, window, cx)))
                    .into_any_element()
            })
            .collect()
    }

    /// A setting by its registry id, on its page and lit, from somewhere else in the app.
    pub(crate) fn open_setting(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(setting) = registry::SETTINGS.iter().find(|s| s.id == id) else { return };
        self.open_settings(setting.page, window, cx);
        self.jump_to_setting(setting, window, cx);
    }

    // Demo scenes open a setting by its registry id, as picking it in search does.
    #[cfg(debug_assertions)]
    pub(crate) fn demo_jump(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(setting) = registry::SETTINGS.iter().find(|s| s.id == id) {
            self.jump_to_setting(setting, window, cx);
        }
    }

    #[cfg(debug_assertions)]
    pub(crate) fn demo_setting(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.open_setting(id, window, cx);
    }

    // Opens the setting's page scrolled to its group, and lights its row for a moment.
    pub(super) fn jump_to_setting(&mut self, setting: &'static Setting, window: &mut Window, cx: &mut Context<Self>) {
        self.turn_to(setting.page, cx);
        let Some(view) = &mut self.settings else { return };
        view.pending_jump = Some(setting.group);
        self.settings_search.update(cx, |state, cx| state.set_value("", window, cx));
        cx.set_global(ui::SettingsHighlight(Some(SharedString::from(setting.row_id()))));
        let row = setting.row_id();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(HIGHLIGHT_FOR).await;
            let _ = this.update(cx, |_, cx| {
                if cx.try_global::<ui::SettingsHighlight>().and_then(|h| h.0.as_deref()) == Some(row) {
                    cx.set_global(ui::SettingsHighlight(None));
                    // lint-allow(global-notify): the settings window is built in Waffle's own render_root, not in a column, so only an app redraw shows this change
                    cx.notify();
                }
            });
        })
        // lint-allow(detached-task): a one-shot task that ends when its request answers, and it updates through a WeakEntity so a closed view drops the result
        .detach();
        // lint-allow(global-notify): the settings window is built in Waffle's own render_root, not in a column, so only an app redraw shows this change
        cx.notify();
    }

    // ⌘F (Ctrl+F) focuses search; while it has a query, arrows move through results and Enter opens one.
    pub(super) fn settings_search_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        if key.key == "escape" && (self.cancel_profile_edit(cx) || self.cancel_game_rename(cx)) {
            return cx.stop_propagation();
        }
        let focus = gpui_kit::Focusable::focus_handle(self.settings_search.read(cx), cx);
        if key.key == "f" && (key.modifiers.platform || key.modifiers.control) {
            window.focus(&focus, cx);
            return cx.stop_propagation();
        }
        let query = self.settings_search.read(cx).value().to_string();
        let hits = registry::search(registry::SETTINGS, &query);
        if hits.is_empty() || !focus.is_focused(window) {
            return;
        }
        let Some(view) = &mut self.settings else { return };
        match key.key.as_str() {
            "down" => view.result = (view.result + 1).min(hits.len() - 1),
            "up" => view.result = view.result.saturating_sub(1),
            "enter" => {
                let setting = hits[view.result.min(hits.len() - 1)];
                self.jump_to_setting(setting, window, cx);
            }
            _ => return,
        }
        cx.stop_propagation();
        // lint-allow(global-notify): the settings window is built in Waffle's own render_root, not in a column, so only an app redraw shows this change
        cx.notify();
    }
}
