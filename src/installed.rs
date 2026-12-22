//! `penjing apps`: the apps a person thinks of as apps, meaning those with a visible launcher (a desktop entry
//! that is not `NoDisplay`), from system packages, Flatpak (user and system), Snap, AppImages and the apps
//! penjing installs itself. Each with its own icon (icons.rs) and, where it is cheap to know, its size.
//! Reading only: nothing here changes the system.

use crate::icons::{PathCache, Roots};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Manager {
    Rpm,
    Apt,
    Pacman,
}

/// The system's package format here, from the tools present.
pub fn manager() -> Option<Manager> {
    use crate::plugin::on_path;
    if on_path("dpkg") && on_path("apt-get") {
        Some(Manager::Apt)
    } else if on_path("pacman") {
        Some(Manager::Pacman)
    } else if on_path("rpm") {
        Some(Manager::Rpm)
    } else {
        None
    }
}

/// One app in the list.
#[derive(Clone, Debug, Default)]
pub struct App {
    /// `system:firefox`, `flatpak:org.gnome.Calculator`, `flatpak-user:ID`, `snap:name`, `appimage:File.AppImage`,
    /// `penjing:manifest-id`. The word before the colon is the source.
    pub id: String,
    pub name: String,
    /// system, flatpak, snap, appimage, penjing
    pub source: &'static str,
    /// The package, Flatpak ID, snap name, file name or manifest id.
    pub package: String,
    pub icon: Option<PathBuf>,
    pub bytes: Option<u64>,
    /// The launchers' file names without `.desktop`.
    pub desktop_ids: Vec<String>,
    pub launcher_files: Vec<PathBuf>,
    /// Flatpak: "user" or "system".
    pub installation: Option<String>,
    /// The app's own file or folder (an AppImage, a penjing install).
    pub path: Option<PathBuf>,
    /// A penjing manifest keeps it updated (or installed it).
    pub managed: Option<String>,
    /// When it was installed or last updated (Unix seconds), where the source keeps it.
    pub installed: Option<u64>,
    /// GNOME's record of its use: when its window was last seen (Unix seconds), and its usage score (grows while
    /// the app is in use; only comparable between apps). None elsewhere, or never used.
    pub used: Option<u64>,
    pub usage: Option<f64>,
    /// The version `penjing go-back` would put back.
    pub back: Option<String>,
}

impl App {
    pub fn to_json(&self) -> Value {
        let mut v = json!({
            "id": self.id, "name": self.name, "source": self.source, "package": self.package,
            "icon": self.icon, "bytes": self.bytes,
        });
        if let Some(i) = &self.installation {
            v["installation"] = json!(i);
        }
        if let Some(m) = &self.managed {
            v["penjing"] = json!(m);
        }
        for (k, x) in [("installed", self.installed), ("used", self.used)] {
            if let Some(x) = x {
                v[k] = json!(x);
            }
        }
        if let Some(b) = &self.back {
            v["back"] = json!(b);
        }
        if let Some(u) = self.usage {
            v["usage"] = json!(u);
        }
        v
    }
}

// ------------------------------------------------------------------------------------------------------------
// Desktop entries
// ------------------------------------------------------------------------------------------------------------

#[derive(Debug, Default, Clone)]
pub struct Entry {
    pub file: PathBuf,
    /// The file name without `.desktop`.
    pub id: String,
    pub name: String,
    pub icon: Option<String>,
    pub exec: String,
    pub visible: bool,
}

/// The languages to look for in `Name[xx]`, best first: "fa_IR.UTF-8" gives fa_IR and fa.
pub fn languages() -> Vec<String> {
    let mut v = vec![];
    for var in ["LANGUAGE", "LC_ALL", "LC_MESSAGES", "LANG"] {
        for l in std::env::var(var).unwrap_or_default().split(':') {
            let l = l.split(['.', '@']).next().unwrap_or("");
            if l.is_empty() || l == "C" || l == "POSIX" {
                continue;
            }
            for x in [l, l.split('_').next().unwrap_or(l)] {
                if !v.iter().any(|y: &String| y == x) {
                    v.push(x.to_string());
                }
            }
        }
    }
    v
}

