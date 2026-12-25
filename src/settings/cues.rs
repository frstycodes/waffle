// The rows that turn each sound off, on Notifications and on Voice & Video.
use super::*;

const CUE_ROW_HEIGHT: f32 = 52.;

impl Waffle {
    pub(super) fn notifications_page(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<Section> {
        let mut lines = Hairlines::default();
        let off = registry::SETTINGS.iter().find(|s| s.id == "all-sounds-off").expect("the switch over every sound is in the registry");
        let rows: Vec<AnyElement> = NOTIFY_CUES.iter().map(|&(id, label, cue)| self.cue_row(id, label, cue, lines.next(), window, cx)).collect();
        let one_ping = registry::SETTINGS.iter().find(|s| s.id == "one-ping-per-dm").expect("one ping per DM is in the registry");
        let one_ping = self.toggle_row(one_ping, registry::Toggle::OnePingPerDm, lines.next(), window, cx);
        let volume = self.cue_volume_row(lines.next(), cx);
        let off = self.toggle_row(off, registry::Toggle::AllSoundsOff, lines.next(), window, cx);
        let sounds = Section::keyed(
            "Sounds",
            ui::settings_group("Sounds", cx)
                .child(ui::Card::new(cx).children(rows).child(one_ping).child(volume).child(off))
                .child(ui::settings_caption("Sounds Waffle plays for new direct messages, mentions and incoming calls. Voice sounds are under Voice and video.", cx)),
        );
        vec![sounds, self.mobile_delay_section(cx), self.new_servers_section(window, cx), self.emails_section(cx)]
    }

    pub(super) fn sounds_group(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let more = self.settings.as_ref().is_some_and(|s| s.more_sounds);
        let mut lines = Hairlines::default();
        let first: Vec<AnyElement> = VOICE_CUES.iter().map(|&(id, label, cue)| self.cue_row(id, label, cue, lines.next(), window, cx)).collect();
        let expander = expander_row(
            "more-sounds",
            lines.next(),
            &if more { format!("Hide {} sounds", MORE_CUES.len()) } else { format!("Show {} more sounds", MORE_CUES.len()) },
            "Camera on, Voice disconnected, PTT activate, and more",
            more,
            window,
            cx,
        )
        .on_click(cx.listener(|this, _, _, cx| {
            if let Some(s) = &mut this.settings {
                s.more_sounds = !s.more_sounds;
            }
            // lint-allow(global-notify): the settings window is built in Waffle's own render_root, not in a column, so only an app redraw shows this change
            cx.notify();
        }));
        let mut body = Hairlines(true);
        let rest = more.then(|| reveal("more-sounds-body", ui::col().children(MORE_CUES.iter().map(|&(id, label, cue)| self.cue_row(id, label, cue, body.next(), window, cx)))));
        ui::settings_group("Sounds", cx).child(ui::Card::new(cx).children(first).child(expander).children(rest)).child(match self.prefs.all_sounds_off {
            true => ui::settings_warning("Sounds are currently disabled. You can change this in Notifications.", cx),
            false => ui::settings_caption("Message and mention sounds are under Notifications.", cx),
        })
    }

    // A sound cue: its preview button beside its switch.
    pub(super) fn cue_row(&self, id: &'static str, title: &'static str, cue: Cue, line: bool, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let here = cue == Cue::MessageHere;
        let on = if here { self.prefs.message_here_sound } else { !self.prefs.silenced_cues.contains(&cue) };
        let detail = here.then_some("Play a unique sound when there\u{2019}s a new message in the channel you\u{2019}re currently reading.");
        let play = ui::Button::new(SharedString::from(format!("preview-{id}"))).variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::IconSm).icon(Glyph::Play).tooltip_text(format!("Preview {title}"))
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                sounds::preview(cue);
            });
        // Discord greys this one out while no sound can play.
        let switch = ui::Switch::new(id).checked(on).disabled(here && self.prefs.all_sounds_off).on_click(cx.listener(move |this, _, _, cx| {
            this.update_prefs(cx, |p| match p.silenced_cues.iter().position(|c| *c == cue) {
                Some(i) => {
                    p.silenced_cues.remove(i);
                }
                None if here => p.message_here_sound = !p.message_here_sound,
                None => p.silenced_cues.push(cue),
            })
        }));
        // GAP: the play button turns into the mini wave while its sound plays; sounds.rs doesn't report
        // playback yet.
        ui::Item::setting(SharedString::from(format!("cue-{id}")), line, cx)
            .min_h(px(CUE_ROW_HEIGHT))
            .child(ui::settings_text(title, detail, cx))
            .child(ui::row().gap_2().flex_none().child(play).child(switch))
            .into_any_element()
    }
}
