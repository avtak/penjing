//! Care: settings (`status`, `set`) and cleanup (`clean --dry-run`, `clean`) from the care plugins
//! (PLUGINS.md, "Care plugins"). Phase 3.

use crate::{config, plugin};
use plugin::Plugin;
use serde_json::{Value, json};
use std::io::{IsTerminal, Write};

fn active(sub: &str, only: Option<&str>) -> Result<Vec<Plugin>, String> {
    if let Some(id) = only {
        let p = plugin::find(id)?;
        return if p.answers(sub) { Ok(vec![p]) } else { Err(format!("{id} does not answer `{sub}`")) };
    }
    let cfg = config::load()?;
    Ok(plugin::discover()?
        .into_iter()
        .filter(|p| !cfg.disabled.contains(&p.id) && p.answers(sub) && p.usable().is_ok())
        .collect())
}

fn out(s: String) {
    // Goes on quietly when the reader went away: a cleanup runs to its end and its history line.
    let _ = writeln!(std::io::stdout().lock(), "{s}");
}

/// Asks before a change that cannot be left to chance. `-y` is the answer when the caller already gave it. With no
/// terminal to ask on, the answer is an error, never a silent yes: a command that runs without anyone to ask (a
/// script, an agent's shell) must say it knows what it does with `-y`. `Ok(true)` goes ahead, `Ok(false)` is a no.
pub fn confirm(question: &str, yes: bool, default_yes: bool) -> Result<bool, String> {
    if yes {
        return Ok(true);
    }
    if !std::io::stdin().is_terminal() {
        return Err("there is no terminal to ask on. Run it in a terminal, or add -y".into());
    }
    eprint!("{question} {} ", if default_yes { "[Y/n]" } else { "[y/N]" });
    let mut line = String::new();
    let _ = std::io::stdin().read_line(&mut line);
    let a = line.trim();
    Ok(if default_yes {
        !a.eq_ignore_ascii_case("n")
    } else {
        a.eq_ignore_ascii_case("y") || a.eq_ignore_ascii_case("yes")
    })
}

pub fn human(b: u64) -> String {
    let u = ["B", "KB", "MB", "GB", "TB"];
    let (mut v, mut i) = (b as f64, 0);
    while v >= 1000.0 && i < u.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 { format!("{b} B") } else { format!("{v:.1} {}", u[i]) }
}

/// An `icon` file for each running app (memory) and each thing that starts at login (startup), where a menu entry
/// names one. The window draws a sign for the rest.
fn add_icons(v: &mut Value, icons: &mut crate::installed::MenuIcons) {
    for i in v.get_mut("items").and_then(Value::as_array_mut).into_iter().flatten() {
        let name = i["name"].as_str().unwrap_or("").to_string();
        let unit = i["id"].as_str().unwrap_or("").strip_prefix("svc:").map(first_word).unwrap_or_default();
        if let Some(f) = icons.find(&[&name, &unit]) {
            i["icon"] = json!(f);
        }
    }
    for s in v.get_mut("settings").and_then(Value::as_array_mut).into_iter().flatten() {
        let (id, name) = (s["id"].as_str().unwrap_or("").to_string(), s["name"].as_str().unwrap_or("").to_string());
        // An app's own autostart entry names its icon and its program; a job is known by its unit's first word.
        let entry = id.strip_prefix("app:").and_then(autostart_entry);
        let own = entry.as_ref().and_then(|e| e.icon.as_deref()).and_then(|i| icons.named(i));
        let prog = entry.as_ref().map(|e| crate::installed::exec_program(&e.exec)).unwrap_or_default();
        let prog = prog.rsplit('/').next().unwrap_or("").to_string();
        let unit = id.strip_prefix("job:").map(first_word).unwrap_or_default();
        if let Some(f) = own.or_else(|| icons.find(&[&name, &prog, &unit])) {
            s["icon"] = json!(f);
        }
    }
    icons.save();
}

/// "hermes" of "hermes-gateway.service".
fn first_word(unit: &str) -> String {
    unit.split(['-', '.', '@', '_']).next().unwrap_or("").to_string()
}

/// The autostart entry of this file name: the user's own, else the system's (an entry switched off may be only a name
/// and Hidden=true: then the system's says what it starts).
fn autostart_entry(file: &str) -> Option<crate::installed::Entry> {
    if file.contains('/') {
        return None;
    }
    let own = crate::paths::config_home()?.join("autostart");
    [own, "/etc/xdg/autostart".into()]
        .iter()
        .map(|d| d.join(file))
        .filter_map(|f| crate::installed::parse_entry(&f, &std::fs::read_to_string(&f).ok()?, &[]))
        .find(|e| !e.exec.is_empty())
}

