// The dock's speaker, and the popup its devices key opens: Spotify Connect's list of devices to move playback to.
use gpui_kit::{Anchor, AnyElement, Context, IntoElement, ParentElement, SharedString, Styled, component::Icon, div, prelude::*, px};

use super::{
    disc::named,
    model::{Device, PlayerState},
    player::{Loaded, Popup, SpotifyPlayer},
};
use crate::ui::prelude::*;

const DEVICES_WIDTH: f32 = 300.;
const DEVICE_SKELETONS: usize = 3;

impl SpotifyPlayer {
    // The speaker beside the dock's slider: shows the level and mutes.
    pub(super) fn mute_key(&self, surface: &'static str, state: &PlayerState, cx: &mut Context<Self>) -> impl IntoElement {
        let level = state.device.as_ref().and_then(|d| d.volume);
        ui::Button::new(named(surface, "mute"))
            .variant(ui::ButtonVariant::Toolbar)
            .size(ui::ButtonSize::Icon)
            .icon(speaker(level))
            .tooltip_text(if level == Some(0) { "Unmute" } else { "Mute" })
            .disabled(level.is_none() || !self.can_control())
            .on_click(cx.listener(|this, _, _, cx| this.toggle_mute(cx)))
    }

    pub(super) fn volume_slider(&self, surface: &'static str, state: &PlayerState, cx: &mut Context<Self>) -> impl IntoElement {
        let level = state.device.as_ref().and_then(|d| d.volume).unwrap_or(0);
        let this = cx.entity().downgrade();
        let slider = ui::Slider::new(named(surface, "volume-slider")).variant(ui::SliderVariant::Quiet).value(f32::from(level) / 100.).on_value_change(move |v, _, cx| {
            this.update(cx, |this, cx| this.set_volume(v, cx)).ok();
        });
        div().w_full().when(!self.can_control(), |d| d.opacity(0.5)).child(slider)
    }

    // Where Spotify plays, as its glyph; opens the devices it could play on instead. `corner` is how the list hangs.
    pub(super) fn devices_key(&self, surface: &'static str, corner: Anchor, state: &PlayerState, cx: &mut Context<Self>) -> AnyElement {
        let open = self.popup == Some((surface, Popup::Devices));
        let glyph = state.device.as_ref().map_or(Glyph::Screen, |d| device_glyph(&d.kind));
        let key = ui::Button::new(named(surface, "devices"))
            .variant(ui::ButtonVariant::Toolbar)
            .size(ui::ButtonSize::Icon)
            .icon(glyph)
            .toggled(open)
            .tooltip_text("Connect to a device")
            .disabled(!self.can_control())
            .on_click(cx.listener(move |this, _, _, cx| this.toggle_popup(surface, Popup::Devices, cx)));
        let list = open.then(|| self.popup_card(surface, "devices-popup", corner, DEVICES_WIDTH, self.devices_list(surface, state, cx), cx));
        div().relative().flex_none().child(key).children(list).into_any_element()
    }

