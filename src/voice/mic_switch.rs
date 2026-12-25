// Whether the microphone itself is muted, by its own switch or the system's sound settings: it then sends silence
// whatever Waffle's mute says.

// `id` as `input_devices` gives it, None for the system's default. A microphone that doesn't say counts as on. Asks
// the audio system, so call it off the UI thread.
pub fn switched_off(id: Option<&str>) -> bool {
    platform::muted(id.map(native_id)).unwrap_or(false)
}

// cpal writes a device as "host:id".
fn native_id(id: &str) -> &str {
    id.split_once(':').map_or(id, |(_, native)| native)
}

#[cfg(target_os = "macos")]
mod platform {
    use std::{ffi::c_void, ptr};

    use objc2::rc::Retained;
    use objc2_foundation::NSString;

    const SYSTEM: u32 = 1;
    const DEFAULT_INPUT: u32 = u32::from_be_bytes(*b"dIn ");
    const DEVICE_OF_UID: u32 = u32::from_be_bytes(*b"uidd");
    const MUTE: u32 = u32::from_be_bytes(*b"mute");
    const GLOBAL: u32 = u32::from_be_bytes(*b"glob");
    const INPUT: u32 = u32::from_be_bytes(*b"inpt");

    #[repr(C)]
    struct Address {
        selector: u32,
        scope: u32,
        element: u32,
    }

    #[link(name = "CoreAudio", kind = "framework")]
    unsafe extern "C" {
        fn AudioObjectGetPropertyData(object: u32, address: *const Address, qualifier_size: u32, qualifier: *const c_void, size: *mut u32, data: *mut c_void) -> i32;
    }

    // One UInt32 property, asked with a CFString when it takes one.
    fn read(object: u32, selector: u32, scope: u32, with: Option<&NSString>) -> Option<u32> {
        let address = Address { selector, scope, element: 0 };
        let (mut value, mut size) = (0_u32, size_of::<u32>() as u32);
        let string: Option<*const NSString> = with.map(ptr::from_ref);
        let (qualifier, qualifier_size) = string.as_ref().map_or((ptr::null(), 0), |s| (ptr::from_ref(s).cast(), size_of::<*const NSString>() as u32));
        // SAFETY: each pointer is to a live value of the size given with it, and NSString is CFString bridged.
        let status = unsafe { AudioObjectGetPropertyData(object, &address, qualifier_size, qualifier, &mut size, (&raw mut value).cast()) };
        (status == 0).then_some(value)
    }

    pub fn muted(uid: Option<&str>) -> Option<bool> {
        let uid: Option<Retained<NSString>> = uid.map(NSString::from_str);
        let device = match &uid {
            Some(uid) => read(SYSTEM, DEVICE_OF_UID, GLOBAL, Some(uid)),
            None => read(SYSTEM, DEFAULT_INPUT, GLOBAL, None),
        };
        Some(read(device.filter(|&d| d != 0)?, MUTE, INPUT, None)? != 0)
    }
}

// Not verified: written against the Win32 docs, not run on Windows.
#[cfg(target_os = "windows")]
mod platform {
    use windows::{
        Win32::{
            Media::Audio::{Endpoints::IAudioEndpointVolume, IMMDeviceEnumerator, MMDeviceEnumerator, eCapture, eConsole},
            System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx},
        },
        core::HSTRING,
    };

    pub fn muted(id: Option<&str>) -> Option<bool> {
        // SAFETY: plain COM calls on this thread; the interfaces are released as they drop.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
            let device = match id {
                Some(id) => all.GetDevice(&HSTRING::from(id)).ok()?,
                None => all.GetDefaultAudioEndpoint(eCapture, eConsole).ok()?,
            };
            let volume: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None).ok()?;
            Some(volume.GetMute().ok()?.as_bool())
        }
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
mod platform {
    pub fn muted(_: Option<&str>) -> Option<bool> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_device_keeps_the_colons_in_its_own_id() {
        assert_eq!(native_id("coreaudio:AppleUSB:Mic:1"), "AppleUSB:Mic:1");
        assert_eq!(native_id("BuiltIn"), "BuiltIn");
    }

    #[test]
    fn a_microphone_that_is_gone_is_not_called_muted() {
        assert!(!switched_off(Some("coreaudio:no such device")));
    }
}
