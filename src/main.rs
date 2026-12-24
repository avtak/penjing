//! penjing: update and look after a Linux machine through plugins (contract: PLUGINS.md).

#![cfg_attr(not(test), warn(clippy::too_many_lines, clippy::unwrap_used))]

// Before the modules, so that they have it too.
/// println! that goes on quietly when the reader goes away (`penjing list | head`): a change keeps running to its
/// end, and to its history line, rather than stopping halfway because nobody reads its output.
macro_rules! say {
    ($($t:tt)*) => {{
        use std::io::Write as _;
        let _ = writeln!(std::io::stdout().lock(), $($t)*);
    }};
}

mod apps;
mod care;
mod catalogue;
mod config;
mod coverage;
mod doctor;
mod history;
mod icons;
mod info;
mod installed;
mod last_check;
mod mcp;
mod netguard;
mod paths;
mod plugin;
mod remind;
mod repos;
mod setup;
mod sources;
mod suggest;
mod uninstall;

use plugin::Plugin;
use serde_json::{Value, json};
use std::process::ExitCode;

const HELP: &str = "\
penjing: update everything on this machine, one plugin per source.

Usage:
  penjing doctor                      what a bug report needs: system, desktop, tools, sources, last failures
  penjing helper [--json]             is the optional root helper installed here, and the command that
                                      installs it
  penjing plugins [--json]            every plugin found, and whether it is on (--json: also each
                                      source's tool, version and where its updates come from)
  penjing setup-source ID [-y]        install what a source needs (snapd for Snap, say), with the
                                      password dialog
  penjing list   [--plugin ID] [--json]
  penjing check  [--plugin ID] [--json]
  penjing check --last --json         what the last full check found, at once, and whether it is old
  penjing update [--plugin ID] [-y] [--no-summary] [ITEM...]
                                      ITEM names need --plugin
  penjing add LINK|FILE [--write] [--file-only] [--json]
                                      find where an app's new versions come from (a GitHub
                                      or download page, a latest-version link, an update feed, or a
                                      downloaded .rpm or .AppImage) and draft its manifest;
                                      --write saves it and installs the file if not installed.
                                      A vendor with an official signed repository (repos/vendors.toml)
                                      gives a repository draft instead (a link by its address, a downloaded
                                      .rpm or .deb by its package name); --write adds it (penjing repo add),
                                      --file-only drafts the file's manifest instead
  penjing suggest LINK [--json]       put an app on the suggestions list for the user to look at (what an
                                      agent uses: https links to public addresses only; installs nothing)
  penjing suggestions [--json]        the apps suggested and waiting, with where their updates come from
  penjing suggestions accept ID [-y]  install a suggested app, exactly as it was shown
  penjing suggestions dismiss ID      take a suggestion off the list
  penjing get [--json]                apps to pick from, each published by its own maker: in a signed
                                      repository, or on Flathub, verified there
  penjing get ID [-y]                 install one of them
  penjing repo list [--json]          the vendors penjing knows, and which are added here
  penjing repo add ID [-y]            add a vendor's signed repository (key checked against its pinned
                                      fingerprint) and install its app; it then updates with System packages
  penjing repo remove ID              take the repository out again (the app stays)
  penjing coverage [--json]           installs no plugin updates, and Python left on an old version
  penjing coverage --known NAME       NAME is updated by hand: never name it again
  penjing coverage --forget NAME      take NAME off that list again
  penjing scan [--json]               look on GitHub for the source of each of those
  penjing care [--json]               settings: power mode, battery charge limit
  penjing checks [-p ID] [--json]     read-only checks: failed services, disk wear, battery health, boot time,
                                      filesystem errors (health); backup tools and what exists nowhere else (backup)
  penjing set SETTING VALUE           e.g. penjing set profile power-saver, penjing set charge-limit 80
  penjing stop APP                    stop a running app from the Memory list in `penjing care` [-y]
  penjing apps [--json]               the apps with a launcher (system packages, Flatpak, Snap, AppImages, apps
                                      penjing installs), each with its icon and size
  penjing uninstall ID --dry-run [--json]
                                      what removing an app would take with it, and the files it leaves behind
  penjing uninstall ID [-y] [--keep-leftovers | --leftovers PATH,PATH]
                                      remove it (system packages with the password dialog), move the leftovers
                                      you keep ticked to the Trash, and check that it is gone
  penjing go-back [ID] [-y]           put an app back to the version it had before its last update, from the copy
                                      kept then; without ID: the apps that can (apps Penjing unpacks itself)
  penjing files                       big files, duplicates, and old downloads and screenshots in your home folder
                                      (hidden folders left out)
  penjing trash PATH...               move files to the Trash; they can be restored [-y]
  penjing trash --old screenshots     the same for all screenshots (or downloads) older than 30 days [-y]
  penjing appdata [--json]            what hidden folders (app data, caches) hold, per app
  penjing appdata clear ID            move one cache folder to the Trash, e.g. .cache/pip [-y]
  penjing projects [--json]           your projects and the environments they use (Python, Node, Rust,
                                      Conda, images), and what uses each environment; reads only
  penjing clean --dry-run [--json]    what can be cleaned, and how much
  penjing clean [-y] [ITEM...]        clean all but the Trash, or the items named (trash empties it for good)
  penjing setup save [FILE]           record what is installed (packages, Flatpaks, Snaps, developer tools,
                                      your app manifests, GNOME extensions, extra repositories) in one file;
                                      default ~/.config/penjing/setup.toml
  penjing setup restore FILE --dry-run
                                      what a restore would install here, and what it skips and why
  penjing setup restore FILE [-y]     install it, then check that each item really arrived
  penjing enable ID | disable ID
  penjing mcp                         serve penjing to AI agents over MCP (stdio): reading tools, and
                                      changes the agent's client asks you about first; never permanent
                                      cleanups, repositories, installs or the password setting.
                                      (An agent with a shell acts as you: keep its shell prompts on.)
                                      Claude Code: claude mcp add --scope user penjing -- penjing mcp
  penjing remind                      check quietly and, if updates are waiting, send one desktop
                                      notification. Never asks for a password, never changes anything.
                                      A daily timer runs it when reminders are on
  penjing remind on | off             turn the daily reminder on or off (a systemd user timer)
  penjing remind status [--json]      is it on, and what was last seen
  penjing history [N] [--json]       the last N changes penjing made (default 50): when, who asked
                                      (window, command line, agent), what, and how it ended
  penjing --version

