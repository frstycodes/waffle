// The setup after the first sign-in: how Waffle looks, its icon, how it reads, when it interrupts and whether it hears
// you, each step next to a window that changes as you pick (design/rebrand/onboard.js). Everything here is an ordinary
// setting, drawn with the settings pages' own controls. It ends on the places you open most (`dive`). Shown once.
use std::time::{Duration, Instant};

use gpui_kit::{AnyElement, App, Context, Entity, FocusHandle, FontWeight, SharedString, Window, div, prelude::*, px};

use super::{
    CHAT_FONT_DEFAULT, CHAT_FONT_SIZES, Density, Hairlines, Page, Prefs, Select, SettingsView,
    accessibility::marks,
    meter::mic_wave,
    proto::Flag,
    registry::{SETTINGS, Setting, Toggle},
};
use crate::{
    Waffle,
    app_icon::AppIcon,
    icons::Glyph,
    login::frame::{self, Entrance},
    palette,
    sounds::Cue,
    ui,
    wallpaper::Wallpaper,
};

mod arrivals;
mod dive;
mod opening;
mod glass_scene;
mod places;
pub(crate) mod preview;
mod stand_in;
mod try_out;

pub use stand_in::PICTURES;
pub(crate) use try_out::TryOut;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Debug)]
pub enum Step {
    Look,
    Glass,
    Icon,
    Comfort,
    Alerts,
    Sound,
}

impl Step {
    const ALL: [Step; 6] = [Step::Look, Step::Glass, Step::Icon, Step::Comfort, Step::Alerts, Step::Sound];

    fn words(self) -> (&'static str, &'static str) {
        match self {
            Step::Look => ("Make it yours", "Your window changes as you pick."),
            Step::Glass => ("Clear as glass", "Turn floating buttons, menus and bars into Liquid Glass."),
            Step::Icon => ("Pick an app icon", "You'll be looking for it all day."),
            Step::Comfort => ("Get comfortable", "Messages should be easy on your eyes."),
            Step::Alerts => ("When should Waffle bark?", "It keeps quiet about everything else."),
            Step::Sound => ("Sound check", "So nobody has to say \u{201c}you're muted\u{201d}."),
        }
    }

    // The steps that are about the icon show the Dock it's in.
    fn docked(self) -> bool {
        matches!(self, Step::Icon | Step::Alerts)
    }

    // Whether this computer and these settings have what it asks about.
    fn offered(self, prefs: &Prefs) -> bool {
        match self {
            Step::Glass => !prefs.stays_solid(),
            Step::Look | Step::Icon | Step::Comfort | Step::Alerts | Step::Sound => true,
        }
    }

    // Whether its setting was never chosen, which is what brings it up for someone who did the setup before it had this
    // step (`try_out`). A new step's setting starts as None in `Prefs`; the first five are older than the setup.
    fn unset(self, prefs: &Prefs) -> bool {
        match self {
            Step::Glass => prefs.glass.is_none(),
            Step::Look | Step::Icon | Step::Comfort | Step::Alerts | Step::Sound => false,
        }
    }

    // It was asked, so what's set now is the answer.
    fn settle(self, prefs: &mut Prefs) {
        match self {
            Step::Glass => prefs.glass = Some(prefs.glazed()),
            Step::Look | Step::Icon | Step::Comfort | Step::Alerts | Step::Sound => {}
        }
    }

    fn all(prefs: &Prefs) -> Vec<Step> {
        Self::ALL.into_iter().filter(|step| step.offered(prefs)).collect()
    }

    fn beside(self, by: isize, steps: &[Step]) -> Option<Step> {
        let at = steps.iter().position(|step| *step == self)?;
        steps.get(at.checked_add_signed(by)?).copied()
    }
}

pub struct FirstRun {
    step: Step,
    // Ids of the places you open most, most first (`places`).
    frequent: Vec<String>,
    // When an icon was last picked: it hops in the preview's Dock.
    hopped: Option<Instant>,
    // Past the questions: the last screen, over the whole window.
    dive: Option<dive::Dive>,
    keyboard: Option<Keyboard>,
    // The first question's pieces come up one after another.
    entering: bool,
    // The first launch was muted, so the way out is silent too.
    muted: bool,
    // The Waffle the preview shows (`stand_in`).
    stand_in: Option<Entity<Waffle>>,
}

// The setup's hold on the keyboard, and what had it before.
struct Keyboard {
    focus: FocusHandle,
    before: Option<FocusHandle>,
}

