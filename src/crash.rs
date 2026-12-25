// Crash logs: a panic on any thread writes `crash-<unix seconds>-<pid>-<count>.log` (message, where, thread, version,
// OS, backtrace, and the raw addresses a stripped release decodes from) under the data dir's `crashes`,
// newest kept, oldest dropped past `KEEP`. Settings ›
// Advanced lists them while Developer mode is on.
// A native crash (SIGSEGV, SIGBUS, SIGABRT, SIGILL on unix) leaves a short note, no backtrace; macOS keeps its own report.
use std::{
    io::Write as _,
    path::{Path, PathBuf},
};

pub mod debug_log;

const KEEP: usize = 20;

pub fn install() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if let Some(dir) = dir() {
            let _ = write(&dir, info);
        }
        previous(info);
    }));
    #[cfg(unix)]
    signals::install();
}

pub fn dir() -> Option<PathBuf> {
    Some(crate::data_dir()?.join("crashes"))
}

/// Newest first.
pub fn logs() -> Vec<PathBuf> {
    dir().map(|dir| logs_in(&dir)).unwrap_or_default()
}

fn logs_in(dir: &Path) -> Vec<PathBuf> {
    let mut logs: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| is_log(p)).collect();
    // The names carry the time, so name order is age order.
    logs.sort_by(|a, b| b.file_name().cmp(&a.file_name()));
    logs
}

// A saved crash as Settings lists it: when, and the panic's first line.
#[derive(Clone)]
pub struct Log {
    pub path: PathBuf,
    pub unix: i64,
    pub summary: String,
}

/// Newest first, read back for display.
pub fn saved() -> Vec<Log> {
    logs().into_iter().map(|path| read(&path)).collect()
}

fn read(path: &Path) -> Log {
    let unix = path.file_stem().and_then(|n| n.to_str()).and_then(|n| n.strip_prefix("crash-")).and_then(|n| n.split('-').next()?.parse().ok()).unwrap_or(0);
    let text = std::fs::read_to_string(path).unwrap_or_default();
    // The message is the line after "… panicked at …"; a native crash's is its "native crash, signal …" line.
    let panic = text.lines().skip_while(|l| !l.contains(" panicked at ")).nth(1);
    let summary = panic.or_else(|| text.lines().find(|l| l.starts_with("native crash"))).unwrap_or("(no message)").trim().to_owned();
    Log { path: path.to_owned(), unix, summary }
}

fn is_log(path: &Path) -> bool {
    path.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("crash-") && n.ends_with(".log"))
}

fn write(dir: &Path, info: &std::panic::PanicHookInfo) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    let mut file = std::fs::File::create(dir.join(log_name(now.as_secs())))?;
    writeln!(file, "{}", report(info, now.as_secs()))?;
    for old in logs_in(dir).into_iter().skip(KEEP) {
        let _ = std::fs::remove_file(old);
    }
    Ok(())
}

// Two threads can panic in the same second.
fn log_name(unix: u64) -> String {
    static WRITTEN: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let count = WRITTEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    format!("crash-{unix:010}-{}-{count:03}.log", std::process::id())
}

fn report(info: &std::panic::PanicHookInfo, unix: u64) -> String {
    let message = info.payload().downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| info.payload().downcast_ref::<String>().cloned()).unwrap_or_else(|| "(no message)".into());
    let at = info.location().map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column())).unwrap_or_default();
    let thread = std::thread::current().name().unwrap_or("unnamed").to_owned();
    let backtrace = std::backtrace::Backtrace::force_capture();
    format!(
        "Waffle {} ({} {})\nunix time {unix}\nthread '{thread}' panicked at {at}:\n{message}\n\n{backtrace}\n{}",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
        addresses(),
    )
}

// Releases are stripped, so the backtrace above names no functions there. These lines decode against that
// release's symbol file: on macOS `atos -o waffle.dSYM -l <load address> <addresses>`.
fn addresses() -> String {
    let (mut ips, mut base) = (Vec::new(), None);
    backtrace::trace(|frame| {
        ips.push(format!("{:#x}", frame.ip() as usize));
        // The first frame is this function, so its module is Waffle's own binary.
        base = base.or(frame.module_base_address().map(|b| b as usize));
        true
    });
    let (load, build) = image(base);
    format!("load address {load:#x}{build}\naddresses {}", ips.join(" "))
}

// Where Waffle's binary was loaded, and its build UUID: the symbol file that matches carries the same one.
#[cfg(target_os = "macos")]
fn image(_: Option<usize>) -> (usize, String) {
    // SAFETY: dyld's image 0 is the executable, loaded for the life of the process.
    let header = unsafe { mach2::dyld::_dyld_get_image_header(0) };
    (header as usize, macho_uuid(header).map(|uuid| format!(" uuid {uuid}")).unwrap_or_default())
}

