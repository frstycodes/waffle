// Game detection the way Discord's desktop client does it: Discord's list of detectable games, matched
// against the executable paths of running processes, and the game found published as your presence
// (a type-0 "Playing" activity with its `application_id`). As Discord's RunningGameStore (web client,
// 2026-11-21): apps on its non-games list and the streaming tools and Spotify it watches never count as
// games; games you turned detection off for are skipped; programs you added ("Add it!") count as games.
//
// The list is Discord's CDN copy, `/detectables/games.json` (unauthenticated, ~13 MB): each app has `executables`
// of `{ os: "win32" | "darwin" | "linux", name, is_launcher, arguments? }`. A name is a lowercase path
// suffix ("win64/cs2.exe", "factorio.app"); one starting with `>` names the process's own file and
// needs `arguments` in its command line (`>java` + "net.minecraft.client.main.Main"). Launchers never
// count. Verified against a live response (2026-11-19); the matching rules follow arRPC, an open
// reimplementation of the client's detection (not verified against Discord's own native module).
use std::{
    cell::{OnceCell, RefCell},
    collections::{HashMap, HashSet},
    rc::Rc,
    sync::Mutex,
    time::{Duration, Instant, SystemTime},
};

use futures::{StreamExt, channel::mpsc};
use gpui_kit::Context;
use serde::{Deserialize, Serialize};

use crate::{Waffle, discord::ActivityKind, query::Query};

pub(crate) mod screenshot;

// A game shows within a second of launching. Each scan lists processes (a few milliseconds) and
// matches only the ones new since the last.
// GAP: Discord's native module reports through a callback whose cadence isn't visible from its bundle.
const SCAN_EVERY: Duration = Duration::from_secs(1);
const CDN: &str = "https://cdn.discordapp.com";
// Discord's built-in observed apps (RunningGameStore): streaming tools and Spotify, never games.
const OBSERVED: [&str; 16] = [
    "obs/obs.exe", "obs32.exe", "obs64.exe", "obs.app", "xsplit.gamecaster.exe", "xsplit.core.exe", "gamecaster.exe", "bebo.exe",
    "streamlabs obs.exe", "streamlabs desktop.exe", "streamlabs desktop.app", "twitchstudio.exe", "twitch studio.app", "spotify.exe", "spotify.app", "obs",
];
// The list changes as Discord adds games; a day old is fresh enough.
const LIST_FRESH_FOR: Duration = Duration::from_secs(24 * 60 * 60);
// Offline with no cached list: try again this often.
const LIST_RETRY: Duration = Duration::from_secs(5 * 60);

/// The game running on this machine.
#[derive(Clone, Debug, PartialEq)]
pub struct Game {
    pub pid: u32,
    pub app_id: String,
    pub name: String,
    pub icon: Option<String>,
    // Unix milliseconds it was first seen running.
    pub started: i64,
}

impl Game {
    pub fn icon_url(&self) -> Option<String> {
        Some(crate::discord::app_icon_url(&self.app_id, self.icon.as_deref()?))
    }

    // An added program has no application: its path stands in for one.
    pub fn added(&self) -> bool {
        self.app_id.contains(['/', '\\'])
    }

    // Not verified: the activity's shape, taken from what arRPC sends Discord for a detected game.
    pub fn activity(&self) -> serde_json::Value {
        match self.added() {
            true => serde_json::json!({ "type": 0, "name": self.name, "timestamps": { "start": self.started } }),
            false => serde_json::json!({ "type": 0, "name": self.name, "application_id": self.app_id, "timestamps": { "start": self.started } }),
        }
    }
}

/// A game as a row shows it: its icon, and its name and running time on hover.
pub struct Playing {
    pub icon: String,
    pub name: String,
    // Unix milliseconds it started, when the presence says.
    pub started: Option<i64>,
}

impl Playing {
    // "Playing Hades II · 1:24:07", the time counted at the moment it's asked for.
    pub fn label(&self) -> String {
        let since = self.started.map(|start| crate::call::clock(((chrono::Utc::now().timestamp_millis() - start).max(0) / 1000) as u64));
        match since {
            Some(since) => format!("Playing {} · {since}", self.name),
            None => format!("Playing {}", self.name),
        }
    }
}

static RUNNING: Mutex<Option<Game>> = Mutex::new(None);
static RULES: Mutex<Option<Rules>> = Mutex::new(None);

/// What you set under Registered games, for the scan to follow.
#[derive(Clone, Debug, Default)]
pub struct Rules {
    // Application ids (or an added program's path) not to detect.
    pub off: HashSet<String>,
    pub added: Vec<Added>,
}

/// A program you added as a game ("Add it!"), by its executable's full path.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Added {
    pub path: String,
    pub name: String,
}

/// A game seen running here, for Registered games' list.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Seen {
    // The application id, or an added program's path.
    pub id: String,
    pub name: String,
    // Unix milliseconds.
    pub last: i64,
}

pub fn set_rules(rules: Rules) {
    if let Ok(mut held) = RULES.lock() {
        *held = Some(rules);
    }
}

