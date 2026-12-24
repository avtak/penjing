//! `penjing uninstall ID`: take an app off this computer, with the files it leaves behind, carefully.
//!
//! 1. A plan, from the package manager's own simulation: the app and everything the manager would remove with it.
//!    It is refused, with the reason, when that is more than the app's own package and the dependencies nothing else
//!    uses, or anything the system protects or needs (the desktop shell, the kernel, PackageKit, systemd, the
//!    package manager itself).
//! 2. The files it leaves behind, found only by exact names: `~/.config/NAME`, `~/.cache/NAME`,
//!    `~/.local/share/NAME`, `~/.local/state/NAME`, `~/.var/app/FLATPAK-ID`, `~/snap/NAME`, and a few paths of known
//!    apps (a short list below). Never a guess. A folder another installed app also uses is never offered. Only
//!    settings, caches and state named exactly like the app are ticked; its data (profiles, messages, libraries)
//!    is offered unticked.
//! 3. The removal, through the right tool, then a check that the app is really gone. Leftovers go to the Trash.
//!
//! An agent never gets here (main.rs refuses it): uninstalling is the user's.

use crate::installed::{self, App, Manager};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

// ------------------------------------------------------------------------------------------------------------
// What the package manager would remove
// ------------------------------------------------------------------------------------------------------------

/// What a simulated removal lists.
#[derive(Debug, Default, PartialEq)]
pub struct Sim {
    /// The packages asked for (when the manager lists them).
    pub removes: Vec<String>,
    /// Other installed software that needs them: it would go too.
    pub dependents: Vec<String>,
    /// Dependencies nothing else uses.
    pub unused: Vec<String>,
    /// Why the manager would not do it.
    pub error: Option<String>,
}

/// dnf 4 and dnf 5 (`dnf remove --assumeno`): "Removing:", "Removing dependent packages:",
/// "Removing unused dependencies:", each followed by lines that start with one space and the package's name.
pub fn parse_dnf(text: &str) -> Sim {
    let mut s = Sim::default();
    let mut section = 0;
    for l in text.lines() {
        match l.trim_end() {
            "Removing:" => section = 1,
            "Removing dependent packages:" => section = 2,
            "Removing unused dependencies:" => section = 3,
            t if t.is_empty() || !t.starts_with(' ') => {
                section = 0;
                if s.error.is_none()
                    && (t.contains("Problem")
                        || t.contains("Failed to resolve")
                        || t.contains("protected")
                        || t.starts_with("Error")
                        || t.contains("No match")
                        || t.contains("is not installed"))
                {
                    s.error = Some(t.to_string());
                }
            }
            t if t.starts_with("  ") => {
                // A wrapped line of dnf 4 (architecture and version on the next line), or a problem's detail.
                if s.error.is_none() && t.trim_start().starts_with("- ") && section == 0 {
                    s.error = Some(t.trim().to_string());
                }
            }
            t => {
                let name = t.split_whitespace().next().unwrap_or("").to_string();
                match section {
                    1 => s.removes.push(name),
                    2 => s.dependents.push(name),
                    3 => s.unused.push(name),
                    _ => {}
                }
            }
        }
    }
    s
}

/// `apt-get -s remove`: one "Remv name [version]" line per package.
pub fn parse_apt(text: &str) -> (Vec<String>, Option<String>) {
    let names = text
        .lines()
        .filter_map(|l| l.strip_prefix("Remv "))
        .filter_map(|r| r.split_whitespace().next())
        .map(|n| n.split(':').next().unwrap_or(n).to_string())
        .collect();
    let err = text.lines().find(|l| l.starts_with("E:")).map(|l| l.trim_start_matches("E:").trim().to_string());
    (names, err)
}

/// `rpm -e --test PKG`, which needs no root: it prints "error: Failed dependencies:" and one line per installed
/// package that needs it ("libjq.so.1()(64bit) is needed by (installed) jq-1.8.2-3.1.x86_64"). `names`: PKG itself
/// when rpm has nothing against it; `dependents`: the names of those other packages.
pub fn parse_rpm_test(pkg: &str, text: &str) -> Sim {
    let mut s = Sim::default();
    for l in text.lines() {
        let l = l.trim();
        if let Some((_, who)) = l.split_once(" is needed by (installed) ") {
            let n = rpm_name(who.trim());
            if n != pkg && !s.dependents.contains(&n) {
                s.dependents.push(n);
            }
        } else if l.starts_with("error:") && !l.contains("Failed dependencies") && s.error.is_none() {
            s.error = Some(l.trim_start_matches("error:").trim().to_string());
        }
    }
    if s.error.is_none() && s.dependents.is_empty() && text.contains("is not installed") {
        s.error = Some(format!("{pkg} is not installed"));
    }
    if s.error.is_none() {
        s.removes.push(pkg.to_string());
    }
    s
}

/// `jq-1.8.2-3.1.x86_64` (name-version-release.arch) -> `jq`.
fn rpm_name(nevra: &str) -> String {
    let no_arch = nevra.rsplit_once('.').map_or(nevra, |x| x.0);
    let mut parts = no_arch.rsplitn(3, '-');
    parts.next();
    parts.next();
    parts.next().unwrap_or(no_arch).to_string()
}

/// `pacman -Rs --print --print-format %n`: one name per line; anything else is a complaint.
pub fn parse_pacman(text: &str) -> (Vec<String>, Option<String>) {
    let mut names = vec![];
    let mut err = None;
    for l in text.lines() {
        let l = l.trim();
        if l.starts_with("error:") || l.starts_with("warning: ") && l.contains("not found") {
            err.get_or_insert_with(|| l.to_string());
        } else if !l.is_empty() && !l.contains(' ') {
            names.push(l.to_string());
        }
    }
    (names, err)
}

fn run_c(prog: &str, args: &[&str]) -> Option<(bool, String)> {
    let o =
        Command::new(prog).args(args).env("LC_ALL", "C").env_remove("LANGUAGE").stdin(Stdio::null()).output().ok()?;
    let mut t = String::from_utf8_lossy(&o.stdout).into_owned();
    t.push('\n');
    t.push_str(&String::from_utf8_lossy(&o.stderr));
    Some((o.status.success(), t))
}

/// Asks the package manager what removing `pkg` would do. Nothing changes: every call is its dry run.
fn simulate(m: Manager, pkg: &str) -> Sim {
    use crate::plugin::on_path;
    let fail = |why: &str| Sim { error: Some(why.to_string()), ..Sim::default() };
    match m {
        Manager::Rpm if on_path("zypper") => {
            // `zypper remove --dry-run` needs root (rc 5, "Root privileges are required"), and Penjing never runs as
            // root for a plan. rpm tells without it which installed packages need the app. What zypper would call
            // unneeded afterwards cannot be told without root, so on openSUSE only the app's own package goes; its
            // dependencies stay (the Cleanup page lists unused packages).
            let Some((_, t)) = run_c("rpm", &["-e", "--test", "--", pkg]) else { return fail("rpm did not run") };
            parse_rpm_test(pkg, &t)
        }
        Manager::Rpm => {
            let Some((_, t)) = run_c("dnf", &["remove", "--assumeno", "--", pkg]) else {
                return fail("dnf did not run");
            };
            let mut s = parse_dnf(&t);
            if s.removes.is_empty() && s.error.is_none() {
                s.error = Some("the package manager lists nothing to remove".into());
            }
            s
        }
        Manager::Apt => {
            // apt's auto-remove is global: it also lists every package that was an orphan before this app. Only what
            // removing the app newly orphans is its unused dependencies, so the orphans of today are taken out of it.
            let Some((_, plain)) = run_c("apt-get", &["-s", "remove", "--", pkg]) else {
                return fail("apt-get did not run");
            };
            let Some((_, auto)) = run_c("apt-get", &["-s", "remove", "--auto-remove", "--", pkg]) else {
                return fail("apt-get did not run");
            };
            let Some((_, before)) = run_c("apt-get", &["-s", "autoremove"]) else { return fail("apt-get did not run") };
            let (a, err) = parse_apt(&plain);
            let (b, _) = parse_apt(&auto);
            let (already, _) = parse_apt(&before);
            from_two(pkg, a, b, &already, err)
        }
        Manager::Pacman => {
            // Without -s: only the package; it fails when something installed needs it. With -s: its unused dependencies too.
            let Some((_, plain)) = run_c("pacman", &["-R", "--print", "--print-format", "%n", "--", pkg]) else {
                return fail("pacman did not run");
            };
            let Some((_, deep)) = run_c("pacman", &["-Rs", "--print", "--print-format", "%n", "--", pkg]) else {
                return fail("pacman did not run");
            };
            let (a, err) = parse_pacman(&plain);
            let (b, _) = parse_pacman(&deep);
            from_two(pkg, a, b, &[], err)
        }
    }
}