// GAP: no build id on Windows; the version line names the release whose .pdb matches.
#[cfg(not(target_os = "macos"))]
fn image(base: Option<usize>) -> (usize, String) {
    (base.unwrap_or_default(), String::new())
}

#[cfg(target_os = "macos")]
fn macho_uuid(header: *const mach2::loader::mach_header) -> Option<String> {
    const LC_UUID: u32 = 0x1b;
    // A 64-bit Mach-O header is 32 bytes; its load commands follow, each starting with its kind and its size.
    const HEADER_64: usize = 32;
    if header.is_null() {
        return None;
    }
    // SAFETY: a loaded 64-bit Mach-O image is followed by `ncmds` load commands, each `cmdsize` bytes long,
    // and LC_UUID's 16 bytes follow its 8-byte command header.
    unsafe {
        let mut command = header.cast::<u8>().add(HEADER_64);
        for _ in 0..(*header).ncmds {
            let (kind, size) = (command.cast::<u32>().read_unaligned(), command.add(4).cast::<u32>().read_unaligned());
            if kind == LC_UUID {
                let b = std::slice::from_raw_parts(command.add(8), 16);
                let hex = |r: std::ops::Range<usize>| b[r].iter().map(|x| format!("{x:02X}")).collect::<String>();
                return Some(format!("{}-{}-{}-{}-{}", hex(0..4), hex(4..6), hex(6..8), hex(8..10), hex(10..16)));
            }
            command = command.add(size as usize);
        }
    }
    None
}

// A signal handler may only call async-signal-safe functions: everything it prints is formatted ahead of time
// (the file's descriptor, the version line) and written with write(2); nothing allocates or locks.
#[cfg(unix)]
mod signals {
    use std::{
        ffi::CString,
        sync::atomic::{AtomicI32, Ordering},
    };

    const PENDING: &str = "native-crash.pending";
    const SIGNALS: [libc::c_int; 4] = [libc::SIGSEGV, libc::SIGBUS, libc::SIGABRT, libc::SIGILL];
    // Opened (empty) at startup so the handler needn't create a file; a launch that crashes leaves it non-empty and
    // the next launch files it as a crash log. -1 until then.
    static FD: AtomicI32 = AtomicI32::new(-1);
    static HEADER: std::sync::OnceLock<String> = std::sync::OnceLock::new();

    pub(super) fn install() {
        let Some(dir) = super::dir() else { return };
        if std::fs::create_dir_all(&dir).is_err() {
            return;
        }
        keep_last_native_crash(&dir);
        let path = dir.join(PENDING);
        let Ok(c_path) = CString::new(path.as_os_str().as_encoded_bytes()) else { return };
        // SAFETY: a valid NUL-terminated path; the result is checked.
        let fd = unsafe { libc::open(c_path.as_ptr(), libc::O_WRONLY | libc::O_CREAT | libc::O_TRUNC | libc::O_CLOEXEC, 0o644) };
        if fd < 0 {
            return;
        }
        FD.store(fd, Ordering::Relaxed);
        let _ = HEADER.set(format!("Waffle {} ({} {})\n", env!("CARGO_PKG_VERSION"), std::env::consts::OS, std::env::consts::ARCH));
        set_handlers();
    }

    fn set_handlers() {
        for signal in SIGNALS {
            // SAFETY: `action` is fully initialised; the handler is `extern "C"` and async-signal-safe.
            unsafe {
                let mut action: libc::sigaction = std::mem::zeroed();
                action.sa_sigaction = handle as extern "C" fn(libc::c_int) as usize;
                action.sa_flags = libc::SA_RESETHAND | libc::SA_NODEFER;
                libc::sigemptyset(&mut action.sa_mask);
                libc::sigaction(signal, &action, std::ptr::null_mut());
            }
        }
    }

