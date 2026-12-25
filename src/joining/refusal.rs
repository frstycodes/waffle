// What Discord says to an invite it wouldn't take, told apart by the refusal's code.
use crate::discord::ApiError;

const AGE_TOO_LOW: u64 = 20024;
const AGE_UNKNOWN: u64 = 20086;
const TOO_MANY_SERVERS: u64 = 30001;
const SERVER_FULL: u64 = 30019;
const UNKNOWN_INVITE: u64 = 10006;
const BANNED: u64 = 40007;
const INVITES_PAUSED: u64 = 40069;
const INVALID_COUNTRY: u64 = 50095;
const FRIEND_SELF: u64 = 50096;
const SERVER_LIMITED: u64 = 400002;
const LARGE_SERVER_UNDERAGE: u64 = 700000;

const UNABLE: &str = "Unable to accept invite";

pub(crate) fn titled(error: &ApiError, server_limit: usize) -> (String, String) {
    let (title, body) = match error.code {
        Some(TOO_MANY_SERVERS) => return (format!("You are at the {server_limit} server limit."), line(error)),
        Some(SERVER_FULL) => ("This server is currently full.", "Please try again later."),
        Some(SERVER_LIMITED) => ("This server's features are limited", "Please try again later."),
        Some(LARGE_SERVER_UNDERAGE) => ("Unable to join server", "We use age groups to determine access to certain experiences"),
        Some(AGE_TOO_LOW) => ("Unable to join server", "You can't join this server because of your age group."),
        Some(AGE_UNKNOWN) => ("Confirm your age to join", "Confirm your age to join this server."),
        Some(BANNED) => ("Uh-oh. Looks like you've been banned.", "You'll no longer be able to join or interact within this server."),
        _ => return (UNABLE.into(), line(error)),
    };
    (title.into(), body.into())
}

pub(crate) fn line(error: &ApiError) -> String {
    let known = match error.code {
        Some(TOO_MANY_SERVERS) => "You must leave a server first to join.",
        Some(SERVER_FULL) => "This server is currently full. Please try again later.",
        Some(BANNED) => "Uh-oh. Looks like you've been banned. You'll no longer be able to join or interact within this server.",
        Some(INVITES_PAUSED) => "Invites are currently paused for this server. Please try again later.",
        Some(INVALID_COUNTRY) => "This server is not available in your location.",
        Some(FRIEND_SELF) => "You cannot friend yourself",
        Some(UNKNOWN_INVITE) => "The invite is invalid or has expired.",
        Some(SERVER_LIMITED | LARGE_SERVER_UNDERAGE | AGE_TOO_LOW | AGE_UNKNOWN) => return titled(error, 0).1,
        _ => return error.text.clone(),
    };
    known.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refused(code: Option<u64>, text: &str) -> ApiError {
        ApiError { status: 400, code, text: text.into() }
    }

    #[test]
    fn a_refusal_is_worded_by_its_code_not_its_text() {
        assert_eq!(titled(&refused(Some(TOO_MANY_SERVERS), "anything"), 200).0, "You are at the 200 server limit.");
        assert!(titled(&refused(Some(BANNED), "Unknown Invite"), 100).0.contains("banned"));
        assert_eq!(line(&refused(Some(UNKNOWN_INVITE), "You are banned")), "The invite is invalid or has expired.");
        assert_eq!(line(&refused(Some(AGE_TOO_LOW), "x")), "You can't join this server because of your age group.");
    }

    #[test]
    fn an_unknown_code_keeps_what_discord_said() {
        assert_eq!(titled(&refused(None, "Unknown Invite, banned, paused"), 100), (UNABLE.into(), "Unknown Invite, banned, paused".into()));
        assert_eq!(line(&refused(Some(1), "Slow down")), "Slow down");
    }
}
