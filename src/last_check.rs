//! The answer of the last full check, kept in the state folder, so that the window opens at once with it
//! (`penjing check --last --json`) instead of after every source has answered (24 seconds on the laptop of 20.12.2026).
//!
//! It says when it was made, and whether it is old: more than most of a day, or made before something changed here.
//! Then the window shows it all the same and checks again.

use crate::paths;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// A little under a day, as the daily reminder: who opens the window every morning gets a check every morning.
const OLD_AFTER: i64 = 20 * 3600 * 1000;

/// Now, in milliseconds: a check starts right after an update ends, often in the same second.
pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

fn file() -> Option<PathBuf> {
    Some(paths::state_home()?.join("penjing/last-check.json"))
}

fn read(f: &Path) -> Option<Value> {
    let v: Value = serde_json::from_str(&std::fs::read_to_string(f).ok()?).ok()?;
    (v["began"].is_i64() && v["plugins"].is_array()).then_some(v)
}

/// Written whole beside it and moved into place: a reader never sees half of it.
fn write(f: &Path, v: &Value) {
    let tmp = f.with_extension(format!("{}.tmp", std::process::id()));
    let _ = f.parent().map(std::fs::create_dir_all);
    if std::fs::write(&tmp, v.to_string()).and_then(|()| std::fs::rename(&tmp, f)).is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
}

/// The lock two checks that end together take turns with; released when it is dropped.
fn hold(f: &Path) -> Option<std::fs::File> {
    let _ = f.parent().map(std::fs::create_dir_all);
    let l = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(f.with_extension("lock")).ok()?;
    l.lock().ok()?;
    Some(l)
}

/// A check of every source ended: `plugins` as `check --json` prints them. `began`: when it began, as a change made
/// while it ran may not be in it.
pub fn keep(plugins: &[Value], began: i64) {
    if let Some(f) = file() {
        let _held = hold(&f);
        write(
            &f,
            &json!({"began": began, "checked": began / 1000, "version": env!("CARGO_PKG_VERSION"), "plugins": plugins}),
        );
    }
}

/// A check of some sources only, or the quiet one of the reminder and the top bar icon: their answers take the place
/// of the old ones. The time stays that of the last full check. A source that failed keeps its last answer. `began`: when
/// this check began: a full one that began later knows better, and stays.
pub fn keep_some(plugins: &[Value], began: i64) {
    let Some(f) = file() else { return };
    let _held = hold(&f);
    let Some(mut v) = read(&f) else { return };
    if v["began"].as_i64().is_some_and(|b| b > began) {
        return;
    }
    if let Some(rows) = v["plugins"].as_array_mut() {
        for p in plugins.iter().filter(|p| p["error"].is_null()) {
            if let Some(old) = rows.iter_mut().find(|r| r["plugin"] == p["plugin"]) {
                *old = p.clone();
            }
        }
    }
    write(&f, &v);
}

/// `penjing check --last --json`: the kept answer with `checked` (seconds) and `old`, or no answer (`checked` 0).
pub fn last() -> Value {
    let Some(mut v) = file().and_then(|f| read(&f)) else { return json!({"plugins": [], "checked": 0, "old": true}) };
    let began = v["began"].as_i64().unwrap_or(0);
    let changed = changed_since().into_iter().filter_map(|p| modified(&p)).max();
    v["old"] = json!(is_old(began, now(), changed) || v["version"] != env!("CARGO_PKG_VERSION"));
    // Only in an answer an older Penjing kept: this one's own list may name a new build of the same version.
    if v["version"] != env!("CARGO_PKG_VERSION") {
        drop_own_done(&mut v, env!("CARGO_PKG_VERSION"));
    }
    v
}

/// Penjing's own update is done once this program is that version or newer. A check made before it still lists it,
/// and the window would offer it until the new check ends.
fn drop_own_done(v: &mut Value, own: &str) {
    let Some(own) = numbers(own) else { return };
    for p in v["plugins"].as_array_mut().into_iter().flatten().filter(|p| p["plugin"] == "system") {
        if let Some(rows) = p["result"]["updates"].as_array_mut() {
            rows.retain(|u| u["id"] != "penjing" || u["available"].as_str().and_then(numbers).is_none_or(|a| a > own));
        }
    }
}