    // Spotify's "Connect to a device": where it plays now, then every other device signed in to the account.
    fn devices_list(&self, surface: &'static str, state: &PlayerState, cx: &mut Context<Self>) -> AnyElement {
        let here = state.device.as_ref();
        let current = here.map(|d| {
            let words = ui::col().flex_1().child(ui::line(d.name.clone()).font_weight(gpui_kit::FontWeight::SEMIBOLD).text_color(palette::accent_ink(cx))).child(ui::line(kind_label(&d.kind)).text_size(TEXT_XS).text_color(palette::muted(cx)));
            ui::row().gap_3().px_2().py_1p5().child(Icon::new(device_glyph(&d.kind)).size(ICON_XL).text_color(palette::accent_ink(cx))).child(words).child(ui::equalizer(named(surface, "device-bars"), state.playing, palette::accent_ink(cx)))
        });
        let others: AnyElement = match &self.devices {
            Loaded::Loading => ui::Skeleton::rows(named(surface, "devices-loading"), DEVICE_SKELETONS, false).into_any_element(),
            Loaded::Failed(_) => quiet("Spotify didn't send your devices.", None, cx),
            Loaded::Ready(devices) => {
                let rows: Vec<AnyElement> = devices.iter().filter(|d| here.is_none_or(|h| h.id != d.id)).map(|d| self.device_row(surface, d, cx)).collect();
                match rows.is_empty() {
                    true => quiet("No other devices found", Some("Open Spotify on your phone or computer, signed in to the same account."), cx),
                    // lint-allow(unvirtualized-list): the devices signed in to one Spotify account, a handful at most.
                    false => ui::col().gap_0p5().children(rows).into_any_element(),
                }
            }
        };
        ui::col()
            .gap_2()
            .children(current.map(|row| ui::col().gap_1().child(ui::section_label("Current device", ui::Heading::Faint, cx).px_2()).child(row)))
            .child(ui::col().gap_1().child(ui::section_label("Select another device", ui::Heading::Faint, cx).px_2()).child(others))
            .into_any_element()
    }

    fn device_row(&self, surface: &'static str, device: &Device, cx: &mut Context<Self>) -> AnyElement {
        let id = SharedString::from(format!("{}-{}", named(surface, "device"), device.id.as_deref().unwrap_or(&device.name)));
        let picked = device.clone();
        ui::Item::new(id, device.name.clone(), cx)
            .lead(Icon::new(device_glyph(&device.kind)).size(ICON_XL).text_color(palette::muted(cx)))
            .subtitle(ui::line(kind_label(&device.kind)))
            .on_click(cx.listener(move |this, _, _, cx| this.transfer(picked.clone(), cx)))
            .into_any_element()
    }

    fn popup_card(&self, surface: &'static str, name: &str, corner: Anchor, width: f32, content: AnyElement, cx: &mut Context<Self>) -> AnyElement {
        let card = ui::PopoverContent::new(cx).w(px(width)).child(content);
        let this = cx.entity().downgrade();
        ui::Popover::floating_from(named(surface, name), corner, card, move |_, cx| {
            this.update(cx, |this, cx| this.close_popup(cx)).ok();
        })
        .into_any_element()
    }
}

// A device as Spotify draws it: a phone, a speaker, a console, else a screen.
pub(super) fn device_glyph(kind: &str) -> Glyph {
    match kind {
        "Smartphone" | "Tablet" => Glyph::DeviceMobile,
        "Speaker" | "AVR" | "AudioDongle" | "CastAudio" => Glyph::VolumeHigh,
        "GameConsole" => Glyph::Game,
        _ => Glyph::Screen,
    }
}

// Spotify's device type in words; its codes for receivers and Cast don't read as names.
fn kind_label(kind: &str) -> &str {
    match kind {
        "AVR" => "Receiver",
        "STB" => "Set-top box",
        "CastAudio" | "CastVideo" => "Google Cast",
        "AudioDongle" => "Speaker",
        "GameConsole" => "Console",
        other => other,
    }
}

fn speaker(level: Option<u8>) -> Glyph {
    if level == Some(0) { Glyph::VolumeOff } else { Glyph::VolumeHigh }
}

fn quiet(title: &'static str, body: Option<&'static str>, cx: &gpui_kit::App) -> AnyElement {
    ui::col()
        .gap_0p5()
        .px_2()
        .py_1p5()
        .child(div().text_size(TEXT_SM).text_color(palette::strong(cx)).child(title))
        .children(body.map(|b| div().text_size(TEXT_XS).text_color(palette::muted(cx)).child(b)))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn devices_read_as_spotify_names_them() {
        assert_eq!((kind_label("AVR"), kind_label("Smartphone")), ("Receiver", "Smartphone"));
        assert!(matches!(device_glyph("Smartphone"), Glyph::DeviceMobile));
        assert!(matches!(device_glyph("Computer"), Glyph::Screen));
    }
}
