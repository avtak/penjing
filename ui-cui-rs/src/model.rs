//! The engine's JSON answers (see PLUGINS.md and `src/main.rs` in the engine), read with serde. Every field is
//! optional and lenient: a string where a number was expected, or a null, gives the default instead of failing
//! the whole answer, so a plugin with an odd field never blanks a page. The engine is a binary crate, so its own
//! types cannot be imported; these follow the shapes it prints.

use serde::{Deserialize, Deserializer};
use serde_json::Value;

/// A string from a string, a number or a bool; "" from null or anything else.
pub(crate) fn s<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Ok(match Value::deserialize(d)? {
        Value::String(s) => s,
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        _ => String::new(),
    })
}

/// Like `s`, but None for null, a missing field or "".
pub(crate) fn os<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    Ok(Some(s(d)?).filter(|x| !x.is_empty()))
}

/// A number from a number or a numeric string; 0 otherwise.
fn n<'de, D: Deserializer<'de>>(d: D) -> Result<f64, D::Error> {
    Ok(on(d)?.unwrap_or(0.0))
}

fn on<'de, D: Deserializer<'de>>(d: D) -> Result<Option<f64>, D::Error> {
    Ok(match Value::deserialize(d)? {
        Value::Number(n) => n.as_f64().filter(|f| f.is_finite()),
        Value::String(s) => s.trim().parse().ok().filter(|f: &f64| f.is_finite()),
        _ => None,
    })
}

/// true only for JSON true.
pub(crate) fn b<'de, D: Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    Ok(matches!(Value::deserialize(d)?, Value::Bool(true)))
}

/// true for anything but false or null: for flags that protect (an information-only row).
fn not_false<'de, D: Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    Ok(!matches!(Value::deserialize(d)?, Value::Bool(false) | Value::Null))
}

fn ob<'de, D: Deserializer<'de>>(d: D) -> Result<Option<bool>, D::Error> {
    Ok(match Value::deserialize(d)? {
        Value::Bool(b) => Some(b),
        _ => None,
    })
}

/// A list of strings, skipping what is not one.
fn vs<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
    Ok(match Value::deserialize(d)? {
        Value::Array(a) => a.into_iter().filter_map(|v| v.as_str().map(String::from)).collect(),
        _ => vec![],
    })
}

/// A list of T, skipping entries that do not read as one (and treating anything but an array as empty).
pub(crate) fn v<'de, D: Deserializer<'de>, T: serde::de::DeserializeOwned>(d: D) -> Result<Vec<T>, D::Error> {
    Ok(match Value::deserialize(d)? {
        Value::Array(a) => a.into_iter().filter_map(|x| serde_json::from_value(x).ok()).collect(),
        _ => vec![],
    })
}

/// An object of type T, or T's default when it is null or does not read as one.
fn obj<'de, D: Deserializer<'de>, T: serde::de::DeserializeOwned + Default>(d: D) -> Result<T, D::Error> {
    Ok(serde_json::from_value(Value::deserialize(d)?).unwrap_or_default())
}

/// Like `obj`, but None for null or what does not read as a T.
fn oobj<'de, D: Deserializer<'de>, T: serde::de::DeserializeOwned>(d: D) -> Result<Option<T>, D::Error> {
    Ok(match Value::deserialize(d)? {
        Value::Null => None,
        x => serde_json::from_value(x).ok(),
    })
}

/// An error field: None for null or a missing field, its text otherwise.
fn err<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    Ok(match Value::deserialize(d)? {
        Value::Null => None,
        Value::String(s) => Some(s),
        other => Some(other.to_string()),
    })
}

// ---- check, coverage, scan ------------------------------------------------------------------------------------

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct Check {
    #[serde(deserialize_with = "v")]
    pub plugins: Vec<CheckPlugin>,
}

