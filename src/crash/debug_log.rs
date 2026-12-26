// Debug Logging: while it's on, everything Waffle prints to standard error (gateway, voice, updates) goes to
// `logs/waffle.log` in the data folder instead. The run before is kept beside it as `waffle.old.log`.
use std::{
    fs::{File, OpenOptions},
    path::{Path, PathBuf},
    sync::Mutex,
};

const NAME: &str = "waffle.log";
const OLD: &str = "waffle.old.log";

// The open log and where standard error went before it.
static LOG: Mutex<Option<(File, isize)>> = Mutex::new(None);

pub fn dir() -> Option<PathBuf> {
    Some(crate::data_dir()?.join("logs"))
}

pub fn set(on: bool) {
    let Ok(mut log) = LOG.lock() else { return };
    match (on, log.is_some()) {
        (true, false) => {
            let Some(file) = dir().and_then(|dir| start(&dir).ok()) else { return };
            *log = redirect(&file).map(|before| (file, before));
            eprintln!("Waffle {} ({} {})", env!("CARGO_PKG_VERSION"), std::env::consts::OS, std::env::consts::ARCH);
        }
        (false, true) => {
            if let Some((_, before)) = log.take() {
                restore(before);
            }
        }
        _ => {}
    }
}

fn start(dir: &Path) -> std::io::Result<File> {
    std::fs::create_dir_all(dir)?;
    let path = dir.join(NAME);
    if path.exists() {
        std::fs::rename(&path, dir.join(OLD))?;
    }
    OpenOptions::new().create(true).append(true).open(path)
}

#[cfg(target_os = "macos")]
fn redirect(file: &File) -> Option<isize> {
    use std::os::fd::AsRawFd as _;
    // SAFETY: plain descriptor calls; the copy of standard error is put back, then closed, by `restore`.
    unsafe {
        let before = libc::dup(libc::STDERR_FILENO);
        (before >= 0 && libc::dup2(file.as_raw_fd(), libc::STDERR_FILENO) >= 0).then_some(before as isize)
    }
}

#[cfg(target_os = "macos")]
fn restore(before: isize) {
    // SAFETY: `before` came from `redirect` and is closed once.
    unsafe {
        libc::dup2(before as libc::c_int, libc::STDERR_FILENO);
        libc::close(before as libc::c_int);
    }
}

// Not verified on Windows. Rust asks for the handle at every write, so setting it is enough.
#[cfg(windows)]
mod handle {
    pub const STD_ERROR: u32 = -12i32 as u32;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        pub fn GetStdHandle(which: u32) -> isize;
        pub fn SetStdHandle(which: u32, handle: isize) -> i32;
    }
}

#[cfg(windows)]
fn redirect(file: &File) -> Option<isize> {
    use std::os::windows::io::AsRawHandle as _;
    // SAFETY: the file stays open in `LOG` for as long as it is standard error.
    unsafe {
        let before = handle::GetStdHandle(handle::STD_ERROR);
        (handle::SetStdHandle(handle::STD_ERROR, file.as_raw_handle() as isize) != 0).then_some(before)
    }
}

#[cfg(windows)]
fn restore(before: isize) {
    // SAFETY: the handle standard error had before.
    unsafe {
        handle::SetStdHandle(handle::STD_ERROR, before);
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
fn redirect(_: &File) -> Option<isize> {
    None
}

#[cfg(not(any(windows, target_os = "macos")))]
fn restore(_: isize) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_log_keeps_the_last_one_beside_it() {
        let dir = std::env::temp_dir().join(format!("waffle-debug-log-{}", std::process::id()));
        for _ in 0..2 {
            std::io::Write::write_all(&mut start(&dir).unwrap(), b"line\n").unwrap();
        }
        assert_eq!(std::fs::read_to_string(dir.join(NAME)).unwrap(), "line\n");
        assert_eq!(std::fs::read_to_string(dir.join(OLD)).unwrap(), "line\n");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
