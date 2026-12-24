//! Update reminders: `penjing remind` checks quietly and, if updates are waiting, sends one desktop notification.
//! A systemd user timer runs it daily (data/systemd/); `penjing remind on` and `off` switch the timer.
//!
//! It never asks for a password and never changes the system: the check runs with `PENJING_NO_PROMPT=1` (the
//! system plugin then skips the refresh that needs root and uses what PackageKit knows), plugins get no stdin and
//! their messages are dropped. A source that cannot answer keeps its last known count. Nothing goes in the history.
//!
//! When reminders are on (`[reminders] on = true` in config.toml, set by `remind on`), it also looks, at most once a
//! day, whether a newer Penjing exists: one request to GitHub's public API for the latest release, no token.

use crate::{config, info, last_check, paths, plugin};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub const TIMER: &str = "penjing-remind.timer";
const RELEASES: &str = "https://api.github.com/repos/avtak/penjing/releases/latest";
const RELEASES_PAGE: &str = "https://github.com/avtak/penjing/releases/";
const APP_ID: &str = "app.penjing.Penjing";
/// The newest Penjing is looked up at most this often (a little under a day, so a daily timer always does).
const VERSION_EVERY: i64 = 20 * 3600;
/// The same count is not announced twice within this time (a manual run after the timer's).
const SAME_COUNT_FOR: i64 = 12 * 3600;

// ---- what is remembered -------------------------------------------------------------------------------------

#[derive(Default, Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct State {
    /// Updates waiting per source at the last check that could ask that source.
    pub counts: BTreeMap<String, usize>,
    pub checked: i64,
    pub notified_count: usize,
    pub notified_at: i64,
    pub latest: Option<Latest>,
}

#[derive(Default, Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Latest {
    pub version: String,
    pub url: String,
    /// When GitHub was last asked (even if it did not answer): the next ask is a day later.
    pub asked: i64,
    /// The version a notification already named.
    pub notified: String,
}

fn state_path() -> Option<PathBuf> {
    Some(paths::state_home()?.join("penjing/reminder.json"))
}

