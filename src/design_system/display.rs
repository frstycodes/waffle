// Display: Badge and tag, Count badge, Role chip, Keycap, Divider, Progress, Mic meter, Skeleton, Icon tile.
use super::*;

fn variant(title: &'static str, lede_text: &'static str, content: Div, cx: &App) -> Frame {
    (Kind::Variants, section(title, lede_text, cx).child(board(cx).child(content)).into_any_element())
}

pub(super) fn badge_frames(cx: &App) -> Vec<Frame> {
    vec![variant("Badge / Kind", "Tags label what something is: accent ink on the accent tint.", row().gap_4().child(ui::Badge::new("App").variant(ui::BadgeVariant::Accent)).child(ui::Badge::new("Host").variant(ui::BadgeVariant::Accent).icon(Glyph::Crown)).child(ui::Badge::new("New").variant(ui::BadgeVariant::Accent)).child(ui::Badge::live()), cx), effect_text_frame(cx)]
}

pub(super) fn count_badge_frames(cx: &App) -> Vec<Frame> {
    let marks = row().gap_4().child(ui::Badge::count(3)).child(ui::Badge::count(42)).child(ui::Badge::count(120)).child(ui::Badge::dot()).child(ui::number_mark(1, cx)).child(ui::number_mark(12, cx));
    let rolling = row().gap_4().text_size(ui::TEXT_SM).font_weight(FontWeight::SEMIBOLD).child(ui::RollingNumber::new("ds-roll-9", 9)).child(ui::RollingNumber::new("ds-roll-129", 129)).child(ui::RollingNumber::new("ds-roll-1000", 1000));
    vec![
        variant("Capacity / Kind", "Who's in over how many fit; a camera leads it where cameras set the limit.", row().gap_4().child(ui::capacity(3, 5, false, cx)).child(ui::capacity(12, 25, true, cx)).child(ui::capacity(99, 120, false, cx)), cx),
        variant("Count badge / Kind", "A count asks for you, so it takes the alert red. Without a number, an unread dot. Number marks number steps.", marks, cx),
        variant("Rolling number", "A count whose changed digits roll in like iOS's, smeared while they move fast; a count changing again within 1.2s snaps.", rolling, cx),
    ]
}

pub(super) fn role_toggle_frames(cx: &App) -> Vec<Frame> {
    let chips = row()
        .child(ui::role_chip("Moderators", palette::oklch(0.65, 0.2, 5.), cx))
        .child(ui::role_chip("Raid team", palette::oklch(0.7, 0.14, 155.), cx))
        .child(ui::role_chip("Night owls", palette::oklch(0.75, 0.14, 80.), cx))
        .child(ui::role_chip("Members", palette::status_in(Status::Offline, cx), cx))
        .child(ui::role_chip("Rustacean", palette::data_color(0xE67E22), cx).child(ui::chip_remove("ds-role-remove", palette::muted(cx), palette::strong(cx), ui::REMOVE_GLYPH_SM, |_, _, _| {})));
    vec![variant("Role chip / Kind", "The role's colour is a dot, never text colour; the capsule is tinted ~14% light, 20% dark.", chips, cx)]
}

