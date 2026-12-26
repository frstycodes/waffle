// The dialogs over the whole app. Each is one variant that says when it is open, how it draws and how it closes, so
// drawing, "is one open" and Esc can't disagree about which exist or which is in front.
use gpui_kit::{AnyElement, Context, Window};

use crate::Waffle;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum RootDialog {
    KeyboardCombos,
    Mfa,
    Confirm,
    Crop,
    Admin,
    CreateChannel,
    CreateServer,
    Invite,
    StageTopic,
    ModifyAttachment,
    Clip,
    NotificationSettings,
    ForumTag,
}

impl RootDialog {
    // Front to back. A variant left out is never constructed, which the build refuses.
    const ALL: [Self; 13] = [
        Self::KeyboardCombos,
        Self::Mfa,
        Self::Confirm,
        Self::Crop,
        Self::Admin,
        Self::CreateChannel,
        Self::CreateServer,
        Self::Invite,
        Self::StageTopic,
        Self::ModifyAttachment,
        Self::Clip,
        Self::NotificationSettings,
        Self::ForumTag,
    ];

    fn is_open(self, app: &Waffle) -> bool {
        match self {
            Self::KeyboardCombos => app.keyboard_combos,
            Self::Mfa => app.mfa_open(),
            Self::Confirm => app.dialog.is_some(),
            Self::Crop => app.crop.is_some(),
            Self::Admin => app.admin_dialog.is_some(),
            Self::CreateChannel => app.create_channel.is_some(),
            Self::CreateServer => app.create_server.is_some(),
            Self::Invite => app.invite.is_some(),
            Self::StageTopic => app.stage_topic.is_some(),
            Self::ModifyAttachment => app.modify_attachment.is_some(),
            Self::Clip => app.clip_dialog.is_some(),
            Self::NotificationSettings => app.notification_settings.is_some(),
            Self::ForumTag => app.tag_dialog_open(),
        }
    }

    // Drawn over the dialog it interrupts; any other takes the place of the ones behind it.
    fn stacks(self) -> bool {
        matches!(self, Self::KeyboardCombos | Self::Mfa)
    }

    fn render(self, app: &Waffle, window: &mut Window, cx: &mut Context<Waffle>) -> Option<AnyElement> {
        match self {
            Self::KeyboardCombos => app.render_keyboard_combos(window, cx),
            Self::Mfa => app.render_mfa(window, cx),
            Self::Confirm => app.render_dialog(window, cx),
            Self::Crop => app.render_crop(window, cx),
            Self::Admin => app.render_admin_dialog(window, cx),
            Self::CreateChannel => app.render_create_channel(window, cx),
            Self::CreateServer => app.render_create_server(window, cx),
            Self::Invite => app.render_invite(window, cx),
            Self::StageTopic => app.render_stage_topic(window, cx),
            Self::ModifyAttachment => app.render_modify_attachment(window, cx),
            Self::Clip => app.render_clip_dialog(window, cx),
            Self::NotificationSettings => app.render_notification_settings(window, cx),
            Self::ForumTag => app.render_tag_dialog(window, cx),
        }
    }

    fn close(self, app: &mut Waffle, cx: &mut Context<Waffle>) {
        match self {
            Self::KeyboardCombos => app.set_keyboard_combos(false, cx),
            Self::Mfa => app.close_mfa(cx),
            Self::Confirm => app.dialog = None,
            Self::Crop => _ = app.close_crop(cx),
            Self::Admin => app.leave_admin_dialog(cx),
            Self::CreateChannel => app.create_channel = None,
            Self::CreateServer => app.create_server = None,
            Self::Invite => app.invite = None,
            Self::StageTopic => app.stage_topic = None,
            Self::ModifyAttachment => app.modify_attachment = None,
            Self::Clip => app.clip_dialog = None,
            Self::NotificationSettings => _ = app.dismiss_notification_settings(cx),
            Self::ForumTag => _ = app.close_tag_dialog(cx),
        }
    }
}

impl Waffle {
    fn root_dialogs(&self) -> impl Iterator<Item = RootDialog> + '_ {
        RootDialog::ALL.into_iter().filter(move |dialog| dialog.is_open(self))
    }

    pub(crate) fn dialog_open(&self) -> bool {
        self.captcha.is_some() || self.root_dialogs().next().is_some()
    }

    // The question `Waffle::dialog` asks, with no other dialog over it.
    pub(super) fn confirm_in_front(&self) -> bool {
        self.root_dialogs().next() == Some(RootDialog::Confirm)
    }

    // The front dialog, and behind one that stacks, what it interrupts.
    pub(crate) fn render_dialogs(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let open: Vec<RootDialog> = self.root_dialogs().collect();
        let front = open.iter().position(|dialog| !dialog.stacks()).map_or(open.len(), |at| at + 1);
        open[..front].iter().rev().filter_map(|dialog| dialog.render(self, window, cx)).collect()
    }

    pub(super) fn close_root_dialog(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(front) = self.root_dialogs().next() else { return false };
        front.close(self, cx);
        cx.notify(); // lint-allow(global-notify): the layer the dialogs share is there only while one is open, which the app's root decides
        true
    }
}
