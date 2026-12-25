//! Vibe Proxy in the macOS menu bar: today's spend as the status item's title, and a panel
//! under it with usage, per-account quotas and client API keys, refreshed in the background.
//!
//! `cargo run` opens it; `-- --snap out.png --scene usage` renders a scene headlessly from
//! fixture data.

#![forbid(unsafe_code)]

mod api;
mod fixtures;
mod fmt;
mod icons;
mod providers;
mod quota;
mod theme;
mod ui;
mod worker;

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use rune::{
    App, AppHandle, AppSpec, Key, TextEdit, Tray, TrayEvent, TrayIcon, TrayItem, TraySpec, Tx,
    WindowOptions,
};

use crate::api::Snapshot;
use crate::worker::Shared;

pub const PANEL: (f32, f32) = (372.0, 580.0);
const APP_ID: &str = "com.vibeproxy.bar";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Quotas,
    Usage,
    Keys,
}

impl Tab {
    pub const ALL: [Tab; 3] = [Tab::Quotas, Tab::Usage, Tab::Keys];

    pub fn label(self) -> &'static str {
        match self {
            Tab::Quotas => "Quotas",
            Tab::Usage => "Usage",
            Tab::Keys => "API keys",
        }
    }

    pub fn index(self) -> usize {
        Tab::ALL.iter().position(|t| *t == self).unwrap_or(0)
    }
}

/// Where the connection stands, for the header dot and the empty states.
#[derive(Clone, Debug, PartialEq)]
pub enum Conn {
    NoKey,
    Loading,
    Live,
    /// The last refresh failed; any data shown is from before.
    Failed(String),
    /// The key was rejected (or the IP banned). Polling stops until the settings change, so a
    /// bad key never counts toward the server's five-strikes ban.
    Rejected(String),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum QuotaCheck {
    Checking,
    Updated(i64),
    Failed(i64),
}

pub struct State {
    pub tab: Tab,
    /// The tab before the last switch, so content slides the way the pill moves.
    pub prev_tab: Tab,
    pub settings_open: bool,
    pub snap: Option<Arc<Snapshot>>,
    pub conn: Conn,
    /// Wall-clock seconds, ticked by the worker so "updated 20s ago" stays honest.
    pub now: i64,
    pub server: TextEdit,
    pub key: TextEdit,
    pub launch_at_login: bool,
    /// Refresh presses so far; the refresh icon turns once for each.
    pub spins: u32,
    pub quota_checks: HashMap<String, QuotaCheck>,
    pub show_spend: bool,
    /// Raw client keys by id, fetched only when someone asks to see or copy one.
    pub raw_keys: HashMap<String, String>,
    pub revealed: Option<String>,
    pub copied: Option<String>,
    /// Bumped each time the panel opens, so its contents replay their entrance.
    pub opens: u64,
    pub shared: Arc<Shared>,
    pub me: Option<AppHandle<State>>,
}

impl State {
    pub fn new(shared: Arc<Shared>, me: Option<AppHandle<State>>) -> Self {
        let cfg = shared.config();
        Self {
            tab: Tab::ALL[0],
            prev_tab: Tab::ALL[0],
            settings_open: cfg.key.is_empty(),
            snap: None,
            conn: if cfg.key.is_empty() {
                Conn::NoKey
            } else {
                Conn::Loading
            },
            now: fmt::now_unix(),
            server: TextEdit::new(&cfg.server),
            key: TextEdit::new(&cfg.key),
            launch_at_login: shared.login(),
            spins: 0,
            quota_checks: HashMap::new(),
            show_spend: cfg.show_spend,
            raw_keys: HashMap::new(),
            revealed: None,
            copied: None,
            opens: 0,
            shared,
            me,
        }
    }

    pub fn select_tab(&mut self, tab: Tab) {
        if tab != self.tab {
            self.prev_tab = self.tab;
            self.tab = tab;
        }
        self.settings_open = false;
    }

    pub fn refresh(&mut self) {
        if !matches!(self.conn, Conn::Rejected(_) | Conn::NoKey) {
            self.spins += 1;
            self.shared.kick();
        }
    }

    pub fn refresh_quota(&mut self, index: &str) {
        if matches!(self.conn, Conn::Rejected(_) | Conn::NoKey)
            || self.quota_checks.get(index) == Some(&QuotaCheck::Checking)
        {
            return;
        }
        let Some(provider) = self
            .snap
            .as_ref()
            .and_then(|s| s.credentials.iter().find(|c| c.auth_index == index))
            .and_then(api::Credential::quota_provider)
        else {
            return;
        };
        self.quota_checks
            .insert(index.to_owned(), QuotaCheck::Checking);
        self.shared.request_quota(index, provider);
    }

