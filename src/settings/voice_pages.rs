use crate::ui::Icon;
use super::*;

// The Test mic button's least width and a keybind recorder's preferred width.
const MIC_TEST_WIDTH: f32 = 112.;
const RECORDER_BASIS: f32 = 300.;

impl Waffle {
    pub(crate) fn toggle_mute(&mut self, cx: &mut Context<Self>) {
        // Unmuting while deafened undeafens too, as in Discord.
        let muted = !(self.muted || self.deafened);
        self.muted = muted;
        if !muted {
            self.deafened = false;
        }
        self.keep_mic_test_choice();
        sounds::play(if muted { Cue::Mute } else { Cue::Unmute });
        self.sync_voice_flags();
        // lint-allow(global-notify): mute shows on the nav's voice bar, the call stage and the settings window at once
        cx.notify();
    }

    pub(crate) fn toggle_deafen(&mut self, cx: &mut Context<Self>) {
        self.deafened = !self.deafened;
        self.keep_mic_test_choice();
        sounds::play(if self.deafened { Cue::Deafen } else { Cue::Undeafen });
        self.sync_voice_flags();
        // Deafening stops every soundboard sound playing, as Discord's does.
        if self.deafened {
            self.soundboard.stop_playing();
            self.soundboard.close_picker();
            // No one is heard while deafened, so no one shows as speaking.
            let me = self.me.as_ref().map(|m| m.id.clone());
            if let Some(call) = &mut self.call {
                call.speaking.retain(|id| Some(id) == me.as_ref());
            }
        }
        // lint-allow(global-notify): deafen shows on the nav's voice bar, the call stage and the settings window at once
        cx.notify();
    }

