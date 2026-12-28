//! An entry of the history in plain words: what happened, in one sentence, and what is inside when it is opened. The
//! engine's record (`penjing history`) keeps the command and the plugins' own lines; nothing is changed there.

use crate::model::HistoryRow;
use crate::util;

/// How a change ended: all of it, some of it, or nothing.
#[derive(Debug, PartialEq, Clone, Copy)]
pub enum End {
    Done,
    Partly,
    Failed,
}

pub struct Told {
    pub title: String,
    /// What it was about, or why it failed: the short line under the title. May be empty.
    pub brief: String,
    /// Inside: a heading and its text.
    pub lines: Vec<(String, String)>,
    pub end: End,
}

/// The name for an id of a plugin: `("github-release", "t3code")` is "T3 Code". `("", id)` asks for a plugin's own
/// name, `("repo", id)` for a maker's with a repository, `("set", id)` for a setting's. An id nobody knows comes back as None.
pub type Names<'a> = dyn Fn(&str, &str) -> Option<String> + 'a;

/// What the plugins reported, sorted out of the notes.
#[derive(Default)]
struct Notes<'a> {
    updated: Vec<(&'a str, Vec<&'a str>)>,
    /// The plugin does not say what it updated (flatpak, uv): what it was asked for.
    asked: Vec<(&'a str, Vec<&'a str>)>,
    cleaned: Vec<(&'a str, &'a str)>,
    /// The plugin, the item ("" for the whole plugin) and why.
    failed: Vec<(&'a str, &'a str, &'a str)>,
    /// Left for later, not a failure: the plugin, the app and what it waits for.
    waits: Vec<(&'a str, &'a str, &'a str)>,
    /// Sentences of penjing itself ("Freed about 1.9 GB.").
    said: Vec<&'a str>,
    /// Any other line, as it is.
    other: Vec<&'a str>,
}

fn sort_notes(notes: &[String]) -> Notes<'_> {
    let mut n = Notes::default();
    for line in notes {
        let Some((plugin, rest)) = line.split_once(": ") else {
            n.other.push(line);
            continue;
        };
        let list = |s: &'static str| rest.strip_prefix(s).map(|l| l.split(", ").collect::<Vec<_>>());
        if plugin == "penjing" {
            n.said.push(rest);
        } else if let Some(l) = list("updated ") {
            n.updated.push((plugin, l));
        } else if let Some(l) = list("asked to update ") {
            n.asked.push((plugin, l));
        } else if let Some(c) = rest.strip_prefix("cleaned ") {
            n.cleaned.push((plugin, c));
        } else if let Some(why) = rest.strip_prefix("update failed: ") {
            n.failed.push((plugin, "", why));
        } else if let Some((id, why)) = rest.split_once(" failed: ").filter(|(id, _)| !id.contains(' ')) {
            n.failed.push((plugin, id, why));
        } else if let Some((id, why)) = rest.split_once(" waits: ").filter(|(id, _)| !id.contains(' ')) {
            n.waits.push((plugin, id, why));
        } else {
            n.other.push(line);
        }
    }
    n
}

/// The words of a command that are not options, and the options that carry a value.
fn words(command: &[String]) -> (Vec<&str>, Vec<(&str, &str)>) {
    const WITH_VALUE: [&str; 8] =
        ["-p", "--plugin", "--old", "--until", "--install-file", "--known", "--forget", "--leftovers"];
    let (mut plain, mut options) = (vec![], vec![]);
    let mut it = command.iter().map(String::as_str);
    while let Some(w) = it.next() {
        if WITH_VALUE.contains(&w) {
            options.push((w, it.next().unwrap_or("")));
        } else if !w.starts_with('-') {
            plain.push(w);
        }
    }
    (plain, options)
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or_else(String::new, |f| f.to_uppercase().chain(c).collect())
}