/// `plain`: the package and what needs it. `deep`: and the dependencies nothing else uses. `already`: what the
/// manager would remove anyway, with or without this package (apt's orphans of today): never this app's.
fn from_two(pkg: &str, plain: Vec<String>, deep: Vec<String>, already: &[String], err: Option<String>) -> Sim {
    // An error with names beside it is a plan that was not finished: never shown as the whole plan.
    if plain.is_empty() || err.is_some() {
        return Sim {
            error: Some(err.unwrap_or_else(|| "the package manager lists nothing to remove".into())),
            ..Sim::default()
        };
    }
    let dependents = plain.iter().filter(|n| *n != pkg).cloned().collect();
    let unused = deep.iter().filter(|n| !plain.contains(n) && !already.contains(n)).cloned().collect();
    Sim { removes: vec![pkg.to_string()], dependents, unused, error: None }
}

/// Packages the system needs. A plan that touches one is refused, whoever asks.
const PROTECTED: &[&str] = &[
    "kernel",
    "linux-image",
    "linux-generic",
    "linux-firmware",
    "linux",
    "systemd",
    "packagekit",
    "polkit",
    "policykit-1",
    "dnf",
    "dnf5",
    "libdnf",
    "libdnf5",
    "dnf5daemon",
    "yum",
    "rpm-libs",
    "rpm-build-libs",
    "dpkg",
    "apt",
    "libapt-pkg",
    "zypper",
    "libzypp",
    "pacman",
    "libalpm",
    "glibc",
    "libc6",
    "bash",
    "dash",
    "coreutils",
    "util-linux",
    "sudo",
    "dbus",
    "dbus-broker",
    "gnome-shell",
    "gnome-session",
    "gdm",
    "mutter",
    "plasma-workspace",
    "plasma-desktop",
    "kwin",
    "sddm",
    "lightdm",
    "xfce4-session",
    "cinnamon-session",
    "mate-session",
    "networkmanager",
    "grub2",
    "grub",
    "shim",
];

/// More protected names, in the same way: the desktop and the system's own meta packages, and the display server.
const PROTECTED_MORE: &[&str] = &[
    "ubuntu-desktop",
    "ubuntu-minimal",
    "ubuntu-standard",
    "ubuntu-server",
    "fedora-release",
    "fedora-workstation-product",
    "fedora-repos",
    "fedora-gpg-keys",
    "opensuse-release",
    "archlinux-keyring",
    "gnome-control-center",
    "gnome-settings-daemon",
    "gnome-core",
    "gdm3",
    "kde-plasma-desktop",
    "kde-standard",
    "kubuntu-desktop",
    "xubuntu-desktop",
    "lubuntu-desktop",
    "task-gnome-desktop",
    "task-kde-desktop",
    "task-xfce-desktop",
    "budgie-desktop",
    "xfwm4",
    "xorg-x11-server",
    "xserver-xorg",
    "xorg-server",
    "xwayland",
    "sudo-rs",
    "initramfs-tools",
    "dracut",
    "mkinitcpio",
    "init",
];

/// The same things under the other distributions' spellings (Debian's `network-manager`, `polkitd`, `libc-bin`,
/// Arch's `base` and `shadow`, the boot, the file systems, the microcode, and snapd, which every snap needs).
const PROTECTED_SPELLINGS: &[&str] = &[
    "network-manager",
    "wpa_supplicant",
    "wpasupplicant",
    "polkitd",
    "libc-bin",
    "udev",
    "pam",
    "login",
    "passwd",
    "shadow",
    "shadow-utils",
    "base",
    "base-files",
    "filesystem",
    "e2fsprogs",
    "btrfs-progs",
    "xfsprogs",
    "cryptsetup",
    "lvm2",
    "snapd",
    "intel-ucode",
    "amd-ucode",
    "amd64-microcode",
    "intel-microcode",
    "microcode_ctl",
    "penjing",
];

/// Libraries of the system's own tools, by what their names start with: Debian names them with the version
/// (`libapt-pkg6.0t64`, `libsystemd0`, `libpam0g`), so an exact name would never match.
const PROTECTED_LIBS: &[&str] = &[
    "libapt-pkg",
    "libsystemd",
    "libudev",
    "libpam0",
    "libpam-",
    "libdnf",
    "librpm",
    "libzypp",
    "libalpm",
    "libpolkit",
    "libc6",
];

/// A package the system needs: one of the names above, or one of their parts (`systemd-libs`, `kernel-core`).
pub fn protected(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    PROTECTED
        .iter()
        .chain(PROTECTED_MORE)
        .chain(PROTECTED_SPELLINGS)
        .any(|p| n == *p || n.starts_with(&format!("{p}-")) || n.starts_with(&format!("{p}_")))
        || PROTECTED_LIBS.iter().any(|p| n.starts_with(p))
}

/// Whether the plan may go ahead. Err: the reason, in plain words.
pub fn judge(pkg: &str, sim: &Sim) -> Result<(), String> {
    if let Some(e) = &sim.error {
        return Err(format!("The package manager would not remove it: {e}"));
    }
    if !sim.dependents.is_empty() {
        return Err(format!(
            "Removing {pkg} would also remove {}, which needs it. Penjing only removes an app with the dependencies nothing else uses.",
            list(&sim.dependents)
        ));
    }
    if let Some(p) =
        std::iter::once(&pkg.to_string()).chain(sim.removes.iter()).chain(sim.unused.iter()).find(|n| protected(n))
    {
        return Err(format!("It would remove {p}, which this computer needs to run or to manage its software."));
    }
    Ok(())
}

fn list(v: &[String]) -> String {
    match v {
        [] => String::new(),
        [a] => a.clone(),
        [a, b] => format!("{a} and {b}"),
        [a, b, rest @ ..] => format!("{a}, {b} and {} more", rest.len()),
    }
}

// ------------------------------------------------------------------------------------------------------------
// Files it leaves behind
// ------------------------------------------------------------------------------------------------------------

