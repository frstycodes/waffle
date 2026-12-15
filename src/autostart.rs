// Open at login and Start minimized (Discord's Windows Settings › System). macOS keeps a LaunchAgent plist
// pointing at this executable; Windows an HKCU Run value. Start minimized is the `--minimized` argument the
// login item passes, so a launch from the Dock or Start menu still opens normally.
// GAP: Linux has no login item yet; the Linux build doesn't exist.
use std::sync::atomic::{AtomicBool, Ordering};

const MINIMIZED_ARG: &str = "--minimized";
#[cfg(any(target_os = "macos", test))]
const LABEL: &str = "com.frstycodes.waffle.login";

static MINIMIZED: AtomicBool = AtomicBool::new(false);

/// Whether this launch came from the login item asking for a minimized start. Read once at startup.
pub fn read_launch_args() {
    MINIMIZED.store(std::env::args().any(|arg| arg == MINIMIZED_ARG), Ordering::Relaxed);
}

pub fn start_minimized() -> bool {
    MINIMIZED.load(Ordering::Relaxed)
}

/// True once for the launch that asked to start minimized, so a later window (sign-out, a second account) opens normally.
pub fn take_minimized_start() -> bool {
    MINIMIZED.swap(false, Ordering::Relaxed)
}

/// Writes or removes the login item. The file and registry work run on their own thread.
pub fn apply(open_at_login: bool, start_minimized: bool) {
    std::thread::spawn(move || {
        let Ok(exe) = std::env::current_exe() else { return };
        let exe = exe.to_string_lossy().into_owned();
        platform::apply(open_at_login, &exe, start_minimized);
    });
}

#[cfg(any(target_os = "macos", test))]
fn plist(exe: &str, start_minimized: bool) -> String {
    let escaped = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let minimized = if start_minimized { format!("\n    <string>{MINIMIZED_ARG}</string>") } else { String::new() };
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\">\n<dict>\n  <key>Label</key>\n  <string>{LABEL}</string>\n  <key>ProgramArguments</key>\n  <array>\n    <string>{}</string>{minimized}\n  </array>\n  <key>RunAtLoad</key>\n  <true/>\n</dict>\n</plist>\n",
        escaped(exe)
    )
}

#[cfg(target_os = "macos")]
mod platform {
    pub(super) fn apply(open_at_login: bool, exe: &str, start_minimized: bool) {
        let Some(path) = std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join("Library/LaunchAgents").join(format!("{}.plist", super::LABEL))) else { return };
        if !open_at_login {
            let _ = std::fs::remove_file(path);
            return;
        }
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(path, super::plist(exe, start_minimized));
    }
}

#[cfg(target_os = "windows")]
mod platform {
    const KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";

    pub(super) fn apply(open_at_login: bool, exe: &str, start_minimized: bool) {
        let mut reg = std::process::Command::new("reg");
        if open_at_login {
            let command = if start_minimized { format!("\"{exe}\" {}", super::MINIMIZED_ARG) } else { format!("\"{exe}\"") };
            reg.args(["add", KEY, "/v", "Waffle", "/t", "REG_SZ", "/d", &command, "/f"]);
        } else {
            reg.args(["delete", KEY, "/v", "Waffle", "/f"]);
        }
        let _ = reg.output();
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
mod platform {
    pub(super) fn apply(_: bool, _: &str, _: bool) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plist_runs_the_executable_at_login_and_adds_the_minimized_argument_on_request() {
        let plain = plist("/Applications/Waffle.app/Contents/MacOS/waffle", false);
        assert!(plain.contains("<string>/Applications/Waffle.app/Contents/MacOS/waffle</string>"), "{plain}");
        assert!(plain.contains("<key>RunAtLoad</key>\n  <true/>") && !plain.contains(MINIMIZED_ARG), "{plain}");
        assert!(plist("/w", true).contains("<string>/w</string>\n    <string>--minimized</string>"));
    }

    #[test]
    fn plist_escapes_the_path() {
        assert!(plist("/A & B/<w>", false).contains("<string>/A &amp; B/&lt;w&gt;</string>"));
    }
}
