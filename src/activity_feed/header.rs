// The Activity section's header, as Discord's: its count, a gear opening the section's menu (what the section is,
// and hiding its cards), and a chevron that folds the cards to three or shows them all, or brings hidden ones back.
use std::f32::consts::{FRAC_PI_2, PI};

use gpui_kit::{AnyElement, ClickEvent, Context, Div, FontWeight, HighlightStyle, InteractiveText, Radians, StyledText, Window, div, prelude::*, px};

use super::SHOWN;
use crate::ui::Icon;
use crate::{Waffle, icons::Glyph, menu::item, overlays::backdrop, palette, settings::Page, ui::{self, OnPress as _}};

const ABOUT_WIDTH: f32 = ui::DIALOG_SM;
const LEARN_MORE: &str = "https://support.discord.com/hc/en-us/articles/22045487931799";
const MANAGE: &str = "Manage your Activity Privacy or learn more";
const PRIVACY_LINK: std::ops::Range<usize> = 12..28;
const LEARN_LINK: std::ops::Range<usize> = 32..42;

impl Waffle {
    pub(super) fn activity_head(&self, count: usize, cx: &mut Context<Self>) -> Div {
        let hidden = self.activity_feed.impressions.hidden();
        let expanded = self.activity_feed.expanded;
        let foldable = hidden || count > SHOWN;
        let turn = if hidden { PI } else if expanded { 0. } else { -FRAC_PI_2 };
        let gear = ui::Button::new("activity-settings")
            .variant(ui::ButtonVariant::Ghost)
            .size(ui::ButtonSize::IconXs)
            .icon(Glyph::Settings)
            .tooltip_text("Activity settings")
            .on_press(cx.listener(|this, e: &ClickEvent, _, cx| {
                cx.stop_propagation();
                this.open_feed_menu(e.position(), cx);
            }));
        let label = div()
            .id("activity-section")
            .child(format!("Activity · {count}"))
            .child(gear)
            .child(div().flex_1())
            .when(foldable, |l| l.child(Icon::new(Glyph::ChevronDown).size(px(crate::sidebar::CARET_SIZE)).rotate(Radians(turn))))
            .on_mouse_down(gpui_kit::MouseButton::Right, cx.listener(|this, e: &gpui_kit::MouseDownEvent, _, cx| this.open_feed_menu(e.position, cx)))
            .when(foldable, |l| l.on_click(cx.listener(|this, _, _, cx| this.fold_activity(cx))));
        crate::sidebar::category_head("activity-head".into(), label, !foldable, cx)
    }

    fn fold_activity(&mut self, cx: &mut Context<Self>) {
        let feed = &mut self.activity_feed;
        if feed.impressions.hidden() {
            feed.impressions.toggle_hidden();
        } else {
            feed.expanded = !feed.expanded;
        }
        self.redraw(crate::part::Column::Panel, cx);
    }

    fn open_feed_menu(&mut self, at: gpui_kit::Point<gpui_kit::Pixels>, cx: &mut Context<Self>) {
        self.open_live_menu(
            at,
            |this, _| {
                vec![
                    item("About Recent Activity", |this, _, cx| {
                        this.activity_feed.about = true;
                        this.redraw_overlays(cx);
                    })
                    .icon(Glyph::Info)
                    .entry(),
                    item("Hide Activity Cards", |this, _, cx| {
                        this.activity_feed.impressions.toggle_hidden();
                        this.redraw(crate::part::Column::Panel, cx);
                    })
                    .icon(Glyph::EyeSlash)
                    .checked(this.activity_feed.impressions.hidden())
                    .entry(),
                ]
            },
            cx,
        );
    }

    pub(crate) fn dismiss_activity_about(&mut self) -> bool {
        std::mem::take(&mut self.activity_feed.about)
    }

    pub(crate) fn activity_about_overlay(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.activity_feed.about {
            return None;
        }
        let (strong, muted) = (palette::strong(cx), palette::muted(cx));
        let link = HighlightStyle { color: Some(palette::accent_ink(cx)), ..Default::default() };
        let this = cx.entity().downgrade();
        let manage = InteractiveText::new("activity-about-manage", StyledText::new(MANAGE).with_highlights([(PRIVACY_LINK, link), (LEARN_LINK, link)])).on_click(vec![PRIVACY_LINK, LEARN_LINK], move |i, window, cx| {
            if i == 1 {
                cx.open_url(LEARN_MORE);
                return;
            }
            this.update(cx, |this, cx| {
                this.dismiss_overlay(cx);
                this.open_settings(Page::ActivityPrivacy, window, cx);
            })
            .ok();
        });
        let point = |glyph: Glyph, text: AnyElement| ui::row().gap_3().text_color(muted).child(crate::ui::Icon::new(glyph).size(ui::ICON_MD).flex_none()).child(div().flex_1().min_w_0().child(text));
        let body = ui::DialogContent::new()
            .child(
                ui::dialog_header("activity-about-head", "About Recent Activity")
                    .subtitle("Keep up with what your friends are doing and easily start a conversation or join them!")
                    .on_close(cx.listener(|this, _, _, cx| {
                        this.dismiss_overlay(cx);
                    })),
            )
            .child(
                ui::col()
                    .gap_3()
                    .text_size(ui::TEXT_SM)
                    .child(div().font_weight(FontWeight::SEMIBOLD).text_color(strong).child("What you can do"))
                    .child(point(Glyph::Users, "See the activity of people you talk to most".into_any_element()))
                    .child(point(Glyph::ChatRound, "Spark a conversation with a reply or emoji".into_any_element()))
                    .child(point(Glyph::UserCircle, "View and delete your past activity from your profile".into_any_element()))
                    .child(point(Glyph::Settings, manage.into_any_element())),
            );
        let card = div().id("activity-about").occlude().child(ui::Dialog::new("activity-about-dialog", ABOUT_WIDTH, body, window, cx));
        Some(ui::Dialog::modal(backdrop("activity-about-backdrop", cx), card, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_links_cover_their_words() {
        assert_eq!(&MANAGE[PRIVACY_LINK], "Activity Privacy");
        assert_eq!(&MANAGE[LEARN_LINK], "learn more");
    }
}