/// Known apps whose data sits under another name: (a name the app has, paths in the home folder). Exact paths of
/// the app's own, a short list that grows by pull request. A path is still dropped when another installed app
/// would have it too.
const KNOWN: &[(&str, &[&str])] = &[
    ("firefox", &[".mozilla/firefox"]),
    ("thunderbird", &[".thunderbird"]),
    ("google-chrome", &[".config/google-chrome"]),
    ("google-chrome-stable", &[".config/google-chrome"]),
    ("chromium", &[".config/chromium"]),
    ("chromium-browser", &[".config/chromium"]),
    ("brave-browser", &[".config/BraveSoftware/Brave-Browser"]),
    ("microsoft-edge-stable", &[".config/microsoft-edge"]),
    ("code", &[".config/Code", ".vscode"]),
    ("slack", &[".config/Slack"]),
    ("discord", &[".config/discord"]),
    ("signal-desktop", &[".config/Signal"]),
    ("spotify-client", &[".config/spotify"]),
    ("vlc", &[".config/vlc", ".local/share/vlc"]),
    ("gimp", &[".config/GIMP"]),
    ("inkscape", &[".config/inkscape"]),
    ("audacity", &[".audacity-data", ".config/audacity"]),
    ("steam", &[".steam", ".local/share/Steam"]),
    ("telegram-desktop", &[".local/share/TelegramDesktop"]),
    ("obs-studio", &[".config/obs-studio"]),
    ("zoom", &[".zoom", ".config/zoomus.conf"]),
    ("dropbox", &[".dropbox"]),
    ("keepassxc", &[".config/keepassxc"]),
    ("transmission-gtk", &[".config/transmission"]),
];

/// Folders the desktop and many apps share: never named after one app, whatever the package is called.
const SHARED_DIRS: &[&str] = &[
    "autostart",
    "applications",
    "icons",
    "fonts",
    "themes",
    "keyrings",
    "systemd",
    "dconf",
    "pulse",
    "pipewire",
    "Trash",
    "flatpak",
    "containers",
    "mime",
    "gvfs",
    "gtk-3.0",
    "gtk-4.0",
    "gtk-2.0",
    "dbus-1",
    "glib-2.0",
    "xdg-desktop-portal",
    "user-dirs.dirs",
];

#[derive(Debug, Clone, PartialEq)]
pub struct Leftover {
    /// The path from the home folder: `.config/firefox`. Also its id for `--leftovers`.
    pub rel: String,
    pub label: &'static str,
    pub certain: bool,
    pub why: &'static str,
}

impl Leftover {
    /// Ticked at first: certain to be the app's own AND only settings, cache or state. The app's data (a browser
    /// profile, mail, messages, a game library, a Flatpak's or snap's whole folder) is offered unticked: the
    /// person removing the app may still want it, and an emptied Trash cannot give it back (review, 18.11.2026).
    pub fn ticked(&self) -> bool {
        self.certain && matches!(self.label, "Settings" | "Cache" | "State")
    }
}

/// The exact names an app may have in the home folder's data folders: (name, certain).
fn names(app: &App) -> Vec<(String, bool)> {
    let mut v: Vec<(String, bool)> = vec![];
    let mut add = |n: &str, certain: bool| {
        if !v.iter().any(|(x, _)| x == n) {
            v.push((n.to_string(), certain));
        }
    };
    match app.source {
        "system" | "snap" => add(&app.package, app.package.chars().count() >= 4),
        "flatpak" => {
            add(&app.package, true);
            if let Some(last) = app.package.rsplit('.').next().filter(|l| *l != app.package) {
                add(last, false);
            }
        }
        "appimage" => add(app.package.rsplit_once('.').map_or(app.package.as_str(), |x| x.0), false),
        _ => add(&app.package, false), // penjing: the manifest's id
    }
    for d in &app.desktop_ids {
        // A reverse-DNS id of a system package is as exact as a package name.
        add(d, d.chars().count() >= 4 && app.source != "appimage" && app.source != "penjing");
    }
    v.retain(|(n, _)| {
        !n.is_empty() && !n.starts_with('.') && !n.contains(['/', ',']) && !SHARED_DIRS.contains(&n.as_str())
    });
    v
}

/// Every path in the home folder that is named, exactly, for this app (before looking whether it is there).
pub fn named(app: &App) -> Vec<Leftover> {
    let mut out: Vec<Leftover> = vec![];
    let mut push = |rel: String, label, certain, why| {
        if !out.iter().any(|l| l.rel == rel) {
            out.push(Leftover { rel, label, certain, why });
        }
    };
    for (n, certain) in names(app) {
        let why = if certain {
            "named exactly like the app"
        } else {
            "has the app's name, but is not certain to be only its own"
        };
        push(format!(".config/{n}"), "Settings", certain, why);
        push(format!(".cache/{n}"), "Cache", certain, why);
        push(format!(".local/share/{n}"), "Data", certain, why);
        push(format!(".local/state/{n}"), "State", certain, why);
        for (k, paths) in KNOWN.iter() {
            if *k == n && certain {
                for p in paths.iter() {
                    push(p.to_string(), "Data", true, "where this app keeps its data");
                }
            }
        }
    }
    match app.source {
        "flatpak" => push(format!(".var/app/{}", app.package), "Flatpak data", true, "this Flatpak's own folder"),
        "snap" => push(format!("snap/{}", app.package), "Snap data", true, "this snap's own folder"),
        _ => {}
    }
    out
}

/// Settings are small. A `~/.config/NAME` over this size is more likely the app's whole data (an Electron app keeps
/// its profile, sessions and databases there: 247 MB for `ai.opencode.desktop` in the review of 18.11.2026), so it
/// is offered as Data, unticked.
const SETTINGS_CAP: u64 = 5 * 1024 * 1024;

fn settings_or_data(mut l: Leftover, bytes: u64, git: bool) -> Leftover {
    if git {
        // A config kept in git (Neovim, Emacs, fish): it may hold commits that exist nowhere else.
        l.label = "Data";
        l.why = "it holds a git repository: your own work may be in it";
    } else if l.label == "Settings" && bytes > SETTINGS_CAP {
        l.label = "Data";
        l.why =
            "named exactly like the app, but too big to be only settings: it may hold your data (profile, messages)";
    }
    l
}

/// The leftovers to offer: those that exist, are not links, and are not also named for another installed app.
pub fn leftovers(app: &App, others: &[App], home: &Path) -> Vec<(Leftover, u64)> {
    let theirs: BTreeSet<String> =
        others.iter().filter(|o| o.id != app.id).flat_map(|o| named(o).into_iter().map(|l| l.rel)).collect();
    named(app)
        .into_iter()
        .filter(|l| !theirs.contains(&l.rel))
        .filter_map(|l| {
            let p = home.join(&l.rel);
            let md = std::fs::symlink_metadata(&p).ok()?;
            (!md.file_type().is_symlink() && (md.is_dir() || md.is_file())).then(|| {
                let b = installed::tree_bytes(&p);
                (settings_or_data(l, b, md.is_dir() && p.join(".git").exists()), b)
            })
        })
        .collect()
}

// ------------------------------------------------------------------------------------------------------------
// The plan
// ------------------------------------------------------------------------------------------------------------

#[derive(Debug)]
pub struct Item {
    pub name: String,
    /// "app", "unused" (a dependency nothing else uses) or "file"
    pub role: &'static str,
    pub path: Option<PathBuf>,
    pub bytes: Option<u64>,
}

pub struct Plan {
    pub app: App,
    pub items: Vec<Item>,
    pub refused: Option<String>,
    /// "packagekit", "flatpak", "snap" or "trash"
    pub how: &'static str,
    pub leftovers: Vec<(Leftover, u64)>,
    /// Packages the simulation named (the app's own and its unused dependencies).
    pub packages: Vec<String>,
}

fn home() -> PathBuf {
    crate::apps::home()
}

fn short(p: &Path) -> String {
    let h = home();
    p.strip_prefix(&h).map_or_else(|_| p.display().to_string(), |r| format!("~/{}", r.display()))
}

