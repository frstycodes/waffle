// settings.json on disk: written whole (a temp file, then a rename) a moment after the last change, and read
// so that one value this build doesn't know costs that value and not the rest. A file that can't be read in
// full is copied aside before anything is written over it.
use std::{
    fs, io,
    io::Write as _,
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};

use serde_json::{Map, Value};

use super::Prefs;

// A drag on a slider changes a setting many times a second; the file is written once it pauses.
const SAVE_AFTER: Duration = Duration::from_millis(300);
// Unreadable files kept aside; older ones go.
const KEPT_ASIDE: usize = 5;
const ASIDE: &str = "settings-unreadable-";

static PENDING: Mutex<Option<Prefs>> = Mutex::new(None);
static CHANGES: AtomicU64 = AtomicU64::new(0);
// Held for a whole write, so a flush at quit waits for one already going.
static WRITING: Mutex<()> = Mutex::new(());
static SET_ASIDE: AtomicBool = AtomicBool::new(false);

pub(super) fn save(prefs: &Prefs) {
    // Demo scenes change settings to show them; the real file stays as it is.
    if cfg!(test) || (cfg!(debug_assertions) && std::env::var_os("WAFFLE_DEMO").is_some()) {
        return;
    }
    CHANGES.fetch_add(1, Ordering::Relaxed);
    let Ok(mut pending) = PENDING.lock() else { return };
    if pending.replace(prefs.clone()).is_some() {
        return;
    }
    let writer = std::thread::Builder::new().name("settings-save".into()).spawn(|| {
        loop {
            let seen = CHANGES.load(Ordering::Relaxed);
            std::thread::sleep(SAVE_AFTER);
            if CHANGES.load(Ordering::Relaxed) == seen {
                return flush();
            }
        }
    });
    drop(pending);
    if writer.is_err() {
        flush();
    }
}

// Writes what is waiting now: at quit and restart, before the process goes.
pub(crate) fn flush() {
    let Ok(_writing) = WRITING.lock() else { return };
    let Some(prefs) = PENDING.lock().ok().and_then(|mut p| p.take()) else { return };
    let Some(path) = file() else { return };
    let written = serde_json::to_string_pretty(&prefs).map_err(io::Error::other).and_then(|text| write_whole(&path, text.as_bytes()));
    if let Err(e) = written {
        eprintln!("[settings] couldn't save: {e}");
    }
}

// Whether a file was set aside while loading, once.
pub(super) fn take_set_aside() -> bool {
    SET_ASIDE.swap(false, Ordering::Relaxed)
}

pub(super) fn load() -> (Prefs, String) {
    let _writing = WRITING.lock();
    if let Some(waiting) = PENDING.lock().ok().and_then(|p| p.clone()) {
        let text = serde_json::to_string(&waiting).unwrap_or_default();
        return (waiting, text);
    }
    let Some(path) = file() else { return Default::default() };
    load_from(&path)
}

fn file() -> Option<PathBuf> {
    Some(crate::data_dir()?.join("settings.json"))
}

fn load_from(path: &Path) -> (Prefs, String) {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Default::default(),
        Err(e) => {
            set_aside(path, &e.to_string());
            return Default::default();
        }
    };
    let text = String::from_utf8_lossy(&bytes).into_owned();
    let (prefs, trouble) = read(&text);
    if let Some(trouble) = trouble {
        set_aside(path, &trouble);
    }
    (prefs, text)
}

// The settings in `text`, and what was wrong with it if anything had to be left out.
fn read(text: &str) -> (Prefs, Option<String>) {
    let error = match serde_json::from_str(text) {
        Ok(prefs) => return (prefs, None),
        Err(e) => e.to_string(),
    };
    let Ok(Value::Object(fields)) = serde_json::from_str(text) else { return (Prefs::default(), Some(error)) };
    let kept: Map<String, Value> = fields.into_iter().filter_map(|(key, value)| Some((key.clone(), readable(&key, value)?))).collect();
    let prefs = serde_json::from_value(Value::Object(kept));
    (prefs.unwrap_or_default(), Some(error))
}

