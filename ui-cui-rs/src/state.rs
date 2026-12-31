//! What the window knows and what is open in it: the engine's answers (`Data`), the view (`View`), and what drawing may ask for (`Cmd`).

use crate::cui::{Color, Font, Icon, LogBuffer, Texture, Tone, icon};
use crate::engine::{Engine, Task};
use crate::frame::Stats;
use crate::model::{
    AppData, Care, Check, Checks, Clean, Coverage, Files, Helper, History, Plugins, Remind, Repos, Scan,
};
use crate::{add, apps, ask, cui, desktop, look, model, pages, rows, storage, tray};
use std::collections::{HashMap, HashSet};
use std::thread::JoinHandle;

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
    pub(crate) const ALL: [Page; 10] = [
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
    pub(crate) fn name(self) -> &'static str {
        ["updates", "apps", "cleanup", "storage", "projects", "memory", "startup", "battery", "health", "backup"]
            [self as usize]
    }
    pub(crate) fn title(self) -> &'static str {
        ["Updates", "Apps", "Cleanup", "Storage", "Projects", "Memory", "Startup", "Battery", "Health", "Backup"]
            [self as usize]
    }
    pub(crate) fn icon(self) -> Icon {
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
    pub(crate) fn new() -> Self {
        Self { data: None, task: None, err: String::new() }
    }
    pub fn busy(&self) -> bool {
        self.task.is_some()
    }
    /// Starts the read unless one runs. `limit`: how long before it is stopped as stuck (a source that never
    /// answers would otherwise keep its spinner for ever).
    pub(crate) fn start(&mut self, eng: &Engine, args: &[&str], limit: u64) {
        if self.task.is_none() {
            self.task = Some(eng.read(args, std::time::Duration::from_secs(limit)));
        }
    }
    /// Takes a finished run: its JSON becomes the answer, or its last line the error. True when one finished.
    pub(crate) fn take(&mut self, what: &str) -> bool {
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
    /// Ask the servers of one project, or of all, what is new.
    Fetch,
}

pub struct Action {
    pub(crate) task: Task,
    pub kind: Act,
    pub arg: String,
    pub(crate) label: String,
    pub(crate) flag: bool,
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
    /// An app on Flathub, from its link in Add an app.
    Flathub {
        page: String,
        name: String,
    },
    SetupSource {
        id: String,
        name: String,
        note: String,
    },
    /// A package source that is gone, switched off in the package manager's settings.
    SourceOff {
        id: String,
        name: String,
    },
    ChargeLimit {
        value: String,
    },
    Suggested {
        id: String,
        name: String,
    },
    /// An app back to the version it had before its last update.
    GoBack {
        id: String,
        name: String,
        version: String,
    },
    /// A package found in the system's repositories.
    GetPackage {
        name: String,
    },
    /// An app of the list in Get apps.
    Get {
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
    /// The last check's answer, which the window opens with.
    pub last: Slot<model::LastCheck>,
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
    /// The git state of each project, read with them and after a Fetch.
    pub git: Slot<model::GitStates>,
    pub plan: Slot<model::Plan>,
    /// The app that plan was asked for: its error is not another app's.
    pub plan_for: String,
    /// Apps an agent suggested, waiting for the user (`penjing suggestions --json`: a local file, quick).
    pub suggestions: Slot<model::Suggestions>,
    /// The apps to pick from (`penjing get --json`), read when Get apps is opened.
    pub get: Slot<crate::get::Catalogue>,
    pub logos: Slot<crate::get::Logos>,
    /// Every installed package, and what a search in the repositories found (`penjing packages`).
    pub packages: Slot<crate::packages::Packages>,
    pub found: Slot<crate::packages::Found>,
    /// The older versions of one package, and what going back to one of them would change; and which they are for.
    pub older: Slot<crate::older::Older>,
    pub older_for: String,
    pub back_plan: Slot<crate::older::BackPlan>,
    pub back_plan_for: (String, String),
    /// The words that search was for.
    pub found_for: String,
    pub(crate) version_task: Option<Task>,
    /// The engine's version when this window opened.
    pub version: String,
    /// And the one that is installed now: asked again after each job, as an update may have brought another.
    pub(crate) version_now: String,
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
    pub(crate) polled_at: f64,
    pub has_battery: bool,
}

impl Data {
    pub(crate) fn new(eng: Engine) -> Data {
        Data {
            check: Slot::new(),
            last: Slot::new(),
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
            git: Slot::new(),
            plan: Slot::new(),
            plan_for: String::new(),
            suggestions: Slot::new(),
            get: Slot::new(),
            logos: Slot::new(),
            packages: Slot::new(),
            found: Slot::new(),
            found_for: String::new(),
            older: Slot::new(),
            older_for: String::new(),
            back_plan: Slot::new(),
            back_plan_for: Default::default(),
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
                .is_ok_and(|rd| rd.flatten().any(|e| e.file_name().to_string_lossy().starts_with("BAT"))),
            eng,
        }
    }

    /// Another Penjing is installed than the one this window belongs to.
    pub fn newer_installed(&self) -> bool {
        !self.version.is_empty() && !self.version_now.is_empty() && self.version != self.version_now
    }
    /// No list of updates yet, but one is on its way.
    pub fn first_check(&self) -> bool {
        self.check.data.is_none() && (self.check.busy() || self.last.busy())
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
                self.last.busy(),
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
                self.git.busy(),
                self.suggestions.busy(),
                self.get.busy(),
                self.packages.busy(),
                self.found.busy(),
                self.older.busy(),
                self.back_plan.busy(),
            ]
            .into_iter()
            .any(|b| b)
    }
}

/// Engine reads the UI asks for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ReadKind {
    Check,
    LastCheck,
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
    Git,
    /// The dry run for the app in the uninstall dialog.
    Plan,
    Suggestions,
    Get,
    /// The pictures Get apps has none of, fetched once.
    Logos,
    Packages,
    /// The search in the repositories, for the words in the Packages search field.
    Found,
    /// For the package, and the version, in the older-versions dialog.
    Older,
    BackPlan,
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
    /// A project's folder in an editor or a git app (open_in.rs).
    OpenIn {
        app: &'static str,
        folder: String,
    },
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
    /// What the last updates left for later, and why.
    pub waits: crate::waits::Waits,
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
    pub(crate) tray_probe: Option<JoinHandle<tray::Avail>>,
    pub clean_tick: Vec<bool>,
    /// Cleanup's search, order (an index of `pages::CLEAN_SORTS`) and the rows opened with More, by id.
    pub clean_search: cui::TextBuf,
    pub clean_sort: usize,
    /// Storage's search over big files and app data, and the big files' order (`storage::FILE_SORTS`).
    pub files_search: cui::TextBuf,
    pub files_sort: usize,
    /// Projects: the search, and which shared environments are opened to show who uses them.
    pub projects_search: cui::TextBuf,
    /// Which projects are shown: all, or by what git says of them (pages/git.rs).
    pub projects_filter: usize,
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
    /// Penjing updated itself since the window opened last: the Updates page says so, until closed.
    pub whats_new: bool,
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
    pub get: crate::get::GetView,
    pub packages: crate::packages::PackagesView,
    pub older: crate::older::OlderView,
    pub storage: storage::StorageView,
    /// The rows opened on every page, by key.
    pub folds: rows::Folds,
    /// The desktop's light or dark, being asked after System was picked in Preferences.
    pub(crate) dark_hint: Option<JoinHandle<bool>>,
    /// When and where the title area was last pressed (a second press soon after, in the same place, maximises).
    pub(crate) title_pressed_at: f64,
    pub(crate) title_pressed_pos: (f32, f32),
}