fn item_file(p: PathBuf, what: &str) -> Item {
    Item { name: format!("{what}: {}", short(&p)), role: "file", bytes: Some(installed::tree_bytes(&p)), path: Some(p) }
}

/// A launcher's icon files in the user's icon folder, exactly by its `Icon=` name: `hicolor/*/apps/NAME.png`.
fn user_icons(icon: &str) -> Vec<PathBuf> {
    if icon.contains('/') || icon.starts_with('.') || icon.is_empty() {
        return vec![];
    }
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| home().join(".local/share"))
        .join("icons/hicolor");
    let mut v = vec![];
    if let Ok(rd) = std::fs::read_dir(&base) {
        for size in rd.flatten() {
            for ext in ["png", "svg", "xpm"] {
                let p = size.path().join("apps").join(format!("{icon}.{ext}"));
                if p.is_file() {
                    v.push(p);
                }
            }
        }
    }
    v.sort();
    v
}

/// Symlinks in `~/.local/bin` that point at `target` (or into it).
fn links_to(target: &Path) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(home().join(".local/bin")) else { return vec![] };
    let mut v: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            std::fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_symlink())
                && std::fs::read_link(p).is_ok_and(|t| t.starts_with(target))
        })
        .collect();
    v.sort();
    v
}

/// Finds an app by its id from the list.
fn find(id: &str) -> Result<(App, Vec<App>), String> {
    if id.starts_with('-') || id.chars().any(char::is_control) {
        return Err(format!("not an app id: {id:?}"));
    }
    let all = installed::all();
    let app = all
        .iter()
        .find(|a| a.id == id)
        .cloned()
        .ok_or_else(|| format!("No app {id:?} in the list (see: penjing apps)"))?;
    Ok((app, all))
}

/// Whether an app's own install may go to the Trash: a file or folder inside the home folder, never the home folder
/// itself or a folder that holds other things (a manifest with `path = "~/Documents"` must not take them along).
pub fn removable_install(path: &Path, home: &Path) -> Result<(), String> {
    let rel = path.strip_prefix(home).map_err(|_| format!("{} is not inside your home folder", path.display()))?;
    let parts: Vec<&str> = rel.components().filter_map(|c| c.as_os_str().to_str()).collect();
    if parts.is_empty() || parts.iter().any(|p| *p == ".." || *p == ".") {
        return Err(format!("{} is not a folder or file of its own", path.display()));
    }
    let md = std::fs::symlink_metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if md.file_type().is_symlink() {
        return Err(format!("{} is a link; Penjing does not follow it", path.display()));
    }
    const SHARED: &[&str] = &[
        ".config",
        ".cache",
        ".local",
        ".local/share",
        ".local/opt",
        ".local/lib",
        ".local/bin",
        ".local/state",
        ".ssh",
        ".gnupg",
        ".mozilla",
        "Applications",
        "Documents",
        "Downloads",
        "Desktop",
        "Pictures",
        "Music",
        "Videos",
        "Public",
        "Templates",
        "bin",
        "opt",
        "snap",
        ".var",
        ".var/app",
    ];
    if md.is_dir() && SHARED.contains(&parts.join("/").as_str()) {
        return Err(format!("{} is a folder that holds other things", path.display()));
    }
    Ok(())
}

/// Whether a manifest's `version_file` is the app's own note and may go to the Trash with it: removable like the
/// install itself (inside the home folder, not a link, not a folder that holds other things), a regular file, and
/// next to the install (or inside it) with a name that begins like it (`T3.AppImage` and `T3.version`). A manifest
/// that names `~/Documents/taxes.pdf` there loses nothing.
pub fn own_version_file(file: &Path, install: &Path, home: &Path) -> bool {
    if removable_install(file, home).is_err() || !std::fs::symlink_metadata(file).is_ok_and(|m| m.is_file()) {
        return false;
    }
    if file.starts_with(install) {
        return true;
    }
    let stem = |p: &Path| {
        p.file_name()
            .and_then(|n| n.to_str())
            .map(|n| n.split('.').next().unwrap_or(n).to_string())
            .filter(|s| !s.is_empty())
    };
    file.parent() == install.parent() && stem(file).is_some() && stem(file) == stem(install)
}

/// What an app's own files are, for AppImages and penjing's apps (everything goes to the Trash).
fn own_files(app: &App) -> Vec<Item> {
    let mut items = vec![];
    let Some(path) = &app.path else { return items };
    items.push(Item {
        name: format!("{}: {}", app.name, short(path)),
        role: "app",
        bytes: Some(installed::tree_bytes(path)),
        path: Some(path.clone()),
    });
    if let Some(m) = &app.managed
        && let Some(o) = crate::apps::own().into_iter().find(|o| &o.id == m)
    {
        for b in &o.backups {
            items.push(item_file(b.clone(), "An older copy"));
        }
        if let Some(v) = o.version_file.filter(|v| own_version_file(v, path, &home())) {
            items.push(item_file(v, "Its version note"));
        }
        if let Some(l) = o.link.filter(|l| {
            std::fs::symlink_metadata(l).is_ok_and(|m| m.file_type().is_symlink())
                && std::fs::read_link(l).is_ok_and(|t| t.starts_with(path))
        }) {
            items.push(item_file(l, "Its command"));
        }
    } else {
        for l in links_to(path) {
            items.push(item_file(l, "Its command"));
        }
    }
    for f in &app.launcher_files {
        items.push(item_file(f.clone(), "Its menu entry"));
        if let Some(icon) =
            std::fs::read_to_string(f).ok().and_then(|t| installed::parse_entry(f, &t, &[])).and_then(|e| e.icon)
        {
            for i in user_icons(&icon) {
                items.push(item_file(i, "Its icon"));
            }
        }
    }
    items
}

/// The manifest that keeps a package or Flatpak updated: it goes too, or the next update would install it again.
fn manifest_item(app: &App) -> Option<Item> {
    let id = app.managed.as_ref()?;
    let o = crate::apps::own().into_iter().find(|o| &o.id == id)?;
    o.manifest.map(|m| item_file(m, "Penjing's note to keep it updated"))
}

/// Why a system package is not removed when PackageKit is missing: there is no other path that asks for the
/// password in the system's own dialog, and the root helper has no job that removes packages.
fn no_packagekit(m: Manager) -> String {
    let pkg = match m {
        Manager::Apt | Manager::Pacman => "packagekit",
        Manager::Rpm => "PackageKit",
    };
    format!(
        "PackageKit is not installed, and Penjing removes system packages only through it (your system asks for your password in its own dialog). Install the package {pkg} to remove apps here."
    )
}

