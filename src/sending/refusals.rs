//! A send Discord refused, said in the right words: under the message that failed, or as a dialog when it's about
//! you and not the message.
use crate::attachments::{Fit, PendingFile};
use std::time::Duration;

use gpui_kit::Context;

use crate::{
    Waffle,
    discord::{Message, SendError, SendState},
};

/// Discord's page on why a direct message didn't go through.
pub(crate) const REASONS_URL: &str = "https://support.discord.com/hc/en-us/articles/360060145013";

/// What the failed message says of why, and whether Discord's page of reasons goes with it.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Refusal {
    pub text: String,
    pub reasons: bool,
    // Your own storage didn't take a file: what to do about it.
    pub cloud: Option<crate::cloud::note::Way>,
}

#[derive(Debug, PartialEq)]
enum Verdict {
    Says(Refusal),
    // Slowmode: the countdown says it.
    Slowmode(Option<Duration>),
    TooFast,
    // AutoMod's own words; the text goes back to its box.
    AutoMod(String),
}

struct Place {
    dm: bool,
    post: bool,
    // The most a message's files may weigh, in MB.
    limit_mb: u64,
}

// Discord's words by its error code; its own text for a code it doesn't word.
fn verdict(error: &SendError, place: &Place) -> Verdict {
    let says = |text: &str| Verdict::Says(Refusal { text: text.to_owned(), reasons: false, cloud: None });
    let undelivered = |text: &str| Verdict::Says(Refusal { text: text.to_owned(), reasons: true, cloud: None });
    if let Some(text) = crate::thread_state::send_refusal(error.code, place.post) {
        return says(text);
    }
    match error.code {
        Some(20016) => Verdict::Slowmode(error.retry_after.filter(|s| s.is_finite() && *s >= 0.).map(Duration::from_secs_f64)),
        Some(200000 | 200001) => Verdict::AutoMod(error.text.clone()),
        Some(20009) if place.dm => says("Your message could not be sent. Discord detected that it may contain sensitive content, which is not allowed in this conversation."),
        Some(20009) => says("Your message could not be sent. Discord detected that it may contain sensitive content, which is not allowed in this server."),
        Some(30053) => Verdict::Says(Refusal { text: format!("Your attachment(s) are too large. Maximum total size is {} MB.", place.limit_mb), reasons: false, cloud: None }),
        Some(40002) => says("You need to verify your email or phone before you can send messages here."),
        Some(40003) => says("You are sending too many new direct messages. Hold off for a few minutes before trying to message this person again."),
        Some(40004) => says("Sending messages to this channel has been temporarily disabled. Try again in a bit."),
        Some(50013) => says("You don't have permission to do that here."),
        Some(50146) => says("We couldn't find your file upload. Try removing the attachment and adding it again."),
        Some(50251) => says("This user does not allow messages from Game Friends in Discord, try sending them a message in-game instead!"),
        Some(50252) => says("This user cannot receive messages while offline."),
        Some(50278) => undelivered("Your message could not be delivered. Send a friend request first and start the conversation once they've accepted."),
        Some(50007) => undelivered("Your message could not be delivered."),
        Some(240000 | 240001) => says("Your message could not be delivered because this message contains a link blocked by Discord."),
        Some(400005) => says("Server is too busy, please try again later."),
        _ if error.status == 429 => Verdict::TooFast,
        _ => says(&error.text),
    }
}

impl Waffle {
    /// Marks the pending copy under `nonce` failed and says why.
    pub(crate) fn refuse(&mut self, channel_id: &str, nonce: &str, error: SendError, cx: &mut Context<Self>) {
        let post = self.thread_now(channel_id).is_some_and(|t| self.is_post(&t));
        let place = Place { dm: self.dms.iter().any(|d| d.id == channel_id), post, limit_mb: self.upload_limit() / (1024 * 1024) };
        let refusal = match verdict(&error, &place) {
            Verdict::Says(refusal) => refusal,
            Verdict::Slowmode(wait) => {
                if let Some(wait) = wait {
                    self.start_countdown(channel_id, wait, cx);
                }
                Refusal { text: "Slowmode is on.".into(), reasons: false, cloud: None }
            }
            Verdict::TooFast => {
                self.notice("WOAH THERE. WAY TOO SPICY", "You're sending messages too quickly!", "Enter the chill zone", cx);
                Refusal { text: "You're sending messages too quickly!".into(), reasons: false, cloud: None }
            }
            Verdict::AutoMod(text) => {
                self.notice("Message not sent", text.clone(), "Okay", cx);
                if self.return_text(channel_id, nonce, cx) {
                    return;
                }
                Refusal { text, reasons: false, cloud: None }
            }
        };
        if self.return_files(channel_id, nonce, &refusal.text, cx) {
            return;
        }
        if let Some(job) = self.uploads.get_mut(nonce) {
            job.error = Some(refusal.text.clone());
        }
        self.desk.refusals.insert(nonce.to_owned(), refusal);
        self.redraw_main(cx);
    }