/// "3 apps", "1 app".
fn count(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

/// "A", "A and B", "A, B and C"; past `max` names "A, B and 4 more".
fn list(names: &[String], max: usize) -> String {
    let (shown, more) = if names.len() > max { names.split_at(max - 1) } else { (names, &names[..0]) };
    match (shown, more.len()) {
        (_, m) if m > 0 => format!("{} and {m} more", shown.join(", ")),
        ([], _) => String::new(),
        ([one], _) => one.clone(),
        ([first @ .., last], _) => format!("{} and {last}", first.join(", ")),
    }
}

/// An app's name: what the window knows, else what its id says.
fn app(names: &Names, plugin: &str, id: &str) -> String {
    let own = match (plugin, id) {
        ("self-update", "claude") => "Claude Code",
        ("self-update", "agy") => "Antigravity CLI",
        ("self-update", "bun") => "Bun",
        ("self-update", "hermes") => "Hermes",
        ("self-update", "codex") => "Codex",
        ("self-update", "flutter") => "Flutter",
        ("self-update", "rustup") => "Rust",
        ("self-update", "deno") => "Deno",
        (_, "penjing") => "Penjing",
        _ => "",
    };
    if !own.is_empty() {
        return own.into();
    }
    let bare = id.split("//").next().unwrap_or(id);
    if let Some(n) = names(plugin, bare) {
        return n;
    }
    // A Flatpak's id ends in its name (org.gnome.Calculator), but for a last part that says nothing. A runtime and its
    // parts (org.freedesktop.Platform.GL.default) go by the runtime's name.
    let parts: Vec<&str> = bare.split('.').collect();
    if plugin.starts_with("flatpak") && parts.len() > 2 {
        let (before, last) = (parts[parts.len() - 2], parts[parts.len() - 1]);
        return match (parts[2], last.to_lowercase().as_str()) {
            (kind @ ("Platform" | "Sdk"), _) => match parts[1] {
                short @ ("gnome" | "kde") => format!("{} {kind}", short.to_uppercase()),
                whose => format!("{} {kind}", capital(whose)),
            },
            (_, "desktop" | "client" | "app") => capital(before),
            _ => capital(last),
        };
    }
    bare.to_string()
}

/// A plugin's name, without what it says in brackets.
fn source(names: &Names, plugin: &str) -> String {
    let n = names("", plugin).unwrap_or_else(|| plugin.to_string());
    n.split(" (").next().unwrap_or(&n).to_string()
}

/// A cleaned item a person can read; None for one that is only a number (a container, a worktree).
fn item(id: &str) -> Option<String> {
    let known = match id {
        "pkg-cache" => "package cache",
        "journal" => "system log",
        "coredumps" => "crash reports",
        "thumbnails" => "thumbnails",
        "autoremove" => "unused packages",
        "old-kernels" => "old kernels",
        "trash" => "the Trash",
        "uv-cache" => "uv cache",
        _ if id.starts_with("temp-") => "temporary files",
        _ => "",
    };
    if !known.is_empty() {
        return Some(known.into());
    }
    id.strip_prefix("cache-").map(|c| format!("{c} cache"))
}

fn is_system(plugin: &str) -> bool {
    plugin == "system" || plugin == "pacman"
}

/// Every name once, in the order they came.
fn unique(names: impl Iterator<Item = String>) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for n in names {
        if !out.contains(&n) {
            out.push(n);
        }
    }
    out
}

/// What an update did, as a title.
fn updated_title(names: &Names, n: &Notes) -> String {
    let of = |l: &[(&str, Vec<&str>)], system: bool| {
        let l = l.iter().filter(|(p, _)| is_system(p) == system);
        unique(l.flat_map(|(p, ids)| ids.iter().map(|i| app(names, p, i))))
    };
    let (apps, packages) = (of(&n.updated, false), of(&n.updated, true));
    match (apps.len(), packages.len()) {
        (0, 0) => {
            let asked = [of(&n.asked, false), of(&n.asked, true)].concat();
            if asked.is_empty() { String::new() } else { format!("Ran the updater for {}", list(&asked, 3)) }
        }
        (0, 1) => format!("Updated {}", packages[0]),
        (0, p) => format!("Updated {}", count(p, "system package")),
        (1..=3, 0) => format!("Updated {}", list(&apps, 3)),
        (a, 0) => format!("Updated {}", count(a, "app")),
        (a, p) => format!("Updated {} and {}", count(a, "app"), count(p, "system package")),
    }
}

