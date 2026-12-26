use std::{
    fs::File,
    io::{self, Read, Write},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::Ordering,
};

use windows::{
    Win32::{
        System::{
            Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, IPersistFile},
            Registry::{HKEY, HKEY_CLASSES_ROOT, HKEY_CURRENT_USER, KEY_WRITE, REG_DWORD, REG_OPTION_NON_VOLATILE, REG_SZ, RRF_RT_REG_SZ, RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegGetValueW, RegSetValueExW},
        },
        UI::Shell::{FOLDERID_Desktop, FOLDERID_Programs, FOLDERID_RoamingAppData, FOLDERID_UserProgramFiles, IShellLinkW, KNOWN_FOLDER_FLAG, SHGetKnownFolderPath, ShellLink},
        UI::WindowsAndMessaging::{MB_ICONINFORMATION, MB_OK, MessageBoxW},
    },
    core::{GUID, HSTRING, Interface, PCWSTR, w},
};

use super::Progress;

// The key Inno Setup registered Waffle under, so installing over an old install replaces its Apps entry
// instead of adding a second one.
const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{62BFCB0C-BB1C-47AE-A8E4-C16EEE4043D0}_is1";
// Who opens discord:// links for this account.
const LINKS_KEY: &str = r"Software\Classes\discord";
const COPY_CHUNK: usize = 1 << 20;
// Keeps cmd's window from flashing up during uninstall.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const STILL_RUNNING: &str = "Waffle is still running. Quit it from its icon near the clock, then try again.";

// Copies this exe to %LOCALAPPDATA%\Programs\Waffle\Waffle.exe, adds the Start menu entry and the Apps
// entry, and returns the installed exe. The message on failure is shown to the user as is.
pub fn install(progress: &Progress) -> Result<PathBuf, String> {
    let source = std::env::current_exe().map_err(|e| e.to_string())?;
    let dir = install_dir().ok_or("Windows didn't say where apps for your account go.")?;
    let target = dir.join("Waffle.exe");
    let need = std::fs::metadata(&source).map(|m| m.len()).unwrap_or_default();
    let explain = |e: io::Error| match e.kind() {
        io::ErrorKind::StorageFull => format!("There isn't enough space on this drive. Free up {}\u{a0}MB, then try again.", need.div_ceil(1_000_000)),
        io::ErrorKind::PermissionDenied => format!("Windows wouldn't let Setup write to {}. Close anything using it, then try again.", dir.display()),
        _ => e.to_string(),
    };
    std::fs::create_dir_all(&dir).map_err(explain)?;
    // Left running, the old version would take the launch below for a second start and stay the one in use.
    if !crate::tray::quit_running(&target) {
        return Err(STILL_RUNNING.into());
    }
    // The updater clears the `.old` copy on Waffle's next start.
    let aside = dir.join("Waffle.exe.old");
    let replaces = target.exists();
    if replaces {
        let _ = std::fs::remove_file(&aside);
        std::fs::rename(&target, &aside).map_err(explain)?;
    }
    if let Err(e) = copy(&source, &target, progress) {
        let _ = std::fs::remove_file(&target);
        if replaces {
            let _ = std::fs::rename(&aside, &target);
        }
        return Err(explain(e));
    }
    // What Inno Setup left behind; its uninstaller would no longer match this install.
    for leftover in ["unins000.exe", "unins000.dat"] {
        let _ = std::fs::remove_file(dir.join(leftover));
    }
    let start_menu = known_folder(&FOLDERID_Programs).ok_or("Windows didn't say where the Start menu is.")?;
    // SAFETY: COM on this thread only, for the shortcut below.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        shortcut(&start_menu.join("Waffle.lnk"), &target).map_err(|e| e.message())?;
    }
    register(&target, &dir, need);
    Ok(target)
}

pub fn launch(exe: &Path) {
    if let Err(e) = Command::new(exe).current_dir(exe.parent().unwrap_or(exe)).spawn() {
        eprintln!("[setup] couldn't open {}: {e}", exe.display());
    }
}

