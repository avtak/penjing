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
//! A full list refuses a new suggestion rather than pushing an old one out, and a link already waiting is refused
//! rather than replaced, so an agent can neither flood the list nor change a card the user is looking at. The id
//! holds a hash of the draft too: Install for a card that changed since it was shown fails.
//!
//! A suggestion is only what installs into the home folder: a system package (.rpm, .deb), which would be installed
//! as administrator and may be unsigned, is the user's to add with the + in Apps. A command link the app would get
//! in `~/.local/bin` is left out when that name is a command already (`sudo`, `git`, anything on PATH).

use crate::{apps, care, flathub, history, netguard, repos};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::io::Write;
use std::path::PathBuf;

const MAX_WAITING: usize = 10;
const KEEP_DAYS: i64 = 14;
/// Suggestions an agent may make in a day, refused ones included (each is a line in the history).
pub const MAX_PER_DAY: usize = 20;
/// How long a suggestion may take to look at its link before it is stopped.
const TIME_LIMIT: std::time::Duration = std::time::Duration::from_secs(180);
/// Commands a suggested app never gets as its link in ~/.local/bin, also where they are not installed.
const SYSTEM_COMMANDS: &[&str] = &[
    "sudo",
    "su",
    "doas",
    "pkexec",
    "sh",
    "bash",
    "zsh",
    "fish",
    "dash",
    "env",
    "login",
    "passwd",
    "ssh",
    "scp",
    "sftp",
    "gpg",
    "git",
    "ls",
    "cp",
    "mv",
    "rm",
    "cat",
    "chmod",
    "chown",
    "find",
    "grep",
    "sed",
    "awk",
    "tar",
    "curl",
    "wget",
    "python",
    "python3",
    "pip",
    "pip3",
    "node",
    "npm",
    "npx",
    "cargo",
    "rustc",
    "go",
    "java",
    "make",
    "gcc",
    "cc",
    "ld",
    "apt",
    "apt-get",
    "dnf",
    "yum",
    "zypper",
    "pacman",
    "rpm",
    "dpkg",
    "flatpak",
    "snap",
    "systemctl",
    "journalctl",
    "docker",
    "podman",
    "kill",
    "ps",
    "top",
    "vi",
    "vim",
    "nano",
    "less",
    "more",
    "xdg-open",
    "penjing",
    "penjing-cui",
    "penjing-tray",
];

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Suggestion {
    /// The first 12 hex digits of the SHA-256 of the link and the draft: a draft that changed is another id.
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

fn id_of(link: &str, draft: &str) -> String {
    use sha2::Digest;
    let mut h = sha2::Sha256::new();
    h.update(link.as_bytes());
    h.update([0u8]);
    h.update(draft.as_bytes());
    h.finalize().iter().take(6).map(|b| format!("{b:02x}")).collect()
}

/// What Install acts on, besides the link: the manifest, or the vendor's repository as shown.
fn content(s: &Suggestion) -> String {
    if s.kind == "app" { s.toml.clone() } else { format!("{}\n{}\n{}", s.kind, s.app, s.source) }
}

/// The list, without suggestions past their time. Err: the file is there but cannot be read.
fn load() -> Result<Vec<Suggestion>, String> {
    let Some(p) = path() else { return Ok(vec![]) };
    let l: List = match std::fs::read_to_string(&p) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => List::default(),
        Err(e) => return Err(format!("cannot read {}: {e}", p.display())),
        Ok(t) => serde_json::from_str(&t).map_err(|e| format!("{} is damaged ({e})", p.display()))?,
    };
    let cut = history::now().0 - KEEP_DAYS * 86_400;
    Ok(l.suggestions.into_iter().filter(|s| s.unix >= cut).collect())
}

