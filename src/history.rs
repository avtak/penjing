//! What penjing changed, one JSON line per change, in `~/.local/state/penjing/history.jsonl`: when, who asked
//! (the window, the command line, an agent through `penjing mcp`), the command, the result, and what the plugins
//! reported (updated, cleaned, failed). Reading commands never write here. `penjing history` shows it.
//!
//! The file is the user's record, never read back to decide anything. Past 2 MB it moves to `history.1.jsonl`
//! (the one before that goes), so two files hold the last few thousand changes.

use serde_json::{Value, json};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;

const MAX_BYTES: u64 = 2 << 20;

/// What the plugins reported during this run, collected for the record.
static NOTES: Mutex<Vec<String>> = Mutex::new(Vec::new());

pub fn note(s: impl Into<String>) {
    if let Ok(mut n) = NOTES.lock() {
        n.push(s.into());
    }
}

fn path() -> Option<PathBuf> {
    Some(crate::paths::state_home()?.join("penjing/history.jsonl"))
}

/// Who asked: `PENJING_CALLER` (the window sets `window`, `penjing mcp` sets `agent`), else the command line.
pub fn caller() -> String {
    match std::env::var("PENJING_CALLER").as_deref() {
        Ok("window") => "window".into(),
        Ok("agent") => "agent".into(),
        _ => "cli".into(),
    }
}

pub(crate) fn now() -> (i64, String) {
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    let out = std::process::Command::new("date").args(["-d", &format!("@{t}"), "+%Y-%m-%d %H:%M:%S %z"]).output();
    let human = out
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| t.to_string());
    (t, human)
}

/// Marked as an agent's by `penjing mcp`: the engine refuses it what the window and the command line keep for
/// the user (mcp.rs has the list). The mark comes from the caller's environment, so it is the MCP server that is the
/// gate; an agent with a shell is unmarked and acts as the user (docs/SAFETY.md, "AI agents").
pub fn agent() -> bool {
    caller() == "agent"
}

/// A link as it may be recorded: no `user:password@`, no query or fragment (tokens travel there).
fn scrub(arg: &str) -> String {
    let Some(i) = arg.find("://") else { return arg.to_string() };
    let (scheme, rest) = (&arg[..i + 3], &arg[i + 3..]);
    let rest = rest.split(['?', '#']).next().unwrap_or("");
    let rest = match rest.find('/') {
        Some(slash) => {
            let (auth, path) = rest.split_at(slash);
            format!("{}{path}", auth.rsplit('@').next().unwrap_or(auth))
        }
        None => rest.rsplit('@').next().unwrap_or(rest).to_string(),
    };
    format!("{scheme}{rest}")
}

/// This run's id: the start line and the end line of one command share it, so a run that never ended (killed,
/// closed pipe, power cut) still shows, as "unfinished".
fn run_id() -> String {
    static ID: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    ID.get_or_init(|| format!("{}-{}", std::process::id(), now().0)).clone()
}

/// Appends one line: "started" before a change runs, then "done" or "failed".
pub fn record(command: &[String], result: &str, error: Option<&str>) {
    let Some(p) = path() else { return };
    let notes = NOTES.lock().map(|mut n| std::mem::take(&mut *n)).unwrap_or_default();
    let (unix, time) = now();
    let command: Vec<String> = command.iter().map(|a| scrub(a)).collect();
    let mut line =
        json!({"time": time, "unix": unix, "who": caller(), "command": command, "result": result, "run": run_id()});
    if !notes.is_empty() {
        line["notes"] = json!(notes);
    }
    if let Some(e) = error {
        line["error"] = json!(e);
    }
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    // One writer at a time: two penjing processes past the size limit must not both move the file aside.
    let lock =
        std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(p.with_file_name("history.lock"));
    let _guard = lock.as_ref().ok().filter(|l| l.lock().is_ok());
    if std::fs::metadata(&p).is_ok_and(|m| m.len() > MAX_BYTES) {
        let _ = std::fs::rename(&p, p.with_file_name("history.1.jsonl"));
    }
    let f = std::fs::OpenOptions::new().create(true).append(true).open(&p);
    if let Ok(mut f) = f {
        let _ = f.write_all(format!("{line}\n").as_bytes());
    }
}

/// The newest `n` changes, newest first (both files).
pub fn read(n: usize) -> Vec<Value> {
    let Some(p) = path() else { return vec![] };
    let mut lines: Vec<Value> = vec![];
    for f in [p.with_file_name("history.1.jsonl"), p] {
        if let Ok(t) = std::fs::read_to_string(&f) {
            lines.extend(t.lines().filter_map(|l| serde_json::from_str(l).ok()));
        }
    }
    // One entry per run: its last line wins; a run that only "started" never ended.
    let mut seen = std::collections::HashSet::new();
    let mut out: Vec<Value> = vec![];
    for mut l in lines.into_iter().rev() {
        if let Some(r) = l["run"].as_str().map(str::to_string)
            && !seen.insert(r)
        {
            continue;
        }
        if l["result"] == "started" {
            l["result"] = json!("unfinished");
            l["error"] =
                json!("it stopped before it could say how it ended (closed, killed, or the computer went off)");
        }
        out.push(l);
        if out.len() >= n {
            break;
        }
    }
    out
}