impl View {
    pub(crate) fn new(style: usize, text_size: usize) -> View {
        View {
            page: Page::Updates,
            q: vec![],
            waits: crate::waits::Waits::default(),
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
            projects_filter: 0,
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
            whats_new: false,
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
            get: crate::get::GetView::new(),
            packages: crate::packages::PackagesView::new(),
            older: Default::default(),
            storage: storage::StorageView::default(),
            folds: rows::Folds::default(),
            dark_hint: None,
            title_pressed_at: f64::NEG_INFINITY,
            title_pressed_pos: (0.0, 0.0),
        }
    }

    /// Shows the section named `name` (as PENJING_CUI_PAGE names them); an unknown name changes nothing.
    pub fn open_page(&mut self, name: &str) {
        if let Some(p) = Page::ALL.into_iter().find(|x| x.name() == name) {
            self.page = p;
        }
    }

    /// A dialog is open: the page under it takes no shortcut and the title area does not move the window.
    pub fn modal_open(&self) -> bool {
        self.prefs_open || self.confirm_open || self.welcome_open || self.add.open || self.apps.open || self.older.open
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
    a.iter().map(std::string::ToString::to_string).collect()
}

/// Bold text: whether it is applied to CUI's font roles now, and the heavier Inter from the system's fonts.
#[derive(Default)]
pub(crate) struct Weight {
    pub(crate) applied: bool,
    /// The system's Persian font, loaded: every font that is used for text needs it as a fallback.
    pub(crate) persian: Option<Font>,
    /// The system's SemiBold or Bold Inter, not loaded until Bold text is first turned on.
    pub(crate) heavy_path: Option<std::path::PathBuf>,
    pub(crate) heavy: Option<Font>,
}

pub struct App {
    pub(crate) d: Data,
    pub(crate) v: View,
    pub(crate) first: bool,
    pub(crate) theme_from_env: bool,
    pub(crate) dark_hint: Option<JoinHandle<bool>>,
    pub(crate) font_hint: Option<JoinHandle<look::SystemFonts>>,
    pub(crate) weight: Weight,
    /// Whether the desktop asks for fewer animations (asked while the window opens).
    pub(crate) motion_hint: Option<JoinHandle<bool>>,
    /// Later starts of penjing-cui, when this is the first window.
    pub(crate) inbox: Option<desktop::Inbox>,
    pub(crate) stats: Stats,
}
