// Glass: the surface and the button material over a picture and a feed, and what they turn into when it's off.
use super::*;
use crate::ui::{ButtonScope, ButtonSize, ButtonVariant, GlassVariant};

const STAGE_HEIGHT: f32 = 300.;
const FEED_HEIGHT: f32 = 440.;
const PICTURE_HEIGHT: f32 = 190.;
const PIECE_WIDTH: f32 = 236.;

const LINES: [(&str, &str); 9] = [
    ("Mira", "the lake level is live, everyone in"),
    ("Theo", "two minutes, making tea"),
    ("Ana", "I found a shortcut behind the boathouse, it skips the whole second half"),
    ("Theo", "tea acquired"),
    ("Mira", "screenshot or it didn't happen"),
    ("Ana", "uploading, my connection is doing its thing again"),
    ("Kenji", "is this the one with the fog? I love the fog"),
    ("Mira", "the fog is why we lost last time, Kenji"),
    ("Kenji", "worth it"),
];

impl DesignSystem {
    pub(super) fn glass_frames(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<Frame> {
        let on = ui::glass_on();
        let switch = ui::row()
            .gap_3()
            .child(ui::Switch::new("gl-on").checked(on).on_click(cx.listener(move |_, _, _, cx| {
                ui::set_glass(!on);
                cx.notify();
            })))
            .child(div().text_color(palette::strong(cx)).child(if on { "Liquid Glass is on" } else { "Liquid Glass is off, everything is solid" }));
        let frame = |title: &'static str, text: &'static str, content: Div, cx: &App| (Kind::Variants, section(title, text, cx).child(content).into_any_element());
        vec![
            frame("Glass / Setting", "The switch from Settings, Appearance. Flip it to see this whole page without glass.", switch, cx),
            frame("Glass / Menu", "Press a button to open its menu, then press and drag past its edge: the glass stretches and springs back. Press outside, or pick a row.", self.glass_menus(cx), cx),
            frame("Glass / Button", "Hold one and drag: it lights up under the pointer, swells, leans after you and springs back. Default and Destructive are tinted with their own colour, the rest are plain glass.", self.glass_buttons(cx), cx),
            frame("Glass / Switch and slider", "Drag the thumb across, or click. It swells into a clear lens while it's held, and so does a slider's.", self.glass_switches(window, cx), cx),
            frame("Glass / In use", "Scroll the feed: it runs under the pill and the composer. The send button writes three lines, to see the bar grow while the + stays put.", self.glass_feed(cx), cx),
            frame("Glass / Floating", "A profile or hover card, a toast, a message's toolbar and the unsaved changes bar.", self.glass_floating(cx), cx),
            frame("Glass / Media and calls", "The viewer, a player in the corner, and a call's controls and menu. Clear glass with white ink, whatever the theme.", self.glass_media(window, cx), cx),
            frame("Glass / Variant", "Regular for small controls, Panel where there's text to read, Menu with a deeper blur for what opens over text, Clear over pictures and video, Stage in calls.", self.glass_variants(cx), cx),
        ]
    }

    pub(super) fn scene(&self) -> gpui_kit::Img {
        gpui_kit::img(self.fields.scene.clone()).absolute().inset_0().size_full().object_fit(gpui_kit::ObjectFit::Cover)
    }

    fn stage(&self) -> Div {
        ui::col().relative().w_full().h(px(STAGE_HEIGHT)).squircle(ui::RADIUS_LG).overflow_hidden().child(self.scene())
    }

    fn glass_variants(&self, cx: &App) -> Div {
        let piece = |name: &'static str, text: &'static str, variant: GlassVariant| {
            let (strong, quiet) = match variant {
                GlassVariant::Clear | GlassVariant::Stage | GlassVariant::StageMenu => (gpui_kit::white(), gpui_kit::white()),
                GlassVariant::Regular | GlassVariant::Panel | GlassVariant::Menu => (palette::strong(cx), palette::text(cx)),
            };
            let shape = ui::col().w(px(PIECE_WIDTH)).p_4().gap_1().squircle(ui::RADIUS_LG);
            ui::glazed(shape, variant, cx).child(div().font_weight(FontWeight::SEMIBOLD).text_color(strong).child(name)).child(div().text_size(ui::TEXT_DETAIL).text_color(quiet).child(text))
        };
        let pieces = ui::row()
            .size_full()
            .justify_center()
            .gap_4()
            .flex_wrap()
            .child(piece("Regular", "Buttons and pills", GlassVariant::Regular))
            .child(piece("Panel", "The composer, toasts, bars", GlassVariant::Panel))
            .child(piece("Menu", "Menus, popovers, pickers", GlassVariant::Menu))
            .child(piece("Clear", "The viewer, video, calls", GlassVariant::Clear))
            .child(piece("Stage", "The call window, dark in both themes", GlassVariant::Stage));
        ui::col().child(self.stage().child(pieces))
    }

    fn glass_buttons(&self, cx: &App) -> Div {
        let set = |ground: &'static str| {
            let id = |name: &'static str| gpui_kit::SharedString::from(format!("gl-{ground}-{name}"));
            let button = |name: &'static str, variant: ButtonVariant| ui::Button::new(id(name)).variant(variant).glass().child(name);
            let icon = |glyph: Glyph, name: &'static str| ui::Button::new(id(name)).variant(ButtonVariant::Secondary).size(ButtonSize::IconLg).glass().icon(glyph).tooltip_text(name);
            let line = || ui::row().gap_3().flex_wrap().justify_center();
            ui::col()
                .size_full()
                .p_6()
                .gap_5()
                .justify_center()
                .child(line().child(button("Join voice", ButtonVariant::Default)).child(button("Invite friends", ButtonVariant::Secondary)).child(button("Leave", ButtonVariant::Destructive)))
                .child(
                    line()
                        .child(ui::Button::new(id("lg")).size(ButtonSize::Lg).glass().child(glyph(Glyph::Stream)).child("Go live"))
                        .child(icon(Glyph::Plus, "Add"))
                        .child(icon(Glyph::Bell, "Notifications").round())
                        .child(ui::Button::new(id("media")).scope(ButtonScope::Media).size(ButtonSize::Lg).glass().child("Stop watching")),
                )
                .child(
                    line()
                        .child(button("Hovered", ButtonVariant::Secondary).highlighted(true))
                        .child(button("Hovered too", ButtonVariant::Default).highlighted(true))
                        .child(button("Disabled", ButtonVariant::Secondary).disabled(true))
                        .child(ui::Button::new(id("busy")).glass().loading(Some("Saving…")).child("Save")),
                )
        };
        let stripes = ui::row().absolute().inset_0().children((0..STRIPES).map(|i| div().flex_1().h_full().bg(if i % 2 == 0 { gpui_kit::white() } else { palette::stage::bg() })));
        let hard = ui::col().relative().w_full().h(px(STAGE_HEIGHT)).squircle(ui::RADIUS_LG).overflow_hidden().child(stripes);
        ui::col().gap_4().child(self.stage().child(set("picture"))).child(hard.child(set("stripes"))).child(note("The stripes are the worst case: every label still has to read over pure black and pure white.", cx))
    }

