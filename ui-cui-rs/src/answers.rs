//! Between the frames: takes the engine's finished answers, and starts what drawing asked for.

use crate::cui::{LogLevel, Tone, Ui};
use crate::engine::{Task, says_error};
use crate::state::{Act, Action, App, Cmd, Confirm, Data, ReadKind, View};
use crate::{add, cui, desktop, model, util};

/// As the engine's own measure for an old check (src/last_check.rs), in seconds.
const CHECK_AGAIN_AFTER: i64 = 20 * 3600;

pub(crate) fn start_read(d: &mut Data, v: &mut View, k: ReadKind) {
    let eng = d.eng.clone();
    match k {
        ReadKind::Check => d.check.start(&eng, &["check", "--json"], 600),
        ReadKind::LastCheck => d.last.start(&eng, &["check", "--last", "--json"], 30),
        ReadKind::Care => {
            d.care.start(&eng, &["care", "--json"], 120);
            d.clean.start(&eng, &["clean", "--dry-run", "--json"], 300);
        }
        ReadKind::Checks => d.checks.start(&eng, &["checks", "--json"], 180),
        ReadKind::Clean => d.clean.start(&eng, &["clean", "--dry-run", "--json"], 300),
        ReadKind::Plugins => d.plugins.start(&eng, &["plugins", "--json"], 60),
        ReadKind::Repos => d.repos.start(&eng, &["repo", "list", "--json"], 120),
        ReadKind::History => d.history.start(&eng, &["history", "200", "--json"], 30),
        ReadKind::Coverage => d.coverage.start(&eng, &["coverage", "--json"], 300),
        ReadKind::Scan => d.scan.start(&eng, &["scan", "--json"], 600),
        ReadKind::Remind => d.remind.start(&eng, &["remind", "status", "--json"], 30),
        ReadKind::Helper => d.helper.start(&eng, &["helper", "--json"], 30),
        ReadKind::Apps => d.apps.start(&eng, &["apps", "--json"], 120),
        ReadKind::Suggestions => d.suggestions.start(&eng, &["suggestions", "--json"], 30),
        ReadKind::Get => d.get.start(&eng, &["get", "--json"], 60),
        ReadKind::Logos => d.logos.start(&eng, &["logos", "--json"], 180),
        ReadKind::Packages => d.packages.start(&eng, &["packages", "--json"], 120),
        ReadKind::Older => {
            let name = v.older.name.clone();
            if !d.older.busy() && crate::util::safe_arg(&name) {
                d.older.data = None;
                d.older.err.clear();
                d.older.start(&eng, &["packages", "older", &name, "--json"], 120);
                d.older_for = name;
            }
        }
        ReadKind::BackPlan => {
            let (name, pick) = (v.older.name.clone(), v.older.pick.clone());
            if !d.back_plan.busy() && crate::util::safe_arg(&name) && crate::util::safe_arg(&pick) {
                d.back_plan.data = None;
                d.back_plan.err.clear();
                d.back_plan.start(&eng, &["packages", "older", &name, &pick, "--json"], 180);
                d.back_plan_for = (name, pick);
            }
        }
        ReadKind::Found => {
            let text = v.packages.asked.clone();
            if !d.found.busy() && crate::util::safe_arg(&text) {
                d.found.data = None;
                d.found.err.clear();
                d.found.start(&eng, &["packages", "search", &text, "--json"], 120);
                d.found_for = text;
            }
        }
        ReadKind::Projects => {
            d.projects.start(&eng, &["projects", "--json"], 180);
            d.git.start(&eng, &["projects", "git", "--json"], 180);
        }
        ReadKind::Git => d.git.start(&eng, &["projects", "git", "--json"], 180),
        ReadKind::Plan => {
            // The plan of the app in the dialog; one for another app is dropped.
            if let Some(t) = &v.apps.target
                && !d.plan.busy()
                && crate::util::safe_arg(&t.id)
            {
                d.plan.data = None;
                d.plan.err.clear();
                d.plan_for.clone_from(&t.id);
                d.plan.start(&eng, &["uninstall", &t.id, "--dry-run", "--json"], 180);
            }
        }
        ReadKind::Look => {
            d.files.start(&eng, &["files", "--json"], 600);
            if !d.appdata.busy() {
                d.appdata_progress.clear();
            }
            d.appdata.start(&eng, &["appdata", "--json"], 600);
            v.trashed.clear(); // the new answer says what is still there (a file may have been restored)
            v.cleared.clear();
        }
    }
}