impl FirstRun {
    fn new(step: Step) -> Self {
        Self { step, frequent: Vec::new(), hopped: None, dive: None, keyboard: None, entering: false, muted: false, stand_in: None }
    }
}

// How long the preview takes to follow a change of step.
const GLIDE: Duration = Duration::from_millis(340);

// The two cues a message makes, one switch here.
const MESSAGE_CUES: [Cue; 2] = [Cue::Message, Cue::Mention];
// Icons and wallpapers across before the row wraps.
const ACROSS: usize = 3;
const BIG_ICON: f32 = 76.;
const SWATCH_HEIGHT: f32 = 56.;
const PICKER_HEIGHT: f32 = 40.;

impl Waffle {
    // The setup follows the first launch's sign-in, coming up with the face tossed into it.
    pub(crate) fn begin_first_run(&mut self, muted: bool) {
        self.first_run = Some(FirstRun { entering: true, muted, ..FirstRun::new(Step::Look) });
    }

    // The first question on its way in, without the preview's dog and face, which are arriving: the preview is `fallen`
    // down the window. The same elements as `render_first_run`'s, so nothing starts over when that takes over.
    pub(crate) fn first_run_arriving(&mut self, fallen: f32, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let questions = self.first_run_questions(window, cx);
        let preview = self.first_run_window(Step::Look, fallen, window, cx);
        // lint-allow(raw-floating): ui::Popover::floating places a card; this is the whole window
        div().id("first-run").absolute().inset_0().occlude().child(questions).child(preview).into_any_element()
    }

    #[cfg(debug_assertions)]
    pub(crate) fn demo_first_run(&mut self, step: usize) {
        self.first_run = Some(FirstRun::new(Step::ALL[step.min(Step::ALL.len() - 1)]));
    }

    // Whether the setup hides the app under it.
    pub(crate) fn first_run_covers(&self) -> bool {
        self.first_run.as_ref().is_some_and(|run| !run.dive.as_ref().is_some_and(dive::Dive::leaving))
    }

    fn first_run_go(&mut self, step: Step, cx: &mut Context<Self>) {
        self.leave_sound_check();
        if let Some(run) = &mut self.first_run {
            (run.step, run.entering) = (step, false);
        }
        // lint-allow(global-notify): the setup fills the window; no column is drawn under it
        cx.notify();
    }

    // The questions are over, answered or skipped: on to the last screen.
    pub(crate) fn end_first_run(&mut self, cx: &mut Context<Self>) {
        let Some(run) = self.first_run.as_ref().filter(|run| run.dive.is_none()) else { return };
        let places = self.usual_places(&run.frequent, dive::MOST);
        self.update_prefs(cx, |prefs| Step::all(prefs).into_iter().for_each(|step| step.settle(prefs)));
        self.leave_sound_check();
        if let Some(run) = &mut self.first_run {
            run.dive = Some(dive::Dive::new(run.step, places));
        }
        // lint-allow(global-notify): the last screen fills the window; no column is drawn under it
        cx.notify();
    }

    // The sound check borrows the settings window's own state (its open list, its devices, a key being recorded).
    fn leave_sound_check(&mut self) {
        self.stop_mic_test();
        self.settings = None;
    }