/// `penjing history [-n N] [--json]`.
pub fn show(n: usize, as_json: bool) -> Result<bool, String> {
    let rows = read(n);
    if as_json {
        println!("{}", json!({ "history": rows }));
        return Ok(true);
    }
    if rows.is_empty() {
        println!("Nothing changed through Penjing yet.");
        return Ok(true);
    }
    for r in rows.iter().rev() {
        let cmd: Vec<&str> = r["command"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        println!(
            "{}  {:<6}  {:<6}  penjing {}",
            r["time"].as_str().unwrap_or("?"),
            r["who"].as_str().unwrap_or("?"),
            r["result"].as_str().unwrap_or("?"),
            cmd.join(" ")
        );
        for n in r["notes"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            println!("      {n}");
        }
        if let Some(e) = r["error"].as_str() {
            println!("      error: {e}");
        }
    }
    Ok(true)
}

/// Whether a command line changes the system (and so goes into the history). Reading never does.
pub fn changes(cmd: &str, rest: &[String], dry_run: bool, known: bool, write: bool) -> bool {
    let first = rest.first().map(String::as_str);
    match cmd {
        "update" | "set" | "stop" | "trash" | "enable" | "disable" | "setup-source" | "save-app" => true,
        "clean" | "uninstall" => !dry_run,
        "get" | "go-back" => first.is_some(),
        "packages" => matches!(first, Some("install" | "go-back")),
        "repo" => matches!(first, Some("add" | "remove" | "off" | "on")),
        "appdata" => first == Some("clear"),
        "setup" => first == Some("save") || (first == Some("restore") && !dry_run),
        "coverage" => known,
        // The reminders' own check changes nothing and is never recorded; the switch is the user's change.
        "remind" => matches!(first, Some("on" | "off")),
        "add" => write,
        // An agent's suggestion, and the user's decision on it.
        "suggest" => true,
        "suggestions" => matches!(first, Some("accept" | "dismiss")),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_changes_are_recorded() {
        let s = |v: &[&str]| v.iter().map(std::string::ToString::to_string).collect::<Vec<_>>();
        assert!(changes("update", &[], false, false, false));
        assert!(!changes("clean", &[], true, false, false));
        assert!(changes("uninstall", &s(&["system:cowsay"]), false, false, false));
        assert!(!changes("uninstall", &s(&["system:cowsay"]), true, false, false));
        assert!(!changes("apps", &[], false, false, false));
        assert!(changes("clean", &s(&["journal"]), false, false, false));
        assert!(!changes("check", &[], false, false, false));
        assert!(!changes("get", &[], false, false, false) && changes("get", &s(&["brave"]), false, false, false));
        assert!(!changes("go-back", &[], false, false, false));
        assert!(changes("go-back", &s(&["antigravity"]), false, false, false));
        assert!(!changes("repo", &s(&["list"]), false, false, false));
        assert!(changes("repo", &s(&["add", "anydesk"]), false, false, false));
        assert!(!changes("setup", &s(&["restore", "f"]), true, false, false));
        assert!(changes("coverage", &[], false, true, false));
        assert!(!changes("remind", &[], false, false, false));
        assert!(!changes("remind", &s(&["status"]), false, false, false));
        assert!(changes("remind", &s(&["on"]), false, false, false));
        assert!(changes("remind", &s(&["off"]), false, false, false));
        assert!(!changes("add", &s(&["https://x"]), false, false, false));
        assert!(changes("suggest", &s(&["https://x"]), false, false, false));
        assert!(!changes("suggestions", &[], false, false, false));
        assert!(changes("suggestions", &s(&["accept", "ab12"]), false, false, false));
        assert!(changes("suggestions", &s(&["dismiss", "ab12"]), false, false, false));
    }

    #[test]
    fn links_lose_their_secrets() {
        assert_eq!(scrub("https://user:pw@example.com/a/b?token=x#f"), "https://example.com/a/b");
        assert_eq!(scrub("https://tok@github.com"), "https://github.com");
        assert_eq!(scrub("flatpak"), "flatpak");
    }

    #[test]
    fn a_record_is_written_and_read_back() {
        let dir = std::env::temp_dir().join(format!("penjing-history-{}", std::process::id()));
        // SAFETY: this test alone reads XDG_STATE_HOME in this process's history functions; others do not call them.
        unsafe { std::env::set_var("XDG_STATE_HOME", &dir) };
        // A run that never ended, from an earlier process: only its start line.
        std::fs::create_dir_all(dir.join("penjing")).unwrap();
        std::fs::write(
            dir.join("penjing/history.jsonl"),
            "{\"command\":[\"update\"],\"result\":\"started\",\"run\":\"1-1\",\"time\":\"t\",\"who\":\"cli\"}\n",
        )
        .unwrap();
        // This process: started, a note, then done, is one entry.
        record(&["clean".into(), "journal".into()], "started", None);
        note("system-clean: cleaned journal");
        record(&["clean".into(), "journal".into()], "done", None);
        let rows = read(10);
        assert_eq!(rows.len(), 2, "{rows:?}");
        assert_eq!(rows[0]["result"], "done");
        assert_eq!(rows[0]["notes"][0], "system-clean: cleaned journal");
        assert_eq!(rows[1]["result"], "unfinished");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
