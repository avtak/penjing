//! Finding plugins and calling them (PLUGINS.md).

use serde::Deserialize;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub const CONTRACT: u32 = 1;

#[derive(Deserialize)]
struct Manifest {
    contract: u32,
    id: String,
    name: String,
    kind: String,
    exec: String,
    #[serde(default = "default_order")]
    order: i32,
    #[serde(default)]
    needs: Vec<String>,
    subcommands: Vec<String>,
    #[serde(default)]
    critical: bool,
    #[serde(default)]
    manual: bool,
    /// Its `status` is a list of read-only checks (PLUGINS.md, "Checks"); `penjing care` leaves it out.
    #[serde(default)]
    checks: bool,
    /// What the Sources page says about it, and how to set it up (sources.rs).
    source: Option<crate::sources::SourceInfo>,
}

fn default_order() -> i32 {
    50
}

#[derive(Clone)]
pub struct Plugin {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub critical: bool,
    /// `update` without --plugin only checks it (firmware).
    pub manual: bool,
    /// `status` answers checks (health, backup), run by `penjing checks`, not `penjing care`.
    pub checks: bool,
    order: i32,
    needs: Vec<String>,
    subcommands: Vec<String>,
    exec: PathBuf,
    pub source: Option<crate::sources::SourceInfo>,
}

impl Plugin {
    /// The plugin's folder: helpers that ship with it live there (plugins/system/pkcon_ask.py).
    pub fn dir(&self) -> Option<&Path> {
        self.exec.parent()
    }
}

/// Set by `penjing remind`: every plugin call after it runs with `PENJING_NO_PROMPT=1`, no stdin and no stderr.
static QUIET: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_quiet(on: bool) {
    QUIET.store(on, std::sync::atomic::Ordering::Relaxed);
}

fn search_path() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::env::var("PENJING_PLUGIN_PATH")
        .map(|s| s.split(':').filter(|x| !x.is_empty()).map(PathBuf::from).collect())
        .unwrap_or_default();
    // Your own plugins: next to your own app manifests (~/.config/penjing/apps). Not under ~/.local/share/penjing,
    // which an install to ~/.local owns and an uninstall empties.
    if let Some(c) = crate::paths::config_home() {
        v.push(c.join("penjing/plugins"));
    }
    v.extend(crate::paths::under("plugins"));
    v
}

fn load(dir: &Path) -> Result<Plugin, String> {
    let f = dir.join("plugin.toml");
    let text = std::fs::read_to_string(&f).map_err(|e| format!("{}: {e}", f.display()))?;
    let m: Manifest = toml::from_str(&text).map_err(|e| format!("{}: {e}", f.display()))?;
    if m.contract != CONTRACT {
        return Err(format!("{}: contract {} (this Penjing knows {CONTRACT})", f.display(), m.contract));
    }
    Ok(Plugin {
        exec: dir.join(&m.exec),
        id: m.id,
        name: m.name,
        kind: m.kind,
        critical: m.critical,
        manual: m.manual,
        checks: m.checks,
        order: m.order,
        needs: m.needs,
        subcommands: m.subcommands,
        source: m.source,
    })
}

/// A plugin another one of the same id hides: the first folder on the search path wins, so a plugin in
/// `~/.config/penjing/plugins` replaces the one penjing ships. `penjing plugins` and `penjing doctor` say so.
pub struct Shadow {
    pub id: String,
    /// The folder whose plugin runs.
    pub used: PathBuf,
    /// The folder whose plugin is never run.
    pub hidden: PathBuf,
}

impl Shadow {
    pub fn text(&self) -> String {
        format!("{}: the plugin in {} replaces the one in {}", self.id, tilde(&self.used), tilde(&self.hidden))
    }
}

/// A path with the home folder as `~`.
fn tilde(p: &Path) -> String {
    match std::env::var_os("HOME")
        .map(PathBuf::from)
        .and_then(|h| p.strip_prefix(&h).ok().map(|r| r.display().to_string()))
    {
        Some(r) if !r.is_empty() => format!("~/{r}"),
        _ => p.display().to_string(),
    }
}

/// Every plugin on the search path, first folder wins per id, sorted by `order`.
pub fn discover() -> Result<Vec<Plugin>, String> {
    discover_all().map(|(p, _)| p)
}

