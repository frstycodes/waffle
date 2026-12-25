// What an app may do in the server: its bot's permissions, the ones a command asks of members, and its webhooks.
use super::*;
use crate::server_settings::lists::Hook;

const WEBHOOKS_HEIGHT: f32 = 160.;

/// A list of permissions open over the app's page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Look {
    Bot,
    // What members need for this command.
    Command(String),
}

// Everything the bot's roles give it, everyone's included. None until Discord has said which roles it has.
pub(super) fn bot_bits(everyone: u64, roles: &[(String, u64)], held: Option<&Vec<String>>) -> Option<u64> {
    let held = held?;
    let bits = roles.iter().filter(|(id, _)| held.contains(id)).fold(everyone, |all, (_, bits)| all | bits);
    Some(if bits & perms::ADMINISTRATOR != 0 { u64::MAX } else { bits })
}

// What a command asks of members unless overridden; nobody but administrators when it asks for nothing it names.
fn needed(bits: u64) -> Vec<&'static str> {
    if bits == 0 { vec!["Administrator"] } else { perms::names(bits) }
}

impl ManageApp {
    fn bot_permissions(&self, cx: &gpui_kit::App) -> Option<u64> {
        let bot = self.app.bot_id.as_deref()?;
        bot_bits(self.everyone, &self.role_bits, self.members.read(cx).roles.get(&self.guild_id).and_then(|r| r.get(bot)))
    }

    pub(super) fn show_look(&mut self, look: Option<Look>, cx: &mut Context<Self>) {
        self.look = look;
        self.scroll.set_offset(Default::default());
        cx.notify();
    }

    // "Bot Permissions", opening the whole list.
    pub(super) fn bot_row(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.app.bot_id.as_ref()?;
        let row = ui::DropdownMenuItem::new("app-bot-permissions", cx);
        let row = match self.bot_permissions(cx) {
            Some(bits) => {
                let (granted, all) = (perms::names(bits).len(), perms::all().count());
                row.child(ui::line(format!("{granted} granted, {} denied", all - granted)).flex_1().text_color(palette::strong(cx)))
                    .child(ui::Icon::new(Glyph::ChevronRight).size(ui::ICON_MD))
                    .on_click(cx.listener(|this, _, _, cx| this.show_look(Some(Look::Bot), cx)))
                    .into_any_element()
            }
            None => ui::Skeleton::new("app-bot-loading").h_3().w_full().into_any_element(),
        };
        Some(ui::Field::new("Bot Permissions", cx).child(row).into_any_element())
    }

    pub(super) fn hook_rows(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.hooks.is_empty() {
            return None;
        }
        let rows = self.hooks.iter().map(|hook| {
            let channel = self.picks.iter().find(|p| p.id == hook.channel_id).map(|p| p.name.clone()).unwrap_or_default();
            let opened = hook.clone();
            ui::DropdownMenuItem::new(SharedString::from(format!("app-hook-{}", hook.id)), cx)
                .child(ui::line(hook.name.clone()).flex_1().text_color(palette::strong(cx)))
                .child(ui::line(channel).flex_none().text_size(ui::TEXT_XS).text_color(palette::muted(cx)))
                .on_click(cx.listener(move |this, _, window, cx| {
                    let hook = opened.clone();
                    this.waffle
                        .update(cx, |this, cx| {
                            this.close_admin_dialog(cx);
                            this.edit_hook(&hook, window, cx);
                        })
                        .ok();
                }))
                .into_any_element()
        });
        // lint-allow(unvirtualized-list): one app's webhooks, fifteen a channel at most and a handful in practice
        let list = ui::col().max_h(px(WEBHOOKS_HEIGHT)).children(rows);
        Some(ui::Field::new("Webhooks", cx).child(ui::ScrollArea::fading("app-hooks", list, palette::surface(palette::Level::Overlay, cx))).into_any_element())
    }

