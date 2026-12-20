//! penjing-tray: Penjing's small icon in the top bar (a StatusNotifierItem, which KDE, Xfce, Cinnamon, Budgie and
//! GNOME with the AppIndicator extension show). A process of its own, not the window: closing the window ends the
//! window, and this stays at a few MB.
//!
//! Its menu: Open Penjing (a click on the icon does the same), how many updates are waiting (which opens the
//! Updates page), Check now, Quit. The count is the one `penjing remind` keeps (~/.local/state/penjing/
//! reminder.json): read when the file changes, and checked again with `penjing remind check` when it is older than
//! a few hours or on Check now. That check never asks for a password and writes nothing in the history.
//!
//!   penjing-tray            the icon (exits at once when the desktop has no top bar for icons)
//!   penjing-tray --login    the same, from the login autostart: waits up to two minutes for the top bar
//!   penjing-tray --probe    exit 0 when the desktop shows such icons, 2 when it does not, 1 without a session bus
//!   penjing-tray --quit     asks a running icon to quit
//!
//! One icon per user: a lock in the runtime folder (which `penjing remind` also reads, so that a reminder does not
//! repeat what the icon shows) and a name on the session bus.

mod dbus;

use dbus::{Bus, Msg, Sender, Value};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

const WATCHER: &str = "org.kde.StatusNotifierWatcher";
const WATCHER_PATH: &str = "/StatusNotifierWatcher";
const ITEM: &str = "org.kde.StatusNotifierItem";
const ITEM_PATH: &str = "/StatusNotifierItem";
const MENU: &str = "com.canonical.dbusmenu";
const MENU_PATH: &str = "/MenuBar";
const PROPS: &str = "org.freedesktop.DBus.Properties";
/// This icon's own name and interface: `--quit`, and the check thread's wake-up.
const SELF: &str = "app.penjing.Tray";
const SELF_PATH: &str = "/app/penjing/Tray";
const APP_ID: &str = "app.penjing.Penjing";

/// The count is checked again when it is older than this.
const CHECK_EVERY: i64 = 4 * 3600;
/// After a check that failed, the next try waits this long.
const RETRY_AFTER: i64 = 3600;
/// At login, the first check waits a little: the network may not be up yet.
const FIRST_CHECK_AFTER: Duration = Duration::from_secs(90);
/// How often the cache file is looked at.
const TICK: Duration = Duration::from_secs(20);
/// With --login, how long the top bar may take to appear.
const LOGIN_WAIT: Duration = Duration::from_secs(120);

const ICON_RGBA: &[u8] = include_bytes!("../../../ui-cui-rs/assets/bonsai-144.rgba");
const ICON_SIZE: usize = 144;

fn main() {
    let arg = std::env::args().nth(1).unwrap_or_default();
    let code = match arg.as_str() {
        "--probe" => probe(),
        "--quit" => quit_running(),
        "--version" => {
            println!("penjing-tray {}", env!("CARGO_PKG_VERSION"));
            0
        }
        "" | "--login" => run(arg == "--login"),
        _ => {
            eprintln!("usage: penjing-tray [--login | --probe | --quit]");
            64
        }
    };
    std::process::exit(code);
}

fn probe() -> i32 {
    match Bus::session().and_then(|mut b| b.has_owner(WATCHER)) {
        Ok(true) => 0,
        Ok(false) => 2,
        Err(_) => 1,
    }
}

fn quit_running() -> i32 {
    let Ok(mut bus) = Bus::session() else { return 1 };
    match bus.call_wait(SELF, SELF_PATH, SELF, "Quit", vec![], Duration::from_secs(5)) {
        Ok(_) => 0,
        Err(_) => 3, // none was running
    }
}

// ---- files --------------------------------------------------------------------------------------------------

fn state_home() -> Option<PathBuf> {
    std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/state")))
}

fn cache_path() -> Option<PathBuf> {
    Some(state_home()?.join("penjing/reminder.json"))
}

/// The lock that says an icon runs. The engine (src/remind.rs, `tray_running`) reads the same path.
fn lock_path() -> Option<PathBuf> {
    match std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|p| p.is_absolute() && p.is_dir()) {
        Some(d) => Some(d.join("penjing-tray.lock")),
        None => Some(state_home()?.join("penjing/tray.lock")),
    }
}

