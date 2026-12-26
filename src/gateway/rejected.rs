//! The gateway refused the token (close code 4004): is it dead, or was that a hiccup?

use std::time::Duration;

use crate::*;

// Between attempts while Discord can't be asked whether the token still works.
const ASK_AGAIN: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, PartialEq)]
enum Verdict {
    // REST refuses it too, or takes it for the second time while the gateway keeps refusing.
    Dead,
    // REST takes it: try the gateway once more.
    Works,
    // Disabled, suspended or on its way out. Its token is kept: the account may come back.
    Blocked(discord::Blocked),
    // No answer (offline, a 5xx): it says nothing about the token.
    Unknown,
}

// `answer` is `GET /users/@me` with the token; `retried`, whether the gateway already refused it after REST took it.
fn verdict(answer: Result<(), &str>, retried: bool) -> Verdict {
    match answer {
        Err(error) if discord::is_unauthorized(error) => Verdict::Dead,
        Err(error) => discord::Blocked::from_text(error).map_or(Verdict::Unknown, Verdict::Blocked),
        Ok(()) if retried => Verdict::Dead,
        Ok(()) => Verdict::Works,
    }
}

impl Waffle {
    // Only a dead token is forgotten (that sends you to sign in); anything else reconnects with the same token.
    pub(crate) fn verify_rejected_token(&mut self, cx: &mut Context<Self>) {
        let (Some(client), Some(token)) = (self.client.clone(), self.token.clone()) else { return self.sign_in(cx) };
        self.status = Status::Reconnecting;
        self.connection_lost(cx);
        cx.spawn(async move |this, cx| {
            let answer = client.call(discord::Method::GET, "/users/@me".into(), None).await.map(drop);
            if answer.as_ref().is_err_and(|e| !discord::is_unauthorized(e)) {
                cx.background_executor().timer(ASK_AGAIN).await;
            }
            this.update(cx, |this, cx| {
                // Another account was switched to, or this one signed out, while we asked.
                if this.token.as_ref() != Some(&token) {
                    return;
                }
                match verdict(answer.as_ref().map(|_| ()).map_err(String::as_str), this.auth_retried) {
                    // The first launch keeps the account and asks to sign it in again.
                    Verdict::Dead if this.first_launch_refused(cx) => eprintln!("gateway: token refused at the first launch"),
                    Verdict::Dead => {
                        eprintln!("gateway: token refused, signing out");
                        this.notices.signed_out = this.forget_rejected_account(&token);
                        this.sign_in(cx);
                    }
                    Verdict::Blocked(why) => this.show_blocked(why, this.prefs.account.clone(), cx),
                    Verdict::Works => {
                        eprintln!("gateway: 4004 but the token still works, reconnecting");
                        this.auth_retried = true;
                        this.connect(token, cx);
                    }
                    Verdict::Unknown => this.connect(token, cx),
                }
            })
            .ok();
        })
        // lint-allow(detached-task): one REST check of the token, then it ends
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_answer_from_discord_ends_a_session() {
        let refused = discord::SESSION_EXPIRED;
        assert_eq!(verdict(Err(refused), false), Verdict::Dead);
        assert_eq!(verdict(Err("connection reset"), false), Verdict::Unknown);
        assert_eq!(verdict(Err("connection reset"), true), Verdict::Unknown, "offline twice still isn't a refusal");
        assert_eq!(verdict(Err(discord::Blocked::Disabled.text()), true), Verdict::Blocked(discord::Blocked::Disabled));
        assert_eq!(verdict(Ok(()), false), Verdict::Works);
        assert_eq!(verdict(Ok(()), true), Verdict::Dead);
    }
}
