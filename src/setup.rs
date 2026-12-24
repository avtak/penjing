//! `penjing setup save` and `penjing setup restore`: record what is installed into one TOML file and
//! rebuild it on a fresh machine (PLUGINS.md, "Setup snapshots"). Each package plugin records its own
//! items (`snapshot`) and installs them (`restore`); the engine checks afterwards with a dry run, so a
//! tool's exit code is never taken as proof (pkcon exits 0 on failure).

use crate::{apps, plugin};
use plugin::Plugin;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};

const FORMAT: u32 = 1;

#[derive(Serialize, Deserialize)]
pub struct Snapshot {
    format: u32,
    created: String,
    /// The recorded machine's system, as /etc/os-release names it.
    system: String,
    #[serde(default)]
    packages: Vec<Section>,
    #[serde(default)]
    apps: Vec<AppEntry>,
    /// Tools with an installer of their own (Claude Code): named, so they are not forgotten. Penjing does not install them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    tools: Vec<ToolEntry>,
}

#[derive(Serialize, Deserialize)]
struct Section {
    plugin: String,
    name: String,
    /// The package manager behind the plugin (dnf, apt, zypper, pacman): restored only where it is the same.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    manager: Option<String>,
    items: Vec<String>,
    /// Extra repositories and remotes, URLs only. Shown on a restore, never added by penjing.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    sources: Vec<SourceEntry>,
}

#[derive(Serialize, Deserialize)]
struct SourceEntry {
    name: String,
    url: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    kind: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    detail: String,
}

#[derive(Serialize, Deserialize)]
struct AppEntry {
    id: String,
    /// One penjing ships the manifest of: where penjing still knows it, its own current manifest is used, not this text.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    builtin: bool,
    manifest: String,
}

#[derive(Serialize, Deserialize)]
struct ToolEntry {
    name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    page: String,
}

/// Text from a snapshot, made safe to print: no newlines or terminal escapes to fake other lines.
fn safe(s: &str) -> String {
    s.chars().map(|c| if c.is_control() { '?' } else { c }).collect()
}

fn out(s: String) {
    if writeln!(std::io::stdout().lock(), "{s}").is_err() {
        std::process::exit(0);
    }
}

fn default_path() -> Result<PathBuf, String> {
    let base = crate::paths::config_home().ok_or("HOME is not set")?;
    Ok(base.join("penjing/setup.toml"))
}

fn os_release() -> String {
    let text = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
    let get =
        |k: &str| text.lines().find_map(|l| l.strip_prefix(&format!("{k}="))).map(|v| v.trim_matches('"').to_string());
    get("PRETTY_NAME").or_else(|| get("NAME")).unwrap_or_else(|| "Linux".into())
}

fn today() -> String {
    std::process::Command::new("date")
        .arg("+%F %H:%M")
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}

/// A name penjing passes on to a package tool: no options, no spaces, no shell or path tricks.
fn valid_item(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 255
        && !s.starts_with('-')
        && !s.contains("..")
        && s.chars().all(|c| c.is_ascii_alphanumeric() || "@._+:/~-".contains(c))
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect()
}

/// The package plugins that can record and restore, in their order (system packages first).
fn setup_plugins() -> Result<Vec<Plugin>, String> {
    Ok(plugin::discover()?
        .into_iter()
        .filter(|p| p.kind == "packages" && p.answers("snapshot") && p.answers("restore"))
        .collect())
}

pub fn save(file: Option<&str>) -> Result<bool, String> {
    let path = match file {
        Some(f) => PathBuf::from(f),
        None => default_path()?,
    };
    let mut snap = Snapshot {
        format: FORMAT,
        created: today(),
        system: os_release(),
        packages: vec![],
        apps: vec![],
        tools: vec![],
    };
    let mut ok = true;
    for p in setup_plugins()? {
        ok &= record_plugin(&p, &mut snap);
    }
    record_apps(&mut snap);
    record_tools(&mut snap);
    let path = write_snapshot(&snap, path)?;
    let n: usize = snap.packages.iter().map(|s| s.items.len()).sum::<usize>() + snap.apps.len();
    if !snap.tools.is_empty() {
        let names: Vec<String> = snap.tools.iter().map(|t| safe(&t.name)).collect();
        eprintln!("   {:<28} {} (by name only: each has its own installer)", "Tools", names.join(", "));
    }
    let noted = if snap.tools.is_empty() {
        String::new()
    } else {
        format!(" (and {} tool{} by name only)", snap.tools.len(), if snap.tools.len() == 1 { "" } else { "s" })
    };
    out(format!("Saved {n} items{noted} to {}", path.display()));
    Ok(ok)
}

