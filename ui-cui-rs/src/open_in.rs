//! Opens a project's folder in the user's own editor or git app: the ones Penjing knows how to hand a folder to, and that are
//! installed. Off the UI thread, with nothing of the project's run by Penjing.

use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::OnceLock;

struct Known {
    name: &'static str,
    /// Its command, when it is on PATH.
    commands: &'static [&'static str],
    /// Its Flatpak.
    flatpak: &'static str,
    /// What stands before the folder.
    before: &'static [&'static str],
}

const KNOWN: [Known; 8] = [
    Known { name: "VS Code", commands: &["code"], flatpak: "com.visualstudio.code", before: &[] },
    Known { name: "VSCodium", commands: &["codium"], flatpak: "com.vscodium.codium", before: &[] },
    Known { name: "Cursor", commands: &["cursor"], flatpak: "", before: &[] },
    Known { name: "Zed", commands: &["zeditor", "zed"], flatpak: "dev.zed.Zed", before: &[] },
    Known { name: "GitKraken", commands: &["gitkraken"], flatpak: "com.axosoft.GitKraken", before: &["-p"] },
    Known { name: "Sublime Merge", commands: &["smerge"], flatpak: "com.sublimemerge.App", before: &[] },
    Known { name: "gitg", commands: &["gitg"], flatpak: "org.gnome.gitg", before: &[] },
    Known { name: "Git Cola", commands: &["git-cola"], flatpak: "com.github.git_cola.git-cola", before: &["--repo"] },
];

/// An app that is installed: its name, and the command line before the folder.
pub struct App {
    pub name: &'static str,
    line: Vec<String>,
}

/// Looked for once: an app installed meanwhile shows after the window opens again.
pub fn apps() -> &'static [App] {
    static FOUND: OnceLock<Vec<App>> = OnceLock::new();
    FOUND.get_or_init(|| {
        // For pictures and tests: these names, whatever is installed.
        let fake = std::env::var("PENJING_CUI_OPEN_IN").ok();
        KNOWN
            .iter()
            .filter_map(|k| match &fake {
                Some(f) => f.split(',').any(|n| n == k.name).then(|| App { name: k.name, line: vec!["true".into()] }),
                None => installed(k),
            })
            .collect()
    })
}

fn installed(k: &Known) -> Option<App> {
    let mut line: Vec<String> = match k.commands.iter().find(|c| on_path(c)) {
        Some(c) => vec![(*c).to_string()],
        None if !k.flatpak.is_empty() && flatpak_here(k.flatpak) => {
            ["flatpak", "run", k.flatpak].map(String::from).to_vec()
        }
        None => return None,
    };
    line.extend(k.before.iter().map(|b| (*b).to_string()));
    Some(App { name: k.name, line })
}

fn on_path(c: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(c).is_file()))
}

fn flatpak_here(id: &str) -> bool {
    let home = std::env::var("HOME").unwrap_or_default();
    ["/var/lib/flatpak".to_string(), format!("{home}/.local/share/flatpak")]
        .iter()
        .any(|d| Path::new(d).join("app").join(id).is_dir())
}

/// The folder must be a real one with a whole path, so it can never be read as an option.
pub fn open(app: &str, folder: &str) {
    let Some(a) = apps().iter().find(|a| a.name == app) else { return };
    if !folder.starts_with('/') || !Path::new(folder).is_dir() {
        return;
    }
    let (line, folder) = (a.line.clone(), folder.to_string());
    std::thread::spawn(move || {
        let _ = Command::new(&line[0])
            .args(&line[1..])
            .arg(&folder)
            .current_dir(&folder)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    });
}