// Windows' Apps list runs this (UninstallString). It removes the shortcuts and registry entries, then the
// install folder once this process has exited. Your data in %APPDATA% stays, as it did with Inno Setup.
pub fn uninstall() {
    let Some(dir) = std::env::current_exe().ok().and_then(|exe| Some(exe.parent()?.to_path_buf())) else { return };
    // Only the folder Setup installs into is ever deleted, never wherever a stray copy ran from.
    let Some(installed) = install_dir() else { return };
    if !same_path(&dir, &installed) {
        return;
    }
    // While it runs its folder can't be deleted.
    if !crate::tray::quit_running(&installed.join("Waffle.exe")) {
        // SAFETY: a message box with static text and no owner.
        unsafe { MessageBoxW(None, &HSTRING::from(STILL_RUNNING), w!("Uninstall Waffle"), MB_OK | MB_ICONINFORMATION) };
        return;
    }
    let pinned = known_folder(&FOLDERID_RoamingAppData).map(|data| data.join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar"));
    for folder in [known_folder(&FOLDERID_Programs), known_folder(&FOLDERID_Desktop), pinned].into_iter().flatten() {
        let _ = std::fs::remove_file(folder.join("Waffle.lnk"));
    }
    // SAFETY: plain registry calls on our own keys.
    unsafe {
        let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(UNINSTALL_KEY));
        // The name and icon its notifications showed under.
        let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(format!(r"Software\Classes\AppUserModelId\{}", crate::notify::APP_ID)));
    }
    crate::autostart::forget();
    if link_command().is_some_and(|command| command == opens_links(&installed.join("Waffle.exe"))) {
        // SAFETY: a plain registry call on a key that names only this exe.
        unsafe {
            let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(LINKS_KEY));
        }
    }
    // The running exe can't delete its own folder: cmd waits a moment for this process to exit, then does.
    let removal = format!("/c ping -n 3 127.0.0.1 >nul & rmdir /s /q \"{}\"", dir.display());
    let _ = Command::new("cmd").raw_arg(removal).creation_flags(CREATE_NO_WINDOW).spawn();
}

// %LOCALAPPDATA%\Programs\Waffle: per user, so no admin prompt, and the updater can replace Waffle.exe in place.
fn install_dir() -> Option<PathBuf> {
    known_folder(&FOLDERID_UserProgramFiles).map(|programs| programs.join("Waffle"))
}

fn copy(from: &Path, to: &Path, progress: &Progress) -> io::Result<()> {
    let mut source = File::open(from)?;
    progress.total.store(source.metadata()?.len(), Ordering::Relaxed);
    let mut target = File::create(to)?;
    let mut buffer = vec![0; COPY_CHUNK];
    let mut done = 0;
    loop {
        let read = source.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        target.write_all(&buffer[..read])?;
        done += read as u64;
        progress.done.store(done, Ordering::Relaxed);
    }
    target.sync_all()
}

unsafe fn shortcut(link: &Path, target: &Path) -> windows::core::Result<()> {
    // SAFETY: the caller initialised COM on this thread.
    unsafe {
        let shell: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        shell.SetPath(&HSTRING::from(target.to_string_lossy().as_ref()))?;
        if let Some(dir) = target.parent() {
            shell.SetWorkingDirectory(&HSTRING::from(dir.to_string_lossy().as_ref()))?;
        }
        let file: IPersistFile = shell.cast()?;
        file.Save(&HSTRING::from(link.to_string_lossy().as_ref()), true)
    }
}