/// Under an update's title: the names it only counts, the apps first, and what ran without saying what it did.
fn updated_brief(names: &Names, n: &Notes) -> String {
    let title = updated_title(names, n);
    let (packages, apps): (Vec<_>, Vec<_>) = n.updated.iter().cloned().partition(|(p, _)| is_system(p));
    let all = unique([apps, packages].concat().iter().flat_map(|(p, ids)| ids.iter().map(|i| app(names, p, i))));
    let asked = unique(n.asked.iter().flat_map(|(p, ids)| ids.iter().map(|i| app(names, p, i))));
    let mut out = vec![];
    if !all.iter().all(|x| title.contains(x.as_str())) {
        out.push(list(&all, 4));
    }
    if !all.is_empty() && !asked.is_empty() {
        out.push(format!("Also ran the updater for {}", list(&asked, 3)));
    }
    let waits = unique(n.waits.iter().map(|(p, id, _)| app(names, p, id)));
    match n.waits.as_slice() {
        [] => {}
        [(_, _, why)] if title.is_empty() => out.push((*why).to_string()),
        _ if title.is_empty() => out.push(list(&waits, 3)),
        [_] => out.push(format!("{} waits", waits[0])),
        _ => out.push(format!("{} wait", list(&waits, 3))),
    }
    out.join(". ")
}

/// "freed about 1.9 GB", from the engine's own sentence.
fn freed(n: &Notes) -> Option<String> {
    let s = n.said.iter().find(|s| s.starts_with("Freed "))?;
    let first = s.split(". ").next().unwrap_or(s).trim_end_matches('.');
    Some(first.replacen("Freed", "freed", 1))
}