/// The `[Desktop Entry]` group of a desktop file. None when it is not an application.
pub fn parse_entry(file: &Path, text: &str, langs: &[String]) -> Option<Entry> {
    let mut in_group = false;
    let mut kv: BTreeMap<&str, &str> = BTreeMap::new();
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_group = line == "[Desktop Entry]";
        } else if in_group && let Some((k, v)) = line.split_once('=') {
            kv.entry(k.trim()).or_insert(v.trim());
        }
    }
    if kv.get("Type").is_some_and(|t| *t != "Application") {
        return None;
    }
    let flag = |k: &str| kv.get(k).is_some_and(|v| v.eq_ignore_ascii_case("true"));
    let name = langs
        .iter()
        .find_map(|l| kv.get(format!("Name[{l}]").as_str()))
        .or(kv.get("Name"))
        .copied()
        .unwrap_or("")
        .to_string();
    let id = file.file_stem()?.to_str()?.to_string();
    Some(Entry {
        file: file.to_path_buf(),
        name: if name.is_empty() { id.clone() } else { name },
        icon: kv.get("Icon").filter(|i| !i.is_empty()).map(std::string::ToString::to_string),
        exec: kv.get("Exec").copied().unwrap_or("").to_string(),
        visible: !flag("NoDisplay") && !flag("Hidden") && kv.contains_key("Name"),
        id,
    })
}

/// The program an `Exec=` line starts: its first word, quotes read.
pub fn exec_program(exec: &str) -> String {
    // Words, a quoted one kept whole.
    let mut words = vec![];
    let mut rest = exec.trim();
    while !rest.is_empty() {
        let (w, r) = match rest.strip_prefix('"') {
            Some(q) => q.split_once('"').map_or((q, ""), |(w, r)| (w, r)),
            None => rest.split_once(char::is_whitespace).unwrap_or((rest, "")),
        };
        words.push(w.replace("\\\\", "\\"));
        rest = r.trim_start();
    }
    // `env VAR=value ... program` (a launcher that sets a variable first) starts `program`.
    let mut it = words.into_iter().peekable();
    if it.peek().is_some_and(|w| w == "env" || w.ends_with("/env")) {
        it.next();
        while let Some(w) = it.peek() {
            if w == "-u" || w == "--unset" {
                it.next();
                it.next();
            } else if w.contains('=') || w.starts_with('-') {
                it.next();
            } else {
                break;
            }
        }
    }
    it.next().unwrap_or_default()
}

fn read_entries(dir: &Path, langs: &[String]) -> Vec<Entry> {
    let Ok(rd) = std::fs::read_dir(dir) else { return vec![] };
    let mut files: Vec<PathBuf> =
        rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "desktop")).collect();
    files.sort();
    files.iter().filter_map(|f| parse_entry(f, &std::fs::read_to_string(f).ok()?, langs)).collect()
}

// ------------------------------------------------------------------------------------------------------------
// Who owns a file
// ------------------------------------------------------------------------------------------------------------

/// `dpkg -S` lines: "pkg[:arch]: /path" or "pkg1, pkg2: /path". Path to first package.
pub fn parse_dpkg_owners(text: &str) -> BTreeMap<String, String> {
    let mut m = BTreeMap::new();
    for l in text.lines() {
        if let Some((pk, path)) = l.split_once(": /")
            && !pk.starts_with("dpkg-query")
            && !pk.starts_with("diversion")
        {
            let first = pk.split(',').next().unwrap_or("").trim().split(':').next().unwrap_or("").trim();
            if !first.is_empty() {
                m.entry(format!("/{}", path.trim())).or_insert_with(|| first.to_string());
            }
        }
    }
    m
}

/// `pacman -Qo` lines (C locale): "/path is owned by name 1.2-3".
pub fn parse_pacman_owners(text: &str) -> BTreeMap<String, String> {
    let mut m = BTreeMap::new();
    for l in text.lines() {
        if let Some((path, rest)) = l.split_once(" is owned by ")
            && let Some(name) = rest.split_whitespace().next()
        {
            m.insert(path.to_string(), name.to_string());
        }
    }
    m
}

fn out_c(prog: &str, args: &[&str]) -> Option<String> {
    let o = Command::new(prog)
        .args(args)
        .env("LC_ALL", "C")
        .env_remove("LANGUAGE")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    Some(String::from_utf8_lossy(&o.stdout).into_owned())
}

/// When a file or folder last changed, in Unix seconds.
fn mtime(p: &Path) -> Option<u64> {
    std::fs::metadata(p).ok()?.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok().map(|d| d.as_secs())
}