/// `discover`, and the plugins that were hidden by one of the same id.
pub fn discover_all() -> Result<(Vec<Plugin>, Vec<Shadow>), String> {
    let mut out: Vec<Plugin> = vec![];
    let mut shadows: Vec<Shadow> = vec![];
    for root in search_path() {
        let Ok(rd) = std::fs::read_dir(&root) else { continue };
        let mut dirs: Vec<PathBuf> =
            rd.flatten().map(|e| e.path()).filter(|p| p.join("plugin.toml").is_file()).collect();
        dirs.sort();
        for d in dirs {
            match load(&d) {
                Ok(p) => match out.iter().find(|q| q.id == p.id) {
                    None => out.push(p),
                    // The same folder twice on the path is not a shadow.
                    Some(q) if q.dir().and_then(|x| x.canonicalize().ok()) == d.canonicalize().ok() => {}
                    Some(q) => shadows.push(Shadow {
                        id: p.id,
                        used: q.dir().map(Path::to_path_buf).unwrap_or_default(),
                        hidden: d.clone(),
                    }),
                },
                Err(e) => eprintln!("penjing: skipped a plugin: {e}"),
            }
        }
    }
    out.sort_by(|a, b| a.order.cmp(&b.order).then(a.id.cmp(&b.id)));
    Ok((out, shadows))
}

pub fn find(id: &str) -> Result<Plugin, String> {
    discover()?.into_iter().find(|p| p.id == id).ok_or_else(|| format!("No plugin named {id} (see: penjing plugins)"))
}

/// "a|b" is there when one of them is.
pub fn on_path(cmd: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|p| cmd.split('|').any(|c| std::env::split_paths(&p).any(|d| d.join(c).is_file())))
}

impl Plugin {
    /// Commands this plugin needs on PATH (plugin.toml `needs`).
    pub fn needs(&self) -> &[String] {
        &self.needs
    }

    pub fn answers(&self, sub: &str) -> bool {
        self.subcommands.iter().any(|s| s == sub)
    }

    /// Ok if every needed command exists and the plugin (if it can) says this machine uses it.
    pub fn usable(&self) -> Result<(), String> {
        if let Some(n) = self.needs.iter().find(|n| !on_path(n)) {
            return Err(format!("{} not installed", n.replace('|', " or ")));
        }
        if self.answers("detect") {
            match self.call("detect", &[], false) {
                Ok(v) if v["present"] == Value::Bool(true) => {}
                Ok(_) => return Err("not used on this machine".into()),
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    /// Run one subcommand. stderr goes to the user's terminal; stdout must be one JSON object.
    pub fn call(&self, sub: &str, args: &[&str], yes: bool) -> Result<Value, String> {
        let quiet = QUIET.load(std::sync::atomic::Ordering::Relaxed);
        let state = crate::paths::state_home().map(|s| s.join("penjing").join(&self.id)).ok_or("HOME is not set")?;
        let _ = std::fs::create_dir_all(&state);
        // What the check already told the user is not said again by the update after it.
        static CHECKED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
        let mut checked = CHECKED.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let again = checked.contains(&self.id).then_some(("PENJING_CHECKED", "1"));
        if sub == "check" {
            checked.push(self.id.clone());
        }
        drop(checked);
        let out = Command::new(&self.exec)
            .envs(again)
            .arg(sub)
            .args(args)
            // Plugins read the tools' output (dnf, apt, flatpak, systemctl ...) by its English words. LC_ALL wins over
            // the LANG=C some set themselves, and a German or Persian desktop would otherwise break the parsing.
            .env("LC_ALL", "C.UTF-8")
            .env_remove("LANGUAGE")
            .env("PENJING_CONTRACT", CONTRACT.to_string())
            .env("PENJING_YES", if yes { "1" } else { "0" })
            .env("PENJING_NO_PROMPT", if quiet { "1" } else { "0" })
            .env("PENJING_STATE", &state)
            .env("PENJING_BIN", crate::paths::self_exe().ok_or("cannot find the penjing program")?)
            .stdin(if quiet { Stdio::null() } else { Stdio::inherit() })
            .stderr(if quiet { Stdio::null() } else { Stdio::inherit() })
            .output()
            .map_err(|e| format!("cannot run {}: {e}", self.exec.display()))?;
        if !out.status.success() {
            return Err(format!("`{sub}` exited with {}", out.status));
        }
        let mut v =
            serde_json::from_slice(&out.stdout).map_err(|e| format!("`{sub}` did not print valid JSON: {e}"))?;
        no_controls(&mut v);
        Ok(v)
    }
}

/// File, folder and image names reach the terminal through a plugin's answer: an escape code in one could redraw the
/// list above a question. Line breaks and tabs stay (checks use them).
fn no_controls(v: &mut Value) {
    match v {
        Value::String(s) if s.chars().any(|c| c.is_control() && c != '\n' && c != '\t') => {
            s.retain(|c| !c.is_control() || c == '\n' || c == '\t');
        }
        Value::Array(a) => a.iter_mut().for_each(no_controls),
        Value::Object(o) => o.values_mut().for_each(no_controls),
        _ => {}
    }
}

#[cfg(test)]
mod control_tests {
    #[test]
    fn escape_codes_in_names_are_dropped() {
        let mut v = serde_json::json!({"items": [{"name": "a\u{1b}[2Jb\u{7}", "detail": "x\ny\tz"}]});
        super::no_controls(&mut v);
        assert_eq!(v["items"][0]["name"], "a[2Jb");
        assert_eq!(v["items"][0]["detail"], "x\ny\tz");
    }
}