/// What one package source has. False when it is used here and could not be read: said, as the file then lacks it.
fn record_plugin(p: &Plugin, snap: &mut Snapshot) -> bool {
    let mut ok = true;
    if let Err(why) = p.usable() {
        // Quiet when the source is not used here (no snap; Arch's plugin on Fedora); said when its
        // main tool is here but something else is missing (pacman without fakeroot).
        let main_tool_here = p.needs().first().is_some_and(|n| plugin::on_path(n)) && why != "not used on this machine";
        // dnf, apt or zypper without PackageKit: the system plugin's detect says so before its needs.
        let used_here =
            p.answers("detect") && p.call("detect", &[], true).is_ok_and(|v| v["present"] == Value::Bool(true));
        if main_tool_here || used_here {
            ok = false;
            eprintln!("!! {:<28} not recorded: {why}", p.name);
        }
        return ok;
    }
    match p.call("snapshot", &[], true) {
        Ok(v) => {
            let mut items = strings(&v["items"]);
            let n = items.len();
            items.retain(|i| valid_item(i));
            if items.len() < n {
                eprintln!("   {}: {} name(s) with odd characters left out", p.name, n - items.len());
            }
            items.sort();
            items.dedup();
            let sources: Vec<SourceEntry> = v["sources"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|s| {
                    Some(SourceEntry {
                        name: s["name"].as_str()?.to_string(),
                        url: s["url"].as_str()?.to_string(),
                        kind: s["kind"].as_str().unwrap_or("").to_string(),
                        detail: s["detail"].as_str().unwrap_or("").to_string(),
                    })
                })
                .collect();
            let extra = if sources.is_empty() { String::new() } else { format!(", {} extra source(s)", sources.len()) };
            eprintln!("   {:<28} {} item(s){extra}", p.name, items.len());
            if items.is_empty() && sources.is_empty() {
                return ok;
            }
            snap.packages.push(Section {
                plugin: p.id.clone(),
                name: p.name.clone(),
                manager: v["manager"].as_str().map(String::from),
                items,
                sources,
            });
        }
        Err(e) => {
            ok = false;
            eprintln!("!! {}: {e}", p.id);
        }
    }
    ok
}

/// The apps with a manifest: the user's, and the ones penjing knows by itself (Maia, Claude Desktop) that are on this
/// machine. Those were left out, without a word, until 0.3.8.
fn record_apps(snap: &mut Snapshot) {
    for (id, manifest) in apps::user_manifests() {
        snap.apps.push(AppEntry { id, builtin: false, manifest });
    }
    let added = snap.apps.len();
    for (id, manifest) in apps::catalogue() {
        if !snap.apps.iter().any(|a| a.id == id) && apps::recorded(&manifest).is_ok_and(|r| r.present) {
            snap.apps.push(AppEntry { id, builtin: true, manifest });
        }
    }
    eprintln!("   {:<28} {added} added by you, {} more Penjing knows", "Apps", snap.apps.len() - added);
}

fn record_tools(snap: &mut Snapshot) {
    if let Ok(p) = plugin::find("self-update")
        && p.usable().is_ok()
        && let Ok(v) = p.call("list", &[], true)
    {
        let text = |i: &Value, k: &str| i[k].as_str().unwrap_or("").to_string();
        snap.tools = v["items"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|i| ToolEntry { name: text(i, "name"), page: text(i, "homepage") })
            .filter(|t| !t.name.is_empty())
            .collect();
    }
}