/// What the command asked for, twice: done ("Removed Firefox") and to do ("remove Firefox").
fn deed(names: &Names, plain: &[&str], options: &[(&str, &str)], n: &Notes) -> (String, String) {
    let two = |did: &str, todo: &str, what: &str| (format!("{did} {what}"), format!("{todo} {what}"));
    let option = |o: &str| options.iter().find(|(k, _)| *k == o).map(|(_, v)| *v);
    let after_colon = |id: &str| id.split_once(':').map_or(id, |(_, r)| r).trim_end_matches(".desktop").to_string();
    // The name in front of the link: "T3 Code (https://…), from GitHub".
    let suggested = || n.other.first().and_then(|o| o.split(" (").next()).unwrap_or("an app").to_string();
    match plain {
        ["update", ids @ ..] => {
            let p = option("-p").or(option("--plugin")).unwrap_or("");
            let what = match (ids, p) {
                ([], "") => "everything".into(),
                ([], p) => source(names, p),
                (ids, p) => list(&ids.iter().map(|i| app(names, p, i)).collect::<Vec<_>>(), 3),
            };
            let did = updated_title(names, n);
            let did = match n.waits.as_slice() {
                _ if !did.is_empty() => did,
                [] => "Nothing had to be updated".into(),
                [(p, id, _)] => format!("{} waits", app(names, p, id)),
                more => format!("{} wait", count(more.len(), "app")),
            };
            (did, format!("update {what}"))
        }
        ["clean", ids @ ..] => {
            let done = if n.cleaned.is_empty() {
                "Nothing was cleaned".into()
            } else {
                let what = match n.cleaned.as_slice() {
                    [(_, one)] => item(one).unwrap_or_else(|| "1 item".into()),
                    more => count(more.len(), "item"),
                };
                format!("Cleaned {what}{}", freed(n).map_or(String::new(), |f| format!(", {f}")))
            };
            (done, if ids.is_empty() { "clean up".into() } else { format!("clean {}", count(ids.len(), "item")) })
        }
        ["uninstall", id, ..] => {
            let (p, bare) = id.split_once(':').unwrap_or(("", id));
            // The app is gone from the list, so its name is in the note: "uninstall ID: removed Maps (gnome-maps)".
            let noted = n.other.iter().find_map(|o| o.split_once(": removed ")).and_then(|(_, r)| r.rsplit_once(" ("));
            two("Removed", "remove", &noted.map_or_else(|| app(names, p, bare), |(name, _)| name.to_string()))
        }
        ["get", id, ..] => {
            // `id` is the catalogue's; the note has the Flatpak's: "installed org.mozilla.firefox from Flathub".
            let flatpak = n.other.iter().find_map(|o| o.strip_prefix("installed ")?.strip_suffix(" from Flathub"));
            let name = flatpak.map_or_else(|| app(names, "repo", id), |f| app(names, "flatpak", f));
            two("Installed", "install", &name)
        }
        ["go-back", id, ..] => {
            // The window names the app as the list of apps does: "penjing:t3code".
            let name = app(names, "github-release", id.strip_prefix("penjing:").unwrap_or(id));
            let to = n.other.iter().find_map(|o| o.rsplit_once(" back to ")).map(|(_, v)| v);
            let to = to.unwrap_or("its previous version");
            (format!("{name} went back to {to}"), format!("take {name} back to {to}"))
        }
        ["repo", "add", id, ..] => {
            two("Set up", "set up", &format!("the official repository of {}", app(names, "repo", id)))
        }
        ["repo", "remove", id, ..] => {
            two("Removed", "remove", &format!("the official repository of {}", app(names, "repo", id)))
        }
        ["packages", "go-back", name, version, ..] => {
            (format!("{name} went back to {version}"), format!("take {name} back to {version}"))
        }
        ["packages", "install", name, ..] => two("Installed", "install", name),
        ["repo", "off", id, ..] => two("Turned off", "turn off", &format!("the source {id}")),
        ["repo", "on", id, ..] => two("Turned on", "turn on", &format!("the source {id}")),
        ["appdata", "clear", id, ..] => two("Cleared", "clear", &format!("the cache {id}")),
        ["trash", ..] if option("--old").is_some() => {
            let what = option("--old").unwrap_or("");
            (format!("Moved old {what} to the Trash"), format!("move old {what} to the Trash"))
        }
        ["trash", files @ ..] => {
            let what = match files {
                [one] => util::base_name(one).to_string(),
                more => count(more.len(), "file"),
            };
            (format!("Moved {what} to the Trash"), format!("move {what} to the Trash"))
        }
        ["stop", id, ..] => two("Stopped", "stop", &after_colon(id)),
        ["set", "charge-limit", v] => two("Set", "set", &format!("the charge limit to {v}%")),
        ["set", id, v] if id.starts_with("app:") => {
            let name = names("set", id).unwrap_or_else(|| after_colon(id));
            (format!("Turned {name} {v} at login"), format!("turn {name} {v} at login"))
        }
        ["set", id, v] => {
            two("Set", "set", &format!("\"{}\" to {v}", names("set", id).unwrap_or_else(|| (*id).to_string())))
        }
        ["enable", p, ..] => two("Turned on", "turn on", &source(names, p)),
        ["disable", p, ..] => two("Turned off", "turn off", &source(names, p)),
        ["setup-source", p, ..] => two("Set up", "set up", &source(names, p)),
        ["setup", "save", ..] => two("Saved", "save", "a setup snapshot"),
        ["setup", "restore", ..] => two("Restored", "restore", "a saved setup"),
        ["remind", v, ..] => (format!("Turned update reminders {v}"), format!("turn update reminders {v}")),
        ["save-app" | "add", rest @ ..] => added(rest.first().copied().unwrap_or("")),
        ["coverage", ..] => match (option("--known"), option("--forget")) {
            (Some(k), _) => (format!("Marked {k} as updated by hand"), format!("mark {k} as updated by hand")),
            (_, Some(k)) => two("Took", "take", &format!("{k} off the by-hand list")),
            _ => two("Changed", "change", "the by-hand list"),
        },
        ["suggest", ..] => two("Suggested", "suggest", &suggested()),
        ["suggestions", "accept", ..] => two("Added", "add", &suggested()),
        ["suggestions", "dismiss", ..] => two("Dismissed", "dismiss", &suggested()),
        other => two("Ran", "run", &format!("penjing {}", other.join(" "))),
    }
}