/// A package's install (or last update) time from dpkg's list of its files, which is written then.
fn dpkg_installed(pkg: &str) -> Option<u64> {
    let info = Path::new("/var/lib/dpkg/info");
    mtime(&info.join(format!("{pkg}.list"))).or_else(|| {
        let pre = format!("{pkg}:");
        std::fs::read_dir(info)
            .ok()?
            .flatten()
            .find(|e| e.file_name().to_str().is_some_and(|n| n.starts_with(&pre) && n.ends_with(".list")))
            .and_then(|e| mtime(&e.path()))
    })
}

/// A package, its installed size in bytes, and when it was installed or last updated.
type Owner = (String, Option<u64>, Option<u64>);

/// file -> its package.
fn owners(m: Manager, files: &[PathBuf]) -> BTreeMap<PathBuf, Owner> {
    let mut out = BTreeMap::new();
    match m {
        Manager::Rpm => {
            // One rpm per file, a few at a time: its answer then belongs to that file whatever it prints.
            let results: Vec<_> = std::thread::scope(|s| {
                let handles: Vec<_> = files
                    .chunks(files.len().div_ceil(8).max(1))
                    .map(|chunk| {
                        s.spawn(move || {
                            chunk
                                .iter()
                                .filter_map(|f| {
                                    let t = out_c(
                                        "rpm",
                                        &[
                                            "-qf",
                                            "--qf",
                                            "%{NAME}\\t%{SIZE}\\t%{INSTALLTIME}\\n",
                                            "--",
                                            &f.to_string_lossy(),
                                        ],
                                    )?;
                                    let mut w = t.lines().next()?.split('\t');
                                    let (n, sz, at) = (w.next()?, w.next()?, w.next());
                                    Some((
                                        f.clone(),
                                        (
                                            n.to_string(),
                                            sz.trim().parse::<u64>().ok(),
                                            at.and_then(|a| a.trim().parse::<u64>().ok()),
                                        ),
                                    ))
                                })
                                .collect::<Vec<_>>()
                        })
                    })
                    .collect();
                handles.into_iter().flat_map(|h| h.join().unwrap_or_default()).collect()
            });
            out.extend(results);
        }
        Manager::Apt => {
            let args: Vec<String> = std::iter::once("-S".to_string())
                .chain(std::iter::once("--".into()))
                .chain(files.iter().map(|f| f.to_string_lossy().into_owned()))
                .collect();
            let a: Vec<&str> = args.iter().map(String::as_str).collect();
            let map = parse_dpkg_owners(&out_c("dpkg", &a).unwrap_or_default());
            let mut pkgs: Vec<&String> = map.values().collect();
            pkgs.sort();
            pkgs.dedup();
            let mut sizes: BTreeMap<String, u64> = BTreeMap::new();
            if !pkgs.is_empty() {
                let mut a = vec!["-W", "-f", "${Package}\t${Installed-Size}\n", "--"];
                a.extend(pkgs.iter().map(|p| p.as_str()));
                for l in out_c("dpkg-query", &a).unwrap_or_default().lines() {
                    if let Some((n, kb)) = l.split_once('\t')
                        && let Ok(kb) = kb.trim().parse::<u64>()
                    {
                        sizes.insert(n.to_string(), kb * 1024);
                    }
                }
            }
            for f in files {
                if let Some(p) = map.get(f.to_string_lossy().as_ref()) {
                    out.insert(f.clone(), (p.clone(), sizes.get(p).copied(), dpkg_installed(p)));
                }
            }
        }
        Manager::Pacman => {
            let mut a = vec!["-Qo", "--"];
            let strs: Vec<String> = files.iter().map(|f| f.to_string_lossy().into_owned()).collect();
            a.extend(strs.iter().map(String::as_str));
            let text = out_c("pacman", &a).unwrap_or_default();
            let map = parse_pacman_owners(&text);
            // "/path is owned by name 1.2-3": pacman's record of name 1.2-3 is written when it is installed.
            let at = |name: &str| {
                text.lines()
                    .find_map(|l| {
                        l.split_once(" is owned by ")
                            .map(|x| x.1)
                            .and_then(|r| r.split_once(' '))
                            .filter(|(n, _)| *n == name)
                            .map(|(_, v)| v.trim().to_string())
                    })
                    .and_then(|v| mtime(&Path::new("/var/lib/pacman/local").join(format!("{name}-{v}/desc"))))
            };
            for f in files {
                if let Some(p) = map.get(f.to_string_lossy().as_ref()) {
                    out.insert(f.clone(), (p.clone(), None, at(p)));
                }
            }
        }
    }
    out
}

// ------------------------------------------------------------------------------------------------------------
// The sources
// ------------------------------------------------------------------------------------------------------------

fn data_home() -> PathBuf {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| crate::apps::home().join(".local/share"))
}