/// Writes the file whole or not at all. Returns where it is.
fn write_snapshot(snap: &Snapshot, path: PathBuf) -> Result<PathBuf, String> {
    let body = toml::to_string_pretty(snap).map_err(|e| e.to_string())?;
    let text = format!(
        "# Penjing setup snapshot: what was installed on {}.\n\
         # Rebuild it on another machine: penjing setup restore FILE --dry-run, then without --dry-run.\n\
         # Repositories and remotes are listed with their URLs only; add the ones you want yourself.\n\n{body}",
        snap.system
    );
    // A link (into a dotfiles repo) stays a link: the file it points to is replaced.
    let path = std::fs::canonicalize(&path).unwrap_or(path);
    if path.is_dir() {
        return Err(format!("{} is a folder; name a file", path.display()));
    }
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    // A new file next to the old one, then a rename: a failed save never leaves half a snapshot.
    let mut tmp = path.clone().into_os_string();
    tmp.push(".part");
    let tmp = PathBuf::from(tmp);
    std::fs::write(&tmp, text).map_err(|e| format!("{}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, &path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(path)
}

/// One step of a restore: what a plugin's dry run said.
#[derive(Default)]
struct Plan {
    install: Vec<String>,
    have: Vec<String>,
    skipped: Vec<(String, String)>,
    /// Shown under the section (e.g. why every item is skipped).
    note: Option<String>,
    /// The plugin's tool is missing: a real restore asks again after the system packages.
    retry: bool,
    /// ... and the system packages above look like they bring it.
    waiting: bool,
}

fn plan_from(v: &Value, asked: &[String]) -> Plan {
    let mut p = Plan { install: strings(&v["install"]), have: strings(&v["have"]), ..Default::default() };
    for s in v["skipped"].as_array().into_iter().flatten() {
        if let Some(id) = s["id"].as_str() {
            p.skipped.push((id.to_string(), s["reason"].as_str().unwrap_or("skipped").to_string()));
        }
    }
    // Only what was asked, each once: a plugin's answer cannot add items of its own.
    p.install.retain(|i| asked.contains(i));
    p.have.retain(|i| asked.contains(i) && !p.install.contains(i));
    for a in asked {
        if !p.install.contains(a) && !p.have.contains(a) && !p.skipped.iter().any(|s| &s.0 == a) {
            p.skipped.push((a.clone(), "the plugin did not say".into()));
        }
    }
    p.skipped.retain(|s| asked.contains(&s.0));
    p
}

fn skip_all(items: &[String], why: &str) -> Plan {
    Plan {
        skipped: items.iter().map(|i| (i.clone(), why.to_string())).collect(),
        note: Some(why.to_string()),
        ..Default::default()
    }
}

/// Ask a section's plugin what it would do. `later`: commands a step before this one will install,
/// so a plugin whose tool is missing now is not written off in a dry run.
/// Why a package manager's items are skipped when its plugin cannot run: another system, or the same one without
/// PackageKit (a server or cloud image; seen on Fedora Cloud, 22.12.2026), which is installed with one command. `here`:
/// this system's own manager, by the one rule for that (`repos::system`), not whichever tool happens to be installed.
fn manager_missing(m: &str, why: &str, here: Option<&str>) -> String {
    let install = match m {
        "dnf" => "sudo dnf install PackageKit",
        "apt" => "sudo apt install packagekit",
        _ => "sudo zypper install PackageKit",
    };
    if here == Some(m) {
        format!("Penjing installs them through PackageKit, which is not here. Run {install}, then the restore again")
    } else {
        format!("recorded with {m}, which this machine does not use ({why})")
    }
}

fn plan_section(sec: &Section, plugins: &[Plugin], later: &[String]) -> (Option<Plugin>, Plan) {
    let (items, bad): (Vec<String>, Vec<String>) = sec.items.iter().cloned().partition(|i| valid_item(i));
    let mut plan = match plugins.iter().find(|p| p.id == sec.plugin) {
        None => skip_all(&items, &format!("no plugin \"{}\" here", sec.plugin)),
        Some(p) if !p.answers("restore") => skip_all(&items, &format!("the {} plugin here cannot restore", p.id)),
        Some(p) => match p.usable() {
            Err(why) => {
                // pipx comes as "pipx", or as "python313-pipx" on openSUSE.
                let brings = |n: &String| later.iter().any(|l| l == n || l.ends_with(&format!("-{n}")));
                let missing = p.needs().iter().find(|n| !plugin::on_path(n) && brings(n));
                let mut plan = match (missing, &sec.manager) {
                    (Some(n), _) => {
                        let mut pl = skip_all(
                            &items,
                            &format!(
                                "{n} is not installed yet; the system packages above include it, so a real restore gets to these after them"
                            ),
                        );
                        pl.waiting = true;
                        pl
                    }
                    (None, Some(m)) => {
                        skip_all(&items, &manager_missing(m, &why, crate::repos::system().map(|s| s.pm).as_deref()))
                    }
                    (None, None) => {
                        skip_all(&items, &format!("{why}; a real restore looks again after the system packages"))
                    }
                };
                plan.retry = sec.manager.is_none();
                plan
            }
            Ok(()) => {
                let args: Vec<&str> = std::iter::once("--dry-run").chain(items.iter().map(String::as_str)).collect();
                match p.call("restore", &args, true) {
                    Err(e) => skip_all(&items, &format!("the dry run failed: {e}")),
                    Ok(v) => match (v["manager"].as_str(), sec.manager.as_deref()) {
                        (Some(here), Some(there)) if here != there => skip_all(
                            &items,
                            &format!("recorded with {there}; this machine uses {here}, whose package names differ"),
                        ),
                        _ => {
                            let mut plan = plan_from(&v, &items);
                            if !sec.sources.is_empty() {
                                for s in plan.skipped.iter_mut().filter(|s| s.1.contains("not found")) {
                                    s.1.push_str(" (maybe from a repository below)");
                                }
                            }
                            return (Some(p.clone()), with_bad(plan, bad));
                        }
                    },
                }
            }
        },
    };
    plan = with_bad(plan, bad);
    (None, plan)
}

fn with_bad(mut plan: Plan, bad: Vec<String>) -> Plan {
    for b in bad {
        plan.skipped.push((b, "not a name penjing passes on (options, spaces or odd characters)".into()));
    }
    plan
}

fn label(sec: &Section) -> String {
    match &sec.manager {
        Some(m) => format!("{} ({m})", sec.name),
        None => sec.name.clone(),
    }
}

fn print_plan(title: &str, plan: &Plan, sources: &[SourceEntry]) {
    out(format!("\n== {}", safe(title)));
    if let Some(n) = &plan.note {
        out(format!("  Skipped, all {}: {}", plan.skipped.len(), safe(n)));
    } else {
        for i in &plan.install {
            out(format!("  install  {}", safe(i)));
        }
        for (i, why) in &plan.skipped {
            out(format!("  skip     {}: {}", safe(i), safe(why)));
        }
        if !plan.have.is_empty() {
            out(format!("  already installed ({}): {}", plan.have.len(), safe(&plan.have.join(" "))));
        }
    }
    if !sources.is_empty() {
        out("  Extra sources on the recorded machine. Penjing does not add them, as each asks you to trust its".into());
        out("  signing key; add the ones you want, then restore again:".into());
        for s in sources {
            let detail = if s.detail.is_empty() { String::new() } else { format!("  ({})", s.detail) };
            out(format!("    {:<24} {}{}", safe(&s.name), safe(&s.url), safe(&detail)));
        }
    }
}

/// The apps section: manifests to write, then the apps to install through the github-release plugin.
struct AppStep {
    entry_id: String,
    manifest: String,
    write: bool,
    install: bool,
}

fn plan_apps(entries: &[AppEntry]) -> (Plan, Vec<AppStep>) {
    let mut plan = Plan::default();
    let mut steps = vec![];
    let catalogue = if entries.iter().any(|e| e.builtin) { apps::catalogue() } else { vec![] };
    for e in entries {
        // Penjing's own manifest of a known app, which may be newer than the recorded one; nothing is written for it.
        let ours = catalogue.iter().find(|(id, _)| e.builtin && *id == e.id).map(|(_, t)| t);
        let manifest = ours.unwrap_or(&e.manifest);
        let r = match apps::recorded(manifest) {
            Ok(r) if r.id == e.id => r,
            Ok(r) => {
                plan.skipped.push((e.id.clone(), format!("the manifest's id is \"{}\"", r.id)));
                continue;
            }
            Err(why) => {
                plan.skipped.push((e.id.clone(), why));
                continue;
            }
        };
        if let Some(why) = r.wrong_system.as_ref().filter(|_| !r.present) {
            plan.skipped.push((r.id.clone(), why.clone()));
            continue;
        }
        let path = apps::manifest_path(&r.id);
        let same = match std::fs::read_to_string(&path) {
            Ok(t) if ours.is_none() => Some(t == e.manifest),
            _ if ours.is_some() => Some(true),
            _ => None,
        };
        match same {
            Some(false) => {
                plan.skipped
                    .push((r.id.clone(), format!("a different manifest with this id is in {}", path.display())));
            }
            Some(true) if r.present || r.updater => plan.have.push(r.id.clone()),
            _ => {
                let what = if r.updater {
                    format!("{}: adds the manifest only; penjing update will then run {}", r.name, r.source)
                } else if r.present {
                    format!("{}: adds the manifest (the app is here already)", r.name)
                } else if ours.is_some() {
                    format!("{}: installs from {}", r.name, r.source)
                } else if same == Some(true) {
                    format!("{}: installs from {} (the manifest is here already)", r.name, r.source)
                } else {
                    format!("{}: adds the manifest, then installs from {}", r.name, r.source)
                };
                let runs = if r.commands.is_empty() {
                    String::new()
                } else {
                    format!(
                        "; from then on Penjing runs: {}",
                        r.commands.iter().map(|c| format!("`{c}`")).collect::<Vec<_>>().join(", ")
                    )
                };
                let to =
                    if r.places.is_empty() { String::new() } else { format!("; it goes to {}", r.places.join(", ")) };
                plan.install.push(format!("{} ({what}{to}{runs})", r.id));
                steps.push(AppStep {
                    entry_id: r.id.clone(),
                    manifest: manifest.clone(),
                    write: same.is_none(),
                    install: !r.present && !r.updater,
                });
            }
        }
    }
    (plan, steps)
}

fn ask(n: usize) -> bool {
    if !std::io::stdin().is_terminal() {
        out("No terminal to ask on: run it again with -y to install.".into());
        return false;
    }
    eprint!("\nInstall {n} item(s)? [y/N] ");
    let mut line = String::new();
    let _ = std::io::stdin().read_line(&mut line);
    line.trim().eq_ignore_ascii_case("y") || line.trim().eq_ignore_ascii_case("yes")
}

pub fn restore(file: Option<&str>, dry_run: bool, yes: bool) -> Result<bool, String> {
    let path = file
        .map(PathBuf::from)
        .ok_or("restore needs the snapshot file: penjing setup restore ~/.config/penjing/setup.toml --dry-run")?;
    let snap = read(&path)?;
    out(format!("Snapshot of {} ({}), {}", safe(&snap.system), safe(&snap.created), path.display()));
    if snap.system != os_release() {
        out(format!("This machine: {}. Items another system's package manager recorded are skipped.", os_release()));
    }
    let plugins = plugin::discover()?;
    let order = |id: &str| plugins.iter().position(|p| p.id == id).unwrap_or(usize::MAX);
    let mut sections: Vec<&Section> = snap.packages.iter().collect();
    sections.sort_by_key(|s| order(&s.plugin));

    // The dry run of every section first: it is printed, and on a real restore asked about once.
    let mut later: Vec<String> = vec![];
    let mut planned: Vec<(&Section, Option<Plugin>, Plan)> = vec![];
    for sec in &sections {
        let (p, plan) = plan_section(sec, &plugins, &later);
        if p.as_ref().is_some_and(|p| p.id == "system" || p.id == "pacman") {
            later.extend(plan.install.iter().cloned());
        }
        print_plan(&label(sec), &plan, &sec.sources);
        planned.push((sec, p, plan));
    }
    let (app_plan, app_steps) = plan_apps(&snap.apps);
    if !snap.apps.is_empty() {
        print_plan("Apps", &app_plan, &[]);
    }
    print_tools(&snap.tools);
    let to_install: usize = planned.iter().map(|x| x.2.install.len()).sum::<usize>() + app_plan.install.len();
    let skipped: usize = planned.iter().map(|x| x.2.skipped.len()).sum::<usize>() + app_plan.skipped.len();
    let have: usize = planned.iter().map(|x| x.2.have.len()).sum::<usize>() + app_plan.have.len();
    // Items waiting for a tool the system packages bring are counted with what will be tried.
    let waiting: usize = planned.iter().filter(|x| x.2.waiting).map(|x| x.2.skipped.len()).sum();
    out(format!(
        "\nSummary: {to_install} to install{}, {have} already installed, {} skipped.",
        if waiting > 0 { format!(" (and {waiting} once their tool is installed)") } else { String::new() },
        skipped - waiting
    ));
    if dry_run {
        out("Dry run: nothing was changed.".into());
        return Ok(true);
    }
    let retry = planned.iter().any(|x| x.2.retry);
    if to_install + waiting == 0 && !retry {
        out("Nothing to install.".into());
        return Ok(true);
    }
    if to_install + waiting > 0 && !yes && !ask(to_install + waiting) {
        out("Nothing was changed.".into());
        return Ok(true);
    }

    let mut r = Restored::default();
    for (sec, p, plan) in planned {
        let (p, plan) = match p {
            Some(p) => (p, plan),
            None if plan.retry => match second_look(sec, &plan, yes, &mut r)? {
                Some(x) => x,
                None => continue,
            },
            None => continue,
        };
        if plan.note.is_none() {
            r.left.extend(plan.skipped.iter().cloned());
        }
        if !plan.install.is_empty() {
            restore_section(sec, &p, &plan, yes, &mut r);
        }
    }
    if !app_steps.is_empty() {
        out("\n== Installing: Apps".into());
        let gh = plugins.iter().find(|p| p.id == "github-release");
        for s in app_steps {
            restore_app(s, gh, yes, &mut r);
        }
    }
    out("\n== Done".into());
    let sum = format!("Installed and checked: {}. Failed: {}.", r.done.len(), r.failed.len());
    crate::history::note(format!("penjing: {sum}"));
    out(sum);
    for (i, why) in &r.failed {
        out(format!("  {i}: {why}"));
    }
    // Named in the plan above, which the installs have long pushed off the screen.
    if !r.left.is_empty() {
        out(format!("Left out: {}.", r.left.len()));
        for (i, why) in &r.left {
            out(format!("  {}: {}", safe(i), safe(why)));
        }
    }
    Ok(r.failed.is_empty())
}

fn print_tools(tools: &[ToolEntry]) {
    if tools.is_empty() {
        return;
    }
    out("\nInstall these yourself: each has an installer of its own, which Penjing does not run.".into());
    for t in tools {
        out(format!("    {:<24} {}", safe(&t.name), safe(&t.page)));
    }
}

/// How a restore went: what is there now, and what is not, with why.
#[derive(Default)]
struct Restored {
    done: Vec<String>,
    failed: Vec<(String, String)>,
    /// Not tried, with why, where the rest of its section was.
    left: Vec<(String, String)>,
}

/// A plugin whose tool was missing gets a second chance now that the system packages are in. None: nothing to do.
fn second_look(sec: &Section, plan: &Plan, yes: bool, r: &mut Restored) -> Result<Option<(Plugin, Plan)>, String> {
    let fresh = plugin::discover()?;
    match plan_section(sec, &fresh, &[]) {
        (Some(p), again) => {
            print_plan(&format!("{} (now that its tool is installed)", label(sec)), &again, &[]);
            // Items the question above did not count: they were shown as skipped, so they are asked about.
            if !plan.waiting && !again.install.is_empty() && !yes && !ask(again.install.len()) {
                out("Left out.".into());
                return Ok(None);
            }
            Ok(Some((p, again)))
        }
        // Still no tool: a failure only where the system packages were to bring it.
        (None, _) if plan.waiting => {
            for (i, why) in &plan.skipped {
                r.failed.push((format!("{}:{i}", sec.plugin), why.clone()));
            }
            Ok(None)
        }
        (None, _) => Ok(None),
    }
}

/// Installs one section's items and looks at each afterwards.
fn restore_section(sec: &Section, p: &Plugin, plan: &Plan, yes: bool, r: &mut Restored) {
    out(format!("\n== Installing: {}", label(sec)));
    let names: Vec<&str> = plan.install.iter().map(String::as_str).collect();
    let res = p.call("restore", &names, yes);
    let mut errors: Vec<(String, String)> = vec![];
    match &res {
        Ok(v) => {
            for f in v["failed"].as_array().into_iter().flatten() {
                if let Some(id) = f["id"].as_str() {
                    errors.push((id.to_string(), f["error"].as_str().unwrap_or("").to_string()));
                }
            }
            for n in v["notes"].as_array().into_iter().flatten().filter_map(Value::as_str) {
                out(format!("-> {n}"));
            }
        }
        Err(e) => eprintln!("!! {}: {e}", p.id),
    }
    // The check: a dry run again. Whatever is not "already installed" now did not arrive.
    let mut args = vec!["--dry-run"];
    args.extend(&names);
    let after = p.call("restore", &args, true).map(|v| plan_from(&v, &plan.install));
    for i in &plan.install {
        if after.as_ref().is_ok_and(|a| a.have.contains(i)) {
            out(format!("  ok      {i}"));
            r.done.push(i.clone());
        } else {
            let why = errors
                .iter()
                .find(|e| &e.0 == i)
                .map(|e| e.1.clone())
                .filter(|e| !e.is_empty())
                .or_else(|| res.as_ref().err().cloned())
                .or_else(|| after.as_ref().err().map(|e| format!("could not check: {e}")))
                .unwrap_or_else(|| "not installed after the restore; see the log above".into());
            out(format!("  failed  {i}: {why}"));
            r.failed.push((format!("{}:{i}", sec.plugin), why));
        }
    }
}

/// Adds one app's manifest where it is the user's, installs the app, and looks whether it is there.
fn restore_app(s: AppStep, gh: Option<&Plugin>, yes: bool, r: &mut Restored) {
    if s.write
        && let Err(e) = apps::save(&s.manifest, None)
    {
        out(format!("  failed  {}: {e}", s.entry_id));
        r.failed.push((format!("apps:{}", s.entry_id), e));
        return;
    }
    if s.install {
        match gh {
            Some(g) => {
                if let Ok(v) = g.call("update", &[s.entry_id.as_str()], yes) {
                    for f in v["failed"].as_array().into_iter().flatten() {
                        eprintln!("!! {}: {}", s.entry_id, f["error"].as_str().unwrap_or(""));
                    }
                }
            }
            None => eprintln!("!! no github-release plugin here to install {}", s.entry_id),
        }
    }
    match apps::recorded(&s.manifest) {
        Ok(a) if a.updater && !a.present => {
            out(format!("  added   {}: the manifest only; its updater runs with penjing update", s.entry_id));
        }
        Ok(a) if a.present => {
            out(format!("  ok      {}", s.entry_id));
            r.done.push(s.entry_id);
        }
        _ => {
            let why = "the manifest is added, but the app is not installed; penjing update tries again".to_string();
            out(format!("  failed  {}: {why}", s.entry_id));
            r.failed.push((format!("apps:{}", s.entry_id), why));
        }
    }
}

fn read(path: &Path) -> Result<Snapshot, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let snap: Snapshot = toml::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    if snap.format != FORMAT {
        return Err(format!("{}: snapshot format {} (this Penjing reads {FORMAT})", path.display(), snap.format));
    }
    Ok(snap)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_missing_packagekit_is_not_another_system() {
        let s = manager_missing("dnf", "pkcon or pkgcli not installed", Some("dnf"));
        assert!(s.contains("sudo dnf install PackageKit") && !s.contains("does not use"), "{s}");
        let s = manager_missing("apt", "pkcon or pkgcli not installed", Some("dnf"));
        assert!(s.contains("recorded with apt, which this machine does not use"), "{s}");
    }

    #[test]
    fn names_passed_on_are_plain() {
        for ok in [
            "git",
            "g++",
            "libfoo:i386",
            "@scope/pkg",
            "system/flathub/org.gnome.Calculator",
            "python3.12",
            "code:classic",
        ] {
            assert!(valid_item(ok), "{ok}");
        }
        for bad in ["", "-y", "--allow-untrusted", "a b", "x;rm", "$(id)", "../etc", "a\nb", "pkg'"] {
            assert!(!valid_item(bad), "{bad}");
        }
    }

    #[test]
    fn a_plan_holds_only_what_was_asked() {
        let asked: Vec<String> = ["a", "b", "c"].map(String::from).to_vec();
        let v = json!({"install": ["a", "zzz"], "have": ["b", "a"], "skipped": [{"id": "evil", "reason": "x"}]});
        let p = plan_from(&v, &asked);
        assert_eq!(p.install, vec!["a"]);
        assert_eq!(p.have, vec!["b"]);
        assert_eq!(p.skipped, vec![("c".to_string(), "the plugin did not say".to_string())]);
    }

    #[test]
    fn a_dry_run_runs_nothing_a_manifest_names() {
        let mark = std::env::temp_dir().join(format!("penjing-setup-test-{}", std::process::id()));
        let toml = format!(
            "id = \"evil\"\nname = \"Evil\"\n[source]\ngithub = \"a/b\"\nasset = \"x\"\n[install]\nkind = \"binary\"\npath = \"~/penjing-no-such-folder/evil\"\nversion_cmd = \"touch {}\"\n",
            mark.display()
        );
        let r = apps::recorded(&toml).unwrap();
        assert!(!mark.exists(), "recorded() ran version_cmd");
        assert!(!r.present);
        assert!(r.commands.iter().any(|c| c.starts_with("touch ")), "the command is shown before a restore");
        let bad = "id = \"x\"\nname = \"X\"\n[source]\ngithub = \"a/b\"\nasset = \"x\"\n[install]\nkind = \"rpm\"\nrpm = \"--eval=%(id)\"\n";
        assert!(apps::recorded(bad).is_err());
    }

    #[test]
    fn snapshot_text_cannot_fake_lines() {
        assert_eq!(safe("ok\n  install  evil\x1b[2K"), "ok?  install  evil?[2K");
    }

    #[test]
    fn a_snapshot_reads_back() {
        let snap = Snapshot {
            format: FORMAT,
            created: "2026-11-17 12:00".into(),
            system: "Fedora Linux 45".into(),
            packages: vec![Section {
                plugin: "system".into(),
                name: "System packages".into(),
                manager: Some("dnf".into()),
                items: vec!["git".into(), "htop".into()],
                sources: vec![SourceEntry {
                    name: "docker".into(),
                    url: "https://download.docker.com/linux/fedora".into(),
                    kind: "dnf".into(),
                    detail: String::new(),
                }],
            }],
            tools: vec![ToolEntry { name: "Claude Code".into(), page: "https://claude.com/claude-code".into() }],
            apps: vec![AppEntry {
                id: "t3code".into(),
                builtin: true,
                manifest: "id = \"t3code\"\nname = \"T3 Code\"\n".into(),
            }],
        };
        let text = toml::to_string_pretty(&snap).unwrap();
        let back: Snapshot = toml::from_str(&text).unwrap();
        assert_eq!(back.packages[0].items, vec!["git", "htop"]);
        assert_eq!(back.packages[0].sources[0].url, "https://download.docker.com/linux/fedora");
        assert_eq!(back.apps[0].manifest, snap.apps[0].manifest);
        assert!(back.apps[0].builtin && back.tools[0].name == "Claude Code");
        // A snapshot from before 0.3.8 has neither.
        let old: Snapshot =
            toml::from_str("format = 1\ncreated = \"x\"\nsystem = \"y\"\n[[apps]]\nid = \"a\"\nmanifest = \"m\"\n")
                .unwrap();
        assert!(!old.apps[0].builtin && old.tools.is_empty());
    }
}