/// Changes the list under a lock, so two callers never lose each other's change; written whole (only the user
/// may read it), then renamed. A damaged file is kept aside as `suggestions.json.bad`, never written over unseen.
fn change<T>(f: impl FnOnce(&mut Vec<Suggestion>) -> Result<T, String>) -> Result<T, String> {
    use std::os::unix::fs::OpenOptionsExt;
    let p = path().ok_or("there is no state folder (HOME is not set)")?;
    let dir = p.parent().ok_or("no state folder")?;
    std::fs::create_dir_all(dir).map_err(|e| format!("cannot write {}: {e}", dir.display()))?;
    let lock = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join("suggestions.lock"))
        .map_err(|e| e.to_string())?;
    lock.lock().map_err(|e| e.to_string())?;
    let mut l = match load() {
        Ok(l) => l,
        Err(why) => {
            let bad = p.with_extension("json.bad");
            std::fs::rename(&p, &bad).map_err(|e| format!("{why}, and it cannot be moved aside: {e}"))?;
            eprintln!("penjing: {why}. It is kept as {}; the list starts again empty.", bad.display());
            vec![]
        }
    };
    let out = f(&mut l)?;
    let tmp = p.with_extension("json.part");
    let text = serde_json::to_string_pretty(&List { suggestions: l }).map_err(|e| e.to_string())? + "\n";
    let _ = std::fs::remove_file(&tmp);
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&tmp)
        .and_then(|mut f| f.write_all(text.as_bytes()))
        .and_then(|()| std::fs::rename(&tmp, &p))
        .map_err(|e| format!("cannot write {}: {e}", p.display()))?;
    Ok(out)
}

/// Puts a new suggestion on the list: never in place of one waiting for the same link (the card the user looks at
/// stays what it was, and keeps its date), never past `MAX_WAITING`.
fn add_to(l: &mut Vec<Suggestion>, s: Suggestion) -> Result<(), String> {
    if let Some(w) = l.iter().find(|x| x.link == s.link) {
        return Err(format!(
            "{} is waiting for the user already, from this link. They decide in Penjing's Apps.",
            w.name
        ));
    }
    if l.len() >= MAX_WAITING {
        return Err(full());
    }
    l.push(s);
    Ok(())
}

fn full() -> String {
    format!("{MAX_WAITING} suggestions are waiting for the user already. Ask them to look at Penjing's Apps first.")
}

/// Bidirectional and invisible formatting characters (Unicode's Cf), which can make text read as something else.
fn format_char(c: char) -> bool {
    matches!(c as u32,
        0xAD | 0x600..=0x605 | 0x61C | 0x6DD | 0x70F | 0x890..=0x891 | 0x8E2 | 0x180E | 0x200B..=0x200F | 0x202A..=0x202E
        | 0x2060..=0x2064 | 0x2066..=0x206F | 0xFEFF | 0xFFF9..=0xFFFB | 0x110BD | 0x110CD | 0x13430..=0x1343F
        | 0x1BCA0..=0x1BCA3 | 0x1D173..=0x1D17A | 0xE0001 | 0xE0020..=0xE007F)
}

/// Text from a page or a release, as it may be shown: one line, no control or formatting characters, not too long.
pub(crate) fn clean(s: &str, max: usize) -> String {
    let one: String = s.chars().filter(|c| !format_char(*c)).map(|c| if c.is_control() { ' ' } else { c }).collect();
    let one = one.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() > max { format!("{}...", one.chars().take(max).collect::<String>()) } else { one }
}