    // While the setup covers the app it has the keyboard, or Tab would stay with the chat box hidden under it.
    fn hold_keyboard(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<FocusHandle> {
        let covers = self.first_run_covers();
        let keyboard = self.first_run.as_mut()?.keyboard.get_or_insert_with(|| Keyboard { focus: cx.focus_handle(), before: window.focused(cx) });
        if covers && !keyboard.focus.contains_focused(window, cx) {
            window.focus(&keyboard.focus, cx);
        }
        Some(keyboard.focus.clone())
    }

    pub(crate) fn render_first_run(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let focus = self.hold_keyboard(window, cx)?;
        if self.first_run.as_ref()?.dive.is_some() {
            return self.render_dive(&focus, Self::first_run_questions, window, cx);
        }
        let step = self.first_run.as_ref()?.step;
        let questions = self.first_run_questions(window, cx);
        let preview = self.first_run_preview(step, window, cx);
        // lint-allow(raw-floating): ui::Popover::floating places a card; this is the whole window
        Some(div().id("first-run").track_focus(&focus).absolute().inset_0().occlude().child(questions).child(preview).into_any_element())
    }

    // The questions, and the coloured panel the preview stands in.
    fn first_run_questions(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let step = self.first_run.as_ref().map_or(Step::Look, |run| run.step);
        let (title, detail) = step.words();
        let answers = self.step_answers(step, window, cx);
        let steps = Step::all(&self.prefs);
        let at = steps.iter().position(|one| *one == step).unwrap_or(0);
        let entrance = Entrance { rise: self.first_run.as_ref().is_some_and(|run| run.entering).then_some(0), ..Entrance::NONE };
        let body = ui::col().w_full().child(entrance.piece(0., frame::heading(title, detail, cx))).child(entrance.piece(1., answers)).into_any_element();
        let skip = ui::Button::new("first-run-skip").variant(ui::ButtonVariant::Ghost).child("Skip setup").on_click(cx.listener(|this, _, _, cx| this.end_first_run(cx)));
        let next_step = step.beside(1, &steps);
        let back = step.beside(-1, &steps).map(|to| ui::Button::new("first-run-back").variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::Lg).child("Back").on_click(cx.listener(move |this, _, _, cx| this.first_run_go(to, cx))));
        let next = ui::Button::new("first-run-next").size(ui::ButtonSize::Lg).child(if next_step.is_none() { "Finish setup" } else { "Continue" }).on_click(cx.listener(move |this, _, _, cx| match next_step {
            Some(to) => this.first_run_go(to, cx),
            None => this.end_first_run(cx),
        }));
        let count = div().text_size(ui::TEXT_DETAIL).text_color(palette::muted(cx)).child(format!("{} of {}", at + 1, steps.len()));
        let foot = ui::row()
            .h_10()
            .child(ui::row().flex_1().children(back))
            .child(count)
            .child(ui::row().flex_1().justify_end().child(next));
        let foot = entrance.piece(2., foot);
        let scroll = ["first-run-look", "first-run-glass-step", "first-run-icon", "first-run-comfort", "first-run-alerts", "first-run-sound"][step as usize];
        let left = frame::Column { id: scroll, end: Some(skip.into_any_element()), body, foot: foot.into_any_element() };
        frame::columns(left, frame::panel(window, cx).child(frame::ground()), entrance, window, cx)
    }

    // A step's controls, in the setup and in `try_out`.
    fn step_answers(&mut self, step: Step, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        match step {
            Step::Look => self.look_step(window, cx),
            Step::Glass => self.glass_step(window, cx),
            Step::Icon => self.icon_step(cx),
            Step::Comfort => self.comfort_step(cx),
            Step::Alerts => self.alerts_step(window, cx),
            Step::Sound => self.sound_step(window, cx),
        }
    }

    fn glass_step(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let later = div().w_full().px_1().text_size(ui::TEXT_DETAIL).line_height(ui::LINE_DETAIL).text_color(palette::muted(cx)).child("You can change this in Settings under Appearance.");
        ui::col().gap_4().child(self.glass_switch(window, cx)).child(later).into_any_element()
    }

    fn look_step(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let page = palette::surface(palette::Level::Page, cx);
        let colours = self.coat_picks(page, cx).w_full().justify_between();
        ui::col().gap_6().child(part("Theme", None, self.theme_picks(window, cx), cx)).child(part("Primary colour", Some(palette::coat().label().into()), colours, cx)).into_any_element()
    }