pub fn plan(id: &str) -> Result<Plan, String> {
    let (app, all) = find(id)?;
    let mut plan = Plan {
        how: "trash",
        items: vec![],
        refused: None,
        leftovers: leftovers(&app, &all, &home()),
        packages: vec![],
        app: app.clone(),
    };
    match app.source {
        "system" => {
            plan.how = "packagekit";
            let m = installed::manager().ok_or("this computer has no package manager Penjing knows")?;
            // pkcon, or PackageKit 1.4's pkgcli where a distribution ships only that (Arch).
            if !crate::plugin::on_path("pkcon|pkgcli") {
                plan.refused = Some(no_packagekit(m));
            }
            let sim = simulate(m, &app.package);
            match judge(&app.package, &sim) {
                Err(why) => plan.refused = plan.refused.take().or(Some(why)),
                Ok(()) => {
                    plan.items.push(Item { name: app.package.clone(), role: "app", path: None, bytes: app.bytes });
                    plan.items.extend(sim.unused.iter().map(|n| Item {
                        name: n.clone(),
                        role: "unused",
                        path: None,
                        bytes: None,
                    }));
                    plan.packages = std::iter::once(app.package.clone()).chain(sim.unused).collect();
                }
            }
        }
        "flatpak" => {
            plan.how = "flatpak";
            plan.items.push(Item {
                name: format!("{} ({})", app.package, app.installation.as_deref().unwrap_or("system")),
                role: "app",
                path: None,
                bytes: app.bytes,
            });
        }
        "snap" => {
            plan.how = "snap";
            plan.items.push(Item { name: app.package.clone(), role: "app", path: None, bytes: app.bytes });
            if !crate::plugin::on_path("snap") {
                plan.refused = Some("snap is not installed".into());
            }
        }
        _ => match app.path.as_deref().map_or(Ok(()), |p| removable_install(p, &home())) {
            Ok(()) => plan.items.extend(own_files(&app)),
            Err(why) => plan.refused = Some(why),
        },
    }
    if let Some(m) = manifest_item(&app) {
        plan.items.push(m);
    }
    Ok(plan)
}

impl Plan {
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.app.id, "name": self.app.name, "source": self.app.source, "package": self.app.package,
            "icon": self.app.icon, "how": self.how, "refused": self.refused,
            "password": matches!(self.how, "packagekit" | "snap") || (self.how == "flatpak" && self.app.installation.as_deref() != Some("user")),
            "removes": self.items.iter().map(|i| json!({"name": i.name, "role": i.role, "path": i.path, "bytes": i.bytes})).collect::<Vec<_>>(),
            "leftovers": self.leftovers.iter().map(|(l, b)| json!({
                "id": l.rel, "path": home().join(&l.rel), "label": l.label, "bytes": b, "default": l.ticked(), "why": l.why,
            })).collect::<Vec<_>>(),
        })
    }
}

// ------------------------------------------------------------------------------------------------------------
// Doing it
// ------------------------------------------------------------------------------------------------------------

fn helper(name: &str) -> Result<PathBuf, String> {
    crate::paths::under(name)
        .into_iter()
        .next()
        .ok_or_else(|| format!("penjing's helper {name} is missing from its share folder"))
}

fn package_installed(m: Manager, pkg: &str) -> bool {
    let ok = |prog: &str, args: &[&str]| {
        Command::new(prog)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    };
    match m {
        Manager::Rpm => ok("rpm", &["-q", "--", pkg]),
        Manager::Apt => Command::new("dpkg-query")
            .args(["-W", "-f", "${Status}", "--", pkg])
            .output()
            .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains("install ok installed")),
        Manager::Pacman => ok("pacman", &["-Q", "--", pkg]),
    }
}

fn gone(p: &Path) -> bool {
    std::fs::symlink_metadata(p).is_err()
}

/// `gio trash`: restorable from the Trash. Err: why not.
fn trash(p: &Path) -> Result<(), String> {
    if std::fs::symlink_metadata(p).is_err() {
        return Ok(()); // already gone
    }
    let o = Command::new("gio")
        .args(["trash", "--"])
        .arg(p)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("gio is missing, so nothing can go to the Trash: {e}"))?;
    if !o.status.success() || !gone(p) {
        return Err(format!("{}: {}", p.display(), String::from_utf8_lossy(&o.stderr).trim()));
    }
    Ok(())
}

/// Ok when the tool's own list of what is installed was read and the app is not in it. A tool that cannot answer
/// (snapd is down) is no proof: the app's files would go to the Trash while it is still there (review 24.12.2026).
fn not_listed(app: &App, tool: &str, args: &[&str]) -> Result<(), String> {
    let o = Command::new(tool).args(args).env("LC_ALL", "C.UTF-8").stdin(Stdio::null()).output();
    let said = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    let list = match &o {
        Ok(o) if o.status.success() => said(&o.stdout),
        Ok(o) => {
            return Err(format!(
                "{tool} cannot say whether {} is gone, so its files stay where they are: {}",
                app.package,
                said(&o.stderr).trim()
            ));
        }
        Err(e) => return Err(format!("{tool}: {e}")),
    };
    if list.lines().any(|l| l.split_whitespace().next() == Some(app.package.as_str())) {
        return Err(format!("{} is still installed; see the log above.", app.package));
    }
    Ok(())
}

/// Removes the app itself. Ok(()) only when it is checked to be gone.
fn remove_app(plan: &Plan) -> Result<(), String> {
    let app = &plan.app;
    match plan.how {
        "packagekit" => {
            let m = installed::manager().ok_or("no package manager")?;
            let script = helper("plugins/system/pkcon_remove.py")?;
            let allow = plan.packages.join(",");
            eprintln!("-> Removing {} through PackageKit. Your system asks for your password.", app.package);
            let st = Command::new("python3")
                .arg("-I")
                .arg(&script)
                .args(["--allow", &allow, "--"])
                .args(&plan.packages)
                .stdin(Stdio::null())
                .status()
                .map_err(|e| e.to_string())?;
            if package_installed(m, &app.package) {
                return Err(format!(
                    "{} is still installed{}.",
                    app.package,
                    if st.success() { " although PackageKit said it was done" } else { "; see the log above" }
                ));
            }
            Ok(())
        }
        "flatpak" => {
            let scope = if app.installation.as_deref() == Some("user") { "--user" } else { "--system" };
            eprintln!("-> Removing {} with Flatpak.", app.package);
            // No --noninteractive: it forbids the password dialog, which a system-wide app may need.
            let _ = Command::new("flatpak")
                .args(["uninstall", "-y", scope, "--", &app.package])
                .stdin(Stdio::null())
                .status();
            // The list, not `info`: that fails alike for an app that is gone and for a Flatpak that does not work.
            not_listed(app, "flatpak", &["list", scope, "--app", "--columns=application"])
        }
        "snap" => {
            let tty = helper("plugins/with_tty.py")?;
            eprintln!("-> Removing {} with Snap. Your system asks for your password.", app.package);
            let _ = Command::new("python3")
                .arg("-I")
                .arg(&tty)
                .args(["snap", "remove", "--", &app.package])
                .stdin(Stdio::null())
                .status();
            not_listed(app, "snap", &["list"])
        }
        _ => {
            let mut failed = vec![];
            for i in &plan.items {
                let Some(p) = &i.path else { continue };
                eprintln!("-> To the Trash: {}", short(p));
                if let Err(e) = trash(p) {
                    failed.push(e);
                }
            }
            if failed.is_empty() { Ok(()) } else { Err(failed.join("; ")) }
        }
    }
}

fn human(b: u64) -> String {
    crate::care::human(b)
}

fn describe(plan: &Plan) {
    println!("{} ({})", plan.app.name, plan.app.id);
    if let Some(r) = &plan.refused {
        println!("\nPenjing will not remove it: {r}");
        return;
    }
    println!("\nWhat goes:");
    for i in &plan.items {
        let note = match i.role {
            "unused" => "  (a dependency nothing else uses)",
            _ => "",
        };
        println!("  {}{}{}", i.name, i.bytes.map_or(String::new(), |b| format!("  {}", human(b))), note);
    }
    match plan.how {
        "trash" => println!("\nThe files go to the Trash: you can restore them."),
        "packagekit" | "snap" => println!("\nThe app is removed with your system's password dialog."),
        _ => {}
    }
    if plan.leftovers.is_empty() {
        println!("\nIt leaves no files behind in your home folder that Penjing can name for certain.");
    } else {
        println!("\nFiles it leaves behind (they go to the Trash: you can restore them):");
        for (l, b) in &plan.leftovers {
            println!("  [{}] ~/{}  {}  {}: {}", if l.ticked() { "x" } else { " " }, l.rel, human(*b), l.label, l.why);
        }
        println!(
            "Ticked ones go with the app: settings and caches. The app's data (profiles, messages, a library) is not ticked: name it to remove it too. Choose with --leftovers PATH,PATH (the paths after ~/, as in .config/NAME), or none with --keep-leftovers."
        );
    }
}