pub(super) fn effect_text_frame(cx: &App) -> Frame {
    use ui::TextEffect;
    let ink = palette::data_color;
    let many = |colors: &[u32]| colors.iter().map(|c| ink(*c)).collect::<std::rc::Rc<[gpui_kit::Hsla]>>();
    let (gradient, prism, gummy) = (many(&[0x2AAEA6, 0xFFC490]), many(&[0xFE9242, 0x35EC7E, 0xFFE047, 0xFF4CD2, 0x5865F2]), many(&[0xE9A9D5, 0xA9DDF0, 0xB9A7EE, 0xB9EACB]));
    let effects = [
        ("Gradient", TextEffect::Gradient(gradient)),
        ("Prism", TextEffect::Prism(prism)),
        ("Gummy", TextEffect::Gummy(gummy)),
        ("Neon", TextEffect::Neon { main: ink(0xD81E2C), flicker: ink(0xFBB7BC), outline: ink(0xF33746) }),
        ("Toon", TextEffect::Toon { main: ink(0xF42098), lighter: ink(0xF650AF), lightest: ink(0xFBB0DB), outline: ink(0x69053E) }),
        ("Pop", TextEffect::Pop { main: ink(0x0FCF86), lighter: ink(0x12F8A1), outline: ink(0x03291B) }),
    ];
    let line = |plays: bool| {
        row().gap_6().text_size(ui::TEXT_LG).font_weight(FontWeight::SEMIBOLD).children(effects.clone().into_iter().map(move |(name, effect)| {
            let text = ui::EffectText::new(name, effect);
            if plays { text.playing(gpui_kit::SharedString::from(format!("ds-effect-{name}"))) } else { text }
        }))
    };
    let cut = div().w_20().text_size(ui::TEXT_LG).font_weight(FontWeight::SEMIBOLD).child(ui::EffectText::new("A name cut short", effects[3].1.clone()));
    variant("Effect text / Kind", "A display name's effect: still, then playing, then cut short. gpui's text has one flat colour, so these are painted.", ui::col().gap_4().child(line(false)).child(line(true)).child(cut), cx)
}

pub(super) fn keycap_frames(cx: &App) -> Vec<Frame> {
    let keys = row()
        .gap_6()
        .child(ui::key_hint(ui::KbdGroup::new(["⌘", "K"]), "Quick switcher", cx))
        .child(ui::key_hint(ui::KbdGroup::new(["Esc"]), "Close", cx))
        .child(ui::Kbd::glyph(Glyph::ChevronUp))
        .child(ui::row().p_2().bg(palette::danger()).child(ui::Kbd::new("⌫").translucent(palette::on_accent())));
    vec![variant("Keycap / Kind", "A raised cap with a deeper bottom edge, so it reads as a key you could press; translucent on a coloured fill.", keys, cx)]
}

pub(super) fn divider_frames(cx: &App) -> Vec<Frame> {
    let content = ui::col()
        .gap_4()
        .child(ui::Separator::new().label("Today"))
        .child(ui::Separator::new().w_full())
        .child(ui::Separator::new().label("Monday, March 3, 2025").ink(palette::faint(cx)).color(palette::line(cx)))
        .child(ui::Separator::new().label("NEW").ink(palette::alert()).color(palette::alert()))
        .child(ui::row().gap_3().child(ui::Separator::new().wavy(ui::WaveFrom::End).color(palette::alert()).flex_1()).child(note("wavy", cx)).child(ui::Separator::new().wavy(ui::WaveFrom::Start).color(palette::alert()).flex_1()))
        .child(row().gap_6().child(ui::section_label("Online — 4", ui::Heading::Muted, cx)).child(ui::section_label("Recent", ui::Heading::Faint, cx)).child(ui::section_label("Channel name", ui::Heading::Strong, cx)))
        .child(ui::row().gap_4().h_8().child(note("Seam", cx)).child(ui::Separator::new().orientation(ui::Orientation::Vertical)).child(note("between a toolbar's groups", cx)));
    vec![variant("Divider / Kind", "A label on a divider names what follows; the NEW divider takes the alert red, and `.wavy` draws a squiggle that grows from its label.", content, cx), variant("Scribble", "Someone is typing: a pen line that writes itself, lifts off and starts again. It rests whole when motion is reduced.", row().gap_2().child(ui::scribble("scribble", palette::accent_ink(cx), cx)).child(note("Wren is typing…", cx)), cx)]
}

pub(super) fn icon_tile_frames(cx: &App) -> Vec<Frame> {
    let tiles = row()
        .gap_4()
        .child(ui::ItemMedia::icon(Glyph::Hashtag, palette::selected(cx), palette::strong(cx)))
        .child(ui::ItemMedia::icon(Glyph::Stream, palette::accent(), palette::on_accent()))
        .child(ui::ItemMedia::icon(Glyph::Trash, palette::danger_tint().opacity(1.25), palette::danger_ink(cx)));
    vec![variant("Icon tile / Fill", "Leads rows that need more presence than a bare icon.", tiles, cx)]
}