    // The refused message leaves the feed and its text is the draft again, unless something else is being written or
    // it carried files.
    fn return_text(&mut self, channel_id: &str, nonce: &str, cx: &mut Context<Self>) -> bool {
        let failed = |m: &&Message| m.nonce.as_deref() == Some(nonce) && m.state != SendState::Sent;
        let Some(message) = self.feeds.get(channel_id).and_then(|f| f.messages.iter().find(failed)).cloned() else { return false };
        if self.uploads.contains_key(nonce) || !message.stickers.is_empty() || message.content.is_empty() {
            return false;
        }
        if !self.give_back(channel_id, &message.content, Vec::new(), message.reply.as_deref().cloned(), cx) {
            return false;
        }
        self.remove_message(channel_id, &message.id);
        true
    }

    // The same for a message with files: its words and files wait in the box again, with why they didn't go. With
    // something else being written there, the message stays in the feed with its Resend.
    fn return_files(&mut self, channel_id: &str, nonce: &str, why: &str, cx: &mut Context<Self>) -> bool {
        let Some(job) = self.uploads.get(nonce).filter(|job| job.options == Default::default()).cloned() else { return false };
        let failed = |m: &&Message| m.nonce.as_deref() == Some(nonce) && m.state != SendState::Sent;
        let Some(message) = self.feeds.get(channel_id).and_then(|f| f.messages.iter().find(failed)).cloned() else { return false };
        let open = self.compose_channel().is_some_and(|c| c.id == channel_id);
        let holding = if open { !self.pending_files.is_empty() } else { self.drafts.holds_files(channel_id) };
        // A file already in your storage keeps its link here, for Resend, rather than going up again.
        if !message.stickers.is_empty() || holding || job.cloud.iter().any(|file| file.placed.is_some()) {
            return false;
        }
        let cloud = job.cloud.into_iter().map(|file| PendingFile { fit: Fit::Cloud, cloud: file.pick, ..PendingFile::again(file.upload) });
        let files = job.files.into_iter().map(PendingFile::again).chain(cloud).collect();
        if !self.give_back(channel_id, &job.content, files, message.reply.as_deref().cloned(), cx) {
            return false;
        }
        self.uploads.remove(nonce);
        self.remove_message(channel_id, &message.id);
        match open {
            true => self.send_error = Some(why.to_owned().into()),
            false => self.show_failure(why.to_owned(), cx),
        }
        self.redraw_main(cx);
        true
    }

    /// Puts a channel's draft in its composer when that's the one in use, from outside a window's own event.
    pub(crate) fn show_draft(&mut self, channel_id: &str, cx: &mut Context<Self>) {
        let channel_id = channel_id.to_owned();
        let (window, this) = (self.main_window, cx.weak_entity());
        cx.defer(move |cx| {
            window
                .update(cx, |_, window, cx| {
                    this.update(cx, |this, cx| {
                        if this.compose_channel().is_some_and(|c| c.id == channel_id) {
                            this.restore_draft(window, cx);
                            this.redraw_main(cx);
                        }
                    })
                    .ok();
                })
                .ok();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refused(status: u16, code: Option<u64>) -> SendError {
        SendError { status, code, retry_after: Some(12.5), text: "Raw text".into() }
    }
    const HERE: Place = Place { dm: false, post: false, limit_mb: 10 };

    #[test]
    fn known_codes_have_their_own_words() {
        let text = |code| match verdict(&refused(400, code), &HERE) {
            Verdict::Says(refusal) => refusal,
            other => panic!("{other:?}"),
        };
        assert!(text(Some(50007)).reasons);
        assert!(text(Some(50278)).text.contains("friend request"));
        assert!(text(Some(30053)).text.ends_with("10 MB."));
        assert!(text(Some(160006)).text.contains("maximum number of threads"));
        assert_eq!(text(Some(1)).text, "Raw text");
        assert_eq!(text(None).text, "Raw text");
    }

    #[test]
    fn slowmode_waits_and_everything_else_too_fast_is_a_dialog() {
        assert_eq!(verdict(&refused(429, Some(20016)), &HERE), Verdict::Slowmode(Some(Duration::from_millis(12_500))));
        assert_eq!(verdict(&refused(429, None), &HERE), Verdict::TooFast);
        assert_eq!(verdict(&refused(400, Some(200000)), &HERE), Verdict::AutoMod("Raw text".into()));
    }
}