/// `penjing uninstall ID [--dry-run] [--json] [-y] [--keep-leftovers | --leftovers a,b]`
pub fn run(
    id: &str,
    dry_run: bool,
    as_json: bool,
    yes: bool,
    keep: bool,
    chosen: Option<&str>,
) -> Result<bool, String> {
    let plan = plan(id)?;
    if dry_run {
        if as_json {
            println!("{}", plan.to_json());
        } else {
            describe(&plan);
        }
        return Ok(plan.refused.is_none());
    }
    if let Some(r) = &plan.refused {
        eprintln!("penjing: {} is not removed: {r}", plan.app.name);
        return Ok(false);
    }
    // Which leftovers: the ticked ones, none, or exactly the ones named (which must be in the list).
    let pick: Vec<&(Leftover, u64)> = match (keep, chosen) {
        (true, Some(_)) => return Err("--keep-leftovers and --leftovers cannot go together".into()),
        (true, None) => vec![],
        (false, Some(list)) => {
            let ids: Vec<&str> = list.split(',').map(str::trim).filter(|s| !s.is_empty()).collect();
            let mut v = vec![];
            for i in ids {
                v.push(plan.leftovers.iter().find(|(l, _)| l.rel == i).ok_or_else(|| {
                    format!(
                        "{i:?} is not one of the files this app leaves behind (see: penjing uninstall {id} --dry-run)"
                    )
                })?);
            }
            v
        }
        (false, None) => plan.leftovers.iter().filter(|(l, _)| l.ticked()).collect(),
    };
    // No terminal and no -y is a refusal, never a yes (an agent or a script must say -y on purpose).
    if !yes {
        if std::io::stdin().is_terminal() {
            describe(&plan);
        }
        let q = format!("\nRemove {} and move {} leftover folder(s) to the Trash?", plan.app.name, pick.len());
        if !crate::care::confirm(&q, false, false).map_err(|e| format!("nothing removed: {e}"))? {
            println!("-> Nothing removed.");
            return Ok(true);
        }
    }
    eprintln!("== Removing {}", plan.app.name);
    if let Err(e) = remove_app(&plan) {
        crate::history::note(format!("uninstall {}: not removed: {e}", plan.app.id));
        eprintln!("!! {} is not removed: {e}", plan.app.name);
        return Ok(false);
    }
    crate::history::note(format!(
        "uninstall {}: removed {} ({})",
        plan.app.id,
        plan.app.name,
        plan.items.iter().filter(|i| i.role != "file").map(|i| i.name.as_str()).collect::<Vec<_>>().join(", ")
    ));
    let mut ok = true;
    // A package or Flatpak that a manifest kept updated: the note goes now that the app is gone.
    if plan.how != "trash"
        && let Some(i) = plan.items.iter().find(|i| i.role == "file")
        && let Some(p) = &i.path
    {
        match trash(p) {
            Ok(()) => eprintln!("-> To the Trash: {}", short(p)),
            Err(e) => {
                ok = false;
                eprintln!("!! {e}");
            }
        }
    }
    let mut moved = 0;
    for (l, _) in pick {
        let p = home().join(&l.rel);
        match trash(&p) {
            Ok(()) => {
                moved += 1;
                eprintln!("-> To the Trash: ~/{}", l.rel);
                crate::history::note(format!("uninstall {}: ~/{} to the Trash", plan.app.id, l.rel));
            }
            Err(e) => {
                ok = false;
                eprintln!("!! {e}");
            }
        }
    }
    println!(
        "{} is removed{}.",
        plan.app.name,
        if moved > 0 {
            format!(
                ", and {moved} folder{} moved to the Trash (restore them from the Trash if you need them)",
                if moved == 1 { "" } else { "s" }
            )
        } else {
            String::new()
        }
    );
    Ok(ok)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only a list that was read says an app is gone.
    #[test]
    fn a_tool_that_cannot_answer_is_no_proof_of_removal() {
        use std::os::unix::fs::PermissionsExt;
        let f = std::env::temp_dir().join(format!("penjing-listed-{}", std::process::id()));
        let says = |body: &str| {
            std::fs::write(&f, format!("#!/bin/sh\n{body}\n")).unwrap();
            std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
            not_listed(&app("snap", "maps", &[]), f.to_str().unwrap(), &["list"])
        };
        assert!(says("echo 'Name  Version'; echo 'maps-extra  1'").is_ok());
        assert!(says("echo 'No snaps are installed yet.' >&2").is_ok());
        assert!(says("echo 'Name  Version'; echo 'maps  1'").unwrap_err().contains("still installed"));
        let e = says("echo 'error: cannot communicate with server' >&2; exit 1").unwrap_err();
        assert!(e.contains("stay where they are") && e.contains("cannot communicate"), "{e}");
        let _ = std::fs::remove_file(&f);
    }

    fn app(source: &'static str, package: &str, desktop: &[&str]) -> App {
        App {
            id: format!("{source}:{package}"),
            name: package.into(),
            source,
            package: package.into(),
            desktop_ids: desktop.iter().map(std::string::ToString::to_string).collect(),
            ..App::default()
        }
    }

    #[test]
    fn dnf5_and_dnf4_plans() {
        let t = "Package Arch Version Repository Size\nRemoving:\n gnome-software x86_64 0:51.1-1.fc45 updates 12.9 MiB\nRemoving unused dependencies:\n epiphany-runtime x86_64 1:51.2-1.fc45 updates 6.8 MiB\n gnome-app-list noarch 0:2026.08-2.fc45 fedora 99.6 KiB\n\nTransaction Summary:\n Removing: 3 packages\n";
        let s = parse_dnf(t);
        assert_eq!(
            (s.removes.as_slice(), s.dependents.len(), s.unused.as_slice()),
            (
                &["gnome-software".to_string()][..],
                0,
                &["epiphany-runtime".to_string(), "gnome-app-list".to_string()][..]
            )
        );
        assert!(s.error.is_none());
        let t4 = "Dependencies resolved.\n=====\n Package   Arch  Version  Repository  Size\n=====\nRemoving:\n gedit     x86_64 1.0 @fedora 1 M\nRemoving dependent packages:\n gedit-plugins x86_64 1.0 @fedora 1 M\nRemoving unused dependencies:\n libgedit x86_64 1 @fedora 1 M\n\nTransaction Summary\n";
        let s = parse_dnf(t4);
        assert_eq!(
            (s.removes.len(), s.dependents.as_slice(), s.unused.len()),
            (1, &["gedit-plugins".to_string()][..], 1)
        );
        let bad = parse_dnf(
            "Failed to resolve the transaction:\nProblem 1: The operation would result in broken dependencies for the following protected packages: dnf5\n",
        );
        assert!(bad.error.unwrap().contains("Failed to resolve"));
        assert!(parse_dnf("package nothing is not installed\n").error.is_some());
    }

    #[test]
    fn apt_rpm_pacman_plans() {
        let (n, e) = parse_apt("Reading package lists...\nRemv hello [2.10-3]\nRemv libhello:amd64 [1.0]\n");
        assert_eq!(n, ["hello", "libhello"]);
        assert!(e.is_none());
        assert_eq!(parse_apt("E: Unable to locate package nope\n").1.as_deref(), Some("Unable to locate package nope"));
        let (n, e) = parse_pacman("hello\nlibhello\n");
        assert_eq!(n, ["hello", "libhello"]);
        assert!(e.is_none());
        assert!(parse_pacman("error: failed to prepare transaction (could not satisfy dependencies)\n").1.is_some());
    }

    #[test]
    fn rpm_test_plans_without_root() {
        // `rpm -e --test` run as an ordinary user on openSUSE: nothing against it.
        let ok = parse_rpm_test("btop", "");
        assert_eq!(
            (ok.removes.as_slice(), ok.dependents.len(), ok.error.is_none()),
            (&["btop".to_string()][..], 0, true)
        );
        assert!(judge("btop", &ok).is_ok());
        // Something installed needs it: named once, by name, without version and architecture.
        let t = "error: Failed dependencies:\n\tlibjq.so.1()(64bit) is needed by (installed) jq-1.8.2-3.1.x86_64\n\tlibjq1 = 1.8.2 is needed by (installed) jq-1.8.2-3.1.x86_64\n\tlibjq1 is needed by (installed) python313-jq-1.0.0-1.2.noarch\n";
        let s = parse_rpm_test("libjq1", t);
        assert_eq!(s.dependents, ["jq", "python313-jq"]);
        assert!(judge("libjq1", &s).unwrap_err().contains("needs it"));
        // Not installed, or rpm's own complaint.
        assert!(parse_rpm_test("nope", "error: package nope is not installed\n").error.is_some());
        assert!(
            parse_rpm_test("x", "error: cannot open Packages database in /var/lib/rpm\n")
                .error
                .unwrap()
                .contains("cannot open")
        );
        assert_eq!(rpm_name("kernel-default-6.12.0-1.1.x86_64"), "kernel-default");
        assert_eq!(rpm_name("jq-1.8.2-3.1.x86_64"), "jq");
    }

    #[test]
    fn two_runs_make_dependents_and_unused() {
        let s = from_two(
            "hello",
            vec!["hello".into(), "hello-plugin".into()],
            vec!["hello".into(), "hello-plugin".into(), "libhello".into()],
            &[],
            None,
        );
        assert_eq!(s.dependents, ["hello-plugin"]);
        assert_eq!(s.unused, ["libhello"]);
        assert!(from_two("x", vec![], vec![], &[], Some("Unable to locate".into())).error.is_some());
        let half = from_two("x", vec!["x".into()], vec![], &[], Some("Could not read the status file".into()));
        assert!(half.removes.is_empty() && half.error.is_some(), "half a plan is no plan");
    }

    #[test]
    fn apts_orphans_of_today_are_not_the_apps_unused_dependencies() {
        // The reviewer's case (Ubuntu 24.04): jq is marked auto, so `apt-get -s autoremove` lists jq, libjq1 and
        // libonig5 already; `apt-get -s remove --auto-remove curl` lists them again, with libcurl4t64, which only
        // removing curl orphans.
        let apt = |t: &str| parse_apt(t).0;
        let plain = apt("Remv curl [8.5.0]\n");
        let auto = apt(
            "Remv curl [8.5.0]\nRemv jq [1.7.1]\nRemv libcurl4t64:amd64 [8.5.0]\nRemv libjq1 [1.7.1]\nRemv libonig5 [6.9.9]\n",
        );
        let before = apt("Remv jq [1.7.1]\nRemv libjq1 [1.7.1]\nRemv libonig5 [6.9.9]\n");
        let s = from_two("curl", plain.clone(), auto.clone(), &before, None);
        assert_eq!(s.unused, ["libcurl4t64"]);
        assert!(s.dependents.is_empty());
        assert!(judge("curl", &s).is_ok());
        // Old kernels among the orphans of today no longer make every removal refused.
        let before_k = apt("Remv linux-image-6.8.0-50-generic [6.8.0]\nRemv linux-modules-6.8.0-50-generic [6.8.0]\n");
        let auto_k = apt(
            "Remv curl [8.5.0]\nRemv linux-image-6.8.0-50-generic [6.8.0]\nRemv linux-modules-6.8.0-50-generic [6.8.0]\n",
        );
        let s = from_two("curl", plain, auto_k, &before_k, None);
        assert!(s.unused.is_empty() && judge("curl", &s).is_ok(), "{s:?}");
        // Without the orphans of today (the old behaviour) the plan took them all.
        assert_eq!(from_two("curl", vec!["curl".into()], auto, &[], None).unused.len(), 4);
    }

    #[test]
    fn a_plan_with_more_than_the_app_is_refused() {
        // The app and its unused dependencies: fine.
        let ok = Sim { removes: vec!["cowsay".into()], unused: vec!["perl-Cow".into()], ..Sim::default() };
        assert!(judge("cowsay", &ok).is_ok());
        // Something else installed needs it: refused, and it names that.
        let dep = Sim {
            removes: vec!["libfoo".into()],
            dependents: vec!["gimp".into(), "inkscape".into(), "krita".into()],
            ..Sim::default()
        };
        let why = judge("libfoo", &dep).unwrap_err();
        assert!(why.contains("gimp, inkscape and 1 more") && why.contains("needs it"), "{why}");
        // The system's own: refused, even as an unused dependency.
        for p in [
            "systemd-libs",
            "kernel-core",
            "PackageKit-glib",
            "gnome-shell",
            "dnf5",
            "linux-image-6.8.0",
            "glibc",
            "NetworkManager-wifi",
            // The other distributions' spellings: Debian and Ubuntu, Arch, openSUSE.
            "network-manager",
            "network-manager-gnome",
            "xorg-server",
            "xorg-server-xwayland",
            "gdm3",
            "polkitd",
            "libsystemd0",
            "libapt-pkg6.0t64",
            "libpam0g",
            "libpam-modules",
            "libc-bin",
            "wpasupplicant",
            "snapd",
            "mkinitcpio",
            "base-files",
            "ubuntu-standard",
            "grub-efi-amd64",
            "intel-ucode",
            "kde-plasma-desktop",
            "penjing",
        ] {
            let s = Sim { removes: vec!["app".into()], unused: vec![p.into()], ..Sim::default() };
            let why = judge("app", &s).unwrap_err();
            assert!(why.contains(p), "{why}");
        }
        // The manager's own refusal is passed on.
        assert!(
            judge("x", &Sim { error: Some("protected packages: dnf5".into()), ..Sim::default() })
                .unwrap_err()
                .contains("would not remove")
        );
        // Names that only start alike are not protected.
        for p in [
            "kernelshark",
            "systemdgui",
            "polkit-gnome-agent-x",
            "dnfdragora",
            "bashtop",
            "rpm-plugin-dbus-announce",
            "libpamac",
            "baseball",
            "initial-setup",
            "network-managerx",
            "penjingx",
            "xorg-xclock-extra-app",
        ] {
            assert_eq!(protected(p), p == "polkit-gnome-agent-x", "{p}");
        }
    }

    #[test]
    fn data_is_offered_but_not_ticked() {
        let l = |label, certain| Leftover { rel: String::new(), label, certain, why: "" };
        assert!(l("Settings", true).ticked() && l("Cache", true).ticked() && l("State", true).ticked());
        assert!(!l("Data", true).ticked() && !l("Flatpak data", true).ticked() && !l("Snap data", true).ticked());
        assert!(!l("Cache", false).ticked());
    }

    #[test]
    fn leftovers_are_found_by_exact_names_only() {
        let home = std::env::temp_dir().join(format!("penjing-leftovers-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        for d in [
            ".config/cowsay",
            ".cache/cowsay",
            ".config/cowsay-extra",
            ".local/share/Cowsay",
            ".config/cow",
            ".mozilla/firefox",
            ".config/google-chrome",
            ".var/app/org.x.Tool",
            ".config/Tool",
            ".config/tool",
        ] {
            std::fs::create_dir_all(home.join(d)).unwrap();
        }
        std::fs::write(home.join(".config/cowsay/rc"), "12345").unwrap();
        let rels = |a: &App, others: &[App]| {
            leftovers(a, others, &home).into_iter().map(|(l, b)| (l.rel, l.certain, b)).collect::<Vec<_>>()
        };
        // Exact names: cowsay yes; cowsay-extra, Cowsay (other case) and cow no.
        let cow = app("system", "cowsay", &["cowsay"]);
        let got = rels(&cow, &[]);
        assert_eq!(got.iter().map(|g| g.0.as_str()).collect::<Vec<_>>(), [".config/cowsay", ".cache/cowsay"]);
        assert!(got.iter().all(|g| g.1), "a name equal to the package is certain");
        assert_eq!(got[0].2, 5);
        // The curated exceptions.
        let ff = app("system", "firefox", &["firefox"]);
        assert_eq!(rels(&ff, &[]).iter().map(|g| g.0.as_str()).collect::<Vec<_>>(), [".mozilla/firefox"]);
        let chrome = app("system", "google-chrome-stable", &["google-chrome"]);
        assert_eq!(rels(&chrome, &[]).iter().map(|g| g.0.as_str()).collect::<Vec<_>>(), [".config/google-chrome"]);
        // A Flatpak: its own folder is certain; the last part of its ID is only a guess, so it is not ticked.
        let fp = app("flatpak", "org.x.Tool", &["org.x.Tool"]);
        let got = rels(&fp, &[]);
        assert!(got.contains(&(".var/app/org.x.Tool".into(), true, 0)), "{got:?}");
        assert!(got.iter().any(|g| g.0 == ".config/Tool" && !g.1), "{got:?}");
        assert!(!got.iter().any(|g| g.0 == ".config/tool"), "no case games");
        // Shared: another installed app that is named the same takes the folder out of the offer.
        let other = app("system", "Tool", &[]);
        let got = rels(&fp, &[other]);
        assert!(!got.iter().any(|g| g.0 == ".config/Tool"), "{got:?}");
        assert!(got.iter().any(|g| g.0 == ".var/app/org.x.Tool"));
        // Two packages that share a curated folder (Chrome and its stable build): neither is offered it.
        let both = app("system", "google-chrome", &["google-chrome"]);
        assert!(rels(&chrome, &[both]).is_empty());
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_big_settings_folder_is_data_and_not_ticked() {
        let home = std::env::temp_dir().join(format!("penjing-settings-cap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        for d in [".config/small-app", ".config/big-app", ".cache/big-app", ".local/state/big-app"] {
            std::fs::create_dir_all(home.join(d)).unwrap();
        }
        std::fs::write(home.join(".config/small-app/rc"), vec![0u8; 4096]).unwrap();
        let big = vec![0u8; (SETTINGS_CAP + 1) as usize];
        for f in [".config/big-app/profile.db", ".cache/big-app/c", ".local/state/big-app/s"] {
            std::fs::write(home.join(f), &big).unwrap();
        }
        let got = |name: &str| {
            leftovers(&app("system", name, &[]), &[], &home)
                .into_iter()
                .map(|(l, _)| (l.rel.clone(), l.label, l.ticked()))
                .collect::<Vec<_>>()
        };
        assert_eq!(got("small-app"), [(".config/small-app".to_string(), "Settings", true)]);
        // The big settings folder is offered, as Data, unticked; a big cache and state stay ticked.
        let g = got("big-app");
        assert!(g.contains(&(".config/big-app".to_string(), "Data", false)), "{g:?}");
        assert!(
            g.contains(&(".cache/big-app".to_string(), "Cache", true))
                && g.contains(&(".local/state/big-app".to_string(), "State", true)),
            "{g:?}"
        );
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_link_is_never_followed_and_shared_folders_are_never_named() {
        let home = std::env::temp_dir().join(format!("penjing-leftover-links-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(home.join(".config")).unwrap();
        std::fs::create_dir_all(home.join("precious")).unwrap();
        std::os::unix::fs::symlink(home.join("precious"), home.join(".config/linky")).unwrap();
        let linky = app("system", "linky", &[]);
        assert!(leftovers(&linky, &[], &home).is_empty(), "a symlink is not offered");
        // A package named like a folder the desktop shares gets nothing named for it.
        for shared in ["fonts", "icons", "autostart", "systemd"] {
            assert!(named(&app("system", shared, &[])).is_empty(), "{shared}");
        }
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn an_install_path_that_holds_other_things_is_refused() {
        let home = std::env::temp_dir().join(format!("penjing-install-path-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        for d in ["Documents", "Applications", ".local/share/app", ".local/opt/app", "elsewhere"] {
            std::fs::create_dir_all(home.join(d)).unwrap();
        }
        std::fs::write(home.join("Applications/T3.AppImage"), "x").unwrap();
        assert!(removable_install(&home.join("Applications/T3.AppImage"), &home).is_ok());
        assert!(removable_install(&home.join(".local/share/app"), &home).is_ok());
        assert!(removable_install(&home.join(".local/opt/app"), &home).is_ok());
        for bad in [
            home.clone(),
            home.join("Documents"),
            home.join("Applications"),
            home.join(".local/share"),
            home.join(".local/opt"),
            home.join("Documents/../Documents"),
            PathBuf::from("/usr/bin/ls"),
        ] {
            assert!(removable_install(&bad, &home).is_err(), "{}", bad.display());
        }
        std::os::unix::fs::symlink(home.join("Documents"), home.join("link")).unwrap();
        assert!(removable_install(&home.join("link"), &home).is_err());
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_version_note_must_belong_to_the_app() {
        let home = std::env::temp_dir().join(format!("penjing-version-file-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        for d in ["Applications", "Documents", ".local/share/tool"] {
            std::fs::create_dir_all(home.join(d)).unwrap();
        }
        for f in [
            "Applications/T3.AppImage",
            "Applications/T3.version",
            "Applications/Other.version",
            "Documents/taxes.pdf",
            ".local/share/tool.version",
            ".local/share/tool/VERSION",
        ] {
            std::fs::write(home.join(f), "x").unwrap();
        }
        let app = home.join("Applications/T3.AppImage");
        assert!(own_version_file(&home.join("Applications/T3.version"), &app, &home));
        // Not named for the app, not next to it, or somebody's document: kept.
        assert!(!own_version_file(&home.join("Applications/Other.version"), &app, &home));
        assert!(!own_version_file(&home.join("Documents/taxes.pdf"), &app, &home));
        assert!(!own_version_file(&home.join("Applications"), &app, &home), "a folder is not a note");
        assert!(!own_version_file(&PathBuf::from("/etc/hostname"), &app, &home));
        // A folder install: the note beside it (same name) or inside it.
        let dir = home.join(".local/share/tool");
        assert!(own_version_file(&home.join(".local/share/tool.version"), &dir, &home));
        assert!(own_version_file(&home.join(".local/share/tool/VERSION"), &dir, &home));
        std::os::unix::fs::symlink(home.join("Documents/taxes.pdf"), home.join("Applications/T3.link.version"))
            .unwrap();
        assert!(!own_version_file(&home.join("Applications/T3.link.version"), &app, &home), "a link is never followed");
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_short_name_is_not_ticked() {
        let a = named(&app("system", "gh", &[]));
        assert!(!a.is_empty() && a.iter().all(|l| !l.certain));
    }
}