const SYSTEM_APPS: [&str; 2] = ["/usr/share/applications", "/usr/local/share/applications"];

fn system_apps(langs: &[String], icons: &mut Ctx) -> Vec<App> {
    let Some(m) = manager() else { return vec![] };
    let mut entries: Vec<Entry> = vec![];
    for d in SYSTEM_APPS {
        entries.extend(read_entries(Path::new(d), langs).into_iter().filter(|e| e.visible));
    }
    let files: Vec<PathBuf> = entries.iter().map(|e| e.file.clone()).collect();
    let own = owners(m, &files);
    // One row per package: a suite with several launchers is one thing to remove.
    // package -> its launchers, each with the package's size and time
    #[allow(clippy::type_complexity)]
    let mut by_pkg: BTreeMap<String, Vec<(Entry, Option<u64>, Option<u64>)>> = BTreeMap::new();
    for e in entries {
        if let Some((pkg, size, at)) = own.get(&e.file) {
            by_pkg.entry(pkg.clone()).or_default().push((e, *size, *at));
        }
    }
    by_pkg
        .into_iter()
        .map(|(pkg, es)| {
            // The launcher that looks most like the package itself speaks for it, else the first.
            let main = es.iter().find(|(e, _, _)| e.id == pkg || e.id.ends_with(&format!(".{pkg}"))).unwrap_or(&es[0]);
            App {
                id: format!("system:{pkg}"),
                name: main.0.name.clone(),
                source: "system",
                icon: main.0.icon.as_deref().and_then(|i| icons.icon(i, None)),
                bytes: main.1,
                installed: main.2,
                desktop_ids: es.iter().map(|(e, _, _)| e.id.clone()).collect(),
                launcher_files: es.iter().map(|(e, _, _)| e.file.clone()).collect(),
                package: pkg,
                ..App::default()
            }
        })
        .collect()
}

/// "123.4 MB", "1.2 GB", "< 1 kB": GLib's size words (SI units) as `flatpak list` prints them.
pub fn parse_size(s: &str) -> Option<u64> {
    let s = s.replace('\u{a0}', " ");
    let mut it = s.split_whitespace().filter(|w| *w != "<");
    let n: f64 = it.next()?.replace(',', ".").parse().ok()?;
    let mult = match it.next()? {
        "bytes" | "B" => 1.0,
        "kB" | "KB" => 1e3,
        "MB" => 1e6,
        "GB" => 1e9,
        "TB" => 1e12,
        _ => return None,
    };
    Some((n * mult) as u64)
}

/// `flatpak list --app --columns=application,name,installation,size` rows.
pub fn parse_flatpak_list(text: &str) -> Vec<(String, String, String, Option<u64>)> {
    text.lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            let id = f.first()?.trim();
            (f.len() >= 3 && id.contains('.') && !id.contains(' ')).then(|| {
                (id.to_string(), f[1].trim().to_string(), f[2].trim().to_string(), f.get(3).and_then(|s| parse_size(s)))
            })
        })
        .collect()
}

fn flatpak_apps(langs: &[String], icons: &mut Ctx) -> Vec<App> {
    if !crate::plugin::on_path("flatpak") {
        return vec![];
    }
    let text = out_c("flatpak", &["list", "--app", "--columns=application,name,installation,size"]).unwrap_or_default();
    let mut out = vec![];
    for (id, name, inst, size) in parse_flatpak_list(&text) {
        let user = inst == "user";
        let exports = if user {
            data_home().join("flatpak/exports/share/applications")
        } else {
            PathBuf::from("/var/lib/flatpak/exports/share/applications")
        };
        let file = exports.join(format!("{id}.desktop"));
        // A launcher that is not shown (a runtime helper, a plugin) is not an app to a person.
        let Some(e) =
            std::fs::read_to_string(&file).ok().and_then(|t| parse_entry(&file, &t, langs)).filter(|e| e.visible)
        else {
            continue;
        };
        out.push(App {
            id: format!("{}:{id}", if user { "flatpak-user" } else { "flatpak" }),
            name: if e.name.is_empty() { name } else { e.name.clone() },
            source: "flatpak",
            icon: e.icon.as_deref().or(Some(id.as_str())).and_then(|i| icons.icon(i, None)),
            bytes: size,
            desktop_ids: vec![e.id.clone()],
            launcher_files: vec![file],
            installation: Some(if user { "user" } else { "system" }.into()),
            // The deployed version's folder is made when it is installed or updated.
            installed: mtime(
                &if user { data_home().join("flatpak") } else { PathBuf::from("/var/lib/flatpak") }
                    .join(format!("app/{id}/current/active")),
            ),
            package: id,
            ..App::default()
        });
    }
    out
}