fn share_bar() -> gpui_kit::Div {
    let share = |id: &'static str, size, main, other, ink, off| ui::Share { id: id.into(), size, main, other, ink: palette::data_color(ink), off };
    ui::col().w_full().child(ui::ShareBar::new(vec![share("a", 15., 0.15, 0.3, 0x0ebc5f, false), share("b", 15., 0.1, 0.8, 0xf2a90c, false), share("c", 5., 0., 0.2, 0x1c91ff, true)]))
}

impl DesignSystem {
    pub(super) fn progress_frames(&self, _window: &mut Window, cx: &mut Context<Self>) -> Vec<Frame> {
        let strong = |text: &'static str, cx: &App| div().font_weight(FontWeight::MEDIUM).text_color(palette::strong(cx)).child(text);
        let content = div()
            .grid()
            .grid_cols(3)
            .gap_6()
            .child(stack().child(ui::row().items_stretch().justify_between().child(strong("clip.mp4", cx)).child(div().text_color(palette::faint(cx)).child("12.4 / 31 MB"))).child(ui::Progress::new(0.4).animated("p-clip")))
            .child(stack().child(strong("Connecting to Lounge…", cx)).child(ui::Progress::indeterminate("p-connect").into_any_element()))
            .child(row().child(ui::ring(0.72, cx)).child(div().text_color(palette::muted(cx)).child("18 of 25 uploaded")))
            .child(stack().child(strong("Thin", cx)).child(div().w_40().child(ui::Progress::new(0.62).fill(palette::positive_ink(cx)).track(palette::line(cx)).thin())));
        vec![
            variant("Progress / Kind", "Progress shows a count when the work is countable. Waits look alive: the wave, or a calm shimmer that sweeps then rests.", content, cx),
            variant("Share bar / Accounts", "Things of one kind that hold different amounts, each a stretch as long as it is big: its main part, the rest that's used, what's left. One that can't be used stands back.", share_bar(), cx),
        ]
    }

    pub(super) fn meter_frames(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<Frame> {
        let level = self.meter_level();
        // lint-allow(endless-animation): drawn only on the design-system page, which exists to show it moving.
        window.request_animation_frame();
        let signal = row().gap_4().children((1..=4).map(|strength| ui::signal_bars(strength, palette::positive_ink(cx), ui::ICON_XS))).child(ui::signal_bars(1, palette::danger_ink(cx), ui::ICON_XS));
        vec![
            variant("Mic meter / Level", "Equal bars that light up to the level, turning amber then red near the top. Here it follows a random level every 90ms.", ui::col().w_80().child(ui::meter(level, 24, cx)), cx),
            variant("Sparkline / Trend", "A speed or level over the last half minute as one fine line, scaled to its box.", div().w_40().h_6().child(ui::sparkline(vec![2., 3.5, 3., 5., 4.2, 6., 5.1, 6.4, 5.8, 7.], palette::accent_ink(cx)).size_full()), cx),
            variant("Signal bars / Strength", "A connection's quality as a phone shows it: four rising bars, as many lit as the link is good, in its quality's colour.", signal, cx),
        ]
    }

    // The page's meter script: every 90ms the level decays and takes a random kick.
    pub(super) fn meter_level(&mut self) -> f32 {
        let step = self.started.elapsed().as_millis() / 90;
        if step != self.meter.0 {
            let noise = ((step.wrapping_mul(2654435761) % 1000) as f32) / 1000.;
            self.meter = (step, (self.meter.1 * 0.82 + noise * 0.35).clamp(0., 1.));
        }
        self.meter.1
    }

    pub(super) fn skeleton_frames(&self, cx: &mut Context<Self>) -> Vec<Frame> {
        let skeleton_row = |id: &'static str, widths: (f32, f32), block: bool, _cx: &App| {
            ui::row().gap_2().child(ui::Skeleton::circle((id, 0usize), 40.)).child(
                stack()
                    .flex_1()
                    .child(ui::Skeleton::new((id, 1usize)).radius(ui::RADIUS_XS).h_3().w(px(widths.0)))
                    .child(ui::Skeleton::new((id, 2usize)).radius(ui::RADIUS_XS).h_3().w(relative(widths.1)))
                    .when(block, |d| d.child(ui::Skeleton::new((id, 3usize)).radius(ui::RADIUS_LG).w(px(SKELETON_BLOCK.0)).h(px(SKELETON_BLOCK.1)))),
            )
        };
        let lists = ui::row().items_start().gap_6().child(ui::col().w_64().child(ui::Skeleton::rows("sk-rows", 4, true))).child(ui::col().w_64().child(ui::Skeleton::tiles("sk-tiles", 6, 72.)));
        vec![
            variant("Skeleton / Shape", "Line, block and circle share one sweep that rests between passes.", ui::col().gap_3().child(skeleton_row("sk-a", (120., 0.72), false, cx)).child(skeleton_row("sk-b", (90., 0.48), true, cx)), cx),
            variant("Skeleton / Rows and tiles", "A list or a grid loading, shaped like what lands. Never a Loading line.", lists, cx),
        ]
    }
}