/// `penjing check --last --json`: what the last full check found, read at once.
#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct LastCheck {
    #[serde(flatten)]
    pub check: Check,
    /// When (0: none was kept), and whether to look again: long ago, or something changed since.
    #[serde(deserialize_with = "n")]
    pub checked: f64,
    #[serde(deserialize_with = "b")]
    pub old: bool,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct CheckPlugin {
    #[serde(deserialize_with = "s")]
    pub plugin: String,
    #[serde(deserialize_with = "s")]
    pub name: String,
    #[serde(deserialize_with = "b")]
    pub manual: bool,
    #[serde(deserialize_with = "err")]
    pub error: Option<String>,
    #[serde(deserialize_with = "obj")]
    pub result: CheckResult,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct CheckResult {
    #[serde(deserialize_with = "v")]
    pub updates: Vec<Update>,
    /// Updates that cannot be installed yet, and why (dnf: a dependency no repository has yet).
    #[serde(deserialize_with = "v")]
    pub held: Vec<Held>,
    /// Items whose newest version could not be looked up (a feed that moved or did not answer): never "up to date".
    #[serde(deserialize_with = "v")]
    pub errors: Vec<CheckError>,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct CheckError {
    #[serde(deserialize_with = "s")]
    pub name: String,
    #[serde(deserialize_with = "s")]
    pub error: String,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct Held {
    #[serde(deserialize_with = "s")]
    pub name: String,
    #[serde(deserialize_with = "os")]
    pub installed: Option<String>,
    #[serde(deserialize_with = "os")]
    pub available: Option<String>,
    #[serde(deserialize_with = "s")]
    pub reason: String,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct Update {
    #[serde(deserialize_with = "s")]
    pub id: String,
    #[serde(deserialize_with = "s")]
    pub name: String,
    #[serde(deserialize_with = "os")]
    pub installed: Option<String>,
    #[serde(deserialize_with = "os")]
    pub available: Option<String>,
    #[serde(deserialize_with = "b")]
    pub unsure: bool,
    /// Its page in the software centre (an AppStream ID) and its homepage, for "More info".
    #[serde(deserialize_with = "os")]
    pub appstream: Option<String>,
    #[serde(deserialize_with = "os")]
    pub homepage: Option<String>,
}

impl Update {
    /// The new version as people say it: "0.3.8", not the package's "0.3.8-2.fc45".
    pub fn plain_version(&self) -> &str {
        let v = self.available.as_deref().unwrap_or("");
        v.split('-').next().unwrap_or(v)
    }
}

impl CheckPlugin {
    pub fn title(&self) -> &str {
        if self.name.is_empty() { &self.plugin } else { &self.name }
    }
    pub fn is_own(&self, u: &Update) -> bool {
        self.plugin == "system" && u.id == "penjing"
    }
    /// What its card lists: everything but Penjing itself.
    pub fn others(&self) -> Vec<&Update> {
        self.result.updates.iter().filter(|u| !self.is_own(u)).collect()
    }
}

impl Check {
    /// Updates waiting (not counting sources with their own button, nor unsure ones), and whether a source
    /// failed.
    /// Penjing's own update, when its package came from a repository (dnf, apt): it goes first, with a button of its own.
    pub fn own(&self) -> Option<&Update> {
        self.plugins.iter().find_map(|p| p.result.updates.iter().find(|u| p.is_own(u)))
    }

    pub fn pending(&self) -> (usize, bool) {
        let failed = self.plugins.iter().any(|p| p.error.is_some() || !p.result.errors.is_empty());
        let n = self.plugins.iter().filter(|p| !p.manual).flat_map(|p| &p.result.updates).filter(|u| !u.unsure).count();
        (n, failed)
    }
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct Coverage {
    #[serde(deserialize_with = "v")]
    pub uncovered: Vec<Uncovered>,
    #[serde(deserialize_with = "v")]
    pub stale_python: Vec<Stale>,
    #[serde(deserialize_with = "os")]
    pub system_python: Option<String>,
    /// What the user said they update by hand, and nothing updates.
    #[serde(deserialize_with = "vs")]
    pub by_hand: Vec<String>,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct Uncovered {
    #[serde(deserialize_with = "s")]
    pub name: String,
    #[serde(deserialize_with = "s")]
    pub why: String,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct Stale {
    #[serde(deserialize_with = "s")]
    pub path: String,
    #[serde(deserialize_with = "s")]
    pub why: String,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct Scan {
    #[serde(deserialize_with = "v")]
    pub items: Vec<ScanItem>,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct ScanItem {
    #[serde(deserialize_with = "s")]
    pub name: String,
    #[serde(deserialize_with = "os")]
    pub link: Option<String>,
    #[serde(deserialize_with = "s")]
    pub repo: String,
    #[serde(deserialize_with = "s")]
    pub confidence: String,
    #[serde(deserialize_with = "s")]
    pub note: String,
}

// ---- care, clean --------------------------------------------------------------------------------------------

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct Care {
    #[serde(deserialize_with = "v")]
    pub plugins: Vec<CarePlugin>,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct CarePlugin {
    #[serde(deserialize_with = "s")]
    pub plugin: String,
    #[serde(deserialize_with = "s")]
    pub name: String,
    #[serde(deserialize_with = "err")]
    pub error: Option<String>,
    #[serde(deserialize_with = "oobj")]
    pub result: Option<CareResult>,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct CareResult {
    #[serde(deserialize_with = "v")]
    pub settings: Vec<Setting>,
    #[serde(deserialize_with = "v")]
    pub items: Vec<MemItem>,
    #[serde(deserialize_with = "os")]
    pub group: Option<String>,
    #[serde(deserialize_with = "os")]
    pub description: Option<String>,
    #[serde(deserialize_with = "os")]
    pub note: Option<String>,
    /// Something the person should know about these settings (another tool that sets the charge limit too).
    #[serde(deserialize_with = "v")]
    pub warnings: Vec<CareWarning>,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct CareWarning {
    #[serde(deserialize_with = "s")]
    pub title: String,
    #[serde(deserialize_with = "s")]
    pub detail: String,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct Setting {
    /// Not empty: the system sets this itself (GNOME's battery setting), and this says where to change it.
    #[serde(deserialize_with = "s")]
    pub locked: String,
    #[serde(deserialize_with = "s")]
    pub id: String,
    #[serde(deserialize_with = "s")]
    pub name: String,
    /// The icon file of what starts at login, where the engine found one.
    #[serde(deserialize_with = "os")]
    pub icon: Option<String>,
    #[serde(deserialize_with = "s")]
    pub note: String,
    #[serde(deserialize_with = "vs")]
    pub options: Vec<String>,
    pub value: Value,
    #[serde(deserialize_with = "on")]
    pub min: Option<f64>,
    #[serde(deserialize_with = "on")]
    pub max: Option<f64>,
    #[serde(deserialize_with = "on")]
    pub step: Option<f64>,
    #[serde(deserialize_with = "s")]
    pub unit: String,
}

impl Setting {
    pub fn value_str(&self) -> String {
        match &self.value {
            Value::String(s) => s.clone(),
            Value::Null => String::new(),
            v => v.to_string(),
        }
    }
    pub fn value_bool(&self) -> bool {
        match &self.value {
            Value::Bool(b) => *b,
            Value::String(s) => s == "on" || s == "true",
            _ => false,
        }
    }
    pub fn value_num(&self) -> Option<f64> {
        match &self.value {
            Value::Number(n) => n.as_f64(),
            Value::String(s) => s.trim().parse().ok(),
            _ => None,
        }
        .filter(|f: &f64| f.is_finite())
    }
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct MemItem {
    #[serde(deserialize_with = "s")]
    pub id: String,
    #[serde(deserialize_with = "s")]
    pub name: String,
    #[serde(deserialize_with = "n")]
    pub bytes: f64,
    #[serde(deserialize_with = "s")]
    pub detail: String,
    #[serde(deserialize_with = "os")]
    pub icon: Option<String>,
    #[serde(deserialize_with = "b")]
    pub stop: bool,
}

impl Care {
    pub fn plugin(&self, id: &str) -> Option<&CarePlugin> {
        self.plugins.iter().find(|p| p.plugin == id)
    }
    pub fn result(&self, id: &str) -> Option<&CareResult> {
        self.plugin(id).and_then(|p| p.result.as_ref())
    }
    pub fn setting(&self, plugin: &str, id: &str) -> Option<&Setting> {
        self.result(plugin)?.settings.iter().find(|s| s.id == id)
    }
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct Clean {
    #[serde(deserialize_with = "v")]
    pub items: Vec<CleanItem>,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct CleanItem {
    #[serde(deserialize_with = "s")]
    pub id: String,
    /// The plugin that offers it: what kind of thing it is, for its sign.
    #[serde(deserialize_with = "s")]
    pub plugin: String,
    #[serde(deserialize_with = "s")]
    pub name: String,
    #[serde(deserialize_with = "on")]
    pub bytes: Option<f64>,
    #[serde(deserialize_with = "s")]
    pub detail: String,
    /// One short line for the list (`detail` is shown under More); when it last changed; a state in a few words.
    #[serde(deserialize_with = "s")]
    pub summary: String,
    #[serde(deserialize_with = "on")]
    pub modified: Option<f64>,
    #[serde(deserialize_with = "s")]
    pub status: String,
    /// The state's colour: "ok" green, "warn" yellow, "info" blue; anything else plain.
    #[serde(deserialize_with = "s")]
    pub status_tone: String,
    /// What the cache holds now, when what a prune frees is not known (`bytes` is null): shown as "up to".
    #[serde(deserialize_with = "on")]
    pub holds: Option<f64>,
    #[serde(deserialize_with = "b")]
    pub root: bool,
    #[serde(deserialize_with = "b")]
    pub permanent: bool,
    #[serde(deserialize_with = "ob")]
    pub default: Option<bool>,
    /// The four plain lines under More: what Penjing would do, where it comes from, what is lost, how to get it back.
    #[serde(deserialize_with = "s")]
    pub advice: String,
    #[serde(rename = "from", deserialize_with = "s")]
    pub origin: String,
    #[serde(deserialize_with = "s")]
    pub lose: String,
    #[serde(deserialize_with = "s")]
    pub back: String,
    /// When a prune of unknown size last ran (the engine adds it for a week): shown unticked, as it frees little again.
    #[serde(deserialize_with = "on")]
    pub cleaned_at: Option<f64>,
    /// Shown for information only: no checkbox, never cleaned. Fails closed: any `info` not false or null.
    #[serde(deserialize_with = "not_false")]
    pub info: bool,
}

impl CleanItem {
    /// Ticked at first: not when it is for good, nor when the plugin says `default: false`, nor information, nor a
    /// prune that ran in the last week.
    pub fn ticked_at_first(&self) -> bool {
        !self.permanent && !self.info && self.default != Some(false) && self.cleaned_at.is_none()
    }
}

/// What system-clean appends to a row's explanation while the installed root helper has no `remove-old` job.
/// The end of system-clean's `OLD_HELPER` sentence, just before the command (`plugins/system-clean/system-clean.sh`).
const OLD_HELPER_MARK: &str = "so that it asks for your password:";
/// The rows cleaned through the helper's `remove-old` job (system-clean's ids).
const REMOVE_OLD: [&str; 4] = ["autoremove", "old-kernels", "journal", "coredumps"];

impl Clean {
    /// The command that updates the root helper, when a row here needs a newer one than is installed: a row says so
    /// (system-clean's mark, with its command), or the helper is installed but not this version's while a row that
    /// goes through its `remove-old` job is listed.
    pub fn helper_update(&self, helper: Option<&Helper>) -> Option<String> {
        let marked = self.items.iter().find_map(|i| {
            let rest = i.detail.split_once(OLD_HELPER_MARK)?.1;
            let cmd = rest.trim().trim_end_matches('.').trim();
            (!cmd.is_empty()).then(|| cmd.to_string())
        });
        marked.or_else(|| {
            let h = helper.filter(|h| h.installed && !h.current && !h.command.is_empty())?;
            self.items.iter().any(|i| !i.info && REMOVE_OLD.contains(&i.id.as_str())).then(|| h.command.clone())
        })
    }

    /// What can go: the items that are not information only.
    pub fn bytes(&self) -> f64 {
        self.items.iter().filter(|i| !i.info).filter_map(|i| i.bytes).sum()
    }
    /// What the rows ticked at first (Safe) free, by their known sizes.
    pub fn safe_bytes(&self) -> f64 {
        self.items.iter().filter(|i| i.ticked_at_first()).filter_map(|i| i.bytes).sum()
    }
}

// ---- checks (health, backup) --------------------------------------------------------------------------------

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct Checks {
    #[serde(deserialize_with = "v")]
    pub plugins: Vec<ChecksPlugin>,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct ChecksPlugin {
    #[serde(deserialize_with = "s")]
    pub plugin: String,
    #[serde(deserialize_with = "s")]
    pub name: String,
    #[serde(deserialize_with = "err")]
    pub error: Option<String>,
    #[serde(deserialize_with = "oobj")]
    pub result: Option<ChecksResult>,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct ChecksResult {
    #[serde(deserialize_with = "os")]
    pub group: Option<String>,
    #[serde(deserialize_with = "os")]
    pub description: Option<String>,
    #[serde(deserialize_with = "v")]
    pub checks: Vec<CheckRow>,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct CheckRow {
    #[serde(deserialize_with = "s")]
    pub id: String,
    #[serde(deserialize_with = "s")]
    pub name: String,
    /// ok, warn, bad or unknown; anything else is read as unknown.
    #[serde(deserialize_with = "s")]
    pub state: String,
    #[serde(deserialize_with = "s")]
    pub detail: String,
}

impl Checks {
    pub fn plugin(&self, id: &str) -> Option<&ChecksPlugin> {
        self.plugins.iter().find(|p| p.plugin == id)
    }
    pub fn result(&self, id: &str) -> Option<&ChecksResult> {
        self.plugin(id).and_then(|p| p.result.as_ref())
    }
}

impl CheckRow {
    /// `ok`, `warn`, `bad`; anything else (`unknown`, a word this window does not know) is `unknown`.
    pub fn level(&self) -> &str {
        match self.state.as_str() {
            s @ ("ok" | "warn" | "bad") => s,
            _ => "unknown",
        }
    }
}

// ---- files, appdata -----------------------------------------------------------------------------------------

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct Files {
    #[serde(deserialize_with = "os")]
    pub root: Option<String>,
    #[serde(deserialize_with = "n")]
    pub files: f64,
    #[serde(deserialize_with = "n")]
    pub seconds: f64,
    #[serde(deserialize_with = "v")]
    pub big: Vec<FileEntry>,
    #[serde(deserialize_with = "v")]
    pub dups: Vec<Dup>,
    #[serde(deserialize_with = "v")]
    pub old: Vec<OldGroup>,
}

/// Files that arrived or changed more than `days` ago: the downloads, or the screenshots. `items` may be the oldest
/// part of `count`; `until` is the newest one's time, so "all" never takes what came after this list.
#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct OldGroup {
    #[serde(deserialize_with = "s")]
    pub id: String,
    #[serde(deserialize_with = "n")]
    pub days: f64,
    #[serde(deserialize_with = "n")]
    pub count: f64,
    #[serde(deserialize_with = "n")]
    pub bytes: f64,
    #[serde(deserialize_with = "n")]
    pub until: f64,
    #[serde(deserialize_with = "v")]
    pub items: Vec<FileEntry>,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct FileEntry {
    #[serde(deserialize_with = "s")]
    pub path: String,
    #[serde(deserialize_with = "n")]
    pub bytes: f64,
    #[serde(deserialize_with = "n")]
    pub modified: f64,
    #[serde(deserialize_with = "os")]
    pub project: Option<String>,
    #[serde(deserialize_with = "b")]
    pub folder: bool,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct Dup {
    #[serde(deserialize_with = "n")]
    pub bytes: f64,
    #[serde(deserialize_with = "v")]
    pub paths: Vec<FileEntry>,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct AppData {
    #[serde(deserialize_with = "os")]
    pub root: Option<String>,
    #[serde(deserialize_with = "n")]
    pub seconds: f64,
    #[serde(deserialize_with = "n")]
    pub folders: f64,
    #[serde(deserialize_with = "n")]
    pub total: f64,
    #[serde(deserialize_with = "v")]
    pub apps: Vec<AppEntry>,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct AppEntry {
    #[serde(deserialize_with = "s")]
    pub id: String,
    #[serde(deserialize_with = "s")]
    pub name: String,
    #[serde(deserialize_with = "n")]
    pub bytes: f64,
    #[serde(deserialize_with = "n")]
    pub clearable: f64,
    /// What it is, in one sentence.
    #[serde(deserialize_with = "s")]
    pub about: String,
    /// The icon file of its menu entry.
    #[serde(deserialize_with = "os")]
    pub icon: Option<String>,
    #[serde(deserialize_with = "v")]
    pub folders: Vec<Folder>,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct Folder {
    #[serde(deserialize_with = "s")]
    pub id: String,
    #[serde(deserialize_with = "s")]
    pub path: String,
    #[serde(deserialize_with = "n")]
    pub bytes: f64,
    #[serde(deserialize_with = "s")]
    pub kind: String,
    #[serde(deserialize_with = "b")]
    pub clear: bool,
    #[serde(deserialize_with = "s")]
    pub hint: String,
}

// ---- plugins, add -------------------------------------------------------------------------------------------

/// `penjing remind status --json`: the reminder switch, and the newest Penjing the last daily look saw (no network).
#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct Remind {
    /// The timer file is installed and a user manager answers.
    #[serde(deserialize_with = "b")]
    pub available: bool,
    #[serde(deserialize_with = "b")]
    pub on: bool,
    #[serde(deserialize_with = "s")]
    pub why: String,
    #[serde(deserialize_with = "oobj")]
    pub latest: Option<Newest>,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct Newest {
    #[serde(deserialize_with = "s")]
    pub version: String,
    #[serde(deserialize_with = "s")]
    pub url: String,
    #[serde(deserialize_with = "b")]
    pub newer: bool,
}

impl Remind {
    /// A newer Penjing than this one, with the page to read about it: only a release page of this project.
    pub fn newer(&self) -> Option<&Newest> {
        self.latest.as_ref().filter(|l| {
            l.newer && !l.version.is_empty() && l.url.starts_with("https://github.com/avtak/penjing/releases/")
        })
    }
}

/// `penjing helper --json`: the optional root helper, and the command that installs it.
#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct Helper {
    #[serde(deserialize_with = "b")]
    pub installed: bool,
    #[serde(deserialize_with = "b")]
    pub current: bool,
    #[serde(deserialize_with = "s")]
    pub command: String,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct Plugins {
    #[serde(deserialize_with = "v")]
    pub plugins: Vec<PluginRow>,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct PluginRow {
    #[serde(deserialize_with = "s")]
    pub id: String,
    #[serde(deserialize_with = "s")]
    pub name: String,
    #[serde(deserialize_with = "s")]
    pub kind: String,
    #[serde(deserialize_with = "s")]
    pub state: String,
    #[serde(deserialize_with = "s")]
    pub why: String,
    /// Sources only: the tool and its version, where updates come from, and what Set up installs.
    #[serde(deserialize_with = "os")]
    pub tool: Option<String>,
    #[serde(deserialize_with = "os")]
    pub version: Option<String>,
    #[serde(deserialize_with = "os")]
    pub from: Option<String>,
    #[serde(deserialize_with = "vs")]
    pub setup: Vec<String>,
    #[serde(deserialize_with = "os")]
    pub setup_note: Option<String>,
}

/// `penjing history N --json`: the changes penjing made, newest first.
#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct History {
    #[serde(deserialize_with = "v")]
    pub history: Vec<HistoryRow>,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct HistoryRow {
    #[serde(deserialize_with = "s")]
    pub time: String,
    #[serde(deserialize_with = "s")]
    pub who: String,
    #[serde(deserialize_with = "vs")]
    pub command: Vec<String>,
    #[serde(deserialize_with = "s")]
    pub result: String,
    #[serde(deserialize_with = "vs")]
    pub notes: Vec<String>,
    #[serde(deserialize_with = "os")]
    pub error: Option<String>,
}

/// `penjing repo list --json`: the vendors with an official signed repository, and which are set up here.
#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct Repos {
    #[serde(deserialize_with = "v")]
    pub vendors: Vec<Vendor>,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct Vendor {
    #[serde(deserialize_with = "s")]
    pub id: String,
    #[serde(deserialize_with = "s")]
    pub name: String,
    #[serde(deserialize_with = "s")]
    pub package: String,
    #[serde(deserialize_with = "b")]
    pub added: bool,
    /// A repository file for it that penjing did not write (the distribution's, or the vendor's own).
    #[serde(deserialize_with = "os")]
    pub existing: Option<String>,
    #[serde(deserialize_with = "s")]
    pub file: String,
    #[serde(deserialize_with = "b")]
    pub installed: bool,
    #[serde(deserialize_with = "os")]
    pub version: Option<String>,
}

/// `penjing add LINK --json`: a drafted manifest, or an error.
#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct Added {
    #[serde(deserialize_with = "err")]
    pub error: Option<String>,
    #[serde(deserialize_with = "s")]
    pub toml: String,
    #[serde(deserialize_with = "s")]
    pub id: String,
    #[serde(deserialize_with = "vs")]
    pub notes: Vec<String>,
    #[serde(deserialize_with = "b")]
    pub installed: bool,
    #[serde(deserialize_with = "os")]
    pub file: Option<String>,
    /// A vendor's official signed repository, in place of a manifest (`toml` is then empty).
    pub repo: Option<RepoDraft>,
}

/// `penjing add LINK --json` for a vendor in repos/vendors.toml: its repository on this system.
#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct RepoDraft {
    #[serde(deserialize_with = "s")]
    pub id: String,
    #[serde(deserialize_with = "s")]
    pub name: String,
    #[serde(deserialize_with = "s")]
    pub package: String,
    #[serde(deserialize_with = "s")]
    pub url: String,
    #[serde(deserialize_with = "s")]
    pub suite: String,
    #[serde(deserialize_with = "s")]
    pub components: String,
    #[serde(deserialize_with = "s")]
    pub key_url: String,
    #[serde(deserialize_with = "vs")]
    pub fingerprints: Vec<String>,
    #[serde(deserialize_with = "s")]
    pub file: String,
    #[serde(deserialize_with = "b")]
    pub added: bool,
    #[serde(deserialize_with = "b")]
    pub installed: bool,
    #[serde(deserialize_with = "os")]
    pub version: Option<String>,
    #[serde(deserialize_with = "os")]
    pub existing: Option<String>,
    /// Why penjing will not install through it (a vendor file with signature checks off); no button then.
    #[serde(deserialize_with = "os")]
    pub blocked: Option<String>,
}

/// A key fingerprint as gpg prints it: groups of four, two halves ("06B5 EA2F ... A877 2835").
pub fn fingerprint_groups(f: &str) -> String {
    let g: Vec<String> = f.as_bytes().chunks(4).map(|c| String::from_utf8_lossy(c).into_owned()).collect();
    if g.len() == 10 { format!("{}  {}", g[..5].join(" "), g[5..].join(" ")) } else { g.join(" ") }
}

/// The `id` of a manifest, as the user may have edited it: the top-level `id = "..."` (or `'...'`), before the
/// first table. None when there is none, or when it is not a plain id.
pub fn manifest_id(toml: &str) -> Option<String> {
    for line in toml.lines() {
        let l = line.trim();
        if l.starts_with('[') {
            break; // tables start: no top-level id
        }
        let Some((k, v)) = l.split_once('=') else { continue };
        if k.trim() != "id" {
            continue;
        }
        let v = v.trim();
        let q = v.chars().next().filter(|c| *c == '"' || *c == '\'')?;
        let inner = v[1..].split(q).next()?;
        let plain = !inner.is_empty() && inner.chars().all(|c| c.is_ascii_alphanumeric() || "._-+".contains(c));
        return plain.then(|| inner.to_string());
    }
    None
}

// ---- apps and uninstall ---------------------------------------------------------------------------------------

/// `penjing apps --json`
/// `penjing projects --json`: projects and the environments they use, both ways. Read from files only.
#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct Projects {
    #[serde(deserialize_with = "n")]
    pub seconds: f64,
    #[serde(deserialize_with = "v")]
    pub projects: Vec<Project>,
    #[serde(deserialize_with = "v")]
    pub environments: Vec<EnvRow>,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct Project {
    #[serde(deserialize_with = "s")]
    pub path: String,
    #[serde(deserialize_with = "s")]
    pub name: String,
    #[serde(deserialize_with = "on")]
    pub modified: Option<f64>,
    #[serde(deserialize_with = "b")]
    pub remote: bool,
    #[serde(deserialize_with = "v")]
    pub envs: Vec<ProjectEnv>,
}

/// One environment a project uses: its own (a venv, node_modules) or a link to a shared one (`env`).
#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct ProjectEnv {
    #[serde(deserialize_with = "s")]
    pub kind: String,
    #[serde(deserialize_with = "s")]
    pub label: String,
    #[serde(deserialize_with = "on")]
    pub bytes: Option<f64>,
    #[serde(deserialize_with = "on")]
    pub packages: Option<f64>,
    #[serde(deserialize_with = "os")]
    pub env: Option<String>,
}

/// A shared environment (a Python, Node, Rust toolchain or Conda env) and everything found that uses it.
#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct EnvRow {
    #[serde(deserialize_with = "s")]
    pub id: String,
    #[serde(deserialize_with = "s")]
    pub kind: String,
    #[serde(deserialize_with = "s")]
    pub label: String,
    #[serde(deserialize_with = "s")]
    pub path: String,
    #[serde(deserialize_with = "on")]
    pub bytes: Option<f64>,
    #[serde(deserialize_with = "on")]
    pub modified: Option<f64>,
    #[serde(deserialize_with = "vs")]
    pub used_by: Vec<String>,
    #[serde(deserialize_with = "vs")]
    pub users: Vec<String>,
    #[serde(deserialize_with = "b")]
    pub default: bool,
    #[serde(deserialize_with = "os")]
    pub comes_back: Option<String>,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct Apps {
    #[serde(deserialize_with = "v")]
    pub apps: Vec<AppRow>,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct AppRow {
    #[serde(deserialize_with = "s")]
    pub id: String,
    #[serde(deserialize_with = "s")]
    pub name: String,
    /// system, flatpak, snap, appimage, penjing
    #[serde(deserialize_with = "s")]
    pub source: String,
    #[serde(deserialize_with = "s")]
    pub package: String,
    #[serde(deserialize_with = "os")]
    pub icon: Option<String>,
    #[serde(deserialize_with = "on")]
    pub bytes: Option<f64>,
    /// Installed or last updated; last used and GNOME's usage score (None where the desktop does not keep it).
    #[serde(deserialize_with = "on")]
    pub installed: Option<f64>,
    #[serde(deserialize_with = "on")]
    pub used: Option<f64>,
    #[serde(deserialize_with = "on")]
    pub usage: Option<f64>,
}

/// `penjing suggestions --json`: apps suggested (by an agent, through MCP) and waiting for the user.
#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct Suggestions {
    #[serde(deserialize_with = "v")]
    pub suggestions: Vec<Suggestion>,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct Suggestion {
    #[serde(deserialize_with = "s")]
    pub id: String,
    /// The link as the agent gave it.
    #[serde(deserialize_with = "s")]
    pub link: String,
    /// agent, window or cli
    #[serde(deserialize_with = "s")]
    pub by: String,
    #[serde(deserialize_with = "n")]
    pub unix: f64,
    #[serde(deserialize_with = "s")]
    pub name: String,
    /// app or repository
    #[serde(deserialize_with = "s")]
    pub kind: String,
    /// Where updates would come from, and who publishes it, as the engine read them from the source.
    #[serde(deserialize_with = "s")]
    pub source: String,
    #[serde(deserialize_with = "s")]
    pub owner: String,
    #[serde(deserialize_with = "s")]
    pub owner_link: String,
    #[serde(deserialize_with = "b")]
    pub installed: bool,
    #[serde(deserialize_with = "vs")]
    pub notes: Vec<String>,
}

/// `penjing uninstall ID --dry-run --json`
#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct Plan {
    #[serde(deserialize_with = "s")]
    pub id: String,
    #[serde(deserialize_with = "s")]
    pub name: String,
    /// packagekit, flatpak, snap or trash
    #[serde(deserialize_with = "s")]
    pub how: String,
    /// Why Penjing will not do it.
    #[serde(deserialize_with = "os")]
    pub refused: Option<String>,
    /// The app is removed with a password dialog.
    #[serde(deserialize_with = "b")]
    pub password: bool,
    #[serde(deserialize_with = "v")]
    pub removes: Vec<PlanItem>,
    #[serde(deserialize_with = "v")]
    pub leftovers: Vec<Leftover>,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct PlanItem {
    #[serde(deserialize_with = "s")]
    pub name: String,
    /// app, unused (a dependency nothing else uses) or file
    #[serde(deserialize_with = "s")]
    pub role: String,
    #[serde(deserialize_with = "on")]
    pub bytes: Option<f64>,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct Leftover {
    /// The path from the home folder; what `--leftovers` takes.
    #[serde(deserialize_with = "s")]
    pub id: String,
    #[serde(deserialize_with = "s")]
    pub label: String,
    #[serde(deserialize_with = "n")]
    pub bytes: f64,
    /// Ticked at first: the engine is certain it is this app's own.
    #[serde(rename = "default", deserialize_with = "b")]
    pub ticked: bool,
    #[serde(deserialize_with = "s")]
    pub why: String,
}

/// Parses an answer. Some(..) when stdout is a JSON object of the expected shape.
pub fn parse<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Option<T> {
    match serde_json::from_slice::<Value>(bytes) {
        Ok(v @ Value::Object(_)) => serde_json::from_value(v).ok(),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn penjings_own_update_stands_apart() {
        let c: Check = parse(
            br#"{"plugins":[{"plugin":"system","result":{"updates":[{"id":"firefox"},{"id":"penjing","installed":"0.3.7-2.fc45","available":"0.3.8-2.fc45"}]}},
            {"plugin":"npm","result":{"updates":[{"id":"penjing","available":"9"}]}}]}"#,
        )
        .unwrap();
        assert_eq!(c.own().unwrap().plain_version(), "0.3.8");
        assert_eq!(c.plugins[0].others().iter().map(|u| u.id.as_str()).collect::<Vec<_>>(), ["firefox"]);
        assert_eq!(c.plugins[1].others().len(), 1, "another program of that name is a row like any other");
        assert_eq!(c.pending().0, 3, "it still counts");
        assert!(
            parse::<Check>(br#"{"plugins":[{"plugin":"system","result":{"updates":[{"id":"firefox"}]}}]}"#)
                .unwrap()
                .own()
                .is_none()
        );
    }

    #[test]
    fn remind_status() {
        let r: Remind = parse(br#"{"available":true,"on":false,"why":"","latest":{"version":"0.2.0","url":"https://github.com/avtak/penjing/releases/tag/v0.2.0","newer":true}}"#).unwrap();
        assert!(r.available && !r.on);
        assert_eq!(r.newer().unwrap().version, "0.2.0");
        let r: Remind = parse(br#"{"available":false,"on":false,"why":"x","latest":null}"#).unwrap();
        assert!(r.newer().is_none() && r.why == "x");
        let r: Remind = parse(br#"{"latest":{"version":"9","url":"https://example.com/x","newer":true}}"#).unwrap();
        assert!(r.newer().is_none(), "only this project's release page is offered");
    }

    #[test]
    fn repo_draft() {
        let j = r#"{"id":"anydesk","installed":false,"notes":["a"],"repo":{"id":"anydesk","name":"AnyDesk","package":"anydesk",
            "url":"https://rpm.anydesk.com/fedora/$basearch/","suite":"","components":"","key_url":"https://keys.anydesk.com/repos/RPM-GPG-KEY",
            "fingerprints":["06B5EA2FAE208E7CDA9761DCA2FB21D5A8772835"],"file":"/etc/yum.repos.d/penjing-anydesk.repo",
            "added":false,"installed":true,"version":"8.1.0","existing":null}}"#;
        let a: Added = parse(j.as_bytes()).unwrap();
        assert!(a.toml.is_empty() && a.error.is_none());
        let r = a.repo.unwrap();
        assert_eq!((r.id.as_str(), r.version.as_deref(), r.existing), ("anydesk", Some("8.1.0"), None));
        assert_eq!(fingerprint_groups(&r.fingerprints[0]), "06B5 EA2F AE20 8E7C DA97  61DC A2FB 21D5 A877 2835");
        // A manifest draft has no repo.
        let m: Added = parse(br#"{"toml":"id = \"x\"","id":"x","notes":[]}"#).unwrap();
        assert!(m.repo.is_none());
    }

    #[test]
    fn lenient_fields() {
        let c: Clean = parse(br#"{"items":[{"id":"uv","bytes":null,"default":false},{"id":"t","bytes":"12","permanent":true},{"oops":1},7]}"#).unwrap();
        assert_eq!(c.items.len(), 3); // the number 7 is not an item; {"oops":1} is an item with defaults
        assert_eq!(c.items[0].bytes, None);
        assert!(!c.items[0].ticked_at_first());
        assert_eq!(c.items[1].bytes, Some(12.0));
        assert!(!c.items[1].ticked_at_first());
        assert!(c.items[2].ticked_at_first());
    }

    #[test]
    fn an_old_root_helper_is_named_with_its_command() {
        let c: Clean = parse(br#"{"items":[{"id":"coredumps","detail":"3 crash dumps. The root helper on this computer is from an older Penjing. Install it again before this can be cleaned, so that it asks for your password: sudo /usr/share/penjing/helper/install.sh"},{"id":"trash"}]}"#).unwrap();
        assert_eq!(c.helper_update(None).as_deref(), Some("sudo /usr/share/penjing/helper/install.sh"));
        let old = Helper { installed: true, current: false, command: "sudo /x/install.sh".into() };
        let kernels: Clean = parse(br#"{"items":[{"id":"old-kernels","default":false}]}"#).unwrap();
        assert_eq!(kernels.helper_update(Some(&old)).as_deref(), Some("sudo /x/install.sh"));
        let current = Helper { current: true, ..old.clone() };
        assert_eq!(kernels.helper_update(Some(&current)), None);
        let none = Helper { installed: false, ..old.clone() };
        assert_eq!(kernels.helper_update(Some(&none)), None, "no helper: the rows say how to install it");
        let trash: Clean = parse(br#"{"items":[{"id":"trash"}]}"#).unwrap();
        assert_eq!(trash.helper_update(Some(&old)), None, "nothing here needs the helper");
    }

    #[test]
    fn check_counts_and_errors() {
        let c: Check = parse(
            br#"{"plugins":[
            {"plugin":"system","name":"System","result":{"updates":[{"id":"a"},{"id":"b","unsure":true}]}},
            {"plugin":"fwupd","manual":true,"result":{"updates":[{"id":"fw"}]}},
            {"plugin":"npm","error":"npm not found","result":null}]}"#,
        )
        .unwrap();
        assert_eq!(c.pending(), (1, true));
        assert_eq!(c.plugins[2].error.as_deref(), Some("npm not found"));
        assert_eq!(c.plugins[1].title(), "fwupd");
    }

    #[test]
    fn care_settings() {
        let c: Care = parse(br#"{"plugins":[{"plugin":"battery","result":{"settings":[{"id":"charge-limit","value":80,"min":20,"max":100,"step":5}]}},
            {"plugin":"startup","result":{"settings":[{"id":"x","value":true},{"id":"y","value":"off"}]}},{"plugin":"memory","error":{"code":1}}]}"#)
        .unwrap();
        assert_eq!(c.setting("battery", "charge-limit").and_then(Setting::value_num), Some(80.0));
        let st = &c.result("startup").unwrap().settings;
        assert!(st[0].value_bool() && !st[1].value_bool());
        assert!(c.result("memory").is_none());
        assert_eq!(c.plugin("memory").unwrap().error.as_deref(), Some(r#"{"code":1}"#));
    }

    #[test]
    fn info_items_and_checks() {
        let c: Clean =
            parse(br#"{"items":[{"id":"vm","bytes":100,"info":true},{"id":"a","bytes":5},{"id":"b","info":"yes"}]}"#)
                .unwrap();
        assert!(!c.items[0].ticked_at_first() && c.items[1].ticked_at_first() && c.items[2].info); // "yes" protects too
        assert_eq!(c.bytes(), 5.0); // information is not counted as what can go
        let k: Checks = parse(br#"{"plugins":[{"plugin":"health","result":{"group":"Health","checks":[
            {"id":"boot","name":"Start-up","state":"ok","detail":"20 s"},{"id":"x","state":"odd"},{"id":"y","state":"bad"}]}},
            {"plugin":"backup-check","error":"exit 1"}]}"#)
        .unwrap();
        let h = k.result("health").unwrap();
        assert_eq!(h.checks.iter().map(CheckRow::level).collect::<Vec<_>>(), ["ok", "unknown", "bad"]);
        assert!(k.result("backup-check").is_none() && k.plugin("backup-check").unwrap().error.is_some());
    }

    #[test]
    fn not_an_object() {
        assert!(parse::<Check>(b"[1,2]").is_none());
        assert!(parse::<Check>(b"").is_none());
        assert!(parse::<Check>(b"penjing: error").is_none());
    }

    #[test]
    fn added_and_manifest_id() {
        let a: Added = parse(
            br#"{"toml":"id = \"zellij\"\nname = \"x\"","notes":["a",1],"installed":false,"file":null,"error":null}"#,
        )
        .unwrap();
        assert!(a.error.is_none() && a.file.is_none());
        assert_eq!(a.notes, vec!["a"]);
        assert_eq!(manifest_id(&a.toml).as_deref(), Some("zellij"));
        assert_eq!(manifest_id("name = 1"), None);
        assert_eq!(manifest_id("id='zellij'\n").as_deref(), Some("zellij"));
        assert_eq!(manifest_id("id=\"x\" # comment").as_deref(), Some("x"));
        assert_eq!(manifest_id("[source]\nid = \"nested\""), None);
        assert_eq!(manifest_id("id = \"a b\""), None);
    }
}