-y: answer yes to the question a change asks. With no terminal to ask on (a script, a pipe), an update, a cleanup, an
install, a removal, going back, a restore, stopping an app and moving files to the Trash are refused without it.
Settings (set, enable, disable, remind) and taking a repository out do not ask.

Plugins: PLUGINS.md. Config: ~/.config/penjing/config.toml";

#[derive(Default)]
struct Args {
    cmd: String,
    plugin: Option<String>,
    json: bool,
    yes: bool,
    /// update: no "== Done" block; a caller (update-all) prints its own.
    no_summary: bool,
    /// save-app: the downloaded file to install with the manifest.
    install_file: Option<String>,
    /// coverage: a name to mark as known.
    known: Option<String>,
    /// coverage: a name to take off that list.
    forget: Option<String>,
    /// check: the kept answer of the last one, at once.
    last: bool,
    /// clean: only show.
    dry_run: bool,
    /// trash: a whole group of old files (downloads, screenshots), and the newest time that may be among them.
    old: Option<String>,
    until: Option<String>,
    /// uninstall: leave the files the app leaves behind where they are.
    keep_leftovers: bool,
    /// uninstall: exactly these leftovers (the paths from --dry-run, comma separated).
    leftovers: Option<String>,
    rest: Vec<String>,
}

fn parse_args() -> Result<Args, String> {
    let mut it = std::env::args().skip(1);
    let mut a = Args::default();
    while let Some(x) = it.next() {
        match x.as_str() {
            "--json" => a.json = true,
            "--no-summary" => a.no_summary = true,
            "--write" | "--file-only" => a.rest.push(x.clone()),
            "-y" | "--yes" => a.yes = true,
            "--dry-run" => a.dry_run = true,
            "--last" => a.last = true,
            "--keep-leftovers" => a.keep_leftovers = true,
            "--leftovers" => a.leftovers = Some(it.next().ok_or("--leftovers needs a list of paths")?),
            "--old" => a.old = Some(it.next().ok_or("--old needs downloads or screenshots")?),
            "--until" => a.until = Some(it.next().ok_or("--until needs a time")?),
            "--forget" => a.forget = Some(it.next().ok_or("--forget needs a name")?),
            "--known" => a.known = Some(it.next().ok_or("--known needs a name")?),
            "--install-file" => a.install_file = Some(it.next().ok_or("--install-file needs a path")?),
            "--plugin" | "-p" => a.plugin = Some(it.next().ok_or("--plugin needs an ID")?),
            "-h" | "--help" => a.cmd = "help".into(),
            "-V" | "--version" => a.cmd = "version".into(),
            s if s.starts_with('-') => return Err(format!("Unknown option: {s} (see --help)")),
            _ if a.cmd.is_empty() => a.cmd = x,
            _ => a.rest.push(x),
        }
    }
    if a.cmd.is_empty() {
        a.cmd = "help".into();
    }
    Ok(a)
}