/// `penjing care`: every setting the care plugins offer, with its value and choices.
pub fn status(as_json: bool) -> Result<bool, String> {
    let mut all = vec![];
    let mut icons = None;
    // Checks (health, backup) take seconds and have their own command: `penjing checks`.
    for p in active("status", None)?.into_iter().filter(|p| !p.checks) {
        match p.call("status", &[], false) {
            Ok(mut v) => {
                if as_json && matches!(p.id.as_str(), "memory" | "startup") {
                    add_icons(&mut v, icons.get_or_insert_with(crate::installed::MenuIcons::new));
                }
                if !as_json {
                    out(format!("\n\x1b[1m== {}\x1b[0m", p.name));
                    let rows = v["settings"].as_array().cloned().unwrap_or_default();
                    // A list (memory per app): name, size, and how to stop it.
                    if let Some(items) = v["items"].as_array() {
                        if let Some(d) = v["description"].as_str() {
                            out(format!("  {d}"));
                        }
                        for i in items {
                            out(format!(
                                "  {:<44} {:>9}   stop: penjing stop '{}'",
                                i["name"].as_str().unwrap_or(""),
                                i["bytes"].as_u64().map_or("?".into(), human),
                                i["id"].as_str().unwrap_or("")
                            ));
                        }
                        all.push(json!({"plugin": p.id, "name": p.name, "result": v}));
                        continue;
                    }
                    if rows.is_empty() {
                        out(format!("  {}", v["note"].as_str().unwrap_or("Nothing to set here.")));
                    }
                    for s in rows {
                        let val = match &s["value"] {
                            Value::String(x) => x.clone(),
                            Value::Bool(on) => (if *on { "on" } else { "off" }).to_string(),
                            x => format!("{x}{}", s["unit"].as_str().unwrap_or("")),
                        };
                        let choices = match (s["options"].as_array(), s["min"].as_u64(), s["max"].as_u64()) {
                            (Some(o), _, _) => o.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" | "),
                            (None, Some(a), Some(b)) => format!("{a} to {b}"),
                            _ if s["value"].is_boolean() => "on | off".into(),
                            _ => String::new(),
                        };
                        out(format!(
                            "  {}: {val}   ({choices})   set: penjing set {} VALUE",
                            s["name"].as_str().unwrap_or(""),
                            s["id"].as_str().unwrap_or("")
                        ));
                    }
                }
                all.push(json!({"plugin": p.id, "name": p.name, "result": v}));
            }
            Err(e) => {
                eprintln!("!! {}: {e}", p.id);
                all.push(json!({"plugin": p.id, "name": p.name, "error": e}));
            }
        }
    }
    if as_json {
        out(json!({ "plugins": all }).to_string());
    }
    Ok(true)
}

/// `penjing checks [-p ID]`: the read-only checks of the plugins marked `checks = true` (health, backup), each
/// `{id, name, state: ok|warn|bad|unknown, detail}`. Changes nothing.
pub fn checks(only: Option<&str>, as_json: bool) -> Result<bool, String> {
    let ps: Vec<Plugin> = active("status", only)?.into_iter().filter(|p| p.checks).collect();
    if let Some(id) = only
        && ps.is_empty()
    {
        return Err(format!("{id} has no checks (see: penjing plugins)"));
    }
    let mut all = vec![];
    let mut ok = true;
    for p in ps {
        match p.call("status", &[], false) {
            Ok(v) => {
                if !as_json {
                    out(format!("\n\x1b[1m== {}\x1b[0m", v["group"].as_str().unwrap_or(&p.name)));
                    if let Some(d) = v["description"].as_str() {
                        out(format!("  {d}"));
                    }
                    for c in v["checks"].as_array().into_iter().flatten() {
                        let mark = match c["state"].as_str().unwrap_or("") {
                            "ok" => "ok  ",
                            "warn" => "look",
                            "bad" => "BAD ",
                            _ => "?   ",
                        };
                        // A detail of several lines (Start-up's list) lines up under the first.
                        let detail = c["detail"].as_str().unwrap_or("").replace('\n', "\n          ");
                        out(format!("  {mark}  {}: {detail}", c["name"].as_str().unwrap_or("")));
                    }
                }
                all.push(json!({"plugin": p.id, "name": p.name, "result": v}));
            }
            Err(e) => {
                ok = false;
                eprintln!("!! {}: {e}", p.id);
                all.push(json!({"plugin": p.id, "name": p.name, "error": e}));
            }
        }
    }
    if as_json {
        out(json!({ "plugins": all }).to_string());
    }
    Ok(ok)
}

/// `penjing set SETTING VALUE`: the plugin that offers SETTING applies it.
pub fn set(setting: &str, value: &str) -> Result<bool, String> {
    for p in active("set", None)? {
        let Ok(v) = p.call("status", &[], false) else { continue };
        if v["settings"].as_array().into_iter().flatten().any(|s| s["id"] == setting) {
            return match p.call("set", &[setting, value], false) {
                Ok(r) => {
                    for n in r["notes"].as_array().into_iter().flatten().filter_map(Value::as_str) {
                        out(format!("-> {n}"));
                    }
                    Ok(true)
                }
                Err(e) => {
                    eprintln!("!! {}: {e}", p.id);
                    Ok(false)
                }
            };
        }
    }
    Err(format!("No plugin offers a setting called {setting}. See: penjing care"))
}

