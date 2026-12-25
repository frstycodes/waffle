// Open at login and Start minimized (Discord's Windows Settings › System). macOS keeps a LaunchAgent plist
// pointing at this executable; Windows an HKCU Run value. Start minimized is the `--minimized` argument the
// login item passes, so a launch from the Dock or Start menu still opens normally. The switch shows what the OS
// will do: an item turned off in System Settings › Login Items or Task Manager › Startup reads as off.
// GAP: Linux has no login item yet; the Linux build doesn't exist.
use std::sync::{
    Mutex, PoisonError,
    atomic::{AtomicBool, Ordering},
};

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

/// Follows the OS: the saved pref is corrected when the login item is missing or was switched off outside Waffle.
pub fn sync(prefs: &mut crate::settings::Prefs) {
    let Some(on) = platform::enabled() else { return };
    if on == prefs.open_at_login {
        return;
    }
    prefs.open_at_login = on;
    prefs.save();
}

/// Writes or removes the login item. The file and registry work run on their own thread, one at a time, and
/// each writes the newest choice, so quick flips can't finish out of order.
pub fn apply(open_at_login: bool, start_minimized: bool) {
    static WANTED: Mutex<(bool, bool)> = Mutex::new((false, false));
    static WRITING: Mutex<()> = Mutex::new(());
    *WANTED.lock().unwrap_or_else(PoisonError::into_inner) = (open_at_login, start_minimized);
    std::thread::spawn(move || {
        let _turn = WRITING.lock().unwrap_or_else(PoisonError::into_inner);
        let (open_at_login, start_minimized) = *WANTED.lock().unwrap_or_else(PoisonError::into_inner);
        let Ok(exe) = std::env::current_exe() else { return };
        let exe = exe.to_string_lossy().into_owned();
        platform::apply(open_at_login, &exe, start_minimized);
    });
}

/// Removes every trace of the login item, on uninstall.
#[cfg(target_os = "windows")]
pub fn forget() {
    platform::forget();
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
    use std::path::{Path, PathBuf};

    use objc2::{msg_send, rc::Retained, runtime::AnyClass};
    use objc2_foundation::{NSString, NSURL};

    // SMAppService, which reports what System Settings › Login Items says about a LaunchAgent.
    #[link(name = "ServiceManagement", kind = "framework")]
    unsafe extern "C" {}

    // SMAppServiceStatusRequiresApproval: listed, but switched off under Allow in the Background.
    const REQUIRES_APPROVAL: isize = 2;

    pub(super) fn apply(open_at_login: bool, exe: &str, start_minimized: bool) {
        let Some(path) = plist_path() else { return };
        if !open_at_login {
            let _ = std::fs::remove_file(path);
            return;
        }
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(&path, super::plist(exe, start_minimized));
        // Only the user can switch it back on, so Waffle takes them to the switch.
        if status(&path) == Some(REQUIRES_APPROVAL)
            && let Some(class) = AnyClass::get(c"SMAppService")
        {
            // SAFETY: a class method taking no arguments, present wherever the class is (macOS 13+).
            let _: () = unsafe { msg_send![class, openSystemSettingsLoginItems] };
        }
    }

    pub(super) fn enabled() -> Option<bool> {
        let path = plist_path()?;
        Some(path.exists() && status(&path) != Some(REQUIRES_APPROVAL))
    }

    fn plist_path() -> Option<PathBuf> {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/LaunchAgents").join(format!("{}.plist", super::LABEL)))
    }

    // None before macOS 13, which has no Login Items switch for LaunchAgents.
    fn status(path: &Path) -> Option<isize> {
        let class = AnyClass::get(c"SMAppService")?;
        let url: Retained<NSURL> = NSURL::fileURLWithPath(&NSString::from_str(path.to_str()?));
        // SAFETY: +[SMAppService statusForLegacyURL:] takes an NSURL and returns an NSInteger.
        Some(unsafe { msg_send![class, statusForLegacyURL: &*url] })
    }
}

#[cfg(target_os = "windows")]
mod platform {
    use std::os::windows::process::CommandExt;

    use windows::{
        Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_ANY, RegGetValueW},
        core::{PCWSTR, w},
    };

    const KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
    // Task Manager › Startup's switch for each Run value.
    const APPROVED: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";

    // Keeps reg's console from flashing up.
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    fn reg() -> std::process::Command {
        let mut reg = std::process::Command::new("reg");
        reg.creation_flags(CREATE_NO_WINDOW);
        reg
    }

    // On uninstall: the Run value and Task Manager's switch for it.
    pub(super) fn forget() {
        for key in [KEY, APPROVED] {
            let _ = reg().args(["delete", key, "/v", "Waffle", "/f"]).output();
        }
    }

    pub(super) fn apply(open_at_login: bool, exe: &str, start_minimized: bool) {
        let mut reg = reg();
        if open_at_login {
            let command = if start_minimized { format!("\"{exe}\" {}", super::MINIMIZED_ARG) } else { format!("\"{exe}\"") };
            reg.args(["add", KEY, "/v", "Waffle", "/t", "REG_SZ", "/d", &command, "/f"]);
            // Turned on here after Task Manager turned it off: clear that, or the Run value stays skipped.
            let _ = self::reg().args(["delete", APPROVED, "/v", "Waffle", "/f"]).output();
        } else {
            reg.args(["delete", KEY, "/v", "Waffle", "/f"]);
        }
        let _ = reg.output();
    }

    pub(super) fn enabled() -> Option<bool> {
        if value(w!(r"Software\Microsoft\Windows\CurrentVersion\Run"))?.is_empty() {
            return Some(false);
        }
        // Task Manager writes 12 bytes; an odd first byte means switched off. No value means never touched.
        let approved = value(w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run"))?;
        Some(approved.first().is_none_or(|flag| flag & 1 == 0))
    }

    // The "Waffle" value under `key`, empty when there is none; None when the registry can't be read.
    fn value(key: PCWSTR) -> Option<Vec<u8>> {
        let mut data = [0u8; 1024];
        let mut size = data.len() as u32;
        // SAFETY: reads at most `size` bytes into `data`.
        let read = unsafe { RegGetValueW(HKEY_CURRENT_USER, key, w!("Waffle"), RRF_RT_ANY, None, Some(data.as_mut_ptr().cast()), Some(&mut size)) };
        match read.0 {
            0 => Some(data[..size as usize].to_vec()),
            // ERROR_FILE_NOT_FOUND: no such value or key.
            2 => Some(Vec::new()),
            _ => None,
        }
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
mod platform {
    pub(super) fn apply(_: bool, _: &str, _: bool) {}

    pub(super) fn enabled() -> Option<bool> {
        None
    }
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