fn main() -> ExitCode {
    // Built-in plugins answer through the same contract as outside ones (plugins/github-release).
    let raw: Vec<String> = std::env::args().skip(1).collect();
    if raw.first().map(String::as_str) == Some("plugin-github-release") {
        return ExitCode::from(apps::main(&raw[1..]) as u8);
    }
    let args = match parse_args() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(2);
        }
    };
    // One change at a time: two updates at once would share the staging folder (apps.rs), and two package jobs
    // would wait on each other's lock. The lock goes when this process ends.
    let first = args.rest.first().map_or("", String::as_str);
    let accepting = match args.cmd.as_str() {
        "suggestions" => first == "accept",
        "get" | "go-back" | "setup-source" => !first.is_empty(),
        "setup" => first == "restore" && !args.dry_run,
        "repo" => matches!(first, "add" | "remove"),
        _ => false,
    };
    let _one = if (matches!(args.cmd.as_str(), "update" | "clean" | "uninstall") && !args.dry_run) || accepting {
        match one_at_a_time() {
            Ok(f) => f,
            Err(e) => {
                eprintln!("penjing: {e}");
                return ExitCode::from(1);
            }
        }
    } else {
        None
    };
    // An agent's suggestions are capped per day before they are recorded, so they cannot fill the history.
    if args.cmd == "suggest" && history::agent() && suggest::too_many_today() {
        eprintln!(
            "penjing: your agent made {} suggestions in the last 24 hours, which is the limit. Try again tomorrow.",
            suggest::MAX_PER_DAY
        );
        return ExitCode::from(2);
    }
    // A change goes into the history (history.rs): the command line as typed, and how it ended.
    let records = history::changes(
        &args.cmd,
        &args.rest,
        args.dry_run,
        args.known.is_some() || args.forget.is_some(),
        args.rest.iter().any(|x| x == "--write") || args.yes,
    ) && !args.rest.iter().any(|x| x == "-h" || x == "--help");
    if records {
        history::record(&raw, "started", None);
    }
    let result = run(args);
    if records {
        match &result {
            Ok(true) => history::record(&raw, "done", None),
            Ok(false) => history::record(&raw, "failed", None),
            Err(e) => history::record(&raw, "failed", Some(e)),
        }
    }
    match result {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(e) => {
            eprintln!("penjing: {e}");
            ExitCode::from(2)
        }
    }
}

/// Holds `penjing/busy.lock` in the state folder while a change runs. None when the lock cannot be made at all (a
/// read-only home): the change then runs as it did before the lock existed.
fn one_at_a_time() -> Result<Option<std::fs::File>, String> {
    let Some(dir) = paths::state_home().map(|s| s.join("penjing")) else { return Ok(None) };
    if std::fs::create_dir_all(&dir).is_err() {
        return Ok(None);
    }
    let Ok(f) = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(dir.join("busy.lock")) else {
        return Ok(None);
    };
    match f.try_lock() {
        Ok(()) => Ok(Some(f)),
        Err(std::fs::TryLockError::WouldBlock) => {
            Err("Penjing is already updating, cleaning or removing an app (in its window, the top bar or another terminal). Try again when it has finished.".into())
        }
        Err(_) => Ok(None),
    }
}

/// What the window and the command line keep for the user. `penjing mcp` marks every tool call as an agent's
/// (`PENJING_CALLER=agent`) and none of its tools reaches these commands; this refuses them to anything it marked
/// all the same. An agent that has a shell does not go through `penjing mcp` and is not stopped here (docs/SAFETY.md).
fn users_own(what: &str) -> Result<(), String> {
    if history::agent() {
        Err(format!("{what} is the user's to do, in Penjing's window or on the command line"))
    } else {
        Ok(())
    }
}