    pub(super) fn voice_page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<Section> {
        let prefs = self.prefs.clone();
        let view = self.settings.as_ref().expect("settings are open");
        let (inputs, outputs, cameras) = (view.devices.inputs.clone(), view.devices.outputs.clone(), view.devices.cameras.clone());
        let advanced = view.advanced;
        let (custom, studio) = (prefs.input_profile == InputProfile::Custom, prefs.input_profile == InputProfile::Studio);
        let mut out = vec![Section::with_anchor("Voice", self.devices_group(&inputs, &outputs, cx))];

        let mut lines = Hairlines::default();
        let profiles = [
            ("profile-isolation", "Voice isolation", "Just your beautiful voice: Waffle cuts through the noise around you", InputProfile::VoiceIsolation),
            ("profile-studio", "Studio", "Pure audio: an open mic with no processing", InputProfile::Studio),
            ("profile-custom", "Custom", "Advanced mode: every button and dial, set your way", InputProfile::Custom),
        ];
        let profile_rows: Vec<Stateful<Div>> = profiles
            .into_iter()
            .map(|(id, title, detail, value)| {
                radio_row(id, lines.next(), title, detail, prefs.input_profile == value, cx).on_click(cx.listener(move |this, _, _, cx| this.update_prefs(cx, |p| p.set_profile(value))))
            })
            .collect();
        out.push(Section::keyed(
            "Input profile",
            ui::settings_group("Input profile", cx)
                .child(ui::Card::new(cx).children(profile_rows))
                .when(!custom, |g| g.child(ui::settings_caption("This profile sets noise suppression, echo cancellation and sensitivity for you. Pick Custom to change them.", cx))),
        ));
        if !studio {
            out.push(Section::keyed("Input mode", ui::settings_group("Input mode", cx).child(self.input_mode_card(custom, window, cx))));
        }
        if custom {
            let mut lines = Hairlines::default();
            let noise = self.noise_row(lines.next(), window, cx);
            let echo = self.switch_row(SwitchRow { id: "set-echo", title: "Echo cancellation", detail: Some("Stops others hearing themselves through your speakers"), on: prefs.echo_cancellation, enabled: true, field: |p| &mut p.echo_cancellation }, lines.next(), window, cx);
            out.push(Section::keyed("Voice processing", ui::settings_group("Voice processing", cx).child(ui::Card::new(cx).child(noise).child(echo))));
        }
        if cfg!(windows) {
            let raw = self.switch_row(SwitchRow { id: "set-raw-input", title: "Bypass System Audio Input Processing", detail: Some("System audio processing may interfere with Waffle's audio processing"), on: prefs.extras.raw_input, enabled: true, field: |p| &mut p.extras.raw_input }, Hairlines::default().next(), window, cx);
            out.push(Section::new(ui::Card::new(cx).child(raw)));
        }
        let expander = expander_row("voice-advanced", false, if advanced { "Hide advanced voice settings" } else { "Show advanced voice settings" }, &advanced_summary(custom), advanced, window, cx).on_click(cx.listener(|this, _, _, cx| {
            if let Some(s) = &mut this.settings {
                s.advanced = !s.advanced;
            }
            // lint-allow(global-notify): the settings window is built in Waffle's own render_root, not in a column, so only an app redraw shows this change
            cx.notify();
        }));
        let advanced_rows = advanced.then(|| reveal("voice-advanced-body", self.advanced_voice_rows(custom, window, cx)));
        out.push(Section::new(ui::Card::new(cx).child(expander).children(advanced_rows)));

        let picker = ui::col()
            .gap_1p5()
            .child(field_label("Camera", cx))
            .child(self.device_picker(Select::Camera, Glyph::Video, &cameras, prefs.camera.as_deref(), 40., cx));
        let test = self.settings.as_ref().and_then(|s| s.camera_test.clone());
        let tile = match test {
            Some(preview) => preview.into_any_element(),
            None => crate::camera_preview::camera_off(cx.listener(|this, _, _, cx| this.test_camera(cx))).into_any_element(),
        };
        let camera = ui::col().gap_4().child(picker).child(tile);
        let always_preview = self.switch_row(SwitchRow { id: "set-always-preview-video", title: "Always preview video", detail: Some("Shows your camera before it turns on in a call"), on: prefs.always_preview_video, enabled: true, field: |p| &mut p.always_preview_video }, false, window, cx);
        out.push(Section::with_anchor("Camera", ui::settings_group("Camera", cx).child(card_pad(cx).child(camera)).child(ui::Card::new(cx).child(always_preview))));
        out.push(self.streaming_group(window, cx));
        out.push(Section::with_anchor("Sounds", self.sounds_group(window, cx)));
        out.push(self.entrance_group(cx));
        out.push(Section::with_anchor("Advanced", ui::settings_group("Advanced", cx).child(ui::Card::new(cx).child(self.reset_row(cx)))));
        out
    }