pub fn load_state() -> State {
    state_path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

fn save_state(s: &State) {
    let Some(p) = state_path() else { return };
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let tmp = p.with_extension(format!("{}.tmp", std::process::id()));
    if std::fs::write(&tmp, serde_json::to_string(s).unwrap_or_default()).is_ok() {
        let _ = std::fs::rename(&tmp, &p);
    }
}

/// Reads what is remembered, changes it and writes it back, with nobody else in between: the reminder, the top bar icon
/// and a check in the window write the same file. Returns what is remembered now.
fn change(f: impl FnOnce(&mut State)) -> State {
    let lock = state_path().and_then(|p| {
        let _ = p.parent().map(std::fs::create_dir_all);
        std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(p.with_extension("lock")).ok()
    });
    // Held only for this moment, so waiting is short. Without a lock (a read-only home) it goes on as before.
    let _held = lock.as_ref().map(std::fs::File::lock);
    let mut st = load_state();
    f(&mut st);
    save_state(&st);
    st
}

/// The counts of a quiet check that began at `began`. A full check that ended since then knows better.
fn note_counts(st: &mut State, counts: BTreeMap<String, usize>, began: i64) {
    if st.checked <= began {
        st.counts = counts;
        st.checked = now();
    }
    if st.counts.values().sum::<usize>() == 0 {
        st.notified_count = 0; // the next updates are new ones
    }
}

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

// ---- pure parts ---------------------------------------------------------------------------------------------

/// Updates in one `check` answer that a button would install: not the ones whose order is unknown, and not those
/// that cannot be installed yet (`held`).
pub fn count_updates(check: &Value) -> usize {
    check["updates"].as_array().map_or(0, |u| u.iter().filter(|r| r["unsure"] != json!(true)).count())
}

/// "0.2.0", "v0.2.0" or "0.2.0-rc1" as numbers; None when it is not a version.
pub fn parse_version(s: &str) -> Option<(u64, u64, u64)> {
    let core = s.trim().trim_start_matches('v').split(['-', '+']).next()?;
    let mut it = core.split('.').map(str::parse::<u64>);
    let v = (it.next()?.ok()?, it.next()?.ok()?, it.next().unwrap_or(Ok(0)).ok()?);
    it.next().is_none().then_some(v)
}

pub fn is_newer(latest: &str, current: &str) -> bool {
    matches!((parse_version(latest), parse_version(current)), (Some(l), Some(c)) if l > c)
}

/// GitHub's "latest release" answer: its version and page. Drafts and pre-releases are never the latest, but a
/// reply that says so is refused all the same; the page must be a release page of this project.
pub fn parse_release(body: &str) -> Option<(String, String)> {
    let v: Value = serde_json::from_str(body).ok()?;
    if v["draft"] == json!(true) || v["prerelease"] == json!(true) {
        return None;
    }
    let tag = v["tag_name"].as_str()?.trim_start_matches('v').to_string();
    parse_version(&tag)?;
    let url = v["html_url"]
        .as_str()
        .filter(|u| u.starts_with(RELEASES_PAGE) && !u.chars().any(|c| c.is_whitespace() || c.is_control()))?;
    Some((tag, url.to_string()))
}

#[derive(Debug, PartialEq, Eq)]
pub struct Note {
    pub title: String,
    pub body: String,
    /// The newer Penjing this names, so it is named once.
    pub names_version: Option<String>,
}

pub fn waiting_title(n: usize) -> String {
    if n == 1 { "1 update is waiting".into() } else { format!("{n} updates are waiting") }
}

/// What to say, if anything. `waiting`: the updates now; `newer`: a newer Penjing not named yet. `tray`: Penjing's
/// icon runs in the top bar and shows the count already, so only more updates than last said are worth a
/// notification, once.
pub fn plan(st: &State, waiting: usize, newer: Option<&str>, now: i64, tray: bool) -> Option<Note> {
    let names_version = newer.map(str::to_string);
    let version_line = newer.map(|v| format!("Penjing {v} is out."));
    if waiting > 0 {
        let said = if tray {
            waiting <= st.notified_count
        } else {
            st.notified_count == waiting && now - st.notified_at < SAME_COUNT_FOR
        };
        if said && newer.is_none() {
            return None;
        }
        if said {
            return Some(Note {
                title: format!("Penjing {} is out", newer.unwrap_or_default()),
                body: "See what is new, then update Penjing the way you installed it.".into(),
                names_version,
            });
        }
        let mut body = String::from("Open Penjing to see them. Nothing is installed until you press Update.");
        if let Some(l) = version_line {
            body = format!("{body} {l}");
        }
        return Some(Note { title: waiting_title(waiting), body, names_version });
    }
    let v = newer?;
    Some(Note {
        title: format!("Penjing {v} is out"),
        body: "See what is new, then update Penjing the way you installed it.".into(),
        names_version,
    })
}

/// The newer version to name now: GitHub's latest is newer than this Penjing, and no notification said so yet.
pub fn unannounced(st: &State, current: &str) -> Option<String> {
    let l = st.latest.as_ref()?;
    (is_newer(&l.version, current) && l.notified != l.version).then(|| l.version.clone())
}

// ---- the quiet check ----------------------------------------------------------------------------------------

/// Checks every source that is on, quietly, and returns the counts: a source that cannot answer keeps its last
/// known count; one that is gone or off is dropped.
fn check_counts(old: &BTreeMap<String, usize>) -> Result<BTreeMap<String, usize>, String> {
    plugin::set_quiet(true);
    let cfg = config::load()?;
    let mut out = BTreeMap::new();
    let mut answers = vec![];
    let began = last_check::now();
    for p in plugin::discover()? {
        // A source with its own button (firmware) is never counted; one that cannot check cannot be counted.
        if cfg.disabled.contains(&p.id)
            || p.manual
            || p.kind != "packages"
            || !p.answers("check")
            || p.usable().is_err()
        {
            continue;
        }
        match p.call("check", &[], false) {
            Ok(mut v) => {
                out.insert(p.id.clone(), count_updates(&v));
                info::add_pages(&p.id, &mut v);
                answers.push(json!({"plugin": p.id, "name": p.name, "manual": p.manual, "result": v}));
            }
            Err(_) => {
                if let Some(n) = old.get(&p.id) {
                    out.insert(p.id.clone(), *n);
                }
            }
        }
    }
    last_check::keep_some(&answers, began); // the window opens with them
    Ok(out)
}

/// The latest release from GitHub, https only. None when it does not answer or the answer is not a release.
fn fetch_latest() -> Option<(String, String)> {
    let o = Command::new("curl")
        .args([
            "-fsSL",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "-m",
            "20",
            "-A",
            "penjing",
            "-H",
            "Accept: application/vnd.github+json",
            RELEASES,
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()
        .filter(|o| o.status.success())?;
    parse_release(&String::from_utf8_lossy(&o.stdout[..o.stdout.len().min(1 << 20)]))
}

// ---- the notification ---------------------------------------------------------------------------------------

fn on_path(c: &str) -> bool {
    plugin::on_path(c)
}

/// `notify-send` args. With a notify-send that knows actions, a click on the notification (the default action)
/// is reported on stdout, and `remind` then opens Penjing; otherwise the desktop-entry hint lets the desktop
/// open the app itself.
pub fn notify_args(title: &str, body: &str, actions: bool) -> Vec<String> {
    let mut a: Vec<String> = [
        "--app-name=Penjing",
        &format!("--icon={APP_ID}"),
        &format!("--hint=string:desktop-entry:{APP_ID}"),
        "--category=update",
        "--urgency=low",
    ]
    .iter()
    .map(std::string::ToString::to_string)
    .collect();
    if actions {
        a.push("--action=default=Open Penjing".into());
        a.push("--wait".into());
    }
    a.push("--".into());
    a.push(title.into());
    a.push(body.into());
    a
}

fn notify_send_has_actions() -> bool {
    Command::new("notify-send")
        .arg("--help")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains("--action"))
}

/// What the desktop's notification server says it can do.
#[derive(Debug, PartialEq, Eq)]
enum Server {
    /// No server answers: nothing can be shown. `notify-send --wait` would then wait for ever for a click that cannot
    /// come (libnotify, Fedora 45 VM, 24.11.2026: "Failed to show notification", then no exit).
    Missing,
    /// It shows notifications but has no buttons (actions): a click cannot be reported, so nothing waits for one.
    Plain,
    Actions,
    /// No gdbus to ask: as before, notify-send decides.
    Unknown,
}

/// `gdbus call ... GetCapabilities` prints e.g. `(['actions', 'body', 'persistence'],)`.
fn caps_have_actions(out: &str) -> bool {
    out.contains("'actions'")
}

fn server() -> Server {
    if !on_path("gdbus") {
        return Server::Unknown;
    }
    let o = Command::new("gdbus")
        .args([
            "call",
            "--session",
            "--timeout",
            "5",
            "--dest",
            "org.freedesktop.Notifications",
            "--object-path",
            "/org/freedesktop/Notifications",
        ])
        .args(["--method", "org.freedesktop.Notifications.GetCapabilities"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output();
    match o {
        Ok(o) if o.status.success() => {
            if caps_have_actions(&String::from_utf8_lossy(&o.stdout)) {
                Server::Actions
            } else {
                Server::Plain
            }
        }
        Ok(_) => Server::Missing,
        Err(_) => Server::Unknown,
    }
}

/// The arguments for `systemd-run` that start the window as a service of its own, in the user's systemd. A window
/// started as a child of the reminder service would be ended with it (the service is a oneshot) and would inherit its
/// `NoNewPrivileges`, which keeps the window from asking for the password through polkit.
pub fn window_run_args(cui: &Path, engine: &Path, env_set: &[&str]) -> Vec<String> {
    let mut a: Vec<String> =
        ["--user", "--collect", "--quiet", "--description=Penjing, opened from a reminder"].map(String::from).to_vec();
    a.push(format!("--setenv=PENJING_BIN={}", engine.display()));
    // The window needs to know which screen to open on; the user's systemd may not have it.
    a.extend(env_set.iter().map(|v| format!("--setenv={v}")));
    a.push("--".into());
    a.push(cui.display().to_string());
    a
}

/// Opens the window: `penjing-cui` next to this binary, started by the user's systemd so that it lives on after
/// this short-lived service ends; else the desktop's launcher for Penjing.
fn open_window() {
    let quiet = |c: &mut Command| {
        c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
    };
    if let Some(exe) = paths::self_exe()
        && let Some(cui) = exe.parent().map(|d| d.join("penjing-cui")).filter(|p| p.is_file())
    {
        let env_set: Vec<&str> = ["DISPLAY", "WAYLAND_DISPLAY", "XAUTHORITY"]
            .into_iter()
            .filter(|v| std::env::var_os(v).is_some())
            .collect();
        if on_path("systemd-run") && quiet(Command::new("systemd-run").args(window_run_args(&cui, &exe, &env_set))) {
            return;
        }
    }
    if on_path("gtk-launch") && quiet(Command::new("gtk-launch").arg(APP_ID)) {
        return;
    }
    if let Some(exe) = paths::self_exe()
        && let Some(cui) = exe.parent().map(|d| d.join("penjing-cui")).filter(|p| p.is_file())
    {
        let _ = Command::new(cui).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
    }
}

/// How long a notification is waited on for a click (the timer's service stays up that long, at most).
const WAIT_FOR_CLICK: std::time::Duration = std::time::Duration::from_secs(300);

/// Shows the notification. True when the desktop took it.
fn notify(n: &Note) -> bool {
    let server = server();
    if server == Server::Missing {
        return false;
    }
    if on_path("notify-send") {
        let actions = server != Server::Plain && notify_send_has_actions();
        let child = Command::new("notify-send")
            .args(notify_args(&n.title, &n.body, actions))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn();
        let Ok(mut child) = child else { return false };
        if !actions {
            return child.wait().is_ok_and(|s| s.success());
        }
        // Waits for a click, but not for ever: the process is ended after a few minutes.
        let start = std::time::Instant::now();
        let status = loop {
            match child.try_wait() {
                Ok(Some(s)) => break Some(s),
                Ok(None) if start.elapsed() < WAIT_FOR_CLICK => {
                    std::thread::sleep(std::time::Duration::from_millis(250));
                }
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    break None;
                }
            }
        };
        let mut out = String::new();
        if let Some(mut o) = child.stdout.take() {
            let _ = std::io::Read::read_to_string(&mut o, &mut out);
        }
        if out.lines().any(|l| l.trim() == "default") {
            open_window();
        }
        return status.is_none_or(|s| s.success());
    }
    // No notify-send: the freedesktop API through gdbus. The hint lets the desktop open Penjing on a click.
    if on_path("gdbus") {
        let hints = format!("{{'desktop-entry': <'{APP_ID}'>, 'category': <'update'>}}");
        return Command::new("gdbus")
            .args([
                "call",
                "--session",
                "--timeout",
                "5",
                "--dest",
                "org.freedesktop.Notifications",
                "--object-path",
                "/org/freedesktop/Notifications",
            ])
            .args([
                "--method",
                "org.freedesktop.Notifications.Notify",
                "Penjing",
                "0",
                APP_ID,
                &n.title,
                &n.body,
                "[]",
                &hints,
                "-1",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
    }
    false
}

// ---- penjing remind -----------------------------------------------------------------------------------------

/// `penjing remind`: the quiet check, the version look (only when reminders are on), and at most one notification.
pub fn run() -> Result<bool, String> {
    let before = load_state();
    let t = now();
    let counts = check_counts(&before.counts)?;
    let mut latest = None;
    if config::load()?.reminders.on
        && before.latest.as_ref().is_none_or(|l| t - l.asked >= VERSION_EVERY || l.asked > t)
    {
        let mut l = before.latest.unwrap_or_default();
        l.asked = t;
        if let Some((version, url)) = fetch_latest() {
            (l.version, l.url) = (version, url);
        }
        latest = Some(l);
    }
    // Saved before the notification: it waits minutes for a click, and the user may update everything meanwhile.
    let st = change(|st| {
        note_counts(st, counts, t);
        if latest.is_some() {
            st.latest = latest;
        }
    });
    let waiting: usize = st.counts.values().sum();
    let newer = unannounced(&st, env!("CARGO_PKG_VERSION"));
    if let Some(note) = plan(&st, waiting, newer.as_deref(), t, tray_running())
        && notify(&note)
    {
        change(|st| {
            if waiting > 0 && st.counts.values().sum::<usize>() > 0 {
                (st.notified_count, st.notified_at) = (waiting, t);
            }
            if let (Some(v), Some(l)) = (&note.names_version, st.latest.as_mut()) {
                l.notified = v.clone();
            }
        });
    }
    println!(
        "{}",
        if waiting == 0 { "Nothing is waiting.".to_string() } else { format!("{}.", waiting_title(waiting)) }
    );
    Ok(true)
}

/// `penjing remind check`: the quiet check alone, for Penjing's top bar icon. No notification, no network.
pub fn check_only() -> Result<bool, String> {
    let t = now();
    let counts = check_counts(&load_state().counts)?;
    let waiting: usize = change(|st| note_counts(st, counts, t)).counts.values().sum();
    println!(
        "{}",
        if waiting == 0 { "Nothing is waiting.".to_string() } else { format!("{}.", waiting_title(waiting)) }
    );
    Ok(true)
}

/// What a `penjing check` found, kept as the reminder's count too, so that the top bar icon shows what the window
/// shows. `found`: per source that counts (on, not firmware, a package source), its updates, or None when it could
/// not answer (it keeps its last count). `all`: every source was asked (no -p): then this is a full check.
pub fn note_check(found: &[(String, Option<usize>)], all: bool) {
    change(|st| {
        let old = std::mem::take(&mut st.counts);
        if !all {
            st.counts = old.clone();
        }
        for (id, n) in found {
            match n.or_else(|| old.get(id).copied()) {
                Some(n) => st.counts.insert(id.clone(), n),
                None => st.counts.remove(id),
            };
        }
        if all {
            st.checked = now();
        }
        if st.counts.values().sum::<usize>() == 0 {
            st.notified_count = 0;
        }
    });
}

/// Where Penjing's top bar icon keeps its lock while it runs (penjing-tray reads the same path).
fn tray_lock_path() -> Option<PathBuf> {
    match std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|p| p.is_absolute() && p.is_dir()) {
        Some(d) => Some(d.join("penjing-tray.lock")),
        None => Some(paths::state_home()?.join("penjing/tray.lock")),
    }
}

/// Penjing's icon runs in the top bar: its lock is held.
pub fn tray_running() -> bool {
    let Some(f) = tray_lock_path().and_then(|p| std::fs::File::open(p).ok()) else { return false };
    matches!(f.try_lock_shared(), Err(std::fs::TryLockError::WouldBlock))
}

// ---- the timer ----------------------------------------------------------------------------------------------

#[derive(Debug, PartialEq, Eq, Default)]
pub struct Timer {
    /// The timer file is installed and a user manager answers.
    pub available: bool,
    pub enabled: bool,
    /// Why it is not available, in a sentence.
    pub why: String,
}

/// `systemctl --user show` lines as a Timer.
pub fn parse_timer(show: &str) -> Timer {
    let get =
        |k: &str| show.lines().find_map(|l| l.strip_prefix(k).and_then(|r| r.strip_prefix('='))).unwrap_or("").trim();
    match get("LoadState") {
        "loaded" => Timer { available: true, enabled: get("UnitFileState") == "enabled", why: String::new() },
        "not-found" => Timer {
            why: "the timer file is not installed (install Penjing with install.sh or a package)".into(),
            ..Timer::default()
        },
        _ => Timer { why: "this session has no user services (systemd --user)".into(), ..Timer::default() },
    }
}

pub fn timer_state() -> Timer {
    if !on_path("systemctl") {
        return Timer { why: "systemctl is not installed".into(), ..Timer::default() };
    }
    let o = Command::new("systemctl")
        .args(["--user", "show", TIMER, "-p", "LoadState", "-p", "UnitFileState"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output();
    match o {
        Ok(o) if o.status.success() => parse_timer(&String::from_utf8_lossy(&o.stdout)),
        _ => Timer { why: "this session has no user services (systemd --user)".into(), ..Timer::default() },
    }
}

/// `penjing remind on|off`: the user's switch. Reads the timer again afterwards.
pub fn switch(on: bool) -> Result<bool, String> {
    let before = timer_state();
    if !before.available {
        return Err(format!("reminders are not available: {}", before.why));
    }
    let verb = if on { "enable" } else { "disable" };
    let o = Command::new("systemctl")
        .args(["--user", verb, "--now", TIMER])
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("could not run systemctl: {e}"))?;
    if !o.status.success() {
        let err = String::from_utf8_lossy(&o.stderr);
        return Err(format!("systemctl {verb} {TIMER} failed: {}", err.lines().next().unwrap_or("").trim()));
    }
    let after = timer_state();
    if after.enabled != on {
        return Err(format!("the timer is still {}", if after.enabled { "on" } else { "off" }));
    }
    config::set_reminders(on)?;
    println!(
        "Update reminders are {}.",
        if on { "on: Penjing looks once a day and tells you when updates are waiting" } else { "off" }
    );
    Ok(true)
}

/// `penjing remind status [--json]`: the switch, what was last known, and the newest Penjing last seen. No network.
pub fn status(as_json: bool) -> Result<bool, String> {
    let t = timer_state();
    let st = load_state();
    let cfg = config::load()?;
    let current = env!("CARGO_PKG_VERSION");
    let on = t.enabled;
    let waiting: usize = st.counts.values().sum();
    let latest = st
        .latest
        .as_ref()
        .filter(|l| !l.version.is_empty())
        .map(|l| json!({"version": l.version, "url": l.url, "newer": is_newer(&l.version, current)}));
    if as_json {
        println!(
            "{}",
            json!({"available": t.available, "on": on, "why": t.why, "configured": cfg.reminders.on, "current": current,
                   "waiting": if st.checked > 0 { json!(waiting) } else { Value::Null }, "checked": st.checked, "latest": latest})
        );
    } else if !t.available {
        println!("Update reminders are not available here: {}.", t.why);
    } else {
        println!("Update reminders: {}.", if on { "on" } else { "off" });
        if let Some(l) = &latest {
            println!(
                "Newest Penjing last seen: {}{}",
                l["version"].as_str().unwrap_or("?"),
                if l["newer"] == json!(true) { " (newer than this one)" } else { "" }
            );
        }
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_click_is_waited_for_only_when_the_server_has_buttons() {
        assert!(caps_have_actions("(['actions', 'body', 'body-markup', 'persistence'],)"));
        assert!(!caps_have_actions("(['body', 'body-markup'],)"));
        assert!(!caps_have_actions("(['body', 'x-actions-icons'],)"), "only the capability itself counts");
        assert!(!caps_have_actions(""));
    }

    #[test]
    fn counts_what_a_button_would_install() {
        let v = json!({"updates": [{"id": "a"}, {"id": "b", "unsure": true}, {"id": "c", "unsure": false}], "held": [{"name": "x"}]});
        assert_eq!(count_updates(&v), 2);
        assert_eq!(count_updates(&json!({})), 0);
    }

    #[test]
    fn versions_compare_as_numbers() {
        assert_eq!(parse_version("v0.2.0"), Some((0, 2, 0)));
        assert_eq!(parse_version("0.10"), Some((0, 10, 0)));
        assert_eq!(parse_version("1.0.0-rc1"), Some((1, 0, 0)));
        assert_eq!(parse_version("latest"), None);
        assert_eq!(parse_version("1.2.3.4"), None);
        assert!(is_newer("0.10.0", "0.9.9"));
        assert!(is_newer("v0.1.1", "0.1.0"));
        assert!(!is_newer("0.1.0", "0.1.0"));
        assert!(!is_newer("0.0.9", "0.1.0"));
        assert!(!is_newer("nonsense", "0.1.0"));
    }

    #[test]
    fn a_release_answer_is_read_carefully() {
        let ok = r#"{"tag_name":"v0.2.0","html_url":"https://github.com/avtak/penjing/releases/tag/v0.2.0","draft":false,"prerelease":false}"#;
        assert_eq!(
            parse_release(ok),
            Some(("0.2.0".into(), "https://github.com/avtak/penjing/releases/tag/v0.2.0".into()))
        );
        assert_eq!(parse_release(&ok.replace("false,\"prerelease\":false", "true,\"prerelease\":false")), None);
        assert_eq!(
            parse_release(&ok.replace("github.com/avtak", "example.com/evil")),
            None,
            "another place is never shown"
        );
        assert_eq!(parse_release(&ok.replace("v0.2.0\",\"html", "soon\",\"html")), None);
        assert_eq!(parse_release("<html>rate limited</html>"), None);
        assert_eq!(parse_release(r#"{"message":"Not Found"}"#), None);
    }

    #[test]
    fn says_what_is_waiting_once() {
        let mut st = State::default();
        let n = plan(&st, 5, None, 1000, false).unwrap();
        assert_eq!(n.title, "5 updates are waiting");
        assert!(n.body.contains("Nothing is installed until you press Update"));
        assert_eq!(plan(&st, 1, None, 1000, false).unwrap().title, "1 update is waiting");
        assert!(plan(&st, 0, None, 1000, false).is_none(), "nothing waiting, nothing to say");
        // The same count a few hours later is not said again; a day later it is, and so is a different count.
        (st.notified_count, st.notified_at) = (5, 1000);
        assert!(plan(&st, 5, None, 1000 + 3600, false).is_none());
        assert!(plan(&st, 5, None, 1000 + 86_400, false).is_some());
        assert!(plan(&st, 6, None, 1000 + 3600, false).is_some());
    }

    #[test]
    fn with_the_icon_only_more_updates_are_said() {
        let mut st = State::default();
        assert!(plan(&st, 3, None, 1000, true).is_some(), "the first count is said");
        (st.notified_count, st.notified_at) = (3, 1000);
        assert!(
            plan(&st, 3, None, 1000 + 86_400 * 3, true).is_none(),
            "the icon shows it: not said again, even days later"
        );
        assert!(plan(&st, 2, None, 1000, true).is_none(), "fewer is not news");
        assert_eq!(plan(&st, 4, None, 1000, true).unwrap().title, "4 updates are waiting");
        let v = plan(&st, 3, Some("0.2.0"), 1000, true).unwrap();
        assert_eq!((v.title.as_str(), v.names_version.as_deref()), ("Penjing 0.2.0 is out", Some("0.2.0")));
    }

    #[test]
    fn a_newer_penjing_is_named_once() {
        let mut st = State {
            latest: Some(Latest { version: "0.2.0".into(), url: "u".into(), ..Latest::default() }),
            ..State::default()
        };
        assert_eq!(unannounced(&st, "0.1.0").as_deref(), Some("0.2.0"));
        assert_eq!(unannounced(&st, "0.2.0"), None);
        let with_updates = plan(&st, 3, Some("0.2.0"), 0, false).unwrap();
        assert!(
            with_updates.body.ends_with("Penjing 0.2.0 is out.")
                && with_updates.names_version.as_deref() == Some("0.2.0")
        );
        let alone = plan(&st, 0, Some("0.2.0"), 0, false).unwrap();
        assert_eq!(alone.title, "Penjing 0.2.0 is out");
        st.latest.as_mut().unwrap().notified = "0.2.0".into();
        assert_eq!(unannounced(&st, "0.1.0"), None, "said once");
    }

    #[test]
    fn the_timer_is_read_from_systemd() {
        assert_eq!(
            parse_timer("LoadState=loaded\nUnitFileState=enabled\n"),
            Timer { available: true, enabled: true, why: String::new() }
        );
        assert!(!parse_timer("LoadState=loaded\nUnitFileState=disabled\n").enabled);
        assert!(!parse_timer("LoadState=not-found\nUnitFileState=\n").available);
        assert!(parse_timer("LoadState=not-found\n").why.contains("not installed"));
        assert!(!parse_timer("").available);
    }

    #[test]
    fn the_notification_has_a_default_action_when_it_can() {
        let a = notify_args("5 updates are waiting", "Open Penjing.", true);
        assert!(a.contains(&"--action=default=Open Penjing".to_string()) && a.contains(&"--wait".to_string()));
        assert!(a.iter().any(|x| x == "--hint=string:desktop-entry:app.penjing.Penjing"));
        let n = a.len();
        assert_eq!(
            &a[n - 3..],
            ["--", "5 updates are waiting", "Open Penjing."],
            "a title that starts with - cannot be an option"
        );
        assert!(!notify_args("t", "b", false).iter().any(|x| x == "--wait"));
    }

    #[test]
    fn the_window_is_started_by_the_users_systemd_and_not_as_a_child() {
        let a = window_run_args(Path::new("/usr/bin/penjing-cui"), Path::new("/usr/bin/penjing"), &["DISPLAY"]);
        assert!(a.contains(&"--user".to_string()) && a.contains(&"--collect".to_string()));
        assert!(
            a.contains(&"--setenv=PENJING_BIN=/usr/bin/penjing".to_string())
                && a.contains(&"--setenv=DISPLAY".to_string())
        );
        assert_eq!(&a[a.len() - 2..], ["--", "/usr/bin/penjing-cui"]);
    }

    #[test]
    fn what_is_remembered_survives_a_round_trip() {
        let mut st = State::default();
        st.counts.insert("system".into(), 3);
        st.latest = Some(Latest {
            version: "0.2.0".into(),
            url: "https://github.com/avtak/penjing/releases/tag/v0.2.0".into(),
            asked: 5,
            notified: String::new(),
        });
        let back: State = serde_json::from_str(&serde_json::to_string(&st).unwrap()).unwrap();
        assert_eq!(back, st);
        assert_eq!(serde_json::from_str::<State>("{}").unwrap(), State::default());
    }
}