/// Ok(false) = it ran, but a plugin failed.
#[expect(clippy::too_many_lines, reason = "a table: one arm for each command")]
fn run(a: Args) -> Result<bool, String> {
    match a.cmd.as_str() {
        "help" => {
            say!("{HELP}");
            Ok(true)
        }
        "version" => {
            say!("penjing {}", env!("CARGO_PKG_VERSION"));
            Ok(true)
        }
        "plugins" => cmd_plugins(a.json),
        "doctor" => doctor::run(),
        "helper" => doctor::helper(a.json),
        "enable" | "disable" => {
            let id = a.rest.first().ok_or("enable and disable need a plugin ID")?;
            let p = plugin::find(id)?;
            // An agent switches update sources off, never a care plugin or the system's own packages. Switching one
            // back on is the user's: on, then update, would get round "not a source the user switched off".
            if history::agent() && (p.kind != "packages" || p.critical || a.cmd == "enable") {
                return Err(format!("{id} is the user's to switch, in Penjing's Preferences"));
            }
            config::set_enabled(id, a.cmd == "enable")?;
            say!("{id}: {}d", a.cmd);
            Ok(true)
        }
        "check" if a.last => {
            say!("{}", last_check::last());
            Ok(true)
        }
        "list" | "check" => cmd_query(&a),
        "add" => cmd_add(&a),
        "setup-source" => {
            users_own("installing what a source needs")?;
            let id = a.rest.first().ok_or("setup-source needs a plugin ID (see: penjing plugins)")?;
            sources::setup(id, a.yes)
        }
        "get" => match a.rest.as_slice() {
            [] => catalogue::list(a.json),
            [id] => {
                users_own("installing an app")?;
                catalogue::install(id, a.yes)
            }
            _ => Err("get [--json] | get ID [-y]".into()),
        },
        "repo" => match (a.rest.first().map(String::as_str), a.rest.get(1)) {
            (Some("list"), None) => repos::list(a.json),
            (Some("add"), Some(id)) if a.rest.len() == 2 => {
                users_own("adding a repository")?;
                repos::add(id, a.yes)
            }
            (Some("remove"), Some(id)) if a.rest.len() == 2 => {
                users_own("taking a repository out")?;
                repos::remove(id)
            }
            _ => Err("repo list [--json] | repo add ID [-y] | repo remove ID".into()),
        },
        "suggest" => match a.rest.as_slice() {
            [link] => suggest::suggest(link, a.json),
            _ => Err("suggest needs one link: https://... (a GitHub page or a download page)".into()),
        },
        "suggestions" => match a.rest.as_slice() {
            [] => suggest::list(a.json),
            [c, id] if c == "accept" => {
                users_own("installing a suggested app")?;
                match suggest::accept(id, a.yes)? {
                    suggest::Next::Done(ok) => Ok(ok),
                    // Its first install, as the window's Add does it: an update of that one app.
                    suggest::Next::Install(app) => cmd_update(&Args {
                        cmd: "update".into(),
                        plugin: Some("github-release".into()),
                        yes: true,
                        no_summary: true,
                        rest: vec![app],
                        ..Args::default()
                    }),
                }
            }
            [c, id] if c == "dismiss" => {
                users_own("dismissing a suggested app")?;
                suggest::dismiss(id)
            }
            _ => Err("suggestions [--json] | suggestions accept ID [-y] | suggestions dismiss ID".into()),
        },
        // The window's Save: the manifest (maybe edited by the user) on stdin.
        "save-app" => {
            users_own("saving an app's manifest and installing its file")?;
            let mut toml = String::new();
            std::io::Read::read_to_string(&mut std::io::stdin(), &mut toml).map_err(|e| e.to_string())?;
            match apps::save(&toml, a.install_file.as_deref()) {
                Ok(msg) => {
                    say!("{msg}");
                    Ok(true)
                }
                Err(e) => {
                    eprintln!("penjing: {e}");
                    Ok(false)
                }
            }
        }
        "update" => cmd_update(&a),
        "mcp" => mcp::serve(),
        "remind" => match a.rest.first().map(String::as_str) {
            None => remind::run(),
            Some("check") => remind::check_only(),
            Some("status") => remind::status(a.json),
            Some(w @ ("on" | "off")) => {
                if history::agent() {
                    return Err("the reminder switch is the user's to change".into());
                }
                remind::switch(w == "on")
            }
            _ => Err("remind | remind check | remind on | remind off | remind status [--json]".into()),
        },
        "history" => {
            let n = a.rest.first().and_then(|x| x.parse().ok()).unwrap_or(50);
            history::show(n, a.json)
        }
        "scan" => coverage::scan_sources(a.json),
        "care" => care::status(a.json),
        "checks" => care::checks(a.plugin.as_deref(), a.json),
        "set" => match a.rest.as_slice() {
            [s, _] if history::agent() && (s == "password" || s == "wait") => {
                Err(format!("the {s} setting is the user's to change"))
            }
            [s, v] => care::set(s, v),
            _ => Err("set needs a setting and a value: penjing set profile balanced".into()),
        },
        "stop" => match a.rest.as_slice() {
            [id] => care::stop(id, a.yes),
            _ => Err("stop needs one app from the list: penjing stop 'app:Calculator'".into()),
        },
        "apps" => installed::run(a.json),
        // Uninstalling is the user's: an agent reads the list (list_apps) and the plan (its dry run), nothing more.
        "uninstall" if history::agent() && !a.dry_run => {
            Err("uninstalling an app is the user's to do, in Penjing's Apps".into())
        }
        "uninstall" => match a.rest.as_slice() {
            [id] => uninstall::run(id, a.dry_run, a.json, a.yes, a.keep_leftovers, a.leftovers.as_deref()),
            _ => Err("uninstall needs one app from the list: penjing uninstall system:cowsay --dry-run".into()),
        },
        "go-back" => {
            if !a.rest.is_empty() {
                users_own("putting an app back to an older version")?;
            }
            apps::go_back(&a.rest, a.yes, a.json)
        }
        "files" => care::files(a.json),
        "trash" => {
            users_own("moving files to the Trash")?;
            match &a.old {
                Some(_) if !a.rest.is_empty() => Err("trash takes files, or --old and one group, not both".into()),
                Some(g) => care::trash_old(g, a.until.as_deref(), a.yes),
                None => care::trash(&a.rest, a.yes),
            }
        }
        "appdata" => match a.rest.as_slice() {
            [] => care::appdata(a.json),
            [c, id] if c == "clear" => {
                users_own("clearing a cache")?;
                care::appdata_clear(id, a.yes)
            }
            _ => Err("appdata takes nothing, or clear and one cache: penjing appdata clear .cache/pip".into()),
        },
        "projects" => care::projects(a.json),
        "clean" => care::clean(a.plugin.as_deref(), &a.rest, a.dry_run, a.yes, a.json),
        "setup" => match a.rest.first().map(String::as_str) {
            Some("save") if a.rest.len() <= 2 => setup::save(a.rest.get(1).map(String::as_str)),
            Some("restore") if a.rest.len() <= 2 => {
                if !a.dry_run {
                    users_own("restoring a setup")?;
                }
                setup::restore(a.rest.get(1).map(String::as_str), a.dry_run, a.yes)
            }
            _ => Err("setup save [FILE] | setup restore FILE [--dry-run] [-y]".into()),
        },
        "coverage" if a.forget.is_some() => {
            let n = a.forget.as_deref().unwrap_or("");
            if config::remove_known(n)? {
                say!("{n}: off the by-hand list. Penjing names it again while no source updates it.");
                Ok(true)
            } else {
                Err(format!("{n} is not on the by-hand list. See: penjing coverage"))
            }
        }
        "coverage" => match &a.known {
            Some(n) => {
                config::add_known(n)?;
                say!("{n}: marked as known; coverage will not name it again.");
                Ok(true)
            }
            None => coverage::run(a.json),
        },
        other => Err(format!("Unknown command: {other} (see --help)")),
    }
}