/// Add an app: from its Flathub page it was installed at once, anything else was saved to be kept up to date.
fn added(link: &str) -> (String, String) {
    match link.strip_prefix("https://flathub.org/apps/") {
        Some(id) => (format!("Installed {id} from Flathub"), format!("install {id} from Flathub")),
        None => {
            ("Added an app that Penjing keeps up to date".into(), "add an app that Penjing keeps up to date".into())
        }
    }
}

/// The inside of an entry: what each source did, what did not work, and what the engine said.
fn inside(names: &Names, n: &Notes) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = vec![];
    let named = |p: &str, ids: &[&str]| unique(ids.iter().map(|i| app(names, p, i))).join(", ");
    for (p, ids) in &n.updated {
        out.push((source(names, p), named(p, ids)));
    }
    for (p, ids) in &n.asked {
        out.push((source(names, p), format!("Its updater ran for {}", named(p, ids))));
    }
    let mut plugins: Vec<&str> = vec![];
    for (p, _) in &n.cleaned {
        if !plugins.contains(p) {
            plugins.push(p);
        }
    }
    for p in plugins {
        let ids: Vec<&str> = n.cleaned.iter().filter(|(q, _)| *q == p).map(|(_, c)| *c).collect();
        let mut told: Vec<String> = ids.iter().filter_map(|i| item(i)).collect();
        match (ids.len() - told.len(), told.is_empty()) {
            (0, _) => {}
            (m, true) => told.push(count(m, "item")),
            (m, false) => told.push(format!("{m} more")),
        }
        out.push((source(names, p), told.join(", ")));
    }
    for (p, id, why) in &n.failed {
        let what = match *id {
            "" => source(names, p),
            id => item(id).map_or_else(|| app(names, p, id), |i| capital(&i)),
        };
        out.push((format!("{what} did not work"), (*why).to_string()));
    }
    for (p, id, why) in &n.waits {
        out.push((format!("{} waits", app(names, p, id)), capital(why)));
    }
    for s in &n.said {
        out.push(("Penjing".into(), capital(s)));
    }
    for o in &n.other {
        out.push((String::new(), (*o).to_string()));
    }
    out
}

pub fn tell(row: &HistoryRow, names: &Names) -> Told {
    let n = sort_notes(&row.notes);
    let (plain, options) = words(&row.command);
    let (did, todo) = deed(names, &plain, &options, &n);
    let some = !n.updated.is_empty() || !n.cleaned.is_empty();
    let why = || {
        let first = n.failed.first().map(|(_, _, w)| *w);
        row.error.as_deref().or(first).unwrap_or("").to_string()
    };
    let (title, brief, end) = match row.result.as_str() {
        "done" => {
            let brief = if plain.first() == Some(&"update") { updated_brief(names, &n) } else { String::new() };
            (did, brief, End::Done)
        }
        "unfinished" => (format!("Did not finish: {todo}"), why(), End::Failed),
        _ if some && n.failed.is_empty() => (format!("{did}, but not everything worked"), why(), End::Partly),
        _ if some => (format!("{did}, {} did not work", n.failed.len()), why(), End::Partly),
        _ => (format!("Could not {todo}"), why(), End::Failed),
    };
    let mut lines = inside(names, &n);
    if let Some(e) = row.error.as_ref().filter(|e| **e != brief) {
        lines.push(("Why".into(), e.clone()));
    }
    Told { title, brief, lines, end }
}

