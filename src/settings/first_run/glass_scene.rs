// Liquid Glass's picture: the app's own menu and message bar over the lake, with the dog running behind them. They are
// the real ones, so the switch beside it turns them solid, and they stretch under the pointer as they do in the app.
use std::time::Duration;

use gpui_kit::{AnyElement, Context, Hsla, ObjectFit, StyleRefinement, canvas, component::Icon, div, img, point, prelude::*, px};

use crate::{
    Waffle,
    chat::composer::{beside_plus, composer_card, composer_row, pill_ends, pill_row},
    icons::Glyph,
    mascot::run,
    palette,
    ui::{self, Squircle},
};

const LAKE: &str = "demo/website/lake.png";
// One run across and the wait before the next, in strides, and how many of them it is on screen for.
const STRIDES: f32 = 13.;
const ACROSS: f32 = 8.;
// The dog's box: its height, and that height in the run's own units.
const DOG: f32 = 176.;
const UNITS: f32 = 108.;
// How far up from the picture's foot it runs: its paws are behind the message bar.
const GROUND: f32 = 30.;
// Where it stands with reduced motion, across the picture.
const STILL_AT: f32 = 0.42;
const MENU_WIDTH: f32 = 216.;

impl Waffle {
    pub(super) fn glass_scene(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let ink = palette::icon_inks().1;
        let dog = match cx.reduce_motion() {
            true => dog_at(ink, STILL_AT, 0.),
            false => {
                let whole = StyleRefinement::default().absolute().inset_0();
                ui::Looping::new("try-out-run", whole, Duration::from_secs_f32(run::STRIDE.as_secs_f32() * STRIDES), ink, |&ink, t| {
                    let strides = t * STRIDES;
                    dog_at(ink, strides / ACROSS, strides.fract())
                })
                .into_any_element()
            }
        };
        let open = self.greeting.try_out.as_ref().is_some_and(|open| open.menu);
        let toggle = cx.listener(|this, _, _, cx| this.toggle_scene_menu(cx));
        let menu = open.then(|| {
            let row = |id: &'static str, glyph: Glyph, name: &'static str, cx: &mut Context<Self>| {
                ui::DropdownMenuItem::new(id, cx).child(Icon::new(glyph).size(ui::ICON_MD)).child(ui::line(name).flex_1()).on_click(cx.listener(|this, _, _, cx| this.toggle_scene_menu(cx)))
            };
            ui::PopoverContent::new(cx)
                .w(px(MENU_WIDTH))
                .child(row("try-out-upload", Glyph::Upload, "Upload a File", cx))
                .child(row("try-out-thread", Glyph::ThreadNew, "Create Thread", cx))
                .child(row("try-out-poll", Glyph::Poll, "Create Poll", cx))
                .child(row("try-out-apps", Glyph::Apps, "Use Apps", cx))
        });
        let tool = |glyph: Glyph| div().p_2().child(Icon::new(glyph).size(ui::ICON_LG).text_color(palette::text(cx)));
        let row = if ui::glass_on() { pill_row() } else { composer_row() };
        let row = row.child(div().flex_1().min_w_0().px_2().py_1p5().child(ui::line("Message #general").text_color(palette::muted(cx)))).child(tool(Glyph::Gif)).child(tool(Glyph::Emoji));
        let bar = beside_plus(ui::Button::new("try-out-plus").tooltip_text("Add").on_click(toggle), if ui::glass_on() { pill_ends(composer_card(cx)) } else { composer_card(cx) }.child(row));
        let pieces = ui::col().absolute().inset_0().p_4().gap_2().justify_end().children(menu).child(bar);
        div()
            .relative()
            .size_full()
            .overflow_hidden()
            .squircle(ui::RADIUS_LG)
            .child(img(LAKE).absolute().inset_0().size_full().object_fit(ObjectFit::Cover).squircle(ui::RADIUS_LG))
            .child(dog)
            .child(pieces)
            .into_any_element()
    }

    fn toggle_scene_menu(&mut self, cx: &mut Context<Self>) {
        if let Some(open) = &mut self.greeting.try_out {
            open.menu = !open.menu;
        }
        self.redraw_overlays(cx);
    }
}

// The dog `along` its way across, from out of sight on the left (0) to out of sight on the right (1).
fn dog_at(ink: Hsla, along: f32, stride: f32) -> AnyElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            if along >= 1. {
                return;
            }
            let long = DOG * 1.5;
            let x = (f32::from(bounds.size.width) + long) * along - long;
            let at = bounds.origin + point(px(x), bounds.size.height - px(DOG + GROUND));
            run::paint_stride(window, at, DOG / UNITS, ink, stride);
        },
    )
    .absolute()
    .inset_0()
    .into_any_element()
}