fn after_care(d: &mut Data, v: &mut View) {
    let Some(care) = &d.care.data else { return };
    v.startup_on =
        care.result("startup").map(|r| r.settings.iter().map(model::Setting::value_bool).collect()).unwrap_or_default();
    if let Some(p) = care.setting("power", "profile") {
        let cur = p.value_str();
        v.power_idx = p.options.iter().position(|o| *o == cur).unwrap_or(0);
    }
    if let Some(l) = care.setting("battery", "charge-limit") {
        v.charge = l.value_num().unwrap_or(80.0) as f32;
        v.charge_now = v.charge;
        d.has_battery = true;
    }
    v.ask_password = care.setting("passwords", "password").is_some_and(|p| p.value_str() == "Ask every time");
    v.extra_num.clear(); // edits start again from what is really set
}

fn after_clean(d: &Data, v: &mut View) {
    v.clean_tick = d
        .clean
        .data
        .as_ref()
        .map(|c| c.items.iter().map(model::CleanItem::ticked_at_first).collect())
        .unwrap_or_default();
}

fn after_plugins(d: &Data, v: &mut View) {
    v.plugin_on =
        d.plugins.data.as_ref().map(|p| p.plugins.iter().map(|r| r.state == "on").collect()).unwrap_or_default();
}

fn log_line(v: &mut View, ui: &Ui, lv: LogLevel, s: &str) {
    v.log.append(lv, s, ui.time());
}

/// Takes what the engine finished since the last frame.
pub(crate) fn poll(ui: &Ui, app: &mut App) {
    let (d, v) = (&mut app.d, &mut app.v);
    reads_ended(d, v);
    check_when_old(d, v);
    version_ended(d, v);
    for (err, line) in d.eng.drain_log() {
        let lv = if says_error(&line) {
            LogLevel::Error
        } else if err && line.contains("warning") {
            LogLevel::Warn
        } else {
            LogLevel::Info
        };
        log_line(v, ui, lv, &line);
    }

    job_ended(ui, d, v);
    let mut i = 0;
    while i < d.acts.len() {
        if d.acts[i].task.done() {
            let a = d.acts.remove(i);
            act_ended(ui, d, v, &a);
        } else {
            i += 1;
        }
    }
    add::poll(d, v);
}

/// The window opens with what the last check found. It looks again when that is old, or when there is none (the first
/// start, or an engine that keeps none).
fn last_check_read(d: &mut Data, v: &mut View) {
    let last = d.last.data.take().filter(|l| l.checked > 0.0);
    let fresh = last.as_ref().is_some_and(|l| !l.old);
    if let Some(l) = last
        && d.check.data.is_none()
    {
        d.check.data = Some(l.check);
        d.checked_at = Some(l.checked as i64);
        start_read(d, v, ReadKind::Coverage);
    }
    if !fresh {
        start_read(d, v, ReadKind::Check);
    }
}

/// A window that stays open looks again after most of a day. Not after a check that failed: then the user asks.
fn check_when_old(d: &mut Data, v: &mut View) {
    let old = d.checked_at.is_some_and(|t| util::now() - t > CHECK_AGAIN_AFTER);
    if old && !d.check.busy() && d.check.err.is_empty() && !d.job_busy() {
        start_read(d, v, ReadKind::Check);
    }
}

/// The engine's answers to what the window asked to read.
fn reads_ended(d: &mut Data, v: &mut View) {
    if d.last.take("check --last") {
        last_check_read(d, v);
    }
    if d.check.take("check") {
        d.checked_at = Some(util::now());
        start_read(d, v, ReadKind::Coverage);
        // A check gives an app without a logo its own (src/apps/commands.rs).
        if d.apps.data.is_some() {
            start_read(d, v, ReadKind::Apps);
        }
    }
    d.coverage.take("coverage");
    if d.care.take("care") {
        after_care(d, v);
    }
    d.checks.take("checks");
    if d.clean.take("clean") {
        after_clean(d, v);
    }
    if d.plugins.take("plugins") {
        after_plugins(d, v);
    }
    d.repos.take("repo list");
    d.history.take("history");
    d.files.take("files");
    if let Some(t) = &d.appdata.task
        && !t.done()
    {
        d.appdata_progress = t.progress();
    }
    d.appdata.take("appdata");
    d.scan.take("scan");
    d.helper.take("helper");
    if d.remind.take("remind status") {
        v.remind_on = d.remind.data.as_ref().is_some_and(|r| r.on);
    }
    d.apps.take("apps");
    d.projects.take("projects");
    d.git.take("projects git");
    d.plan.take("uninstall");
    d.suggestions.take("suggestions");
    // Pictures that are missing are fetched while the list shows already; once in a window's life, also when some fail.
    if d.get.take("get")
        && d.logos.data.is_none()
        && d.logos.err.is_empty()
        && d.get.data.as_ref().is_some_and(|c| c.logos_missing > 0)
    {
        start_read(d, v, ReadKind::Logos);
    }
    if d.logos.take("logos") && d.logos.data.as_ref().is_some_and(|l| l.fetched > 0) {
        start_read(d, v, ReadKind::Get);
    }
    d.packages.take("packages");
    d.found.take("packages search");
    d.older.take("packages older");
    d.back_plan.take("packages older");
}

