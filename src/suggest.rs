//! Apps an agent suggests, waiting for the user: `penjing suggest LINK` (MCP's `suggest_app`) and
//! `penjing suggestions [accept ID | dismiss ID]`.
//!
//! An agent may find an app online, but installing stays the user's. So the agent gives a link and nothing else:
//! no name, no description, nothing the window would show as fact. Penjing reads the link itself, through the
//! address check (netguard.rs), drafts where updates would come from exactly as `penjing add` does, and keeps the
//! draft on a short list in the state folder. The window's Apps shows each one with the link, the source and who
//! publishes it, as the source names them; Install (`suggestions accept ID -y`) and Dismiss are the user's, and the
//! engine refuses both to an agent. The history records the suggestion and the decision.
//!
//! The list: `~/.local/state/penjing/suggestions.json`, at most `MAX_WAITING` entries, each kept `KEEP_DAYS` days.
//! A full list refuses a new suggestion rather than pushing an old one out, so an agent cannot flood it.

use crate::{apps, care, history, netguard, repos};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::io::Write;
use std::path::PathBuf;

const MAX_WAITING: usize = 10;
const KEEP_DAYS: i64 = 14;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Suggestion {
    /// The first 12 hex digits of the link's SHA-256: the same link is one suggestion.
    pub id: String,
    /// The link as the agent gave it.
    pub link: String,
    /// Who suggested it: agent, window or cli (history.rs).
    pub by: String,
    pub unix: i64,
    pub time: String,
    /// The app's name, as its source gives it.
    pub name: String,
    /// "app": a manifest to save, then install. "repository": a vendor's official signed repository.
    pub kind: String,
    /// The manifest's id, or the vendor's.
    pub app: String,
    /// Where updates would come from, in words.
    pub source: String,
    /// Who publishes it, as the source names them (a GitHub account, a web address), and their page.
    pub owner: String,
    pub owner_link: String,
    /// On this computer already: adding it only keeps it up to date.
    pub installed: bool,
    #[serde(default)]
    pub notes: Vec<String>,
    /// The drafted manifest ("app" only): what Install saves, unchanged.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub toml: String,
}

#[derive(Serialize, Deserialize, Default)]
struct List {
    #[serde(default)]
    suggestions: Vec<Suggestion>,
}

fn path() -> Option<PathBuf> {
    Some(crate::paths::state_home()?.join("penjing/suggestions.json"))
}

fn id_of(link: &str) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(link.as_bytes()).iter().take(6).map(|b| format!("{b:02x}")).collect()
}

/// The list, without suggestions past their time.
fn load() -> Vec<Suggestion> {
    let Some(p) = path() else { return vec![] };
    let l: List = std::fs::read_to_string(&p).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let cut = history::now().0 - KEEP_DAYS * 86_400;
    l.suggestions.into_iter().filter(|s| s.unix >= cut).collect()
}

/// Changes the list under a lock, so two callers never lose each other's change; written whole, then renamed.
fn change<T>(f: impl FnOnce(&mut Vec<Suggestion>) -> Result<T, String>) -> Result<T, String> {
    let p = path().ok_or("there is no state folder (HOME is not set)")?;
    let dir = p.parent().ok_or("no state folder")?;
    std::fs::create_dir_all(dir).map_err(|e| format!("cannot write {}: {e}", dir.display()))?;
    let lock = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(dir.join("suggestions.lock")).map_err(|e| e.to_string())?;
    lock.lock().map_err(|e| e.to_string())?;
    let mut l = load();
    let out = f(&mut l)?;
    let tmp = p.with_extension("json.part");
    let text = serde_json::to_string_pretty(&List { suggestions: l }).map_err(|e| e.to_string())?;
    std::fs::write(&tmp, text + "\n").and_then(|()| std::fs::rename(&tmp, &p)).map_err(|e| format!("cannot write {}: {e}", p.display()))?;
    Ok(out)
}