/// What `penjing remind` last knew: the updates waiting, and when it checked (0: never).
#[derive(Clone, Copy, PartialEq, Debug, Default)]
struct Known {
    waiting: usize,
    checked: i64,
}

fn read_known(path: &Path) -> Known {
    let v: serde_json::Value =
        std::fs::read_to_string(path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let waiting =
        v["counts"].as_object().map_or(0, |c| c.values().filter_map(serde_json::Value::as_u64).sum::<u64>() as usize);
    Known { waiting, checked: v["checked"].as_i64().unwrap_or(0) }
}

fn now() -> i64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

fn mtime(p: &Path) -> Option<SystemTime> {
    std::fs::metadata(p).and_then(|m| m.modified()).ok()
}

/// A program of Penjing's: `env` names an override, then next to this one, then the source checkout's build
/// folder (`ui` for the window's crate), then PATH.
fn find_program(name: &str, env: &str, ui: bool) -> Option<PathBuf> {
    if let Some(p) = std::env::var_os(env).filter(|p| !p.is_empty()) {
        return Some(PathBuf::from(p));
    }
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    let mut tries = vec![dir.join(name)];
    if ui && let Some(target) = dir.parent().and_then(Path::parent) {
        tries.push(target.join("ui-cui-rs/target").join(dir.file_name()?).join(name));
    }
    if let Some(p) = tries.into_iter().find(|p| p.is_file()) {
        return Some(p);
    }
    std::env::var_os("PATH").and_then(|p| std::env::split_paths(&p).map(|d| d.join(name)).find(|c| c.is_file()))
}

/// The installed icon, if the theme has it: then the top bar draws it at its own size.
fn icon_installed() -> bool {
    let mut dirs: Vec<PathBuf> = vec![];
    if let Some(h) = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
    {
        dirs.push(h);
    }
    let sys = std::env::var("XDG_DATA_DIRS")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    dirs.extend(sys.split(':').map(PathBuf::from));
    dirs.iter().any(|d| d.join("icons/hicolor/scalable/apps").join(format!("{APP_ID}.svg")).is_file())
}

/// The bonsai at `size` (144 divided by a whole number), as ARGB32 in network byte order, for a top bar that
/// cannot find the installed icon. Pixels are averaged by their opacity, so the edges do not darken.
fn pixmap(size: usize) -> Vec<u8> {
    let k = ICON_SIZE / size;
    let mut out = Vec::with_capacity(size * size * 4);
    for y in 0..size {
        for x in 0..size {
            let (mut r, mut g, mut b, mut a) = (0u32, 0u32, 0u32, 0u32);
            for dy in 0..k {
                for dx in 0..k {
                    let i = ((y * k + dy) * ICON_SIZE + x * k + dx) * 4;
                    let al = u32::from(ICON_RGBA[i + 3]);
                    r += u32::from(ICON_RGBA[i]) * al;
                    g += u32::from(ICON_RGBA[i + 1]) * al;
                    b += u32::from(ICON_RGBA[i + 2]) * al;
                    a += al;
                }
            }
            let n = (k * k) as u32;
            let px = |c: u32| c.checked_div(a).unwrap_or(0) as u8;
            out.extend([(a / n) as u8, px(r), px(g), px(b)]);
        }
    }
    out
}

// ---- the menu -----------------------------------------------------------------------------------------------

const OPEN: i32 = 1;
const STATUS: i32 = 2;
const CHECK: i32 = 3;
const SEPARATOR: i32 = 4;
const QUIT: i32 = 5;

#[derive(Clone, Copy, PartialEq, Debug)]
struct Shown {
    known: Known,
    checking: bool,
}

struct Item {
    id: i32,
    label: String,
    enabled: bool,
    separator: bool,
}

fn waiting_label(n: usize) -> String {
    if n == 1 { "1 update waiting".into() } else { format!("{n} updates waiting") }
}

fn items(s: Shown) -> Vec<Item> {
    let item = |id, label: &str, enabled| Item { id, label: label.into(), enabled, separator: false };
    let status = match (s.known.checked, s.known.waiting) {
        (0, _) if s.checking => item(STATUS, "Looking for updates", false),
        (0, _) => item(STATUS, "Not checked yet", false),
        (_, 0) => item(STATUS, "Up to date", false),
        (_, n) => item(STATUS, &waiting_label(n), true),
    };
    vec![
        item(OPEN, "Open Penjing", true),
        status,
        if s.checking { item(CHECK, "Checking …", false) } else { item(CHECK, "Check now", true) },
        Item { id: SEPARATOR, label: String::new(), enabled: true, separator: true },
        item(QUIT, "Quit", true),
    ]
}

/// The tooltip's text: the count and how long ago it was checked.
fn tooltip(s: Shown, at: i64) -> String {
    if s.known.checked == 0 {
        return if s.checking { "Looking for updates.".into() } else { "Not checked yet.".into() };
    }
    let what = match s.known.waiting {
        0 => "Up to date.".to_string(),
        1 => "1 update is waiting.".to_string(),
        n => format!("{n} updates are waiting."),
    };
    format!("{what} Checked {}.", ago(at - s.known.checked))
}

fn ago(secs: i64) -> String {
    match secs.max(0) {
        s if s < 120 => "just now".into(),
        s if s < 2 * 3600 => format!("{} minutes ago", s / 60),
        s if s < 48 * 3600 => format!("{} hours ago", s / 3600),
        s => format!("{} days ago", s / 86400),
    }
}

fn item_props(i: &Item) -> Value {
    let mut p = vec![];
    if i.separator {
        p.push(("type", Value::s("separator")));
    } else {
        p.push(("label", Value::s(i.label.clone())));
        p.push(("enabled", Value::Bool(i.enabled)));
    }
    p.push(("visible", Value::Bool(true)));
    Value::dict(p)
}

fn layout(items: &[Item], parent: i32) -> Option<Value> {
    let node = |i: &Item| Value::Struct(vec![Value::I32(i.id), item_props(i), Value::Array("v".into(), vec![])]);
    if parent != 0 {
        return items.iter().find(|i| i.id == parent).map(node);
    }
    let children = items.iter().map(|i| Value::v(node(i))).collect();
    Some(Value::Struct(vec![
        Value::I32(0),
        Value::dict(vec![("children-display", Value::s("submenu"))]),
        Value::Array("v".into(), children),
    ]))
}

// ---- the icon -----------------------------------------------------------------------------------------------

struct Tray {
    tx: Arc<Sender>,
    bus_name: String,
    shown: Shown,
    revision: u32,
    icon_name: String,
    pixmaps: Value,
    cache: Option<PathBuf>,
    cache_mtime: Option<SystemTime>,
    /// The check running now, and whether the last one failed.
    checking: Arc<AtomicBool>,
    check_failed: Arc<Mutex<Option<i64>>>,
    last_try: i64,
    first_check_at: Instant,
    quit: bool,
}

impl Tray {
    fn item_props(&self) -> Vec<(&'static str, Value)> {
        let empty_pix = || Value::Array("(iiay)".into(), vec![]);
        let tip =
            Value::Struct(vec![Value::s(""), empty_pix(), Value::s("Penjing"), Value::s(tooltip(self.shown, now()))]);
        vec![
            ("Category", Value::s("SystemServices")),
            ("Id", Value::s("penjing")),
            ("Title", Value::s("Penjing")),
            ("Status", Value::s("Active")),
            ("WindowId", Value::I32(0)),
            ("IconName", Value::s(self.icon_name.clone())),
            ("IconPixmap", self.pixmaps.clone()),
            ("OverlayIconName", Value::s("")),
            ("OverlayIconPixmap", empty_pix()),
            ("AttentionIconName", Value::s("")),
            ("AttentionIconPixmap", empty_pix()),
            ("AttentionMovieName", Value::s("")),
            ("ToolTip", tip),
            ("ItemIsMenu", Value::Bool(false)),
            ("Menu", Value::Path(MENU_PATH.into())),
        ]
    }

    fn menu_props(&self) -> Vec<(&'static str, Value)> {
        vec![
            ("Version", Value::U32(3)),
            ("TextDirection", Value::s("ltr")),
            ("Status", Value::s("normal")),
            ("IconThemePath", Value::Array("s".into(), vec![])),
        ]
    }

    fn props_of(&self, path: &str, iface: &str) -> Option<Vec<(&'static str, Value)>> {
        match (path, iface) {
            (ITEM_PATH, ITEM) => Some(self.item_props()),
            (MENU_PATH, MENU) => Some(self.menu_props()),
            _ => None,
        }
    }

    /// Reads the count again; tells the top bar when what it shows changed.
    fn refresh(&mut self) {
        if let Some(p) = &self.cache {
            let m = mtime(p);
            if m != self.cache_mtime {
                self.cache_mtime = m;
                self.shown.known = read_known(p);
            }
        }
        self.shown.checking = self.checking.load(Ordering::Acquire);
    }

    fn update(&mut self, before: Shown) {
        if self.shown == before {
            return;
        }
        self.revision += 1;
        let _ = self.tx.signal(MENU_PATH, MENU, "LayoutUpdated", vec![Value::U32(self.revision), Value::I32(0)]);
        let _ = self.tx.signal(ITEM_PATH, ITEM, "NewToolTip", vec![]);
    }

    /// Starts `penjing remind check` when the count is old (or `now_asked`), at most one at a time.
    fn maybe_check(&mut self, now_asked: bool) {
        if self.checking.load(Ordering::Acquire) {
            return;
        }
        let t = now();
        let failed_recently =
            self.check_failed.lock().map(|f| f.is_some_and(|at| t - at < RETRY_AFTER)).unwrap_or(false);
        let old = t - self.shown.known.checked >= CHECK_EVERY;
        let due = old && !failed_recently && t - self.last_try >= 60 && Instant::now() >= self.first_check_at;
        if !(now_asked || due) {
            return;
        }
        let Some(engine) = find_program("penjing", "PENJING_BIN", false) else { return };
        self.last_try = t;
        self.checking.store(true, Ordering::Release);
        let (checking, failed, tx, me) =
            (self.checking.clone(), self.check_failed.clone(), self.tx.clone(), self.bus_name.clone());
        let spawned = std::thread::Builder::new().name("check".into()).spawn(move || {
            let ok = Command::new(engine)
                .args(["remind", "check"])
                .env("PENJING_NO_PROMPT", "1")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|s| s.success());
            if let Ok(mut f) = failed.lock() {
                *f = if ok { None } else { Some(now()) };
            }
            checking.store(false, Ordering::Release);
            // Wakes the main loop at once: a call to this icon itself.
            let _ = tx.call(&me, SELF_PATH, SELF, "Refresh", vec![]);
        });
        if spawned.is_err() {
            self.checking.store(false, Ordering::Release);
        }
    }

    fn clicked(&mut self, id: i32) {
        match id {
            OPEN => open_window(None),
            STATUS if self.shown.known.waiting > 0 => open_window(Some("updates")),
            CHECK => self.maybe_check(true),
            QUIT => self.quit = true,
            _ => {}
        }
    }

    fn handle(&mut self, m: &Msg) {
        if m.kind == dbus::SIGNAL {
            // The top bar came (back): register again.
            if m.member == "NameOwnerChanged"
                && m.arg(0).and_then(Value::as_str) == Some(WATCHER)
                && m.arg(2).and_then(Value::as_str).is_some_and(|n| !n.is_empty())
            {
                register(&self.tx, &self.bus_name);
            }
            return;
        }
        if m.kind != dbus::METHOD_CALL {
            return;
        }
        let tx = self.tx.clone();
        let r = match (m.interface.as_str(), m.member.as_str()) {
            (PROPS, "GetAll") => match self.props_of(&m.path, m.arg(0).and_then(Value::as_str).unwrap_or("")) {
                Some(p) => tx.reply(m, vec![Value::dict(p)]),
                None => tx.reply(m, vec![Value::dict(vec![])]),
            },
            (PROPS, "Get") => {
                let iface = m.arg(0).and_then(Value::as_str).unwrap_or("");
                let name = m.arg(1).and_then(Value::as_str).unwrap_or("");
                match self.props_of(&m.path, iface).and_then(|p| p.into_iter().find(|(k, _)| *k == name)) {
                    Some((_, v)) => tx.reply(m, vec![Value::v(v)]),
                    None => tx.error(m, "org.freedesktop.DBus.Error.UnknownProperty", "no such property"),
                }
            }
            (PROPS, "Set") => tx.error(m, "org.freedesktop.DBus.Error.PropertyReadOnly", "read only"),
            (ITEM, "Activate" | "SecondaryActivate") if m.path == ITEM_PATH => {
                open_window(None);
                tx.reply(m, vec![])
            }
            (ITEM, "ContextMenu" | "Scroll" | "ProvideXdgActivationToken") if m.path == ITEM_PATH => {
                tx.reply(m, vec![])
            }
            (MENU, "GetLayout") if m.path == MENU_PATH => {
                let parent = m.arg(0).and_then(Value::as_i64).unwrap_or(0) as i32;
                match layout(&items(self.shown), parent) {
                    Some(l) => tx.reply(m, vec![Value::U32(self.revision), l]),
                    None => tx.error(m, "org.freedesktop.DBus.Error.InvalidArgs", "no such menu item"),
                }
            }
            (MENU, "GetGroupProperties") if m.path == MENU_PATH => {
                let all = items(self.shown);
                let ids: Vec<i64> =
                    m.arg(0).map(|a| a.items().iter().filter_map(Value::as_i64).collect()).unwrap_or_default();
                let rows = all
                    .iter()
                    .filter(|i| ids.is_empty() || ids.contains(&i64::from(i.id)))
                    .map(|i| Value::Struct(vec![Value::I32(i.id), item_props(i)]))
                    .collect();
                tx.reply(m, vec![Value::Array("(ia{sv})".into(), rows)])
            }
            (MENU, "GetProperty") if m.path == MENU_PATH => {
                let id = m.arg(0).and_then(Value::as_i64).unwrap_or(-1);
                let name = m.arg(1).and_then(Value::as_str).unwrap_or("");
                match items(self.shown)
                    .iter()
                    .find(|i| i64::from(i.id) == id)
                    .and_then(|i| item_props(i).get(name).cloned())
                {
                    Some(v) => tx.reply(m, vec![Value::v(v)]),
                    None => tx.error(m, "org.freedesktop.DBus.Error.InvalidArgs", "no such property"),
                }
            }
            (MENU, "Event") if m.path == MENU_PATH => {
                let r = tx.reply(m, vec![]);
                if m.arg(1).and_then(Value::as_str) == Some("clicked") {
                    self.clicked(m.arg(0).and_then(Value::as_i64).unwrap_or(-1) as i32);
                }
                r
            }
            (MENU, "EventGroup") if m.path == MENU_PATH => {
                let r = tx.reply(m, vec![Value::Array("i".into(), vec![])]);
                for e in m.arg(0).map(Value::items).unwrap_or_default() {
                    if e.items().get(1).and_then(Value::as_str) == Some("clicked") {
                        self.clicked(e.items().first().and_then(Value::as_i64).unwrap_or(-1) as i32);
                    }
                }
                r
            }
            (MENU, "AboutToShow") if m.path == MENU_PATH => tx.reply(m, vec![Value::Bool(false)]),
            (MENU, "AboutToShowGroup") if m.path == MENU_PATH => {
                tx.reply(m, vec![Value::Array("i".into(), vec![]), Value::Array("i".into(), vec![])])
            }
            (SELF, "Quit") => {
                self.quit = true;
                tx.reply(m, vec![])
            }
            (SELF, "Refresh") => tx.reply(m, vec![]),
            ("org.freedesktop.DBus.Introspectable", "Introspect") => tx.reply(m, vec![Value::s(introspect(&m.path))]),
            ("org.freedesktop.DBus.Peer", "Ping") => tx.reply(m, vec![]),
            ("org.freedesktop.DBus.Peer", "GetMachineId") => {
                let id = std::fs::read_to_string("/etc/machine-id").unwrap_or_default();
                tx.reply(m, vec![Value::s(id.trim())])
            }
            _ => tx.error(m, "org.freedesktop.DBus.Error.UnknownMethod", "no such method"),
        };
        if r.is_err() {
            self.quit = true; // the bus is gone
        }
    }
}