// The main view's frame on the chrome, at a window's foot: the sidebar's fill behind, a header line above it.
pub(super) fn sidebar_inset_frames(cx: &App) -> Vec<Frame> {
    const SAMPLE: (f32, f32) = (480., 220.);
    let body = ui::col().p_4().gap_2().child(ui::line("Messages, a page or a forum go here.")).child(div().text_color(palette::muted(cx)).child("The header stays above, on the chrome."));
    let sample = ui::col().w(px(SAMPLE.0)).h(px(SAMPLE.1)).pt_6().px_4().bg(palette::surface(Level::Sidebar, cx)).child(ui::SidebarInset::new(cx).child(body));
    vec![variant("Sidebar inset / Surface", "The main view as a frame on the chrome: squircled on top, down to the window's foot, a hairline and a soft shadow.", sample, cx)]
}

// A sheet open over a narrow view's right edge: the view keeps its width under it.
pub(super) fn sheet_frames(cx: &App) -> Vec<Frame> {
    const SAMPLE: (f32, f32) = (480., 240.);
    const SHEET_WIDTH: f32 = 200.;
    let view = ui::col().p_4().gap_2().child(ui::line("The conversation keeps its width.")).child(div().text_color(palette::muted(cx)).child("The sheet floats over its right edge."));
    let sheet = ui::col().p_4().gap_2().child(ui::line("Members")).child(div().text_color(palette::muted(cx)).child("A side panel with no room beside."));
    let sample = ui::col().w(px(SAMPLE.0)).h(px(SAMPLE.1)).pt_6().px_4().bg(palette::surface(Level::Sidebar, cx)).child(ui::SidebarInset::new(cx).child(view).child(ui::Sheet::new("ds-sheet", sheet, SHEET_WIDTH, 1., cx)));
    vec![variant("Sheet / Open", "A side panel over the view's right edge, inset and shadowed, sliding in from the edge as it opens.", sample, cx)]
}

// The rich-embed card with a colour bar, and with none.
pub(super) fn bar_card_frames(cx: &App) -> Vec<Frame> {
    const WIDTH: f32 = 360.;
    const PAD: f32 = 16.;
    let card = |bar: gpui_kit::Hsla, title: &'static str| ui::bar_card(bar, cx).w(px(WIDTH)).p_4().pl(px(PAD + ui::CARD_BAR)).gap_1().child(ui::line(title)).child(div().text_color(palette::muted(cx)).child("Fields, media and buttons go in the column."));
    vec![
        variant("Bar card / Colour", "The bar is the card's own left edge; its left corners stay tight so it reads as a stripe.", card(palette::data_color(0x43B581), "Joined voice channel"), cx),
        variant("Bar card / None", "No colour given: the same card with no bar.", card(gpui_kit::transparent_black(), "Message deleted"), cx),
    ]
}
