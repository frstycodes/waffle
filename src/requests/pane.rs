// A message request opened beside the requests page, as Discord's side panel: the conversation and a field to
// answer in. A spam request carries Discord's banner with Mark as Not Spam; sending a message here moves you into
// the conversation, and accepting closes the panel.
use gpui_kit::{AnyElement, Context, Div, FontWeight, Window, div, prelude::*};

use crate::ui::Icon;
use crate::{
    RightPanel, Waffle,
    discord::Channel,
    icons::Glyph,
    palette,
    panel::thread::{ThreadPane, pane_glyph},
    ui::{self},
};

const SPAM_QUESTION: &str = "Was this message spam? Let us know and help improve Discord\u{2019}s spam filtering.";
const NOT_SPAM_TITLE: &str = "Confirm this isn't spam";
const NOT_SPAM_BODY: &str = "Are you sure this message isn't spam?";

impl Waffle {
    // A request's row: its conversation opens in the panel, the page staying where it is.
    pub(crate) fn open_request_panel(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mut dm) = self.dm_requests.iter().find(|d| d.id == id).cloned() else { return };
        if let Some(person) = &dm.recipient {
            dm.name = person.name.clone();
        }
        self.open_thread_panel(dm, window, cx);
    }

    fn request_in_pane(&self) -> Option<&Channel> {
        self.thread_pane().map(|p| &p.thread).filter(|c| c.is_request())
    }

    // Closes the panel and gives the page's composer back.
    pub(crate) fn leave_request_pane(&mut self, cx: &mut Context<Self>) {
        if self.request_in_pane().is_none() {
            return;
        }
        self.use_compose(false, cx);
        self.right_panel = RightPanel::Members;
        cx.notify(); // lint-allow(global-notify): closing the panel resizes the main column beside it
    }

    pub(crate) fn request_in_pane_is(&self, id: &str) -> bool {
        self.request_in_pane().is_some_and(|c| c.id == id)
    }

    // A message sent from the panel carries you into the conversation, as Discord's client does.
    pub(crate) fn sent_from_request_pane(&mut self, channel_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dm) = self.request_in_pane().filter(|c| c.id == channel_id).cloned() else { return };
        cx.defer_in(window, move |this, window, cx| {
            this.leave_request_pane(cx);
            this.guild_id = None;
            this.open_channel(dm, window, cx);
        });
    }

    pub(crate) fn request_pane_head(&self, pane: &ThreadPane, cx: &mut Context<Self>) -> Div {
        let full = pane.thread.id.clone();
        let expand = ui::Button::new("request-pane-full").variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::IconSm).child(pane_glyph(Glyph::Fullscreen)).tooltip_text("Open in Full View").occlude()
            .on_click(cx.listener(move |this, _, window, cx| this.open_request(&full, window, cx)));
        let close = ui::Button::new("request-pane-close").variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::IconSm).child(pane_glyph(Glyph::X)).tooltip_text("Close").occlude()
            .on_click(cx.listener(|this, _, _, cx| this.leave_request_pane(cx)));
        let glyph = if pane.thread.props.spam { Glyph::Shield } else { Glyph::Envelope };
        self.panel_frame(cx)
            .child(Icon::new(glyph).size(ui::ICON_LG).flex_none().text_color(palette::muted(cx)))
            .child(ui::line(pane.thread.name.clone()).flex_1().text_size(ui::TEXT_MD).font_weight(FontWeight::SEMIBOLD))
            .child(expand)
            .child(close)
    }

    pub(crate) fn request_pane_body(&self, pane: &ThreadPane, cx: &mut Context<Self>) -> AnyElement {
        let feed = self.thread_pane_feed(pane, cx);
        let banner = pane.thread.props.spam.then(|| self.spam_banner(&pane.thread.id, cx));
        ui::col().size_full().children(banner).child(div().id("request-feed").flex_1().min_h_0().track_focus(&pane.focus).child(feed)).into_any_element()
    }

    fn spam_banner(&self, id: &str, cx: &mut Context<Self>) -> Div {
        let id = id.to_owned();
        ui::row()
            .flex_none()
            .gap_2()
            .p_2()
            .text_size(ui::TEXT_SM)
            .text_color(palette::muted(cx))
            .child(ui::col().flex_1().gap_1().child(SPAM_QUESTION))
            .child(ui::Button::new("mark-not-spam").variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::Sm).child("Mark as Not Spam").on_click(cx.listener(move |this, _, _, cx| this.mark_not_spam(&id, cx))))
    }

    // Discord asks before it takes a request out of spam.
    // GAP: Discord's dialog also offers to forward the message to its spam team; that report isn't traced, so only the accept runs.
    pub(crate) fn mark_not_spam(&mut self, id: &str, cx: &mut Context<Self>) {
        let id = id.to_owned();
        self.confirm(NOT_SPAM_TITLE, NOT_SPAM_BODY, "Confirm", move |this, _, cx| this.accept_request(&id, cx), cx);
        if let Some(dialog) = &mut self.dialog {
            dialog.danger = false;
        }
    }
}
