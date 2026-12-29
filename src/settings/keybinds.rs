// Settings > Keybinds: the page, recording, and what each global shortcut does.
use super::*;
use crate::ui::Icon;

// How far a recorder insets its keys.
const RECORDER_INSET: f32 = 11.;

impl Waffle {
    // While a keybind is recording, held keys record it; while the page is open they fire nothing but releases.
    pub(super) fn on_keys_held(&mut self, held: Vec<&'static str>, cx: &mut Context<Self>) {
        let recording = self.settings.as_ref().and_then(|s| s.recording);
        let paused = recording.is_some() || self.settings.as_ref().is_some_and(|s| s.page == Page::Keybinds);
        let Some(hotkeys) = &mut self.hotkeys else { return };
        let was_listening = hotkeys.listening;
        let mut changes = hotkeys.update(held);
        let recorded = hotkeys.record(recording.is_some());
        if paused {
            changes.retain(|(_, pressed)| !pressed);
        }
        if let (Some(index), Some(keys)) = (recording, recorded) {
            self.finish_recording(index, keys, cx);
        }
        for (action, pressed) in changes {
            self.on_hotkey(action, pressed, cx);
        }
        if !was_listening {
            self.sync_shadowed_shortcuts();
            // lint-allow(global-notify): the settings window is built in Waffle's own render_root, not in a column, so only an app redraw shows this change
            cx.notify();
        }
    }

    // Escape alone cancels, as in Discord.
    pub(super) fn finish_recording(&mut self, index: usize, keys: String, cx: &mut Context<Self>) {
        if let Some(settings) = &mut self.settings {
            settings.recording = None;
        }
        if keys == "escape" {
            // lint-allow(global-notify): the settings window is built in Waffle's own render_root, not in a column, so only an app redraw shows this change
            return cx.notify();
        }
        self.update_prefs(cx, |prefs| {
            if let Some(bind) = prefs.keybinds.get_mut(index) {
                bind.keys = Some(keys);
            }
        });
    }

    pub(super) fn on_hotkey(&mut self, action: Action, pressed: bool, cx: &mut Context<Self>) {
        if !pressed && !action.held() {
            return;
        }
        match action {
            Action::PushToTalk if self.prefs.push_to_talk => self.set_talk_key(pressed),
            Action::PushToTalkPriority if self.prefs.push_to_talk => {
                self.speak_first(pressed);
                self.set_talk_key(pressed);
            }
            // Let go after the mode changed: the key must not stay held.
            Action::PushToTalk | Action::PushToTalkPriority if !pressed => {
                if action == Action::PushToTalkPriority {
                    self.speak_first(false);
                }
                self.set_talk_key(false);
            }
            Action::PushToTalk | Action::PushToTalkPriority => {}
            Action::VoiceActivityPriority => self.speak_first(pressed),
            Action::ToggleCamera => self.toggle_camera(cx),
            Action::ToggleStreamerMode => self.update_prefs(cx, |p| p.streamer_mode.enabled = !p.streamer_mode.enabled),
            // Opened on the press, shut when the keys come up.
            Action::HoldSoundboard if !pressed => {
                if !self.soundboard.close_picker() {
                    return;
                }
            }
            Action::SaveScreenshot => return self.save_screenshot(cx),
            Action::SaveClip => return self.capture_clip(cx),
            Action::OpenSoundboard | Action::HoldSoundboard | Action::NavigateBack | Action::NavigateForward => return self.on_window_hotkey(action, cx),
            Action::PushToMute => {
                if let Some(call) = &self.call {
                    call.session.set_flags(pressed || self.muted || self.deafened, self.deafened);
                }
            }
            Action::ToggleMute => self.toggle_mute(cx),
            Action::ToggleDeafen => self.toggle_deafen(cx),
            Action::ToggleVoiceMode => self.update_prefs(cx, |p| p.push_to_talk = !p.push_to_talk),
            Action::ToggleScreenShare => self.toggle_share_keybind(cx),
            Action::Disconnect => self.leave_voice(cx),
            Action::ToggleVoiceChannelChat => self.toggle_call_chat_keybind(cx),
            Action::ToggleGameOverlay => return self.toggle_game_overlay(cx),
            Action::ActivateOverlayChat => return self.open_overlay_chat(cx),
            Action::SwitchToVoiceChannel => return self.switch_to_bound_channel(cx),
            Action::Unassigned => {}
        }
        // lint-allow(global-notify): a hotkey can toggle mute, deafen, sharing or the call chat, which the nav's voice bar, the call stage and the open page each draw
        cx.notify();
    }