    // Over a command's lists while Discord itself asks for permissions to use it.
    pub(super) fn needs(&self, target: &str, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.asked_of_members(target)?;
        let id = target.to_owned();
        let see = ui::Button::new("app-command-needs").variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::Sm).child("Required Permissions").on_click(cx.listener(move |this, _, _, cx| this.show_look(Some(Look::Command(id.clone())), cx)));
        let row = ui::row().justify_end().child(see);
        Some(ui::Alert::with_actions(Notice::Info, Glyph::InfoFill, "Members need server permissions to use this command", "To override this, add members or roles below.", row, cx).into_any_element())
    }

    fn asked_of_members(&self, command: &str) -> Option<u64> {
        match &self.commands {
            Load::Ready(all) => all.iter().find(|c| c.id == command)?.needs,
            _ => None,
        }
    }

    pub(super) fn look_page(&self, look: &Look, cx: &mut Context<Self>) -> AnyElement {
        let (title, body, granted, denied) = match look {
            Look::Bot => {
                let bits = self.bot_permissions(cx).unwrap_or(0);
                (format!("{} Permissions", self.app.name), "What its roles let the bot do across the server. Channels can say otherwise.", perms::names(bits), perms::names(!bits))
            }
            Look::Command(id) => ("Required Permissions".to_owned(), "What members need to use this command, unless an override lets them.", needed(self.asked_of_members(id).unwrap_or(0)), Vec::new()),
        };
        let line = |name: &'static str, on: bool, cx: &gpui_kit::App| {
            let (glyph, ink) = if on { (Glyph::Checkmark, palette::success()) } else { (Glyph::X, palette::danger_ink(cx)) };
            ui::row().gap_2().py_1().child(ui::Icon::new(glyph).size(ui::ICON_MD).flex_none().text_color(ink)).child(ui::line(name).flex_1().text_color(palette::text(cx)))
        };
        let part = |title: &'static str, names: Vec<&'static str>, on: bool, cx: &gpui_kit::App| (!names.is_empty()).then(|| ui::Field::new(title, cx).child(ui::col().children(names.into_iter().map(|n| line(n, on, cx)))));
        let headed = matches!(look, Look::Bot);
        let list = ui::col()
            .id("app-look")
            .gap_4()
            .max_h(px(LIST_HEIGHT))
            .children(part(if headed { "Granted permissions" } else { "" }, granted, true, cx))
            .children(part("Denied permissions", denied, false, cx));
        let back = ui::Button::new("app-look-back").variant(ui::ButtonVariant::Secondary).child("Back").on_click(cx.listener(|this, _, _, cx| this.show_look(None, cx)));
        ui::col()
            .gap_4()
            .child(admin_dialog::head(title, body, cx))
            .child(ui::ScrollArea::faded(list, &self.scroll, palette::surface(palette::Level::Overlay, cx)))
            .child(ui::DialogFooter::new().child(back))
            .into_any_element()
    }
}

impl Waffle {
    fn hooks_of(&self, app_id: &str) -> Vec<Hook> {
        match self.server_settings.as_ref().map(|v| &v.lists.webhooks) {
            Some(Load::Ready(hooks)) => hooks.iter().filter(|h| h.app_id.as_deref() == Some(app_id)).cloned().collect(),
            _ => Vec::new(),
        }
    }

    // Gives the open app its webhooks, as they arrive or as they already are.
    pub(in crate::server_settings) fn fill_app_hooks(&mut self, cx: &mut Context<Self>) {
        let Some(view) = self.admin_form::<ManageApp>() else { return };
        let hooks = self.hooks_of(view.read(cx).app_id());
        view.update(cx, |v, cx| {
            if v.hooks != hooks {
                v.hooks = hooks;
                cx.notify(); // lint-allow(global-notify): notifies the dialog's own entity, not Waffle
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bot_may_do_what_everyone_and_its_roles_may() {
        let roles = [("bot".to_owned(), 4u64), ("mods".to_owned(), 2)];
        assert_eq!(bot_bits(1, &roles, Some(&vec!["bot".into()])), Some(5));
        assert_eq!(bot_bits(1, &roles, None), None, "its roles haven't come yet");
        assert_eq!(bot_bits(1, &[("bot".into(), perms::ADMINISTRATOR)], Some(&vec!["bot".into()])), Some(u64::MAX));
    }

    #[test]
    fn a_command_that_names_no_permission_is_for_administrators() {
        assert_eq!(needed(0), ["Administrator"]);
        assert_eq!(needed(1 << 2), ["Ban members"]);
    }
}