fn readable(key: &str, value: Value) -> Option<Value> {
    let fits = |value: &Value| {
        let one: Map<String, Value> = [(key.to_owned(), value.clone())].into_iter().collect();
        serde_json::from_value::<Prefs>(Value::Object(one)).is_ok()
    };
    if fits(&value) {
        return Some(value);
    }
    // One bad entry in a list or a group of settings leaves the others.
    let kept = match value {
        Value::Array(items) => Value::Array(items.into_iter().filter(|item| fits(&Value::Array(vec![item.clone()]))).collect()),
        Value::Object(entries) => Value::Object(entries.into_iter().filter(|(k, v)| fits(&Value::Object([(k.clone(), v.clone())].into_iter().collect()))).collect()),
        _ => return None,
    };
    fits(&kept).then_some(kept)
}

fn set_aside(path: &Path, why: &str) {
    let Some(dir) = path.parent() else { return };
    let mut kept: Vec<PathBuf> = fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with(ASIDE))).collect();
    kept.sort();
    let at = chrono::Utc::now().timestamp_millis();
    let to = dir.join(format!("{ASIDE}{at}.json"));
    eprintln!("[settings] settings.json could not be read in full ({why}); the original is kept as {}", to.display());
    // A file that can't be read can often still be moved out of the way.
    if fs::copy(path, &to).is_err() && fs::rename(path, &to).is_err() {
        return;
    }
    SET_ASIDE.store(true, Ordering::Relaxed);
    let excess = (kept.len() + 1).saturating_sub(KEPT_ASIDE);
    for old in kept.into_iter().take(excess) {
        let _ = fs::remove_file(old);
    }
}

// The new file is complete on disk before it takes the old one's name, so a crash leaves one or the other.
fn write_whole(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let dir = path.parent().ok_or(io::ErrorKind::NotFound)?;
    fs::create_dir_all(dir)?;
    let temp = path.with_extension("json.tmp");
    let written = fs::File::create(&temp).and_then(|mut file| {
        file.write_all(bytes)?;
        file.sync_all()
    });
    let moved = written.and_then(|()| fs::rename(&temp, path));
    if moved.is_err() {
        let _ = fs::remove_file(&temp);
    }
    moved
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("waffle-prefs-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir.join("settings.json")
    }

    fn asides(path: &Path) -> Vec<PathBuf> {
        fs::read_dir(path.parent().unwrap()).unwrap().flatten().map(|e| e.path()).filter(|p| p != path).collect()
    }

    #[test]
    fn an_unknown_value_costs_only_itself() {
        let text = r#"{"chat_wallpaper":"FromTheFuture","account":"7","zoom":1.25,"silenced_cues":["Mute","NewCue"],"game_overlay":{"enabled":"yes"}}"#;
        let (prefs, trouble) = read(text);
        assert!(trouble.is_some());
        assert_eq!((prefs.account.as_deref(), prefs.zoom), (Some("7"), 1.25));
        assert_eq!(prefs.silenced_cues, [crate::sounds::Cue::Mute], "the rest of the list stays");
        assert_eq!(prefs.chat_wallpaper, Prefs::default().chat_wallpaper);
        assert_eq!(prefs.game_overlay, Prefs::default().game_overlay);
    }

    #[test]
    fn a_broken_file_is_kept_aside_and_a_good_one_is_not() {
        let path = scratch("broken");
        fs::write(&path, r#"{"account":"7","zo"#).unwrap();
        assert_eq!(load_from(&path).0, Prefs::default());
        let kept = asides(&path);
        assert_eq!(kept.len(), 1);
        assert_eq!(fs::read_to_string(&kept[0]).unwrap(), r#"{"account":"7","zo"#);

        let saved = Prefs { zoom: 1.5, ..Prefs::default() };
        write_whole(&path, serde_json::to_string(&saved).unwrap().as_bytes()).unwrap();
        assert_eq!(load_from(&path).0, saved);
        assert_eq!(asides(&path).len(), 1, "no temp file left, nothing new set aside");
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn no_file_is_a_first_run() {
        let path = scratch("none");
        assert_eq!(load_from(&path).0, Prefs::default());
        assert!(asides(&path).is_empty());
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }
}