    // The channel chosen for the row whose keys are down: several rows can each go to their own.
    fn switch_to_bound_channel(&mut self, cx: &mut Context<Self>) {
        let Some(hotkeys) = &self.hotkeys else { return };
        let held = |k: &&Keybind| k.enabled && k.action == Action::SwitchToVoiceChannel && k.keys.as_deref().is_some_and(|keys| hotkeys.holds(keys));
        let Some(id) = self.prefs.keybinds.iter().find(held).and_then(|k| k.channel.clone()) else { return };
        if self.call.as_ref().is_some_and(|c| c.channel.id == id) {
            return;
        }
        let Some(channel) = self.guilds.iter().find_map(|g| g.channel(&id)).cloned() else {
            return self.show_failure("That voice channel is gone. Choose another in Keybinds.", cx);
        };
        self.join_voice(channel, cx);
    }

    // Tells the built-in shortcuts which of them a keybind has taken over.
    pub(super) fn sync_shadowed_shortcuts(&self) {
        let listening = self.hotkeys.as_ref().is_some_and(|h| h.listening);
        let keys = self.prefs.keybinds.iter().filter(|k| listening && k.enabled && k.action != Action::Unassigned && k.action.works_in(self.prefs.push_to_talk));
        crate::shortcuts::shadow(keys.filter_map(|k| k.keys.as_deref()));
    }

    // While a keybind is recording the key hook records it (on_keys_held); keystrokes here only
    // cancel on Escape and are kept from the rest of the app.
    pub(crate) fn record_keystroke(&mut self, keystroke: &gpui_kit::Keystroke, cx: &mut Context<Self>) -> bool {
        let Some(settings) = &mut self.settings else { return false };
        if settings.recording.is_none() {
            return false;
        }
        if keystroke.key == "escape" && !keystroke.modifiers.modified() {
            settings.recording = None;
            // lint-allow(global-notify): the settings window is built in Waffle's own render_root, not in a column, so only an app redraw shows this change
            cx.notify();
        }
        true
    }

    pub(super) fn keybinds_page(&self, cx: &mut Context<Self>) -> Vec<Section> {
        let header = ui::row()
            .items_start()
            .gap_4()
            .child(ui::col().min_h_0().flex_1().gap_1().child(ui::settings_title("Keybinds", cx)).child(div().text_color(palette::muted(cx)).child("Shortcuts that work everywhere, even while another app is in front.")))
            .child(ui::Button::new("add-keybind").child(Icon::new(Glyph::Plus).size(ui::ICON_MD)).child("Add a keybind").on_click(cx.listener(|this, _, _, cx| {
                this.update_prefs(cx, |p| p.keybinds.push(Keybind::new(Action::Unassigned, None)));
                let index = this.prefs.keybinds.len() - 1;
                if let Some(s) = &mut this.settings {
                    s.recording = Some(index);
                }
            })));
        let mut lines = Hairlines::default();
        let rows: Vec<AnyElement> = self.prefs.keybinds.iter().enumerate().map(|(index, keybind)| self.keybind_row(index, keybind, lines.next(), cx)).collect();
        let yours = ui::settings_group("Your keybinds", cx).child(ui::settings_caption("Keybinds are disabled while this page is visible.", cx)).children(self.input_monitoring_notice(cx)).when(!rows.is_empty(), |g| g.child(ui::Card::new(cx).children(rows)));
        vec![Section::new(header), Section::keyed("Your keybinds", yours), Section::keyed("Default keybinds", self.default_keybinds(cx))]
    }