    // The previous launch's note, if it wrote one, becomes a crash log named for when it was written.
    fn keep_last_native_crash(dir: &std::path::Path) {
        let pending = dir.join(PENDING);
        let Ok(meta) = std::fs::metadata(&pending) else { return };
        if meta.len() == 0 {
            return;
        }
        let at = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).unwrap_or_default().as_secs();
        if std::fs::rename(&pending, dir.join(super::log_name(at))).is_ok() {
            for old in super::logs_in(dir).into_iter().skip(super::KEEP) {
                let _ = std::fs::remove_file(old);
            }
        }
    }

    extern "C" fn handle(signal: libc::c_int) {
        let fd = FD.load(Ordering::Relaxed);
        if fd >= 0 {
            if let Some(header) = HEADER.get() {
                write_all(fd, header.as_bytes());
            }
            write_all(fd, b"native crash, signal ");
            write_number(fd, signal as u64);
            write_all(fd, b" (");
            write_all(fd, name(signal).as_bytes());
            write_all(fd, b")\nunix time ");
            // SAFETY: time(2) is async-signal-safe.
            write_number(fd, unsafe { libc::time(std::ptr::null_mut()) } as u64);
            write_all(fd, b"\n");
            // SAFETY: fsync and close are async-signal-safe.
            unsafe {
                libc::fsync(fd);
                libc::close(fd);
            }
        }
        // SA_RESETHAND restored the default action; raising again lets it dump core or hand macOS its report.
        // SAFETY: raise(3) is async-signal-safe on the platforms this builds for.
        unsafe { libc::raise(signal) };
    }

    #[cfg(test)]
    pub(super) fn crash_in_child(path: &std::path::Path) -> libc::c_int {
        use std::os::fd::IntoRawFd as _;
        // SAFETY: the child only stores, installs handlers and raises; the parent waits for it.
        unsafe {
            let pid = libc::fork();
            if pid == 0 {
                FD.store(std::fs::File::create(path).unwrap().into_raw_fd(), Ordering::Relaxed);
                let _ = HEADER.set("Waffle test\n".into());
                set_handlers();
                libc::raise(libc::SIGABRT);
                libc::_exit(0);
            }
            let mut status = 0;
            libc::waitpid(pid, &mut status, 0);
            status
        }
    }

    fn name(signal: libc::c_int) -> &'static str {
        match signal {
            libc::SIGSEGV => "SIGSEGV",
            libc::SIGBUS => "SIGBUS",
            libc::SIGABRT => "SIGABRT",
            libc::SIGILL => "SIGILL",
            _ => "unknown",
        }
    }

    fn write_all(fd: libc::c_int, mut bytes: &[u8]) {
        while !bytes.is_empty() {
            // SAFETY: a valid buffer and length.
            let n = unsafe { libc::write(fd, bytes.as_ptr().cast(), bytes.len()) };
            if n <= 0 {
                return;
            }
            bytes = &bytes[n as usize..];
        }
    }

    // Decimal digits into a stack buffer: no allocation.
    fn write_number(fd: libc::c_int, mut n: u64) {
        let mut digits = [0u8; 20];
        let mut at = digits.len();
        loop {
            at -= 1;
            digits[at] = b'0' + (n % 10) as u8;
            n /= 10;
            if n == 0 {
                break;
            }
        }
        write_all(fd, &digits[at..]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn a_native_signal_leaves_a_note_and_the_process_still_dies_of_it() {
        let path = std::env::temp_dir().join(format!("waffle-signal-test-{}.log", std::process::id()));
        let status = signals::crash_in_child(&path);
        let note = std::fs::read_to_string(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        assert!(libc::WIFSIGNALED(status) && libc::WTERMSIG(status) == libc::SIGABRT, "status {status}");
        assert!(note.starts_with("Waffle test\nnative crash, signal 6 (SIGABRT)\nunix time "), "{note}");
    }

    #[test]
    fn a_panic_writes_a_log_and_old_ones_are_listed_newest_first() {
        let dir = std::env::temp_dir().join(format!("waffle-crash-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("crash-0000000001.log"), "old").unwrap();
        std::fs::write(dir.join("notes.txt"), "not a log").unwrap();
        let hook = std::panic::take_hook();
        let (target, me) = (dir.clone(), std::thread::current().id());
        // The hook is process-wide: other tests' panics (caught on their threads) must not land here.
        std::panic::set_hook(Box::new(move |info| {
            if std::thread::current().id() == me {
                _ = write(&target, info);
            }
        }));
        let _ = std::panic::catch_unwind(|| panic!("boom"));
        std::panic::set_hook(hook);
        let mut names: Vec<String> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| is_log(Path::new(n))).collect();
        names.sort();
        assert_eq!(names.len(), 2, "{names:?}");
        let newest = std::fs::read_to_string(dir.join(names.last().unwrap())).unwrap();
        assert!(newest.contains("panicked at") && newest.contains("boom"), "{newest}");
        let log = read(&dir.join(names.last().unwrap()));
        assert!(log.summary == "boom" && log.unix > 1, "{}", log.unix);
        assert_ne!(log_name(7), log_name(7));
        // The raw addresses a stripped release's log is decoded from: this function's own code lies past the
        // binary's load address, so `atos -l` can map it.
        let load = newest.lines().find_map(|l| l.strip_prefix("load address 0x")).and_then(|l| usize::from_str_radix(l.split(' ').next()?, 16).ok()).unwrap();
        let frames: Vec<usize> = newest.lines().find_map(|l| l.strip_prefix("addresses ")).unwrap().split(' ').filter_map(|a| usize::from_str_radix(a.trim_start_matches("0x"), 16).ok()).collect();
        assert!(load > 0 && frames.iter().any(|&ip| ip > load && ip - load < 512 << 20), "{newest}");
        #[cfg(target_os = "macos")]
        assert!(newest.lines().any(|l| l.starts_with("load address") && l.contains(" uuid ") && l.len() > 40), "{newest}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
