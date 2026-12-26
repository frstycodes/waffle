// The time format: the account's choice (Auto, 12-hour or 24-hour), and what Auto follows on this computer.
use super::*;

const H12: u8 = 1;
const H23: u8 = 2;

impl Waffle {
    // Every formatted time reads the choice through chat::time_format.
    pub(crate) fn sync_clock(&self) {
        crate::chat::set_clock_24(is_24h(self.account_settings.hour_cycle, self.prefs.clock_24h || system_is_24h()));
    }

    pub(super) fn set_hour_cycle(&mut self, cycle: u8, cx: &mut Context<Self>) {
        let before = self.account_settings.clone();
        self.account_settings.hour_cycle = cycle;
        // The switch from before the setting was synced: a choice replaces it.
        self.prefs.clock_24h = false;
        self.prefs.save();
        self.sync_clock();
        self.save_settings_proto(before, proto::hour_cycle(cycle), cx);
    }
}

fn is_24h(cycle: u8, auto: bool) -> bool {
    match cycle {
        H12 => false,
        H23 => true,
        _ => auto,
    }
}

// Read once: a change in System Settings shows after a restart.
fn system_is_24h() -> bool {
    static SYSTEM: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *SYSTEM.get_or_init(read_system)
}

// The user's own hour pattern: "h a" on a 12-hour clock, "HH" on a 24-hour one.
#[cfg(target_os = "macos")]
fn read_system() -> bool {
    use objc2::{
        msg_send,
        runtime::{AnyClass, AnyObject},
    };
    use objc2_foundation::NSString;
    let (Some(formatter), Some(locale)) = (AnyClass::get(c"NSDateFormatter"), AnyClass::get(c"NSLocale")) else { return false };
    // SAFETY: class methods with these exact signatures; `j` asks for the locale's preferred hour format.
    let pattern: Option<objc2::rc::Retained<NSString>> = unsafe {
        let current: *mut AnyObject = msg_send![locale, currentLocale];
        msg_send![formatter, dateFormatFromTemplate: &*NSString::from_str("j"), options: 0usize, locale: current]
    };
    pattern.is_some_and(|p| pattern_is_24h(&p.to_string()))
}

#[cfg(target_os = "windows")]
fn read_system() -> bool {
    use windows::{
        Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW},
        core::w,
    };
    let mut data = [0u16; 80];
    let mut size = std::mem::size_of_val(&data) as u32;
    // SAFETY: reads at most `size` bytes into `data`.
    let read = unsafe { RegGetValueW(HKEY_CURRENT_USER, w!(r"Control Panel\International"), w!("sShortTime"), RRF_RT_REG_SZ, None, Some(data.as_mut_ptr().cast()), Some(&mut size)) };
    read.is_ok() && pattern_is_24h(&String::from_utf16_lossy(&data))
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn read_system() -> bool {
    let locale = ["LC_ALL", "LC_TIME", "LANG"].into_iter().find_map(|name| std::env::var(name).ok().filter(|v| !v.is_empty())).unwrap_or_default();
    !locale.is_empty() && !["en_US", "en_CA", "en_AU", "en_IN", "C", "POSIX"].iter().any(|l| locale.starts_with(l))
}

#[cfg(any(target_os = "macos", target_os = "windows", test))]
fn pattern_is_24h(pattern: &str) -> bool {
    pattern.contains(['H', 'k'])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_follows_the_computer_and_a_choice_wins() {
        assert!(is_24h(0, true) && !is_24h(0, false));
        assert!(!is_24h(H12, true) && is_24h(H23, false));
        assert!(pattern_is_24h("HH") && pattern_is_24h("H:mm") && !pattern_is_24h("h\u{202f}a"));
    }
}