fn snap_apps(langs: &[String], icons: &mut Ctx) -> Vec<App> {
    let dir = Path::new("/var/lib/snapd/desktop/applications");
    let mut by_snap: BTreeMap<String, Vec<Entry>> = BTreeMap::new();
    for e in read_entries(dir, langs).into_iter().filter(|e| e.visible) {
        // snapd names them "<snap>_<app>.desktop"
        if let Some((snap, _)) = e.id.split_once('_') {
            by_snap.entry(snap.to_string()).or_default().push(e);
        }
    }
    by_snap
        .into_iter()
        .map(|(snap, es)| {
            let main = es.iter().find(|e| e.id == format!("{snap}_{snap}")).unwrap_or(&es[0]);
            // The mounted image: /snap/<name>/current -> <revision>, /var/lib/snapd/snaps/<name>_<revision>.snap
            let file = std::fs::read_link(format!("/snap/{snap}/current"))
                .ok()
                .map(|rev| PathBuf::from(format!("/var/lib/snapd/snaps/{snap}_{}.snap", rev.to_string_lossy())));
            let bytes = file.as_deref().and_then(|f| std::fs::metadata(f).ok()).map(|m| m.len());
            App {
                id: format!("snap:{snap}"),
                name: main.name.clone(),
                source: "snap",
                icon: main.icon.as_deref().or(Some(snap.as_str())).and_then(|i| icons.icon(i, Some(&snap))),
                bytes,
                installed: file.as_deref().and_then(mtime),
                desktop_ids: es.iter().map(|e| e.id.clone()).collect(),
                launcher_files: es.iter().map(|e| e.file.clone()).collect(),
                package: snap,
                ..App::default()
            }
        })
        .collect()
}

fn is_appimage(p: &Path) -> bool {
    p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.to_ascii_lowercase().ends_with(".appimage")) && p.is_file()
}

/// "T3-Code.AppImage" -> "T3 Code"; "Foo_1.2.3-x86_64.AppImage" -> "Foo".
pub fn appimage_title(file: &str) -> String {
    let stem = file.rsplit_once('.').map_or(file, |x| x.0);
    let mut t = stem.to_string();
    for cut in ["-x86_64", "_x86_64", "-x86-64", "-linux", "_linux", "-amd64", "_amd64", "-aarch64"] {
        if let Some(i) = t.to_ascii_lowercase().find(cut) {
            t.truncate(i);
        }
    }
    // A trailing version: "-1.2.3", "_v2"
    if let Some(i) = t.rfind(['-', '_'])
        && t[i + 1..].trim_start_matches('v').chars().next().is_some_and(|c| c.is_ascii_digit())
        && i > 0
    {
        t.truncate(i);
    }
    t.replace(['-', '_'], " ").trim().to_string()
}

fn appimage_apps(langs: &[String], icons: &mut Ctx, skip: &[PathBuf]) -> Vec<App> {
    let home = crate::apps::home();
    let mut files: Vec<PathBuf> = vec![];
    for d in [home.join("Applications"), home.join(".local/bin")] {
        if let Ok(rd) = std::fs::read_dir(&d) {
            files.extend(rd.flatten().map(|e| e.path()).filter(|p| is_appimage(p) && !skip.contains(p)));
        }
    }
    files.sort();
    let launchers = read_entries(&data_home().join("applications"), langs);
    files
        .into_iter()
        .map(|f| {
            let file = f.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string();
            let mine: Vec<&Entry> = launchers.iter().filter(|e| Path::new(&exec_program(&e.exec)) == f).collect();
            let shown = mine.iter().find(|e| e.visible);
            App {
                id: format!("appimage:{file}"),
                name: shown.map_or_else(|| appimage_title(&file), |e| e.name.clone()),
                source: "appimage",
                icon: shown.and_then(|e| e.icon.as_deref()).and_then(|i| icons.icon(i, None)),
                bytes: std::fs::metadata(&f).ok().map(|m| m.len()),
                installed: mtime(&f),
                desktop_ids: mine.iter().map(|e| e.id.clone()).collect(),
                launcher_files: mine.iter().map(|e| e.file.clone()).collect(),
                package: file,
                path: Some(f),
                ..App::default()
            }
        })
        .collect()
}