/// The plugins a command acts on: one named plugin, or every one that is on and usable.
fn selected(a: &Args, sub: &str) -> Result<Vec<Plugin>, String> {
    if let Some(id) = &a.plugin {
        let p = plugin::find(id)?;
        if !p.answers(sub) {
            return Err(format!("{id} does not answer `{sub}`"));
        }
        return Ok(vec![p]);
    }
    if !a.rest.is_empty() {
        return Err("Item names need --plugin ID".into());
    }
    let cfg = config::load()?;
    Ok(plugin::discover()?
        .into_iter()
        .filter(|p| !cfg.disabled.contains(&p.id) && p.answers(sub) && p.usable().is_ok())
        .collect())
}

fn heading(p: &Plugin) {
    eprintln!("\n\x1b[1m== {}\x1b[0m", p.name);
}

fn cmd_plugins(as_json: bool) -> Result<bool, String> {
    let cfg = config::load()?;
    let (ps, shadows) = plugin::discover_all()?;
    if as_json {
        let rows: Vec<Value> = ps
            .iter()
            .map(|p| {
                let usable = p.usable();
                let (state, why) = if cfg.disabled.contains(&p.id) {
                    ("off", None)
                } else {
                    match &usable {
                        Ok(()) => ("on", None),
                        Err(w) => ("skipped", Some(w.clone())),
                    }
                };
                let mut row =
                    json!({"id": p.id, "name": p.name, "kind": p.kind, "state": state, "why": why, "manual": p.manual});
                if p.kind == "packages"
                    && let (Some(o), Value::Object(more)) = (row.as_object_mut(), sources::describe(p, usable.is_ok()))
                {
                    o.extend(more);
                }
                row
            })
            .collect();
        let shadowed: Vec<Value> =
            shadows.iter().map(|s| json!({"id": s.id, "used": s.used, "hidden": s.hidden, "text": s.text()})).collect();
        say!("{}", json!({ "plugins": rows, "shadowed": shadowed }));
        return Ok(true);
    }
    if ps.is_empty() {
        say!("No plugins found. Search path: PLUGINS.md, \"Where penjing finds plugins\".");
    }
    for p in ps {
        let state = if cfg.disabled.contains(&p.id) {
            "off".to_string()
        } else {
            match p.usable() {
                Ok(()) => "on".into(),
                Err(why) => format!("skipped: {why}"),
            }
        };
        say!("{:<16} {:<9} {:<28} {}", p.id, p.kind, p.name, state);
    }
    for s in &shadows {
        say!("Note: {}.", s.text());
    }
    Ok(true)
}