    fn glass_feed(&self, cx: &mut Context<Self>) -> Div {
        let message = |(name, text): (&'static str, &'static str)| {
            ui::row().items_start().gap_3().child(ui::AvatarFallback::new(name, ui::AVATAR_LG)).child(ui::col().flex_1().child(div().font_weight(FontWeight::SEMIBOLD).text_color(palette::strong(cx)).child(name)).child(div().child(text)))
        };
        let picture = div().relative().h(px(PICTURE_HEIGHT)).w_80().flex_none().squircle(ui::RADIUS_MD).overflow_hidden().child(self.scene());
        let (before, after) = LINES.split_at(LINES.len() - 3);
        let feed = ui::col().gap_4().p_4().pb_24().children(before.iter().copied().map(message)).child(picture).children(after.iter().copied().map(message));
        // lint-allow(unvirtualized-list, raw-scroll): nine sample messages at most, unfaded (ui::ScrollArea fades its foot) so the glass has them whole behind it
        let scroll = div().id("gl-feed").size_full().overflow_y_scroll().child(feed);
        let composer = self.glass_composer(cx).id("gl-composer").occlude();
        let jump = ui::Button::new("gl-jump").variant(ButtonVariant::Secondary).glass().rounded_full().icon(Glyph::ArrowDown).child("Jump To Present");
        let floating = ui::col().absolute().left_0().right_0().bottom_0().p_3().gap_3().child(ui::row().justify_center().child(jump)).child(composer);
        ui::col().relative().w_full().h(px(FEED_HEIGHT)).squircle(ui::RADIUS_LG).overflow_hidden().bg(palette::surface(Level::Raised, cx)).child(scroll).child(floating)
    }
}

const STRIPES: usize = 28;