/// Programs with a window you could add as a game: (path, name), by name.
pub fn addable() -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = processes().into_iter().filter(|(_, path)| looks_like_an_app(path)).map(|(_, path)| (program_name(&path), path)).map(|(name, path)| (path, name)).collect();
    out.sort_by_key(|(_, name)| name.to_lowercase());
    out.dedup_by(|a, b| a.1 == b.1);
    out
}

// An app bundle's own binary, or a program outside the system folders.
fn looks_like_an_app(path: &str) -> bool {
    let lower = path.to_lowercase().replace('\\', "/");
    match std::env::consts::OS {
        // A Wine process reads as the Windows path of the .exe it runs.
        "macos" if lower.ends_with(".exe") => !lower.contains("/windows/"),
        "macos" => lower.contains(".app/contents/macos/") && !lower.starts_with("/system/") && !lower.contains("/library/") && !lower.contains("helper"),
        _ => lower.ends_with(".exe") && !lower.contains("/windows/"),
    }
}

// "Factorio" from ".../factorio.app/Contents/MacOS/factorio" or "C:/Games/Factorio.exe".
pub fn program_name(path: &str) -> String {
    let path = path.replace('\\', "/");
    let bundle = path.split('/').find(|p| p.to_lowercase().ends_with(".app")).map(|b| b[..b.len() - 4].to_owned());
    bundle.unwrap_or_else(|| {
        let file = path.rsplit('/').next().unwrap_or(&path);
        file.strip_suffix(".exe").or_else(|| file.strip_suffix(".EXE")).unwrap_or(file).to_owned()
    })
}

/// The detected game's process, for Go Live's share bind to prefer over the frontmost app.
pub fn running_pid() -> Option<u32> {
    RUNNING.lock().ok()?.as_ref().map(|g| g.pid)
}

/// What the app keeps: the game detected here, and other people's games' icons by application id.
pub struct Games {
    pub mine: Option<Game>,
    // The overlay window over `mine`, while one is open.
    pub overlay: Option<gpui_kit::WindowHandle<crate::game_overlay::GameOverlay>>,
    pub overlay_opening: bool,
    // The stream or camera it shows over the game, by its tile's key.
    pub overlay_video: Option<String>,
    // Who you asked to stream, and when; old ones leave as new ones are asked.
    pub stream_asks: HashMap<String, Instant>,
    // An application's icon URL, or None when it has no icon.
    icons: Rc<RefCell<Query<Option<String>>>>,
    watching: bool,
}

impl Default for Games {
    fn default() -> Self {
        Self { mine: None, overlay: None, overlay_opening: false, overlay_video: None, stream_asks: HashMap::new(), icons: Rc::new(RefCell::new(Query::new("app-icons", Duration::from_secs(24 * 60 * 60)))), watching: false }
    }
}

impl Games {
    // Demo fixtures: an application's icon without asking Discord.
    pub fn seed_icon(&self, app_id: &str, url: &str) {
        self.icons.borrow_mut().seed(app_id, Some(url.to_owned()));
    }
}