/// Text from a page or a release, as it may be shown: one line, no control characters, not too long.
fn clean(s: &str, max: usize) -> String {
    let one: String = s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let one = one.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() > max { format!("{}...", one.chars().take(max).collect::<String>()) } else { one }
}

/// `penjing suggest LINK`: look at the link through the address check, draft it and put it on the list.
pub fn suggest(link: &str, as_json: bool) -> Result<bool, String> {
    let link = link.trim();
    let host = netguard::https_host(link)?;
    netguard::resolve(&host)?;
    let id = id_of(link);
    let full = || format!("{MAX_WAITING} suggestions are waiting for the user already. Ask them to look at Penjing's Apps first.");
    let waiting = load();
    if waiting.len() >= MAX_WAITING && !waiting.iter().any(|s| s.id == id) {
        return Err(full());
    }
    apps::guard_network(netguard::start()?);
    let s = draft(link, &id).map_err(|e| {
        let r = netguard::refused();
        if r.is_empty() { e } else { format!("{e} (penjing did not follow: {})", r.join("; ")) }
    })?;
    change(|l| {
        l.retain(|x| x.id != s.id);
        if l.len() >= MAX_WAITING {
            return Err(full());
        }
        l.push(s.clone());
        Ok(())
    })?;
    history::note(format!("{} ({}), from {}", s.name, s.link, s.source));
    let msg = format!(
        "{} is waiting in Penjing's Apps for the user to look at. Nothing is installed until they press Install there.",
        s.name
    );
    if as_json {
        let shown = json!({"id": s.id, "name": s.name, "link": s.link, "source": s.source, "owner": s.owner, "installed": s.installed, "notes": s.notes});
        say(&json!({"suggested": shown, "message": msg}).to_string());
    } else {
        say(&format!("{msg}\nUpdates from: {}\nPublished by: {}", s.source, s.owner));
    }
    Ok(true)
}

fn say(s: &str) {
    let _ = writeln!(std::io::stdout().lock(), "{s}");
}

/// What `penjing add LINK` would offer, as a suggestion. Only what penjing can keep up to date is suggested.
fn draft(link: &str, id: &str) -> Result<Suggestion, String> {
    let (unix, time) = history::now();
    let mut notes = vec![];
    let base = |name: String, kind: &str, app: String| Suggestion {
        id: id.to_string(),
        link: link.to_string(),
        by: history::caller(),
        unix,
        time: time.clone(),
        name: clean(&name, 80),
        kind: kind.into(),
        app,
        source: String::new(),
        owner: String::new(),
        owner_link: String::new(),
        installed: false,
        notes: vec![],
        toml: String::new(),
    };
    if let Some(v) = repos::match_link(link) {
        match repos::system().ok_or_else(|| "this system has no dnf, apt or zypper".to_string()).and_then(|s| repos::resolve(&v, &s)) {
            Ok(def) => {
                let d = repos::draft(&def);
                let r = &d["repo"];
                if let Some(b) = r["blocked"].as_str() {
                    return Err(b.to_string());
                }
                if r["installed"] == json!(true) && (r["added"] == json!(true) || r["existing"].is_string()) {
                    return Err(format!("{} is installed and updates with System packages already.", v.name));
                }
                let mut s = base(v.name.clone(), "repository", v.id.clone());
                s.source = format!("{}'s official signed repository, {}", v.name, def.url);
                s.owner = format!("{} (its signing key is pinned in Penjing)", v.name);
                s.owner_link = def.url.clone();
                s.installed = r["installed"] == json!(true);
                s.notes = d["notes"].as_array().into_iter().flatten().filter_map(|n| n.as_str()).map(|n| clean(n, 400)).collect();
                return Ok(s);
            }
            Err(why) => notes.push(format!("{why}, so penjing looks for another way to keep it up to date.")),
        }
    }
    let d = apps::add(link)?;
    let o = apps::origin(&d.toml).ok_or("Penjing found no source behind this link that it can check for new versions, so there is nothing to suggest.")?;
    if apps::manifest_path(&d.id).exists() {
        return Err(format!("{} is in Penjing's list already.", o.name));
    }
    if d.toml.contains("FILL IN") {
        return Err(format!(
            "{} comes as an archive that Penjing cannot set up by itself. The user can add it with the + in Penjing's Apps, where they fill in two lines.",
            o.name
        ));
    }
    let mut s = base(o.name, "app", d.id);
    s.source = o.source;
    s.owner = o.owner;
    s.owner_link = o.owner_link;
    s.installed = d.installed;
    notes.extend(d.notes);
    s.notes = notes.iter().map(|n| clean(n, 400)).collect();
    s.toml = d.toml;
    Ok(s)
}

