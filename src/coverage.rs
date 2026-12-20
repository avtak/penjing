//! `penjing coverage`: every install on this machine that no plugin updates. It looks where package managers do
//! not reach, then drops what a plugin's `list` covers (its ids and `covers` entries) and what the user marked as known in the config.

use crate::{apps, config, plugin};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

struct Hit {
    name: String,
    why: &'static str,
    path: Option<String>,
}

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default()
}

fn expand(p: &str) -> PathBuf {
    p.strip_prefix("~/").map_or_else(|| PathBuf::from(p), |r| home().join(r))
}

fn text(cmd: &str, args: &[&str]) -> Option<String> {
    // Read by its English words ("[installed,local]"), whatever the user's language.
    let o = Command::new(cmd)
        .args(args)
        .env("LC_ALL", "C.UTF-8")
        .env_remove("LANGUAGE")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).into_owned())
}

/// "windscribe-2.25.8-0.x86_64" -> "windscribe"
fn rpm_name(nevra: &str) -> &str {
    let no_arch = nevra.rsplit_once('.').map_or(nevra, |x| x.0);
    let no_rel = no_arch.rsplit_once('-').map_or(no_arch, |x| x.0);
    no_rel.rsplit_once('-').map_or(no_rel, |x| x.0)
}

/// True if the system's package manager owns this file: rpm (Fedora, openSUSE), dpkg (Ubuntu, Debian), pacman (Arch).
fn owned(f: &Path) -> bool {
    let quiet = |cmd: &str, args: &[&str]| {
        Command::new(cmd).args(args).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
    };
    let f = f.to_string_lossy();
    quiet("rpm", &["-qf", &f]) || quiet("dpkg", &["-S", &f]) || quiet("pacman", &["-Qo", &f])
}

/// The places no package manager updates.
fn scan(skip_links_into: &[PathBuf]) -> Vec<Hit> {
    let mut hits = vec![];
    // RPMs from a file: PackageKit names their origin @commandline. One that a repo took over
    // since (the RPM Fusion release packages) shows that repo instead, so it is not named.
    if let Some(out) = text("pkcon", &["-p", "get-packages", "--filter", "installed"]) {
        for l in out.lines().filter(|l| l.contains("(installed:@commandline)")) {
            if let Some(nevra) = l.split_whitespace().nth(1) {
                hits.push(Hit { name: rpm_name(nevra).to_string(), why: "RPM from a file, no repo", path: None });
            }
        }
    }
    // The same on the other systems, each marked its own way (16.11.2026):
    // apt "[installed,local]", pacman's foreign packages (AUR or a file), zypper's orphaned (no repo has them).
    if let Some(out) = text("apt", &["list", "--installed"]) {
        for l in out.lines().filter(|l| l.ends_with("[installed,local]")) {
            if let Some(n) = l.split('/').next() {
                hits.push(Hit { name: n.to_string(), why: "deb from a file, no repo", path: None });
            }
        }
    }
    if let Some(out) = text("pacman", &["-Qmq"]) {
        for n in out.lines().filter(|n| !n.is_empty()) {
            hits.push(Hit { name: n.to_string(), why: "Arch package from the AUR or a file", path: None });
        }
    }
    if let Some(out) = text("zypper", &["-n", "--no-refresh", "-q", "packages", "--orphaned"]) {
        // "i | @System | name | version | arch"
        for l in out.lines() {
            let f: Vec<&str> = l.split('|').map(str::trim).collect();
            if f.len() >= 3 && f[0].starts_with('i') {
                hits.push(Hit { name: f[2].to_string(), why: "RPM from a file, no repo", path: None });
            }
        }
    }
    // Flatpaks whose origin is no enabled remote: installed from a .flatpak file.
    if let (Some(remotes), Some(apps)) = (
        text("flatpak", &["remotes", "--columns=name"]),
        text("flatpak", &["list", "--app", "--columns=application,origin"]),
    ) {
        let remotes: HashSet<&str> = remotes.lines().map(str::trim).collect();
        for l in apps.lines() {
            let mut f = l.split('\t');
            if let (Some(app), Some(origin)) = (f.next(), f.next())
                && !remotes.contains(origin.trim())
            {
                hits.push(Hit { name: app.trim().to_string(), why: "Flatpak from a file", path: None });
            }
        }
    }
    for (dir, why) in [(home().join("Applications"), "AppImage in ~/Applications")] {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if n.ends_with(".AppImage") {
                hits.push(Hit { name: n, why, path: Some(e.path().to_string_lossy().into_owned()) });
            }
        }
    }
    // /opt: a folder whose first file no package owns was unpacked by hand or by an installer.
    for e in std::fs::read_dir("/opt").into_iter().flatten().flatten() {
        if e.path().is_dir()
            && let Some(f) = first_file(&e.path(), 4)
            && !owned(&f)
        {
            hits.push(Hit {
                name: e.file_name().to_string_lossy().into_owned(),
                why: "files in /opt that no package owns",
                path: Some(e.path().to_string_lossy().into_owned()),
            });
        }
    }
    // ~/.local/bin: commands put there by hand or by an installer. uv's tools and Pythons are uv's.
    let uv = home().join(".local/share/uv");
    let mut bins: Vec<_> = std::fs::read_dir(home().join(".local/bin")).into_iter().flatten().flatten().collect();
    bins.sort_by_key(std::fs::DirEntry::file_name);
    for e in bins {
        let n = e.file_name().to_string_lossy().to_string();
        if n.ends_with(".old") {
            continue; // a binary an updater replaced
        }
        let target = std::fs::canonicalize(e.path()).unwrap_or_else(|_| e.path());
        if target.starts_with(&uv) || skip_links_into.iter().any(|d| target.starts_with(d)) {
            continue;
        }
        // A link to a file a package owns (virtiofsd -> /usr/libexec/virtiofsd): the system updates it.
        if !target.starts_with(home()) && owned(&target) {
            continue;
        }
        hits.push(Hit { name: n, why: "command in ~/.local/bin", path: Some(e.path().to_string_lossy().into_owned()) });
    }
    hits
}

