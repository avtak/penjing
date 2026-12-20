//! ~/.config/penjing/config.toml: which plugins are off, what `penjing coverage` leaves out, and whether update
//! reminders are on.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Default, Deserialize, Serialize)]
pub struct Config {
    #[serde(default)]
    pub disabled: Vec<String>,
    #[serde(default)]
    pub coverage: Coverage,
    #[serde(default)]
    pub reminders: Reminders,
}

/// `penjing remind on` writes this: the timer is enabled, and a newer Penjing is looked up once a day.
#[derive(Default, Deserialize, Serialize)]
pub struct Reminders {
    #[serde(default)]
    pub on: bool,
}

#[derive(Deserialize, Serialize)]
pub struct Coverage {
    /// Installs the user updates by hand or another way: never named.
    #[serde(default)]
    pub known: Vec<String>,
    /// ~/.local/bin links into these folders are someone else's (a repo's own scripts).
    #[serde(default)]
    pub skip_links_into: Vec<String>,
    /// Where to look for Python venvs (3 levels down).
    #[serde(default = "default_venv_roots")]
    pub venv_roots: Vec<String>,
}

impl Default for Coverage {
    fn default() -> Self {
        Coverage { known: vec![], skip_links_into: vec![], venv_roots: default_venv_roots() }
    }
}

fn default_venv_roots() -> Vec<String> {
    vec!["~/dev".into()]
}

fn path() -> Result<PathBuf, String> {
    let base = crate::paths::config_home().ok_or("HOME is not set")?;
    Ok(base.join("penjing/config.toml"))
}

pub fn load() -> Result<Config, String> {
    let p = path()?;
    match std::fs::read_to_string(&p) {
        Ok(s) => toml::from_str(&s).map_err(|e| format!("{}: {e}", p.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Config::default()),
        Err(e) => Err(format!("{}: {e}", p.display())),
    }
}

pub fn set_enabled(id: &str, on: bool) -> Result<(), String> {
    let mut c = load()?;
    c.disabled.retain(|x| x != id);
    if !on {
        c.disabled.push(id.to_string());
        c.disabled.sort();
    }
    save(&c)
}

pub fn set_reminders(on: bool) -> Result<(), String> {
    let mut c = load()?;
    c.reminders.on = on;
    save(&c)
}

/// `penjing coverage --known NAME`: the user updates it another way; never name it again.
pub fn add_known(name: &str) -> Result<(), String> {
    let mut c = load()?;
    if !c.coverage.known.iter().any(|x| x == name) {
        c.coverage.known.push(name.to_string());
        c.coverage.known.sort();
    }
    save(&c)
}

/// `penjing coverage --forget NAME`: off the by-hand list; it is named again when nothing updates it.
pub fn remove_known(name: &str) -> Result<bool, String> {
    let mut c = load()?;
    let n = c.coverage.known.len();
    c.coverage.known.retain(|x| x != name);
    let was = c.coverage.known.len() < n;
    if was {
        save(&c)?;
    }
    Ok(was)
}

fn save(c: &Config) -> Result<(), String> {
    let p = path()?;
    std::fs::create_dir_all(p.parent().ok_or("the settings file has no folder")?).map_err(|e| e.to_string())?;
    // Written beside it, then renamed over it: a full disk leaves the old file, never an empty one (an empty file
    // reads as the defaults, which would switch every source back on).
    let tmp = p.with_extension("toml.tmp");
    std::fs::write(&tmp, toml::to_string(c).map_err(|e| e.to_string())?)
        .and_then(|()| std::fs::rename(&tmp, &p))
        .map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            format!("{}: {e}", p.display())
        })
}