fn cmd_query(a: &Args) -> Result<bool, String> {
    let mut ok = true;
    let mut all = vec![];
    let began = last_check::now();
    // What a check finds is also the reminder's count (the top bar icon shows it): the sources `remind` counts.
    let mut counts: Vec<(String, Option<usize>)> = vec![];
    let off =
        if a.cmd == "check" { config::load().map(|c| c.disabled).unwrap_or_default() } else { Default::default() };
    let counted = |p: &Plugin| a.cmd == "check" && !p.manual && p.kind == "packages" && !off.contains(&p.id);
    for p in selected(a, &a.cmd)? {
        if !a.json {
            heading(&p);
        }
        match p.call(&a.cmd, &[], a.yes) {
            Ok(mut v) => {
                if counted(&p) {
                    counts.push((p.id.clone(), Some(remind::count_updates(&v))));
                }
                if !a.json {
                    print_result(&a.cmd, &v);
                }
                if a.cmd == "check" {
                    info::add_pages(&p.id, &mut v); // also for the kept answer, which the window shows
                }
                all.push(json!({"plugin": p.id, "name": p.name, "manual": p.manual, "result": v}));
            }
            Err(e) => {
                ok = false;
                if counted(&p) {
                    counts.push((p.id.clone(), None));
                }
                eprintln!("!! {}: {e}", p.id);
                all.push(json!({"plugin": p.id, "name": p.name, "manual": p.manual, "error": e}));
            }
        }
    }
    if a.cmd == "check" && !counts.is_empty() {
        remind::note_check(&counts, a.plugin.is_none());
    }
    match (a.cmd.as_str(), &a.plugin) {
        ("check", None) => last_check::keep(&all, began),
        ("check", Some(_)) => last_check::keep_some(&all, began),
        _ => {}
    }
    if a.json {
        say!("{}", json!({ "plugins": all }));
    }
    Ok(ok)
}

fn print_result(sub: &str, v: &Value) {
    let key = if sub == "list" { "items" } else { "updates" };
    let rows = v[key].as_array().cloned().unwrap_or_default();
    // Waiting but not installable yet (a dependency no repository has, a hold), with the reason and what to do.
    let held = |v: &Value| {
        for h in v["held"].as_array().into_iter().flatten() {
            let s = |k: &str| h[k].as_str().unwrap_or("?").to_string();
            say!(
                "  {:<52} {} -> {}  (can't be installed yet: {}{})",
                s("name"),
                s("installed"),
                s("available"),
                s("reason"),
                h["next"].as_str().map_or(String::new(), |n| format!(". {n}"))
            );
        }
        for e in v["errors"].as_array().into_iter().flatten() {
            say!("  {:<52} couldn't check: {}", e["name"].as_str().unwrap_or("?"), e["error"].as_str().unwrap_or("?"));
        }
    };
    let errors = v["errors"].as_array().is_some_and(|e| !e.is_empty());
    if rows.is_empty() {
        say!(
            "{}",
            if sub == "list" {
                "Nothing installed."
            } else if errors {
                "Nothing to update that could be checked."
            } else {
                "Up to date."
            }
        );
        held(v);
        return;
    }
    for r in rows {
        let s = |k: &str| r[k].as_str().unwrap_or("").to_string();
        let label =
            if s("name").is_empty() || s("name") == s("id") { s("id") } else { format!("{} [{}]", s("name"), s("id")) };
        if sub == "list" {
            say!("  {:<52} {}", label, s("version"));
        } else {
            let have = r["installed"].as_str().unwrap_or("?");
            say!("  {:<52} {} -> {}", label, have, s("available"));
        }
    }
    held(v);
}

fn cmd_update(a: &Args) -> Result<bool, String> {
    // An agent (penjing mcp) updates only sources that are on, and never a manual one (firmware): those are the
    // user's to choose.
    if history::agent()
        && let Some(id) = &a.plugin
    {
        let p = plugin::find(id)?;
        if config::load()?.disabled.contains(id) {
            return Err(format!("{id} is switched off; only the user can update it"));
        }
        if p.manual {
            return Err(format!("{id} is installed only when the user asks (firmware); not by an agent"));
        }
        if p.kind != "packages" {
            return Err(format!("{id} is not an update source"));
        }
    }
    let mut ran = Ran::default();
    for p in selected(a, "update")? {
        if !update_source(a, &p, &mut ran)? {
            break;
        }
    }
    let Ran { failed, notes } = ran;
    if !a.no_summary {
        eprintln!("\n\x1b[1m== Done\x1b[0m");
    }
    for n in &notes {
        say!("-> {n}");
    }
    if failed.is_empty() {
        if !a.no_summary {
            say!("All steps OK.");
        }
        Ok(true)
    } else {
        say!("Failed: {}", failed.join(" "));
        Ok(false)
    }
}

/// What an update run has to say at its end.
#[derive(Default)]
struct Ran {
    failed: Vec<String>,
    notes: Vec<String>,
}

