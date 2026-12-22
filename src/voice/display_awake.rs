// Keeps the display from sleeping while a call shows video, as Discord's client does: nobody touches the mouse
// while watching a stream. Lasts until dropped. Create and drop it on one thread: Windows keeps the request
// per thread.

#[cfg(target_os = "macos")]
pub struct DisplayAwake(u32);

#[cfg(target_os = "macos")]
#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOPMAssertionCreateWithName(kind: &objc2_core_foundation::CFString, level: u32, name: &objc2_core_foundation::CFString, id: *mut u32) -> i32;
    fn IOPMAssertionRelease(id: u32) -> i32;
}

#[cfg(target_os = "macos")]
impl DisplayAwake {
    pub fn hold() -> Option<Self> {
        use objc2_core_foundation::CFString;
        // kIOPMAssertionLevelOn.
        const ON: u32 = 255;
        let mut id = 0;
        // SAFETY: both strings and `id` live for the call.
        let status = unsafe { IOPMAssertionCreateWithName(&CFString::from_static_str("PreventUserIdleDisplaySleep"), ON, &CFString::from_static_str("Waffle call video"), &mut id) };
        (status == 0).then_some(Self(id))
    }
}

#[cfg(target_os = "macos")]
impl Drop for DisplayAwake {
    fn drop(&mut self) {
        // SAFETY: the assertion `hold` made, released once.
        unsafe { IOPMAssertionRelease(self.0) };
    }
}

#[cfg(target_os = "windows")]
pub struct DisplayAwake(());

#[cfg(target_os = "windows")]
impl DisplayAwake {
    pub fn hold() -> Option<Self> {
        use windows::Win32::System::Power::{ES_CONTINUOUS, ES_DISPLAY_REQUIRED, SetThreadExecutionState};
        // SAFETY: only sets flags for the calling thread; 0 means it failed.
        (unsafe { SetThreadExecutionState(ES_CONTINUOUS | ES_DISPLAY_REQUIRED) }.0 != 0).then_some(Self(()))
    }
}

#[cfg(target_os = "windows")]
impl Drop for DisplayAwake {
    fn drop(&mut self) {
        use windows::Win32::System::Power::{ES_CONTINUOUS, SetThreadExecutionState};
        // SAFETY: as in `hold`.
        unsafe { SetThreadExecutionState(ES_CONTINUOUS) };
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub struct DisplayAwake(());

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
impl DisplayAwake {
    pub fn hold() -> Option<Self> {
        None
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    #[test]
    fn the_display_is_held_only_while_asked() {
        let held = || String::from_utf8_lossy(&std::process::Command::new("pmset").args(["-g", "assertions"]).output().unwrap().stdout).contains(&format!("pid {}(", std::process::id()));
        let awake = DisplayAwake::hold();
        assert!(awake.is_some() && held());
        drop(awake);
        assert!(!held());
    }
}