impl Waffle {
    // Starts the scan once per app; each change republishes your presence and redraws.
    pub(crate) fn watch_games(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.games.watching, true) {
            return;
        }
        let mut changes = watch();
        cx.spawn(async move |this, cx| {
            while let Some(change) = changes.next().await {
                let alive = this.update(cx, |this, cx| {
                    let game = match change {
                        Change::Game(game) => game,
                        Change::Broadcasting(on) => return this.broadcasting_changed(on, cx),
                    };
                    if let Some(game) = &game {
                        let seen = crate::games::Seen { id: game.app_id.clone(), name: game.name.clone(), last: chrono::Utc::now().timestamp_millis() };
                        this.update_prefs(cx, |p| match p.games_seen.iter_mut().find(|s| s.id == seen.id) {
                            Some(s) => *s = seen,
                            None => p.games_seen.push(seen),
                        });
                    }
                    this.games.mine = game;
                    this.sync_game_overlay(cx);
                    this.publish_presence();
                    cx.notify(); // lint-allow(global-notify): your game shows in the user panel (nav), the member list and profile cards
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach(); // lint-allow(detached-task): ends when the window is gone, holding a WeakEntity
    }

    // Your game as others see it: only while Activity status sharing is on.
    pub(crate) fn shared_game(&self) -> Option<&Game> {
        self.games.mine.as_ref().filter(|_| self.account_settings.show_current_game)
    }

    // The game someone plays, with its icon: yours as detected here, anyone else's (or yours
    // elsewhere) by their presence's application.
    pub(crate) fn playing(&self, user_id: &str, cx: &mut Context<Self>) -> Option<Playing> {
        if self.me.as_ref().is_some_and(|me| me.id == user_id)
            && let Some(game) = self.shared_game()
        {
            return Some(Playing { icon: game.icon_url()?, name: game.name.clone(), started: Some(game.started) });
        }
        let rich = self.presences.read(cx).get(user_id)?.rich().filter(|r| matches!(r.kind, ActivityKind::Playing | ActivityKind::Competing))?.clone();
        Some(Playing { icon: self.app_icon(rich.app_id.as_deref()?, cx)?, name: rich.name.clone(), started: rich.started })
    }

    // An application's icon: cached, else fetched; whatever showed it redraws when it lands.
    pub(crate) fn app_icon(&self, app_id: &str, cx: &mut Context<Self>) -> Option<String> {
        let cached = self.icons().borrow_mut().cached(app_id).flatten();
        let Some(client) = self.client.clone() else { return cached };
        if !self.icons().borrow_mut().should_fetch(app_id) {
            return cached;
        }
        let (icons, app_id) = (self.icons(), app_id.to_owned());
        cx.spawn(async move |this, cx| {
            let icon = client.app_icon(&app_id).await;
            // A failure (an unknown application included) counts as no icon until the day is up, so
            // rows redrawing don't ask again every frame.
            let url = icon.ok().flatten().map(|hash| crate::discord::app_icon_url(&app_id, &hash));
            icons.borrow_mut().store(&app_id, url);
            this.update(cx, |_, cx| cx.notify()).ok(); // lint-allow(global-notify): game icons show in the user panel (nav), the member list and profile cards
        })
        .detach(); // lint-allow(detached-task): a one-shot fetch that ends when the request returns, holding a WeakEntity
        cached
    }

    fn icons(&self) -> Rc<RefCell<Query<Option<String>>>> {
        self.games.icons.clone()
    }
}

enum Change {
    // None: it closed.
    Game(Option<Game>),
    // Broadcasting software (streamer_mode.rs) started or quit.
    Broadcasting(bool),
}

// Scans on a thread of its own and sends what changed.
fn watch() -> mpsc::UnboundedReceiver<Change> {
    let (send, receive) = mpsc::unbounded();
    std::thread::Builder::new()
        .name("games".into())
        .spawn(move || {
            let matcher = loop {
                if let Some(apps) = detectable() {
                    break Matcher::new(apps, oses());
                }
                std::thread::sleep(LIST_RETRY);
            };
            let mut current: Option<Game> = None;
            let mut broadcasting = false;
            let mut known: HashMap<u32, (String, Option<usize>)> = HashMap::new();
            loop {
                let rules = RULES.lock().ok().and_then(|r| r.clone()).unwrap_or_default();
                let running = processes();
                let on_air = running.iter().any(|(_, path)| crate::streamer_mode::broadcasts(path));
                if std::mem::replace(&mut broadcasting, on_air) != on_air && send.unbounded_send(Change::Broadcasting(on_air)).is_err() {
                    return;
                }
                let found = scan(&matcher, &rules, &mut known, current.as_ref(), running);
                if found.as_ref().map(|g| (&g.app_id, g.pid)) != current.as_ref().map(|g| (&g.app_id, g.pid)) {
                    current = found;
                    if let Ok(mut running) = RUNNING.lock() {
                        running.clone_from(&current);
                    }
                    if send.unbounded_send(Change::Game(current.clone())).is_err() {
                        return;
                    }
                }
                std::thread::sleep(SCAN_EVERY);
            }
        })
        .ok();
    receive
}

// The game still running keeps its place; otherwise the first match. Its start time carries over.
// `known` remembers each process's match, so only new processes are matched.
fn scan(matcher: &Matcher, rules: &Rules, known: &mut HashMap<u32, (String, Option<usize>)>, current: Option<&Game>, running: Vec<(u32, String)>) -> Option<Game> {
    let alive: HashSet<u32> = running.iter().map(|(pid, _)| *pid).collect();
    known.retain(|pid, _| alive.contains(pid));
    let mut found: Vec<Game> = Vec::new();
    for (pid, path) in running {
        let entry = known.entry(pid).or_insert_with(|| (path.clone(), None));
        if entry.0 != path {
            *entry = (path.clone(), None);
        }
        if entry.1.is_none() {
            entry.1 = Some(matcher.identify(&path, || command_line(pid)).unwrap_or(usize::MAX));
        }
        let game = match entry.1 {
            Some(i) if i != usize::MAX => {
                let app = &matcher.apps[i];
                Game { pid, app_id: app.id.clone(), name: app.name.clone(), icon: app.icon_hash.clone(), started: 0 }
            }
            _ => match rules.added.iter().find(|a| same_program(&a.path, &path)) {
                // An added program Discord knows by its file name shows as that game, icon and all.
                Some(added) => match matcher.by_file(&added.path).map(|i| &matcher.apps[i]) {
                    Some(app) => Game { pid, app_id: app.id.clone(), name: app.name.clone(), icon: app.icon_hash.clone(), started: 0 },
                    None => Game { pid, app_id: added.path.clone(), name: added.name.clone(), icon: None, started: 0 },
                },
                None => continue,
            },
        };
        if !rules.off.contains(&game.app_id) {
            found.push(game);
        }
    }
    let pick = found.iter().position(|g| current.is_some_and(|c| c.app_id == g.app_id)).unwrap_or(0);
    let mut game = (pick < found.len()).then(|| found.swap_remove(pick))?;
    game.started = current.filter(|c| c.app_id == game.app_id).map_or_else(|| chrono::Utc::now().timestamp_millis(), |c| c.started);
    Some(game)
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct Detectable {
    id: String,
    name: String,
    icon_hash: Option<String>,
    executables: Vec<Executable>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct Executable {
    os: String,
    name: String,
    is_launcher: bool,
    #[serde(default)]
    arguments: Option<String>,
}

// The `executables` a process here can match: a Mac also runs Windows games through Wine (CrossOver, Whisky,
// Game Porting Toolkit), whose processes are read as the .exe they run.
fn oses() -> &'static [&'static str] {
    match std::env::consts::OS {
        "macos" => &["darwin", "win32"],
        "windows" => &["win32"],
        _ => &[],
    }
}

// Discord's name for this OS in `executables`.
fn os() -> &'static str {
    match std::env::consts::OS {
        "macos" => "darwin",
        "windows" => "win32",
        other => other,
    }
}

// This OS's games from the cached copy while it's fresh, else from Discord (falling back to the stale
// copy offline). Only this OS's entries are kept, on disk and in memory. Games sharing an executable
// with a non-game or an observed app lose that executable, as Discord excludes them.
fn detectable() -> Option<Vec<Detectable>> {
    let games = detectable_games()?;
    let mut not_games: HashSet<String> = non_games().into_iter().collect();
    not_games.extend(OBSERVED.iter().map(|s| (*s).to_owned()));
    Some(without(games, &not_games))
}

fn without(games: Vec<Detectable>, not_games: &HashSet<String>) -> Vec<Detectable> {
    games
        .into_iter()
        .filter_map(|mut app| {
            app.executables.retain(|e| !not_games.contains(&e.name.trim_start_matches('>').to_lowercase()));
            (!app.executables.is_empty()).then_some(app)
        })
        .collect()
}

// Executable names on Discord's non-games list (browsers and the like), for this OS.
fn non_games() -> Vec<String> {
    #[derive(Deserialize)]
    struct NonGame {
        executables: Vec<NonGameExe>,
    }
    #[derive(Deserialize)]
    struct NonGameExe {
        os: String,
        name: String,
    }
    let fetched = crate::discord::runtime().block_on(async { reqwest::get(format!("{CDN}/detectables/non-games-v1.json")).await?.json::<Vec<NonGame>>().await });
    fetched.into_iter().flatten().flat_map(|g| g.executables).filter(|e| e.os == os()).map(|e| e.name.to_lowercase()).collect()
}

// A game Discord knows, for picking one by name.
#[derive(Clone, Debug)]
pub struct KnownGame {
    pub id: String,
    pub name: String,
    pub icon: Option<String>,
}

// Blocking: every game on the list, which holds only those this OS can run.
pub fn known_games() -> Vec<KnownGame> {
    detectable_games().into_iter().flatten().map(|g| KnownGame { id: g.id, name: g.name, icon: g.icon_hash }).collect()
}

fn detectable_games() -> Option<Vec<Detectable>> {
    let file = crate::data_dir()?.join("cache").join(format!("detectable-{}-wine.json", os()));
    let age = std::fs::metadata(&file).and_then(|m| m.modified()).ok().and_then(|t| SystemTime::now().duration_since(t).ok());
    let cached = || serde_json::from_slice::<Vec<Detectable>>(&std::fs::read(&file).ok()?).ok();
    if age.is_some_and(|age| age < LIST_FRESH_FOR)
        && let Some(apps) = cached()
    {
        return Some(apps);
    }
    let fetched = crate::discord::runtime().block_on(async { reqwest::get(format!("{CDN}/detectables/games.json")).await?.json::<Vec<Detectable>>().await });
    let Ok(apps) = fetched else { return cached() };
    let apps: Vec<Detectable> = apps.into_iter().filter_map(|app| only_on(app, oses())).collect();
    if let Ok(text) = serde_json::to_vec(&apps) {
        let _ = std::fs::create_dir_all(file.parent()?);
        let _ = std::fs::write(&file, text);
    }
    Some(apps)
}

fn only_on(mut app: Detectable, oses: &[&str]) -> Option<Detectable> {
    app.executables.retain(|e| oses.contains(&e.os.as_str()) && !e.is_launcher);
    (!app.executables.is_empty()).then_some(app)
}

// Executable names indexed for lookup by path suffix.
struct Matcher {
    apps: Vec<Detectable>,
    rules: HashMap<String, Vec<Rule>>,
    // Each executable's own file name ("fc26.exe"), for a process whose folders can't be read.
    files: HashMap<String, Vec<usize>>,
    // Every path here is a Windows one; elsewhere only a Wine process's path is.
    windows_host: bool,
}

struct Rule {
    app: usize,
    // `>name`: the process's own file only, never a folder above it.
    own_file: bool,
    arguments: Option<String>,
    windows: bool,
}

impl Matcher {
    // Takes each app's executables into the index, so the list isn't held twice.
    fn new(mut apps: Vec<Detectable>, oses: &[&str]) -> Self {
        let mut rules: HashMap<String, Vec<Rule>> = HashMap::new();
        let mut files: HashMap<String, Vec<usize>> = HashMap::new();
        for (i, app) in apps.iter_mut().enumerate() {
            for exe in std::mem::take(&mut app.executables).into_iter().filter(|e| oses.contains(&e.os.as_str()) && !e.is_launcher) {
                let (name, own_file) = exe.name.strip_prefix('>').map_or((exe.name.as_str(), false), |n| (n, true));
                let windows = exe.os == "win32";
                if exe.arguments.is_none()
                    && let Some(file) = name.rsplit('/').next()
                {
                    let apps = files.entry(file.to_owned()).or_default();
                    if !apps.contains(&i) {
                        apps.push(i);
                    }
                }
                rules.entry(name.to_owned()).or_default().push(Rule { app: i, own_file, arguments: exe.arguments, windows });
            }
        }
        Self { apps, rules, files, windows_host: oses == ["win32"] }
    }

    // The app `path` belongs to. `command_line` is read only when a rule needs arguments; unknown
    // arguments never match. A Windows path matches only Windows executables, and the other way round.
    fn find(&self, path: &str, command_line: impl Fn() -> Option<String>) -> Option<usize> {
        let line = OnceCell::new();
        let has = |needle: &str| line.get_or_init(&command_line).as_deref().is_some_and(|l| l.contains(needle));
        let windows = self.windows_host || path.contains('\\');
        candidates(path).into_iter().find_map(|(candidate, own_file)| {
            let rule = self.rules.get(&candidate)?.iter().find(|r| r.windows == windows && (own_file || !r.own_file) && r.arguments.as_deref().is_none_or(has))?;
            Some(rule.app)
        })
    }

    // The one game shipping a file of this name, for a process seen only by its name ("FC26.exe") or a
    // program you added. A name several games share ("game.exe") names none of them.
    fn by_file(&self, path: &str) -> Option<usize> {
        let file = path.to_lowercase().replace('\\', "/");
        match self.files.get(file.rsplit('/').next()?)?.as_slice() {
            [only] => Some(*only),
            _ => None,
        }
    }

    // A process's game: by its path, or by its name alone when its folders couldn't be read.
    fn identify(&self, path: &str, command_line: impl Fn() -> Option<String>) -> Option<usize> {
        let bare = !path.contains(['/', '\\']);
        self.find(path, command_line).or_else(|| bare.then(|| self.by_file(path)).flatten())
    }
}

// An added program is the same one running when the path matches, or, where a path couldn't be read in full
// (a Windows process behind anti-cheat), its file name does.
fn same_program(added: &str, running: &str) -> bool {
    let norm = |p: &str| p.to_lowercase().replace('\\', "/");
    let (added, running) = (norm(added), norm(running));
    added == running || added.rsplit('/').next() == running.rsplit('/').next()
}

// Every path suffix, the file itself first ("cs2.exe", "win64/cs2.exe", …), and for a macOS bundle the
// suffixes ending at its `.app` ("factorio.app", "applications/factorio.app"). True marks the file's own name.
fn candidates(path: &str) -> Vec<(String, bool)> {
    let path = path.to_lowercase().replace('\\', "/");
    let parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
    let parts = &parts;
    let suffixes = |end: usize| (0..end).rev().map(move |start| parts[start..end].join("/"));
    let mut out: Vec<(String, bool)> = suffixes(parts.len()).enumerate().map(|(i, s)| (s, i == 0)).collect();
    for end in (1..parts.len()).filter(|&i| parts[i - 1].ends_with(".app")) {
        out.extend(suffixes(end).map(|s| (s, false)));
    }
    out
}

// (pid, executable path) of every process we may look at.
#[cfg(target_os = "macos")]
fn processes() -> Vec<(u32, String)> {
    use std::ffi::c_void;
    let count = unsafe { libc::proc_listallpids(std::ptr::null_mut(), 0) };
    // Room for processes started between the two calls.
    let mut pids = vec![0i32; count.max(0) as usize + 64];
    let count = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast::<c_void>(), (pids.len() * size_of::<i32>()) as i32) };
    pids.truncate(count.max(0) as usize);
    let mut buf = vec![0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    pids.into_iter()
        .filter(|&pid| pid > 0)
        .filter_map(|pid| {
            let len = unsafe { libc::proc_pidpath(pid, buf.as_mut_ptr().cast::<c_void>(), buf.len() as u32) };
            let path = (len > 0).then(|| String::from_utf8_lossy(&buf[..len as usize]).into_owned())?;
            let path = if is_wine(&path) { argv(pid as u32).and_then(|args| wine_exe(&args)).unwrap_or(path) } else { path };
            Some((pid as u32, path))
        })
        .collect()
}

// Wine's loader runs every Windows program (CrossOver, Whisky and the Game Porting Toolkit bundle it).
#[cfg(target_os = "macos")]
fn is_wine(path: &str) -> bool {
    path.rsplit('/').next().is_some_and(|file| file.starts_with("wine"))
}

#[cfg(any(target_os = "macos", test))]
// The Windows program a Wine process runs: the first argument naming an .exe ("C:\Games\FC26.exe").
// Not verified: argv's shape under each Wine build; CrossOver's loader passes the .exe as its first argument.
fn wine_exe(args: &[String]) -> Option<String> {
    args.iter().find(|a| a.to_lowercase().ends_with(".exe")).cloned()
}

// KERN_PROCARGS2: argc, the executable path, padding, then argv, each NUL-terminated.
#[cfg(target_os = "macos")]
fn argv(pid: u32) -> Option<Vec<String>> {
    let mut mib = [libc::CTL_KERN, libc::KERN_PROCARGS2, pid as i32];
    let mut size = 0usize;
    unsafe { libc::sysctl(mib.as_mut_ptr(), 3, std::ptr::null_mut(), &mut size, std::ptr::null_mut(), 0) };
    let mut buf = vec![0u8; size];
    if size < 4 || unsafe { libc::sysctl(mib.as_mut_ptr(), 3, buf.as_mut_ptr().cast(), &mut size, std::ptr::null_mut(), 0) } != 0 {
        return None;
    }
    let argc = i32::from_ne_bytes(buf[..4].try_into().ok()?) as usize;
    Some(buf[4..size].split(|&b| b == 0).filter(|s| !s.is_empty()).skip(1).take(argc).map(|s| String::from_utf8_lossy(s).into_owned()).collect())
}

#[cfg(target_os = "macos")]
fn command_line(pid: u32) -> Option<String> {
    argv(pid).map(|args| args.join(" "))
}

#[cfg(target_os = "windows")]
fn processes() -> Vec<(u32, String)> {
    use windows::{
        Win32::{
            Foundation::CloseHandle,
            System::{
                ProcessStatus::EnumProcesses,
                Threading::{OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW},
            },
        },
        core::PWSTR,
    };
    let mut pids = vec![0u32; 4096];
    let mut bytes = 0u32;
    if unsafe { EnumProcesses(pids.as_mut_ptr(), (pids.len() * size_of::<u32>()) as u32, &mut bytes) }.is_err() {
        return Vec::new();
    }
    pids.truncate(bytes as usize / size_of::<u32>());
    let mut buf = vec![0u16; 1024];
    let mut names: Option<HashMap<u32, String>> = None;
    pids.into_iter()
        .filter(|&pid| pid > 4)
        .filter_map(|pid| {
            let path = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok().and_then(|process| {
                let mut len = buf.len() as u32;
                let named = unsafe { QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len) };
                let _ = unsafe { CloseHandle(process) };
                named.ok().map(|_| String::from_utf16_lossy(&buf[..len as usize]))
            });
            // Anti-cheat (EA's Javelin, Vanguard) can refuse the path; the snapshot still has the file's name.
            let path = path.or_else(|| names.get_or_insert_with(process_names).get(&pid).cloned())?;
            Some((pid, path))
        })
        .collect()
}

// Every process's file name ("FC26.exe"), from a Toolhelp snapshot, which names even processes that refuse to
// be opened. Not verified on Windows: whether the snapshot names an anti-cheat-protected game.
#[cfg(target_os = "windows")]
fn process_names() -> HashMap<u32, String> {
    use windows::Win32::{
        Foundation::CloseHandle,
        System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS},
    };
    let mut out = HashMap::new();
    let Ok(snapshot) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else { return out };
    let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
    let mut more = unsafe { Process32FirstW(snapshot, &mut entry) }.is_ok();
    while more {
        let end = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
        out.insert(entry.th32ProcessID, String::from_utf16_lossy(&entry.szExeFile[..end]));
        more = unsafe { Process32NextW(snapshot, &mut entry) }.is_ok();
    }
    let _ = unsafe { CloseHandle(snapshot) };
    out
}

// Another process's command line, for the `>` rules with arguments (Minecraft Java, Source mods), from
// NtQueryInformationProcess's ProcessCommandLineInformation (Windows 8.1 and later): a UNICODE_STRING
// whose buffer follows it in the block it fills.
#[cfg(target_os = "windows")]
fn command_line(pid: u32) -> Option<String> {
    use std::ffi::c_void;
    use windows::Win32::{
        Foundation::{CloseHandle, HANDLE},
        System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
    };
    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn NtQueryInformationProcess(process: HANDLE, class: u32, info: *mut c_void, length: u32, returned: *mut u32) -> i32;
    }
    #[repr(C)]
    struct UnicodeString {
        length: u16,
        maximum_length: u16,
        buffer: *const u16,
    }
    const PROCESS_COMMAND_LINE_INFORMATION: u32 = 60;
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    let mut needed = 0u32;
    // Asked with no room first, it answers how much it needs.
    unsafe { NtQueryInformationProcess(process, PROCESS_COMMAND_LINE_INFORMATION, std::ptr::null_mut(), 0, &mut needed) };
    let line = (needed as usize >= size_of::<UnicodeString>()).then(|| {
        // u64 words keep the block aligned for the pointer inside it.
        let mut block = vec![0u64; (needed as usize).div_ceil(8)];
        let status = unsafe { NtQueryInformationProcess(process, PROCESS_COMMAND_LINE_INFORMATION, block.as_mut_ptr().cast(), needed, &mut needed) };
        if status < 0 {
            return None;
        }
        let text = unsafe { &*block.as_ptr().cast::<UnicodeString>() };
        if text.buffer.is_null() {
            return None;
        }
        // The buffer points into `block`, which lives until this closure returns.
        let chars = unsafe { std::slice::from_raw_parts(text.buffer, usize::from(text.length) / 2) };
        Some(String::from_utf16_lossy(chars))
    });
    let _ = unsafe { CloseHandle(process) };
    line.flatten()
}