/// Updates one source: asks what is new, leaves open apps alone, asks the user, installs. False: a critical source
/// failed, and nothing else may change after it.
fn update_source(a: &Args, p: &plugin::Plugin, ran: &mut Ran) -> Result<bool, String> {
    heading(p);
    if p.manual && a.plugin.is_none() {
        match p.call("check", &[], a.yes) {
            Ok(v) => {
                print_result("check", &v);
                // Only when there is something to install: after "Up to date." the hint read as a contradiction.
                if v["updates"].as_array().is_some_and(|u| !u.is_empty()) {
                    say!("-> Only checked. Install with: penjing update -p {}", p.id);
                }
            }
            Err(e) => eprintln!("!! {}: check failed: {e}", p.id),
        }
        return Ok(true);
    }
    // Ask what is new first, so an app that is open can be left alone.
    let want: Vec<String> = if !a.rest.is_empty() {
        a.rest.clone()
    } else if p.answers("check") {
        match p.call("check", &[], a.yes) {
            Ok(v) => {
                print_result("check", &v);
                ids(&v["updates"])
            }
            Err(e) => {
                eprintln!("!! {}: check failed: {e}", p.id);
                ran.failed.push(p.id.clone());
                if p.critical {
                    eprintln!("!! {} is critical; stopping before anything else changes.", p.id);
                    return Ok(false);
                }
                return Ok(true);
            }
        }
    } else {
        vec![]
    };
    if p.answers("check") && want.is_empty() {
        return Ok(true); // print_result said "Up to date."
    }
    let mut go = want.clone();
    if p.answers("running") {
        go.retain(|id| match p.call("running", &[id.as_str()], a.yes) {
            Ok(v) if v["running"] == json!(true) => {
                say!("-> {id} is open, skipped. Close it and run: penjing update -p {} {id}", p.id);
                false
            }
            _ => true,
        });
        if go.is_empty() {
            return Ok(true);
        }
    }
    // Ask, as dnf did in update-all. -y is yes; with no terminal and no -y it is an error, not a yes.
    let question = if p.answers("check") {
        format!("Install {} update(s) from {}?", go.len(), p.name)
    } else {
        format!("Run the updaters of {}?", p.name) // no check: the count is unknown
    };
    if !care::confirm(&question, a.yes, true)? {
        say!("-> Skipped.");
        return Ok(true);
    }
    // Everything new: no names, so the plugin can do one transaction.
    let names: Vec<&str> =
        if a.rest.is_empty() && go.len() == want.len() { vec![] } else { go.iter().map(String::as_str).collect() };
    match p.call("update", &names, a.yes) {
        Ok(v) => {
            report_update(p, &v, &go, ran);
        }
        Err(e) => {
            eprintln!("!! {}: update failed: {e}", p.id);
            history::note(format!("{}: update failed: {e}", p.id));
            ran.failed.push(p.id.clone());
            if p.critical {
                eprintln!("!! {} is critical; stopping before anything else changes.", p.id);
                return Ok(false);
            }
        }
    }
    Ok(true)
}