    // The colour's own icon, then the one-offs; the other colours' icons are in Settings.
    fn icon_step(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let icons: Vec<AppIcon> = std::iter::once(AppIcon::of(palette::coat())).chain(AppIcon::SPECIAL).collect();
        let rows: Vec<_> = icons
            .chunks(ACROSS)
            .map(|row| {
                ui::row().items_stretch().gap_2().children(row.iter().map(|&icon| {
                    let on = icon == self.prefs.app_icon;
                    self.icon_tile(icon.label(), icon, BIG_ICON, on, cx).flex_1().min_w_0().on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(run) = &mut this.first_run {
                            run.hopped = Some(Instant::now());
                        }
                        this.update_prefs(cx, |prefs| prefs.app_icon = icon);
                        icon.apply();
                    }))
                }))
            })
            .collect();
        let more = div().w_full().px_1().text_size(ui::TEXT_DETAIL).line_height(ui::LINE_DETAIL).text_color(palette::muted(cx)).child("The other colours have icons too, in Settings under Appearance.");
        ui::col().gap_5().child(ui::col().gap_2().children(rows)).child(more).into_any_element()
    }

    fn comfort_step(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let size = self.prefs.chat_font_size;
        let at = CHAT_FONT_SIZES.iter().position(|s| *s >= size).unwrap_or(CHAT_FONT_SIZES.len() - 1);
        let slider = self.stepped("chat-font-size", CHAT_FONT_SIZES.len(), at, |this, i, cx| this.update_prefs(cx, |p| p.chat_font_size = CHAT_FONT_SIZES[i]), cx);
        let default = marks([("Default".into(), size == CHAT_FONT_DEFAULT)], cx).flex_none();
        let letter = |size| div().flex_none().text_size(size).font_weight(FontWeight::SEMIBOLD).text_color(palette::strong(cx)).child("A");
        // The default is the middle stop, so its name sits halfway along.
        let under = ui::row()
            .child(ui::row().flex_1().child(letter(ui::TEXT_XS)))
            .child(default)
            .child(ui::row().flex_1().justify_end().child(letter(ui::TEXT_LG)));
        let slider = ui::col().gap_1().child(slider).child(under);
        let this = cx.entity().downgrade();
        let spacing = ui::Tabs::new("first-run-density").stretch().labels(&["Compact", "Default", "Spacious"]).value(self.prefs.ui_density as usize).on_value_change(move |i, _, cx| {
            let density = [Density::Compact, Density::Default, Density::Spacious][i.min(2)];
            this.update(cx, |this, cx| this.update_prefs(cx, |p| p.ui_density = density)).ok();
        });
        // Christmas comes on by itself, so it's only offered while it's the one that's on.
        let current = self.prefs.chat_wallpaper;
        let shown: Vec<Wallpaper> = Wallpaper::ALL.into_iter().filter(|w| *w != Wallpaper::Christmas || current == *w).collect();
        let walls: Vec<_> = shown
            .chunks(ACROSS)
            .map(|row| {
                let cards: Vec<_> = row.iter().map(|&w| self.wallpaper_card(w, div().w_full().h(px(SWATCH_HEIGHT)), cx).flex_1().min_w_0()).collect();
                // A short last row keeps the width of the ones over it, so its gaps carry a card's own padding.
                ui::row().items_stretch().gap_2().children(cards).children((row.len()..ACROSS).map(|_| div().flex_1().p_3()))
            })
            .collect();
        let walls = ui::col().gap_1().children(walls);
        ui::col()
            .gap_6()
            .child(part("Text size", Some(format!("{size}px").into()), slider, cx))
            .child(part("Spacing", None, spacing, cx))
            .child(part("Chat wallpaper", None, walls, cx))
            .into_any_element()
    }

    fn alerts_step(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let sounds = !MESSAGE_CUES.iter().all(|cue| self.prefs.silenced_cues.contains(cue));
        let sound_row = ui::settings_choice(ui::Item::setting("first-run-sounds", true, cx), cx)
            .child(ui::settings_text("Message sounds", Some("A short sound for direct messages and mentions"), cx))
            .child(ui::Switch::new("first-run-sounds-switch").checked(sounds))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.update_prefs(cx, |p| {
                    p.silenced_cues.retain(|cue| !MESSAGE_CUES.contains(cue));
                    if sounds {
                        p.silenced_cues.extend(MESSAGE_CUES);
                    }
                })
            }));
        ui::Card::new(cx)
            .child(self.toggle_row(toggle(Toggle::DesktopNotifications), Toggle::DesktopNotifications, false, window, cx))
            .child(sound_row)
            .child(self.toggle_row(toggle(Toggle::Notify(Flag::FriendOnline)), Toggle::Notify(Flag::FriendOnline), true, window, cx))
            .child(self.toggle_row(toggle(Toggle::DockBadge), Toggle::DockBadge, true, window, cx))
            .into_any_element()
    }

    fn sound_step(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let view = self.settings.get_or_insert_with(|| SettingsView::new(Page::VoiceVideo));
        let (inputs, outputs) = (view.devices.inputs.clone(), view.devices.outputs.clone());
        let prefs = self.prefs.clone();
        let testing = self.mic_test.is_some();
        let input = self.device_picker(Select::Microphone, Glyph::Mic, &inputs, prefs.input_device.as_deref(), PICKER_HEIGHT, cx);
        let output = self.device_picker(Select::Speaker, Glyph::Headphones, &outputs, prefs.output_device.as_deref(), PICKER_HEIGHT, cx);
        let test = ui::Button::new("first-run-mic-test")
            .variant(ui::ButtonVariant::Secondary)
            .icon(if testing { Glyph::Stop } else { Glyph::Mic })
            .child(if testing { "Stop testing" } else { "Test mic" })
            .on_click(cx.listener(|this, _, _, cx| this.toggle_mic_test(cx)));
        let this = cx.entity().downgrade();
        let mode = ui::Tabs::new("first-run-mode").stretch().labels(&["Voice activity", "Push to talk"]).value(usize::from(prefs.push_to_talk)).on_value_change(move |i, _, cx| {
            this.update(cx, |this, cx| this.update_prefs(cx, |p| p.push_to_talk = i == 1)).ok();
        });
        let mut lines = Hairlines::default();
        let mut more = ui::Card::new(cx);
        if prefs.push_to_talk {
            let index = prefs.keybinds.iter().position(|k| k.action == super::Action::PushToTalk);
            more = more.child(ui::Item::setting("first-run-ptt", lines.next(), cx).child(ui::settings_text("Shortcut", Some("Hold it to talk"), cx)).children(index.map(|i| self.keybind_recorder(i, cx).flex_none())));
        }
        let suppress = ui::settings_choice(ui::Item::setting("first-run-noise", lines.next(), cx), cx)
            .child(ui::settings_text("Noise suppression", Some("Leaves out fans, keyboards and dogs"), cx))
            .child(ui::Switch::new("first-run-noise-switch").checked(prefs.noise_suppression))
            .on_click(cx.listener(|this, _, _, cx| this.update_prefs(cx, |p| p.noise_suppression = !p.noise_suppression)));
        let trouble = self.voice_error.clone().map(|error| ui::FieldError::new(error, cx));
        let _ = window;
        ui::col()
            .gap_5()
            .child(part("Microphone", None, input, cx))
            .child(part("Speaker", None, output, cx))
            .child(ui::col().gap_2().child(ui::row().gap_4().child(test.flex_none()).child(mic_wave(self.mic_level, testing, cx).min_w_0().overflow_hidden())).children(trouble))
            .child(part("Input mode", None, mode, cx))
            .child(more.child(suppress))
            .into_any_element()
    }
}