fn introspect(path: &str) -> String {
    let head = r#"<!DOCTYPE node PUBLIC "-//freedesktop//DTD D-BUS Object Introspection 1.0//EN" "http://www.freedesktop.org/standards/dbus/1.0/introspect.dtd">"#;
    let body = match path {
        ITEM_PATH => format!(
            r#"<interface name="{ITEM}"><method name="Activate"><arg type="i" direction="in"/><arg type="i" direction="in"/></method><method name="SecondaryActivate"><arg type="i" direction="in"/><arg type="i" direction="in"/></method><method name="ContextMenu"><arg type="i" direction="in"/><arg type="i" direction="in"/></method><method name="Scroll"><arg type="i" direction="in"/><arg type="s" direction="in"/></method><signal name="NewToolTip"/><signal name="NewIcon"/><signal name="NewStatus"><arg type="s"/></signal><property name="Category" type="s" access="read"/><property name="Id" type="s" access="read"/><property name="Title" type="s" access="read"/><property name="Status" type="s" access="read"/><property name="WindowId" type="i" access="read"/><property name="IconName" type="s" access="read"/><property name="IconPixmap" type="a(iiay)" access="read"/><property name="ToolTip" type="(sa(iiay)ss)" access="read"/><property name="ItemIsMenu" type="b" access="read"/><property name="Menu" type="o" access="read"/></interface>"#
        ),
        MENU_PATH => format!(
            r#"<interface name="{MENU}"><method name="GetLayout"><arg type="i" direction="in"/><arg type="i" direction="in"/><arg type="as" direction="in"/><arg type="u" direction="out"/><arg type="(ia{{sv}}av)" direction="out"/></method><method name="GetGroupProperties"><arg type="ai" direction="in"/><arg type="as" direction="in"/><arg type="a(ia{{sv}})" direction="out"/></method><method name="GetProperty"><arg type="i" direction="in"/><arg type="s" direction="in"/><arg type="v" direction="out"/></method><method name="Event"><arg type="i" direction="in"/><arg type="s" direction="in"/><arg type="v" direction="in"/><arg type="u" direction="in"/></method><method name="EventGroup"><arg type="a(isvu)" direction="in"/><arg type="ai" direction="out"/></method><method name="AboutToShow"><arg type="i" direction="in"/><arg type="b" direction="out"/></method><method name="AboutToShowGroup"><arg type="ai" direction="in"/><arg type="ai" direction="out"/><arg type="ai" direction="out"/></method><signal name="LayoutUpdated"><arg type="u"/><arg type="i"/></signal><signal name="ItemsPropertiesUpdated"><arg type="a(ia{{sv}})"/><arg type="a(ias)"/></signal><property name="Version" type="u" access="read"/><property name="TextDirection" type="s" access="read"/><property name="Status" type="s" access="read"/><property name="IconThemePath" type="as" access="read"/></interface>"#
        ),
        "/" => r#"<node name="StatusNotifierItem"/><node name="MenuBar"/>"#.to_string(),
        _ => String::new(),
    };
    format!("{head}<node>{body}</node>")
}