/// Size of a file, or of a folder and what is in it (not following links).
pub fn tree_bytes(p: &Path) -> u64 {
    match std::fs::symlink_metadata(p) {
        Ok(m) if m.is_dir() => std::fs::read_dir(p).map_or(0, |rd| rd.flatten().map(|e| tree_bytes(&e.path())).sum()),
        Ok(m) => m.len(),
        Err(_) => 0,
    }
}

fn penjing_apps(langs: &[String], icons: &mut Ctx) -> Vec<App> {
    let launchers = read_entries(&data_home().join("applications"), langs);
    crate::apps::own()
        .into_iter()
        .filter(|o| {
            o.path.as_deref().is_some_and(std::path::Path::exists)
                && !matches!(o.kind.as_str(), "rpm" | "deb" | "flatpak-bundle")
        })
        .map(|o| {
            let path = o.path.clone().unwrap_or_default();
            let link_name = o.link.as_deref().and_then(|l| l.file_name()).and_then(|n| n.to_str()).map(String::from);
            // The launchers penjing's install put in ~/.local/share/applications (a deb-unpack) or the user made.
            let mine: Vec<&Entry> = launchers
                .iter()
                .filter(|e| {
                    let prog = exec_program(&e.exec);
                    // A launcher of the user's own may start it through a link (~/.local/bin/antigravity -> the folder).
                    let real = std::fs::canonicalize(&prog).ok();
                    Path::new(&prog).starts_with(&path)
                        || real.is_some_and(|r| r.starts_with(&path))
                        || link_name.as_ref().is_some_and(|l| {
                            prog == *l || Path::new(&prog) == o.link.as_deref().unwrap_or(Path::new("/"))
                        })
                })
                .collect();
            let shown = mine.iter().find(|e| e.visible);
            let icon =
                shown.and_then(|e| e.icon.as_deref()).and_then(|i| icons.icon(i, None)).or_else(|| beside_icon(&path));
            App {
                id: format!("penjing:{}", o.id),
                name: o.name.clone(),
                source: "penjing",
                icon,
                bytes: Some(tree_bytes(&path)),
                // An update swaps in a new folder or file: its time is the last update's.
                installed: mtime(&path),
                desktop_ids: mine.iter().map(|e| e.id.clone()).collect(),
                launcher_files: mine.iter().map(|e| e.file.clone()).collect(),
                package: o.id.clone(),
                path: Some(path),
                managed: Some(o.id),
                back: o.back,
                ..App::default()
            }
        })
        .collect()
}

/// An AppImage penjing installed may have a picture of the same name beside it (`T3-Code.png`).
fn beside_icon(path: &Path) -> Option<PathBuf> {
    let stem = path.file_stem()?.to_str()?;
    let dir = path.parent()?;
    ["png", "jpg"].iter().map(|e| dir.join(format!("{stem}.{e}"))).find(|p| p.is_file())
}

/// Icons for the list: the roots and the remembered paths, saved at the end.
pub struct Ctx {
    roots: Roots,
    cache: PathCache,
}

impl Ctx {
    pub(crate) fn new() -> Ctx {
        let roots = Roots::system();
        let cache = PathCache::load(&roots);
        Ctx { roots, cache }
    }
    pub(crate) fn icon(&mut self, name: &str, snap: Option<&str>) -> Option<PathBuf> {
        self.cache.resolve(&self.roots, name, snap)
    }
    pub(crate) fn save(&self) {
        self.cache.save();
    }
}

/// Icons by what a running app or a startup job calls itself, from every menu entry of this computer.
pub(crate) struct MenuIcons {
    entries: Vec<Entry>,
    ctx: Ctx,
}

impl MenuIcons {
    pub(crate) fn new() -> MenuIcons {
        let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
        let user = crate::paths::data_home().unwrap_or_else(|| home.join(".local/share"));
        let mut dirs = vec![user.clone(), user.join("flatpak/exports/share"), "/var/lib/flatpak/exports/share".into()];
        dirs.extend(crate::icons::data_dirs());
        let entries =
            dirs.iter().flat_map(|d| read_entries(&d.join("applications"), &[])).filter(|e| e.icon.is_some()).collect();
        MenuIcons { entries, ctx: Ctx::new() }
    }