/// The installed version, asked at the start and after every job.
fn version_ended(d: &mut Data, v: &mut View) {
    if d.version_task.as_ref().is_some_and(Task::done)
        && let Some(t) = d.version_task.take()
    {
        if t.ok() {
            d.version_now = t.last_stdout();
            if d.version.is_empty() {
                d.version = d.version_now.clone();
            }
        }
        // Its own update is done and the new version answers: open it, as the question said.
        if std::mem::take(&mut d.own_update) && d.newer_installed() {
            v.reopen = true;
        }
    }
}

/// The long job is done (an update, a cleanup): say how it went, and read again what it changed.
fn job_ended(ui: &Ui, d: &mut Data, v: &mut View) {
    if d.job.as_ref().is_some_and(|(t, _)| t.done())
        && let Some((t, label)) = d.job.take()
    {
        let ok = t.ok();
        let note = d.job_note.take();
        d.own_update &= ok; // a failed one: the toast and the log say so, and the window stays
        d.version_task = Some(d.eng.run(&["--version"], false, None));
        let waits = v.waits.after(&label, &String::from_utf8_lossy(&t.stdout()));
        let end = if ok { "=== done" } else { "=== failed" };
        log_line(v, ui, if ok { LogLevel::Info } else { LogLevel::Error }, format!("{end} {waits}").trim_end());
        // A cleanup ends with what it freed, measured on the disk ("-> Freed about 1.2 GB."): that is the toast.
        let freed = (label == "Cleanup")
            .then(|| {
                String::from_utf8_lossy(&t.stdout())
                    .lines()
                    .rev()
                    .find_map(|l| l.strip_prefix("-> Freed").map(|r| format!("Freed{r}")))
            })
            .flatten();
        if ok {
            offer_build(v, &label);
        }
        if ok && let Some(n) = note {
            log_line(v, ui, LogLevel::Info, &n);
            ui.toast(&n, None, Tone::Success);
        } else if let Some(f) = freed {
            ui.toast(
                &format!("Cleanup {}. {f}", if ok { "done" } else { "partly failed (see the log)" }),
                None,
                if ok { Tone::Success } else { Tone::Danger },
            );
        } else if ok && !waits.is_empty() {
            // Nothing broke: its row says what it waits for.
            let rest = if label == crate::waits::ALL { "Everything else is updated. " } else { "" };
            ui.toast(&format!("{rest}{waits}"), None, Tone::Neutral);
        } else if ok {
            ui.toast(&format!("{label}: done"), None, Tone::Success);
        } else {
            ui.toast(&format!("{label}: failed. See the log."), None, Tone::Danger);
        }
        start_read(d, v, ReadKind::Check);
        start_read(d, v, ReadKind::Care);
        // A source set up, an app's repository added: the Sources page says what is there now.
        start_read(d, v, ReadKind::Plugins);
        if d.repos.data.is_some() {
            start_read(d, v, ReadKind::Repos);
        }
        if d.history.data.is_some() {
            start_read(d, v, ReadKind::History);
        }
        // An app was removed (or not): the list says what is there now.
        if d.apps.data.is_some() {
            start_read(d, v, ReadKind::Apps);
        }
        if d.get.data.is_some() {
            start_read(d, v, ReadKind::Get);
        }
        if d.packages.data.is_some() {
            start_read(d, v, ReadKind::Packages);
        }
        if d.found.data.is_some() {
            start_read(d, v, ReadKind::Found);
        }
        start_read(d, v, ReadKind::Suggestions); // one installed leaves the list
    }
}

/// The package that was installed is only a builder (lpf-NAME): ask at once whether to build the app itself.
fn offer_build(v: &mut View, label: &str) {
    let Some(app) = label.strip_prefix("Install ").and_then(crate::ask::builder_of) else { return };
    if util::safe_arg(app) && std::path::Path::new("/usr/share/lpf/packages").join(app).is_dir() {
        let what = Confirm::UpdateOne { plugin: "lpf".into(), id: app.into(), name: app.into() };
        v.ask(what, crate::ask::update_one("lpf", app));
    }
}