fn register(tx: &Sender, name: &str) {
    let _ = tx.call(WATCHER, WATCHER_PATH, WATCHER, "RegisterStatusNotifierItem", vec![Value::s(name)]);
}

/// Opens the window, or brings the open one forward (the window's own single-instance socket does that);
/// `page` asks it for a section. A process of its own: it outlives this icon.
fn open_window(page: Option<&str>) {
    let Some(cui) = find_program("penjing-cui", "PENJING_CUI_BIN", true) else {
        eprintln!("penjing-tray: penjing-cui is not installed");
        return;
    };
    let mut c = Command::new(cui);
    if let Some(p) = page {
        c.arg(format!("--page={p}"));
    }
    if std::env::var_os("PENJING_BIN").is_none()
        && let Some(e) = find_program("penjing", "PENJING_BIN", false)
    {
        c.env("PENJING_BIN", e);
    }
    use std::os::unix::process::CommandExt;
    c.process_group(0).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    if let Ok(mut child) = c.spawn() {
        // Collected when it ends, so that no finished window lingers as a zombie.
        let _ = std::thread::Builder::new().name("window".into()).spawn(move || child.wait());
    }
}

fn run(login: bool) -> i32 {
    // One icon per user.
    let lock = lock_path().and_then(|p| {
        if let Some(d) = p.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(p).ok()
    });
    let Some(lock) = lock else {
        eprintln!("penjing-tray: no place for its lock file");
        return 1;
    };
    if lock.try_lock().is_err() {
        return 0; // one runs already
    }
    let mut bus = match Bus::session() {
        Ok(b) => b,
        Err(e) => {
            eprintln!("penjing-tray: no session bus: {e}");
            return 1;
        }
    };
    if !bus.request_name(SELF).unwrap_or(false) {
        return 0;
    }
    let rule = format!(
        "type='signal',sender='org.freedesktop.DBus',interface='org.freedesktop.DBus',member='NameOwnerChanged',arg0='{WATCHER}'"
    );
    if bus.add_match(&rule).is_err() {
        return 1;
    }
    if !bus.has_owner(WATCHER).unwrap_or(false) {
        if !login {
            eprintln!(
                "penjing-tray: this desktop shows no icons in its top bar (on GNOME, the AppIndicator extension adds them)"
            );
            return 2;
        }
        // At login the top bar may come a little after this.
        let until = Instant::now() + LOGIN_WAIT;
        loop {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return 2;
            }
            match bus.next(left) {
                Ok(Some(m)) if m.member == "NameOwnerChanged" && m.arg(0).and_then(Value::as_str) == Some(WATCHER) => {
                    break;
                }
                Ok(_) => {}
                Err(_) => return 1,
            }
        }
    }
    let item_name = format!("{ITEM}-{}-1", std::process::id());
    let _ = bus.request_name(&item_name);
    let cache = cache_path();
    let known = cache.as_deref().map(read_known).unwrap_or_default();
    let mut tray = Tray {
        tx: bus.tx.clone(),
        bus_name: bus.name.clone(),
        shown: Shown { known, checking: false },
        revision: 1,
        icon_name: if icon_installed() { APP_ID.into() } else { String::new() },
        pixmaps: Value::Array(
            "(iiay)".into(),
            [24, 36, 48, 72]
                .into_iter()
                .map(|s| Value::Struct(vec![Value::I32(s as i32), Value::I32(s as i32), Value::Bytes(pixmap(s))]))
                .collect(),
        ),
        cache_mtime: cache.as_deref().and_then(mtime),
        cache,
        checking: Arc::new(AtomicBool::new(false)),
        check_failed: Arc::new(Mutex::new(None)),
        last_try: 0,
        first_check_at: Instant::now() + if login { FIRST_CHECK_AFTER } else { Duration::ZERO },
        quit: false,
    };
    register(&tray.tx, &item_name);
    let mut last_tick = Instant::now();
    while !tray.quit {
        let msg = match bus.next(TICK) {
            Ok(m) => m,
            Err(_) => break, // the session ended
        };
        let before = tray.shown;
        if let Some(m) = msg {
            tray.handle(&m);
        }
        if last_tick.elapsed() >= TICK || tray.shown.checking != tray.checking.load(Ordering::Acquire) {
            last_tick = Instant::now();
            tray.maybe_check(false);
        }
        tray.refresh();
        tray.update(before);
    }
    drop(lock);
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_menu_says_what_is_known() {
        let at = |waiting, checked| Shown { known: Known { waiting, checked }, checking: false };
        let labels = |s| items(s).into_iter().map(|i| (i.label, i.enabled)).collect::<Vec<_>>();
        assert_eq!(labels(at(3, 100))[1], ("3 updates waiting".into(), true));
        assert_eq!(labels(at(1, 100))[1], ("1 update waiting".into(), true));
        assert_eq!(labels(at(0, 100))[1], ("Up to date".into(), false));
        assert_eq!(labels(at(5, 0))[1], ("Not checked yet".into(), false));
        let busy = Shown { checking: true, ..at(2, 100) };
        assert_eq!(labels(busy)[2], ("Checking …".into(), false));
        assert_eq!(tooltip(at(2, 100), 100 + 3 * 3600), "2 updates are waiting. Checked 3 hours ago.");
        assert_eq!(tooltip(at(0, 100), 130), "Up to date. Checked just now.");
    }

    #[test]
    fn the_layout_has_the_items_under_the_root() {
        let l = layout(&items(Shown { known: Known { waiting: 2, checked: 1 }, checking: false }), 0).unwrap();
        assert_eq!(l.signature(), "(ia{sv}av)");
        assert_eq!(l.items()[2].items().len(), 5);
        assert!(layout(&items(Shown { known: Known::default(), checking: false }), 99).is_none());
    }

    #[test]
    fn the_icon_is_drawn_at_each_size() {
        for s in [24, 36, 48, 72] {
            let p = pixmap(s);
            assert_eq!(p.len(), s * s * 4);
            assert!(p.chunks(4).any(|px| px[0] > 200), "an opaque pixel at {s}");
        }
    }

    #[test]
    fn the_cache_is_read_as_remind_writes_it() {
        let dir = std::env::temp_dir().join(format!("penjing-tray-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("reminder.json");
        std::fs::write(&f, r#"{"counts":{"system":2,"flatpak":1},"checked":1700000000,"notified_count":0}"#).unwrap();
        assert_eq!(read_known(&f), Known { waiting: 3, checked: 1_700_000_000 });
        std::fs::write(&f, "not json").unwrap();
        assert_eq!(read_known(&f), Known::default());
        let _ = std::fs::remove_dir_all(dir);
    }
}