// ---- the days -----------------------------------------------------------------------------------------------

/// Days since 1.1.1970 (Howard Hinnant's days_from_civil).
fn day_number(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

/// The heading over a day's entries: "Today", "Yesterday", "Monday, 21 December", with the year when it is another.
/// `time` is the record's own ("2026-12-21 22:07:55 +0100"), `today` a year, month and day.
pub fn day(time: &str, today: (i64, i64, i64)) -> String {
    const DAYS: [&str; 7] = ["Thursday", "Friday", "Saturday", "Sunday", "Monday", "Tuesday", "Wednesday"];
    const MONTHS: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    let date = time.split(' ').next().unwrap_or("");
    let p: Vec<i64> = date.split('-').filter_map(|x| x.parse().ok()).collect();
    let [y, m @ 1..=12, d @ 1..=31] = p[..] else { return "Some time ago".into() };
    let n = day_number(y, m, d);
    match day_number(today.0, today.1, today.2) - n {
        0 => return "Today".into(),
        1 => return "Yesterday".into(),
        _ => {}
    }
    let year = if y == today.0 { String::new() } else { format!(" {y}") };
    format!("{}, {d} {}{year}", DAYS[n.rem_euclid(7) as usize], MONTHS[m as usize - 1])
}

/// "22:07", from the record's own time.
pub fn clock(time: &str) -> &str {
    time.split(' ').nth(1).and_then(|t| t.get(..5)).unwrap_or("")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(command: &str, result: &str, notes: &[&str], error: Option<&str>) -> HistoryRow {
        HistoryRow {
            time: "2026-12-21 22:07:55 +0100".into(),
            who: "window".into(),
            command: command.split(' ').map(String::from).collect(),
            result: result.into(),
            notes: notes.iter().map(|n| (*n).to_string()).collect(),
            error: error.map(String::from),
        }
    }

    fn names(plugin: &str, id: &str) -> Option<String> {
        let n = match (plugin, id) {
            ("github-release", "t3code") => "T3 Code",
            ("github-release", "claude-desktop") => "Claude",
            ("system", "firefox") => "Firefox",
            ("", "github-release") => "Apps from GitHub releases and vendor feeds",
            ("", "self-update") => "Tools that update themselves (Claude Code, agy, Bun, Hermes)",
            ("", "system") => "System packages",
            ("", "system-clean") => "System cleanup",
            ("", "containers") => "Containers and images",
            ("", "snap") => "Snap apps",
            ("repo", "anydesk") => "AnyDesk",
            ("set", "profile") => "Power mode",
            _ => return None,
        };
        Some(n.into())
    }

    fn told(command: &str, result: &str, notes: &[&str], error: Option<&str>) -> Told {
        tell(&row(command, result, notes, error), &names)
    }

    #[test]
    fn an_update_says_what_it_updated() {
        let t = told(
            "update -y --no-summary",
            "done",
            &[
                "system: updated brltty, xen-libs",
                "flatpak: asked to update md.obsidian.Obsidian//stable, org.telegram.desktop//stable",
                "self-update: updated claude, agy",
                "github-release: updated t3code",
            ],
            None,
        );
        assert_eq!(t.title, "Updated 3 apps and 2 system packages");
        let also = "Also ran the updater for Obsidian and Telegram";
        assert_eq!(t.brief, format!("Claude Code, Antigravity CLI, T3 Code and 2 more. {also}"), "the apps come first");
        assert_eq!(t.end, End::Done);
        assert_eq!(t.lines[0], ("System packages".into(), "brltty, xen-libs".into()));
        assert_eq!(t.lines[1].0, "Tools that update themselves", "without what is in brackets");
        // A source that does not say what it updated is not told as if it had.
        assert_eq!(t.lines[3], ("flatpak".into(), "Its updater ran for Obsidian, Telegram".into()));
    }

    #[test]
    fn few_names_are_in_the_title() {
        let title = |notes: &[&str]| told("update -y", "done", notes, None).title;
        assert_eq!(title(&["github-release: updated t3code, claude-desktop"]), "Updated T3 Code and Claude");
        assert_eq!(title(&["system: updated firefox"]), "Updated Firefox");
        assert_eq!(title(&["flatpak: asked to update org.gnome.Platform//51"]), "Ran the updater for GNOME Platform");
        assert_eq!(title(&["flatpak: asked to update org.kde.Platform//6.9"]), "Ran the updater for KDE Platform");
        let runtimes =
            "flatpak: asked to update org.freedesktop.Platform.GL.default//25.08, org.freedesktop.Platform//25.08";
        assert_eq!(title(&[runtimes]), "Ran the updater for Freedesktop Platform", "a name is said once");
        assert_eq!(title(&[]), "Nothing had to be updated");
        let t = told("update -p system -y --no-summary penjing", "done", &["system: updated penjing"], None);
        assert_eq!((t.title.as_str(), t.brief.as_str()), ("Updated Penjing", ""), "nothing said twice");
        let t = told("update -y", "done", &["github-release: updated t3code", "uv: asked to update ruff"], None);
        assert_eq!((t.title.as_str(), t.brief.as_str()), ("Updated T3 Code", "Also ran the updater for ruff"));
        // One that waits is no failure (DeepSeek Harness, too little free memory, 27.12.2026).
        let wait = "github-release: t3code waits: it is open. Close it, then update it again.";
        let t = told("update -y", "done", &["uv: updated ruff", wait], None);
        assert_eq!((t.title.as_str(), t.brief.as_str(), t.end), ("Updated ruff", "T3 Code waits", End::Done));
        let t = told("update -y", "done", &[wait], None);
        assert_eq!((t.title.as_str(), t.end), ("T3 Code waits", End::Done));
        assert_eq!(t.brief, "it is open. Close it, then update it again.");
    }

    #[test]
    fn a_failure_says_what_and_why() {
        let t = told(
            "update -p system -y --no-summary penjing",
            "failed",
            &["system: penjing failed: not done: another package would change"],
            None,
        );
        assert_eq!(t.title, "Could not update Penjing");
        assert_eq!(t.brief, "not done: another package would change");
        assert_eq!(t.end, End::Failed);
        let t = told(
            "update -y",
            "failed",
            &["github-release: updated t3code", "system: curl failed: still waiting", "npm: update failed: no network"],
            None,
        );
        assert_eq!(t.title, "Updated T3 Code, 2 did not work");
        assert_eq!(t.end, End::Partly);
        assert!(t.lines.contains(&("npm did not work".into(), "no network".into())));
        // A source whose check failed leaves no note, only the result.
        let t = told("update -y", "failed", &["github-release: updated t3code"], None);
        assert_eq!((t.title.as_str(), t.end), ("Updated T3 Code, but not everything worked", End::Partly));
        let t = told("update -y", "unfinished", &[], Some("it stopped before it could say how it ended"));
        assert_eq!((t.title.as_str(), t.end), ("Did not finish: update everything", End::Failed));
        let t = told("get floorp", "failed", &[], Some("no"));
        assert_eq!((t.title.as_str(), t.brief.as_str()), ("Could not install floorp", "no"));
        assert!(t.lines.is_empty(), "the reason is said once");
    }

    #[test]
    fn a_cleanup_counts_and_says_what_it_freed() {
        let t = told(
            "clean -y pkg-cache journal podman-image-ad77cf4a18d8 podman-image-8f87881910f5",
            "done",
            &[
                "system-clean: cleaned pkg-cache",
                "system-clean: cleaned journal",
                "containers: cleaned podman-image-ad77cf4a18d8",
                "containers: cleaned podman-image-8f87881910f5",
                "penjing: Freed about 1.9 GB. 2.9 GB went to the Trash: empty the Trash to free that too.",
            ],
            None,
        );
        assert_eq!(t.title, "Cleaned 4 items, freed about 1.9 GB");
        assert_eq!(t.lines[0], ("System cleanup".into(), "package cache, system log".into()));
        assert_eq!(t.lines[1], ("Containers and images".into(), "2 items".into()));
        assert!(t.lines[2].1.contains("2.9 GB went to the Trash"));
        let one = told("clean -y thumbnails", "done", &["x: cleaned thumbnails", "penjing: Freed about 1.5 MB."], None);
        assert_eq!(one.title, "Cleaned thumbnails, freed about 1.5 MB");
    }

    #[test]
    fn every_other_change_is_a_sentence() {
        for (command, notes, title) in [
            ("uninstall system:firefox -y", vec!["uninstall system:firefox: removed (firefox)"], "Removed Firefox"),
            (
                "uninstall system:gnome-maps -y",
                vec!["uninstall system:gnome-maps: removed Maps (gnome-maps)"],
                "Removed Maps",
            ),
            ("go-back penjing:t3code -y", vec!["t3code: from 0.1.10 back to 0.1.9"], "T3 Code went back to 0.1.9"),
            ("go-back t3code -y", vec!["t3code: from 0.1.10 back to 0.1.9"], "T3 Code went back to 0.1.9"),
            ("repo add anydesk -y", vec![], "Set up the official repository of AnyDesk"),
            ("repo remove other -y", vec![], "Removed the official repository of other"),
            ("get firefox -y", vec!["installed org.mozilla.firefox from Flathub"], "Installed Firefox"),
            ("get anydesk -y", vec![], "Installed AnyDesk"),
            ("set charge-limit 80", vec![], "Set the charge limit to 80%"),
            ("set profile balanced", vec![], "Set \"Power mode\" to balanced"),
            ("set app:slack.desktop off", vec![], "Turned slack off at login"),
            ("disable snap", vec![], "Turned off Snap apps"),
            ("stop app:Calculator -y", vec![], "Stopped Calculator"),
            ("trash /home/me/film.mkv -y", vec![], "Moved film.mkv to the Trash"),
            ("trash --old downloads --until 1798000000 -y", vec![], "Moved old downloads to the Trash"),
            ("remind on", vec![], "Turned update reminders on"),
            ("setup save", vec![], "Saved a setup snapshot"),
            ("coverage --known foo", vec![], "Marked foo as updated by hand"),
            ("suggestions dismiss ab12", vec!["T3 Code (https://x.org): dismissed"], "Dismissed T3 Code"),
            ("something-new a -y", vec![], "Ran penjing something-new a"),
        ] {
            let t = told(command, "done", &notes, None);
            assert_eq!(t.title, title);
            assert_eq!(t.end, End::Done);
        }
    }

    #[test]
    fn days_have_names() {
        let today = (2026, 12, 23);
        assert_eq!(day("2026-12-23 14:36:53 +0100", today), "Today");
        assert_eq!(day("2026-12-22 00:00:01 +0100", today), "Yesterday");
        assert_eq!(day("2026-12-21 22:07:55 +0100", today), "Monday, 21 December");
        assert_eq!(day("2025-12-31 10:00:00 +0100", (2026, 1, 1)), "Yesterday");
        assert_eq!(day("2024-02-29 10:00:00 +0100", today), "Thursday, 29 February 2024");
        assert_eq!(day("1798000000", today), "Some time ago", "the engine could not say the date");
        assert_eq!(clock("2026-12-21 22:07:55 +0100"), "22:07");
        assert_eq!(clock("t"), "");
    }

    #[test]
    fn an_app_from_flathub_is_named() {
        assert_eq!(added("https://flathub.org/apps/dev.diegovsky.Riff").0, "Installed dev.diegovsky.Riff from Flathub");
        assert_eq!(added("").1, "add an app that Penjing keeps up to date");
    }
}
