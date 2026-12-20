//! penjing-cui: Penjing's window in CUI, driven from Rust. A sidebar with seven sections; every section draws what
//! the engine returns and runs the engine for every action, as the GTK window before it did:
//! `penjing <command> --json`, parsed with serde, off the UI thread. PENJING_BIN overrides the binary.
//!
//! For screenshots and tests: PENJING_CUI_PAGE=updates|cleanup|storage|memory|startup|battery|backup opens that
//! section, PENJING_CUI_PREFS=general|sources|about opens Preferences, PENJING_CUI_LOOK=1 starts Look on Storage,
//! PENJING_CUI_LOG=1 opens the log, PENJING_CUI_ADD=LINK opens Add an app with LINK looked up,
//! PENJING_CUI_DISK=PATH measures free space there. CUI_THEME=light|dark wins over the saved style.
//! PENJING_CUI_FRAMES=1 prints the time between frames and to build one (every 30 frames) on stderr.

mod add;
mod apps;
mod ask;
mod bonsai;
mod cui;
mod desktop;
mod engine;
mod look;
mod model;
mod pages;
mod rows;
mod storage;
mod tray;
mod util;
mod welcome;

use cui::{
    Align, B, Color, Dir, FILL, Font, Icon, Key, L, LogBuffer, LogLevel, MOD_ALT, MOD_PRIMARY, T, Texture, ThemeMode,
    Tone, Ui, Variant, color, icon, px,
};
use engine::{Engine, Task};
use model::{AppData, Care, Check, Checks, Clean, Coverage, Files, Helper, History, Plugins, Remind, Repos, Scan};
use std::collections::{HashMap, HashSet};
use std::thread::JoinHandle;
use util::{config_dir, home_dir, human, safe_arg};

// ------------------------------------------------------------------------------------------------------------
// State
// ------------------------------------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Updates,
    Apps,
    Cleanup,
    Storage,
    Projects,
    Memory,
    Startup,
    Battery,
    Health,
    Backup,
}

impl Page {
    const ALL: [Page; 10] = [
        Page::Updates,
        Page::Apps,
        Page::Cleanup,
        Page::Storage,
        Page::Projects,
        Page::Memory,
        Page::Startup,
        Page::Battery,
        Page::Health,
        Page::Backup,
    ];
    fn name(self) -> &'static str {
        ["updates", "apps", "cleanup", "storage", "projects", "memory", "startup", "battery", "health", "backup"]
            [self as usize]
    }
    fn title(self) -> &'static str {
        ["Updates", "Apps", "Cleanup", "Storage", "Projects", "Memory", "Startup", "Battery", "Health", "Backup"]
            [self as usize]
    }
    fn icon(self) -> Icon {
        [
            icon::DOWNLOAD,
            icon::PACKAGE,
            icon::SPARKLES,
            icon::FOLDER,
            icon::LINK,
            icon::ACTIVITY,
            icon::ROCKET,
            icon::BATTERY,
            icon::HEART,
            icon::ARCHIVE,
        ][self as usize]
    }
}

/// An engine read: its last good answer, the run in progress, and why the last run gave none.
pub struct Slot<T> {
    pub data: Option<T>,
    pub task: Option<Task>,
    pub err: String,
}

impl<T: serde::de::DeserializeOwned> Slot<T> {
    fn new() -> Self {
        Self { data: None, task: None, err: String::new() }
    }
    pub fn busy(&self) -> bool {
        self.task.is_some()
    }
    /// Starts the read unless one runs. `limit`: how long before it is stopped as stuck (a source that never
    /// answers would otherwise keep its spinner for ever).
    fn start(&mut self, eng: &Engine, args: &[&str], limit: u64) {
        if self.task.is_none() {
            self.task = Some(eng.read(args, std::time::Duration::from_secs(limit)));
        }
    }
    /// Takes a finished run: its JSON becomes the answer, or its last line the error. True when one finished.
    fn take(&mut self, what: &str) -> bool {
        if !self.task.as_ref().is_some_and(Task::done) {
            return false;
        }
        let Some(t) = self.task.take() else { return false };
        match model::parse::<T>(&t.stdout()) {
            Some(v) => {
                self.data = Some(v);
                self.err.clear();
            }
            None => {
                let why = t.last();
                self.err = format!("penjing {what} gave no answer{}{why}", if why.is_empty() { "" } else { ": " });
            }
        }
        true
    }
}

/// Short actions with no live log: the last line they print becomes a toast.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Act {
    Set,
    Stop,
    Trash,
    Clear,
    Enable,
    Known,
    Save,
    SaveApp,
    Remind,
    /// Take an agent's suggestion off the list.
    Dismiss,
}

pub struct Action {
    task: Task,
    pub kind: Act,
    pub arg: String,
    label: String,
    flag: bool,
}

/// What the confirmation in view will do. It holds the ids and names it was opened with, so a list that
/// reloads underneath cannot change what the button does.
pub enum Confirm {
    Stop {
        id: String,
        name: String,
    },
    Clear {
        id: String,
        app: String,
    },
    TrashOld {
        group: String,
        until: f64,
    },
    Clean {
        ids: Vec<String>,
    },
    UpdateAll,
    UpdateOne {
        plugin: String,
        id: String,
        name: String,
    },
    /// Penjing itself: the window opens again when it is done.
    UpdateOwn,
    AddRepo {
        id: String,
        name: String,
    },
    SetupSource {
        id: String,
        name: String,
        note: String,
    },
    ChargeLimit {
        value: String,
    },
    Suggested {
        id: String,
        name: String,
    },
}

pub struct Question {
    pub what: Confirm,
    pub words: ask::Words,
}

/// What the engine said and what is running. Drawing only reads it.
pub struct Data {
    pub eng: Engine,
    pub check: Slot<Check>,
    pub coverage: Slot<Coverage>,
    pub care: Slot<Care>,
    /// Health and the backup check (`penjing checks`): read-only, a few seconds.
    pub checks: Slot<Checks>,
    pub clean: Slot<Clean>,
    pub plugins: Slot<Plugins>,
    pub repos: Slot<Repos>,
    pub history: Slot<History>,
    pub files: Slot<Files>,
    pub appdata: Slot<AppData>,
    pub scan: Slot<Scan>,
    /// The reminder switch and the newest Penjing last seen (`penjing remind status --json`: local, no network).
    pub remind: Slot<Remind>,
    /// The optional root helper, for the welcome (`penjing helper --json`).
    pub helper: Slot<Helper>,
    /// The installed apps, and the plan for the one in the uninstall dialog.
    pub apps: Slot<model::Apps>,
    pub projects: Slot<model::Projects>,
    pub plan: Slot<model::Plan>,
    /// Apps an agent suggested, waiting for the user (`penjing suggestions --json`: a local file, quick).
    pub suggestions: Slot<model::Suggestions>,
    version_task: Option<Task>,
    /// The engine's version when this window opened.
    pub version: String,
    /// And the one that is installed now: asked again after each job, as an update may have brought another.
    version_now: String,
    /// The running job is Penjing's own update.
    pub own_update: bool,
    pub checked_at: Option<i64>,
    pub appdata_progress: String,
    /// One long job at a time (update, clean, install), its output in the log.
    pub job: Option<(Task, String)>,
    /// What to say when that job succeeds, if not "LABEL: done".
    pub job_note: Option<String>,
    pub acts: Vec<Action>,
    // figures that come from the system, not the engine
    pub mem_used: f64,
    pub mem_total: f64,
    pub home_free: f64,
    pub home_total: f64,
    pub backup_time: Option<i64>,
    pub backup_path: String,
    pub backup_msg: String,
    polled_at: f64,
    pub has_battery: bool,
}

impl Data {
    /// Another Penjing is installed than the one this window belongs to.
    pub fn newer_installed(&self) -> bool {
        !self.version.is_empty() && !self.version_now.is_empty() && self.version != self.version_now
    }
    pub fn job_busy(&self) -> bool {
        self.job.is_some()
    }
    pub fn job_label(&self) -> Option<&str> {
        self.job.as_ref().map(|(_, l)| l.as_str())
    }
    pub fn act_running(&self, kind: Act, arg: Option<&str>) -> bool {
        self.acts.iter().any(|a| a.kind == kind && arg.is_none_or(|x| a.arg == x))
    }
    pub fn waiting(&self) -> bool {
        self.job.is_some()
            || !self.acts.is_empty()
            || self.version_task.is_some()
            || [
                self.check.busy(),
                self.coverage.busy(),
                self.care.busy(),
                self.checks.busy(),
                self.clean.busy(),
                self.plugins.busy(),
                self.repos.busy(),
                self.history.busy(),
                self.files.busy(),
                self.appdata.busy(),
                self.scan.busy(),
                self.remind.busy(),
                self.helper.busy(),
                self.apps.busy(),
                self.plan.busy(),
                self.suggestions.busy(),
            ]
            .into_iter()
            .any(|b| b)
    }
}

/// Engine reads the UI asks for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ReadKind {
    Check,
    Care,
    Checks,
    Clean,
    Plugins,
    Repos,
    History,
    Coverage,
    Scan,
    Remind,
    Helper,
    Look,
    Apps,
    Projects,
    /// The dry run for the app in the uninstall dialog.
    Plan,
    Suggestions,
}

/// What drawing asks for; done after the frame's widgets, when nothing is borrowed.
pub enum Cmd {
    Read(ReadKind),
    /// `note`: what the toast says when it succeeds, in place of "LABEL: done".
    Job {
        label: String,
        args: Vec<String>,
        input: Option<String>,
        note: Option<String>,
    },
    Act {
        kind: Act,
        arg: String,
        label: String,
        args: Vec<String>,
        input: Option<String>,
        flag: bool,
    },
    OpenFolder(String),
    /// A picture, document, sound or video in its own app (storage.rs offers it only for those).
    OpenFile(String),
    /// An app's page in the software centre, else its homepage.
    MoreInfo {
        appstream: Option<String>,
        homepage: Option<String>,
    },
    Toast(String, Tone),
    AddLookup(String),
}

