// What Discord may ask for before it does what a request says: a second-factor code (servers that require one of
// their moderators), or a captcha. The request waits while the app asks, then goes again with the answer.
use futures::channel::oneshot;

use super::*;
use crate::captcha;

const MFA_REQUIRED: u64 = 60003;

pub enum Challenge {
    Code(CodeChallenge),
    // A page to open in the browser; the request carries on once it's solved there.
    Captcha(String),
}

pub struct CodeChallenge {
    pub ticket: String,
    pub methods: Vec<CodeMethod>,
    // The proof the retried request carries. Dropped unanswered, the request fails as cancelled.
    pub reply: oneshot::Sender<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CodeMethod {
    App,
    Sms,
    Backup,
}

impl CodeMethod {
    pub fn wire(self) -> &'static str {
        match self {
            Self::App => "totp",
            Self::Sms => "sms",
            Self::Backup => "backup",
        }
    }
}

static ASK: std::sync::Mutex<Option<mpsc::UnboundedSender<Challenge>>> = std::sync::Mutex::new(None);

/// Where requests' challenges arrive. One listener at a time: the last to ask.
pub fn challenges() -> mpsc::UnboundedReceiver<Challenge> {
    let (tx, rx) = mpsc::unbounded();
    if let Ok(mut ask) = ASK.lock() {
        *ask = Some(tx);
    }
    rx
}

fn ask(challenge: Challenge) -> Result<(), String> {
    let sender = ASK.lock().ok().and_then(|ask| ask.clone()).ok_or(CANCELLED)?;
    sender.unbounded_send(challenge).map_err(|_| CANCELLED.to_owned())
}

const CANCELLED: &str = "Multi-factor authentication cancelled";

#[derive(Debug, PartialEq)]
pub(super) enum Asked {
    Code { ticket: String, methods: Vec<CodeMethod> },
    Captcha,
}

pub(super) fn asked(status: u16, body: &Value) -> Option<Asked> {
    if status == 400 && captcha::Challenge::from_response(body).is_some() {
        return Some(Asked::Captcha);
    }
    if status != 401 || body["code"].as_u64() != Some(MFA_REQUIRED) {
        return None;
    }
    let methods = body["mfa"]["methods"].as_array().into_iter().flatten().filter_map(|m| match m["type"].as_str()? {
        "totp" => Some(CodeMethod::App),
        "sms" => Some(CodeMethod::Sms),
        "backup" => Some(CodeMethod::Backup),
        // Passkeys and the account's password are left to Discord itself.
        _ => None,
    });
    Some(Asked::Code { ticket: body["mfa"]["ticket"].as_str()?.to_owned(), methods: methods.collect() })
}

// Waits for the person, then gives the headers the request goes again with.
pub(super) async fn answer(asked: Asked, body: &Value) -> Result<Vec<(&'static str, String)>, String> {
    match asked {
        Asked::Captcha => {
            let challenge = captcha::Challenge::from_response(body).ok_or("Discord asked for an unknown captcha")?;
            let pending = captcha::serve(&challenge).await?;
            ask(Challenge::Captcha(pending.url.clone()))?;
            let key = pending.solved().await?;
            Ok(challenge.headers(&key))
        }
        Asked::Code { methods, .. } if methods.is_empty() => Err("This needs your passkey or password. Do it in Discord.".into()),
        Asked::Code { ticket, methods } => {
            let (reply, answered) = oneshot::channel();
            ask(Challenge::Code(CodeChallenge { ticket, methods, reply }))?;
            let proof = answered.await.map_err(|_| CANCELLED.to_owned())?;
            Ok(vec![("X-Discord-MFA-Authorization", proof)])
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_challenge_is_one() {
        let mfa = json!({ "code": 60003, "message": "Two factor is required for this operation", "mfa": { "ticket": "t", "methods": [{ "type": "webauthn" }, { "type": "totp" }, { "type": "backup" }] } });
        assert_eq!(asked(401, &mfa), Some(Asked::Code { ticket: "t".into(), methods: vec![CodeMethod::App, CodeMethod::Backup] }));
        assert_eq!(asked(401, &json!({ "code": 0, "message": "401: Unauthorized" })), None, "a dead token");
        assert_eq!(asked(400, &json!({ "captcha_key": ["captcha-required"], "captcha_service": "hcaptcha", "captcha_sitekey": "s" })), Some(Asked::Captcha));
        assert_eq!(asked(400, &json!({ "code": 50035 })), None);
    }

    #[test]
    fn a_refused_challenge_isnt_a_dead_token() {
        assert!(!is_unauthorized(&error_text(401, &json!({ "code": 60003, "message": "Two factor is required for this operation" }))));
        assert!(is_unauthorized(&error_text(401, &json!({ "code": 0, "message": "401: Unauthorized" }))));
        assert!(is_unauthorized(&error_text(401, &json!({ "code": 40001, "message": "Unauthorized" }))));
    }
}
