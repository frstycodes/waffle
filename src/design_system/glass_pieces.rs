// The Glass page's working pieces: menus and their buttons, what floats, switches, and the controls over
// pictures and calls, each the app's own component over something worth seeing through it.
use super::*;
use crate::ui::{OnPress as _, ButtonScope, ButtonSize, ButtonVariant, GlassVariant};

const FLOATING_HEIGHT: f32 = 420.;
const MENU_STAGE: f32 = 420.;
const MEDIA_HEIGHT: f32 = 380.;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Opened {
    Add,
    More,
    Quality,
}

// What the page's pieces remember.
#[derive(Default)]
pub(super) struct GlassDemo {
    open: Option<Opened>,
    quality: usize,
    switches: [bool; 4],
    draft: bool,
    levels: [Option<f32>; 2],
}

const QUALITIES: [&str; 3] = ["Source", "1080p", "720p"];

type Click = Box<dyn Fn(&gpui_kit::ClickEvent, &mut Window, &mut App)>;

fn open_menu(which: Opened, cx: &mut Context<DesignSystem>) -> Click {
    Box::new(cx.listener(move |this, _, _, cx| {
        this.glass.open = (this.glass.open != Some(which)).then_some(which);
        cx.notify();
    }))
}

fn flip(i: usize, cx: &mut Context<DesignSystem>) -> Click {
    Box::new(cx.listener(move |this, _, _, cx| {
        this.glass.switches[i] = !this.glass.switches[i];
        cx.notify();
    }))
}

fn level(i: usize, id: &'static str, at: Option<f32>, cx: &mut Context<DesignSystem>) -> ui::Slider {
    let this = cx.weak_entity();
    ui::Slider::new(id).value(at.unwrap_or(0.5)).on_value_change(move |f, _, cx| {
        this.update(cx, |this, cx| {
            this.glass.levels[i] = Some(f);
            cx.notify();
        })
        .ok();
    })
}

impl DesignSystem {
    pub(super) fn glass_menus(&self, cx: &mut Context<Self>) -> Div {
        let this = cx.weak_entity();
        let dismiss = move |_: &mut Window, cx: &mut App| {
            this.update(cx, |this, cx| {
                if this.glass.open.take().is_some() {
                    cx.notify();
                }
            })
            .ok();
        };
        let row = |id: &'static str, glyph: Glyph, name: &'static str, cx: &mut Context<Self>| {
            ui::DropdownMenuItem::new(id, cx).child(Icon::new(glyph).size(ui::ICON_MD)).child(ui::line(name).flex_1()).on_click(cx.listener(|this, _, _, cx| {
                this.glass.open = None;
                cx.notify();
            }))
        };
        let add = ui::Button::new("gm-add").variant(ButtonVariant::Secondary).size(ButtonSize::IconLg).round().glass().icon(Glyph::Plus).tooltip_text("Add").on_press(open_menu(Opened::Add, cx));
        let add_menu = (self.glass.open == Some(Opened::Add)).then(|| {
            let rows = vec![
                row("gm-upload", Glyph::Upload, "Upload a File", cx).into_any_element(),
                row("gm-thread", Glyph::ThreadNew, "Create Thread", cx).into_any_element(),
                row("gm-poll", Glyph::Poll, "Create Poll", cx).into_any_element(),
                row("gm-apps", Glyph::Apps, "Use Apps", cx).into_any_element(),
            ];
            ui::DropdownMenu::menu("gm-add-menu", ui::CONTROL_LG, ui::Align::Start, rows, dismiss.clone(), cx)
        });
        let more = ui::Button::new("gm-more").variant(ButtonVariant::Secondary).size(ButtonSize::Lg).glass().child("Message options").on_press(open_menu(Opened::More, cx));
        let more_menu = (self.glass.open == Some(Opened::More)).then(|| {
            let rows = vec![
                row("gm-reply", Glyph::Reply, "Reply", cx).into_any_element(),
                row("gm-pin", Glyph::Pin, "Pin Message", cx).into_any_element(),
                row("gm-bell", Glyph::Bell, "Mark Unread", cx).into_any_element(),
                ui::DropdownMenuItem::new("gm-delete", cx).danger(cx).child(Icon::new(Glyph::Trash).size(ui::ICON_MD)).child(ui::line("Delete Message").flex_1()).on_click(open_menu(Opened::More, cx)).into_any_element(),
            ];
            ui::DropdownMenu::menu("gm-more-menu", ui::CONTROL_LG, ui::Align::End, rows, dismiss.clone(), cx)
        });
        let quality = ui::Select::new("gm-quality", None, QUALITIES[self.glass.quality], self.glass.open == Some(Opened::Quality), cx).on_click(open_menu(Opened::Quality, cx));
        let options: Vec<(String, String)> = QUALITIES.iter().map(|q| (q.to_string(), q.to_string())).collect();
        let picked = cx.weak_entity();
        let quality_menu = (self.glass.open == Some(Opened::Quality)).then(|| {
            let choose = move |value: String, _: &mut Window, cx: &mut App| {
                picked
                    .update(cx, |this, cx| {
                        this.glass.quality = QUALITIES.iter().position(|q| *q == value).unwrap_or(0);
                        this.glass.open = None;
                        cx.notify();
                    })
                    .ok();
            };
            ui::Select::options("gm-quality-menu", &options, QUALITIES[self.glass.quality], ui::CONTROL_LG, choose, dismiss, cx)
        });
        let triggers = ui::row()
            .items_start()
            .justify_between()
            .p_6()
            .child(div().relative().child(add).children(add_menu))
            .child(div().relative().w_48().child(quality).children(quality_menu))
            .child(div().relative().child(more).children(more_menu));
        ui::col().child(self.picture(MENU_STAGE).child(triggers))
    }