// The Apps list entry. GAP: DisplayVersion is the version installed here; a self-update doesn't rewrite it.
fn register(exe: &Path, dir: &Path, bytes: u64) {
    let exe = exe.to_string_lossy();
    let text = [
        ("DisplayName", "Waffle".to_string()),
        ("DisplayVersion", env!("CARGO_PKG_VERSION").to_string()),
        ("Publisher", "frstycodes".to_string()),
        ("DisplayIcon", format!("{exe},0")),
        ("InstallLocation", dir.to_string_lossy().into_owned()),
        ("UninstallString", format!("\"{exe}\" --uninstall")),
        ("QuietUninstallString", format!("\"{exe}\" --uninstall")),
    ];
    let numbers = [("NoModify", 1), ("NoRepair", 1), ("EstimatedSize", (bytes / 1024) as u32)];
    // SAFETY: plain registry calls on a key this function opens and closes.
    unsafe {
        let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(UNINSTALL_KEY));
        let mut key = HKEY::default();
        if RegCreateKeyExW(HKEY_CURRENT_USER, &HSTRING::from(UNINSTALL_KEY), None, PCWSTR::null(), REG_OPTION_NON_VOLATILE, KEY_WRITE, None, &mut key, None).is_err() {
            return;
        }
        for (name, value) in text {
            let wide: Vec<u8> = value.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
            let _ = RegSetValueExW(key, &HSTRING::from(name), None, REG_SZ, Some(&wide));
        }
        for (name, value) in numbers {
            let _ = RegSetValueExW(key, &HSTRING::from(name), None, REG_DWORD, Some(&value.to_le_bytes()));
        }
        let _ = RegCloseKey(key);
    }
}

/// The installed Waffle opens discord:// links unless another app already does, Discord's own above all.
pub fn claim_links() {
    let Some((exe, dir)) = std::env::current_exe().ok().zip(install_dir()) else { return };
    if !exe.parent().is_some_and(|parent| same_path(parent, &dir)) || link_command().is_some() {
        return;
    }
    set_text(LINKS_KEY, &[("", "URL:Discord Protocol"), ("URL Protocol", "")]);
    set_text(&format!(r"{LINKS_KEY}\shell\open\command"), &[("", &opens_links(&exe))]);
}

fn opens_links(exe: &Path) -> String {
    format!("\"{}\" {} -- \"%1\"", exe.display(), crate::startup::deep_links::URL_ARG)
}

// What opens discord:// now, for this account or the whole computer.
fn link_command() -> Option<String> {
    let mut text = [0u16; 1024];
    let mut size = std::mem::size_of_val(&text) as u32;
    // SAFETY: reads at most `size` bytes into `text`.
    let read = unsafe { RegGetValueW(HKEY_CLASSES_ROOT, w!(r"discord\shell\open\command"), PCWSTR::null(), RRF_RT_REG_SZ, None, Some(text.as_mut_ptr().cast()), Some(&mut size)) };
    let end = text.iter().position(|&c| c == 0).unwrap_or(text.len());
    (read.is_ok() && end > 0).then(|| String::from_utf16_lossy(&text[..end]))
}

// Text values of a key under HKCU, the empty name being the key's own.
fn set_text(path: &str, values: &[(&str, &str)]) {
    // SAFETY: plain registry calls on a key this function opens and closes.
    unsafe {
        let mut key = HKEY::default();
        if RegCreateKeyExW(HKEY_CURRENT_USER, &HSTRING::from(path), None, PCWSTR::null(), REG_OPTION_NON_VOLATILE, KEY_WRITE, None, &mut key, None).is_err() {
            return;
        }
        for (name, value) in values {
            let wide: Vec<u8> = value.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
            let _ = RegSetValueExW(key, &HSTRING::from(*name), None, REG_SZ, Some(&wide));
        }
        let _ = RegCloseKey(key);
    }
}

fn known_folder(id: &GUID) -> Option<PathBuf> {
    // SAFETY: the returned string is freed with CoTaskMemFree, as SHGetKnownFolderPath requires.
    unsafe {
        let path = SHGetKnownFolderPath(id, KNOWN_FOLDER_FLAG(0), None).ok()?;
        let text = path.to_string().ok();
        CoTaskMemFree(Some(path.0 as *const std::ffi::c_void));
        text.map(PathBuf::from)
    }
}

fn same_path(a: &Path, b: &Path) -> bool {
    let normal = |p: &Path| p.to_string_lossy().trim_end_matches('\\').to_lowercase();
    normal(a) == normal(b)
}