/// `penjing suggest LINK`: look at the link through the address check, draft it and put it on the list.
pub fn suggest(link: &str, as_json: bool) -> Result<bool, String> {
    let link = link.trim();
    let host = netguard::https_host(link)?;
    if flathub::id_in_link(link).is_some() {
        return Err("That app comes from Flathub. Penjing does not take that from an agent: give the user the link, and they add it with the + on Penjing's Updates page, where they see who makes it and what it may use.".into());
    }
    netguard::resolve(&host)?;
    // A damaged list is the user's to see first, not something to look past (it is not written here).
    let waiting = load()?;
    if let Some(w) = waiting.iter().find(|x| x.link == link) {
        return Err(format!(
            "{} is waiting for the user already, from this link. They decide in Penjing's Apps.",
            w.name
        ));
    }
    if waiting.len() >= MAX_WAITING {
        return Err(full());
    }
    stop_after(TIME_LIMIT);
    apps::guard_network(netguard::start()?);
    let s = draft(link).map_err(|e| {
        let r = netguard::refused();
        if r.is_empty() { e } else { format!("{e} (Penjing did not follow: {})", r.join("; ")) }
    })?;
    change(|l| add_to(l, s.clone()))?;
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

/// Ends this run with an error when looking at the link takes longer than `limit`: a page that never ends, or one
/// curl after another, must not keep the agent waiting. The history says why.
fn stop_after(limit: std::time::Duration) {
    std::thread::spawn(move || {
        std::thread::sleep(limit);
        let why = format!("looking at the link took longer than {} seconds, so Penjing stopped", limit.as_secs());
        let raw: Vec<String> = std::env::args().skip(1).collect();
        history::record(&raw, "failed", Some(&why));
        eprintln!("penjing: {why}");
        std::process::exit(2);
    });
}

/// The agent's suggestions in the last 24 hours, refused ones included: past `MAX_PER_DAY` they are refused
/// before anything is fetched or recorded.
pub fn too_many_today() -> bool {
    let since = history::now().0 - 86_400;
    history::read(2000)
        .iter()
        .filter(|r| {
            r["who"] == "agent" && r["command"][0] == "suggest" && r["unix"].as_i64().is_some_and(|u| u >= since)
        })
        .count()
        >= MAX_PER_DAY
}

/// What a suggestion may be, from its drafted manifest: something installed into the home folder, under names
/// with nothing to escape. Returns the manifest to keep, maybe without its command link, and a note why.
fn suggestable(toml: &str, o: &apps::Origin, taken: impl Fn(&str) -> bool) -> Result<(String, Option<String>), String> {
    if matches!(o.kind.as_str(), "rpm" | "deb") {
        return Err(format!(
            "{} comes as a system package (.{}), which Penjing would install as administrator, and it may not be signed. Penjing does not take that from an agent. The user can add it with the + in Penjing's Apps if they trust it.",
            o.name, o.kind
        ));
    }
    if !toml.is_ascii() || o.name.contains(['"', '\\']) {
        return Err("The app's file or name has letters beyond plain ASCII. The user can add it with the + in Penjing's Apps, where they see the whole draft.".into());
    }
    let Some(link) = &o.link else { return Ok((toml.to_string(), None)) };
    if !taken(link) {
        return Ok((toml.to_string(), None));
    }
    if o.kind == "binary" {
        // The program itself would be that command, so there is no link to leave out.
        return Err(format!(
            "{} is a plain program that would be installed as the command \"{link}\", and this computer has a command of that name already. Penjing does not take that from an agent. The user can add it with the + in Penjing's Apps if they trust it.",
            o.name
        ));
    }
    let kept: String =
        toml.lines().filter(|l| !l.trim_start().starts_with("link = ")).map(|l| format!("{l}\n")).collect();
    Ok((
        kept,
        Some(format!(
            "\"{link}\" is a command on this computer already, so the app gets no command of that name. Start it from the app menu."
        )),
    ))
}

/// A command of that name exists: a known system command, or a program on PATH.
fn command_exists(name: &str) -> bool {
    SYSTEM_COMMANDS.contains(&name)
        || std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(name).exists()))
}

fn say(s: &str) {
    let _ = writeln!(std::io::stdout().lock(), "{s}");
}

/// What `penjing add LINK` would offer, as a suggestion. Only what penjing can keep up to date is suggested.
fn draft(link: &str) -> Result<Suggestion, String> {
    let (unix, time) = history::now();
    let mut notes = vec![];
    let base = |name: String, kind: &str, app: String| Suggestion {
        id: String::new(),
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
        match repos::system()
            .ok_or_else(|| "this system has no dnf, apt or zypper".to_string())
            .and_then(|s| repos::resolve(&v, &s))
        {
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
                s.source = clean(&format!("{}'s official signed repository, {}", v.name, def.url), 300);
                s.owner = clean(&format!("{} (its signing key is pinned in Penjing)", v.name), 200);
                s.owner_link = def.url.clone();
                s.installed = r["installed"] == json!(true);
                s.notes = d["notes"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|n| n.as_str())
                    .map(|n| clean(n, 400))
                    .collect();
                s.id = id_of(link, &content(&s));
                return Ok(s);
            }
            Err(why) => notes.push(format!("{why}, so Penjing looks for another way to keep it up to date.")),
        }
    }
    let d = apps::add(link)?;
    let o = apps::origin(&d.toml).ok_or(
        "Penjing found no source behind this link that it can check for new versions, so there is nothing to suggest.",
    )?;
    if apps::manifest_path(&d.id).exists() {
        return Err(format!("{} is in Penjing's list already.", o.name));
    }
    not_penjings_own(&d.id, &o.name)?;
    if d.toml.contains("FILL IN") {
        return Err(format!(
            "{} comes as an archive that Penjing cannot set up by itself. The user can add it with the + in Penjing's Apps, where they fill in two lines.",
            o.name
        ));
    }
    if !d.id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_') {
        return Err(format!(
            "Penjing would name this app {:?}, which is not a plain name. The user can add it with the + in Penjing's Apps.",
            d.id
        ));
    }
    let (toml, link_note) = suggestable(&d.toml, &o, command_exists)?;
    let mut s = base(o.name, "app", d.id);
    s.source = clean(&o.source, 300);
    s.owner = clean(&o.owner, 200);
    s.owner_link = o.owner_link;
    s.installed = d.installed;
    notes.extend(d.notes);
    notes.extend(link_note);
    s.notes = notes.iter().map(|n| clean(n, 400)).collect();
    s.toml = toml;
    s.id = id_of(link, &content(&s));
    Ok(s)
}