/// The views' own state, and the queue of what they asked for.
pub struct View {
    pub page: Page,
    pub q: Vec<Cmd>,
    pub edge: Color,
    pub bonsai: Option<Texture>,
    /// Close this window and open the version that is installed now.
    pub reopen: bool,
    /// Ctrl+F asked for the page's search field.
    pub find: pages::Find,
    /// When the window closes: keep the icon in the top bar; and start it at login. Whether the desktop can show
    /// it (asked once, off the UI thread).
    pub keep_in_tray: bool,
    pub tray_login: bool,
    pub tray_avail: tray::Avail,
    tray_probe: Option<JoinHandle<tray::Avail>>,
    pub clean_tick: Vec<bool>,
    /// Cleanup's search, order (an index of `pages::CLEAN_SORTS`) and the rows opened with More, by id.
    pub clean_search: cui::TextBuf,
    pub clean_sort: usize,
    /// Storage's search over big files and app data, and the big files' order (`storage::FILE_SORTS`).
    pub files_search: cui::TextBuf,
    pub files_sort: usize,
    /// Projects: the search, and which shared environments are opened to show who uses them.
    pub projects_search: cui::TextBuf,
    pub startup_on: Vec<bool>,
    pub power_idx: usize,
    pub charge: f32,
    pub charge_now: f32,
    pub ask_password: bool,
    /// The reminder switch as drawn (the timer's state, until the engine says otherwise).
    pub remind_on: bool,
    /// Numbers being edited in Preferences' care settings, by setting id, until applied.
    pub extra_num: HashMap<String, f32>,
    pub plugin_on: Vec<bool>,
    pub trashed: HashSet<String>,
    pub cleared: HashSet<String>,
    pub question: Option<Question>,
    pub confirm_open: bool,
    /// The welcome: open or not, its step (0 to 2), and whether closing it is written down (not for screenshots).
    pub welcome_open: bool,
    pub welcome_step: usize,
    pub welcome_remember: bool,
    /// When the welcome opened (CUI's clock), for its picture's growth; 0 while it is closed.
    pub welcome_since: f64,
    /// When the welcome last changed step, and the picture's clock where it came to rest (it moves for a few
    /// seconds after each change, then holds still, so it costs nothing while the person reads).
    pub welcome_step_at: f64,
    pub welcome_rest: f32,
    pub prefs_open: bool,
    pub prefs_tab: usize,
    pub style: usize,
    /// The accent colour (CUI's eight), kept in window.ini next to the style.
    pub accent: cui::Accent,
    /// Bold text: ordinary text in a heavier weight, applied at once (`bold=1` in window.ini).
    pub bold: bool,
    /// The text size chosen (an index of `look::TEXT_SIZES`) and the one this window opened with. A size
    /// applies when the window opens, so while they differ Preferences offers to restart.
    pub text_size: usize,
    pub text_size_now: usize,
    /// The desktop asks for fewer animations: the welcome shows a still picture.
    pub reduced_motion: bool,
    pub log_open: bool,
    pub log: LogBuffer,
    pub add: add::AddView,
    pub apps: apps::AppsView,
    pub storage: storage::StorageView,
    /// The rows opened on every page, by key.
    pub folds: rows::Folds,
    /// The desktop's light or dark, being asked after System was picked in Preferences.
    dark_hint: Option<JoinHandle<bool>>,
    /// When and where the title area was last pressed (a second press soon after, in the same place, maximises).
    title_pressed_at: f64,
    title_pressed_pos: (f32, f32),
}

impl View {
    /// Shows the section named `name` (as PENJING_CUI_PAGE names them); an unknown name changes nothing.
    pub fn open_page(&mut self, name: &str) {
        if let Some(p) = Page::ALL.into_iter().find(|x| x.name() == name) {
            self.page = p;
        }
    }

    /// A dialog is open: the page under it takes no shortcut and the title area does not move the window.
    pub fn modal_open(&self) -> bool {
        self.prefs_open || self.confirm_open || self.welcome_open || self.add.open || self.apps.open
    }

    /// Asks before a change, in the one shape (ask.rs). Nothing runs until the user presses the button.
    pub fn ask(&mut self, what: Confirm, words: ask::Words) {
        self.question = Some(Question { what, words });
        self.confirm_open = true;
    }

    /// `penjing ARGS` as a job with the live log. Refuses while another job runs.
    pub fn job(&mut self, label: impl Into<String>, args: Vec<String>, input: Option<String>) {
        self.q.push(Cmd::Job { label: label.into(), args, input, note: None });
    }

    /// A job whose success is told with `note` (Add an app: "AnyDesk now updates with System packages.").
    pub fn job_with_note(&mut self, label: impl Into<String>, args: Vec<String>, note: String) {
        self.q.push(Cmd::Job { label: label.into(), args, input: None, note: Some(note) });
    }

    pub fn act(&mut self, kind: Act, arg: &str, label: &str, args: Vec<String>) {
        self.q.push(Cmd::Act { kind, arg: arg.into(), label: label.into(), args, input: None, flag: false });
    }

    pub fn set_value(&mut self, id: &str, value: &str) {
        self.act(Act::Set, id, "", argv(&["set", id, value]));
    }

    pub fn read(&mut self, k: ReadKind) {
        self.q.push(Cmd::Read(k));
    }

    pub fn toast(&mut self, s: impl Into<String>) {
        self.q.push(Cmd::Toast(s.into(), Tone::Neutral));
    }
}

pub fn argv(a: &[&str]) -> Vec<String> {
    a.iter().map(|s| s.to_string()).collect()
}

/// Bold text: whether it is applied to CUI's font roles now, and the heavier Inter from the system's fonts.
#[derive(Default)]
struct Weight {
    applied: bool,
    /// The system's Persian font, loaded: every font that is used for text needs it as a fallback.
    persian: Option<Font>,
    /// The system's SemiBold or Bold Inter, not loaded until Bold text is first turned on.
    heavy_path: Option<std::path::PathBuf>,
    heavy: Option<Font>,
}

pub struct App {
    d: Data,
    v: View,
    first: bool,
    theme_from_env: bool,
    dark_hint: Option<JoinHandle<bool>>,
    font_hint: Option<JoinHandle<look::SystemFonts>>,
    weight: Weight,
    /// Whether the desktop asks for fewer animations (asked while the window opens).
    motion_hint: Option<JoinHandle<bool>>,
    /// Later starts of penjing-cui, when this is the first window.
    inbox: Option<desktop::Inbox>,
    stats: Stats,
}

// ------------------------------------------------------------------------------------------------------------
// The engine's answers
// ------------------------------------------------------------------------------------------------------------