/// One source's answer: what it updated, what failed, and what the user must read.
fn report_update(p: &plugin::Plugin, v: &Value, go: &[String], ran: &mut Ran) {
    let up: Vec<&str> = v["updated"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let failed_here = v["failed"].as_array().is_some_and(|f| !f.is_empty());
    if !up.is_empty() {
        history::note(format!("{}: updated {}", p.id, up.join(", ")));
    } else if !failed_here {
        // Some plugins do not list what they updated (flatpak, uv): what was asked for, then.
        history::note(format!(
            "{}: asked to update {}",
            p.id,
            if go.is_empty() { "everything waiting".into() } else { go.join(", ") }
        ));
    }
    for f in v["failed"].as_array().into_iter().flatten() {
        let id = f["id"].as_str().unwrap_or("?");
        eprintln!("!! {id}: {}", f["error"].as_str().unwrap_or(""));
        history::note(format!("{}: {id} failed: {}", p.id, f["error"].as_str().unwrap_or("")));
        ran.failed.push(format!("{}:{id}", p.id));
    }
    // Each note shows in its plugin's section. One that asks the user to act
    // (reboot, restart an app) is repeated at the end, where it is not missed.
    for n in v["notes"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        say!("-> {n}");
        if n.contains("Reboot") || n.contains("Restart") {
            ran.notes.push(n.to_string());
        }
    }
}

fn cmd_add(a: &Args) -> Result<bool, String> {
    let link = a.rest.iter().find(|x| !x.starts_with("--")).ok_or("add needs a link or a file: a GitHub repo, a download page, a \"latest\" link, an update feed, or a downloaded .rpm or .AppImage")?;
    let write = a.rest.iter().any(|x| x == "--write") || a.yes;
    if write {
        users_own("adding an app or a repository")?;
    }
    let file_only = a.rest.iter().any(|x| x == "--file-only");
    // A vendor with an official signed repository: that first, not a manifest. A link is matched by its address, a
    // downloaded .rpm or .deb by the package name (or homepage) in its header; nothing is fetched until the
    // repository is added. --file-only skips this, for installing just the file.
    let mut repo_note = None;
    let local = std::path::Path::new(link.strip_prefix("file://").unwrap_or(link));
    let from_file = !link.contains("://") || link.starts_with("file://");
    let canon = if from_file { std::fs::canonicalize(local).ok() } else { None };
    let vendor = if file_only {
        None
    } else if from_file {
        canon
            .as_deref()
            .and_then(repos::file_package)
            .and_then(|(name, ver, url)| repos::vendor_for_package(&name, &url).map(|v| (v, Some((name, ver)))))
    } else {
        repos::match_link(link).map(|v| (v, None))
    };
    if let Some((v, pkg)) = vendor {
        match repos::system()
            .ok_or_else(|| "this system has no dnf, apt or zypper".to_string())
            .and_then(|s| repos::resolve(&v, &s))
        {
            Ok(def) => {
                // From a file: the file stays the second choice, as the manifest drafted for it.
                let file_draft = match (&pkg, &canon) {
                    (Some(_), Some(p)) => apps::add(&p.to_string_lossy()).ok(),
                    _ => None,
                };
                return cmd_add_repo(a, &def, write, pkg, file_draft);
            }
            Err(why) => repo_note = Some(format!("{why}, so Penjing looks for another way to keep it up to date.")),
        }
    }
    let d = match apps::add(link) {
        Ok(mut d) => {
            d.notes.splice(0..0, repo_note);
            d
        }
        Err(e) => {
            let e = match repo_note {
                Some(n) => format!("{n} {e}"),
                None => e,
            };
            if a.json {
                say!("{}", json!({ "error": e }));
            } else {
                eprintln!("penjing: {e}");
            }
            return Ok(false);
        }
    };
    if a.json {
        let path = apps::manifest_path(&d.id);
        say!(
            "{}",
            json!({"toml": d.toml, "id": d.id, "notes": d.notes, "installed": d.installed, "file": d.file, "path": path})
        );
        return Ok(true);
    }
    for n in &d.notes {
        eprintln!("-> {n}");
    }
    say!("{}", d.toml);
    if !write {
        eprintln!(
            "Not saved. Check the lines above, then run again with --write to save it as {}.",
            apps::manifest_path(&d.id).display()
        );
        if d.file.is_some() {
            eprintln!("--write also installs the file, because the app is not installed yet.");
        }
        return Ok(true);
    }
    match apps::save(&d.toml, d.file.as_deref()) {
        Ok(msg) => {
            say!("{msg}");
            Ok(true)
        }
        Err(e) => {
            eprintln!("penjing: {e}");
            Ok(false)
        }
    }
}

fn cmd_add_repo(
    a: &Args,
    def: &repos::Def,
    write: bool,
    pkg: Option<(String, String)>,
    file: Option<apps::Draft>,
) -> Result<bool, String> {
    let mut draft = repos::draft(def);
    if let Some((name, ver)) = &pkg {
        let v = &def.vendor;
        let mut notes = vec![Value::from(format!(
            "This file is {}'s own package ({name} {ver}). Adding {}'s official repository installs the same app and keeps it up to date; installing only this file leaves it without updates.",
            v.name, v.name
        ))];
        notes.extend(draft["notes"].as_array().cloned().unwrap_or_default());
        draft["notes"] = Value::from(notes);
        // The second choice: the manifest drafted for the file, as `penjing add FILE` gives it (Save installs it).
        if let Some(f) = file {
            draft["toml"] = Value::from(f.toml);
            draft["file"] = json!(f.file);
            draft["path"] = json!(apps::manifest_path(&f.id));
            draft["file_installed"] = Value::from(f.installed);
        }
    }
    if a.json {
        say!("{draft}");
        return Ok(true);
    }
    for n in draft["notes"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        eprintln!("-> {n}");
    }
    let r = &draft["repo"];
    let s = |k: &str| r[k].as_str().unwrap_or("").to_string();
    say!("Vendor:      {} (official signed repository)", s("name"));
    say!("Repository:  {} {} {}", s("url"), s("suite"), s("components"));
    say!("Key:         {}", s("key_url"));
    say!("Fingerprint: {}", def.fingerprints.join(", "));
    say!("Package:     {}", s("package"));
    say!("File:        {}", s("file"));
    if !write {
        eprintln!(
            "Not added. Run `penjing repo add {}` (or this again with --write) to add it and install {}.",
            def.vendor.id, def.vendor.package
        );
        if pkg.is_some() {
            eprintln!(
                "To install only this file instead (no updates): penjing add {link} --file-only --write",
                link = a.rest.iter().find(|x| !x.starts_with("--")).map_or("FILE", String::as_str)
            );
        }
        return Ok(true);
    }
    repos::add(&def.vendor.id, true)
}

/// The ids of `check` rows to install. A row marked "unsure" (its version order is not known, so it could be
/// a downgrade) is only shown; its own button in the window, or naming its id, installs it.
fn ids(v: &Value) -> Vec<String> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter(|r| r["unsure"] != json!(true))
        .filter_map(|r| r["id"].as_str().map(String::from))
        .collect()
}