struct Item {
    plugin: Plugin,
    v: Value,
}

/// A row shown for information only (`"info": true`): big, but not safe to offer. Never cleaned. Fails closed: any
/// `info` that is present and not false or null (`"true"`, `1`) counts.
fn info(i: &Item) -> bool {
    is_info(&i.v)
}

fn is_info(v: &Value) -> bool {
    !matches!(v.get("info"), None | Some(Value::Null) | Some(Value::Bool(false)))
}

/// How long a prune whose size is unknown (`bytes` null: uv, pnpm) stays unticked after it ran.
const RECENT: i64 = 7 * 86_400;

/// Where the last prune of each unknown-size row is remembered: `{id: unix time}`.
fn pruned_file() -> Option<std::path::PathBuf> {
    Some(crate::paths::state_home()?.join("penjing/pruned.json"))
}

fn pruned() -> serde_json::Map<String, Value> {
    pruned_file()
        .and_then(|f| std::fs::read_to_string(f).ok())
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

fn unix_now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// A row the tool prunes by itself (size unknown) that was pruned less than a week ago: it would come back with
/// about the same "up to" size and free little again, so it is shown unticked, with when it ran.
fn mark_recent(v: &mut Value, pruned: &serde_json::Map<String, Value>, now: i64) {
    if !v["bytes"].is_null() || v["permanent"] == json!(true) {
        return;
    }
    let Some(at) = v["id"].as_str().and_then(|id| pruned.get(id)).and_then(Value::as_i64) else { return };
    let days = (now - at) / 86_400;
    if !(0..RECENT / 86_400).contains(&days) {
        return;
    }
    v["cleaned_at"] = json!(at);
    v["status"] = json!(match days {
        0 => "Cleaned today".to_string(),
        1 => "Cleaned yesterday".to_string(),
        d => format!("Cleaned {d} days ago"),
    });
    v["status_tone"] = json!("info");
}

fn dry_run(only: Option<&str>) -> Result<Vec<Item>, String> {
    let mut items = vec![];
    let (was, now) = (pruned(), unix_now());
    for p in active("clean --dry-run", only)? {
        match p.call("clean", &["--dry-run"], false) {
            Ok(v) => {
                for mut it in v["items"].as_array().cloned().unwrap_or_default() {
                    mark_recent(&mut it, &was, now);
                    items.push(Item { plugin: p.clone(), v: it });
                }
            }
            Err(e) => eprintln!("!! {}: dry run failed: {e}", p.id),
        }
    }
    Ok(items)
}

/// The names that are in the list, and those that are not any more: a row can go between the list the user ticked and
/// the clean (Claude Code removed its own old version, and the clean stopped with nothing done, 19.12.2026). Those are
/// skipped and the rest is cleaned. None left, as with a mistyped name, or a row that is only information: an error.
fn still_listed(rows: &[&Value], names: &[String]) -> Result<(Vec<String>, Vec<String>), String> {
    let (here, gone): (Vec<String>, Vec<String>) =
        names.iter().cloned().partition(|n| rows.iter().any(|v| v["id"] == json!(n)));
    if let Some(n) = here.iter().find(|n| rows.iter().any(|v| v["id"] == json!(n) && is_info(v))) {
        return Err(format!("{n}: shown for information only; penjing does not clean it"));
    }
    if here.is_empty() && !gone.is_empty() {
        return Err(format!("{}: nothing to clean by that name now. See: penjing clean --dry-run", gone.join(", ")));
    }
    Ok((here, gone))
}

/// Whether an agent may clean these names from this list. Every row with a named ID is checked, not only the first:
/// the clean takes all rows with that ID (two plugins may use the same one), so one permanent row among them refuses.
fn agent_may_clean(rows: &[&Value], names: &[String]) -> Result<(), String> {
    if names.is_empty() {
        return Err("an agent names the items it cleans".into());
    }
    for n in names {
        let same: Vec<&&Value> = rows.iter().filter(|v| v["id"] == json!(n)).collect();
        if same.is_empty() {
            return Err(format!("{n}: not in the list"));
        }
        if same.iter().any(|v| v["permanent"] != json!(false) || v["default"] == json!(false)) {
            return Err(format!(
                "{n} is the user's to clean, in Penjing's Cleanup (it cannot be undone, or it is never ticked by default)"
            ));
        }
    }
    Ok(())
}

/// `penjing clean`: always shows the dry run first. Without ITEMs it cleans everything listed except
/// what is lost for good (the Trash): that needs its name. `--dry-run` only shows.
pub fn clean(only: Option<&str>, names: &[String], dry: bool, yes: bool, as_json: bool) -> Result<bool, String> {
    let items = dry_run(only)?;
    if as_json && dry {
        let rows: Vec<Value> = items
            .iter()
            .map(|i| {
                let mut r = i.v.clone();
                r["plugin"] = json!(i.plugin.id);
                r
            })
            .collect();
        out(json!({ "items": rows }).to_string());
        return Ok(true);
    }
    let (names, gone) = still_listed(&items.iter().map(|i| &i.v).collect::<Vec<_>>(), names)?;
    let names = names.as_slice();
    for n in &gone {
        eprintln!("-> Skipped {n}: it is not in the list any more.");
        crate::history::note(format!("penjing: skipped {n}, not in the list any more"));
    }
    // An agent (penjing mcp) names what it cleans, and only items that can be had again: marked "permanent":
    // false, and not "default": false (unused packages, old kernels: the user's to choose). Checked here, on the
    // list this run cleans from, not only by the MCP server.
    if !dry && crate::history::agent() {
        let rows: Vec<&Value> = items.iter().map(|i| &i.v).collect();
        agent_may_clean(&rows, names)?;
    }
    let chosen: Vec<&Item> = items
        .iter()
        // No names: all but what is lost for good (the Trash) or off by default (unused packages, old kernels).
        // Items marked `info` (big, but not safe to offer) are never cleaned.
        .filter(|i| !info(i))
        .filter(|i| {
            if names.is_empty() {
                i.v["permanent"] != json!(true) && i.v["default"] != json!(false) && i.v["cleaned_at"].is_null()
            } else {
                names.iter().any(|n| i.v["id"] == json!(n))
            }
        })
        .collect();
    if !as_json {
        if items.is_empty() {
            out("Nothing to clean.".into());
            return Ok(true);
        }
        print_items(&items);
    }
    if dry {
        out("Nothing changed. Clean what is not marked \"only when named\": penjing clean. Name items to choose: penjing clean journal autoremove".into());
        return Ok(true);
    }
    if chosen.is_empty() {
        out("Nothing chosen. Items marked \"only when named\" go only when named: penjing clean autoremove".into());
        return Ok(true);
    }
    let ids: Vec<&str> = chosen.iter().filter_map(|i| i.v["id"].as_str()).collect();
    if !confirm(&format!("Clean {}?", ids.join(", ")), yes, false)? {
        out("-> Nothing cleaned.".into());
        return Ok(true);
    }
    let before = space();
    let (ok, done_unknown) = clean_chosen(&chosen);
    remember_pruned(&done_unknown);
    let line = freed_line(before, space());
    crate::history::note(format!("penjing: {line}"));
    out(format!("-> {line}"));
    Ok(ok)
}

/// The list as the command line shows it: size, what it is, and what goes only when it is named.
fn print_items(items: &[Item]) {
    let total: u64 = items.iter().filter(|i| !info(i)).filter_map(|i| i.v["bytes"].as_u64()).sum();
    let ticked: u64 = items
        .iter()
        .filter(|i| {
            !info(i) && i.v["permanent"] != json!(true) && i.v["default"] != json!(false) && i.v["cleaned_at"].is_null()
        })
        .filter_map(|i| i.v["bytes"].as_u64())
        .sum();
    out(format!("{:<18} {:>10}  {}", "ITEM", "SIZE", "WHAT"));
    for i in items {
        let size = i.v["bytes"].as_u64().map_or("?".into(), human);
        let mark = if info(i) {
            "  (information only; not cleaned)"
        } else if i.v["permanent"] == json!(true) {
            "  (can't undo; only when named)"
        } else if i.v["default"] == json!(false) || !i.v["cleaned_at"].is_null() {
            "  (only when named)"
        } else if i.v["root"] == json!(true) {
            "  (root)"
        } else {
            ""
        };
        out(format!(
            "{:<18} {:>10}  {}{mark}",
            i.v["id"].as_str().unwrap_or(""),
            size,
            i.v["detail"].as_str().unwrap_or("").replace('\n', " ")
        ));
        // What is yours to decide gets the plain lines too.
        if i.v["permanent"] == json!(true) || i.v["default"] == json!(false) {
            for (label, key) in [("Advice", "advice"), ("From", "from"), ("You lose", "lose"), ("Get it back", "back")]
            {
                if let Some(t) = i.v[key].as_str().filter(|t| !t.is_empty()) {
                    out(format!("{:<31}{label}: {t}", ""));
                }
            }
        }
    }
    out(format!("About {} goes without names; {} more only when named.", human(ticked), human(total - ticked)));
}

/// Cleans, one call per plugin, so a plugin can ask for the password once for all its root items. Returns whether all
/// of it worked, and the cleaned items whose size was not known before.
fn clean_chosen(chosen: &[&Item]) -> (bool, Vec<String>) {
    let mut done_unknown: Vec<String> = vec![];
    let mut ok = true;
    let mut plugins: Vec<&Plugin> = vec![];
    for i in chosen {
        if !plugins.iter().any(|p| p.id == i.plugin.id) {
            plugins.push(&i.plugin);
        }
    }
    for p in plugins {
        let ids: Vec<&str> = chosen.iter().filter(|i| i.plugin.id == p.id).filter_map(|i| i.v["id"].as_str()).collect();
        match p.call("clean", &ids, true) {
            Ok(r) => {
                for c in r["cleaned"].as_array().into_iter().flatten().filter_map(Value::as_str) {
                    out(format!("-> Cleaned: {c}"));
                    crate::history::note(format!("{}: cleaned {c}", p.id));
                    if chosen.iter().any(|i| i.plugin.id == p.id && i.v["id"] == json!(c) && i.v["bytes"].is_null()) {
                        done_unknown.push(c.to_string());
                    }
                }
                for f in r["failed"].as_array().into_iter().flatten() {
                    ok = false;
                    eprintln!("!! {}: {}", f["id"].as_str().unwrap_or("?"), f["error"].as_str().unwrap_or(""));
                    crate::history::note(format!(
                        "{}: {} failed: {}",
                        p.id,
                        f["id"].as_str().unwrap_or("?"),
                        f["error"].as_str().unwrap_or("")
                    ));
                }
            }
            Err(e) => {
                ok = false;
                eprintln!("!! {}: clean failed: {e}", p.id);
            }
        }
    }
    (ok, done_unknown)
}

fn remember_pruned(ids: &[String]) {
    let Some(f) = pruned_file() else { return };
    if ids.is_empty() {
        return;
    }
    let mut m = pruned();
    let now = unix_now();
    m.retain(|_, at| at.as_i64().is_some_and(|t| now - t < RECENT));
    for id in ids {
        m.insert(id.clone(), json!(now));
    }
    if let Some(d) = f.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let _ = std::fs::write(f, Value::Object(m).to_string());
}

/// Free space on the disks a cleanup touches (home, `/`, `/var`, each disk once) and what the Trash holds, in bytes.
/// `sync -f` first, so a copy-on-write disk (btrfs) counts what was freed now and not at its next commit.
fn space() -> (u64, u64) {
    let home = std::env::var("HOME").unwrap_or_else(|_| "/".into());
    let places = [home.as_str(), "/", "/var"];
    let _ = std::process::Command::new("sync").arg("-f").args(places).stderr(std::process::Stdio::null()).status();
    let free = std::process::Command::new("df")
        .args(["-P", "-B1"])
        .args(places)
        .stderr(std::process::Stdio::null())
        .output()
        .map_or(0, |o| disk_free(&String::from_utf8_lossy(&o.stdout)));
    let data = crate::paths::data_home().unwrap_or_else(|| std::path::PathBuf::from(&home).join(".local/share"));
    (free, tree_size(&data.join("Trash/files"), 0))
}

/// The free bytes `df -P -B1` lists, each disk (its first column) counted once.
fn disk_free(df: &str) -> u64 {
    let mut seen = std::collections::HashSet::new();
    df.lines()
        .skip(1)
        .filter_map(|l| {
            let c: Vec<&str> = l.split_whitespace().collect();
            (c.len() >= 6 && seen.insert(c[0].to_string())).then(|| c[3].parse::<u64>().ok()).flatten()
        })
        .sum()
}

/// Bytes the files under `dir` take, links not followed.
fn tree_size(dir: &std::path::Path, depth: u32) -> u64 {
    let Ok(rd) = std::fs::read_dir(dir) else { return 0 };
    rd.flatten()
        .map(|e| match e.metadata() {
            Ok(m) if m.is_dir() && depth < 64 => tree_size(&e.path(), depth + 1),
            Ok(m) if m.is_file() => m.len(),
            _ => 0,
        })
        .sum()
}

/// What a clean freed, as one line: the disk's free space before and after, and what went to the Trash instead.
fn freed_line(before: (u64, u64), after: (u64, u64)) -> String {
    const SMALL: u64 = 1 << 20;
    let freed = after.0.saturating_sub(before.0);
    let trashed = after.1.saturating_sub(before.1);
    let mut line =
        if freed >= SMALL { format!("Freed about {}.", human(freed)) } else { "Freed almost no space.".to_string() };
    if trashed >= SMALL {
        line.push_str(&format!(" {} went to the Trash: empty the Trash to free that too.", human(trashed)));
    }
    line
}

/// `penjing stop ID`: stop a running app from a care plugin's list (memory per app). Asks first on a terminal; without one it needs -y.
pub fn stop(id: &str, yes: bool) -> Result<bool, String> {
    for p in active("stop", None)? {
        let Ok(v) = p.call("status", &[], false) else { continue };
        let Some(item) = v["items"].as_array().into_iter().flatten().find(|i| i["id"] == id) else { continue };
        let name = item["name"].as_str().unwrap_or(id);
        if !confirm(&format!("Stop {name}? Unsaved work in it may be lost."), yes, false)? {
            out("-> Not stopped.".into());
            return Ok(true);
        }
        return match p.call("stop", &[id], false) {
            Ok(r) => {
                for n in r["notes"].as_array().into_iter().flatten().filter_map(Value::as_str) {
                    out(format!("-> {n}"));
                }
                Ok(true)
            }
            Err(e) => {
                eprintln!("!! {}: {e}", p.id);
                Ok(false)
            }
        };
    }
    Err(format!("Nothing running is called {id}. See: penjing care"))
}

/// `penjing files`: big files and duplicates in your home folder (plugins/files). Takes a few seconds.
pub fn files(as_json: bool) -> Result<bool, String> {
    let Some(p) = active("scan", None)?.into_iter().next() else {
        return Err("No plugin looks for big files here.".into());
    };
    let v = p.call("scan", &[], false)?;
    if as_json {
        out(v.to_string());
        return Ok(true);
    }
    let root = v["root"].as_str().unwrap_or("");
    let short = |s: &str| s.strip_prefix(root).map_or(s.to_string(), |r| format!("~{r}"));
    out(format!("Looked at {} files in {} s. Hidden folders (app data) are not looked at.", v["files"], v["seconds"]));
    out("\n\x1b[1m== Big files\x1b[0m".into());
    for b in v["big"].as_array().into_iter().flatten() {
        out(format!("  {:>9}  {}", human(b["bytes"].as_u64().unwrap_or(0)), short(b["path"].as_str().unwrap_or(""))));
    }
    out("\n\x1b[1m== Duplicates\x1b[0m".into());
    for g in v["dups"].as_array().into_iter().flatten() {
        let paths = g["paths"].as_array().cloned().unwrap_or_default();
        let each = g["bytes"].as_u64().unwrap_or(0);
        out(format!(
            "  {} copies of {}, {} could go:",
            paths.len(),
            human(each),
            human(each * (paths.len() as u64 - 1))
        ));
        for f in paths {
            out(format!("    {}", short(f["path"].as_str().unwrap_or(""))));
        }
    }
    for g in v["old"].as_array().into_iter().flatten() {
        let (id, count) = (g["id"].as_str().unwrap_or(""), g["count"].as_u64().unwrap_or(0));
        out(format!(
            "\n\x1b[1m== Old {id}\x1b[0m\n  {count} older than {} days, {}, oldest first:",
            g["days"],
            human(g["bytes"].as_u64().unwrap_or(0))
        ));
        let items = g["items"].as_array().cloned().unwrap_or_default();
        for f in &items {
            let slash = if f["folder"] == json!(true) { "/" } else { "" };
            out(format!(
                "  {:>9}  {}{slash}",
                human(f["bytes"].as_u64().unwrap_or(0)),
                short(f["path"].as_str().unwrap_or(""))
            ));
        }
        if count > items.len() as u64 {
            out(format!(
                "  and {} more. All of them to the Trash: penjing trash --old {id}",
                count - items.len() as u64
            ));
        }
    }
    out("\nMove one to the Trash: penjing trash PATH".into());
    Ok(true)
}

/// `penjing trash --old downloads|screenshots [--until TIME]`: a whole group of `penjing files` to the Trash. With the
/// list's own `until`, nothing that came later is among them.
pub fn trash_old(group: &str, until: Option<&str>, yes: bool) -> Result<bool, String> {
    if !matches!(group, "downloads" | "screenshots") {
        return Err("trash --old takes downloads or screenshots".into());
    }
    let until = match until {
        Some(u) if !u.is_empty() && u.len() < 12 && u.bytes().all(|b| b.is_ascii_digit()) => u.to_string(),
        Some(_) => return Err("--until is a time in seconds, as penjing files --json gives it".into()),
        None => unix_now().to_string(),
    };
    let Some(p) = active("trash-old", None)?.into_iter().next() else {
        return Err("No plugin moves old files to the Trash here.".into());
    };
    if !confirm(&format!("Move all {group} older than 30 days to the Trash?"), yes, false)? {
        out("-> Nothing moved.".into());
        return Ok(true);
    }
    trashed(&p.call("trash-old", &[group, &until], false)?)
}

/// `penjing trash PATH...`: move files to the Trash (they can be restored from there). Asks first on a terminal; without one it needs -y.
pub fn trash(paths: &[String], yes: bool) -> Result<bool, String> {
    if paths.is_empty() {
        return Err("trash needs one or more files: penjing trash ~/Downloads/old.iso".into());
    }
    let Some(p) = active("trash", None)?.into_iter().next() else {
        return Err("No plugin moves files to the Trash here.".into());
    };
    if !confirm(&format!("Move {} to the Trash?", paths.join(", ")), yes, false)? {
        out("-> Nothing moved.".into());
        return Ok(true);
    }
    let args: Vec<&str> = paths.iter().map(String::as_str).collect();
    trashed(&p.call("trash", &args, false)?)
}

/// Says what went to the Trash and what did not.
fn trashed(r: &Value) -> Result<bool, String> {
    let done = r["trashed"].as_array().map_or(0, Vec::len);
    for f in r["failed"].as_array().into_iter().flatten() {
        eprintln!("!! {}: {}", f["path"].as_str().unwrap_or(""), f["error"].as_str().unwrap_or(""));
    }
    if done > 0 {
        out(format!(
            "-> {done} file{} moved to the Trash. Restore from the Trash in Files if needed.",
            if done == 1 { "" } else { "s" }
        ));
    } else if r["failed"].as_array().is_none_or(Vec::is_empty) {
        out("-> Nothing to move.".into());
    }
    Ok(r["failed"].as_array().is_none_or(Vec::is_empty))
}

/// `penjing appdata`: what the hidden folders in home hold, per app (plugins/app-data). Runs `du`, so it can take a minute;
/// the plugin prints a running total on stderr.
pub fn appdata(as_json: bool) -> Result<bool, String> {
    let Some(p) = active("sizes", None)?.into_iter().next() else {
        return Err("No plugin sizes app data here.".into());
    };
    let mut v = p.call("sizes", &[], false)?;
    if as_json {
        // The icon's file for the name the menu entry gives, as for `penjing apps`.
        let mut icons = crate::installed::Ctx::new();
        for a in v["apps"].as_array_mut().into_iter().flatten() {
            if let Some(f) = a["icon_name"].as_str().filter(|n| !n.is_empty()).and_then(|n| icons.icon(n, None)) {
                a["icon"] = json!(f);
            }
        }
        icons.save();
        out(v.to_string());
        return Ok(true);
    }
    let apps = v["apps"].as_array().cloned().unwrap_or_default();
    out(format!(
        "Hidden folders in home: {} in {} folders, sized in {} s. Apps over 100 MB, biggest first:",
        human(v["total"].as_u64().unwrap_or(0)),
        v["folders"],
        v["seconds"]
    ));
    for a in &apps {
        let free = a["clearable"].as_u64().unwrap_or(0);
        let note = if free > 0 { format!("   ({} is cache)", human(free)) } else { String::new() };
        out(format!(
            "\n  {:>9}  \x1b[1m{}\x1b[0m{note}",
            human(a["bytes"].as_u64().unwrap_or(0)),
            a["name"].as_str().unwrap_or("")
        ));
        for f in a["folders"].as_array().into_iter().flatten() {
            let mark = if f["clear"] == json!(true) {
                "   clear: penjing appdata clear '".to_string() + f["id"].as_str().unwrap_or("") + "'"
            } else {
                String::new()
            };
            out(format!(
                "  {:>9}    ~/{}{mark}",
                human(f["bytes"].as_u64().unwrap_or(0)),
                f["id"].as_str().unwrap_or("")
            ));
        }
    }
    out("\nOnly caches can be cleared, and they go to the Trash. Settings and data go when the app is removed.".into());
    Ok(true)
}

/// `penjing projects`: the projects plugin's read-only map. "No link found" is not "unused".
pub fn projects(as_json: bool) -> Result<bool, String> {
    let Some(p) = active("map", None)?.into_iter().next() else { return Err("No plugin maps projects here.".into()) };
    let v = p.call("map", &[], false)?;
    if as_json {
        out(v.to_string());
        return Ok(true);
    }
    let empty = vec![];
    let projects = v["projects"].as_array().unwrap_or(&empty);
    out(format!("{} projects, looked at in {} s:", projects.len(), v["seconds"]));
    for pr in projects {
        out(format!("\n  \x1b[1m{}\x1b[0m  {}", pr["name"].as_str().unwrap_or(""), pr["path"].as_str().unwrap_or("")));
        for e in pr["envs"].as_array().into_iter().flatten() {
            let size = e["bytes"].as_u64().map(|b| format!("  {}", human(b))).unwrap_or_default();
            out(format!("    {}{size}", e["label"].as_str().unwrap_or("")));
        }
    }
    out("\nEnvironments:".into());
    for e in v["environments"].as_array().unwrap_or(&empty) {
        let by = e["used_by"].as_array().map_or(0, Vec::len) + e["users"].as_array().map_or(0, Vec::len);
        let who = if by == 0 { "no link found".to_string() } else { format!("{by} user(s)") };
        let def = if e["default"] == json!(true) { ", the default" } else { "" };
        out(format!("  {:<36} {who}{def}", e["label"].as_str().unwrap_or("")));
    }
    out("\n\"No link found\" is not \"unused\": Penjing reads project files, not what runs.".into());
    Ok(true)
}

/// `penjing appdata clear ID`: move one cache folder (`.cache/NAME`, `.var/app/APP/cache`) to the Trash.
/// The plugin refuses anything else, and refuses while the app uses it. Asks first on a terminal; without one it needs -y.
pub fn appdata_clear(id: &str, yes: bool) -> Result<bool, String> {
    let Some(p) = active("clear", None)?.into_iter().next() else {
        return Err("No plugin clears app caches here.".into());
    };
    let id = id.trim_start_matches("~/");
    if !confirm(&format!("Move the cache ~/{id} to the Trash? The app makes it again when needed."), yes, false)? {
        out("-> Nothing moved.".into());
        return Ok(true);
    }
    match p.call("clear", &[id], false) {
        Ok(r) => {
            for n in r["notes"].as_array().into_iter().flatten().filter_map(Value::as_str) {
                out(format!("-> {n}"));
            }
            Ok(true)
        }
        // A refusal (in use, not a cache): the plugin said why on stderr, and that stays the last line the window shows.
        Err(e) if e.contains("exited with") => Ok(false),
        Err(e) => {
            eprintln!("!! {}: {e}", p.id);
            Ok(false)
        }
    }
}

#[cfg(test)]
mod agent_tests {
    use super::*;

    #[test]
    fn an_agent_is_refused_when_any_row_with_the_id_is_the_users() {
        let safe = json!({"id": "cache", "permanent": false, "default": true});
        let lost = json!({"id": "cache", "permanent": true, "default": true});
        let off = json!({"id": "cache", "permanent": false, "default": false});
        let names = vec!["cache".to_string()];
        assert!(agent_may_clean(&[&safe], &names).is_ok());
        // The first row is safe, but the clean would take the second one too.
        assert!(agent_may_clean(&[&safe, &lost], &names).is_err());
        assert!(agent_may_clean(&[&safe, &off], &names).is_err());
        assert!(agent_may_clean(&[&safe], &[]).is_err());
        assert!(agent_may_clean(&[&safe], &["other".to_string()]).is_err());
    }

    #[test]
    fn a_row_that_went_by_itself_is_skipped_and_the_rest_is_cleaned() {
        let (a, vm) = (json!({"id": "a"}), json!({"id": "vm", "info": true}));
        let rows = [&a, &vm];
        let n = |v: &[&str]| v.iter().map(std::string::ToString::to_string).collect::<Vec<_>>();
        assert_eq!(still_listed(&rows, &n(&["gone", "a"])).unwrap(), (n(&["a"]), n(&["gone"])));
        assert_eq!(still_listed(&rows, &[]).unwrap(), (vec![], vec![]));
        // Never an empty list of names where some were given: that would mean "clean everything".
        assert!(still_listed(&rows, &n(&["gone"])).unwrap_err().contains("gone: nothing to clean"));
        assert!(still_listed(&rows, &n(&["a", "vm"])).unwrap_err().contains("information only"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_disk_is_counted_once() {
        let df = "Filesystem 1-blocks Used Available Capacity Mounted on\n\
                  /dev/a 100 40 60 40% /home\n/dev/a 100 40 60 40% /\n/dev/b 50 10 40 20% /var\n";
        assert_eq!(disk_free(df), 100);
        assert_eq!(disk_free(""), 0);
    }

    #[test]
    fn the_freed_line_says_what_the_disk_gained_and_what_went_to_the_trash() {
        let gb = 1u64 << 30;
        assert_eq!(freed_line((10 * gb, 0), (12 * gb, 0)), "Freed about 2.0 GB.");
        assert_eq!(freed_line((10 * gb, 0), (10 * gb, 0)), "Freed almost no space.");
        // Something else wrote meanwhile: never a negative amount.
        assert_eq!(freed_line((10 * gb, 0), (9 * gb, 0)), "Freed almost no space.");
        assert_eq!(
            freed_line((10 * gb, 0), (10 * gb, gb)),
            "Freed almost no space. 1.0 GB went to the Trash: empty the Trash to free that too."
        );
    }

    #[test]
    fn a_prune_of_unknown_size_is_unticked_for_a_week() {
        let now = 100 * 86_400;
        let mut was = serde_json::Map::new();
        was.insert("uv-cache".into(), json!(now - 2 * 86_400));
        was.insert("old".into(), json!(now - 8 * 86_400));
        was.insert("pkg-cache".into(), json!(now));
        let mut uv = json!({"id": "uv-cache", "bytes": null, "holds": 5});
        mark_recent(&mut uv, &was, now);
        assert_eq!(uv["status"], "Cleaned 2 days ago");
        assert_eq!(uv["cleaned_at"], json!(now - 2 * 86_400));
        // More than a week ago: offered as before.
        let mut old = json!({"id": "old", "bytes": null});
        mark_recent(&mut old, &was, now);
        assert!(old["cleaned_at"].is_null());
        // A known size is a real number: shown as it is, ticked as before.
        let mut pkg = json!({"id": "pkg-cache", "bytes": 1000});
        mark_recent(&mut pkg, &was, now);
        assert!(pkg["cleaned_at"].is_null());
    }
}