    /// The icon of the entry one of these words names: its name, its file, or the program it starts. The first word that
    /// names one wins, and an app before a hidden helper.
    pub(crate) fn find(&mut self, words: &[&str]) -> Option<PathBuf> {
        for w in words.iter().map(|w| w.trim().to_lowercase()).filter(|w| w.len() > 2) {
            let hit = |e: &&Entry| {
                let id = e.id.to_lowercase();
                let prog = exec_program(&e.exec).to_lowercase();
                e.name.to_lowercase() == w
                    || id == w
                    || id.rsplit('.').next() == Some(w.as_str())
                    || prog.rsplit('/').next() == Some(w.as_str())
            };
            let e = self.entries.iter().filter(|e| e.visible).find(hit).or_else(|| self.entries.iter().find(hit));
            if let Some(p) = e.and_then(|e| e.icon.clone()).and_then(|i| self.ctx.icon(&i, None)) {
                return Some(p);
            }
        }
        None
    }

    pub(crate) fn named(&mut self, icon: &str) -> Option<PathBuf> {
        self.ctx.icon(icon, None)
    }

    pub(crate) fn save(&self) {
        self.ctx.save();
    }
}

/// GNOME Shell's record of app use (`application_state`): desktop file name -> (usage score, last seen).
pub fn parse_app_state(text: &str) -> BTreeMap<String, (f64, u64)> {
    let attr =
        |l: &str, k: &str| l.split(&format!(" {k}=\"")).nth(1).and_then(|r| r.split('"').next()).map(String::from);
    text.split("<application ")
        .skip(1)
        .filter_map(|l| {
            let id = attr(&format!(" {l}"), "id")?;
            let id = id.strip_suffix(".desktop").unwrap_or(&id).to_string();
            Some((
                id,
                (attr(l, "score")?.parse().ok()?, attr(l, "last-seen").and_then(|x| x.parse().ok()).unwrap_or(0)),
            ))
        })
        .collect()
}

/// Every app, sorted by name. Apps that a penjing manifest keeps updated say so.
pub fn all() -> Vec<App> {
    let langs = languages();
    let mut ctx = Ctx::new();
    let own = crate::apps::own();
    let owned_paths: Vec<PathBuf> = own.iter().filter_map(|o| o.path.clone()).collect();
    let mut apps = vec![];
    apps.extend(system_apps(&langs, &mut ctx));
    apps.extend(flatpak_apps(&langs, &mut ctx));
    apps.extend(snap_apps(&langs, &mut ctx));
    apps.extend(appimage_apps(&langs, &mut ctx, &owned_paths));
    apps.extend(penjing_apps(&langs, &mut ctx));
    // A package or Flatpak that a manifest keeps updated: removing the app must remove the manifest too, or the
    // next update would put it back.
    for a in &mut apps {
        if a.managed.is_none()
            && let Some(o) = own.iter().find(|o| {
                o.package.as_deref() == Some(a.package.as_str())
                    && matches!(o.kind.as_str(), "rpm" | "deb" | "flatpak-bundle")
            })
        {
            a.managed = Some(o.id.clone());
        }
    }
    ctx.cache.save();
    // How much each app is used: GNOME keeps it; other desktops give nothing here.
    let state = parse_app_state(
        &std::fs::read_to_string(data_home().join("gnome-shell/application_state")).unwrap_or_default(),
    );
    for a in &mut apps {
        for (score, seen) in a.desktop_ids.iter().filter_map(|d| state.get(d)) {
            a.usage = Some(a.usage.unwrap_or(0.0) + score);
            a.used = a.used.max((*seen > 0).then_some(*seen));
        }
    }
    apps.sort_by_key(|a| (a.name.to_lowercase(), a.id.clone()));
    apps
}