// GAP: no process scan on Linux yet.
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn processes() -> Vec<(u32, String)> {
    Vec::new()
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn command_line(_pid: u32) -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(id: &str, exes: &[(&str, &str, bool, Option<&str>)]) -> Detectable {
        let executables = exes.iter().map(|&(os, name, is_launcher, arguments)| Executable { os: os.into(), name: name.into(), is_launcher, arguments: arguments.map(Into::into) }).collect();
        Detectable { id: id.into(), name: id.into(), icon_hash: None, executables }
    }

    fn matcher(os: &str) -> Matcher {
        // A Mac reads Windows executables too, for games run through Wine.
        let oses: &[&str] = if os == "darwin" { &["darwin", "win32"] } else { &["win32"] };
        let apps = vec![
            app("cs2", &[("win32", "win64/cs2.exe", false, None)]),
            app("factorio", &[("darwin", "factorio.app", false, None), ("win32", "factorio.exe", false, None)]),
            app("wow", &[("darwin", "_retail_/world of warcraft.app", false, None)]),
            app("minecraft", &[("darwin", ">java", false, Some("net.minecraft.client.main.Main")), ("win32", ">javaw.exe", false, Some("net.minecraft.client.main.Main"))]),
            app("league", &[("win32", "leagueclientux.exe", true, None), ("win32", "league of legends.exe", false, None)]),
            app("fc26", &[("win32", "ea sports fc 26/fc26.exe", false, None)]),
            app("generic-a", &[("win32", "a/game.exe", false, None)]),
            app("generic-b", &[("win32", "b/game.exe", false, None)]),
        ];
        Matcher::new(apps.into_iter().filter_map(|a| only_on(a, oses)).collect(), oses)
    }

    fn found(m: &Matcher, path: &str, line: Option<&str>) -> Option<String> {
        m.find(path, || line.map(Into::into)).map(|i| m.apps[i].id.clone())
    }

    #[test]
    fn matches_a_path_suffix_on_windows() {
        let m = matcher("win32");
        assert_eq!(found(&m, r"C:\Steam\steamapps\common\Counter-Strike Global Offensive\game\bin\win64\cs2.exe", None).as_deref(), Some("cs2"));
        assert_eq!(found(&m, r"C:\Games\cs2.exe", None), None, "the folder is part of the name");
        assert_eq!(found(&m, r"D:\Factorio\bin\x64\Factorio.exe", None).as_deref(), Some("factorio"), "case doesn't matter");
        assert_eq!(found(&m, r"C:\Riot Games\League of Legends\Game\League of Legends.exe", None).as_deref(), Some("league"));
        assert_eq!(found(&m, r"C:\Riot Games\League of Legends\LeagueClientUx.exe", None), None, "launchers never count");
    }

    #[test]
    fn matches_a_macos_bundle() {
        let m = matcher("darwin");
        assert_eq!(found(&m, "/Applications/factorio.app/Contents/MacOS/factorio", None).as_deref(), Some("factorio"));
        assert_eq!(found(&m, "/Applications/World of Warcraft/_retail_/World of Warcraft.app/Contents/MacOS/World of Warcraft", None).as_deref(), Some("wow"));
        assert_eq!(found(&m, "/Applications/World of Warcraft.app/Contents/MacOS/World of Warcraft", None), None, "the folder is part of the name");
        assert_eq!(found(&m, "/usr/local/bin/factorio.exe", None), None, "another OS's executables don't count");
    }

    #[test]
    fn own_file_rules_need_their_arguments() {
        let m = matcher("darwin");
        let java = "/Library/Java/JavaVirtualMachines/jdk-21/Contents/Home/bin/java";
        assert_eq!(found(&m, java, Some("-Xmx2G net.minecraft.client.main.Main --version 1.21")).as_deref(), Some("minecraft"));
        assert_eq!(found(&m, java, Some("-jar language-server.jar")), None, "any other java program");
        assert_eq!(found(&m, java, None), None, "unreadable arguments never match");
        assert_eq!(found(&m, "/opt/java/bin/javafx", Some("net.minecraft.client.main.Main")), None);
        assert_eq!(found(&m, "/opt/java/bin/java/helper", Some("net.minecraft.client.main.Main")), None, "`>` names the file, never a folder");
    }

    #[test]
    fn a_wine_game_on_a_mac_matches_its_windows_executable() {
        let m = matcher("darwin");
        let args = ["C:\\Program Files\\EA Games\\EA SPORTS FC 26\\FC26.exe".to_owned(), "-dx12".to_owned()];
        let exe = wine_exe(&args).expect("the .exe argument");
        assert_eq!(found(&m, &exe, None).as_deref(), Some("fc26"));
        assert_eq!(wine_exe(&["/usr/bin/true".to_owned()]), None);
    }

    #[test]
    fn a_process_known_only_by_name_matches_a_name_one_game_ships() {
        let m = matcher("win32");
        let identify = |path: &str| m.identify(path, || None).map(|i| m.apps[i].id.clone());
        assert_eq!(identify("FC26.exe").as_deref(), Some("fc26"), "anti-cheat hid the folders");
        assert_eq!(identify("game.exe"), None, "two games ship game.exe");
        assert_eq!(identify(r"C:\Other\FC26.exe"), None, "a readable path still needs its folder");
    }

    #[test]
    fn an_added_program_matches_by_name_and_takes_discords_identity() {
        let m = matcher("win32");
        let rules = Rules { off: HashSet::new(), added: vec![Added { path: r"D:\EA\FC26.exe".into(), name: "FC26".into() }, Added { path: r"C:\Tools\mygame.exe".into(), name: "mygame".into() }] };
        let game = |path: &str| scan(&m, &rules, &mut HashMap::new(), None, vec![(9, path.to_owned())]).map(|g| (g.app_id, g.name));
        assert_eq!(game(r"E:\Elsewhere\FC26.exe"), Some(("fc26".to_owned(), "fc26".to_owned())), "Discord knows the file, so it's that game");
        assert_eq!(game("MYGAME.EXE"), Some((r"C:\Tools\mygame.exe".to_owned(), "mygame".to_owned())));
        assert!(same_program(r"C:\Tools\mygame.exe", "c:/tools/MyGame.exe"));
        assert!(!same_program(r"C:\Tools\mygame.exe", r"C:\Tools\other.exe"));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn scans_this_process() {
        let (me, exe) = (std::process::id(), std::env::current_exe().expect("own path"));
        let name = exe.file_name().and_then(|n| n.to_str()).expect("file name");
        assert!(processes().iter().any(|(pid, path)| *pid == me && path.ends_with(name)), "the test binary sees itself");
        assert!(command_line(me).is_some_and(|line| line.contains(name)), "argv[0] leads the command line");
    }

    #[test]
    fn labels_the_game_with_its_running_time() {
        let game = |started| Playing { icon: String::new(), name: "Hades II".into(), started };
        assert_eq!(game(None).label(), "Playing Hades II");
        let label = game(Some(chrono::Utc::now().timestamp_millis() - 3_725_000)).label();
        assert!(label.starts_with("Playing Hades II · 1:02:0"), "{label}");
    }

    #[test]
    fn non_games_and_observed_apps_never_count() {
        let apps = vec![app("chrome-game", &[("win32", "chrome.exe", false, None)]), app("both", &[("win32", "obs64.exe", false, None), ("win32", "both.exe", false, None)])];
        let kept = without(apps, &["chrome.exe".to_owned(), "obs64.exe".to_owned()].into_iter().collect());
        assert_eq!(kept.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), ["both"]);
        assert_eq!(kept[0].executables.len(), 1);
    }

    #[test]
    fn rules_skip_games_turned_off_and_add_programs() {
        let m = matcher("win32");
        let path = r"D:\Factorio\bin\x64\Factorio.exe".to_owned();
        let running = || vec![(7, path.clone()), (8, r"C:\\Tools\\mygame.exe".to_owned())];
        let found = |rules: &Rules| scan(&m, rules, &mut HashMap::new(), None, running()).map(|g| (g.pid, g.app_id));
        let added = Added { path: r"C:\\Tools\\mygame.exe".into(), name: "mygame".into() };
        let rules = Rules { off: HashSet::from(["factorio".to_owned()]), added: vec![added.clone()] };
        assert_eq!(found(&rules), Some((8, added.path.clone())));
        assert_eq!(found(&Rules::default()), Some((7, "factorio".to_owned())));
        assert_eq!(found(&Rules { off: HashSet::from(["factorio".to_owned()]), added: Vec::new() }), None);
        assert_eq!(program_name("/Applications/Factorio.app/Contents/MacOS/factorio"), "Factorio");
        assert_eq!(program_name(r"C:\Games\Celeste.exe"), "Celeste");
    }

    #[test]
    fn reads_the_detectable_shape() {
        let body = r#"[{ "id": "356875221078245376", "name": "Overwatch", "icon_hash": "a60b", "aliases": [], "hook": true,
            "executables": [{ "is_launcher": false, "name": "overwatch.exe", "os": "win32" }] }]"#;
        let apps: Vec<Detectable> = serde_json::from_str(body).expect("parses");
        assert_eq!((apps[0].icon_hash.as_deref(), apps[0].executables[0].name.as_str()), (Some("a60b"), "overwatch.exe"));
    }
}
