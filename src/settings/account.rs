// My account: the identity card and its editable fields.
use super::*;
use crate::ui::Icon;

#[derive(Clone, Copy)]
enum Contact {
    Email,
    Phone,
}

// The end of a number stays readable, as Discord leaves it.
const PHONE_SHOWN: usize = 4;

impl Contact {
    fn masked(self, value: &str) -> String {
        let hide = |part: &str| "*".repeat(part.chars().count());
        match self {
            Contact::Email => match value.rsplit_once('@') {
                Some((name, domain)) => format!("{}@{domain}", hide(name)),
                None => hide(value),
            },
            Contact::Phone => {
                let hidden = value.chars().count().saturating_sub(PHONE_SHOWN);
                value.chars().enumerate().map(|(i, c)| if i < hidden { '*' } else { c }).collect()
            }
        }
    }
}

impl Waffle {
    pub(super) fn account_page(&self, cx: &mut Context<Self>) -> Vec<Section> {
        let Some(me) = self.me.clone() else { return Vec::new() };
        let fill = palette::surface(Level::Group, cx);
        let banner_fill = div().size_full().bg(gpui_kit::linear_gradient(135., gpui_kit::linear_color_stop(palette::data_color(BANNER.0), 0.), gpui_kit::linear_color_stop(palette::data_color(BANNER.1), 1.)));
        let banner_art = match &self.my_account.banner {
            // Absolute, so the picture's own size can't stretch the banner past its height.
            Some(url) => ui::edge(crate::chat::animated_image(url.clone()).absolute().top_0().left_0().size_full().object_fit(gpui_kit::ObjectFit::Cover), ui::top(ui::RADIUS_XL)).into_any_element(),
            None => ui::edge(banner_fill, ui::top(ui::RADIUS_XL)).into_any_element(),
        };
        // Over a banner Waffle doesn't choose, so its own scrim, not a theme fill.
        let banner_button = ui::Button::new("change-banner").scope(ui::ButtonScope::Media).child("Change banner").on_click(cx.listener(|this, _, _, cx| this.pick_profile_image(profile::ProfileImage::Banner, cx)));
        let banner = div().relative().overflow_hidden().h(px(BANNER_HEIGHT))
            .drag_over::<gpui_kit::ExternalPaths>(|style, _, _, _| style.opacity(0.7))
            .on_drop(cx.listener(|this, paths: &gpui_kit::ExternalPaths, _, cx| this.drop_profile_banner(paths, cx)))
            .child(banner_art).child(div().absolute().top_3().right_3().child(banner_button));
        // Your presence only once the live connection has confirmed it (see `my_mark`).
        let avatar = ui::badged(ui::Avatar::new(me.avatar.clone(), PROFILE_AVATAR).border(px(ui::avatar_ring(PROFILE_AVATAR))).border_color(fill), PROFILE_AVATAR, ui::Shape::Round, fill).status(self.my_mark());
        let identity = ui::row()
            // lint-allow(raw-margin): the avatar rides up over the banner, which only a negative margin does
            .mt(px(-AVATAR_LIFT))
            .px_2p5()
            .items_end()
            .gap_4()
            .child(avatar)
            .child(ui::line(me.name.clone()).flex_1().pb_3().text_size(ui::TEXT_LG).line_height(ui::LINE_LG).font_weight(FontWeight::SEMIBOLD).text_color(palette::strong(cx)))
            .child(div().flex_none().pb_2p5().child(ui::Button::new("change-avatar").variant(ui::ButtonVariant::Secondary).child("Change avatar").on_click(cx.listener(|this, _, _, cx| this.pick_profile_image(profile::ProfileImage::Avatar, cx)))));
        let copied = self.settings.as_ref().is_some_and(|s| s.copied);
        let id = me.id.clone();
        let copy = ui::Button::new("copy-user-id").variant(ui::ButtonVariant::Secondary)
            .min_w_24()
            .when(copied, |b| b.text_color(palette::positive_ink(cx)))
            .child(Icon::new(if copied { Glyph::Checkmark } else { Glyph::Copy }).size(ui::ICON_MD))
            .child(if copied { "Copied" } else { "Copy ID" })
            .on_click(cx.listener(move |this, _, _, cx| this.copy_user_id(&id, cx)));
        let mut lines = Hairlines::default();
        let fields = ui::col()
            .pt_3()
            .px_1()
            .pb_1()
            .child(self.profile_row("acct-name", "Display name", me.name.clone().into(), lines.next(), cx))
            .child(
                ui::Item::setting("acct-username", lines.next(), cx)
                    .child(field_text("Username", self.my_account.username.clone(), cx))
                    .child(ui::Button::new("acct-username-edit").variant(ui::ButtonVariant::Secondary).child("Edit").on_click(cx.listener(|this, _, window, cx| this.change_username(window, cx)))),
            )
            .child(ui::Item::setting("acct-id", lines.next(), cx).child(field_text("User ID", me.id.clone(), cx)).child(copy));
        let account = &self.my_account;
        let fields = fields
            .child(self.contact_row(Contact::Email, account.email.as_deref(), "You haven't added an email yet.", cx))
            .children((account.email.is_some() && account.email_verified == Some(false)).then(|| {
                let resend = ui::Button::new("acct-email-resend").variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::Sm).child("Resend Email").on_click(cx.listener(|this, _, _, cx| this.resend_verification(cx)));
                ui::Alert::new(ui::Notice::Warning, Glyph::Envelope, "Unverified Email", "Please check your email and follow the instructions to verify your account.", cx).child(resend)
            }))
            .child(self.contact_row(Contact::Phone, account.phone.as_deref(), "You haven't added a phone number yet.", cx));
        let card = ui::col().squircle(ui::RADIUS_XL).bg(fill).child(banner).child(identity).child(fields);
        vec![Section::keyed("Account info", ui::settings_group("Account info", cx).child(card)), self.standing_section(cx)]
    }

    // Your email or phone, masked until you ask; changing one is Discord's to do, with your password.
    fn contact_row(&self, which: Contact, value: Option<&str>, none: &'static str, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let at = which as usize;
        let open = self.settings.as_ref().is_some_and(|v| v.revealed[at]);
        let (id, label) = [("acct-email", "Email"), ("acct-phone", "Phone number")][at];
        let shown = match value {
            None => none.to_owned(),
            Some(value) if open => value.to_owned(),
            Some(value) => which.masked(value),
        };
        let reveal = value.is_some().then(|| {
            ui::Button::new(SharedString::from(format!("{id}-reveal"))).variant(ui::ButtonVariant::Secondary).child(if open { "Hide" } else { "Reveal" }).on_click(cx.listener(move |this, _, _, cx| {
                if let Some(view) = &mut this.settings {
                    view.revealed[at] = !view.revealed[at];
                }
                // lint-allow(global-notify): the settings window is built in Waffle's own render_root, not in a column, so only an app redraw shows this change
                cx.notify();
            }))
        });
        ui::Item::setting(id, true, cx).child(field_text(label, shown, cx)).children(reveal)
    }

    // A field with Edit at the end, which turns the value into its input in place.
    pub(super) fn profile_row(&self, id: &'static str, label: &'static str, value: SharedString, line: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let editing = self.settings.as_ref().and_then(|v| v.editing.as_ref()).is_some();
        ui::Item::setting(id, line, cx).child(self.profile_value(label, value, cx)).when(!editing, |row| {
            row.child(ui::Button::new(SharedString::from(format!("{id}-edit"))).variant(ui::ButtonVariant::Secondary).child("Edit").on_click(cx.listener(move |this, _, window, cx| this.start_profile_edit(window, cx))))
        })
    }

    pub(super) fn copy_user_id(&mut self, id: &str, cx: &mut Context<Self>) {
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(id.to_owned()));
        if let Some(view) = &mut self.settings {
            view.copied = true;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(COPIED_FOR).await;
            this.update(cx, |this, cx| {
                if let Some(view) = &mut this.settings {
                    view.copied = false;
                }
                // lint-allow(global-notify): the settings window is built in Waffle's own render_root, not in a column, so only an app redraw shows this change
                cx.notify();
            })
            .ok();
        })
        // lint-allow(detached-task): a one-shot task that ends when its request answers, and it updates through a WeakEntity so a closed view drops the result
        .detach();
        // lint-allow(global-notify): the settings window is built in Waffle's own render_root, not in a column, so only an app redraw shows this change
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_contact_is_masked_but_told_apart() {
        assert_eq!(Contact::Email.masked("kiwi@example.com"), "****@example.com");
        assert_eq!(Contact::Phone.masked("+15550123"), "*****0123");
        assert_eq!(Contact::Email.masked("odd"), "***");
    }
}