/// "1:0.3.11-2.fc45" -> [0, 3, 11]: the version without its epoch and release. None when it is not one.
fn numbers(v: &str) -> Option<Vec<u64>> {
    let v = v.split_once(':').map_or(v, |(_, rest)| rest);
    v.split(['-', '~', '+']).next()?.split('.').map(|n| n.parse().ok()).collect()
}

/// All in milliseconds. A clock that was set back makes it old too.
fn is_old(checked: i64, now: i64, changed: Option<i64>) -> bool {
    checked > now || now - checked > OLD_AFTER || changed.is_some_and(|c| c >= checked)
}

fn modified(p: &Path) -> Option<i64> {
    let t = std::fs::metadata(p).ok()?.modified().ok()?;
    Some(t.duration_since(UNIX_EPOCH).ok()?.as_millis() as i64)
}

/// What changes when packages do, whoever changed them, and when penjing did something or its settings changed.
fn changed_since() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = [
        "/usr/lib/sysimage/rpm/rpmdb.sqlite",
        "/usr/lib/sysimage/rpm/rpmdb.sqlite-wal",
        "/var/lib/rpm/rpmdb.sqlite",
        "/var/lib/dpkg/status",
        "/var/lib/pacman/local",
        "/var/lib/flatpak/.changed",
    ]
    .map(PathBuf::from)
    .to_vec();
    v.extend(paths::data_home().map(|d| d.join("flatpak/.changed")));
    v.extend(paths::state_home().map(|d| d.join("penjing/history.jsonl")));
    if let Some(c) = paths::config_home().map(|d| d.join("penjing")) {
        v.push(c.join("config.toml"));
        v.push(c.join("apps"));
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kept_answer_grows_old_with_time_and_with_a_change() {
        let now = 1_000_000_000_000;
        assert!(!is_old(now - 60, now, None) && !is_old(now - 3600, now, Some(now - 3601)), "nothing since");
        assert!(is_old(now - OLD_AFTER - 1, now, None), "yesterday's");
        assert!(is_old(now - 3600, now, Some(now - 10)), "something was installed since");
        assert!(is_old(now - 3600, now, Some(now - 3600)), "in the same moment: look again");
        assert!(is_old(now + 500, now, None), "from the future: the clock was set");
    }

    #[test]
    fn a_damaged_file_is_no_answer() {
        let f = std::env::temp_dir().join(format!("penjing-last-{}.json", std::process::id()));
        for bad in ["", "{", "[]", "{\"began\":\"x\",\"plugins\":[]}", "{\"began\":5}"] {
            std::fs::write(&f, bad).unwrap();
            assert!(read(&f).is_none(), "{bad}");
        }
        write(&f, &json!({"began": 5, "plugins": []}));
        assert!(read(&f).is_some());
        std::fs::remove_file(&f).unwrap();
    }

    #[test]
    fn penjings_own_update_goes_once_it_is_done() {
        let kept = |available: &str, own: &str| {
            let mut v = json!({"plugins": [
                {"plugin": "system", "result": {"updates": [{"id": "firefox", "available": "1"}, {"id": "penjing", "available": available}]}},
                {"plugin": "npm", "result": {"updates": [{"id": "penjing", "available": "0.1.0"}]}}]});
            drop_own_done(&mut v, own);
            let ids = |i: usize| v["plugins"][i]["result"]["updates"].as_array().unwrap().len();
            assert_eq!(ids(1), 1, "another source's penjing stays");
            ids(0) == 2
        };
        assert!(!kept("0.3.11-2.fc45", "0.3.11"), "installed now");
        assert!(!kept("1:0.3.11-2.fc45", "0.3.12"), "newer installed");
        assert!(!kept("0.3.11-1", "0.3.11"), "a deb");
        assert!(kept("0.3.11-2.fc45", "0.3.10"), "still to do");
        assert!(kept("0.3.11-2.fc45", "0.3.9"), "older than one before");
        assert!(kept("not a version", "0.3.11"), "unknown: kept");
    }
}