// One question: its name, what it's set to where that isn't plain from the control, and the control.
fn part(name: &'static str, now: Option<SharedString>, control: impl IntoElement, cx: &App) -> gpui_kit::Div {
    let name = div().font_weight(FontWeight::SEMIBOLD).text_color(palette::strong(cx)).child(name);
    let now = now.map(|now| div().text_size(ui::TEXT_DETAIL).text_color(palette::muted(cx)).child(now));
    ui::col().w_full().gap_2().child(ui::row().justify_between().child(name).children(now)).child(control)
}

fn toggle(toggle: Toggle) -> &'static Setting {
    SETTINGS.iter().find(|s| s.control == super::registry::Control::Switch(toggle)).expect("the switch is in the registry")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_text_size_is_the_middle_stop() {
        assert_eq!(CHAT_FONT_SIZES[CHAT_FONT_SIZES.len() / 2], CHAT_FONT_DEFAULT);
        assert_eq!(CHAT_FONT_SIZES.len() % 2, 1);
    }

    #[test]
    fn steps_go_forward_and_back_and_stop_at_the_ends() {
        let steps = [Step::Look, Step::Icon, Step::Sound];
        assert_eq!(Step::Look.beside(-1, &steps), None);
        assert_eq!(Step::Look.beside(1, &steps), Some(Step::Icon));
        assert_eq!(Step::Sound.beside(1, &steps), None);
        assert_eq!(Step::Sound.beside(-1, &steps), Some(Step::Icon));
    }

    #[test]
    fn a_step_is_unset_until_it_was_asked() {
        let mut prefs = Prefs::default();
        assert!(Step::Glass.unset(&prefs));
        for step in Step::ALL {
            step.settle(&mut prefs);
            assert!(!step.unset(&prefs), "{step:?}");
        }
    }

    #[test]
    fn settling_keeps_what_was_chosen() {
        let mut prefs = Prefs { glass: Some(false), ..Default::default() };
        Step::Glass.settle(&mut prefs);
        assert_eq!(prefs.glass, Some(false));
    }

    #[test]
    fn a_settings_file_from_before_glass_leaves_it_unset() {
        let old: Prefs = serde_json::from_str(r#"{"theme":"Dark"}"#).expect("an old file");
        assert!(Step::Glass.unset(&old) && old.glazed());
    }

    #[test]
    fn its_switches_are_in_the_registry() {
        for one in [Toggle::DesktopNotifications, Toggle::Notify(Flag::FriendOnline), Toggle::DockBadge] {
            assert!(!toggle(one).title.is_empty());
        }
    }
}