    pub(super) fn glass_floating(&self, cx: &mut Context<Self>) -> Div {
        let tool = |glyph: Glyph, name: &'static str| ui::Button::new(name).variant(ButtonVariant::Ghost).size(ButtonSize::IconSm).icon(glyph).tooltip_text(name);
        let toolbar = ui::toolbar("gf-tools", cx).child(tool(Glyph::EmojiAdd, "Add Reaction")).child(tool(Glyph::Reply, "Reply to it")).child(tool(Glyph::Pin, "Pin it")).child(tool(Glyph::More, "More"));
        let card = ui::PopoverContent::new(cx)
            .w_64()
            .p_4()
            .gap_3()
            .child(ui::row().gap_3().child(ui::AvatarFallback::new("Mira", ui::AVATAR_LG)).child(ui::col().child(ui::line("Mira").font_weight(FontWeight::SEMIBOLD).text_color(palette::strong(cx))).child(ui::line("Online").text_size(ui::TEXT_XS))))
            .child(div().child("Map maker, fog enthusiast. A profile, role or hover card."));
        let bar = ui::Popover::bar("gf-bar", cx)
            .child(div().flex_1().min_w_0().text_color(palette::strong(cx)).child(ui::line("Careful, you have unsaved changes!")))
            .child(ui::Button::new("gf-reset").variant(ButtonVariant::Ghost).child("Reset"))
            .child(ui::Button::new("gf-save").child("Save Changes"));
        let toast = ui::Sonner::toast("gf-toast", Glyph::Checkmark, palette::positive_ink(cx), "Invite link copied", Some("It expires in 7 days.".into()), cx);
        let content = ui::col()
            .size_full()
            .p_6()
            .gap_6()
            .justify_between()
            .child(ui::row().items_start().justify_between().gap_4().child(card).child(ui::col().items_end().gap_4().child(toast).child(toolbar)))
            .child(ui::row().justify_center().child(bar));
        ui::col().child(self.picture(FLOATING_HEIGHT).child(content))
    }

    pub(super) fn glass_switches(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let on = self.glass.switches;
        let bare = |i: usize, id: &'static str, cx: &mut Context<Self>| ui::Switch::new(id).checked(on[i]).on_click(flip(i, cx));
        let page = ui::row().gap_4().child(bare(0, "gs-a", cx)).child(bare(1, "gs-b", cx)).child(ui::Switch::new("gs-off").disabled(true)).child(ui::Switch::new("gs-on-off").checked(true).disabled(true));
        let rows = ui::col().w_80().child(ui::toggle_row("gs-row", "Noise suppression", Some("The whole row still toggles".into()), on[2], window, cx).on_click(flip(2, cx)));
        let panel = ui::glazed(ui::row().p_4().gap_4().squircle(ui::RADIUS_LG), GlassVariant::Panel, cx).child(div().text_color(palette::strong(cx)).child("On glass")).child(bare(3, "gs-c", cx));
        let [primary, subtle] = self.glass.levels;
        let sliders = ui::col().w_80().gap_4().child(level(0, "gs-primary", primary, cx)).child(level(1, "gs-subtle", subtle, cx).variant(ui::SliderVariant::Subtle));
        ui::col().gap_6().child(page).child(rows).child(sliders).child(self.picture(PICTURE).child(ui::row().size_full().justify_center().child(panel)))
    }