/// `penjing apps [--json]`
pub fn run(as_json: bool) -> Result<bool, String> {
    let apps = all();
    if as_json {
        println!("{}", json!({ "apps": apps.iter().map(App::to_json).collect::<Vec<_>>() }));
        return Ok(true);
    }
    if apps.is_empty() {
        println!("No apps with a launcher found.");
        return Ok(true);
    }
    for a in &apps {
        let size = a.bytes.map_or(String::new(), crate::care::human);
        println!("{:<40} {:<9} {:>9}  {}", a.name, a.source, size, a.id);
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_desktop_entry_is_read() {
        let t = "[Desktop Entry]\nType=Application\nName=Calculator\nName[fa]=ماشین حساب\nIcon=org.gnome.Calculator\nExec=gnome-calculator\n[Desktop Action x]\nName=Other\n";
        let f = Path::new("/usr/share/applications/org.gnome.Calculator.desktop");
        let e = parse_entry(f, t, &[]).unwrap();
        assert_eq!((e.name.as_str(), e.id.as_str(), e.visible), ("Calculator", "org.gnome.Calculator", true));
        assert_eq!(e.icon.as_deref(), Some("org.gnome.Calculator"));
        assert_eq!(parse_entry(f, t, &["fa_IR".into(), "fa".into()]).unwrap().name, "ماشین حساب");
        // Not shown to a person: NoDisplay, Hidden, no name, not an application.
        assert!(!parse_entry(f, "[Desktop Entry]\nName=X\nNoDisplay=true\n", &[]).unwrap().visible);
        assert!(!parse_entry(f, "[Desktop Entry]\nName=X\nHidden=true\n", &[]).unwrap().visible);
        assert!(!parse_entry(f, "[Desktop Entry]\nExec=x\n", &[]).unwrap().visible);
        assert!(parse_entry(f, "[Desktop Entry]\nType=Directory\nName=X\n", &[]).is_none());
    }

    #[test]
    fn a_launcher_that_sets_a_variable_first_names_its_program() {
        assert_eq!(
            exec_program("env LIBVA_DRIVER_NAME=iHD /home/u/Applications/OpenNOW.AppImage %U"),
            "/home/u/Applications/OpenNOW.AppImage"
        );
        assert_eq!(exec_program("/usr/bin/env -u X A=1 \"/opt/My App/run\" %F"), "/opt/My App/run");
        assert_eq!(exec_program("env"), "");
    }

    #[test]
    fn exec_lines_name_their_program() {
        assert_eq!(
            exec_program("/home/u/Applications/T3-Code.AppImage --no-sandbox %U"),
            "/home/u/Applications/T3-Code.AppImage"
        );
        assert_eq!(exec_program("\"/home/u/My Apps/x.AppImage\" %U"), "/home/u/My Apps/x.AppImage");
        assert_eq!(exec_program("env FOO=1 app"), "app");
    }

    #[test]
    fn owners_are_read_from_dpkg_and_pacman() {
        let m = parse_dpkg_owners(
            "firefox: /usr/share/applications/firefox.desktop\nlibreoffice-writer, libreoffice-common: /usr/share/applications/libreoffice-writer.desktop\nfoo:amd64: /usr/share/applications/foo.desktop\ndpkg-query: no path found matching pattern /x\n",
        );
        assert_eq!(m["/usr/share/applications/firefox.desktop"], "firefox");
        assert_eq!(m["/usr/share/applications/libreoffice-writer.desktop"], "libreoffice-writer");
        assert_eq!(m["/usr/share/applications/foo.desktop"], "foo");
        assert_eq!(m.len(), 3);
        let p = parse_pacman_owners(
            "/usr/share/applications/vlc.desktop is owned by vlc 3.0.21-1\nerror: No package owns /x\n",
        );
        assert_eq!(p["/usr/share/applications/vlc.desktop"], "vlc");
        assert_eq!(p.len(), 1);
    }

    #[test]
    fn flatpak_rows_and_sizes() {
        let rows = parse_flatpak_list(
            "org.gnome.Calculator\tCalculator\tsystem\t12.3 MB\nrocks.spotifast.Spotifast\tSpotifast\tuser\t< 1 kB\nApplication ID\tName\tInstallation\tSize\n",
        );
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0], ("org.gnome.Calculator".into(), "Calculator".into(), "system".into(), Some(12_300_000)));
        assert_eq!(rows[1].3, Some(1000));
        assert_eq!(parse_size("1.5\u{a0}GB"), Some(1_500_000_000));
        assert_eq!(parse_size("many"), None);
    }

    #[test]
    fn gnome_usage_is_read_per_launcher() {
        let t = r#"<?xml version="1.0"?>
<application-state>
  <context id="">
    <application id="org.gnome.Loupe.desktop" score="0" last-seen="1795198465"/>
    <application id="google-chrome.desktop" score="14939.8" last-seen="1795448029"/>
  </context>
</application-state>"#;
        let m = parse_app_state(t);
        assert_eq!(m.get("google-chrome"), Some(&(14939.8, 1795448029)));
        assert_eq!(m.get("org.gnome.Loupe"), Some(&(0.0, 1795198465)));
        assert_eq!(m.len(), 2);
    }

    #[test]
    fn appimage_titles() {
        assert_eq!(appimage_title("T3-Code.AppImage"), "T3 Code");
        assert_eq!(appimage_title("Foo-1.2.3-x86_64.AppImage"), "Foo");
        assert_eq!(appimage_title("OpenNOW.AppImage"), "OpenNOW");
        assert_eq!(appimage_title("My_App_v2.AppImage"), "My App");
    }
}
