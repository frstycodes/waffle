// Signing in with an email and password, as Discord's web client does: POST /auth/login, then /auth/mfa/<kind> when the
// account has two-factor on. The password lives in the request and nowhere else: never kept, never printed.
use super::*;

// What signing in answers, in order: a captcha to solve any number of times, then one of the rest.
pub enum Reply {
    /// The page showing Discord's captcha.
    Captcha(crate::captcha::Page),
    SignedIn(String),
    /// The password was right; this account also wants a code.
    Code(Ticket),
    /// Discord texted a code to this number, partly hidden.
    Texted(String),
    Refused(Refusal),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Field {
    Login,
    Password,
    Code,
}

#[derive(PartialEq, Eq, Debug)]
pub struct Refusal {
    // The field it's about; None when it's about the whole attempt.
    pub field: Option<Field>,
    pub text: String,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CodeKind {
    App,
    Sms,
    Backup,
}

impl CodeKind {
    pub fn digits(self) -> usize {
        match self {
            CodeKind::App | CodeKind::Sms => 6,
            CodeKind::Backup => 8,
        }
    }

    fn path(self) -> &'static str {
        match self {
            CodeKind::App => "auth/mfa/totp",
            CodeKind::Sms => "auth/mfa/sms",
            CodeKind::Backup => "auth/mfa/backup",
        }
    }
}

// Discord's go-ahead for the second step, and the ways this account can take it.
#[derive(Clone)]
pub struct Ticket {
    ticket: String,
    instance: Value,
    fingerprint: Option<String>,
    pub kinds: Vec<CodeKind>,
}

#[cfg(debug_assertions)]
impl Ticket {
    pub fn demo() -> Self {
        Self { ticket: String::new(), instance: Value::Null, fingerprint: None, kinds: vec![CodeKind::App, CodeKind::Sms, CodeKind::Backup] }
    }
}

pub fn log_in(login: String, password: String) -> mpsc::UnboundedReceiver<Reply> {
    run(async move |tx| {
        crate::discord::load_build_number().await;
        let fingerprint = web_fingerprint().await;
        let body = json!({ "login": login, "password": password, "undelete": false, "login_source": null, "gift_code_sku_id": null });
        match post_as_web(fingerprint.as_deref(), "auth/login", &body, |page| drop(tx.unbounded_send(Reply::Captcha(page)))).await {
            Ok(answer) => signed_in(&answer).or_else(|| ticket(&answer, fingerprint)).unwrap_or_else(|| Reply::Refused(odd())),
            Err(refused) => Reply::Refused(refusal(&refused)),
        }
    })
}

pub fn verify(ticket: Ticket, kind: CodeKind, code: String) -> mpsc::UnboundedReceiver<Reply> {
    run(async move |tx| {
        let body = json!({ "code": code, "ticket": ticket.ticket, "login_source": null, "gift_code_sku_id": null, "login_instance_id": ticket.instance });
        match post_as_web(ticket.fingerprint.as_deref(), kind.path(), &body, |page| drop(tx.unbounded_send(Reply::Captcha(page)))).await {
            Ok(answer) => signed_in(&answer).unwrap_or_else(|| Reply::Refused(odd())),
            Err(refused) => Reply::Refused(Refusal { field: Some(Field::Code), ..refusal(&refused) }),
        }
    })
}

pub fn text_me(ticket: Ticket) -> mpsc::UnboundedReceiver<Reply> {
    run(async move |tx| match post_as_web(ticket.fingerprint.as_deref(), "auth/mfa/sms/send", &json!({ "ticket": ticket.ticket }), |page| drop(tx.unbounded_send(Reply::Captcha(page)))).await {
        Ok(answer) => Reply::Texted(answer["phone"].as_str().unwrap_or("your phone").to_owned()),
        Err(refused) => Reply::Refused(Refusal { field: Some(Field::Code), ..refusal(&refused) }),
    })
}

// Runs one exchange; dropping the receiver leaves it to finish unheard.
fn run<F: Future<Output = Reply> + Send>(exchange: impl FnOnce(mpsc::UnboundedSender<Reply>) -> F + Send + 'static) -> mpsc::UnboundedReceiver<Reply> {
    let (tx, rx) = mpsc::unbounded();
    discord::runtime().spawn(async move {
        let reply = exchange(tx.clone()).await;
        let _ = tx.unbounded_send(reply);
    });
    rx
}

fn signed_in(answer: &Value) -> Option<Reply> {
    answer["token"].as_str().map(|token| Reply::SignedIn(token.to_owned()))
}

fn ticket(answer: &Value, fingerprint: Option<String>) -> Option<Reply> {
    let ticket = answer["ticket"].as_str()?.to_owned();
    let on = |key: &str| answer[key].as_bool() == Some(true);
    let kinds: Vec<_> = [(CodeKind::App, "totp"), (CodeKind::Sms, "sms"), (CodeKind::Backup, "backup")].into_iter().filter(|(_, key)| on(key)).map(|(kind, _)| kind).collect();
    if kinds.is_empty() {
        // GAP: security keys need the system's passkey sheet, which Waffle doesn't open yet.
        return Some(Reply::Refused(Refusal { field: None, text: "This account signs in with a security key, which Waffle can't use yet. Sign in with your phone instead.".into() }));
    }
    Some(Reply::Code(Ticket { ticket, instance: answer["login_instance_id"].clone(), fingerprint, kinds }))
}

fn odd() -> Refusal {
    Refusal { field: None, text: "Discord's answer made no sense to Waffle. Try again, or sign in with your phone.".into() }
}

// Discord's own words, on the field they're about.
fn refusal(refused: &Refused) -> Refusal {
    let body = &refused.body;
    if body["suspended_user_token"].is_string() {
        return Refusal { field: None, text: "Discord has suspended this account. Sign in at discord.com to see why.".into() };
    }
    let first = |key: &str| body["errors"][key]["_errors"][0]["message"].as_str().or_else(|| body[key][0].as_str());
    // A wrong pair is reported on both fields; it's said once, under the password.
    let (field, text) = match (first("login"), first("password")) {
        (_, Some(text)) => (Some(Field::Password), text),
        (Some(text), None) => (Some(Field::Login), text),
        (None, None) => (None, refused.message.as_str()),
    };
    Refusal { field, text: text.to_owned() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refused(body: Value) -> Refusal {
        refusal(&Refused { message: body["message"].as_str().unwrap_or("400 Bad Request").to_owned(), body })
    }

    #[test]
    fn a_wrong_pair_is_said_once_under_the_password() {
        let wrong = json!({ "_errors": [{ "code": "INVALID_LOGIN", "message": "Login or password is invalid." }] });
        let refusal = refused(json!({ "code": 50035, "message": "Invalid Form Body", "errors": { "login": wrong, "password": wrong } }));
        assert_eq!(refusal, Refusal { field: Some(Field::Password), text: "Login or password is invalid.".into() });
    }

    #[test]
    fn an_error_on_one_field_or_none_stays_where_it_belongs() {
        let location = refused(json!({ "errors": { "login": { "_errors": [{ "message": "New login location detected, please check your e-mail." }] } } }));
        assert_eq!(location.field, Some(Field::Login));
        assert_eq!(refused(json!({ "message": "You are being rate limited." })), Refusal { field: None, text: "You are being rate limited.".into() });
        assert_eq!(refused(json!({ "login": ["This field is required"] })).field, Some(Field::Login), "the old form errors");
    }

    #[test]
    fn two_factor_offers_only_what_the_account_has() {
        let Some(Reply::Code(ticket)) = ticket(&json!({ "mfa": true, "ticket": "t", "totp": true, "sms": false, "backup": true, "login_instance_id": "i" }), None) else { panic!("a code is asked for") };
        assert_eq!(ticket.kinds, [CodeKind::App, CodeKind::Backup]);
        assert!(matches!(super::ticket(&json!({ "mfa": true, "ticket": "t", "webauthn": "{}" }), None), Some(Reply::Refused(_))), "a security key alone can't be used");
    }
}