    pub(super) fn glass_media(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let media = |id: &'static str, glyph: Glyph, name: &'static str| ui::Button::new(id).scope(ButtonScope::Media).size(ButtonSize::IconLg).glass().icon(glyph).tooltip_text(name);
        let on_bar = |id: &'static str, glyph: Glyph, name: &'static str| ui::pip_button(id, glyph, name);
        let head = ui::row()
            .justify_between()
            .child(ui::pip_title("boathouse.png", cx))
            .child(ui::pip_controls(cx).child(on_bar("gx-copy", Glyph::Copy, "Copy Image")).child(on_bar("gx-save", Glyph::Download, "Save Image")).child(on_bar("gx-close", Glyph::X, "Close")));
        let arrows = ui::row().justify_between().child(media("gx-prev", Glyph::ChevronLeft, "Previous").round()).child(media("gx-next", Glyph::ChevronRight, "Next").round());
        let viewer = self.picture(MEDIA_HEIGHT).child(ui::col().size_full().p_4().justify_between().child(head).child(arrows).child(div().h_8()));
        let id: gpui_kit::ElementId = "gx-pip".into();
        let shown = ui::pip_reveal(&id, true, window, cx);
        let chrome = ui::PipChrome {
            top_left: Some(ui::pip_title("Night Shift", cx).into_any_element()),
            top_right: Some(ui::pip_controls(cx).child(on_bar("gx-pip-close", Glyph::X, "Stop Watching")).into_any_element()),
            bottom_left: Some(ui::pip_controls(cx).child(on_bar("gx-pip-mic", Glyph::Mic, "Mute")).child(on_bar("gx-pip-volume", Glyph::VolumeHigh, "Volume")).into_any_element()),
            bottom_right: None,
        };
        let pip = ui::pip_shaped(id, self.scene().into_any_element(), chrome, shown, ui::RADIUS_LG, cx);
        let call = crate::call::control_group(cx).child(on_bar("gx-mic", Glyph::Mic, "Mute").size(ButtonSize::Square(40.))).child(on_bar("gx-video", Glyph::Video, "Turn On Camera").size(ButtonSize::Square(40.))).child(on_bar("gx-stream", Glyph::Stream, "Share Your Screen").size(ButtonSize::Square(40.)));
        let leave = ui::Button::new("gx-leave").variant(ButtonVariant::Destructive).size(ButtonSize::Lg).glass().icon(Glyph::CallEnd).tooltip_text("Leave");
        let menu = ui::PopoverContent::stage(cx).w_56().p_3().text_color(gpui_kit::white()).child("A call menu, dark in both themes.");
        let stage = self.picture(MEDIA_HEIGHT).child(ui::col().size_full().p_6().justify_between().items_center().child(ui::row().w_full().items_start().justify_between().child(menu).child(pip)).child(ui::row().gap_3().child(call).child(leave)));
        ui::col().gap_4().child(viewer).child(stage)
    }

    // The composer as glass draws it: the + is a button of its own and the bar is a pill that grows upwards.
    pub(super) fn glass_composer(&self, cx: &mut Context<Self>) -> Div {
        let tool = |glyph: Glyph, name: &'static str| ui::Button::new(name).variant(ButtonVariant::Ghost).size(ButtonSize::IconSm).icon(glyph).tooltip_text(name);
        let grow = cx.listener(|this, _, _, cx| {
            this.glass.draft = !this.glass.draft;
            cx.notify();
        });
        let text = match self.glass.draft {
            true => div().text_color(palette::strong(cx)).child("I found a shortcut behind the boathouse.\nIt skips the whole second half,\nand the fog never catches up."),
            false => ui::line("Message #night-shift").text_color(palette::muted(cx)),
        };
        let row = if ui::glass_on() { crate::chat::composer::pill_row() } else { crate::chat::composer::composer_row() }
            .child(div().flex_1().min_w_0().px_2().py_1p5().child(text))
            .child(tool(Glyph::Gif, "Open GIF picker"))
            .child(tool(Glyph::Emoji, "Select Emoji"))
            .child(tool(Glyph::PaperPlane, "Write three lines").on_click(grow));
        match ui::glass_on() {
            true => crate::chat::composer::beside_plus(ui::Button::new("gl-plus").on_click(|_, _, _| {}), crate::chat::composer::pill_ends(crate::chat::composer::composer_card(cx)).child(row)),
            false => ui::col().child(crate::chat::composer::composer_card(cx).child(row)),
        }
    }

    fn picture(&self, height: f32) -> Div {
        ui::col().relative().w_full().h(px(height)).squircle(ui::RADIUS_LG).overflow_hidden().child(self.scene())
    }
}

const PICTURE: f32 = 160.;