    // macOS keeps keys from Waffle until it's allowed Input Monitoring; the hook starts once it is.
    pub(super) fn input_monitoring_notice(&self, cx: &mut Context<Self>) -> Option<Div> {
        if !self.keys_unheard() {
            return None;
        }
        let open = ui::Button::new("keys-system").variant(ui::ButtonVariant::Secondary).child("Open System Settings").on_click(|_, _, cx| cx.open_url(MAC_INPUT_PRIVACY));
        Some(ui::Alert::with_actions(
            ui::Notice::Warning,
            Glyph::Keyboard,
            "Keybinds need Input Monitoring",
            "Turn on Waffle in System Settings, under Privacy & Security, Input Monitoring. Already on? An update can leave it stale: remove Waffle with \u{2212} and add it again. Keybinds start working as soon as you do.",
            div().pt_2().child(ui::row().items_stretch().child(open)),
            cx,
        ))
    }

    pub(super) fn keys_unheard(&self) -> bool {
        cfg!(target_os = "macos") && self.hotkeys.as_ref().is_some_and(|h| !h.listening)
    }

    // Action picker, recorder, and a remove button that's always there.
    pub(super) fn keybind_row(&self, index: usize, keybind: &Keybind, line: bool, cx: &mut Context<Self>) -> AnyElement {
        let unknown = keybind.keys.as_ref().is_some_and(|k| self.keybind_errors.contains(k));
        let clash = keybind.enabled && keybind.action != Action::Unassigned && keybind.keys.as_deref().is_some_and(crate::shortcuts::is_built_in);
        let actions: Vec<(String, String)> = Action::ALL.iter().map(|a| (format!("{a:?}"), sentence(a.label()))).collect();
        let action = self.select_field(Select::Action(index), None, &actions, &format!("{:?}", keybind.action), sentence(keybind.action.label()).into(), 36., cx);
        let target = (keybind.action == Action::SwitchToVoiceChannel).then(|| self.voice_channel_field(index, keybind.channel.as_deref(), cx));
        let remove = ui::Button::new(SharedString::from(format!("keybind-delete-{index}")))
            .variant(ui::ButtonVariant::Ghost)
            .size(ui::ButtonSize::IconSm)
            .icon(Glyph::Trash)
            .tooltip_text("Remove keybind")
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(s) = &mut this.settings {
                    s.recording = None;
                }
                this.update_prefs(cx, |p| {
                    if index < p.keybinds.len() {
                        p.keybinds.remove(index);
                    }
                });
            }));
        ui::Item::setting(SharedString::from(format!("keybind-{index}")), line, cx)
            .flex_wrap()
            .gap_3()
            .child(div().flex_grow(1.).flex_basis(Pixels::ZERO).min_w_0().child(action))
            .child(self.keybind_recorder(index, cx).flex_grow(1.25).flex_basis(Pixels::ZERO))
            .child(ui::Switch::new(SharedString::from(format!("keybind-on-{index}"))).checked(keybind.enabled).tooltip(ui::Tooltip::text(if keybind.enabled { "Disable keybind" } else { "Enable keybind" })).on_click(cx.listener(move |this, _, _, cx| {
                this.update_prefs(cx, |p| {
                    if let Some(bind) = p.keybinds.get_mut(index) {
                        bind.enabled = !bind.enabled;
                    }
                });
            })))
            .child(remove)
            .children(target.map(|t| div().w_full().child(t)))
            .children(unknown.then(|| error_line("Waffle can't listen for this shortcut. Record it again.", cx).w_full()))
            .children(clash.then(|| ui::settings_caption("This conflicts with a built-in shortcut. We have disabled the built-in shortcut.", cx).w_full()))
            .into_any_element()
    }

    fn voice_channel_field(&self, index: usize, chosen: Option<&str>, cx: &mut Context<Self>) -> AnyElement {
        let select = Select::KeybindChannel(index);
        let named = |g: &crate::discord::Guild, c: &crate::discord::Channel| format!("{} \u{00b7} {}", c.name, g.name);
        // Every server's voice channels, gathered only while the list is open.
        let options: Vec<(String, String)> = match self.settings.as_ref().and_then(|s| s.select) == Some(select) {
            // lint-allow(render-scan): only while this one list is open
            true => self.guilds.iter().flat_map(|g| g.viewable(self.my_id(), g.channels.iter().filter(|c| c.kind == crate::discord::ChannelKind::Voice)).map(move |c| (c.id.clone(), named(g, c)))).collect(),
            false => Vec::new(),
        };
        // lint-allow(render-scan): one lookup, on a settings page with a handful of rows
        let value = chosen.and_then(|id| self.guilds.iter().find_map(|g| Some(named(g, g.channel(id)?)))).unwrap_or_else(|| "Select Channel".into());
        ui::col()
            .gap_1p5()
            .child(ui::settings_caption("Select the voice channel to join or switch to", cx))
            .child(self.select_field(select, Some(Glyph::VolumeHigh), &options, chosen.unwrap_or_default(), value.into(), 36., cx))
            .into_any_element()
    }

    // The binding as keycaps, and a button that starts, stops or edits recording. Recording rings the
    // field in the accent, pulsing.
    pub(super) fn keybind_recorder(&self, index: usize, cx: &mut Context<Self>) -> Div {
        let recording = self.settings.as_ref().and_then(|s| s.recording) == Some(index);
        let keys = self.prefs.keybinds.get(index).and_then(|k| k.keys.clone());
        let unknown = keys.as_ref().is_some_and(|k| self.keybind_errors.contains(k));
        let value = match (&keys, recording) {
            (_, true) => ui::row()
                .gap_1p5()
                .text_color(palette::muted(cx))
                .child(div().text_color(palette::accent_ink(cx)).child(Icon::new(Glyph::Record).size(ui::ICON_SM)))
                .child(if self.keys_unheard() { "Allow Input Monitoring first" } else { "Press keys\u{2026}" })
                .into_any_element(),
            (Some(keys), false) => key_caps(keys).into_any_element(),
            (None, false) => div().text_color(palette::muted(cx)).font_weight(FontWeight::NORMAL).child("No keybind set").into_any_element(),
        };
        let border = match (recording, unknown) {
            (true, _) => palette::accent_mark(),
            (false, true) => palette::danger_ink(cx),
            (false, false) => palette::line_strong(cx),
        };
        let label = if recording {
            "Stop recording"
        } else if keys.is_some() {
            "Edit keybind"
        } else {
            "Record keybind"
        };
        ui::row()
            .relative()
            .h_10()
            .pl(px(RECORDER_INSET))
            .pr_1()
            .squircle(ui::RADIUS_MD)
            .bg(palette::surface(Level::Page, cx))
            .border_1()
            .border_color(border)
            .gap_2()
            .children(recording.then(|| pulse_ring(SharedString::from(format!("record-ring-{index}")), cx)))
            .child(div().flex_1().min_w_0().p_px().overflow_hidden().whitespace_nowrap().font_weight(FontWeight::NORMAL).text_color(palette::strong(cx)).child(value))
            .child(ui::Button::new(SharedString::from(format!("record-{index}"))).variant(ui::ButtonVariant::Secondary).child(label).on_click(cx.listener(move |this, _, window, cx| {
                if let Some(s) = &mut this.settings {
                    s.recording = if s.recording == Some(index) { None } else { Some(index) };
                }
                this.focus.focus(window, cx);
                // lint-allow(global-notify): the settings window is built in Waffle's own render_root, not in a column, so only an app redraw shows this change
                cx.notify();
            })))
    }
}