    fn finish_quota(&mut self, index: String, result: Result<api::Capacity, api::Error>) {
        self.now = fmt::now_unix();
        let Some(account) = self.snap.as_mut().and_then(|s| {
            Arc::make_mut(s)
                .credentials
                .iter_mut()
                .find(|c| c.auth_index == index)
        }) else {
            self.quota_checks.remove(&index);
            return;
        };
        let status = match result {
            Ok(capacity) => {
                account.quota_capacity = Some(capacity);
                QuotaCheck::Updated(self.now)
            }
            Err(_) => QuotaCheck::Failed(self.now),
        };
        self.quota_checks.insert(index, status);
    }

    pub fn save_settings(&mut self) {
        let server = api::normalize_server(&self.server.text);
        let key = self.key.text.trim().to_string();
        self.server = TextEdit::new(&server);
        self.conn = if key.is_empty() {
            Conn::NoKey
        } else {
            Conn::Loading
        };
        self.snap = None;
        self.quota_checks.clear();
        self.raw_keys.clear();
        self.revealed = None;
        self.settings_open = key.is_empty();
        self.shared.set_connection(server, key);
    }

    pub fn toggle_show_spend(&mut self) {
        self.show_spend = !self.show_spend;
        self.shared.set_show_spend(self.show_spend);
    }

    pub fn toggle_login(&mut self) {
        let want = !self.launch_at_login;
        self.launch_at_login = want;
        let Some(me) = self.me.clone() else { return };
        let shared = self.shared.clone();
        // Login-item calls can block on the system daemon; keep them off the UI thread.
        std::thread::spawn(move || {
            let on = rune::login_item::set_enabled(want)
                .map(|s| s.is_enabled())
                .unwrap_or(!want);
            shared.set_login(on);
            me.update(move |s, _| s.launch_at_login = on);
        });
    }

    /// Shows or hides a key's full value, fetching the raw list the first time.
    pub fn reveal(&mut self, id: &str) {
        if self.revealed.as_deref() == Some(id) {
            self.revealed = None;
            return;
        }
        self.revealed = Some(id.to_string());
        self.fetch_raw_keys(None);
    }

    pub fn copy_key(&mut self, id: &str, tx: &mut Tx) {
        if let Some(raw) = self.raw_keys.get(id) {
            tx.copy_secret(raw.clone(), Duration::from_secs(90));
            self.copied = Some(id.to_string());
        } else {
            self.fetch_raw_keys(Some(id.to_string()));
        }
    }

    /// `copy`: a key id to put on the clipboard once the list arrives.
    fn fetch_raw_keys(&mut self, copy: Option<String>) {
        if !self.raw_keys.is_empty() {
            return;
        }
        let Some(me) = self.me.clone() else { return };
        let cfg = self.shared.config();
        std::thread::spawn(move || {
            let Ok(keys) = api::Client::new(&cfg.server, &cfg.key).raw_keys() else {
                return;
            };
            me.update(move |s, tx| {
                s.raw_keys = keys.into_iter().collect();
                if let Some(id) = copy {
                    s.copy_key(&id, tx);
                }
            });
        });
    }

    pub fn open_dashboard(&self, tx: &mut Tx) {
        tx.open_url(&format!("{}/", self.shared.config().server))
            .ok();
        self.hide_panel();
    }