fn start_read(d: &mut Data, v: &mut View, k: ReadKind) {
    let eng = d.eng.clone();
    match k {
        ReadKind::Check => d.check.start(&eng, &["check", "--json"], 600),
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
        ReadKind::Projects => d.projects.start(&eng, &["projects", "--json"], 180),
        ReadKind::Plan => {
            // The plan of the app in the dialog; one for another app is dropped.
            if let Some(t) = &v.apps.target
                && !d.plan.busy()
                && crate::util::safe_arg(&t.id)
            {
                d.plan.data = None;
                d.plan.err.clear();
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

fn poll(ui: &Ui, app: &mut App) {
    let (d, v) = (&mut app.d, &mut app.v);
    if d.check.take("check") {
        d.checked_at = Some(util::now());
        start_read(d, v, ReadKind::Coverage);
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
    d.plan.take("uninstall");
    d.suggestions.take("suggestions");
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

    for (err, line) in d.eng.drain_log() {
        let lv = if line.starts_with("!!") || line.contains("error") || line.contains("failed") {
            LogLevel::Error
        } else if err && line.contains("warning") {
            LogLevel::Warn
        } else {
            LogLevel::Info
        };
        log_line(v, ui, lv, &line);
    }

    if d.job.as_ref().is_some_and(|(t, _)| t.done())
        && let Some((t, label)) = d.job.take()
    {
        let ok = t.ok();
        let note = d.job_note.take();
        d.own_update &= ok; // a failed one: the toast and the log say so, and the window stays
        d.version_task = Some(d.eng.run(&["--version"], false, None));
        log_line(v, ui, if ok { LogLevel::Info } else { LogLevel::Error }, if ok { "=== done" } else { "=== failed" });
        // A cleanup ends with what it freed, measured on the disk ("-> Freed about 1.2 GB."): that is the toast.
        let freed = (label == "Cleanup")
            .then(|| {
                String::from_utf8_lossy(&t.stdout())
                    .lines()
                    .rev()
                    .find_map(|l| l.strip_prefix("-> Freed").map(|r| format!("Freed{r}")))
            })
            .flatten();
        if ok && let Some(n) = note {
            log_line(v, ui, LogLevel::Info, &n);
            ui.toast(&n, None, Tone::Success);
        } else if let Some(f) = freed {
            ui.toast(
                &format!("Cleanup {}. {f}", if ok { "done" } else { "partly failed (see the log)" }),
                None,
                if ok { Tone::Success } else { Tone::Danger },
            );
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
        start_read(d, v, ReadKind::Suggestions); // one installed leaves the list
    }

    let mut i = 0;
    while i < d.acts.len() {
        if !d.acts[i].task.done() {
            i += 1;
            continue;
        }
        let a = d.acts.remove(i);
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
        }
    }
    add::poll(d, v);
}

/// The name of the job that updates Penjing itself.
const OWN_JOB: &str = "Update Penjing";

/// Runs what the frame's widgets asked for.
fn exec(ui: &Ui, app: &mut App) {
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

// ------------------------------------------------------------------------------------------------------------
// The system
// ------------------------------------------------------------------------------------------------------------

/// Figures that come from the system, not the engine: read every few seconds.
fn poll_system(ui: &Ui, d: &mut Data) {
    let now = ui.time();
    if d.polled_at > 0.0 && now - d.polled_at < 5.0 {
        return;
    }
    d.polled_at = now.max(0.001);
    if let Ok(m) = std::fs::read_to_string("/proc/meminfo") {
        let field = |k: &str| {
            m.lines()
                .find_map(|l| l.strip_prefix(k))
                .and_then(|r| r.split_whitespace().next())
                .and_then(|n| n.parse::<f64>().ok())
                .unwrap_or(0.0)
        };
        let (total, avail) = (field("MemTotal:"), field("MemAvailable:"));
        d.mem_total = total * 1024.0;
        d.mem_used = (total - avail).max(0.0) * 1024.0;
    }
    // The screenshots' fake home is on /tmp: PENJING_CUI_DISK measures / instead.
    let disk = std::env::var("PENJING_CUI_DISK").ok().filter(|s| !s.is_empty()).unwrap_or_else(home_dir);
    if let Some((free, total)) = cui::os::disk_space(&disk) {
        d.home_free = free;
        d.home_total = total;
    }
    d.backup_path = format!("{}/penjing/setup.toml", config_dir());
    d.backup_time = std::fs::metadata(&d.backup_path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64);
}

/// The memory plugin says "9.2 GB of 16.0 GB in use."; prefer that, so the line matches the list.
pub fn memory_from_plugin(d: &Data) -> Option<(f64, f64, String)> {
    let desc = d.care.data.as_ref()?.result("memory")?.description.as_deref()?;
    let w: Vec<&str> = desc.split_whitespace().collect();
    if w.len() >= 5 && w[2] == "of" {
        let (a, b) = (w[0].parse().ok()?, w[3].parse().ok()?);
        return Some((a, b, w[4].trim_end_matches('.').to_string()));
    }
    None
}

// ------------------------------------------------------------------------------------------------------------
// Status lines and the sidebar
// ------------------------------------------------------------------------------------------------------------

fn power_label(v: &str) -> &str {
    match v {
        "power-saver" => "Power saver",
        "balanced" => "Balanced",
        "performance" => "Performance",
        _ => v,
    }
}

fn status_line(d: &Data, v: &View, p: Page) -> String {
    match p {
        Page::Updates => match &d.check.data {
            None if !d.check.err.is_empty() => "Check failed".into(),
            None => "Checking ...".into(),
            Some(c) => {
                let (n, failed) = c.pending();
                if n > 0 {
                    format!("{n} waiting")
                } else if failed {
                    "A source failed".into()
                } else {
                    "Up to date".into()
                }
            }
        },
        Page::Apps => {
            let waiting = d.suggestions.data.as_ref().map_or(0, |s| s.suggestions.len());
            match &d.apps.data {
                _ if waiting > 0 => format!("{waiting} suggested to you"),
                None => String::new(),
                Some(a) => format!("{} installed", a.apps.len()),
            }
        }
        Page::Cleanup => match &d.clean.data {
            None if !d.clean.busy() && !d.clean.err.is_empty() => "Could not look".into(),
            None => "Looking ...".into(),
            Some(c) => {
                // Only what is safe to clean, as the page says; rows to look at are no promise of space.
                let t = c.safe_bytes();
                if t >= 1e6 {
                    format!("{} safe to clean", human(t))
                } else if c.bytes() > 0.0 {
                    "Some to look at".into()
                } else {
                    "All clean".into()
                }
            }
        },
        Page::Storage => {
            if d.home_total > 0.0 {
                format!("{} free", human(d.home_free))
            } else {
                String::new()
            }
        }
        Page::Projects => match &d.projects.data {
            Some(p) => format!("{} projects", p.projects.len()),
            None => "Folders and tools".into(),
        },
        Page::Memory => match memory_from_plugin(d) {
            Some((u, t, unit)) => format!("{u:.1} of {t:.0} {unit}"),
            None if d.mem_total > 0.0 => {
                format!("{:.1} of {:.0} GB", d.mem_used / 1073741824.0, d.mem_total / 1073741824.0)
            }
            None => String::new(),
        },
        Page::Startup => {
            if d.care.data.is_some() {
                format!("{} on", v.startup_on.iter().filter(|b| **b).count())
            } else {
                String::new()
            }
        }
        Page::Battery => {
            let care = d.care.data.as_ref();
            let prof = care.and_then(|c| c.setting("power", "profile"));
            let lim = care.and_then(|c| c.setting("battery", "charge-limit"));
            match (prof, lim) {
                (Some(p), Some(l)) => {
                    format!("{}, stops at {:.0}%", power_label(&p.value_str()), l.value_num().unwrap_or(0.0))
                }
                (Some(p), None) => power_label(&p.value_str()).to_string(),
                _ => String::new(),
            }
        }
        Page::Health => match d.checks.data.as_ref().and_then(|c| c.result("health")) {
            None if !d.checks.err.is_empty() => "Could not look".into(),
            None => String::new(),
            Some(h) => {
                let count = |s: &str| h.checks.iter().filter(|c| c.level() == s).count();
                match (count("bad"), count("warn"), count("unknown")) {
                    (0, 0, 0) => "No problems found".into(),
                    (0, 0, u) => format!("{u} not checked"),
                    (0, w, _) => format!("{w} to look at"),
                    (b, _, _) => format!("{b} problem{}", if b == 1 { "" } else { "s" }),
                }
            }
        },
        Page::Backup => match d.backup_time {
            None => "Not saved yet".into(),
            Some(t) if util::is_today(t as f64) => format!("Saved today, {}", util::clock(t as f64)),
            Some(t) => format!("Saved {}", util::date(t as f64)),
        },
    }
}

/// Below this window height the sidebar drops each section's second line, so Backup and the Log button
/// (or the running job's card) still fit (KDE VM, 18.11.2026: at 760x520 they were cut off).
const COMPACT_BELOW: f32 = 700.0;
/// Below this window width the sidebar shows only the sections' icons (their names are tooltips), so the window
/// still works as half of a 1366 px screen (683 px).
const NARROW_BELOW: f32 = 800.0;
/// The smallest window: a half of a 1366 px screen fits with room to spare.
const MIN_WIDTH: i32 = 640;

/// The sections in the sidebar's order: Battery only on a laptop with a battery.
fn shown_pages(d: &Data) -> Vec<Page> {
    Page::ALL.into_iter().filter(|p| *p != Page::Battery || d.has_battery).collect()
}

/// The shortcut that opens a section: Ctrl+1 for the first, Ctrl+0 for the tenth.
fn page_shortcut(n: usize) -> Option<String> {
    (n < 10).then(|| format!("Ctrl {}", (n + 1) % 10))
}

/// The section `step` places away from `now` in `pages`, going round at either end.
fn page_step(pages: &[Page], now: Page, step: isize) -> Page {
    let n = pages.len() as isize;
    match pages.iter().position(|p| *p == now) {
        Some(k) if n > 0 => pages[(k as isize + step).rem_euclid(n) as usize],
        _ => pages.first().copied().unwrap_or(now),
    }
}

/// The keys that move between sections: Ctrl+1..9 and Ctrl+0 by place, Alt+Up and Alt+Down to the one before
/// and after.
fn page_keys(ui: &Ui, d: &Data, v: &mut View) {
    let pages = shown_pages(d);
    for (n, key) in Key::DIGITS.into_iter().enumerate() {
        if ui.shortcut(MOD_PRIMARY, key)
            && let Some(p) = pages.get(n)
        {
            v.page = *p;
        }
    }
    if ui.shortcut(MOD_ALT, Key::Up) {
        v.page = page_step(&pages, v.page, -1);
    }
    if ui.shortcut(MOD_ALT, Key::Down) {
        v.page = page_step(&pages, v.page, 1);
    }
}

fn nav_row(ui: &Ui, d: &Data, v: &mut View, p: Page, compact: bool, narrow: bool) {
    let sub = status_line(d, v, p);
    let place = shown_pages(d).iter().position(|q| *q == p).and_then(page_shortcut);
    ui.id_scope(p as usize, |ui| {
        // Narrow: the icon alone, its name and state in the tooltip.
        let title = if narrow { "" } else { p.title() };
        if ui.list_item(
            title,
            Some(p.icon()),
            if compact || narrow || sub.is_empty() { None } else { Some(&sub) },
            v.page == p,
        ) {
            v.page = p;
        }
        if narrow {
            let mut tip = String::from(p.title());
            if !sub.is_empty() {
                tip = format!("{tip}: {sub}");
            }
            if let Some(k) = &place {
                tip = format!("{tip}  ({k})");
            }
            ui.tooltip(&tip);
        }
    });
}

/// The sidebar with only icons, for a narrow window.
fn sidebar_narrow(ui: &Ui, d: &Data, v: &mut View) {
    let edge = v.edge;
    let compact = ui.viewport().1 < COMPACT_BELOW;
    let l = L::new()
        .w(px(60.0))
        .h(FILL)
        .bg(color::SURFACE_MUTED)
        .border(1.0)
        .border_color(edge)
        .radius(pages::CARD_RADIUS)
        .elevation(cui::Elevation::Raised);
    ui.column(l.pad_x(6.0).pad_top(14.0).pad_bottom(10.0).gap(2.0).align(Align::Center), |ui| {
        ui.column(L::new().pad_bottom(if compact { 8.0 } else { 14.0 }), |ui| {
            if let Some(b) = v.bonsai {
                ui.image(b, px(30.0), px(30.0));
            }
        });
        let pages = shown_pages(d);
        for (k, p) in pages.iter().enumerate() {
            if k > 0 && matches!(p, Page::Cleanup | Page::Health) {
                ui.column(L::new().w(FILL).pad_y(if compact { 3.0 } else { 6.0 }).pad_x(6.0), |ui| ui.separator());
            }
            nav_row(ui, d, v, *p, compact, true);
        }
        ui.spacer();
        let tip = match d.job_label() {
            Some(label) => format!("{label} is running. Show the log"),
            None if v.log_open => "Hide the log".into(),
            None => "Show the log".into(),
        };
        let busy = d.job_label().is_some();
        if ui.icon_button(
            icon::SQUARE_TERMINAL,
            B::new().variant(Variant::Ghost).tooltip(&tip).shortcut("Ctrl L").loading(busy),
        ) {
            v.log_open = !v.log_open;
        }
        if ui.icon_button(icon::SETTINGS, B::new().variant(Variant::Ghost).tooltip("Preferences").shortcut("Ctrl ,")) {
            v.prefs_open = true;
        }
    });
}

fn sidebar(ui: &Ui, d: &Data, v: &mut View) {
    if ui.viewport().0 < NARROW_BELOW {
        return sidebar_narrow(ui, d, v);
    }
    let edge = v.edge;
    let compact = ui.viewport().1 < COMPACT_BELOW;
    let l = L::new()
        .w(px(256.0))
        .h(FILL)
        .bg(color::SURFACE_MUTED)
        .border(1.0)
        .border_color(edge)
        .radius(pages::CARD_RADIUS)
        .elevation(cui::Elevation::Raised);
    ui.column(l.pad_x(12.0).pad_top(16.0).pad_bottom(12.0).gap(2.0), |ui| {
        ui.row(L::new().w(FILL).gap(10.0).pad_left(6.0).pad_bottom(18.0).align(Align::Center), |ui| {
            if let Some(b) = v.bonsai {
                ui.image(b, px(34.0), px(34.0));
            }
            ui.column(L::new().w(FILL), |ui| {
                ui.text("Penjing", T::new().font(Font::DISPLAY).size(18.0));
                ui.text("Looks after this laptop", T::new().size(12.0).color(color::TEXT_SECONDARY).nowrap(true));
            });
            if ui.icon_button(icon::SETTINGS, B::new().tooltip("Preferences").shortcut("Ctrl ,")) {
                v.prefs_open = true;
            }
        });
        nav_row(ui, d, v, Page::Updates, compact, false);
        nav_row(ui, d, v, Page::Apps, compact, false);
        separator_pad(ui);
        for p in [Page::Cleanup, Page::Storage, Page::Projects, Page::Memory, Page::Startup] {
            nav_row(ui, d, v, p, compact, false);
        }
        if d.has_battery {
            nav_row(ui, d, v, Page::Battery, compact, false);
        }
        separator_pad(ui);
        nav_row(ui, d, v, Page::Health, compact, false);
        nav_row(ui, d, v, Page::Backup, compact, false);
        ui.spacer();
        if let Some(label) = d.job_label() {
            // One row, as tall as the Log button it stands in for, so the sidebar never grows past the window.
            ui.row(L::new().w(FILL).h(px(32.0)).pad_left(12.0).pad_right(4.0).gap(8.0).align(Align::Center), |ui| {
                ui.spinner(14.0, cui::SpinnerStyle::Comet, Some(color::ACCENT));
                ui.column(L::new().w(FILL), |ui| {
                    ui.text(&util::clip_middle(label, 20), T::new().size(13.0).font(Font::MEDIUM).nowrap(true))
                });
                if ui.button(if v.log_open { "Hide log" } else { "Log" }, B::new().variant(Variant::Link).sm()) {
                    v.log_open = !v.log_open;
                }
            });
        } else {
            ui.row(L::new().w(FILL).pad_left(4.0), |ui| {
                let label = if v.log_open { "Hide the log" } else { "Log" };
                if ui
                    .button(label, B::new().icon(icon::SQUARE_TERMINAL).variant(Variant::Ghost).sm().shortcut("Ctrl L"))
                {
                    v.log_open = !v.log_open;
                }
            });
        }
    });
}

fn separator_pad(ui: &Ui) {
    ui.column(L::new().w(FILL).pad_y(8.0).pad_x(10.0), |ui| ui.separator());
}

// ------------------------------------------------------------------------------------------------------------
// Preferences, confirmations, the log
// ------------------------------------------------------------------------------------------------------------

/// The switch for update reminders. It runs `penjing remind on|off`, which turns a systemd user timer on or off; it
/// is off until the user turns it on.
pub fn reminder_switch(ui: &Ui, d: &Data, v: &mut View) {
    let r = d.remind.data.as_ref();
    let available = r.is_none_or(|r| r.available);
    let busy = d.act_running(Act::Remind, Some("remind"));
    let note = match r {
        Some(r) if !r.available && !r.why.is_empty() => format!("Not available here: {}.", r.why),
        _ => "Once a day Penjing looks and, if updates are waiting, sends one notification. It installs nothing. It also asks GitHub once a day whether a newer Penjing is out.".to_string(),
    };
    ui.row(L::new().w(FILL).gap(12.0).align(Align::Center), |ui| {
        pages::row_text(ui, "Tell me when updates are waiting", Some(&note));
        if busy {
            ui.spinner(14.0, cui::SpinnerStyle::Arc, None);
        }
        if ui.switch("##remind", &mut v.remind_on, busy || !available || d.remind.data.is_none()) {
            let arg = if v.remind_on { "on" } else { "off" };
            v.act(Act::Remind, "remind", "", argv(&["remind", arg]));
        }
    });
}

/// When the window closes: Quit, or Keep in the top bar (Penjing's icon, its own small program), and then whether
/// the icon starts at login. Greyed out, with the reason, where the desktop shows no such icons.
fn top_bar_rows(ui: &Ui, v: &mut View) {
    let why = v.tray_avail.why_not();
    let note = why.unwrap_or("Keep in the top bar: a small icon shows how many updates are waiting and opens Penjing.");
    ui.row(L::new().w(FILL).gap(12.0).align(Align::Center), |ui| {
        pages::row_text(ui, "When the window closes", Some(note));
        let mut i = usize::from(v.keep_in_tray && why.is_none());
        ui.disabled(why.is_some(), |ui| {
            if ui.segmented("##on-close", &["Quit", "Keep in the top bar"], None, &mut i, false) {
                v.keep_in_tray = i == 1;
                if let Err(e) = look::save_keep_in_tray(v.keep_in_tray) {
                    v.toast(format!("Could not keep the choice: {e}"));
                }
                if v.keep_in_tray {
                    tray::start();
                } else {
                    tray::stop();
                    if v.tray_login {
                        v.tray_login = false;
                        if let Err(e) = tray::set_login(false) {
                            v.toast(format!("Could not remove the login entry: {e}"));
                        }
                    }
                }
            }
        });
    });
    if v.keep_in_tray && why.is_none() {
        ui.column(L::new().w(FILL).pad_left(2.0), |ui| {
            if ui.checkbox(
                "Start in the top bar at login",
                &mut v.tray_login,
                Some("Only the icon starts; the window opens when you click it."),
            ) {
                let on = v.tray_login;
                if let Err(e) = tray::set_login(on) {
                    v.tray_login = !on;
                    v.toast(format!("Could not change the login entry: {e}"));
                }
            }
        });
    }
}

/// The style: light, dark, or as the system says. It applies at once and is kept in window.ini. In Preferences
/// and in the welcome.
pub fn style_row(ui: &Ui, v: &mut View, sub: Option<&str>) {
    ui.row(L::new().w(FILL).gap(12.0).align(Align::Center), |ui| {
        pages::row_text(ui, "Style", sub);
        let mut mode = v.style;
        if ui.theme_switcher(&mut mode, true) {
            v.style = mode;
            if let Err(e) = look::save_style(mode) {
                v.toast(format!("Could not keep the style: {e}"));
            }
            if mode == look::SYSTEM {
                v.dark_hint = Some(std::thread::spawn(look::system_prefers_dark));
            } else {
                ui.set_theme_mode(if mode == 1 { ThemeMode::Dark } else { ThemeMode::Light });
            }
        }
    });
}

/// The accent colour: eight round swatches, the chosen one ringed, each named by its tooltip. Applied at once
/// and kept in window.ini. In Preferences and in the welcome.
pub fn accent_row(ui: &Ui, v: &mut View, sub: Option<&str>) {
    let dark = ui.theme_mode() == ThemeMode::Dark;
    ui.row(L::new().w(FILL).gap(12.0).align(Align::Center), |ui| {
        pages::row_text(ui, "Colour", sub);
        ui.row(L::new().gap(2.0).align(Align::Center), |ui| {
            for (k, a) in cui::Accent::ALL.into_iter().enumerate() {
                ui.id_scope(k, |ui| {
                    let sw = look::Swatch { fill: look::swatch(a, dark), dark, selected: v.accent == a };
                    let (_, _, clicked) = ui.canvas_click("swatch", px(28.0), px(28.0), sw, look::paint_swatch);
                    ui.tooltip(&look::accent_title(a));
                    if clicked && v.accent != a {
                        v.accent = a;
                        if let Err(e) = look::save_accent(a) {
                            v.toast(format!("Could not keep the colour: {e}"));
                        }
                    }
                });
            }
        });
    });
}

/// Bold text: a switch. Applied at once and kept in window.ini.
fn bold_row(ui: &Ui, v: &mut View, sub: Option<&str>) {
    ui.row(L::new().w(FILL).gap(12.0).align(Align::Center), |ui| {
        pages::row_text(ui, "Bold text", sub);
        if ui.switch("##bold", &mut v.bold, false) {
            if let Err(e) = look::save_bold(v.bold) {
                v.toast(format!("Could not keep the choice: {e}"));
            }
            ui.request_wakeup(0.0); // the next frame draws with the new weight
        }
    });
}

/// The text size: Normal, Larger, Largest. CUI fixes its scale when the window opens, so the choice is kept in
/// window.ini and a note with Restart now shows while it differs from what this window has.
fn text_size_row(ui: &Ui, d: &Data, v: &mut View, sub: Option<&str>) {
    ui.row(L::new().w(FILL).gap(12.0).align(Align::Center), |ui| {
        pages::row_text(ui, "Text size", sub);
        let names: Vec<&str> = look::TEXT_SIZES.iter().map(|t| t.1).collect();
        let mut i = v.text_size;
        if ui.segmented("##text-size", &names, None, &mut i, false) {
            v.text_size = i;
            if let Err(e) = look::save_text_size(i) {
                v.toast(format!("Could not keep the text size: {e}"));
            }
        }
    });
    if v.text_size != v.text_size_now {
        ui.row(L::new().w(FILL).gap(12.0).align(Align::Center), |ui| {
            pages::secondary(ui, "Applies the next time the window opens.");
            ui.spacer();
            let busy = d.job_busy();
            if ui.button("Restart now", B::new().sm().variant(Variant::Primary).disabled(busy)) {
                match desktop::restart(true) {
                    Ok(()) => cui::frame::close(),
                    Err(e) => v.toast(format!("Could not start a new window: {e}")),
                }
            }
            if busy {
                ui.tooltip("A job is running. It can finish first.");
            }
        });
    }
}

fn prefs_general(ui: &Ui, d: &Data, v: &mut View) {
    ui.column(L::new().w(FILL).gap(10.0), |ui| {
        ui.text("Appearance", T::new().font(Font::MEDIUM).size(15.0));
        style_row(ui, v, Some("Light, dark, or as the system says."));
        accent_row(ui, v, Some("Buttons, switches and the background."));
        bold_row(ui, v, Some("Heavier letters, easier to read."));
        text_size_row(ui, d, v, Some("Makes everything in the window larger."));
    });
    ui.gap(8.0);
    ui.separator();
    ui.gap(8.0);
    ui.column(L::new().w(FILL).gap(10.0), |ui| {
        ui.text("Reminders", T::new().font(Font::MEDIUM).size(15.0));
        reminder_switch(ui, d, v);
    });
    ui.gap(8.0);
    ui.separator();
    ui.gap(8.0);
    ui.column(L::new().w(FILL).gap(10.0), |ui| {
        ui.text("Top bar", T::new().font(Font::MEDIUM).size(15.0));
        top_bar_rows(ui, v);
    });
    ui.gap(8.0);
    ui.separator();
    ui.gap(8.0);
    ui.column(L::new().w(FILL).gap(10.0), |ui| {
        ui.text("Security", T::new().font(Font::MEDIUM).size(15.0));
        let care = d.care.data.as_ref();
        match care.and_then(|c| c.setting("passwords", "password")) {
            None => {
                let p = care.and_then(|c| c.plugin("passwords"));
                let why = p
                    .and_then(|p| p.result.as_ref().and_then(|r| r.note.clone()).or_else(|| p.error.clone()))
                    .unwrap_or_else(|| {
                        "Not available here: it needs polkit's pkexec and pkcheck (package pkexec or polkit).".into()
                    });
                pages::row_text(ui, "Password for root jobs", Some(&why));
            }
            Some(pw) => {
                let busy = d.act_running(Act::Set, Some("password"));
                let ask = pw.options.first().cloned().unwrap_or_else(|| "Ask every time".into());
                let none = pw.options.get(1).cloned().unwrap_or_else(|| "No password".into());
                ui.row(L::new().w(FILL).gap(12.0).align(Align::Center), |ui| {
                    pages::row_text(ui, "Ask for the password", Some(&pw.note));
                    if busy {
                        ui.spinner(14.0, cui::SpinnerStyle::Arc, None);
                    }
                    if ui.switch("##pw", &mut v.ask_password, busy) {
                        let val = if v.ask_password { ask } else { none };
                        v.set_value("password", &val);
                    }
                });
            }
        }
    });
    prefs_more(ui, d, v);
}

/// Care plugins this window has a place for. Any other care plugin's settings are drawn in Preferences by their
/// shape, as the GTK window draws them: on or off, a choice, a number.
const KNOWN_CARE: [&str; 8] =
    ["power", "battery", "passwords", "startup", "memory", "files", "app-data", "system-clean"];

fn prefs_more(ui: &Ui, d: &Data, v: &mut View) {
    let Some(care) = &d.care.data else { return };
    let others: Vec<&model::CarePlugin> =
        care.plugins.iter().filter(|p| !KNOWN_CARE.contains(&p.plugin.as_str())).collect();
    for (k, p) in others.into_iter().enumerate() {
        ui.gap(8.0);
        ui.separator();
        ui.gap(8.0);
        ui.id_scope(1000 + k, |ui| {
            ui.column(L::new().w(FILL).gap(10.0), |ui| {
                let r = p.result.as_ref();
                let fallback = if p.name.is_empty() { p.plugin.as_str() } else { p.name.as_str() };
                let title = r.and_then(|r| r.group.as_deref()).filter(|g| !g.is_empty()).unwrap_or(fallback);
                ui.text(title, T::new().font(Font::MEDIUM).size(15.0));
                if let Some(desc) = r.and_then(|r| r.description.as_deref()) {
                    ui.text(desc, T::new().size(13.0).color(color::TEXT_SECONDARY));
                }
                let settings = r.map(|r| r.settings.as_slice()).unwrap_or(&[]);
                if settings.is_empty() {
                    let why = r
                        .and_then(|r| r.note.clone())
                        .or_else(|| p.error.clone())
                        .unwrap_or_else(|| "Nothing to set here.".into());
                    ui.text(&why, T::new().size(13.0).color(color::TEXT_MUTED));
                }
                for (j, s) in settings.iter().enumerate() {
                    ui.id_scope(j, |ui| setting_row(ui, d, v, s));
                }
            });
        });
    }
}

/// One care setting by its shape: a switch for on or off, a segmented choice, a slider and Apply for a number
/// (Apply, because a number such as a charge limit may ask for the password).
fn setting_row(ui: &Ui, d: &Data, v: &mut View, s: &model::Setting) {
    let busy = d.act_running(Act::Set, Some(&s.id));
    let name = if s.name.is_empty() { s.id.as_str() } else { s.name.as_str() };
    let note = (!s.note.is_empty()).then_some(s.note.as_str());
    let ok_id = safe_arg(&s.id);
    if matches!(s.value, serde_json::Value::Bool(_)) {
        ui.row(L::new().w(FILL).gap(12.0).align(Align::Center), |ui| {
            pages::row_text(ui, name, note);
            if busy {
                ui.spinner(14.0, cui::SpinnerStyle::Arc, None);
            }
            let mut on = s.value_bool();
            if ui.switch("##set", &mut on, busy || !ok_id) {
                v.set_value(&s.id, if on { "on" } else { "off" });
            }
        });
    } else if !s.options.is_empty() {
        ui.column(L::new().w(FILL).gap(8.0), |ui| {
            pages::row_text(ui, name, note);
            let cur = s.value_str();
            let mut idx = s.options.iter().position(|o| *o == cur).unwrap_or(0);
            let items: Vec<&str> = s.options.iter().map(String::as_str).collect();
            if ui.segmented("##choice", &items, None, &mut idx, false)
                && !busy
                && ok_id
                && let Some(val) = s.options.get(idx)
                && safe_arg(val)
            {
                v.set_value(&s.id, val);
            }
        });
    } else if let Some(cur) = s.value_num() {
        let (min, max) = (s.min.unwrap_or(0.0) as f32, s.max.unwrap_or(100.0) as f32);
        let step = s.step.filter(|x| *x > 0.0).unwrap_or(1.0) as f32;
        let fmt = format!("{}{}", if step < 1.0 { "%.1f" } else { "%.0f" }, s.unit.replace('%', "%%"));
        ui.column(L::new().w(FILL).gap(8.0), |ui| {
            pages::row_text(ui, name, note);
            ui.row(L::new().w(FILL).gap(16.0).align(Align::Center), |ui| {
                let val = v.extra_num.entry(s.id.clone()).or_insert(cur as f32);
                ui.column(L::new().w(FILL), |ui| {
                    ui.slider("##num", val, min, max, step, &fmt);
                });
                let same = (*val as f64 - cur).abs() < (step as f64) / 2.0;
                let text = if step < 1.0 { format!("{:.1}", *val) } else { format!("{:.0}", *val) };
                ui.text(&format!("{text}{}", s.unit), T::new().font(Font::MEDIUM).tabular(true).nowrap(true));
                let label = if busy { "Waiting" } else { "Apply" };
                if ui.button(
                    label,
                    B::new().variant(Variant::Primary).sm().disabled(busy || same || !ok_id).loading(busy),
                ) {
                    v.set_value(&s.id, &text);
                }
            });
        });
    } else {
        pages::row_text(ui, name, Some(&format!("{} (set it with penjing set {} VALUE)", s.value_str(), s.id)));
    }
}

/// One source: its tool and version and where updates come from, or why it is not usable here and a Set up
/// button when penjing can install what it needs.
fn source_row(ui: &Ui, d: &Data, v: &mut View, k: usize, p: &model::PluginRow) {
    let skipped = p.state == "skipped";
    let name = if p.name.is_empty() { p.id.as_str() } else { p.name.as_str() };
    let tool = match (&p.tool, &p.version) {
        (Some(t), Some(ver)) => Some(format!("{t} {ver}")),
        (Some(t), None) if !skipped => Some(t.clone()),
        _ => None,
    };
    let sub = if skipped && !p.setup.is_empty() {
        format!("Not installed. Set up installs {} (the password dialog asks).", p.setup.join(", "))
    } else if skipped {
        format!("Not usable here: {}.", p.why)
    } else {
        let mut parts = vec![];
        parts.extend(tool);
        if let Some(f) = &p.from {
            parts.push(format!("from {f}"));
        }
        if p.state == "off" {
            parts.push("off: never checked or updated".into());
        }
        parts.join(" · ")
    };
    ui.id_scope(k, |ui| {
        ui.row(L::new().w(FILL).gap(12.0).pad_y(6.0).align(Align::Center), |ui| {
            pages::row_text(ui, name, Some(&sub));
            if skipped && !p.setup.is_empty() {
                let label = format!("Set up {name}");
                let running = d.job_label() == Some(label.as_str());
                if ui.button("Set up", B::new().sm().variant(Variant::Primary).loading(running).disabled(d.job_busy()))
                    && safe_arg(&p.id)
                {
                    let note = p
                        .setup_note
                        .clone()
                        .unwrap_or_else(|| format!("{name} is set up: penjing checks it from now on."));
                    v.ask(
                        Confirm::SetupSource { id: p.id.clone(), name: name.to_string(), note },
                        ask::setup_source(p),
                    );
                }
                return;
            }
            if skipped {
                return;
            }
            let busy = d.act_running(Act::Enable, Some(&p.id));
            if ui.switch("##src", &mut v.plugin_on[k], busy) {
                if !safe_arg(&p.id) {
                    v.plugin_on[k] = !v.plugin_on[k];
                    return;
                }
                let on = v.plugin_on[k];
                let label = if on { "enabled" } else { "disabled" };
                v.act(Act::Enable, &p.id, label, argv(&[if on { "enable" } else { "disable" }, &p.id]));
            }
        });
    });
}

fn prefs_sources(ui: &Ui, d: &Data, v: &mut View) {
    ui.text(
        "Where updates come from. A source that is off is never checked or updated.",
        T::new().color(color::TEXT_SECONDARY),
    );
    ui.gap(4.0);
    let Some(pl) = &d.plugins.data else {
        let s = if d.plugins.busy() { "Asking the engine ..." } else { "Could not list the plugins." };
        ui.text(s, T::new().color(color::TEXT_MUTED));
        return;
    };
    v.plugin_on.resize(pl.plugins.len(), false);
    let on = |id: &str| pl.plugins.iter().any(|p| p.id == id && p.state != "skipped");
    for (k, p) in pl.plugins.iter().enumerate() {
        // Care plugins are part of the app, not sources; and one system package manager is enough to show.
        let other_system = (p.id == "pacman" && on("system")) || (p.id == "system" && on("pacman"));
        if p.kind == "care" || (p.state == "skipped" && other_system) {
            continue;
        }
        source_row(ui, d, v, k, p);
    }

    ui.gap(10.0);
    ui.separator();
    ui.gap(8.0);
    ui.text("Official repositories", T::new().font(Font::MEDIUM).size(15.0));
    ui.text(
        "Vendors' own signed repositories: their apps update with System packages.",
        T::new().size(13.0).color(color::TEXT_SECONDARY),
    );
    let Some(r) = &d.repos.data else {
        let s = if d.repos.busy() {
            "Looking ..."
        } else if d.repos.err.is_empty() {
            ""
        } else {
            d.repos.err.as_str()
        };
        ui.text(s, T::new().size(13.0).color(color::TEXT_MUTED));
        return;
    };
    let here: Vec<&model::Vendor> = r.vendors.iter().filter(|x| x.added || x.existing.is_some()).collect();
    if here.is_empty() {
        ui.text("None set up here yet.", T::new().size(13.0).color(color::TEXT_MUTED));
    }
    for (k, x) in here.iter().enumerate() {
        let what = match (&x.version, x.installed) {
            (Some(ver), true) => format!("{} {ver}", x.package),
            _ => format!("{} not installed", x.package),
        };
        let place = if x.added {
            format!("added by penjing, {}", x.file)
        } else {
            format!("set up in {}", x.existing.as_deref().unwrap_or(""))
        };
        ui.id_scope(2000 + k, |ui| {
            ui.row(L::new().w(FILL).gap(12.0).pad_y(6.0).align(Align::Center), |ui| {
                pages::row_text(ui, &x.name, Some(&format!("{what} · {place}")));
                ui.icon(icon::LOCK, 16.0, color::ACCENT);
            });
        });
    }
    let more: Vec<&str> =
        r.vendors.iter().filter(|x| !x.added && x.existing.is_none()).map(|x| x.name.as_str()).collect();
    if !more.is_empty() {
        ui.gap(4.0);
        let s = format!(
            "Also available: {}. Add one with + on the Updates page (its download link or a downloaded package).",
            more.join(", ")
        );
        ui.text(&s, T::new().size(12.5).color(color::TEXT_MUTED));
    }
}

/// What penjing changed (penjing history): newest first, who asked, the command, how it ended, and what the
/// plugins reported.
fn prefs_history(ui: &Ui, d: &Data, v: &mut View) {
    ui.row(L::new().w(FILL).gap(10.0).align(Align::Center), |ui| {
        ui.column(L::new().w(FILL), |ui| {
            ui.text(
                "Every change penjing made: from this window, the command line, or an agent.",
                T::new().color(color::TEXT_SECONDARY),
            );
        });
        if ui.icon_button(
            icon::REFRESH_CW,
            B::new().sm().variant(Variant::Ghost).tooltip("Look again").loading(d.history.busy()),
        ) {
            v.read(ReadKind::History);
        }
    });
    ui.gap(4.0);
    let Some(h) = &d.history.data else {
        let s = if d.history.busy() {
            "Reading ..."
        } else if d.history.err.is_empty() {
            ""
        } else {
            d.history.err.as_str()
        };
        ui.text(s, T::new().color(color::TEXT_MUTED));
        return;
    };
    if h.history.is_empty() {
        ui.text("Nothing changed through penjing yet.", T::new().color(color::TEXT_MUTED));
        return;
    }
    for (k, r) in h.history.iter().enumerate() {
        ui.id_scope(3000 + k, |ui| {
            ui.column(L::new().w(FILL).gap(3.0).pad_y(6.0), |ui| {
                ui.row(L::new().w(FILL).gap(8.0).align(Align::Center), |ui| {
                    let (mark, c) =
                        if r.result == "done" { (icon::CHECK, color::ACCENT) } else { (icon::X, color::DANGER) };
                    ui.icon(mark, 14.0, c);
                    let who = match r.who.as_str() {
                        "window" => "window",
                        "agent" => "agent",
                        _ => "command line",
                    };
                    ui.badge(who, None, cui::ControlSize::Sm, Tone::Neutral);
                    ui.text(&format!("penjing {}", r.command.join(" ")), T::new().font(Font::MEDIUM).nowrap(true));
                });
                let time = r.time.rsplit_once(' ').map_or(r.time.as_str(), |(t, _)| t);
                ui.text(time, T::new().size(12.0).color(color::TEXT_MUTED));
                for n in r.notes.iter().take(6) {
                    ui.text(n, T::new().size(12.5).color(color::TEXT_SECONDARY));
                }
                if r.notes.len() > 6 {
                    ui.text(&format!("and {} more", r.notes.len() - 6), T::new().size(12.5).color(color::TEXT_MUTED));
                }
                if let Some(e) = &r.error {
                    ui.text(e, T::new().size(12.5).color(color::DANGER));
                }
            });
        });
    }
}

fn prefs_about(ui: &Ui, d: &Data, v: &mut View) {
    ui.column(L::new().w(FILL).gap(12.0).align(Align::Center).pad_y(8.0), |ui| {
        if let Some(b) = v.bonsai {
            ui.image(b, px(88.0), px(88.0));
        }
        ui.text("Penjing", T::new().font(Font::DISPLAY).size(24.0));
        if !d.version.is_empty() {
            ui.badge(&d.version, None, cui::ControlSize::Md, Tone::Neutral);
        }
        if let Some(n) = d.remind.data.as_ref().and_then(Remind::newer) {
            ui.row(L::new().gap(6.0).align(Align::Center), |ui| {
                ui.text(&format!("Penjing {} is out.", n.version), T::new().size(13.0).color(color::ACCENT_STRONG));
                if ui.button("See what is new", B::new().sm().variant(Variant::Link)) {
                    v.q.push(Cmd::MoreInfo { appstream: None, homepage: Some(n.url.clone()) });
                }
            });
        }
        ui.row(L::new().gap(8.0).pad_top(6.0), |ui| {
            if ui.button("How to use Penjing", B::new().icon(icon::CIRCLE_HELP)) {
                welcome::open_guide(v);
            }
            if ui.button("Show the welcome again", B::new().variant(Variant::Ghost)) {
                v.prefs_open = false;
                v.welcome_remember = true;
                welcome::open(v, 0);
            }
        });
        let center = |s: &str, size: f32, c: Color| ui.text(s, T::new().align(cui::TextAlign::Center).size(size).color(c));
        center("Updates everything on your Linux laptop, from any source, and looks after it: power, battery, memory, startup apps, cleanup and big files.", 0.0, color::TEXT_SECONDARY);
        center("Penjing is the Chinese art of shaping miniature trees, the art bonsai came from: small, patient care that keeps something healthy for years.", 12.0, color::TEXT_MUTED);
        center("This window: CUI, driven from Rust.", 12.0, color::TEXT_MUTED);
    });
}

fn preferences(ui: &Ui, d: &Data, v: &mut View) {
    let mut open = v.prefs_open;
    if v.prefs_open && v.prefs_tab == 1 && d.repos.data.is_none() && !d.repos.busy() && d.repos.err.is_empty() {
        v.read(ReadKind::Repos);
    }
    if v.prefs_open && v.prefs_tab == 2 && d.history.data.is_none() && !d.history.busy() && d.history.err.is_empty() {
        v.read(ReadKind::History);
    }
    ui.dialog("Preferences", &mut open, None, 560.0, |ui| {
        ui.segmented("prefs-tab", &["General", "Sources", "History", "About"], None, &mut v.prefs_tab, true);
        ui.gap(6.0);
        // 420 px tall, less in a short window (at 760x560 a 420 px list ran past the dialog's bottom edge).
        let h = (ui.viewport().1 - 230.0).clamp(280.0, 420.0);
        let fade = Some(ui.token_color(cui::Token::SurfaceRaised));
        ui.scroll_fade("prefs-scroll", px(h), 4.0, fade, |ui| match v.prefs_tab {
            0 => prefs_general(ui, d, v),
            1 => prefs_sources(ui, d, v),
            2 => prefs_history(ui, d, v),
            _ => prefs_about(ui, d, v),
        });
    });
    v.prefs_open = open;
}

/// One line of a confirmation: a mark, then the sentence.
fn ask_line(ui: &Ui, mark: Icon, tone: Color, text: &str) {
    ui.row(L::new().w(FILL).gap(10.0).align(Align::Start), |ui| {
        ui.column(L::new().pad_top(2.0), |ui| ui.icon(mark, 15.0, tone));
        ui.column(L::new().w(FILL), |ui| ui.text(text, T::new().size(14.0)));
    });
}

fn confirmation(ui: &Ui, v: &mut View) {
    let Some(q) = v.question.take() else { return };
    let mut open = v.confirm_open;
    let (mut go, mut close) = (false, false);
    let was_open = v.confirm_open;
    let w = &q.words;
    ui.dialog(&w.title, &mut open, None, 440.0, |ui| {
        ui.column(L::new().w(FILL).gap(10.0).pad_bottom(4.0), |ui| {
            ask_line(ui, icon::INFO, color::TEXT_SECONDARY, &w.happens);
            ask_line(ui, icon::LOCK, color::TEXT_SECONDARY, &w.asks);
            if w.final_ {
                ask_line(ui, icon::TRIANGLE_ALERT, if w.danger { color::DANGER } else { color::WARNING }, &w.undo);
            } else {
                ask_line(ui, icon::CIRCLE_CHECK, color::ACCENT, &w.undo);
            }
        });
        ui.dialog_footer(|ui| {
            if ui.button("Cancel", B::new()) {
                close = true;
            }
            // Only while it is really open: a click while it fades out does nothing.
            let b = B::new().variant(if w.danger { Variant::Danger } else { Variant::Primary });
            if ui.button(&w.action, b) && was_open {
                go = true;
                close = true;
            }
        });
    });
    v.confirm_open = open && !close;
    if go {
        match &q.what {
            Confirm::Stop { id, name } => v.act(Act::Stop, id, name, argv(&["stop", id, "-y"])),
            Confirm::Clear { id, app } => v.act(Act::Clear, id, app, argv(&["appdata", "clear", id, "-y"])),
            Confirm::TrashOld { group, until } => v.act(
                Act::Trash,
                &format!("old:{group}"),
                "",
                argv(&["trash", "--old", group, "--until", &format!("{until:.0}"), "-y"]),
            ),
            Confirm::Clean { ids } => {
                let mut args = argv(&["clean", "-y"]);
                args.extend(ids.iter().cloned());
                v.job("Cleanup", args, None);
            }
            Confirm::UpdateAll => v.job("Update all", argv(&["update", "-y", "--no-summary"]), None),
            Confirm::UpdateOne { plugin, id, name } => {
                v.job(name.clone(), argv(&["update", "-p", plugin, "-y", "--no-summary", id]), None)
            }
            Confirm::UpdateOwn => {
                v.job(OWN_JOB, argv(&["update", "-p", "system", "-y", "--no-summary", "penjing"]), None)
            }
            Confirm::AddRepo { id, name } => {
                v.add.open = false;
                let note = format!("{name}'s official repository is added. It now updates with System packages.");
                v.job_with_note(format!("Add {name}"), argv(&["repo", "add", id, "-y"]), note);
            }
            Confirm::SetupSource { id, name, note } => {
                v.job_with_note(format!("Set up {name}"), argv(&["setup-source", id, "-y"]), note.clone())
            }
            Confirm::ChargeLimit { value } => v.set_value("charge-limit", value),
            Confirm::Suggested { id, name } => {
                v.job_with_note(
                    format!("Install {name}"),
                    argv(&["suggestions", "accept", id, "-y"]),
                    format!("{name} is added. Penjing keeps it up to date."),
                );
            }
        }
    }
    v.question = Some(q); // kept while the dialog fades out
}

fn log_panel(ui: &Ui, d: &Data, v: &mut View) {
    let edge = v.edge;
    let l = L::new()
        .w(FILL)
        .pad_x(18.0)
        .pad_top(10.0)
        .pad_bottom(12.0)
        .gap(8.0)
        .bg(color::SURFACE)
        .border(1.0)
        .border_color(edge)
        .radius(pages::CARD_RADIUS);
    ui.column(l.elevation(cui::Elevation::Raised), |ui| {
        ui.row(L::new().w(FILL).gap(8.0).align(Align::Center), |ui| {
            ui.icon(icon::SQUARE_TERMINAL, 14.0, color::TEXT_SECONDARY);
            ui.text("Log", T::new().font(Font::MEDIUM));
            let what = if d.eng.bin() == "penjing" {
                "What penjing prints, live.".to_string()
            } else {
                format!("What {} prints, live.", util::base_name(d.eng.bin()))
            };
            ui.text(&what, T::new().size(12.0).color(color::TEXT_MUTED).nowrap(true));
            ui.spacer();
            if ui.icon_button(icon::X, B::new().tooltip("Hide the log").sm()) {
                v.log_open = false;
            }
        });
        ui.log_view("log", &mut v.log, 210.0);
    });
}

// ------------------------------------------------------------------------------------------------------------
// The frame
// ------------------------------------------------------------------------------------------------------------

// ------------------------------------------------------------------------------------------------------------
// The window's own frame (CUI's client-side frame on X11): no title bar from GNOME, rounded corners
// ------------------------------------------------------------------------------------------------------------

/// Between the window's edge and the sidebar. The two corners share one centre, so the line between them is as wide
/// in the curve as along the sides: the outer radius is the inner one plus the gap.
const FRAME_GAP: f32 = 10.0;
/// Corner radius of the window, in points; the same in CUI's shape and in the edge drawn along it.
const FRAME_RADIUS: f32 = pages::CARD_RADIUS + FRAME_GAP;
/// How far down from the window's top a press on empty space moves the window.
const TITLE_HEIGHT: f32 = 52.0;

/// Minimise, maximise and close, at the top right, as GNOME's own apps show them.
fn window_buttons(ui: &Ui, maximized: bool) {
    ui.row(
        L::new().w(FILL).h(px(34.0)).gap(6.0).pad_right(2.0).align(Align::Center).justify(cui::Justify::End),
        |ui| {
            let b = || B::new().variant(Variant::Ghost).sm();
            if ui.icon_button(icon::MINUS, b().tooltip("Minimise")) {
                cui::frame::minimize();
            }
            let (i, tip) = if maximized { (icon::COPY, "Restore") } else { (icon::SQUARE, "Maximise") };
            if ui.icon_button(i, b().tooltip(tip)) {
                cui::frame::toggle_maximize();
            }
            if ui.icon_button(icon::X, b().tooltip("Close")) {
                cui::frame::close();
            }
        },
    );
}

/// A press on empty space near the top moves the window, a double press maximises it, a right press opens the
/// window manager's menu, as on a title bar. `backdrop` is (hovered, pressed) of the backdrop canvas, which is
/// under every widget: a press on a button or a row is theirs, not the backdrop's.
fn title_area_input(ui: &Ui, v: &mut View, backdrop: (bool, bool)) {
    let (x, y) = ui.mouse_pos();
    let (hovered, pressed) = backdrop;
    if y > TITLE_HEIGHT || !hovered || v.modal_open() {
        return;
    }
    if ui.mouse_pressed(true) {
        cui::frame::window_menu();
    } else if pressed {
        // A double press: soon after the last one, and in the same place (not the end of a short drag).
        let now = ui.time();
        let (px, py) = v.title_pressed_pos;
        if now - v.title_pressed_at < 0.4 && (x - px).abs() < 5.0 && (y - py).abs() < 5.0 {
            v.title_pressed_at = f64::NEG_INFINITY;
            cui::frame::toggle_maximize();
        } else {
            v.title_pressed_at = now;
            v.title_pressed_pos = (x, y);
            cui::frame::begin_move();
        }
    }
}

fn first_frame(ui: &Ui, app: &mut App) {
    if let Some(w) = ui.x11_window() {
        desktop::WINDOW.store(w, std::sync::atomic::Ordering::Release);
    }
    app.v.bonsai = ui.image_create(144, 144, include_bytes!("../assets/bonsai-144.rgba"));
    if !app.theme_from_env {
        let dark = match app.v.style {
            0 => false,
            1 => true,
            _ => app.dark_hint.take().and_then(|h| h.join().ok()).unwrap_or(false),
        };
        ui.set_theme_mode(if dark { ThemeMode::Dark } else { ThemeMode::Light });
    }
    let reduced = app.motion_hint.take().and_then(|h| h.join().ok()).unwrap_or(false);
    app.v.reduced_motion = reduced;
    ui.set_reduced_motion(reduced);
    // Persian: a system font with Arabic-script letters behind CUI's Latin fonts (shaped with CUI_TEXT_SHAPING).
    let fonts = app.font_hint.take().and_then(|h| h.join().ok()).unwrap_or_default();
    if let Some(path) = fonts.persian
        && let Some(fa) = ui.load_font(&path.to_string_lossy())
    {
        for role in [Font::BODY, Font::MEDIUM, Font::DISPLAY] {
            ui.add_font_fallback(role, fa);
        }
        app.weight.persian = Some(fa);
    }
    app.weight.heavy_path = fonts.heavy_inter;
}

/// Bold text on or off, when it changed (also at the start). On: body text uses Inter Medium, and the labels a
/// heavier Inter (SemiBold or Bold) if the system has one, otherwise they stay Inter Medium. Off: CUI's own
/// roles again. Persian letters follow whichever font is in use.
fn apply_weight(ui: &Ui, app: &mut App) {
    let on = app.v.bold;
    let w = &mut app.weight;
    if w.applied == on {
        return;
    }
    w.applied = on;
    if !on {
        ui.set_font_role(Font::BODY, Font::INTER_REGULAR);
        ui.set_font_role(Font::MEDIUM, Font::INTER_MEDIUM);
        return;
    }
    if w.heavy.is_none()
        && let Some(path) = w.heavy_path.take()
        && let Some(h) = ui.load_font(&path.to_string_lossy())
    {
        if let Some(fa) = w.persian {
            ui.add_font_fallback(h, fa);
        }
        w.heavy = Some(h);
    }
    ui.set_font_role(Font::BODY, Font::INTER_MEDIUM);
    ui.set_font_role(Font::MEDIUM, w.heavy.unwrap_or(Font::INTER_MEDIUM));
}

/// PENJING_CUI_FRAMES=1: every 30 frames, the time between frames and the time spent building one, on stderr.
fn frame_stats(app: &mut App, built: std::time::Duration) {
    let now = std::time::Instant::now();
    let s = &mut app.stats;
    if let Some(last) = s.last {
        s.gaps += (now - last).as_secs_f64();
        s.build += built.as_secs_f64();
        s.n += 1;
        if s.n == 30 {
            eprintln!("frames: {:.1} ms apart, {:.2} ms to build", s.gaps / 30.0 * 1000.0, s.build / 30.0 * 1000.0);
            (s.gaps, s.build, s.n) = (0.0, 0.0, 0);
        }
    }
    s.last = Some(now);
}

#[derive(Default)]
struct Stats {
    on: bool,
    last: Option<std::time::Instant>,
    gaps: f64,
    build: f64,
    n: u32,
}

fn frame(ui: &Ui, app: &mut App) {
    let t0 = std::time::Instant::now();
    frame_inner(ui, app);
    if app.stats.on {
        frame_stats(app, t0.elapsed());
    }
}

fn frame_inner(ui: &Ui, app: &mut App) {
    if app.first {
        app.first = false;
        first_frame(ui, app);
    }
    let (edge, tint) = look::apply(ui, app.v.accent);
    app.v.edge = edge;
    apply_weight(ui, app);
    poll(ui, app);
    poll_system(ui, &mut app.d);
    // A later start: Files' Open With, a link, or the top bar icon asking for a section. Showing the window is
    // already done by the inbox.
    for req in app.inbox.as_ref().map(desktop::Inbox::take).unwrap_or_default() {
        match req {
            desktop::Request::Open(link) => add::open(&mut app.v, Some(&link)),
            desktop::Request::Page(p) => app.v.open_page(&p),
            desktop::Request::Show => {}
        }
    }
    if app.v.dark_hint.as_ref().is_some_and(JoinHandle::is_finished)
        && let Some(h) = app.v.dark_hint.take()
    {
        ui.set_theme_mode(if h.join().unwrap_or(false) { ThemeMode::Dark } else { ThemeMode::Light });
    }
    if app.v.tray_probe.as_ref().is_some_and(JoinHandle::is_finished)
        && let Some(h) = app.v.tray_probe.take()
    {
        app.v.tray_avail = h.join().unwrap_or(tray::Avail::NoBus);
        // Kept in the top bar: the icon shows while the window is open too, and stays after it.
        if app.v.keep_in_tray && app.v.tray_avail == tray::Avail::Yes {
            tray::start();
        }
    }
    if !app.d.has_battery && app.v.page == Page::Battery {
        app.v.page = Page::Updates;
    }

    let (d, v) = (&app.d, &mut app.v);
    if !ui.wants_keyboard() {
        if ui.shortcut(MOD_PRIMARY, Key::Comma) {
            v.prefs_open = true;
        }
        if !v.modal_open() {
            if ui.shortcut(MOD_PRIMARY, Key::F) {
                v.find.ask();
            }
            page_keys(ui, d, v);
        }
        if ui.shortcut(MOD_PRIMARY, Key::R) && !d.job_busy() {
            v.read(ReadKind::Check);
            v.read(ReadKind::Care);
        }
        if ui.shortcut(MOD_PRIMARY, Key::L) {
            v.log_open = !v.log_open;
        }
    }

    let dark = ui.theme_mode() == ThemeMode::Dark;
    let own_frame = cui::frame::active();
    let mut backdrop = (false, false);
    let maximized = own_frame && cui::frame::maximized();
    ui.boxed(Dir::Stack, L::new().w(FILL).h(FILL).bg(color::BACKGROUND), |ui| {
        // The backdrop is under everything else: the mouse is on it exactly when it is on empty space.
        let b = look::Backdrop { dark, tint, accent: ui.token_color(cui::Token::Accent) };
        backdrop = ui.canvas("backdrop", FILL, FILL, b, look::paint_backdrop);
        ui.row(L::new().w(FILL).h(FILL).align(Align::Stretch).pad(FRAME_GAP), |ui| {
            sidebar(ui, d, v);
            ui.column(L::new().w(FILL).h(FILL).gap(if own_frame { 0.0 } else { 10.0 }), |ui| {
                if own_frame {
                    window_buttons(ui, maximized);
                }
                ui.scroll("page", cui::FIT, 0.0, |ui| {
                    ui.row(L::new().w(FILL).justify(cui::Justify::Center), |ui| {
                        let top = if own_frame { 6.0 } else { 40.0 };
                        let side = if ui.viewport().0 < NARROW_BELOW { 20.0 } else { 44.0 };
                        let l = L::new().w(FILL).max_width(840.0).pad_x(side).pad_top(top).pad_bottom(48.0).gap(20.0);
                        ui.column(l, |ui| match v.page {
                            Page::Updates => pages::updates(ui, d, v),
                            Page::Apps => apps::page(ui, d, v),
                            Page::Cleanup => pages::cleanup(ui, d, v),
                            Page::Storage => storage::page(ui, d, v),
                            Page::Projects => pages::projects(ui, d, v),
                            Page::Memory => pages::memory(ui, d, v),
                            Page::Startup => pages::startup(ui, d, v),
                            Page::Battery => pages::battery(ui, d, v),
                            Page::Health => pages::health(ui, d, v),
                            Page::Backup => pages::backup(ui, d, v),
                        });
                    });
                });
                if v.log_open {
                    ui.column(L::new().w(FILL).pad_left(10.0).pad_top(if own_frame { 10.0 } else { 0.0 }), |ui| {
                        log_panel(ui, d, v)
                    });
                }
            });
        });
        // The window's own edge, along its rounded shape (the window manager draws none).
        if own_frame && !maximized {
            ui.column(L::new().w(FILL).h(FILL).radius(FRAME_RADIUS).border(1.0).border_color(v.edge), |_| {});
        }
    });
    preferences(ui, d, v);
    add::dialog(ui, d, v);
    apps::dialog(ui, d, v);
    welcome::dialog(ui, d, v);
    confirmation(ui, v); // last, so it is on top of Preferences and Add an app
    v.find.done();
    if own_frame {
        title_area_input(ui, &mut app.v, backdrop);
    }

    exec(ui, app);
    // While the engine works, look often; otherwise only for memory and free space, which change by themselves.
    ui.request_wakeup(if app.d.waiting() || app.v.add.busy() || app.v.dark_hint.is_some() { 0.1 } else { 5.0 });
}

fn main() {
    // A window that a restart started waits for the old one to end, so that it does not hand its start to it.
    desktop::wait_for_previous();
    // Ask the desktop for light or dark and look for a Persian font while the window opens.
    let style = look::load_style();
    // The text size is the window's scale factor, on top of the system's own scale: read before the window opens.
    let text_size = look::load_text_size();
    cui::set_scale_factor(look::TEXT_SIZES[text_size].2);
    let theme_from_env = matches!(std::env::var("CUI_THEME").as_deref(), Ok("light" | "dark"));
    let dark_hint = (style == look::SYSTEM && !theme_from_env).then(|| std::thread::spawn(look::system_prefers_dark));
    let font_hint = Some(std::thread::spawn(look::find_system_fonts));
    let motion_hint = Some(std::thread::spawn(look::reduced_motion));

    let eng = Engine::from_env();
    // `penjing-cui LINK-or-FILE` (Files' Open With gives a file:// URI): a window already open takes it.
    let arg = std::env::args().nth(1).or_else(|| std::env::var("PENJING_CUI_ADD").ok()).filter(|l| !l.is_empty());
    let req = desktop::Request::from_arg(arg.as_deref());
    let inbox = match desktop::claim(eng.bin(), &req) {
        desktop::Start::Handed => {
            eprintln!(
                "Penjing is open already: it was brought to the front{}.",
                if matches!(req, desktop::Request::Open(_)) { ", with Add an app" } else { "" }
            );
            return;
        }
        desktop::Start::First(inbox) => Some(inbox),
        desktop::Start::Alone => None,
    };
    let mut d = Data {
        check: Slot::new(),
        coverage: Slot::new(),
        care: Slot::new(),
        checks: Slot::new(),
        clean: Slot::new(),
        plugins: Slot::new(),
        repos: Slot::new(),
        history: Slot::new(),
        files: Slot::new(),
        appdata: Slot::new(),
        scan: Slot::new(),
        remind: Slot::new(),
        helper: Slot::new(),
        apps: Slot::new(),
        projects: Slot::new(),
        plan: Slot::new(),
        suggestions: Slot::new(),
        version_task: Some(eng.run(&["--version"], false, None)),
        version: String::new(),
        version_now: String::new(),
        own_update: false,
        checked_at: None,
        appdata_progress: String::new(),
        job: None,
        job_note: None,
        acts: vec![],
        mem_used: 0.0,
        mem_total: 0.0,
        home_free: 0.0,
        home_total: 0.0,
        backup_time: None,
        backup_path: String::new(),
        backup_msg: String::new(),
        polled_at: 0.0,
        has_battery: std::fs::read_dir("/sys/class/power_supply")
            .map(|rd| rd.flatten().any(|e| e.file_name().to_string_lossy().starts_with("BAT")))
            .unwrap_or(false),
        eng,
    };
    let mut v = View {
        page: Page::Updates,
        q: vec![],
        edge: cui::rgba(0xffffff, 0.85),
        bonsai: None,
        clean_tick: vec![],
        clean_search: cui::TextBuf::new(200),
        find: pages::Find::default(),
        keep_in_tray: look::load_keep_in_tray(),
        tray_login: tray::login_on(),
        tray_avail: tray::Avail::Checking,
        tray_probe: Some(std::thread::spawn(tray::probe)),
        clean_sort: look::load_sort("clean_sort").min(pages::CLEAN_SORTS.len() - 1),
        files_search: cui::TextBuf::new(200),
        files_sort: look::load_sort("files_sort").min(storage::FILE_SORTS.len() - 1),
        projects_search: cui::TextBuf::new(200),
        startup_on: vec![],
        power_idx: 0,
        charge: 80.0,
        charge_now: 80.0,
        ask_password: false,
        remind_on: false,
        extra_num: HashMap::new(),
        plugin_on: vec![],
        trashed: HashSet::new(),
        cleared: HashSet::new(),
        question: None,
        reopen: false,
        confirm_open: false,
        welcome_open: false,
        welcome_step: 0,
        welcome_remember: true,
        welcome_since: 0.0,
        welcome_step_at: 0.0,
        welcome_rest: 0.0,
        prefs_open: false,
        prefs_tab: 0,
        style,
        accent: look::load_accent(),
        bold: look::load_bold(),
        text_size,
        text_size_now: text_size,
        reduced_motion: false,
        log_open: std::env::var_os("PENJING_CUI_LOG").is_some(),
        log: LogBuffer::new(4096, 512 * 1024),
        add: add::AddView::new(),
        apps: apps::AppsView::new(),
        storage: storage::StorageView::default(),
        folds: rows::Folds::default(),
        dark_hint: None,
        title_pressed_at: f64::NEG_INFINITY,
        title_pressed_pos: (0.0, 0.0),
    };
    if let Ok(p) = std::env::var("PENJING_CUI_PAGE") {
        v.page = Page::ALL.into_iter().find(|x| x.name() == p).unwrap_or(Page::Updates);
    }
    if let Ok(p) = std::env::var("PENJING_CUI_PREFS") {
        v.prefs_open = true;
        v.prefs_tab = match p.as_str() {
            "sources" => 1,
            "history" => 2,
            "about" => 3,
            _ => 0,
        };
    }
    for k in [
        ReadKind::Check,
        ReadKind::Care,
        ReadKind::Plugins,
        ReadKind::Checks,
        ReadKind::Remind,
        ReadKind::Apps,
        ReadKind::Suggestions,
    ] {
        start_read(&mut d, &mut v, k);
    }
    if std::env::var_os("PENJING_CUI_LOOK").is_some() {
        start_read(&mut d, &mut v, ReadKind::Look);
    }
    // The welcome, once: the first time the window opens (not when a link, a file or a screenshot hook sends it
    // somewhere else). PENJING_CUI_WELCOME=1|2|3 shows that step without remembering, for screenshots.
    let hooked = req != desktop::Request::Show
        || [
            "PENJING_CUI_PAGE",
            "PENJING_CUI_PREFS",
            "PENJING_CUI_LOOK",
            "PENJING_CUI_LOG",
            "PENJING_CUI_ADD",
            "PENJING_CUI_UNINSTALL",
        ]
        .iter()
        .any(|k| std::env::var_os(k).is_some());
    let forced = std::env::var("PENJING_CUI_WELCOME").ok().filter(|s| !s.is_empty());
    if let Some(f) = &forced {
        v.welcome_remember = false;
        welcome::open(&mut v, f.parse::<usize>().unwrap_or(1).saturating_sub(1));
    } else if !hooked && !look::welcomed() {
        welcome::open(&mut v, 0);
    }
    // `penjing-cui LINK-or-FILE`: straight to Add an app; `--page=updates`: that section.
    match &req {
        desktop::Request::Open(link) => add::open(&mut v, Some(link)),
        desktop::Request::Page(p) => v.open_page(p),
        desktop::Request::Show => {}
    }

    cui::os::x11_guard_errors();
    // The window draws its own frame (rounded, no GNOME title bar), unless PENJING_CUI_SYSTEM_FRAME=1.
    if std::env::var_os("PENJING_CUI_SYSTEM_FRAME").is_none() {
        // The whole gap around the sidebar and the page resizes: 6 points were hard to hit.
        cui::request_client_frame(FRAME_RADIUS, FRAME_GAP);
    }
    let app = App {
        d,
        v,
        first: true,
        theme_from_env,
        dark_hint,
        font_hint,
        weight: Weight::default(),
        motion_hint,
        inbox,
        stats: Stats { on: std::env::var_os("PENJING_CUI_FRAMES").is_some(), ..Stats::default() },
    };
    let accent_at_start = app.v.accent;
    let desc = cui::AppDesc {
        title: "Penjing",
        width: 1120,
        height: 760,
        min_width: MIN_WIDTH,
        min_height: 560,
        accent: accent_at_start,
        app_id: Some("app.penjing.Penjing"),
    };
    match cui::run(&desc, app, frame) {
        Ok((code, mut app)) => {
            if app.v.keep_in_tray && app.v.tray_avail == tray::Avail::Yes {
                tray::start(); // one running already ends at once
            }
            if let Some(i) = &app.inbox {
                i.release(); // a start from now on opens a new window
            }
            app.v.add.close_chooser();
            finish_job(app);
            std::process::exit(code);
        }
        Err(app) => {
            if let Some(i) = &app.inbox {
                i.release();
            }
            std::process::exit(1)
        }
    }
}

/// The window closed while a job runs (an update, a cleanup): let the engine finish rather than leave it with
/// closed pipes, which would kill it at its next line, maybe in the middle of a package operation. What it prints
/// goes to stderr meanwhile.
fn finish_job(app: App) {
    let App { d, .. } = app;
    let Some((task, label)) = d.job else { return };
    eprintln!("penjing-cui: the window closed while \"{label}\" runs; waiting for it to finish.");
    while !task.done() {
        for (_, line) in d.eng.drain_log() {
            eprintln!("{line}");
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    for (_, line) in d.eng.drain_log() {
        eprintln!("{line}");
    }
    eprintln!("penjing-cui: {label}: {}", if task.ok() { "done" } else { "failed" });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn section_keys_follow_the_sidebar() {
        let all: Vec<Page> = Page::ALL.into();
        let no_battery: Vec<Page> = Page::ALL.into_iter().filter(|p| *p != Page::Battery).collect();
        assert_eq!(page_step(&all, Page::Updates, 1), Page::Apps);
        assert_eq!(page_step(&all, Page::Updates, -1), Page::Backup);
        assert_eq!(page_step(&all, Page::Backup, 1), Page::Updates);
        assert_eq!(page_step(&no_battery, Page::Startup, 1), Page::Health);
        // A section that is not shown (Battery, once the battery is gone) goes to the first.
        assert_eq!(page_step(&no_battery, Page::Battery, 1), Page::Updates);
        assert_eq!(page_shortcut(0).as_deref(), Some("Ctrl 1"));
        assert_eq!(page_shortcut(8).as_deref(), Some("Ctrl 9"));
        assert_eq!(page_shortcut(9).as_deref(), Some("Ctrl 0"));
        assert_eq!(page_shortcut(10), None);
        assert_eq!(Key::DIGITS.len(), 10);
    }
}