fn first_file(dir: &Path, depth: u32) -> Option<PathBuf> {
    let mut entries: Vec<_> = std::fs::read_dir(dir).ok()?.flatten().collect();
    entries.sort_by_key(std::fs::DirEntry::file_name);
    for e in &entries {
        if e.file_type().is_ok_and(|t| t.is_file()) {
            return Some(e.path());
        }
    }
    if depth == 0 {
        return None;
    }
    entries.iter().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())).find_map(|e| first_file(&e.path(), depth - 1))
}

/// Python environments a Fedora upgrade left on an old system Python: their packages no longer load
/// (03.11.2026: 3.14 -> 3.15 broke pyflakes and a venv without an error anywhere).
fn stale_python(venv_roots: &[PathBuf]) -> (Option<String>, Vec<(String, String)>) {
    let Some(sys) = text("/usr/bin/python3", &["-c", "import sys; print('%d.%d' % sys.version_info[:2])"])
        .map(|s| s.trim().to_string())
    else {
        return (None, vec![]);
    };
    let mut out = vec![];
    for e in std::fs::read_dir(home().join(".local/lib")).into_iter().flatten().flatten() {
        let n = e.file_name().to_string_lossy().to_string();
        if let Some(v) = n.strip_prefix("python")
            && e.path().join("site-packages").is_dir()
            && v != sys
        {
            out.push((format!("~/.local/lib/{n}"), "pip --user packages".to_string()));
        }
    }
    for root in venv_roots {
        for cfg in find_named(root, "pyvenv.cfg", 3) {
            let t = std::fs::read_to_string(&cfg).unwrap_or_default();
            let system =
                t.lines().any(|l| matches!(l.replace(' ', "").as_str(), "home=/usr/bin" | "home=/usr/local/bin"));
            let ver = t.lines().find_map(|l| {
                let (k, v) = l.split_once('=')?;
                matches!(k.trim(), "version" | "version_info")
                    .then(|| v.trim().split('.').take(2).collect::<Vec<_>>().join("."))
            });
            if let (true, Some(v)) = (system, ver)
                && v != sys
            {
                out.push((
                    cfg.parent().unwrap_or(&cfg).to_string_lossy().into_owned(),
                    format!("venv on system Python {v}"),
                ));
            }
        }
    }
    (Some(sys), out)
}

fn find_named(dir: &Path, name: &str, depth: u32) -> Vec<PathBuf> {
    let mut out = vec![];
    let Ok(rd) = std::fs::read_dir(dir) else { return out };
    for e in rd.flatten() {
        let p = e.path();
        if e.file_name() == name {
            out.push(p);
        } else if depth > 0 && e.file_type().is_ok_and(|t| t.is_dir()) && e.file_name() != "node_modules" {
            out.extend(find_named(&p, name, depth - 1));
        }
    }
    out.sort();
    out
}