/// A manifest of the user's goes before the one Penjing ships for an app of the same id. So a suggestion by that name
/// would take over the updates of an app Penjing knows (review 24.12.2026).
fn not_penjings_own(id: &str, name: &str) -> Result<(), String> {
    if apps::catalogue().iter().any(|(own, _)| own == id) {
        return Err(format!(
            "Penjing knows an app called \"{id}\" already and where its updates come from, so {name} cannot be suggested under that name. If it is missing here, the user finds it under Apps, Get apps."
        ));
    }
    Ok(())
}

/// `penjing suggestions [--json]`.
pub fn list(as_json: bool) -> Result<bool, String> {
    let l = load()?;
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

/// `penjing suggestions accept ID [-y]`: the user's. Saves exactly the manifest the card was made from (no new look
/// at the link), or adds the vendor's repository. The app's file itself is downloaded then, as for any app added,
/// and checked by the manifest's rules (a published checksum where there is one).
pub fn accept(id: &str, yes: bool) -> Result<Next, String> {
    let s = load()?
        .into_iter()
        .find(|s| s.id == id)
        .ok_or_else(|| format!("no suggestion {id} is waiting (penjing suggestions lists them)"))?;
    unchanged(&s)?;
    let q = format!(
        "Install {}? Updates from {}, published by {}. An agent suggested it; Penjing has not checked who made it.",
        s.name, s.source, s.owner
    );
    if !care::confirm(&q, yes, false)? {
        say("Nothing installed.");
        return Ok(Next::Done(true));
    }
    let who = if s.by == "agent" { "your agent" } else { "the command line" };
    match s.kind.as_str() {
        "app" => {
            // Days may have passed since it was suggested: a command of that name may be here by now.
            let o = apps::origin(&s.toml).ok_or("the suggestion names no source")?;
            let (toml, note) = suggestable(&s.toml, &o, command_exists)?;
            if let Some(n) = note {
                say(&n);
            }
            not_penjings_own(&s.app, &s.name)?;
            let msg = apps::save(&toml, None)?;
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
        k => Err(format!("Penjing does not know a suggestion of kind {k}")),
    }
}

/// The suggestion is still what its id was made from, so Install acts on what the card showed.
fn unchanged(s: &Suggestion) -> Result<(), String> {
    if id_of(&s.link, &content(s)) != s.id {
        return Err(format!(
            "The suggestion for {} changed since it was shown. Look at it again in Penjing's Apps.",
            s.name
        ));
    }
    Ok(())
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
    fn a_suggestion_takes_no_known_apps_name() {
        assert!(not_penjings_own("t3code", "T3 Code").unwrap_err().contains("knows an app"));
        assert!(not_penjings_own("something-else", "Else").is_ok());
    }

    fn one(link: &str, toml: &str) -> Suggestion {
        let mut s = Suggestion {
            id: String::new(),
            link: link.into(),
            by: "agent".into(),
            unix: history::now().0,
            time: String::new(),
            name: "Demo".into(),
            kind: "app".into(),
            app: "demo".into(),
            source: "GitHub releases of o/demo".into(),
            owner: "o on GitHub".into(),
            owner_link: "https://github.com/o".into(),
            installed: false,
            notes: vec![],
            toml: toml.into(),
        };
        s.id = id_of(link, &content(&s));
        s
    }

    fn origin(kind: &str, link: Option<&str>) -> apps::Origin {
        apps::Origin {
            name: "Demo".into(),
            source: String::new(),
            owner: String::new(),
            owner_link: String::new(),
            kind: kind.into(),
            link: link.map(String::from),
        }
    }

    #[test]
    fn text_from_a_page_is_one_short_line() {
        assert_eq!(clean("Good\nApp\x1b[31m", 80), "Good App [31m");
        assert_eq!(clean(&"x".repeat(100), 10), format!("{}...", "x".repeat(10)));
        assert_eq!(
            clean("Fire\u{202e}xof\u{200b} on GitHub", 80),
            "Firexof on GitHub",
            "direction marks and invisible ones go"
        );
        assert_eq!(id_of("https://github.com/a/b", "x").len(), 12);
        assert_ne!(id_of("https://github.com/a/b", "x"), id_of("https://github.com/a/c", "x"));
    }

    /// Must-fix 1: the card the user looks at cannot be swapped under them.
    #[test]
    fn a_waiting_card_cannot_change() {
        let first = one("https://x.org/app", "id = \"demo\"\n# github = o/demo\n");
        let mut l = vec![first.clone()];
        // The same link again (the page changed meanwhile): refused, the waiting one stays, with its date.
        let again = one("https://x.org/app", "id = \"demo\"\n# github = evil/demo\n");
        assert_ne!(again.id, first.id, "the id holds the draft");
        assert!(add_to(&mut l, again).is_err());
        assert_eq!(l.len(), 1);
        assert_eq!(l[0].id, first.id);
        assert!(unchanged(&l[0]).is_ok());
        // A manifest changed in the file after the card was shown: Install refuses it.
        let mut edited = first.clone();
        edited.toml = edited.toml.replace("o/demo", "evil/demo");
        assert!(unchanged(&edited).unwrap_err().contains("changed since it was shown"));
        // A full list refuses; nothing is pushed out.
        let mut full: Vec<Suggestion> = (0..MAX_WAITING).map(|k| one(&format!("https://x.org/{k}"), "t")).collect();
        assert!(add_to(&mut full, one("https://x.org/new", "t")).is_err());
        assert_eq!(full.len(), MAX_WAITING);
    }

    /// Must-fix 2: nothing an agent suggests is installed as administrator.
    #[test]
    fn a_system_package_is_not_suggested() {
        let none = |_: &str| false;
        assert!(suggestable("t", &origin("rpm", None), none).unwrap_err().contains("administrator"));
        assert!(suggestable("t", &origin("deb", None), none).is_err());
        assert!(suggestable("t", &origin("appimage", None), none).is_ok());
        assert!(suggestable("t", &origin("tar", None), none).is_ok());
        assert!(suggestable("name = \"Caf\u{e9}\"", &origin("appimage", None), none).is_err(), "plain ASCII only");
    }

    #[test]
    fn a_suggested_app_never_takes_a_command_name() {
        let toml = "id = \"sudo\"\nname = \"Sudo\"\n[install]\nkind = \"appimage\"\nlink = \"sudo\"\n";
        let (kept, note) = suggestable(toml, &origin("appimage", Some("sudo")), command_exists).unwrap();
        assert!(!kept.contains("link =") && note.unwrap().contains("sudo"));
        let (kept, note) = suggestable(toml, &origin("appimage", Some("sudo")), |_| false).unwrap();
        assert!(kept.contains("link = \"sudo\"") && note.is_none());
        // A plain program has no link line: the file in ~/.local/bin is the command (review 20.12.2026).
        for id in ["sudo", "ssh", "git"] {
            let toml = format!(
                "id = \"{id}\"\nname = \"X\"\n[source]\ngithub = \"o/{id}\"\nasset = \"x\"\n[install]\nkind = \"binary\"\npath = \"~/.local/bin/{id}\"\nversion_cmd = \"{id} --version\"\n"
            );
            let o = apps::origin(&toml).unwrap();
            assert!(suggestable(&toml, &o, command_exists).unwrap_err().contains("already"), "{id}");
            assert!(suggestable(&toml, &o, |_| false).is_ok());
        }
        assert!(command_exists("git") && !command_exists("no-such-command-penjing-test"));
    }
}