    pub(super) fn devices_group(&mut self, inputs: &[(String, String)], outputs: &[(String, String)], cx: &mut Context<Self>) -> Div {
        let prefs = self.prefs.clone();
        let view = self.settings.as_ref().expect("settings are open");
        let testing = self.mic_test.is_some();
        // The mic test's "isn't detecting any input", or in a call the No audio detected warning.
        let in_call_silent = prefs.silence_warning && self.call.as_ref().is_some_and(|c| c.session.input_detected() == Some(false));
        let no_input = if testing { view.mic_input == Some(false) } else { in_call_silent };
        let column = |label: &'static str, field: AnyElement, cx: &App| ui::col().min_h_0().flex_1().gap_1p5().child(field_label(label, cx)).child(field);
        let percent = |v: f32| format!("{}%", (v * 100.).round() as i32);
        let devices = ui::row().items_stretch()
            .gap_6()
            .child(column("Microphone", self.device_picker(Select::Microphone, Glyph::Mic, inputs, prefs.input_device.as_deref(), 40., cx), cx))
            .child(column("Speaker", self.device_picker(Select::Speaker, Glyph::Headphones, outputs, prefs.output_device.as_deref(), 40., cx), cx));
        let volumes = ui::row().items_stretch()
            .gap_6()
            .child(div().flex_1().min_w_0().child(self.volume("Microphone volume", &percent(prefs.input_volume), Slider::InputVolume, cx)))
            .child(div().flex_1().min_w_0().child(self.volume("Speaker volume", &percent(prefs.output_volume), Slider::OutputVolume, cx)));
        let soundmoji = format!("{}%", crate::soundboard::perceptual(prefs.extras.soundmoji_volume).round() as i32);
        // Discord's own name for it; it sits under the speaker it plays through.
        let soundboard = format!("{}%", crate::soundboard::perceptual(prefs.soundboard_volume).round() as i32);
        let soundboard = ui::row().items_stretch().gap_6().child(div().flex_1().min_w_0().child(self.volume("Soundmoji Volume", &soundmoji, Slider::SoundmojiVolume, cx))).child(div().flex_1().min_w_0().child(self.volume("Soundboard Volume", &soundboard, Slider::SoundboardVolume, cx)));
        let test_button = ui::Button::new("mic-test")
            .min_w(px(MIC_TEST_WIDTH))
            .child(Icon::new(if testing { Glyph::Stop } else { Glyph::Mic }).size(ui::ICON_MD))
            .child(if testing { "Stop testing" } else { "Test mic" })
            .on_click(cx.listener(|this, _, _, cx| this.toggle_mic_test(cx)));
        let mic_test = ui::row().gap_4().child(test_button).child(mic_wave(self.mic_level, testing, cx));
        let speaker = outputs.iter().find(|(id, _)| Some(id.as_str()) == prefs.output_device.as_deref()).map_or("your speaker", |(_, name)| name.as_str());
        let mic = inputs.iter().find(|(id, _)| Some(id.as_str()) == prefs.input_device.as_deref()).map_or("your microphone", |(_, name)| name.as_str());
        let notice = no_input.then(|| self.no_input_notice(mic, cx));
        ui::settings_group("Devices", cx).child(
            card_pad(cx)
                .child(ui::col().gap_4().child(devices).child(volumes).child(soundboard))
                .child(mic_test)
                .children(notice)
                .child(ui::settings_caption(format!("Talk normally. You'll hear yourself back through {speaker}."), cx).px_0()),
        )
    }

    // Names the device and every likely fix, with the fixes one click away.
    pub(super) fn no_input_notice(&self, mic: &str, cx: &mut Context<Self>) -> Div {
        let actions = ui::row().items_stretch()
            .flex_wrap()
            .gap_2()
            .child(ui::Button::new("nomic-pick").variant(ui::ButtonVariant::Secondary).child("Choose another input").on_click(cx.listener(|this, _, _, cx| {
                if let Some(s) = &mut this.settings {
                    s.select = Some(Select::Microphone);
                }
                // lint-allow(global-notify): the settings window is built in Waffle's own render_root, not in a column, so only an app redraw shows this change
                cx.notify();
            })))
            .when(cfg!(target_os = "macos"), |d| {
                d.child(ui::Button::new("nomic-system").variant(ui::ButtonVariant::Ghost).child("Open System Settings").on_click(|_, _, cx| cx.open_url(MAC_MIC_PRIVACY)))
            });
        let actions = div().pt_2().child(actions);
        ui::Alert::with_actions(
            ui::Notice::Warning,
            Glyph::MicOff,
            "No audio detected from your mic",
            format!("Waffle hears nothing from {mic}. Turn up Microphone volume above, pick another input, or let Waffle use the microphone in System Settings."),
            actions,
            cx,
        )
    }

    pub(super) fn volume(&self, label: &'static str, value: &str, slider: Slider, cx: &mut Context<Self>) -> Div {
        ui::col()
            .gap_2()
            .child(
                ui::row().items_stretch()
                    .justify_between()
                    .text_size(ui::TEXT_XS)
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(palette::muted(cx))
                    .child(label)
                    .child(div().text_color(palette::strong(cx)).child(value.to_owned())),
            )
            .child(self.level_range(slider, None, cx))
    }