/// What the plugins update: every `list` item's id, and its `covers` (names and paths).
fn covered() -> HashSet<String> {
    let cfg = config::load().unwrap_or_default();
    let mut set = HashSet::new();
    // Penjing's own commands (install.sh lists what it wrote): Penjing's update reminder covers them.
    if let Some(list) =
        crate::paths::data_home().and_then(|d| std::fs::read_to_string(d.join("penjing/installed-files")).ok())
    {
        set.extend(list.lines().filter(|l| l.contains("/bin/")).map(String::from));
    }
    for p in plugin::discover().unwrap_or_default() {
        if cfg.disabled.contains(&p.id) || !p.answers("list") || p.usable().is_err() {
            continue;
        }
        if let Ok(v) = p.call("list", &[], false) {
            for it in v["items"].as_array().into_iter().flatten() {
                set.extend(it["id"].as_str().map(String::from));
                set.extend(it["covers"].as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from));
            }
        }
    }
    set
}

/// Installs no plugin updates and no known name excuses, in scan order, each once.
fn uncovered(cfg: &config::Config) -> Vec<Hit> {
    split(cfg).0
}

/// What nothing updates: the installs to name, and the names the user said they update by hand. One a source has taken
/// over since (Hermes, 19.12.2026) is in neither: it is updated.
fn split(cfg: &config::Config) -> (Vec<Hit>, Vec<String>) {
    let skip: Vec<PathBuf> = cfg.coverage.skip_links_into.iter().map(|s| expand(s)).collect();
    let cov = covered();
    let mut seen = HashSet::new();
    let (known, hits): (Vec<Hit>, Vec<Hit>) = scan(&skip)
        .into_iter()
        .filter(|h| !cov.contains(&h.name) && !h.path.as_ref().is_some_and(|p| cov.contains(p)))
        .filter(|h| seen.insert(h.name.clone()))
        .partition(|h| cfg.coverage.known.contains(&h.name));
    (hits, known.into_iter().map(|h| h.name).collect())
}

fn is_elf(p: &Path) -> bool {
    use std::io::Read;
    let mut b = [0u8; 4];
    std::fs::File::open(p).and_then(|mut f| f.read_exact(&mut b)).is_ok() && b == *b"\x7fELF"
}

/// `penjing scan`: for each install nothing updates, look for where its new versions come from.
pub fn scan_sources(as_json: bool) -> Result<bool, String> {
    let cfg = config::load()?;
    let hits = uncovered(&cfg);
    if !as_json {
        println!("Looking for the source of {} install(s) no plugin updates ...", hits.len());
    }
    let mut rows = vec![];
    for h in &hits {
        let (found, note) = source_of(h);
        if !as_json {
            match &found {
                Some(f) => println!(
                    "  {}  ({})\n     -> GitHub {} ({}). Add: penjing add https://github.com/{}",
                    h.name,
                    h.why,
                    f.repo,
                    if f.asset.is_empty() {
                        f.confidence.to_string()
                    } else {
                        format!("{}: {}", f.confidence, f.asset)
                    },
                    f.repo
                ),
                None => println!("  {}  ({})\n     -> {note}", h.name, h.why),
            }
        }
        rows.push(json!({
            "name": h.name, "why": h.why, "path": h.path,
            "repo": found.as_ref().map(|f| &f.repo),
            "link": found.as_ref().map(|f| format!("https://github.com/{}", f.repo)),
            "confidence": found.as_ref().map(|f| f.confidence),
            "asset": found.as_ref().map(|f| &f.asset),
            "note": note,
        }));
    }
    if as_json {
        println!("{}", json!({ "items": rows }));
    } else if hits.is_empty() {
        println!("Nothing to look up: every install has a plugin, or is marked as known.");
    } else {
        println!(
            "\n\"same file\": a release has the very file you have (same SHA-256). \"same version\": a file with the same name and version, checksum unknown. \"same name\": only the name matches. Check the repo of the last two before you add it."
        );
    }
    Ok(true)
}