/// A short action is done: its last line is the toast.
fn act_ended(ui: &Ui, d: &mut Data, v: &mut View, a: &Action) {
    let ok = a.task.ok();
    let mut msg = a.task.last();
    if msg.is_empty() {
        msg = if ok { "Done.".into() } else { "It did not work.".into() };
    }
    log_line(v, ui, if ok { LogLevel::Info } else { LogLevel::Error }, &msg);
    let tone = if ok { Tone::Neutral } else { Tone::Danger };
    match a.kind {
        Act::Set => {
            ui.toast(&msg, None, tone);
            start_read(d, v, ReadKind::Care); // show what is really set
        }
        Act::Stop => {
            ui.toast(&msg, None, tone);
            start_read(d, v, ReadKind::Care);
        }
        Act::Trash => {
            ui.toast(&msg, None, tone);
            if ok {
                v.trashed.insert(a.arg.clone());
                start_read(d, v, ReadKind::Clean); // the Trash in Cleanup grew
            }
        }
        Act::Clear => {
            ui.toast(&msg, None, tone);
            if ok {
                v.cleared.insert(a.arg.clone());
                start_read(d, v, ReadKind::Clean);
            }
        }
        Act::Enable => {
            ui.toast(
                &if ok { format!("{}: {}", a.arg, a.label) } else { format!("{}: could not change it", a.arg) },
                None,
                tone,
            );
            start_read(d, v, ReadKind::Plugins);
            start_read(d, v, ReadKind::Check);
        }
        Act::Known => {
            ui.toast(
                &if ok && a.label == "forget" {
                    format!("{}: Penjing names it again while nothing updates it", a.arg)
                } else if ok {
                    format!("{}: on your by-hand list", a.arg)
                } else {
                    format!("{}: could not save", a.arg)
                },
                None,
                tone,
            );
            start_read(d, v, ReadKind::Coverage);
        }
        Act::Save => {
            let last = a.task.last_stdout();
            if last.starts_with("Saved ") {
                d.backup_msg = last.clone();
            }
            if ok {
                ui.toast(&last, None, Tone::Success);
            } else {
                ui.toast(
                    &format!("{last} (not everything: run penjing setup save in a terminal to see why)"),
                    None,
                    Tone::Warning,
                );
            }
            d.polled_at = 0.0; // stat the file again
        }
        Act::SaveApp => add::saved(ui, d, v, ok, &msg, &a.arg, a.flag),
        Act::Remind => {
            ui.toast(&msg, None, tone);
            start_read(d, v, ReadKind::Remind); // show what the timer really is
        }
        Act::Dismiss => {
            ui.toast(&msg, None, tone);
            start_read(d, v, ReadKind::Suggestions);
        }
        Act::Fetch => {
            ui.toast(&msg, None, tone);
            start_read(d, v, ReadKind::Git);
        }
    }
}

/// The name of the job that updates Penjing itself.
pub(crate) const OWN_JOB: &str = "Update Penjing";

/// Runs what the frame's widgets asked for.
pub(crate) fn exec(ui: &Ui, app: &mut App) {
    let (d, v) = (&mut app.d, &mut app.v);
    // Not while something the user started still runs: it finishes first.
    if v.reopen && d.job.is_none() && d.acts.is_empty() {
        v.reopen = false;
        match desktop::restart(false) {
            Ok(()) => cui::frame::close(),
            Err(e) => ui.toast(
                &format!("Could not start the new version: {e}. Close Penjing and open it again."),
                None,
                Tone::Danger,
            ),
        }
    }
    for c in std::mem::take(&mut v.q) {
        match c {
            Cmd::Read(k) => start_read(d, v, k),
            Cmd::Toast(s, tone) => ui.toast(&s, None, tone),
            Cmd::OpenFolder(p) => desktop::show_in_folder(&p),
            Cmd::OpenIn { app, folder } => crate::open_in::open(app, &folder),
            Cmd::OpenFile(p) => desktop::open_file(&p),
            Cmd::MoreInfo { appstream, homepage } => desktop::more_info(appstream, homepage),
            Cmd::AddLookup(link) => add::lookup(d, v, &link),
            Cmd::Job { label, args, input, note } => {
                if d.job_busy() {
                    ui.toast("Wait until the running job ends.", None, Tone::Neutral);
                    continue;
                }
                log_line(v, ui, LogLevel::Info, "");
                log_line(v, ui, LogLevel::Info, &format!("=== {label}: penjing {}", args.join(" ")));
                d.own_update = label == OWN_JOB;
                d.job = Some((d.eng.run(&args, true, input), label));
                d.job_note = note;
                v.log_open = true;
            }
            Cmd::Act { kind, arg, label, args, input, flag } => {
                log_line(v, ui, LogLevel::Debug, &format!("penjing {}", args.join(" ")));
                let task = d.eng.run(&args, false, input);
                d.acts.push(Action { task, kind, arg, label, flag });
            }
        }
    }
}
