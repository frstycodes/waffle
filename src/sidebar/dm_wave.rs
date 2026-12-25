// The Wave button on a conversation with a new friend where nobody has said anything yet.
use gpui_kit::{AnyElement, Context, SharedString, prelude::*};

use crate::{
    Waffle,
    discord::{Channel, Message, Relation, SendState, Sticker, StickerFormat},
    icons::Glyph,
    system_message::{Shape, shape, snowflake_at},
    ui,
};

const WAVE_HOURS: i64 = 5;
const WAVE_STICKER: &str = "749054660769218631";

// `quiet`: the conversation holds nothing anyone wrote.
fn wave_due(dm: &str, quiet: bool, now: i64) -> bool {
    quiet && dm.parse::<u64>().is_ok_and(|id| id > snowflake_at(now - WAVE_HOURS * 60 * 60 * 1000))
}

impl Waffle {
    pub(super) fn wave_button(&self, dm: &Channel, cx: &mut Context<Self>) -> Option<AnyElement> {
        let user = dm.recipient.as_ref().filter(|u| self.relation(&u.id) == Some(Relation::Friend))?;
        let quiet = match self.feeds.get(&dm.id).filter(|f| f.loaded || !f.messages.is_empty()) {
            Some(feed) => feed.messages.iter().all(|m| shape(m) != Shape::Message),
            None => self.last_message.get(&dm.id).is_none_or(|id| *id == 0),
        };
        if !wave_due(&dm.id, quiet, chrono::Utc::now().timestamp_millis()) {
            return None;
        }
        let id = dm.id.clone();
        let button = ui::Button::new(SharedString::from(format!("dm-wave-{}", dm.id)))
            .variant(ui::ButtonVariant::Secondary)
            .size(ui::ButtonSize::Sm)
            .icon(Glyph::HandWaving)
            .child("Wave")
            .tooltip_text(format!("Wave to {}", user.name))
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.wave_to(id.clone(), cx);
            }));
        Some(button.into_any_element())
    }

    fn wave_to(&mut self, channel_id: String, cx: &mut Context<Self>) {
        let (Some(client), Some(me)) = (self.client.clone(), self.me.clone()) else { return };
        let nonce = crate::nonce();
        let sticker = Sticker { id: WAVE_STICKER.into(), name: "Wave".into(), format: StickerFormat::Lottie, tags: String::new() };
        let pending = Message {
            id: format!("pending-{nonce}"),
            channel_id: channel_id.clone(),
            author: me,
            timestamp: chrono::Utc::now().to_rfc3339(),
            nonce: Some(nonce.clone()),
            state: SendState::Sending,
            stickers: vec![sticker],
            ..Default::default()
        };
        self.push_local(pending, cx);
        cx.spawn(async move |this, cx| {
            let result = client.send_sticker(&channel_id, WAVE_STICKER, &nonce, None, false).await;
            this.update(cx, |this, cx| {
                if let Err(error) = &result {
                    this.show_failure(format!("Couldn't wave: {error}"), cx);
                }
                this.settle(&channel_id, &nonce, result, cx);
            })
            .ok();
        })
        // lint-allow(detached-task): ends when the send answers, or at once if the app is gone
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wave_is_offered_for_five_hours_and_only_to_silence() {
        let now = 1_700_000_000_000;
        let made = |hours: i64| snowflake_at(now - hours * 60 * 60 * 1000).to_string();
        assert!(wave_due(&made(1), true, now));
        assert!(!wave_due(&made(1), false, now));
        assert!(!wave_due(&made(6), true, now));
    }
}
