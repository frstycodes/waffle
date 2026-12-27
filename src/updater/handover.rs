// Gives the signed-in accounts' tokens to the build an update just put in place. Without a Developer ID, macOS lets
// only the exact build that saved a Keychain entry read it, so every update asked for the password again. The build
// going away reads its entries before the swap, then runs the new one with `--adopt-sign-ins` and writes them to its
// stdin; the new one saves them as its own. They never touch the disk or a command line. Any step that fails leaves
// things as they were: macOS asks once.
use std::{
    collections::BTreeMap,
    io::{Read, Write},
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

use crate::auth;

const ADOPT_ARG: &str = "--adopt-sign-ins";
// Saving a few entries takes milliseconds; a build that takes this long isn't going to answer.
const PATIENCE: Duration = Duration::from_secs(10);
const POLL: Duration = Duration::from_millis(20);

// Tokens by user id.
pub(super) type SignIns = BTreeMap<String, String>;

// The accounts, and the secrets of their cloud storage, this build can read without a prompt; one it can't is left for macOS to ask about.
pub(super) fn sign_ins() -> SignIns {
    let prefs = crate::settings::Prefs::load();
    let storages = prefs.cloud.iter().flat_map(|(account, cloud)| cloud.storages.iter().map(move |kept| crate::cloud::storage::secret_name(account, &kept.id)));
    let ids: Vec<String> = prefs.accounts.iter().map(|a| a.id.clone()).chain(storages).collect();
    auth::without_prompts(|| ids.into_iter().filter_map(|id| Some((id.clone(), auth::own_token(&id)?))).collect())
}

// Hands `sign_ins` to the build now at `exe`. An account it doesn't confirm is saved again by this one, in case the
// new build had already removed the old entry.
pub(super) fn hand_over(exe: &Path, sign_ins: &SignIns) {
    if sign_ins.is_empty() {
        return;
    }
    let adopted = ask(Command::new(exe).arg(ADOPT_ARG), sign_ins, PATIENCE).unwrap_or_else(|e| {
        eprintln!("[updater] the new build didn't take the sign-ins: {e}");
        Vec::new()
    });
    auth::without_prompts(|| {
        for (id, token) in sign_ins.iter().filter(|(id, _)| !adopted.contains(id)) {
            auth::store_token(id, token);
        }
    });
}

// Runs `command` with the sign-ins on its stdin and reads back the ids it saved.
fn ask(command: &mut Command, sign_ins: &SignIns, patience: Duration) -> Result<Vec<String>, String> {
    let input = serde_json::to_vec(sign_ins).map_err(|e| e.to_string())?;
    let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().map_err(|e| e.to_string())?;
    // Dropping the pipe ends the new build's read.
    let sent = child.stdin.take().map(|mut pipe| pipe.write_all(&input));
    let deadline = Instant::now() + patience;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(POLL),
            late => {
                child.kill().ok();
                child.wait().ok();
                return Err(late.err().map_or_else(|| "no answer".into(), |e| e.to_string()));
            }
        }
    };
    if !status.success() || !matches!(sent, Some(Ok(()))) {
        return Err(format!("exited with {status}"));
    }
    let mut answer = String::new();
    child.stdout.take().ok_or("no stdout")?.read_to_string(&mut answer).map_err(|e| e.to_string())?;
    serde_json::from_str(&answer).map_err(|e| e.to_string())
}

// Run by the build being replaced: saves the accounts it sends and does nothing else. False for an ordinary launch.
pub fn adopt_instead() -> bool {
    if !std::env::args().any(|arg| arg == ADOPT_ARG) {
        return false;
    }
    let mut input = String::new();
    std::io::stdin().read_to_string(&mut input).ok();
    println!("{}", auth::without_prompts(|| adopt(&input, auth::replace_token)));
    true
}

// The ids `save` kept, as the JSON list `ask` reads.
fn adopt(input: &str, save: impl Fn(&str, &str) -> bool) -> String {
    let sign_ins: SignIns = serde_json::from_str(input).unwrap_or_default();
    let saved: Vec<&String> = sign_ins.iter().filter(|(id, token)| save(id, token)).map(|(id, _)| id).collect();
    serde_json::to_string(&saved).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn two() -> SignIns {
        [("1", "one"), ("2", "two")].map(|(id, token)| (id.to_owned(), token.to_owned())).into()
    }

    #[test]
    fn only_saved_accounts_are_confirmed() {
        let input = serde_json::to_string(&two()).unwrap();
        assert_eq!(adopt(&input, |id, token| (id, token) == ("2", "two")), r#"["2"]"#);
        assert_eq!(adopt("not json", |_, _| true), "[]");
    }

    #[cfg(unix)]
    fn shell(script: &str) -> Command {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", script]);
        command
    }

    #[cfg(unix)]
    #[test]
    fn the_new_build_gets_the_tokens_on_stdin_and_answers_with_ids() {
        let script = r#"[ "$(cat)" = '{"1":"one","2":"two"}' ] && echo '["1","2"]'"#;
        assert_eq!(ask(&mut shell(script), &two(), PATIENCE), Ok(vec!["1".into(), "2".into()]));
    }

    #[cfg(unix)]
    #[test]
    fn a_build_that_fails_or_never_answers_confirms_nothing() {
        assert!(ask(&mut shell("cat >/dev/null; exit 1"), &two(), PATIENCE).is_err());
        assert!(ask(&mut shell("cat >/dev/null; echo hello"), &two(), PATIENCE).is_err());
        let began = Instant::now();
        assert_eq!(ask(&mut shell("cat >/dev/null; exec sleep 30"), &two(), Duration::from_millis(200)), Err("no answer".into()));
        assert!(began.elapsed() < Duration::from_secs(5));
        assert!(ask(&mut Command::new("/no/such/build"), &two(), PATIENCE).is_err());
    }
}
