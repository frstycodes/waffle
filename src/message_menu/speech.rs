// Discord's Speak Message through the system voice, one message at a time, and Stop Speaking Message.
use std::{
    process::{Child, Command, Stdio},
    sync::Mutex,
};

// The voice's process and the message it's reading.
static SPEAKING: Mutex<Option<(Child, String)>> = Mutex::new(None);

#[cfg(any(target_os = "macos", target_os = "windows"))]
pub(crate) fn available() -> bool {
    true
}

// The voice most Linux desktops carry, when one is installed.
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub(crate) fn available() -> bool {
    voice_program().is_some()
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn voice_program() -> Option<&'static std::path::PathBuf> {
    static FOUND: std::sync::LazyLock<Option<std::path::PathBuf>> = std::sync::LazyLock::new(|| {
        let folders: Vec<_> = std::env::split_paths(&std::env::var_os("PATH")?).collect();
        ["espeak-ng", "espeak"].iter().find_map(|name| folders.iter().map(|dir| dir.join(name)).find(|path| path.is_file()))
    });
    FOUND.as_ref()
}

// `rate` is Discord's text-to-speech rate, 1 normal.
pub(crate) fn speak(text: &str, rate: f32) {
    speak_message("", text, rate);
}

pub(super) fn speak_message(id: &str, text: &str, rate: f32) {
    stop();
    let Ok(mut child) = voice(text, rate) else { return };
    // Through stdin, so text starting with "-" can't be read as `say` options; off the UI thread, as a pipe can block.
    if let Some(mut stdin) = child.stdin.take() {
        let text = text.to_owned();
        std::thread::spawn(move || {
            let _ = std::io::Write::write_all(&mut stdin, text.as_bytes());
        });
    }
    if let Ok(mut speaking) = SPEAKING.lock() {
        *speaking = Some((child, id.to_owned()));
    }
}

pub(super) fn stop() {
    if let Some((mut child, _)) = SPEAKING.lock().ok().and_then(|mut speaking| speaking.take()) {
        let _ = child.kill();
        let _ = child.wait();
    }
}

// Whether `id` is being read now. A voice that has finished is let go.
pub(super) fn speaking(id: &str) -> bool {
    let Ok(mut speaking) = SPEAKING.lock() else { return false };
    let running = speaking.as_mut().is_some_and(|(child, _)| matches!(child.try_wait(), Ok(None)));
    if !running {
        *speaking = None;
    }
    speaking.as_ref().is_some_and(|(_, reading)| reading == id)
}

// Not verified: run on Linux.
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn voice(_: &str, rate: f32) -> std::io::Result<Child> {
    let program = voice_program().ok_or(std::io::ErrorKind::NotFound)?;
    // Both read 175 words a minute as normal, and nothing slower than 80.
    let wpm = ((175. * rate).round() as u32).max(80);
    Command::new(program).args(["--stdin", "-s", &wpm.to_string()]).stdin(Stdio::piped()).spawn()
}

#[cfg(target_os = "macos")]
fn voice(_: &str, rate: f32) -> std::io::Result<Child> {
    // `say` reads 175 words a minute as normal. It takes 0 as its default speed, so the slowest end of
    // Discord's range speaks at 1, its slowest.
    let wpm = ((175. * rate).round() as u32).max(1);
    Command::new("say").arg("-r").arg(wpm.to_string()).stdin(Stdio::piped()).spawn()
}

// Not verified: run on Windows.
#[cfg(target_os = "windows")]
fn voice(text: &str, rate: f32) -> std::io::Result<Child> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    // The voice's own scale runs -10 to 10, 0 normal. The text goes through the environment, never parsed as script.
    let rate = ((rate - 1.) * 10.).round().clamp(-10., 10.) as i32;
    let script = format!("Add-Type -AssemblyName System.Speech; $s = New-Object System.Speech.Synthesis.SpeechSynthesizer; $s.Rate = {rate}; $s.Speak($env:WAFFLE_TTS)");
    Command::new("powershell").args(["-NoProfile", "-NonInteractive", "-Command", &script]).env("WAFFLE_TTS", text).stdin(Stdio::null()).creation_flags(CREATE_NO_WINDOW).spawn()
}