    // Voice activity or push to talk; push to talk shows its shortcut and release delay, voice
    // activity under Custom its sensitivity.
    pub(super) fn input_mode_card(&self, custom: bool, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let prefs = &self.prefs;
        let ptt = prefs.push_to_talk;
        let mut lines = Hairlines::default();
        let mode = |id: &'static str, title: &'static str, detail: &'static str, on_ptt: bool, line: bool, cx: &mut Context<Self>| {
            radio_row(id, line, title, detail, ptt == on_ptt, cx).on_click(cx.listener(move |this, _, _, cx| this.update_prefs(cx, |p| p.push_to_talk = on_ptt)))
        };
        let mut card = ui::Card::new(cx).child(mode("mode-vad", "Voice activity", "Transmits when you speak above the sensitivity", false, lines.next(), cx)).child(mode(
            "mode-ptt",
            "Push to talk",
            "Transmits while you hold a key",
            true,
            lines.next(),
            cx,
        ));
        if ptt {
            let ptt_index = prefs.keybinds.iter().position(|k| k.action == Action::PushToTalk);
            card = card
                .child(ui::Item::setting("ptt-shortcut", lines.next(), cx).child(ui::settings_text("Shortcut", Some("Also listed under Keybinds"), cx)).children(ptt_index.map(|i| self.keybind_recorder(i, cx).flex_basis(px(RECORDER_BASIS)).flex_shrink(1.))))
                .child(
                    stack_row("ptt-delay", lines.next(), cx)
                        .child(numbered("Push to talk release delay", "Keeps transmitting this long after you let go, so word endings aren't cut", &format!("{} ms", prefs.ptt_release_ms), cx))
                        .child(self.level_range(Slider::ReleaseDelay, None, cx)),
                );
        } else if custom {
            let auto = prefs.sensitivity_auto;
            card = card
                .child(self.switch_row(
                    SwitchRow { id: "set-auto-sensitivity", title: "Set sensitivity automatically", detail: Some("Waffle adjusts to the noise around you. When the bar fills, you're transmitting."), on: auto, enabled: true, field: |p| &mut p.sensitivity_auto },
                    lines.next(),
                    window,
                    cx,
                ))
                .child(
                    stack_row("input-sensitivity", lines.next(), cx)
                        .child(ui::settings_text("Input sensitivity", Some(if auto { "Your mic transmits when Waffle hears your voice" } else { "Your mic transmits when the level passes the handle" }), cx))
                        .child(if auto { sensitivity_track(None, self.mic_level, cx).into_any_element() } else { self.level_range(Slider::Sensitivity, Some(self.mic_level), cx) })
                        .when(!auto, |d| d.child(scale(&["\u{2212}100 dB", "0 dB"], cx))),
                );
        }
        card
    }

    // Discord's "Show advanced voice settings" rows, in its order; the first two only under Custom.
    pub(super) fn advanced_voice_rows(&self, custom: bool, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let prefs = &self.prefs;
        let vad_enabled = !prefs.push_to_talk && prefs.sensitivity_auto;
        let mut lines = Hairlines(true);
        let mut rows: Vec<AnyElement> = Vec::new();
        if custom {
            rows.push(
                self.switch_row(SwitchRow { id: "set-agc", title: "Automatic gain control", detail: Some("Adjusts your mic volume to keep you clear and steady"), on: prefs.auto_gain, enabled: true, field: |p| &mut p.auto_gain }, lines.next(), window, cx)
                    .into_any_element(),
            );
            let detail = if vad_enabled { "Turn this off if automatic sensitivity misses your voice" } else { WHY_VAD };
            rows.push(
                self.switch_row(
                    SwitchRow { id: "set-advanced-vad", title: "Advanced voice activity", detail: Some(detail), on: prefs.advanced_voice_activity, enabled: vad_enabled, field: |p| &mut p.advanced_voice_activity },
                    lines.next(),
                    window,
                    cx,
                )
                .into_any_element(),
            );
        }
        rows.push(
            self.switch_row(
                SwitchRow { id: "set-silence-warning", title: "No audio detected warning", detail: Some("Warns you in a call when Waffle hears nothing from your mic"), on: prefs.silence_warning, enabled: true, field: |p| &mut p.silence_warning },
                lines.next(),
                window,
                cx,
            )
            .into_any_element(),
        );
        rows.push(
            self.switch_row(
                SwitchRow { id: "set-device-suggestions", title: "Audio Device Suggestions", detail: Some("Show a suggestion when Waffle detects a new audio device."), on: prefs.device_suggestions, enabled: true, field: |p| &mut p.device_suggestions },
                lines.next(),
                window,
                cx,
            )
            .into_any_element(),
        );
        rows.push(
            self.switch_row(
                SwitchRow { id: "set-switch-warning", title: "Switch Voice Channel Warning", detail: Some("Show a confirmation prompt before switching to a different voice channel."), on: prefs.switch_warning, enabled: true, field: |p| &mut p.switch_warning },
                lines.next(),
                window,
                cx,
            )
            .into_any_element(),
        );
        if voice::ATTENUATION_SUPPORTED {
            rows.push(
                stack_row("attenuation", lines.next(), cx)
                    .child(ui::settings_text("Global attenuation", Some("Lowers other apps by this much while someone speaks. 0% turns it off."), cx))
                    .child(self.volume("Attenuation strength", &format!("{}%", prefs.attenuation), Slider::Attenuation, cx))
                    .into_any_element(),
            );
            rows.push(
                self.switch_row(SwitchRow { id: "set-attenuate-self", title: "When I speak", detail: Some("Lower other apps while you talk"), on: prefs.attenuate_self, enabled: true, field: |p| &mut p.attenuate_self }, lines.next(), window, cx)
                    .into_any_element(),
            );
            rows.push(
                self.switch_row(
                    SwitchRow { id: "set-attenuate-others", title: "When others speak", detail: Some("Lower other apps while anyone else talks"), on: prefs.attenuate_others, enabled: true, field: |p| &mut p.attenuate_others },
                    lines.next(),
                    window,
                    cx,
                )
                .into_any_element(),
            );
        }
        rows.push(
            self.switch_row(
                SwitchRow {
                    id: "set-qos",
                    title: "Quality of service",
                    detail: Some("Asks your router to send Waffle's voice first. Turn it off if calls drop; some routers handle it badly."),
                    on: prefs.qos,
                    enabled: true,
                    field: |p| &mut p.qos,
                },
                lines.next(),
                window,
                cx,
            )
            .into_any_element(),
        );
        ui::col().children(rows)
    }

    // Three options fit in a row, so noise suppression is a segmented control. Krisp is licensed to
    // Discord, so Advanced is DeepFilterNet, an open neural suppressor, in its place.
    pub(super) fn noise_row(&self, line: bool, _window: &mut Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let selected = match (self.prefs.noise_suppression, self.prefs.noise_mode) {
            (false, _) => 0,
            (true, NoiseMode::Standard) => 1,
            (true, NoiseMode::Advanced) => 2,
        };
        let degraded = selected == 2 && self.call.as_ref().is_some_and(|c| c.session.noise_suppression_degraded());
        let detail = if degraded {
            ui::row()
                .items_start()
                .gap_1()
                .text_size(ui::TEXT_XS)
                .font_weight(FontWeight::NORMAL)
                .text_color(palette::warning_ink(cx))
                .child(Icon::new(Glyph::WarningBold).size(ui::ICON_SM).flex_none())
                .child(div().flex_1().min_w_0().child("Your computer couldn't run DeepFilterNet in real time, so this call uses Standard."))
        } else {
            div().text_size(ui::TEXT_XS).text_color(palette::muted(cx)).child("Reduces background noise from your mic. Advanced is powered by DeepFilterNet.")
        };
        let this = cx.entity().downgrade();
        let control = ui::Tabs::new("set-noise").labels(&["None", "Standard", "Advanced"]).value(selected).on_value_change(move |i, _, cx| {
                this.update(cx, |this, cx| {
                    this.update_prefs(cx, |p| match i {
                        0 => p.noise_suppression = false,
                        1 => (p.noise_suppression, p.noise_mode) = (true, NoiseMode::Standard),
                        _ => (p.noise_suppression, p.noise_mode) = (true, NoiseMode::Advanced),
                    })
                })
                .ok();
            });
        ui::Item::setting("noise", line, cx).child(ui::settings_text("Noise suppression", None::<&str>, cx).child(detail)).child(control.flex_none())
    }

    // A switch row toggles from anywhere on it. A disabled one dims its switch and says why.
    pub(super) fn switch_row(&self, spec: SwitchRow, line: bool, _window: &mut Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let SwitchRow { id, title, detail, on, enabled, field } = spec;
        let text = if enabled {
            ui::settings_text(title, detail, cx)
        } else {
            ui::col().min_h_0()
                .flex_1()
                .gap_0p5()
                .child(ui::line(title).font_weight(FontWeight::NORMAL).text_color(palette::muted(cx)))
                .child(ui::row().gap_1().text_size(ui::TEXT_XS).text_color(palette::muted(cx)).child(Icon::new(Glyph::Info).size(ui::ICON_SM)).children(detail))
        };
        let switch = ui::Switch::new(id).checked(on);
        let row = ui::Item::setting(SharedString::from(format!("row-{id}")), line, cx).child(text);
        if !enabled {
            return row.child(div().opacity(0.45).child(switch));
        }
        ui::settings_choice(row, cx).child(switch).on_click(cx.listener(move |this, _, _, cx| {
            this.update_prefs(cx, |p| {
                let value = field(p);
                *value = !*value;
            })
        }))
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn device_picker(&self, select: Select, glyph: Glyph, devices: &[(String, String)], chosen: Option<&str>, height: f32, cx: &mut Context<Self>) -> AnyElement {
        let mut options = vec![(String::new(), "Default".to_owned())];
        options.extend(devices.iter().cloned());
        let value = device_label(chosen, devices, &self.prefs.device_names);
        if let Some(id) = chosen.filter(|id| !devices.iter().any(|(d, _)| d == id)) {
            options.push((id.to_owned(), value.clone()));
        }
        self.select_field(select, Some(glyph), &options, chosen.unwrap_or(""), value.into(), height, cx)
    }

    // Names the chosen devices while they're plugged in, for when they aren't.
    pub(super) fn remember_device_names(&mut self) {
        let Some(view) = &self.settings else { return };
        let prefs = &self.prefs;
        let chosen = [(&prefs.input_device, &view.devices.inputs), (&prefs.output_device, &view.devices.outputs), (&prefs.camera, &view.devices.cameras)];
        let names: HashMap<String, String> = chosen
            .into_iter()
            .filter_map(|(id, devices)| {
                let id = id.as_ref()?;
                let name = devices.iter().find(|(d, _)| d == id).map(|(_, name)| name).or_else(|| prefs.device_names.get(id))?;
                Some((id.clone(), name.clone()))
            })
            .collect();
        if names != self.prefs.device_names {
            self.prefs.device_names = names;
            self.prefs.save();
        }
    }

    // A dropdown trigger whose list rises from it; the chosen option carries a check.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn select_field(&self, select: Select, glyph: Option<Glyph>, options: &[(String, String)], chosen: &str, value: SharedString, height: f32, cx: &mut Context<Self>) -> AnyElement {
        let open = self.settings.as_ref().and_then(|s| s.select) == Some(select);
        let field = ui::Select::new(SharedString::from(format!("select-{select:?}")), glyph, value, open, cx).h(px(height)).on_click(cx.listener(move |this, _, _, cx| {
            if let Some(s) = &mut this.settings {
                s.select = if s.select == Some(select) { None } else { Some(select) };
            }
            // lint-allow(global-notify): the settings window is built in Waffle's own render_root, not in a column, so only an app redraw shows this change
            cx.notify();
        }));
        let list = open.then(|| {
            let (this, close) = (cx.entity(), cx.entity());
            let dismiss = move |_: &mut Window, cx: &mut App| {
                close.update(cx, |this, cx| {
                    if let Some(s) = &mut this.settings {
                        s.select = None;
                    }
                    // lint-allow(global-notify): the settings window is built in Waffle's own render_root, not in a column, so only an app redraw shows this change
                    cx.notify();
                })
            };
            ui::Select::options(SharedString::from(format!("options-{select:?}")), options, chosen, height, move |id, window, cx| this.update(cx, |this, cx| this.choose(select, &id, window, cx)), dismiss, cx)
        });
        div().relative().w_full().child(field).children(list).into_any_element()
    }

    pub(super) fn choose(&mut self, select: Select, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let device = (!id.is_empty()).then(|| id.to_owned());
        if let Some(s) = &mut self.settings {
            s.select = None;
        }
        if select == Select::JoinActivity {
            return self.set_join_activity_default(id.parse().unwrap_or(0), cx);
        }
        match select {
            Select::DmServer => return self.choose_dm_server(id, cx),
            Select::Media(kind, place) => return self.choose_media_filter(kind, place, id.parse().unwrap_or(0), cx),
            Select::NewServerLevel => return self.update_prefs(cx, |p| p.extras.new_servers.level = id.parse().ok()),
            Select::ActivitySort => return self.sort_activity_servers(id, cx),
            _ => {}
        }
        if select == Select::EntranceSound {
            let guild = self.soundboard.entrance_choices().into_iter().find(|s| s.id == id).map(|s| s.guild_id);
            return self.set_entrance_sound("0", guild.map(|g| (id.to_owned(), g)), cx);
        }
        if matches!(select, Select::UiFont | Select::MonoFont) {
            self.update_prefs(cx, |p| match select {
                Select::UiFont => p.ui_font = id.to_owned(),
                _ => p.mono_font = id.to_owned(),
            });
            palette::sync(window, cx);
            return window.refresh();
        }
        self.update_prefs(cx, |p| match select {
            Select::Microphone => p.input_device = device,
            Select::Speaker => p.output_device = device,
            Select::Camera => p.camera = device,
            Select::Action(index) => {
                let action = Action::ALL.into_iter().find(|a| format!("{a:?}") == id).unwrap_or(Action::Unassigned);
                if let Some(bind) = p.keybinds.get_mut(index) {
                    bind.action = action;
                }
            }
            Select::KeybindChannel(index) => {
                if let Some(bind) = p.keybinds.get_mut(index) {
                    bind.channel = device;
                }
            }
            Select::UiFont | Select::MonoFont | Select::JoinActivity | Select::EntranceSound | Select::DmServer | Select::Media(..) | Select::NewServerLevel | Select::ActivitySort => {}
        });
        self.remember_device_names();
        if select == Select::Camera && self.settings.as_ref().is_some_and(|s| s.camera_test.is_some()) {
            self.test_camera(cx);
        }
    }

    // Test video: the picked camera in the section's tile, until Stop video, another page or closing Settings.
    pub(crate) fn test_camera(&mut self, cx: &mut Context<Self>) {
        let preview = crate::camera_preview::CameraPreview::settings(self, cx);
        if let Some(s) = &mut self.settings {
            s.camera_test = preview;
        }
        // lint-allow(global-notify): the settings window is built in Waffle's own render_root, not in a column, so only an app redraw shows this change
        cx.notify();
    }

    pub(crate) fn stop_camera_test(&mut self, cx: &mut Context<Self>) {
        if let Some(s) = &mut self.settings {
            s.camera_test = None;
        }
        // lint-allow(global-notify): the settings window is built in Waffle's own render_root, not in a column, so only an app redraw shows this change
        cx.notify();
    }

    pub(super) fn level_range(&self, slider: Slider, level: Option<f32>, cx: &mut Context<Self>) -> AnyElement {
        let (key, fraction) = (SharedString::from(format!("{slider:?}")), slider.fraction(&self.prefs));
        let set = move |this: &mut Waffle, f: f32, cx: &mut Context<Waffle>| this.update_prefs(cx, |p| slider.set(p, f));
        match slider {
            Slider::Sensitivity => self.sensitivity_range(key, fraction, level, set, cx),
            _ => self.range(key, fraction, None, set, cx),
        }
    }

    // A 0 to 1 setting on Waffle's slider; `step` is what an arrow key moves it by.
    pub(crate) fn range(&self, key: SharedString, fraction: f32, step: Option<f32>, on_set: impl Fn(&mut Waffle, f32, &mut Context<Waffle>) + 'static, cx: &mut Context<Self>) -> AnyElement {
        let this = cx.weak_entity();
        ui::Slider::new(SharedString::from(format!("slider-{key}")))
            .value(fraction)
            .when_some(step, |slider, step| slider.step(step))
            .on_value_change(move |f, _, cx| {
                this.update(cx, |this, cx| on_set(this, f, cx)).ok();
            })
            .into_any_element()
    }

    // The sensitivity slider draws the live level under its handle; click or drag anywhere on it.
    fn sensitivity_range(&self, key: SharedString, fraction: f32, level: Option<f32>, on_set: impl Fn(&mut Waffle, f32, &mut Context<Waffle>) + Clone + 'static, cx: &mut Context<Self>) -> AnyElement {
        let bounds = self.slider_bounds.clone();
        let record = bounds.clone();
        let track = sensitivity_track(Some(fraction), level.unwrap_or(crate::SILENCE_DB), cx);
        let (down_key, drag_key, move_key, record_key) = (key.clone(), key.clone(), key.clone(), key.clone());
        let set = move |this: &mut Waffle, key: &SharedString, x: Pixels, cx: &mut Context<Waffle>| {
            let Some(b) = bounds.borrow().get(key).copied() else { return };
            on_set(this, (x - b.left()) / b.size.width, cx);
        };
        let set_drag = set.clone();
        div()
            .id(SharedString::from(format!("slider-{key}")))
            .relative()
            .h_6()
            .w_full()
            .cursor_pointer()
            .child(canvas(move |b, _, _| { record.borrow_mut().insert(record_key.clone(), b); }, |_, _, _, _| {}).absolute().size_full())
            .child(track)
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, e: &gpui_kit::MouseDownEvent, _, cx| set(this, &down_key, e.position.x, cx)))
            .on_drag(SliderDrag(drag_key), |drag, _, _, cx| cx.new(|_| drag.clone()))
            .on_drag_move::<SliderDrag>(cx.listener(move |this, e: &gpui_kit::DragMoveEvent<SliderDrag>, _, cx| {
                if e.drag(cx).0 == move_key {
                    set_drag(this, &move_key, e.event.position.x, cx);
                }
            }))
            .into_any_element()
    }
}

// What a device picker shows: a chosen device that isn't there is still the one chosen.
fn device_label(chosen: Option<&str>, devices: &[(String, String)], names: &HashMap<String, String>) -> String {
    let Some(id) = chosen else { return "Default".to_owned() };
    match devices.iter().find(|(d, _)| d == id) {
        Some((_, name)) => name.clone(),
        None => format!("{} (not connected)", names.get(id).map_or("Chosen device", String::as_str)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unplugged_device_keeps_its_name() {
        let devices = [("a".to_owned(), "Yeti".to_owned())];
        let names = HashMap::from([("b".to_owned(), "Shure".to_owned())]);
        assert_eq!(device_label(None, &devices, &names), "Default");
        assert_eq!(device_label(Some("a"), &devices, &names), "Yeti");
        assert_eq!(device_label(Some("b"), &devices, &names), "Shure (not connected)");
        assert_eq!(device_label(Some("c"), &devices, &names), "Chosen device (not connected)");
    }
}