/// One install: (where it comes from, or why nothing was searched or found).
fn source_of(h: &Hit) -> (Option<apps::Found>, String) {
    let none = |s: &str| (None, s.to_string());
    match h.why {
        "RPM from a file, no repo" => {
            let q = text("rpm", &["-q", "--qf", "%{VERSION}\n%{URL}", &h.name]).unwrap_or_default();
            let mut l = q.lines();
            let (ver, url) = (l.next().unwrap_or(""), l.next().unwrap_or(""));
            if let Some(rest) = url.split("github.com/").nth(1) {
                let repo: Vec<&str> = rest.split('/').take(2).collect();
                if repo.len() == 2 {
                    let f = apps::Found { repo: repo.join("/"), confidence: "named by the RPM", asset: String::new() };
                    return (Some(f), String::new());
                }
            }
            match apps::find_source(&h.name, Some(ver).filter(|v| !v.is_empty()), Some(".rpm"), None) {
                Some(f) => (Some(f), String::new()),
                None if url.is_empty() => none("Not found on GitHub."),
                None => {
                    none(&format!("Not found on GitHub. Its website is {url}: paste the download link there into +."))
                }
            }
        }
        "deb from a file, no repo" => {
            let q = |f: &str| text("dpkg-query", &["-W", "-f", f, &h.name]).unwrap_or_default();
            let raw = q("${Version}");
            let v = raw.split_once(':').map_or(raw.as_str(), |x| x.1);
            let ver = v.rsplit_once('-').map_or(v, |x| x.0).to_string();
            let url = q("${Homepage}");
            if let Some(rest) = url.split("github.com/").nth(1) {
                let repo: Vec<&str> = rest.split('/').take(2).collect();
                if repo.len() == 2 {
                    let f =
                        apps::Found { repo: repo.join("/"), confidence: "named by the package", asset: String::new() };
                    return (Some(f), String::new());
                }
            }
            match apps::find_source(&h.name, Some(ver.as_str()).filter(|v| !v.is_empty()), Some(".deb"), None) {
                Some(f) => (Some(f), String::new()),
                None if url.is_empty() => none("Not found on GitHub."),
                None => {
                    none(&format!("Not found on GitHub. Its website is {url}: paste the download link there into +."))
                }
            }
        }
        "AppImage in ~/Applications" => {
            let stem = h.name.trim_end_matches(".AppImage");
            let ver = apps::version_in_url(stem);
            let base = match &ver {
                Some(v) => stem.split(v.as_str()).next().unwrap_or(stem).trim_end_matches(['-', '_', 'v']),
                None => stem,
            };
            // The AppImage itself is here, so its checksum can prove a "same file" match.
            let sha = h
                .path
                .as_deref()
                .and_then(|p| text("sha256sum", &[p]))
                .and_then(|o| o.split_whitespace().next().map(String::from));
            match apps::find_source(base, ver.as_deref(), Some(".appimage"), sha.as_deref()) {
                Some(f) => (Some(f), String::new()),
                None => none("Not found on GitHub. Paste its download page into +."),
            }
        }
        "files in /opt that no package owns" => match apps::find_source(&h.name, None, None, None) {
            Some(f) => (Some(f), String::new()),
            None => none("Not found on GitHub."),
        },
        "command in ~/.local/bin" => {
            let target = h.path.as_deref().map(|p| std::fs::canonicalize(p).unwrap_or_else(|_| PathBuf::from(p)));
            if !target.as_deref().is_some_and(is_elf) {
                return none("A script, not a download: nothing to look up.");
            }
            // The version is often in the install path (~/.cua-driver/.../releases/0.28.2-x86_64.../cua-driver).
            let ver = target.as_ref().and_then(|p| apps::version_in_url(&p.parent().unwrap_or(p).to_string_lossy()));
            match apps::find_source(&h.name, ver.as_deref(), None, None) {
                Some(f) => (Some(f), String::new()),
                None => none("Not found on GitHub."),
            }
        }
        _ => none("Not searched yet for this kind of install."),
    }
}

pub fn run(as_json: bool) -> Result<bool, String> {
    let cfg = config::load()?;
    let roots: Vec<PathBuf> = cfg.coverage.venv_roots.iter().map(|s| expand(s)).collect();
    let (hits, by_hand) = split(&cfg);
    let (sys, stale) = stale_python(&roots);
    if as_json {
        let rows: Vec<Value> = hits.iter().map(|h| json!({"name": h.name, "why": h.why, "path": h.path})).collect();
        let st: Vec<Value> = stale.iter().map(|(p, w)| json!({"path": p, "why": w})).collect();
        println!("{}", json!({"uncovered": rows, "stale_python": st, "system_python": sys, "by_hand": by_hand}));
        return Ok(true);
    }
    if hits.is_empty() {
        println!("Every install has a plugin that updates it, or is marked as known.");
    } else {
        println!("Not updated by any plugin:");
        for h in &hits {
            println!("  - {}  ({})", h.name, h.why);
        }
        println!(
            "Find where they come from: penjing scan. Or mark one as updated by hand: penjing coverage --known NAME"
        );
    }
    if !by_hand.is_empty() {
        println!(
            "\nYou update these by hand (penjing coverage --forget NAME names one again):\n  {}",
            by_hand.join(", ")
        );
    }
    if !stale.is_empty() {
        println!(
            "\nPython environments left on an old Python (system Python is now {}); their packages do not load:",
            sys.unwrap_or_default()
        );
        for (p, w) in &stale {
            println!("  - {p}  ({w})");
        }
        println!(
            "Rebuild a venv on uv's Python: uv venv --clear --python <old version>, then reinstall. A pip --user tool: uv tool install <name>."
        );
    }
    Ok(true)
}
