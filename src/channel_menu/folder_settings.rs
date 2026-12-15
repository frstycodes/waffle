// Folder Settings (Discord's dialog from a rail folder's menu): a name and a colour, the colour one of
// Discord's twenty swatches, the default, or a hex of your own. The rail already tints a folder by its colour.
use gpui_kit::{
    Context, Div, Entity, Focusable, SharedString, Subscription, Window,
    component::input::{Input, InputEvent, InputState},
    div,
    prelude::*,
    px,
};

use crate::{Waffle, part::Column, palette, server_settings::roles::COLORS, ui};

const NAME_MAX: usize = 32;
const NAME_PLACEHOLDER: &str = "Server Folder";
const HEX_PLACEHOLDER: &str = "#RRGGBB";
// Ten swatches to a row, as Discord lays them out.
const SWATCH_ROW_WIDTH: f32 = 360.;

struct FolderSettings {
    name: Entity<InputState>,
    hex: Entity<InputState>,
    // None is the default colour, which Discord stores as no colour.
    color: Option<u32>,
    _subscription: Subscription,
}

impl Waffle {
    pub(crate) fn open_folder_settings(&mut self, folder_id: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(folder) = self.folders.iter().find(|f| f.id == folder_id) else { return };
        let (name, color) = (folder.name.clone().unwrap_or_default(), folder.color);
        let form = cx.new(|cx| {
            let name = cx.new(|cx| InputState::new(window, cx).default_value(name).placeholder(NAME_PLACEHOLDER).validate(|text, _| text.chars().count() <= NAME_MAX));
            let hex = cx.new(|cx| InputState::new(window, cx).placeholder(HEX_PLACEHOLDER).default_value(color.filter(|c| !COLORS.contains(c)).map(hex_text).unwrap_or_default()));
            let _subscription = cx.subscribe(&hex, |this: &mut FolderSettings, hex, event: &InputEvent, cx| {
                let InputEvent::Change = event else { return };
                if let Some(color) = parse_hex(&hex.read(cx).value()) {
                    this.color = Some(color);
                    cx.notify(); // lint-allow(global-notify): notifies the FolderSettings entity, which draws only the open dialog's fields
                }
            });
            name.update(cx, |state, cx| state.focus(window, cx));
            FolderSettings { name, hex, color, _subscription }
        });
        let saved = form.clone();
        self.confirm("Folder Settings", "", "Done", move |this, _, cx| this.save_folder(&folder_id, &saved, cx), cx);
        if let Some(dialog) = &mut self.dialog {
            dialog.danger = false;
        }
        self.set_dialog_view(form.into());
    }

    fn save_folder(&mut self, folder_id: &str, form: &Entity<FolderSettings>, cx: &mut Context<Self>) {
        let (name, color) = {
            let form = form.read(cx);
            (form.name.read(cx).value().trim().to_owned(), form.color)
        };
        if let Some(folder) = self.folders.iter_mut().find(|f| f.id == folder_id) {
            folder.name = (!name.is_empty()).then_some(name);
            folder.color = color;
        }
        let folders = self.folders.clone();
        if let Some(client) = self.client.clone() {
            crate::discord::runtime().spawn(async move { client.set_guild_folders(folders).await });
        }
        self.redraw(Column::Nav, cx);
    }
}

impl Render for FolderSettings {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("FolderSettings");
        let name_focus = self.name.read(cx).focus_handle(cx);
        let name = ui::Field::new("Folder Name", cx).child(ui::Input::new("folder-name", Input::new(&self.name).appearance(false), &name_focus));
        let hex_focus = self.hex.read(cx).focus_handle(cx);
        let custom = ui::Input::new("folder-color-hex", Input::new(&self.hex).appearance(false), &hex_focus);
        let color = ui::Field::new("Folder Color", cx).child(self.swatches(cx)).child(div().w(px(SWATCH_ROW_WIDTH / 2.)).child(custom));
        ui::col().gap_4().child(name).child(color)
    }
}

impl FolderSettings {
    fn pick_color(&mut self, color: Option<u32>, cx: &mut Context<Self>) {
        self.color = color;
        cx.notify(); // lint-allow(global-notify): notifies the FolderSettings entity, which draws only the open dialog's fields
    }

    fn swatches(&self, cx: &mut Context<Self>) -> Div {
        let ring = palette::surface(palette::Level::Raised, cx);
        let default = ui::swatch("folder-color-default", palette::faint(cx), self.color.is_none(), ring).on_click(cx.listener(|this, _, _, cx| this.pick_color(None, cx)));
        let rest = COLORS.map(|c| ui::swatch(SharedString::from(format!("folder-color-{c:06x}")), palette::data_color(c), self.color == Some(c), ring).on_click(cx.listener(move |this, _, _, cx| this.pick_color(Some(c), cx))).into_any_element());
        ui::row().items_stretch().max_w(px(SWATCH_ROW_WIDTH)).flex_wrap().gap_2().child(default).children(rest)
    }
}

fn hex_text(color: u32) -> String {
    format!("#{color:06X}")
}

// `#RRGGBB` or `RRGGBB`; black reads as the default, which Discord stores as no colour, so it is no choice.
fn parse_hex(text: &str) -> Option<u32> {
    let digits = text.trim().trim_start_matches('#');
    if digits.len() != 6 {
        return None;
    }
    u32::from_str_radix(digits, 16).ok().filter(|c| *c != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_six_digit_hex_with_or_without_the_hash() {
        assert_eq!(parse_hex("#EFA831"), Some(0xEFA831));
        assert_eq!(parse_hex(" efa831 "), Some(0xEFA831));
        assert_eq!(parse_hex("#EFA83"), None);
        assert_eq!(parse_hex("#GGGGGG"), None);
        assert_eq!(parse_hex("#000000"), None);
    }

    #[test]
    fn a_stored_colour_round_trips_through_the_field() {
        assert_eq!(parse_hex(&hex_text(0x1A2B3C)), Some(0x1A2B3C));
    }
}