    pub fn hide_panel(&self) {
        if let Some(me) = &self.me {
            me.hide();
        }
        self.shared.panel_hidden();
    }
}

pub fn tray_menu(launch_at_login: bool, show_spend: bool) -> Vec<TrayItem> {
    vec![
        TrayItem::action("open", "Open Vibe Proxy"),
        TrayItem::action("dashboard", "Open dashboard"),
        TrayItem::action("refresh", "Refresh now"),
        TrayItem::Separator,
        TrayItem::check("spend", "Show spend in menu bar", show_spend),
        TrayItem::check("login", "Open at login", launch_at_login),
        TrayItem::Separator,
        TrayItem::action("quit", "Quit Vibe Proxy"),
    ]
}

/// The web app's mark (a wave through a gate, out as three routes) as a template image, so
/// macOS tints it for light and dark menu bars.
fn tray_icon() -> TrayIcon {
    const MARK: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="5 10 54 44"><path d="M9 32c3-10 6.5-10 9.5 0s6.5 10 9.5 0" fill="none" stroke="#000" stroke-width="5.5" stroke-linecap="round" stroke-linejoin="round"/><rect x="31" y="14" width="6" height="36" rx="3" fill="#000"/><path d="M41 21.5h7M41 32h13M41 42.5h7" fill="none" stroke="#000" stroke-width="5.5" stroke-linecap="round"/></svg>"##;
    match rune::image::svg_rgba(MARK.as_bytes(), 36) {
        Ok((w, h, rgba)) => TrayIcon::rgba(w, h, rgba)
            .template(true)
            .point_size(w as f32 / 2.0, h as f32 / 2.0),
        Err(_) => TrayIcon::rgba(1, 1, vec![0; 4]).template(true),
    }
}

/// Puts the panel under the status item, centred on it and kept on its display.
fn place_under(handle: &AppHandle<State>, [x, y, w, h]: [i32; 4]) {
    let displays = rune::displays();
    let display = displays
        .iter()
        .find(|d| {
            let (dx, dy) = d.position;
            x >= dx && x < dx + d.size.0 as i32 && y >= dy && y < dy + d.size.1 as i32
        })
        .or_else(|| displays.iter().find(|d| d.primary));
    let Some(d) = display else { return };
    let scale = d.scale as f32;
    let panel_w = (PANEL.0 * scale).round() as i32;
    let margin = (8.0 * scale).round() as i32;
    let min_x = d.position.0 + margin;
    let max_x = (d.position.0 + d.size.0 as i32 - panel_w - margin).max(min_x);
    let px = (x + w / 2 - panel_w / 2).clamp(min_x, max_x);
    let py = y + h + (4.0 * scale).round() as i32;
    handle.set_position((px, py));
}

fn show_panel(handle: &AppHandle<State>, shared: &Shared) {
    if let Some(rect) = shared.tray_rect() {
        place_under(handle, rect);
    }
    shared.panel_shown();
    handle.update(|s, _| {
        s.opens += 1;
        s.copied = None;
        s.now = fmt::now_unix();
    });
    handle.open();
    handle.focus();
}

fn toggle_panel(handle: &AppHandle<State>, shared: &Shared) {
    if handle.is_visible() {
        handle.hide();
        shared.panel_hidden();
    } else if shared.hidden_for() > Duration::from_millis(300) {
        // A click on the item while the panel is open first takes focus from the panel (which
        // hides it) and then lands here; without this guard that click would reopen it.
        show_panel(handle, shared);
    }
}

fn main() {
    rune::prewarm_gpu();
    let headless = rune::is_headless();
    let shared = Shared::load(headless);

    let spec = AppSpec::<State> {
        fonts: theme::FONTS,
        families: (theme::SANS, theme::MONO),
        scenes: fixtures::SCENES,
        ..AppSpec::without_init("Vibe Proxy", PANEL, ui::view)
    };
    let mut app = App::new(spec).accessory().keep_running().transparent(true);
    if !headless {
        app = app.windowless();
    }
    let handle = app.handle();

    if !headless {
        let (h, sh) = (handle.clone(), shared.clone());
        let spec = TraySpec::new(APP_ID, "Vibe Proxy", tray_icon())
            .tooltip("Vibe Proxy")
            .menu(tray_menu(shared.login(), shared.config().show_spend));
        let tray = Tray::new(spec, move |event| match event {
            TrayEvent::Activate { .. } => toggle_panel(&h, &sh),
            TrayEvent::MenuOpened => sh.refresh_menu(),
            TrayEvent::Menu(id) => match id.as_str() {
                "open" => show_panel(&h, &sh),
                "dashboard" => h.update(|s, tx| s.open_dashboard(tx)),
                "refresh" => sh.kick(),
                "spend" => h.update(|s, _| s.toggle_show_spend()),
                "login" => h.update(|s, _| s.toggle_login()),
                "quit" => h.quit(),
                _ => {}
            },
            _ => {}
        });
        match tray {
            Ok(tray) => shared.set_tray(tray),
            Err(err) => eprintln!("vibe-bar: menu bar item unavailable: {err}"),
        }
        worker::spawn(shared.clone(), handle.clone());
    }

    let options = if cfg!(target_os = "macos") {
        WindowOptions::launcher_panel().macos(|m| m.shadow(true))
    } else {
        WindowOptions::default()
            .visible(false)
            .borderless(true)
            .transparent(true)
            .resizable(false)
    };
    let (me, sh) = (handle.clone(), shared.clone());
    app.init(move || State::new(sh, (!headless).then_some(me)))
        .window_options(options)
        .on_focus(|s, focused, _| {
            if !focused {
                s.hide_panel();
            }
        })
        .on_key_capture(|s, key, _| {
            if key.key != Key::Escape {
                return false;
            }
            if s.settings_open && !matches!(s.conn, Conn::NoKey) {
                s.settings_open = false;
            } else {
                s.hide_panel();
            }
            true
        })
        .run();
    shared.drop_tray();
}