/// `penjing suggestions [--json]`.
pub fn list(as_json: bool) -> Result<bool, String> {
    let l = load();
    if as_json {
        say(&json!({ "suggestions": l }).to_string());
        return Ok(true);
    }
    if l.is_empty() {
        say("No app suggestions are waiting.");
        return Ok(true);
    }
    for s in &l {
        say(&format!("{}  ({}, {} suggested it, {})", s.name, s.id, s.by, s.time));
        say(&format!("    Link:         {}", s.link));
        say(&format!("    Updates from: {}", s.source));
        say(&format!("    Published by: {}", s.owner));
    }
    say("Install one: penjing suggestions accept ID. Dismiss one: penjing suggestions dismiss ID.");
    Ok(true)
}

/// What to do after Install: the app's first install runs as an update of github-release (main.rs).
pub enum Next {
    Done(bool),
    Install(String),
}

/// `penjing suggestions accept ID [-y]`: the user's. Saves exactly the manifest that was shown (no new look at the
/// link, so what is installed is what the window showed), or adds the vendor's repository.
pub fn accept(id: &str, yes: bool) -> Result<Next, String> {
    let s = load().into_iter().find(|s| s.id == id).ok_or_else(|| format!("no suggestion {id} is waiting (penjing suggestions lists them)"))?;
    let q = format!("Install {}? Updates from {}, published by {}. An agent suggested it; Penjing has not checked who made it.", s.name, s.source, s.owner);
    if !care::confirm(&q, yes, false)? {
        say("Nothing installed.");
        return Ok(Next::Done(true));
    }
    let who = if s.by == "agent" { "your agent" } else { "the command line" };
    match s.kind.as_str() {
        "app" => {
            let msg = apps::save(&s.toml, None)?;
            forget(id)?;
            history::note(format!("{} ({}), suggested by {who}: added", s.name, s.link));
            say(&msg);
            Ok(if s.installed { Next::Done(true) } else { Next::Install(s.app) })
        }
        "repository" => {
            let ok = repos::add(&s.app, true)?;
            if ok {
                forget(id)?;
                history::note(format!("{} ({}), suggested by {who}: its repository added", s.name, s.link));
            }
            Ok(Next::Done(ok))
        }
        k => Err(format!("penjing does not know a suggestion of kind {k}")),
    }
}

/// `penjing suggestions dismiss ID`: the user's. Takes it off the list; the history keeps that it was dismissed.
pub fn dismiss(id: &str) -> Result<bool, String> {
    let s = change(|l| {
        let i = l.iter().position(|s| s.id == id).ok_or_else(|| format!("no suggestion {id} is waiting"))?;
        Ok(l.remove(i))
    })?;
    history::note(format!("{} ({}): dismissed", s.name, s.link));
    say(&format!("Dismissed {}.", s.name));
    Ok(true)
}

fn forget(id: &str) -> Result<(), String> {
    change(|l| {
        l.retain(|s| s.id != id);
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_from_a_page_is_one_short_line() {
        assert_eq!(clean("Good\nApp\x1b[31m", 80), "Good App [31m");
        assert_eq!(clean(&"x".repeat(100), 10), format!("{}...", "x".repeat(10)));
        assert_eq!(id_of("https://github.com/a/b").len(), 12);
        assert_ne!(id_of("https://github.com/a/b"), id_of("https://github.com/a/c"));
    }
}
