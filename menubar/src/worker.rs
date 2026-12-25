//! State shared between the UI, the tray callback and the refresh thread, plus that thread.
//!
//! Settings live in a small JSON file; the management key lives in the system keychain.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use rune::credentials::Credentials;
use rune::{AppHandle, Tray};
use serde::{Deserialize, Serialize};

use crate::api::{self, Error};
use crate::{Conn, State, fmt};

pub const DEFAULT_SERVER: &str = "https://lame-proxy.ordinity.com";
const KEYCHAIN_SERVICE: &str = "com.vibeproxy.bar";
/// How often to refresh while the panel is open, and while only the title is showing.
const OPEN_EVERY: Duration = Duration::from_secs(15);
const CLOSED_EVERY: Duration = Duration::from_secs(60);
/// How often "updated 20s ago" ticks while the panel is open.
const CLOCK_EVERY: Duration = Duration::from_secs(5);

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Config {
    pub server: String,
    #[serde(skip)]
    pub key: String,
    pub show_spend: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            server: DEFAULT_SERVER.into(),
            key: String::new(),
            show_spend: true,
        }
    }
}

#[derive(Default)]
struct Signal {
    /// Bumped by every kick, so a waiting refresh loop knows to go now.
    kicks: u64,
    /// Bumped when the server or key changes: results fetched under an older one are dropped,
    /// and a rejection only holds for the generation it happened in.
    generation: u64,
    rejected: Option<u64>,
}

pub struct Shared {
    cfg: Mutex<Config>,
    signal: Mutex<Signal>,
    wake: Condvar,
    tray: Mutex<Option<Tray>>,
    visible: AtomicBool,
    hidden_at: Mutex<Option<Instant>>,
    login: AtomicBool,
    last_spend: Mutex<Option<f64>>,
    /// Headless snapshots never touch the keychain, disk or network.
    headless: bool,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn settings_path() -> Option<PathBuf> {
    let home = PathBuf::from(std::env::var_os("HOME")?);
    if cfg!(target_os = "macos") {
        return Some(home.join("Library/Application Support/Vibe Proxy/settings.json"));
    }
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".config"));
    Some(base.join("vibe-bar/settings.json"))
}

impl Shared {
    /// Reads the saved settings and key. `VIBE_BAR_SERVER` and `VIBE_BAR_KEY`, when set, replace
    /// them and are saved, so one launch with them sets the app up without typing the key.
    pub fn load(headless: bool) -> Arc<Self> {
        let mut cfg = Config::default();
        let mut seeded = (false, false);
        if !headless {
            if let Some(saved) = settings_path().and_then(|p| std::fs::read(p).ok()) {
                cfg = serde_json::from_slice(&saved).unwrap_or_default();
            }
            if let Ok(Some(cred)) = Credentials::system().read(KEYCHAIN_SERVICE) {
                cfg.key = String::from_utf8_lossy(cred.secret()).into_owned();
            }
            if let Ok(server) = std::env::var("VIBE_BAR_SERVER") {
                cfg.server = api::normalize_server(&server);
                seeded.0 = true;
            }
            if let Ok(key) = std::env::var("VIBE_BAR_KEY") {
                seeded.1 = key.trim() != cfg.key;
                cfg.key = key.trim().to_string();
            }
        }
        let login = !headless && rune::login_item::status().is_enabled();
        let shared = Arc::new(Self {
            cfg: Mutex::new(cfg),
            signal: Mutex::default(),
            wake: Condvar::new(),
            tray: Mutex::new(None),
            visible: AtomicBool::new(false),
            hidden_at: Mutex::new(None),
            login: AtomicBool::new(login),
            last_spend: Mutex::new(None),
            headless,
        });
        if seeded.0 || seeded.1 {
            shared.save(&shared.config(), seeded.1);
        }
        shared
    }

    pub fn config(&self) -> Config {
        lock(&self.cfg).clone()
    }

    fn save(&self, cfg: &Config, key_changed: bool) {
        if self.headless {
            return;
        }
        if let Some(path) = settings_path() {
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            if let Ok(json) = serde_json::to_vec_pretty(cfg) {
                let _ = std::fs::write(path, json);
            }
        }
        if key_changed {
            let store = Credentials::system();
            let _ = if cfg.key.is_empty() {
                store.delete(KEYCHAIN_SERVICE).map(|_| ())
            } else {
                store.write(KEYCHAIN_SERVICE, "management", cfg.key.as_bytes())
            };
        }
    }

    pub fn set_connection(self: &Arc<Self>, server: String, key: String) {
        let cfg = {
            let mut cfg = lock(&self.cfg);
            cfg.server = server;
            let key_changed = cfg.key != key;
            cfg.key = key;
            (cfg.clone(), key_changed)
        };
        {
            let mut sig = lock(&self.signal);
            sig.generation += 1;
            sig.rejected = None;
        }
        *lock(&self.last_spend) = None;
        self.update_title();
        // The keychain write blocks; keep it off the UI thread.
        let me = self.clone();
        std::thread::spawn(move || me.save(&cfg.0, cfg.1));
        self.kick();
    }

    pub fn set_show_spend(self: &Arc<Self>, show: bool) {
        let cfg = {
            let mut cfg = lock(&self.cfg);
            cfg.show_spend = show;
            cfg.clone()
        };
        self.update_title();
        self.refresh_menu();
        let me = self.clone();
        std::thread::spawn(move || me.save(&cfg, false));
    }

    pub fn login(&self) -> bool {
        self.login.load(Ordering::Relaxed)
    }

    pub fn set_login(&self, on: bool) {
        self.login.store(on, Ordering::Relaxed);
        self.refresh_menu();
    }

    pub fn kick(&self) {
        lock(&self.signal).kicks += 1;
        self.wake.notify_all();
    }

    pub fn set_tray(&self, tray: Tray) {
        *lock(&self.tray) = Some(tray);
    }

    /// Removes the status item before the process exits.
    pub fn drop_tray(&self) {
        lock(&self.tray).take();
    }

    pub fn tray_rect(&self) -> Option<[i32; 4]> {
        lock(&self.tray).as_ref().and_then(Tray::rect)
    }

    pub fn refresh_menu(&self) {
        if let Some(tray) = lock(&self.tray).as_ref() {
            tray.set_menu(crate::tray_menu(self.login(), self.config().show_spend));
        }
    }

    pub fn panel_shown(&self) {
        let was = self.visible.swap(true, Ordering::Relaxed);
        if let Some(tray) = lock(&self.tray).as_ref() {
            tray.set_highlighted(true);
        }
        if !was {
            self.kick();
        }
    }

    pub fn panel_hidden(&self) {
        if self.visible.swap(false, Ordering::Relaxed) {
            *lock(&self.hidden_at) = Some(Instant::now());
        }
        if let Some(tray) = lock(&self.tray).as_ref() {
            tray.set_highlighted(false);
        }
    }

    /// How long the panel has been closed (forever, if it never opened).
    pub fn hidden_for(&self) -> Duration {
        lock(&self.hidden_at).map_or(Duration::MAX, |t| t.elapsed())
    }

    fn update_title(&self) {
        let title = match (self.config().show_spend, *lock(&self.last_spend)) {
            (true, Some(spend)) => fmt::usd_short(spend),
            _ => String::new(),
        };
        if let Some(tray) = lock(&self.tray).as_ref() {
            tray.set_title(title);
        }
    }

    /// Waits until `every` passes or something kicks, ticking the panel's clock meanwhile.
    fn wait(&self, every: Duration, handle: &AppHandle<State>) {
        let deadline = Instant::now() + every;
        let mut sig = lock(&self.signal);
        let start = sig.kicks;
        loop {
            let now = Instant::now();
            if sig.kicks != start || now >= deadline {
                return;
            }
            let step = CLOCK_EVERY.min(deadline - now);
            sig = self
                .wake
                .wait_timeout(sig, step)
                .unwrap_or_else(|e| e.into_inner())
                .0;
            if sig.kicks == start && self.visible.load(Ordering::Relaxed) {
                handle.update(|s, _| s.now = fmt::now_unix());
            }
        }
    }
}

/// Starts the refresh loop.
pub fn spawn(shared: Arc<Shared>, handle: AppHandle<State>) {
    std::thread::Builder::new()
        .name("vibe-bar-refresh".into())
        .spawn(move || {
            loop {
                refresh_once(&shared, &handle);
                let every = if shared.visible.load(Ordering::Relaxed) {
                    OPEN_EVERY
                } else {
                    CLOSED_EVERY
                };
                shared.wait(every, &handle);
            }
        })
        .expect("spawn refresh thread");
}

fn refresh_once(shared: &Shared, handle: &AppHandle<State>) {
    let cfg = shared.config();
    let generation = {
        let sig = lock(&shared.signal);
        if cfg.key.is_empty() || sig.rejected == Some(sig.generation) {
            return;
        }
        sig.generation
    };
    let result =
        api::Client::new(&cfg.server, &cfg.key).snapshot(&fmt::utc_day(0), &fmt::utc_day(-6));
    let mut sig = lock(&shared.signal);
    if sig.generation != generation {
        return;
    }
    match result {
        Ok(snap) => {
            drop(sig);
            *lock(&shared.last_spend) = Some(snap.today.totals.estimated_usd);
            shared.update_title();
            let snap = Arc::new(snap);
            handle.update(move |s, _| {
                s.now = snap.at;
                s.snap = Some(snap);
                s.conn = Conn::Live;
            });
        }
        Err(err @ (Error::Unauthorized | Error::Banned)) => {
            sig.rejected = Some(generation);
            drop(sig);
            *lock(&shared.last_spend) = None;
            shared.update_title();
            let msg = err.to_string();
            handle.update(move |s, _| {
                s.conn = Conn::Rejected(msg);
                s.settings_open = true;
            });
        }
        Err(err) => {
            drop(sig);
            let msg = err.to_string();
            handle.update(move |s, _| s.conn = Conn::Failed(msg));
        }
    }
}
