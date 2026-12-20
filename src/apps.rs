//! The built-in `github-release` plugin: apps with no repo behind them, one manifest each
//! (APPS.md). Runs as `penjing plugin-github-release <subcommand>` and answers PLUGINS.md.

use serde::Deserialize;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Deserialize)]
struct Manifest {
    /// From the built-in catalogue (the checkout's apps/, /usr/share/penjing/apps), not one the user added.
    #[serde(skip)]
    builtin: bool,
    id: String,
    name: String,
    source: Source,
    install: Install,
    #[serde(default)]
    process: Vec<String>,
    /// The app's own page, for "More info" (a GitHub source gives one by itself).
    homepage: Option<String>,
    /// Also open if `pgrep -f` finds one of these anywhere in a command line (a helper process).
    #[serde(default)]
    process_match: Vec<String>,
    /// A process whose command line has one of these is not "open" (Maia's --portal helper).
    #[serde(default)]
    process_ignore: Vec<String>,
}

#[derive(Deserialize)]
struct Source {
    /// "owner/repo" on GitHub.
    github: Option<String>,
    /// The asset whose name ends with this.
    asset: Option<String>,
    /// Also count prereleases whose tag has "-<pre>." (nightly). The newest version wins.
    pre: Option<String>,
    /// Or a vendor feed: its URL and its format ("electron": electron-updater's latest-linux.yml).
    feed: Option<String>,
    format: Option<String>,
    /// feed: the file in the feed whose name ends with this.
    file: Option<String>,
    /// json: JSON pointers into the feed, and the download URL with {pointer} placeholders.
    version: Option<String>,
    url: Option<String>,
    /// json: pointer to a SHA-256, or else a response header of the download that gives its size.
    sha256: Option<String>,
    size_header: Option<String>,
    /// apt: the package name, the architecture (amd64), and the signing key with its fingerprint.
    package: Option<String>,
    arch: Option<String>,
    /// apt: the distribution under dists/ (default "stable").
    dist: Option<String>,
    key_url: Option<String>,
    key_fingerprint: Option<String>,
    /// Or an updater command that answers `--check` with "installed:" and "newest:" lines.
    updater: Option<String>,
}

#[derive(Deserialize)]
struct Install {
    /// "appimage", "flatpak-bundle", or "updater".
    kind: String,
    /// appimage: where the file goes.
    path: Option<String>,
    /// appimage: the file that holds the installed tag.
    version_file: Option<String>,
    /// appimage: a command name linked in ~/.local/bin.
    link: Option<String>,
    /// flatpak-bundle: the app ID.
    flatpak: Option<String>,
    /// tar: files to copy from the old install into the new one (an icon the menu entry points at).
    #[serde(default)]
    keep: Vec<String>,
    /// deb-unpack, tar: the folder inside the archive to install at `path` (usr/lib/claude-desktop).
    from: Option<String>,
    /// deb-unpack: the program inside `path` that `link` points to.
    exec: Option<String>,
    /// Names the program had in older versions. Each becomes a link to `exec` in the new install, so a launcher
    /// or a ~/.local/bin link made for the old name keeps working (Antigravity 2.42.0 renamed `antigravity`
    /// to `antigravity-app`, 18.12.2026).
    #[serde(default)]
    old_exec: Vec<String>,
    /// The version from an Electron app.asar (its package.json), e.g. "~/.local/share/x/resources/app.asar".
    version_asar: Option<String>,
    /// rpm: the package name, for the installed version.
    rpm: Option<String>,
    /// deb: the package name (Ubuntu, Debian), for the installed version.
    deb: Option<String>,
    /// binary: prints the installed version; the last word counts (`maia -V` -> "maia 0.7.0").
    version_cmd: Option<String>,
}

struct Release {
    tag: String,
    url: String,
    hash: Hash,
}

/// What the source publishes about the file. No hash, no install.
enum Hash {
    Sha256Hex(String),
    Sha512B64(String),
    /// The vendor publishes no hash, only the size. Weaker; the user is told.
    Size(u64),
    None,
}

pub(crate) fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default()
}

fn expand(p: &str) -> PathBuf {
    match p.strip_prefix("~/") {
        Some(rest) => home().join(rest),
        None => PathBuf::from(p),
    }
}

/// penjing's state folder for this plugin: PENJING_STATE (set by penjing), else ~/.local/state/penjing/github-release.
/// Never /tmp, where another user can guess the path and get there first (review 16.11.2026).
fn state_dir() -> PathBuf {
    std::env::var_os("PENJING_STATE")
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".local/state/penjing/github-release"))
}

/// A new folder only this user can enter, mkdtemp-style: made fresh (an existing one is never reused)
/// under `parent`, with an unguessable name and mode 700.
pub(crate) fn private_dir(parent: &Path, prefix: &str) -> Result<PathBuf, String> {
    use std::hash::{BuildHasher, Hasher};
    use std::os::unix::fs::DirBuilderExt;
    std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    for _ in 0..16 {
        // RandomState is seeded from the OS's random source: good enough for a name nobody can guess.
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos()));
        let p = parent.join(format!("{prefix}{:016x}", h.finish()));
        match std::fs::DirBuilder::new().mode(0o700).create(&p) {
            Ok(()) => return Ok(p),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("{}: {e}", p.display())),
        }
    }
    Err(format!("could not make a private folder in {}", parent.display()))
}

fn search_path() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::env::var("PENJING_APPS_PATH")
        .map(|s| s.split(':').filter(|x| !x.is_empty()).map(PathBuf::from).collect())
        .unwrap_or_default();
    let cfg = crate::paths::config_home().unwrap_or_else(|| home().join(".config"));
    v.push(cfg.join("penjing/apps"));
    v.extend(catalogue_dirs());
    v
}

/// Ubuntu, Debian and their family: .deb is the system's own package format there, .rpm elsewhere.
fn apt_system() -> bool {
    run_text("sh", &["-c", "command -v apt-get"]).is_some()
}

/// An installed .deb's upstream version: "1:15.1.0-1ubuntu2" -> "15.1.0". The epoch and the Debian revision
/// (after the last "-") would read as a pre-release when compared with a release tag.
fn deb_version(pkg: &str) -> Option<String> {
    let v = run_text("dpkg-query", &["-W", "-f", "${Version}", pkg])?;
    let v = v.trim();
    let v = v.split_once(':').map_or(v, |x| x.1);
    let v = v.rsplit_once('-').map_or(v, |x| x.0);
    (!v.is_empty()).then(|| v.to_string())
}

/// The built-in catalogue: manifests that ship with penjing. They apply only to apps already on this machine,
/// so a new user is never sent apps they did not choose (safety review and phase 5e, 16.11.2026).
fn catalogue_dirs() -> Vec<PathBuf> {
    crate::paths::under("apps")
}

/// Whether the app a manifest describes is on this machine: generous, so an installed app whose version
/// cannot be read still counts.
fn present(m: &Manifest) -> bool {
    installed(m).is_some()
        || m.install.path.as_deref().is_some_and(|p| expand(p).exists())
        || m.install.rpm.as_deref().is_some_and(|r| run_text("rpm", &["-q", r]).is_some())
        || m.install.deb.as_deref().is_some_and(|d| deb_version(d).is_some())
        || m.install.flatpak.as_deref().is_some_and(|f| run_text("flatpak", &["info", f]).is_some())
}

/// What a manifest may name, whoever wrote it (a draft, a snapshot from another computer, the user): a command is one
/// plain name, and a path inside the download or the install stays inside it. `stage.join("/home/u/Documents")` is
/// that folder itself, and installing would have moved it away (review 20.12.2026).
fn names_ok(m: &Manifest) -> Result<(), String> {
    let i = &m.install;
    for n in i.link.iter() {
        if !one_name(n) {
            return Err(format!("link \"{n}\" must be one plain name, without /"));
        }
    }
    let inside = |p: &str| {
        !p.is_empty()
            && Path::new(p)
                .components()
                .all(|c| matches!(c, std::path::Component::Normal(_) | std::path::Component::CurDir))
    };
    for (what, p) in i
        .from
        .iter()
        .map(|p| ("from", p))
        .chain(i.exec.iter().map(|p| ("exec", p)))
        .chain(i.keep.iter().map(|p| ("keep", p)))
    {
        if !inside(p) {
            return Err(format!("{what} \"{p}\" must be a path inside the app, without .. or a / at the start"));
        }
    }
    for (what, p) in i.path.iter().map(|p| ("path", p)).chain(i.version_file.iter().map(|p| ("version_file", p))) {
        let p = expand(p);
        if !p.is_absolute() || p.components().any(|c| c == std::path::Component::ParentDir) {
            return Err(format!("{what} \"{}\" must be a full path (~/...), without ..", p.display()));
        }
    }
    Ok(())
}

/// One file name: nothing that leads to another folder.
fn one_name(n: &str) -> bool {
    !n.is_empty() && n != "." && n != ".." && !n.contains('/')
}

fn manifests() -> Vec<Manifest> {
    let mut out: Vec<Manifest> = vec![];
    let catalogue = catalogue_dirs();
    for dir in search_path() {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        let mut files: Vec<PathBuf> =
            rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "toml")).collect();
        files.sort();
        for f in files {
            match std::fs::read_to_string(&f)
                .map_err(|e| e.to_string())
                .and_then(|t| toml::from_str::<Manifest>(&t).map_err(|e| e.to_string()))
                .and_then(|m| names_ok(&m).map(|()| m))
            {
                Ok(mut m) if !out.iter().any(|o| o.id == m.id) => {
                    m.builtin = catalogue.contains(&dir);
                    if !m.builtin || present(&m) {
                        out.push(m);
                    }
                }
                Ok(_) => {}
                Err(e) => eprintln!("github-release: skipped {}: {e}", f.display()),
            }
        }
    }
    out
}

/// Semver order: 1.0.3-nightly.1 < 1.0.3 < 1.0.4-nightly.1.
/// None for a tag that is not a version.
type Key = (Vec<u64>, u8, Vec<(u8, u64, String)>);
fn key(tag: &str) -> Option<Key> {
    let t = tag.trim().trim_start_matches('v');
    let (core, pre) = match t.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (t, None),
    };
    let n: Vec<u64> = core.split('.').map(|x| x.parse().ok()).collect::<Option<_>>()?;
    if !(2..=4).contains(&n.len()) {
        return None;
    }
    let mut n = n;
    n.resize(4, 0); // 1.0 == 1.0.0
    let Some(pre) = pre else { return Some((n, 1, vec![])) };
    let ids = pre
        .split('.')
        .map(|p| match p.parse::<u64>() {
            Ok(x) => (0, x, String::new()),
            Err(_) => (1, 0, p.to_string()),
        })
        .collect();
    Some((n, 0, ids))
}

/// How `a` compares with `b`: None when the order is not known (a tag that is not a version, such as
/// "android-beta-93"). Equal text is always Equal.
fn order(a: &str, b: &str) -> Option<std::cmp::Ordering> {
    if a.trim().trim_start_matches('v') == b.trim().trim_start_matches('v') {
        return Some(std::cmp::Ordering::Equal);
    }
    Some(key(a)?.cmp(&key(b)?))
}

/// The address check's proxy (netguard.rs), once a suggestion's link is being looked at in this process.
static GUARD: std::sync::OnceLock<String> = std::sync::OnceLock::new();

/// From now on, every curl of this process goes through the address check: for a link an agent chose.
pub(crate) fn guard_network(proxy: String) {
    let _ = GUARD.set(proxy);
}

/// Every curl here speaks https only, also after a redirect: a plain-http hop could swap the file.
pub(crate) fn cmd(prog: &str) -> Command {
    let mut c = Command::new(prog);
    if prog == "curl" {
        if let Some(p) = GUARD.get() {
            // -q first: no ~/.curlrc, which could name another proxy or none. An empty --noproxy overrides
            // NO_PROXY, which would let a matching host go around the check. A page or feed over 5 MB is not one.
            c.args(["-q", "--proxy", p, "--noproxy", "", "--max-filesize", "5M"])
                .env_remove("NO_PROXY")
                .env_remove("no_proxy");
        }
        // -g: a link is one address. Without it, curl reads [1-1000] or {a,b} in a link as many addresses.
        c.args(["-g", "--proto", "=https", "--proto-redir", "=https"]);
    }
    // Their output is read by its English words ("signatures OK", "Version:"). As a plugin this process has that
    // already (plugin.rs); `penjing add` and Save run here with the user's own language.
    c.env("LC_ALL", "C.UTF-8").env_remove("LANGUAGE");
    c
}

pub(crate) fn run_text(prog: &str, args: &[&str]) -> Option<String> {
    let o = cmd(prog).args(args).stderr(Stdio::null()).output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).into_owned())
}

/// An address from a feed, a page or a template, before it goes to curl: https, and nothing curl could read as an
/// option or as more than one address.
fn plain_url(url: &str) -> Result<(), String> {
    if url.starts_with("https://") && !url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Ok(());
    }
    Err(format!(
        "the source gave no https:// address to download from: {:?}",
        url.chars().take(200).collect::<String>()
    ))
}

/// The newest release that has the asset; stable always counts, prereleases only for `pre`.
fn newest(m: &Manifest) -> Result<Release, String> {
    let r = newest_of(m)?;
    plain_url(&r.url)?;
    Ok(r)
}

fn newest_of(m: &Manifest) -> Result<Release, String> {
    match (m.source.github.is_some(), m.source.format.as_deref()) {
        (true, _) => newest_github(m),
        (false, Some("electron")) => newest_electron(m),
        (false, Some("apt")) => newest_apt(m),
        (false, Some("json")) => newest_json(m),
        (false, Some("redirect")) => newest_redirect(m),
        (false, Some("page")) => newest_page(m),
        (false, f) => Err(format!("no source.github, and no known source.format ({f:?})")),
    }
}

/// electron-updater's latest-linux.yml: `version:`, then `files:` with `- url:` and `sha512:`.
/// Read line by line: the format is flat, and a YAML library would be a dependency for 20 lines.
fn newest_electron(m: &Manifest) -> Result<Release, String> {
    let feed = m.source.feed.as_deref().ok_or("no source.feed")?;
    let suffix = m.source.file.as_deref().ok_or("no source.file")?;
    let body = run_text("curl", &["-fsSL", "-m", "30", "--", feed]).ok_or_else(|| format!("could not read {feed}"))?;
    let (mut version, mut files) = (None, vec![]);
    let mut cur: Option<(String, Option<String>)> = None;
    for line in body.lines() {
        let t = line.trim();
        if let Some(v) = line.strip_prefix("version:") {
            version = Some(v.trim().trim_matches(['"', '\'']).to_string());
        } else if let Some(u) = t.strip_prefix("- url:") {
            if let Some(c) = cur.take() {
                files.push(c);
            }
            cur = Some((u.trim().to_string(), None));
        } else if let (Some(h), Some(c)) = (t.strip_prefix("sha512:"), cur.as_mut()) {
            c.1 = Some(h.trim().to_string());
        } else if !line.starts_with(' ')
            && !t.starts_with('-')
            && let Some(c) = cur.take()
        {
            files.push(c);
        }
    }
    files.extend(cur);
    let version = version.ok_or_else(|| format!("{feed}: no version line"))?;
    let (url, sha) = files
        .into_iter()
        .find(|(u, _)| u.ends_with(suffix))
        .ok_or_else(|| format!("{feed}: no file ending in {suffix}"))?;
    let url =
        if url.starts_with("http") { url } else { format!("{}/{url}", feed.rsplit_once('/').map_or(feed, |x| x.0)) };
    Ok(Release { tag: version, url, hash: sha.map_or(Hash::None, Hash::Sha512B64) })
}

/// A vendor's own JSON: the version and the download URL come from JSON pointers in the manifest.
fn newest_json(m: &Manifest) -> Result<Release, String> {
    let s = &m.source;
    let feed = s.feed.as_deref().ok_or("no source.feed")?;
    let body = run_text("curl", &["-fsSL", "-m", "30", "--", feed]).ok_or_else(|| format!("could not read {feed}"))?;
    let j: Value = serde_json::from_str(&body).map_err(|e| format!("{feed}: {e}"))?;
    let at = |ptr: &str| -> Result<String, String> {
        match j.pointer(ptr) {
            Some(Value::String(x)) => Ok(x.clone()),
            Some(Value::Number(n)) => Ok(n.to_string()),
            _ => Err(format!("{feed}: nothing at {ptr}")),
        }
    };
    let version = at(s.version.as_deref().ok_or("no source.version pointer")?)?;
    let url = fill_url(s.url.as_deref().ok_or("no source.url template")?, &at)?;
    plain_url(&url)?;
    let hash = if let Some(p) = &s.sha256 {
        Hash::Sha256Hex(at(p)?)
    } else if let Some(h) = &s.size_header {
        let head = run_text("curl", &["-fsSI", "-m", "30", "--", &url])
            .ok_or_else(|| format!("could not read the headers of {url}"))?;
        let n = head
            .lines()
            .find_map(|l| {
                l.split_once(':').filter(|(k, _)| k.trim().eq_ignore_ascii_case(h)).map(|(_, v)| v.trim().to_string())
            })
            .and_then(|v| v.parse().ok())
            .ok_or_else(|| format!("{url}: no {h} header"))?;
        Hash::Size(n)
    } else {
        Hash::None
    };
    Ok(Release { tag: version, url, hash })
}

/// Each {pointer} in the URL template, filled with the feed's value. A value is part of the address the manifest
/// names, so it may not climb out of the template's folder ("../../other-bucket/x").
fn fill_url(template: &str, at: &dyn Fn(&str) -> Result<String, String>) -> Result<String, String> {
    let mut url = String::new();
    let mut rest = template;
    while let Some(i) = rest.find('{') {
        let j = rest[i..].find('}').ok_or("unclosed { in source.url")? + i;
        url.push_str(&rest[..i]);
        let v = at(&rest[i + 1..j])?;
        // %2e is a dot to curl too.
        if v.to_lowercase().replace("%2e", ".").split(['/', '\\']).any(|p| p == "..") {
            return Err(format!("the feed's value for the download address climbs out of its folder: {v:?}"));
        }
        url.push_str(&v);
        rest = &rest[j + 1..];
    }
    url.push_str(rest);
    Ok(url)
}

/// Where a version number sits in a text: "windscribe_2.25.8_amd64" -> the bytes of "2.25.8".
/// At least one dot; digits glued to letters (x86_64, amd64, dl2) do not count.
fn find_version(s: &str) -> Option<(usize, usize)> {
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let starts = b[i].is_ascii_digit()
            && (i == 0
                || !b[i - 1].is_ascii_alphanumeric()
                || (b[i - 1] == b'v' && (i < 2 || !b[i - 2].is_ascii_alphanumeric())));
        if !starts {
            i += 1;
            continue;
        }
        let (mut j, mut dots) = (i, 0);
        while j < b.len() && (b[j].is_ascii_digit() || (b[j] == b'.' && j + 1 < b.len() && b[j + 1].is_ascii_digit())) {
            dots += usize::from(b[j] == b'.');
            j += 1;
        }
        if dots > 0 {
            return Some((i, j));
        }
        i = j.max(i + 1);
    }
    None
}

/// The version in a download URL: in the file name if it has one (windscribe_2.25.8_amd64.rpm),
/// else in the path (discord .../1.0.169/Discord.tar.gz).
pub fn version_in_url(url: &str) -> Option<String> {
    let path = url.split(['?', '#']).next().unwrap_or(url);
    let file = path.rsplit('/').next().unwrap_or(path);
    find_version(file).map(|(a, b)| file[a..b].to_string()).or_else(|| {
        let p = path.split_once("://").map_or(path, |x| x.1);
        let p = p.split_once('/').map_or("", |x| x.1); // not the host name
        let mut last = None;
        let mut off = 0;
        while let Some((a, b)) = find_version(&p[off..]) {
            last = Some(p[off + a..off + b].to_string());
            off += b;
        }
        last
    })
}

/// A "latest" link that redirects to the newest file (Discord, Zoom). The version is read from
/// where it lands; the size from the headers is the only check the vendor offers.
fn newest_redirect(m: &Manifest) -> Result<Release, String> {
    let link = m.source.feed.as_deref().ok_or("no source.feed")?;
    let (url, size) = follow(link)?;
    let tag = version_in_url(&url).ok_or_else(|| format!("{link} leads to {url}, which has no version in it"))?;
    Ok(Release { tag, url, hash: size.map_or(Hash::None, Hash::Size) })
}

/// Follow redirects with HEAD requests: (the final URL, its Content-Length).
fn follow(link: &str) -> Result<(String, Option<u64>), String> {
    let out =
        run_text("curl", &["-fsSIL", "-m", "30", "-A", "Mozilla/5.0", "-w", "\nURL:%{url_effective}", "--", link])
            .ok_or_else(|| format!("could not reach {link}"))?;
    let url =
        out.lines().rev().find_map(|l| l.strip_prefix("URL:")).ok_or("curl gave no final URL")?.trim().to_string();
    let size = out
        .lines()
        .filter_map(|l| {
            l.split_once(':')
                .filter(|(k, _)| k.trim().eq_ignore_ascii_case("content-length"))
                .map(|(_, v)| v.trim().to_string())
        })
        .next_back()
        .and_then(|v| v.parse().ok())
        .filter(|n| *n > 1000); // a redirect page, not the file
    Ok((url, size))
}

/// A download page that lists the files: the newest link matching `file`, e.g.
/// "windscribe_{version}_amd64_fedora.rpm". Pages that build their links with JavaScript show none.
fn newest_page(m: &Manifest) -> Result<Release, String> {
    let page = m.source.feed.as_deref().ok_or("no source.feed")?;
    let pat = m.source.file.as_deref().ok_or("no source.file pattern")?;
    let html = run_text("curl", &["-fsSL", "-m", "30", "-A", "Mozilla/5.0", "--", page])
        .ok_or_else(|| format!("could not read {page}"))?;
    let (url, tag) = page_links(&html, pat, page)
        .into_iter()
        .max_by(|a, b| key(&a.1).cmp(&key(&b.1)))
        .ok_or_else(|| format!("{page}: no link matches {pat}"))?;
    let (_, size) = follow(&url)?;
    Ok(Release { tag, url, hash: size.map_or(Hash::None, Hash::Size) })
}

/// Every link in `html` that matches `pat` ("name_{version}_amd64.rpm"): (absolute URL, version).
fn page_links(html: &str, pat: &str, page: &str) -> Vec<(String, String)> {
    let Some((pre, post)) = pat.split_once("{version}") else { return vec![] };
    if pre.is_empty() {
        return vec![];
    }
    let mut out = vec![];
    let mut off = 0;
    while let Some(i) = html[off..].find(pre) {
        let v0 = off + i + pre.len();
        let v1 = v0 + html[v0..].bytes().take_while(|c| c.is_ascii_digit() || *c == b'.').count();
        off = v0;
        let ver = html[v0..v1].trim_end_matches('.');
        if ver.is_empty() || !html[v0 + ver.len()..].starts_with(post) {
            continue;
        }
        let end = v0 + ver.len() + post.len();
        let start = html[..off - pre.len()].rfind(['"', '\'', '(', '>', ' ', '=', '\n']).map_or(0, |x| x + 1);
        let link = &html[start..end];
        let abs = if link.starts_with("http") {
            link.to_string()
        } else if let Some(r) = link.strip_prefix("//") {
            format!("https://{r}")
        } else if link.starts_with('/') {
            let origin: String = page.splitn(4, '/').take(3).collect::<Vec<_>>().join("/");
            format!("{origin}{link}")
        } else {
            format!("{}/{link}", page.rsplit_once('/').map_or(page, |x| x.0))
        };
        if !out.iter().any(|(u, _)| *u == abs) {
            out.push((abs, ver.to_string()));
        }
    }
    out
}

/// An apt repository, checked the whole chain down: the key has the published fingerprint, it signed
/// InRelease (or Release, with its signature in Release.gpg, as apt also accepts), Release holds the hash of
/// Packages, and Packages holds the hash of the .deb.
fn newest_apt(m: &Manifest) -> Result<Release, String> {
    let s = &m.source;
    let repo = s.feed.as_deref().ok_or("no source.feed")?.trim_end_matches('/');
    let pkg = s.package.as_deref().ok_or("no source.package")?;
    let arch = s.arch.as_deref().unwrap_or("amd64");
    let dist = s.dist.as_deref().unwrap_or("stable");
    let want_fpr = s.key_fingerprint.as_deref().ok_or("no source.key_fingerprint")?.replace(' ', "");
    let work = private_dir(&state_dir(), &format!("apt-{}-", m.id))?;
    let gnupg = work.join("gnupg"); // never touch ~/.gnupg
    {
        use std::os::unix::fs::DirBuilderExt;
        if let Err(e) = std::fs::DirBuilder::new().mode(0o700).create(&gnupg) {
            let _ = std::fs::remove_dir_all(&work);
            return Err(format!("{}: {e}", gnupg.display()));
        }
    }
    let result = (|| {
        let w = |f: &str| work.join(f).to_string_lossy().into_owned();
        sh_quiet(
            "curl",
            &["-fsSL", "-m", "30", "-o", &w("key.asc"), s.key_url.as_deref().ok_or("no source.key_url")?],
        )?;
        let show = Command::new("gpg")
            .args(["--batch", "--quiet", "--show-keys", "--with-colons", &w("key.asc")])
            .env("GNUPGHOME", &gnupg)
            .stderr(Stdio::null())
            .output()
            .map_err(|e| format!("gpg: {e}"))?;
        let shown = String::from_utf8_lossy(&show.stdout);
        // The whole file becomes the keyring gpgv trusts, so it must hold exactly one key: the pinned one.
        // A second key would also be trusted, and a hacked server could sign with it (review 16.11.2026).
        let keys = shown.lines().filter(|l| l.starts_with("pub:")).count();
        if keys != 1 {
            return Err(format!("the signing key file holds {keys} keys, expected exactly 1 ({want_fpr}). Stopping."));
        }
        let fpr =
            shown.lines().find_map(|l| l.strip_prefix("fpr:").map(|r| r.split(':').nth(8).unwrap_or("").to_string()));
        if fpr.as_deref() != Some(want_fpr.as_str()) {
            return Err(format!("signing key fingerprint is {fpr:?}, expected {want_fpr}. Stopping."));
        }
        gpg(&gnupg, &["--batch", "--quiet", "--yes", "--dearmor", "-o", &w("key.gpg"), &w("key.asc")])?;
        // InRelease is Release with the signature inside. A repository may publish only Release and Release.gpg
        // (Claude Desktop's since 12.2026); apt takes either. Only a missing InRelease falls back: one that is there
        // and fails its signature stops.
        let inline =
            sh_quiet("curl", &["-fsSL", "-m", "30", "-o", &w("InRelease"), &format!("{repo}/dists/{dist}/InRelease")])
                .is_ok();
        let mut gpgv = Command::new("gpgv");
        gpgv.args(["--keyring", &w("key.gpg")]).env("GNUPGHOME", &gnupg).stdout(Stdio::null()).stderr(Stdio::null());
        if inline {
            gpgv.args(["--output", &w("Release"), &w("InRelease")]);
        } else {
            sh_quiet("curl", &["-fsSL", "-m", "30", "-o", &w("Release"), &format!("{repo}/dists/{dist}/Release")])
                .map_err(|_| format!("the repository has neither InRelease nor Release at {repo}/dists/{dist}/"))?;
            sh_quiet(
                "curl",
                &["-fsSL", "-m", "30", "-o", &w("Release.gpg"), &format!("{repo}/dists/{dist}/Release.gpg")],
            )
            .map_err(|_| "the repository's Release has no signature (Release.gpg). Stopping.".to_string())?;
            gpgv.args([&w("Release.gpg"), &w("Release")]);
        }
        let mut good = gpgv.status().map_err(|e| format!("gpgv: {e}"))?.success();
        if !good && inline {
            // 18.12.2026: Claude Desktop's InRelease carried a bad signature (signed as binary data, not as text),
            // while its Release with Release.gpg, signed by the same pinned key, was good. Only that pair is read on.
            let _ = std::fs::remove_file(w("Release"));
            let pair =
                sh_quiet("curl", &["-fsSL", "-m", "30", "-o", &w("Release"), &format!("{repo}/dists/{dist}/Release")])
                    .is_ok()
                    && sh_quiet(
                        "curl",
                        &["-fsSL", "-m", "30", "-o", &w("Release.gpg"), &format!("{repo}/dists/{dist}/Release.gpg")],
                    )
                    .is_ok();
            good = pair
                && Command::new("gpgv")
                    .args(["--keyring", &w("key.gpg"), &w("Release.gpg"), &w("Release")])
                    .env("GNUPGHOME", &gnupg)
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status()
                    .is_ok_and(|s| s.success());
            if good {
                eprintln!(
                    "Note: {}'s InRelease has a bad signature; its Release and Release.gpg are signed by the pinned key, so those are used.",
                    m.name
                );
            }
        }
        if !good {
            let f = if inline { "InRelease" } else { "Release" };
            return Err(format!("{f} is not signed by the pinned key. Stopping."));
        }
        let release = std::fs::read_to_string(w("Release")).map_err(|e| e.to_string())?;
        let index = format!("main/binary-{arch}/Packages");
        let mut in_sha = false;
        let mut pk_sha = None;
        for l in release.lines() {
            if l.starts_with("SHA256:") {
                in_sha = true;
            } else if !l.starts_with(' ') {
                in_sha = false;
            } else if in_sha {
                let f: Vec<&str> = l.split_whitespace().collect();
                if f.len() == 3 && f[2] == index {
                    pk_sha = Some(f[0].to_string());
                }
            }
        }
        let pk_sha = pk_sha.ok_or("no SHA256 for the Packages index in Release")?;
        sh_quiet("curl", &["-fsSL", "-m", "30", "-o", &w("Packages"), &format!("{repo}/dists/{dist}/{index}")])?;
        if !verify(&work.join("Packages"), &Hash::Sha256Hex(pk_sha))? {
            return Err("Packages index hash mismatch. Stopping.".into());
        }
        let packages = std::fs::read_to_string(w("Packages")).map_err(|e| e.to_string())?;
        let mut best: Option<Release> = None;
        for stanza in packages.split("\n\n") {
            let field = |k: &str| stanza.lines().find_map(|l| l.strip_prefix(k).map(|v| v.trim().to_string()));
            if field("Package:").as_deref() != Some(pkg) {
                continue;
            }
            let (Some(v), Some(f), Some(h)) = (field("Version:"), field("Filename:"), field("SHA256:")) else {
                continue;
            };
            let r = Release { tag: v, url: format!("{repo}/{f}"), hash: Hash::Sha256Hex(h) };
            // The highest version penjing can order wins. One it cannot order (an epoch "1:2.3", "~rc") never
            // beats one it can; among only such, the last listed wins, as the repository's newest is usually last.
            let better = match (best.as_ref(), key(&r.tag)) {
                (None, _) => true,
                (Some(b), Some(k)) => key(&b.tag).is_none_or(|bk| k > bk),
                (Some(b), None) => key(&b.tag).is_none(),
            };
            if better {
                best = Some(r);
            }
        }
        best.ok_or_else(|| format!("{pkg} is not in {repo}"))
    })();
    let _ = std::fs::remove_dir_all(&work);
    result
}

fn gpg(home: &Path, args: &[&str]) -> Result<(), String> {
    let st = Command::new("gpg")
        .args(args)
        .env("GNUPGHOME", home)
        .stderr(Stdio::null())
        .status()
        .map_err(|e| format!("gpg: {e}"))?;
    st.success().then_some(()).ok_or_else(|| format!("gpg {} failed", args.join(" ")))
}

fn sh_quiet(prog: &str, args: &[&str]) -> Result<(), String> {
    let st = cmd(prog)
        .args(args)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|e| format!("{prog}: {e}"))?;
    if st.success() {
        return Ok(());
    }
    // A download in plain words: which address, and whether the server answered.
    if prog == "curl"
        && let Some(url) = args.iter().rev().find(|a| a.starts_with("https://") || a.starts_with("http://"))
    {
        return Err(format!("could not download {url}: {}", curl_why(st.code())));
    }
    Err(format!("{prog} {} exited with {st}", args.join(" ")))
}

/// curl's exit code in plain words.
fn curl_why(code: Option<i32>) -> &'static str {
    match code {
        Some(22) => "the server answered with an error; the file may have moved",
        Some(5 | 6) => "the name could not be looked up; check the connection",
        Some(7) => "no connection to the server",
        Some(28) => "the server did not answer in time",
        Some(35 | 51 | 58 | 60) => "the secure connection failed",
        _ => "the download failed",
    }
}

/// The version in an Electron app.asar: a 16-byte header, a JSON index, then the files.
fn asar_version(path: &Path) -> Option<String> {
    asar_package(path)?["version"].as_str().map(String::from)
}

/// Far above any real app's: VS Code's index is about 3 MB.
const ASAR_INDEX_MAX: usize = 64 << 20;
const ASAR_PACKAGE_MAX: usize = 4 << 20;

/// The package.json in an app.asar.
fn asar_package(path: &Path) -> Option<Value> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(path).ok()?;
    let mut head = [0u8; 16];
    f.read_exact(&mut head).ok()?;
    let jlen = u32::from_le_bytes(head[12..16].try_into().ok()?) as usize;
    // Sizes from the file itself: a damaged one may not ask for gigabytes of memory.
    if jlen > ASAR_INDEX_MAX {
        return None;
    }
    let mut index = vec![0u8; jlen];
    f.read_exact(&mut index).ok()?;
    let index: Value = serde_json::from_slice(&index).ok()?;
    let base = 16 + jlen;
    let base = base + (4 - base % 4) % 4;
    let node = &index["files"]["package.json"];
    let off: u64 = node["offset"].as_str()?.parse().ok()?;
    let size = usize::try_from(node["size"].as_u64()?).ok().filter(|s| *s <= ASAR_PACKAGE_MAX)?;
    f.seek(SeekFrom::Start((base as u64).checked_add(off)?)).ok()?;
    let mut pj = vec![0u8; size];
    f.read_exact(&mut pj).ok()?;
    serde_json::from_slice(&pj).ok()
}

/// The name an Electron app's windows carry (Wayland app ID, X11 class), by Electron's own rule: package.json's
/// `desktopName` without ".desktop", else `productName`, else `name`. None for any other app. The desktop matches
/// a running window to its menu entry by it; without a match the dock shows the app a second time, with a plain icon
/// (Antigravity 2.42.0 set desktopName "antigravity-app.desktop", 19.12.2026).
fn window_name(program: &Path) -> Option<String> {
    let pj = asar_package(&program.parent()?.join("resources/app.asar"))?;
    let text = |k: &str| pj[k].as_str().map(str::trim).filter(|v| !v.is_empty());
    let name = text("desktopName")
        .map(|d| d.strip_suffix(".desktop").unwrap_or(d))
        .or_else(|| text("productName"))
        .or_else(|| text("name"))?;
    // It goes into a desktop entry and a sentence: one plain line, or nothing.
    (!name.is_empty() && name.len() <= 200 && !name.contains(|c: char| c.is_control() || c == '\\'))
        .then(|| name.to_string())
}

fn newest_github(m: &Manifest) -> Result<Release, String> {
    let repo = m.source.github.as_deref().ok_or("no source.github")?;
    let suffix = m.source.asset.as_deref().ok_or("no source.asset")?;
    let url = format!("https://api.github.com/repos/{repo}/releases?per_page=50");
    let body = gh_api(&url).ok_or_else(|| gh_failed(&url))?;
    let releases: Vec<Value> = serde_json::from_str(&body).map_err(|e| format!("{url}: {e}"))?;
    let mut best: Option<Release> = None;
    for r in &releases {
        let tag = r["tag_name"].as_str().unwrap_or("");
        if r["draft"] == json!(true) || key(tag).is_none() {
            continue;
        }
        if tag.trim_start_matches('v').contains('-')
            && !m.source.pre.as_ref().is_some_and(|p| tag.contains(&format!("-{p}.")))
        {
            continue;
        }
        // "{version}" in the asset: the whole name must match ("windscribe_{version}_amd64_fedora.rpm" is not
        // "windscribe-cli_..."). Without it: the end of the name, as older manifests have it.
        let exact = suffix.replace("{version}", tag.trim_start_matches('v'));
        let fits = |n: &str| if suffix.contains("{version}") { n == exact } else { n.ends_with(suffix) };
        let Some(a) = r["assets"].as_array().into_iter().flatten().find(|a| a["name"].as_str().is_some_and(fits))
        else {
            continue;
        };
        if best.as_ref().is_none_or(|b| key(tag) > key(&b.tag)) {
            best = Some(Release {
                tag: tag.to_string(),
                url: a["browser_download_url"].as_str().unwrap_or("").to_string(),
                hash: match a["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")) {
                    Some(h) => Hash::Sha256Hex(h.to_string()),
                    None => Hash::None,
                },
            });
        }
    }
    best.ok_or_else(|| format!("{repo}: no release has an asset ending in {suffix}"))
}

fn installed(m: &Manifest) -> Option<String> {
    if let Some(a) = &m.install.version_asar {
        return asar_version(&expand(a));
    }
    // A file penjing writes after each install: AppImages, and tars or binaries with no version inside.
    if let Some(vf) = &m.install.version_file {
        return std::fs::read_to_string(expand(vf)).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    }
    // A command that prints the version, last word counts: binaries, and updater apps whose updater prints none.
    if let Some(vc) = &m.install.version_cmd {
        let mut p = vc.split_whitespace().map(|a| expand(a).to_string_lossy().into_owned());
        let prog = p.next()?;
        let args: Vec<String> = p.collect();
        return run_text(&prog, &args.iter().map(String::as_str).collect::<Vec<_>>())?
            .split_whitespace()
            .last()
            .map(String::from);
    }
    match m.install.kind.as_str() {
        "rpm" => run_text("rpm", &["-q", "--qf", "%{VERSION}", m.install.rpm.as_deref()?]).filter(|v| !v.is_empty()),
        "deb" => deb_version(m.install.deb.as_deref()?),
        "flatpak-bundle" => {
            // The user's own install first: penjing installs bundles there (see update_one).
            let id = m.install.flatpak.as_deref()?;
            let info = run_text("flatpak", &["info", "--user", id])
                .or_else(|| run_text("flatpak", &["info", "--system", id]))?;
            info.lines().find_map(|l| l.trim().strip_prefix("Version:").map(|v| v.trim().to_string()))
        }
        _ => None,
    }
}

/// An updater's `--check`: (installed, newest, update available).
fn updater_check(cmd: &str) -> Result<(Option<String>, Option<String>, bool), String> {
    let mut parts = cmd.split_whitespace();
    let prog = parts.next().ok_or("empty source.updater")?;
    let mut args: Vec<&str> = parts.collect();
    args.push("--check");
    let out = run_text(prog, &args).ok_or_else(|| format!("`{cmd} --check` failed"))?;
    let field = |names: &[&str]| {
        out.lines().find_map(|l| names.iter().find_map(|n| l.strip_prefix(n)).map(|v| v.trim().to_string()))
    };
    Ok((field(&["installed:"]), field(&["newest:", "available:"]), out.contains("Update available")))
}

fn row(m: &Manifest, have: Option<String>, want: &str) -> Value {
    json!({"id": m.id, "name": m.name, "installed": have, "available": want})
}

/// The installed version an updater app shows: its `installed:` line, else `install.version_cmd` or
/// `version_file`, else "version unknown" rather than a blank (some updaters print none).
fn updater_version(m: &Manifest, said: Option<String>) -> String {
    said.or_else(|| installed(m)).unwrap_or_else(|| "version unknown".into())
}

fn check_one(m: &Manifest) -> Result<Option<Value>, String> {
    if m.install.kind == "updater" {
        let (have, want, avail) = updater_check(m.source.updater.as_deref().ok_or("no source.updater")?)?;
        return Ok(avail.then(|| row(m, Some(updater_version(m, have)), want.as_deref().unwrap_or("?"))));
    }
    if m.source.format.as_deref() == Some("manual") {
        return Ok(None); // no update source known: listed, never checked
    }
    let have = installed(m);
    if have.is_none() && m.install.kind != "appimage" {
        return Ok(None); // not installed here: nothing to update
    }
    // "+" is semver build metadata: a local build (0.4.0+local). Never replace it with a release.
    if let Some(h) = have.as_deref().filter(|h| h.contains('+')) {
        eprintln!("github-release: {} is a local build ({h}), skipped.", m.name);
        return Ok(None);
    }
    let r = newest(m)?;
    let Some(h) = have.as_deref() else { return Ok(Some(row(m, None, &r.tag))) };
    Ok(match order(&r.tag, h) {
        Some(std::cmp::Ordering::Greater) => Some(row(m, have, &r.tag)),
        Some(_) => None,
        // Not known to be newer: shown, so the user can look, but "Update all" leaves it alone ("unsure").
        None => {
            let mut v = row(m, have, &format!("{} (different version, check)", r.tag));
            v["unsure"] = json!(true);
            Some(v)
        }
    })
}

/// A `check` row "Update all" installs: not one whose version order is unknown.
fn sure(row: &Value) -> bool {
    row["unsure"] != json!(true)
}

fn sh(prog: &str, args: &[&str]) -> Result<(), String> {
    let st =
        cmd(prog).args(args).stdout(Stdio::from(std::io::stderr())).status().map_err(|e| format!("{prog}: {e}"))?;
    st.success().then_some(()).ok_or_else(|| format!("{prog} {} exited with {st}", args.join(" ")))
}

fn digest<D: sha2::Digest>(f: &mut std::fs::File) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let mut h = D::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = f.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            return Ok(h.finalize().to_vec());
        }
        h.update(&buf[..n]);
    }
}

/// Download to `dest`, checked against GitHub's SHA-256. No digest, no install.
/// Download to `dest`, checked against the hash the source publishes. No hash, no install.
fn fetch(r: &Release, dest: &Path) -> Result<(), String> {
    if matches!(r.hash, Hash::None) {
        return Err(format!("The source gave no hash for {}. Stopping.", r.url));
    }
    let d = dest.to_string_lossy();
    eprintln!("Downloading {} ...", r.tag);
    plain_url(&r.url)?;
    sh("curl", &["-fL", "--progress-bar", "-o", &d, "--", &r.url])?;
    if matches!(r.hash, Hash::Size(_)) {
        eprintln!("Note: the vendor publishes no hash for this file. Only its size is checked.");
    }
    if !verify(dest, &r.hash)? {
        return Err(format!("Hash mismatch. Kept {d}, installed nothing."));
    }
    Ok(())
}

/// `pkcon ARGS...` for an install that may need the password, through plugins/system/pkcon_ask.py: no -y
/// (which forbids the password dialog), its "Proceed?" answered in a pseudo-terminal. KDE VM, 17.11.2026.
pub(crate) fn pkcon_ask(args: &[&str]) -> Result<std::process::ExitStatus, String> {
    let helper = crate::plugin::find("system")
        .ok()
        .and_then(|p| p.dir().map(|d| d.join("pkcon_ask.py")))
        .filter(|p| p.is_file())
        .ok_or("plugins/system/pkcon_ask.py is missing")?;
    Command::new("python3")
        .arg(helper)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::from(std::io::stderr()))
        .status()
        .map_err(|e| format!("pkcon: {e}"))
}

/// Whether an RPM may be installed as root, and if it needs `--allow-untrusted`.
/// Signed by a key rpm trusts: yes, signature checking on (false). Unsigned or unknown key: only with a
/// real published checksum (SHA-256 or SHA-512) that already matched (true). A size alone is no proof.
fn rpm_trust(file: &Path, hash: &Hash) -> Result<bool, String> {
    let out = cmd("rpm").args(["-K", "--", &file.to_string_lossy()]).output().map_err(|e| format!("rpm: {e}"))?;
    let text = String::from_utf8_lossy(&out.stdout).to_lowercase();
    if out.status.success() && text.contains("signatures ok") {
        return Ok(false);
    }
    match hash {
        Hash::Sha256Hex(_) | Hash::Sha512B64(_) => {
            eprintln!(
                "Note: {} is not signed by a key this system trusts; its published checksum matched, so it is installed.",
                file.display()
            );
            Ok(true)
        }
        _ => Err(format!(
            "{} is not signed by a key this system trusts, and its source publishes no checksum. penjing will not install it as root. Kept the file.",
            file.display()
        )),
    }
}

/// True if the file matches the published hash. Hash::None never matches.
fn verify(path: &Path, hash: &Hash) -> Result<bool, String> {
    use base64::Engine;
    let mut f = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(match hash {
        Hash::Sha256Hex(want) => {
            digest::<sha2::Sha256>(&mut f)?.iter().map(|b| format!("{b:02x}")).collect::<String>()
                == want.to_lowercase()
        }
        Hash::Sha512B64(want) => {
            base64::engine::general_purpose::STANDARD.encode(digest::<sha2::Sha512>(&mut f)?) == *want
        }
        Hash::Size(n) => std::fs::metadata(path).map_err(|e| e.to_string())?.len() == *n,
        Hash::None => false,
    })
}

fn write_version(m: &Manifest, tag: &str) -> Result<(), String> {
    match &m.install.version_file {
        Some(vf) => {
            let f = expand(vf);
            // Inside the app's folder a download could have put a link there: the note replaces it.
            if f.symlink_metadata().is_ok_and(|md| md.file_type().is_symlink()) {
                std::fs::remove_file(&f).map_err(|e| e.to_string())?;
            }
            std::fs::write(&f, format!("{tag}\n")).map_err(|e| format!("{}: {e}", f.display()))
        }
        None => Ok(()),
    }
}

/// Whether a package install worked. PackageKit's exit code is no proof (see plugins/system): the installed version is,
/// the new one or at least another than `before`. 3 is pkcon_ask.py's own answer for a plan it said no to.
fn took(
    m: &Manifest,
    tag: &str,
    before: Option<&str>,
    st: std::process::ExitStatus,
    file: &Path,
) -> Result<(), String> {
    if st.code() == Some(3) {
        return Err(format!(
            "not installed: it would have changed other packages too (see the log above), and Penjing does not do that as a side effect. Kept {}.",
            file.display()
        ));
    }
    let now = installed(m);
    if st.success() && arrived(tag, before, now.as_deref()) {
        return Ok(());
    }
    Err(format!(
        "the install did not take: {} is on {}. Kept {}.",
        m.name,
        now.as_deref().unwrap_or("nothing"),
        file.display()
    ))
}

fn arrived(tag: &str, before: Option<&str>, now: Option<&str>) -> bool {
    use std::cmp::Ordering::{Equal, Greater, Less};
    now.is_some_and(|n| match order(tag, n) {
        Some(Less | Equal) => true,
        Some(Greater) => false, // an older version is there, wherever it came from
        None => before != Some(n),
    })
}

fn update_one(m: &Manifest, state: &Path) -> Result<String, String> {
    match m.install.kind.as_str() {
        "updater" => {
            let mut p = m.source.updater.as_deref().unwrap_or("").split_whitespace();
            let prog = p.next().ok_or("no source.updater")?;
            sh(prog, &p.collect::<Vec<_>>())?;
            // Its own word on whether that worked. One that cannot answer now is not called a failure.
            if let Ok((_, want, true)) = updater_check(m.source.updater.as_deref().unwrap_or("")) {
                return Err(format!(
                    "{prog} ran, but still says {} is waiting; see the log above.",
                    want.as_deref().unwrap_or("an update")
                ));
            }
            Ok(format!("{}: updated by {prog}.", m.name))
        }
        "appimage" => {
            let r = newest(m)?;
            let dest = expand(m.install.path.as_deref().ok_or("no install.path")?);
            std::fs::create_dir_all(dest.parent().unwrap()).map_err(|e| e.to_string())?;
            let part = dest.with_extension("AppImage.part");
            fetch(&r, &part)?;
            sh("chmod", &["+x", &part.to_string_lossy()])?;
            let had = dest.exists();
            if had {
                std::fs::rename(&dest, dest.with_extension("AppImage.old")).map_err(|e| e.to_string())?;
            }
            std::fs::rename(&part, &dest).map_err(|e| e.to_string())?;
            write_version(m, &r.tag)?;
            let linked = match &m.install.link {
                Some(l) => place_link(&home().join(".local/bin"), l, &dest, &dest)?,
                None => String::new(),
            };
            let kept = if had {
                format!(" The previous one is kept as {}.", dest.with_extension("AppImage.old").display())
            } else {
                String::new()
            };
            // An AppImage is an app with a window: it goes in the app menu, with a picture of its name beside it if any.
            let icon = dest.file_stem().and_then(|s| s.to_str()).and_then(|s| {
                ["png", "svg"].iter().map(|e| dest.with_file_name(format!("{s}.{e}"))).find(|p| p.is_file())
            });
            let menu = place_launcher(m, &dest, &dest, dest.parent().unwrap_or(&dest), icon.as_deref());
            Ok(format!("{}: now on {}.{kept}{linked}{menu}", m.name, r.tag))
        }
        "binary" => {
            let r = newest(m)?;
            let dest = expand(m.install.path.as_deref().ok_or("no install.path")?);
            // A fresh machine may have no ~/.local/bin yet (setup restore).
            std::fs::create_dir_all(dest.parent().ok_or("install.path has no folder")?).map_err(|e| e.to_string())?;
            let part = state.join(format!("{}.part", m.id));
            fetch(&r, &part)?;
            sh("chmod", &["+x", &part.to_string_lossy()])?;
            // The old binary goes to the state folder, not next to the new one, so ~/.local/bin stays clean.
            let old = state.join(format!("{}.old", m.id));
            let had = dest.exists();
            if had {
                std::fs::copy(&dest, &old).map_err(|e| e.to_string())?;
            }
            // rename over the old file: a running copy keeps its open inode.
            std::fs::copy(&part, dest.with_extension("penjing-new")).map_err(|e| e.to_string())?;
            std::fs::rename(dest.with_extension("penjing-new"), &dest).map_err(|e| e.to_string())?;
            let _ = std::fs::remove_file(&part);
            write_version(m, &r.tag)?;
            let kept = if had { format!(" The previous one is kept as {}.", old.display()) } else { String::new() };
            Ok(format!("{}: now on {}.{kept}", m.name, r.tag))
        }
        "deb-unpack" => {
            let r = newest(m)?;
            let deb = state.join(r.url.rsplit('/').next().unwrap_or("package.deb"));
            fetch(&r, &deb)?;
            let dest = expand(m.install.path.as_deref().ok_or("no install.path")?);
            let from = m.install.from.as_deref().ok_or("no install.from")?;
            let stage = state.join("stage");
            let _ = std::fs::remove_dir_all(&stage);
            std::fs::create_dir_all(&stage).map_err(|e| e.to_string())?;
            eprintln!("Unpacking ...");
            // A .deb is an ar archive; data.tar.* holds the files.
            let list = run_text("ar", &["t", &deb.to_string_lossy()]).ok_or("not a .deb (ar t failed)")?;
            let data = list.lines().find(|l| l.starts_with("data.tar")).ok_or("no data.tar in the .deb")?.to_string();
            let st = Command::new("ar")
                .args(["x", &deb.to_string_lossy(), &data])
                .current_dir(&stage)
                .status()
                .map_err(|e| e.to_string())?;
            if !st.success() {
                return Err("ar x failed".into());
            }
            sh("tar", &["-xf", &stage.join(&data).to_string_lossy(), "-C", &stage.to_string_lossy()])?;
            let kept = swap_in(m, &stage, from, &dest)?;
            write_version(m, &r.tag)?; // the new install is in place: a failing link below must not hide that
            let kept = kept + &keep_old_names(&m.install, &dest);
            // The launcher entry and icons the .deb would put in /usr/share, into ~/.local/share.
            let share = home().join(".local/share");
            let apps = stage.join("usr/share/applications");
            if let Ok(rd) = std::fs::read_dir(&apps) {
                std::fs::create_dir_all(share.join("applications")).map_err(|e| e.to_string())?;
                for e in rd.flatten() {
                    let _ = std::fs::copy(e.path(), share.join("applications").join(e.file_name()));
                }
            }
            if stage.join("usr/share/icons").is_dir() {
                std::fs::create_dir_all(share.join("icons")).map_err(|e| e.to_string())?;
                sh(
                    "cp",
                    &[
                        "-rf",
                        &stage.join("usr/share/icons/hicolor").to_string_lossy(),
                        &share.join("icons").to_string_lossy(),
                    ],
                )?;
            }
            let linked = match (&m.install.link, &m.install.exec) {
                (Some(l), Some(x)) => place_link(&home().join(".local/bin"), l, &dest.join(x), &dest)?,
                _ => String::new(),
            };
            let _ = sh_quiet("update-desktop-database", &["-q", &share.join("applications").to_string_lossy()]);
            let _ = std::fs::remove_dir_all(&stage);
            let _ = std::fs::remove_file(&deb);
            Ok(format!("{}: now on {}.{kept}{linked}", m.name, r.tag))
        }
        "tar" => {
            let r = newest(m)?;
            let file = state.join(r.url.rsplit('/').next().unwrap_or("app.tar"));
            fetch(&r, &file)?;
            let dest = expand(m.install.path.as_deref().ok_or("no install.path")?);
            // "ripgrep-{version}-x86_64-unknown-linux-musl": the folder carries the version.
            let from =
                m.install.from.as_deref().ok_or("no install.from")?.replace("{version}", r.tag.trim_start_matches('v'));
            let stage = state.join("stage");
            let _ = std::fs::remove_dir_all(&stage);
            std::fs::create_dir_all(&stage).map_err(|e| e.to_string())?;
            eprintln!("Unpacking ...");
            sh("tar", &["-xf", &file.to_string_lossy(), "-C", &stage.to_string_lossy()])?;
            let kept = swap_in(m, &stage, &from, &dest)?;
            write_version(m, &r.tag)?; // the new install is in place: a failing link below must not hide that
            let kept = kept + &keep_old_names(&m.install, &dest);
            let linked = match (&m.install.link, &m.install.exec) {
                (Some(l), Some(x)) => place_link(&home().join(".local/bin"), l, &dest.join(x), &dest)?,
                _ => String::new(),
            };
            // A program with a window goes in the app menu too; a command-line tool only gets its command.
            let menu = match &m.install.exec {
                Some(x) if has_window(&dest.join(x)) => {
                    let icon = own_icon(&dest, &[m.id.as_str(), x.as_str(), m.name.as_str()]);
                    place_launcher(m, &dest.join(x), &dest, &dest, icon.as_deref())
                }
                _ => String::new(),
            };
            let _ = std::fs::remove_dir_all(&stage);
            let _ = std::fs::remove_file(&file);
            Ok(format!("{}: now on {}.{kept}{linked}{menu}", m.name, r.tag))
        }
        "deb" => {
            let r = newest(m)?;
            let file = state.join(r.url.rsplit('/').next().unwrap_or("package.deb"));
            fetch(&r, &file)?;
            // A .deb carries no signature of its own (apt checks repositories, not files), so as root only
            // with a real published checksum that matched; a size alone is no proof.
            if !matches!(r.hash, Hash::Sha256Hex(_) | Hash::Sha512B64(_)) {
                return Err(format!(
                    "{} publishes no checksum for {}; penjing will not install it as root. Kept the file.",
                    m.name,
                    file.display()
                ));
            }
            let before = installed(m);
            let fs = file.to_string_lossy().to_string();
            let st = pkcon_ask(&["install-local", "--allow-untrusted", &fs])?;
            took(m, &r.tag, before.as_deref(), st, &file)?;
            let _ = std::fs::remove_file(&file);
            Ok(format!("{}: now on {}.", m.name, r.tag))
        }
        "rpm" => {
            let r = newest(m)?;
            let file = state.join(r.url.rsplit('/').next().unwrap_or("package.rpm"));
            fetch(&r, &file)?;
            // PackageKit installs it as root. A signature from a key the system trusts is checked as usual;
            // an unsigned RPM (Windscribe's) only when the source published a real checksum that matched.
            let untrusted = rpm_trust(&file, &r.hash)?;
            let mut args = vec!["install-local"];
            if untrusted {
                args.push("--allow-untrusted");
            }
            let fs = file.to_string_lossy().to_string();
            args.push(&fs);
            let before = installed(m);
            let st = pkcon_ask(&args)?;
            took(m, &r.tag, before.as_deref(), st, &file)?;
            let _ = std::fs::remove_file(&file);
            Ok(format!("{}: now on {}.", m.name, r.tag))
        }
        "flatpak-bundle" => {
            let r = newest(m)?;
            let file = state.join(r.url.rsplit('/').next().unwrap_or("bundle.flatpak"));
            fetch(&r, &file)?;
            // --system: flatpak's own helper asks polkit; no sudo.
            // Into the user's own installation: no root, no polkit. A bundle into the system installation
            // needs an admin (install-bundle, auth_admin_keep), and from an app started in the menu polkit
            // refused without even a dialog (Spotifast 0.17.2, twice, 17.11.2026). Settings in ~/.var/app
            // are the same for both, and flatpak runs the user's copy first.
            let id = m.install.flatpak.as_deref().ok_or("no install.flatpak")?;
            // Flatpak names what is installed by its commit; a version is only what the app says of itself, if anything.
            let commit = || run_text("flatpak", &["info", "--user", "--show-commit", id]);
            let before = commit();
            sh(
                "flatpak",
                &["install", "--user", "-y", "--noninteractive", "--reinstall", "--bundle", &file.to_string_lossy()],
            )?;
            let now = commit();
            if now.is_none() {
                return Err(format!(
                    "the install did not take: {id} is not among your user's Flatpaks. Kept {}.",
                    file.display()
                ));
            }
            // The same commit as before, and the app calls itself older than this release: nothing was installed.
            if now == before && installed(m).is_some_and(|v| order(&r.tag, &v) == Some(std::cmp::Ordering::Greater)) {
                return Err(format!(
                    "the install did not take: {} is the version it was. Kept {}.",
                    m.name,
                    file.display()
                ));
            }
            let _ = std::fs::remove_file(&file);
            let mut note = format!("{}: now on {}, installed for your user.", m.name, r.tag);
            note.push_str(&system_copy_note(id, run_text("flatpak", &["info", "--system", id]).is_some()));
            Ok(note)
        }
        k => Err(format!("unknown install.kind {k}")),
    }
}

/// What to say about a system-wide copy of a bundle that is now installed for the user. It is left where it is:
/// the system installation belongs to every account on the computer, and an update was not asked to remove anything
/// (Fedora lets an admin uninstall there without a password, so removing it was silent). The user is told instead.
fn system_copy_note(id: &str, present: bool) -> String {
    if present {
        format!(
            " An older system-wide copy is still installed and no longer used; it stays, because other accounts may use it. To remove it: flatpak uninstall --system {id}"
        )
    } else {
        String::new()
    }
}

/// Move `stage/from` to `dest`. The old install goes to `<dest>.bak-<version>-<time>` first, and
/// `install.keep` files are copied back from it. Returns the sentence for the user about the backup.
fn swap_in(m: &Manifest, stage: &Path, from: &str, dest: &Path) -> Result<String, String> {
    // "." : the archive has no folder of its own; everything in it is the app.
    let src = if from == "." { stage.to_path_buf() } else { stage.join(from) };
    if let Some(x) = &m.install.exec
        && !src.join(x).is_file()
    {
        return Err(format!(
            "unexpected layout: no {from}/{x}. Nothing installed; staging left at {}",
            stage.display()
        ));
    }
    // The new copy must be there before the old one moves aside, or a wrong `from` leaves no app at all.
    if !src.exists() {
        return Err(format!(
            "unexpected layout: no {from} in the download. Nothing installed; staging left at {}",
            stage.display()
        ));
    }
    // The folder itself, not a link in its place: that would install a folder from elsewhere on this computer.
    let real = std::fs::symlink_metadata(&src).is_ok_and(|md| md.is_dir())
        && std::fs::canonicalize(&src).is_ok_and(|p| std::fs::canonicalize(stage).is_ok_and(|s| p.starts_with(s)));
    if !real {
        return Err(format!(
            "unexpected layout: {from} in the download is not a folder of its own. Nothing installed; staging left at {}",
            stage.display()
        ));
    }
    if !ours_or_free(m, dest) {
        return Err(format!(
            "{} is there already and holds something else than {}. Nothing was moved. Change `path` in {} to a folder of its own.",
            dest.display(),
            m.name,
            manifest_path(&m.id).display()
        ));
    }
    let list = stage.with_file_name(format!("{}.files", m.id));
    let own: Option<std::collections::HashSet<Vec<u8>>> =
        std::fs::read(&list).ok().map(|b| b.split(|c| *c == 0).map(<[u8]>::to_vec).collect());
    let coming = tree(&src);
    let have = installed(m);
    let mut kept = String::new();
    let mut bak = None;
    if dest.exists() {
        let stamp = run_text("date", &["+%Y%m%d-%H%M%S"]).unwrap_or_default();
        let b = PathBuf::from(format!("{}.bak-{}-{}", dest.display(), have.as_deref().unwrap_or("old"), stamp.trim()));
        std::fs::rename(dest, &b).map_err(|e| e.to_string())?;
        kept = format!(" The old install is kept at {}; delete it once the new one works.", b.display());
        bak = Some(b);
    }
    // rename, or mv when the state folder is on another disk. On any failure the old install goes back.
    let moved = std::fs::create_dir_all(dest.parent().ok_or("install.path has no parent")?)
        .map_err(|e| e.to_string())
        .and_then(|_| {
            if std::fs::rename(&src, dest).is_ok() {
                Ok(())
            } else {
                sh("mv", &[&src.to_string_lossy(), &dest.to_string_lossy()])
            }
        });
    if let Err(e) = moved {
        if let Some(b) = &bak {
            if dest.exists() {
                let _ = std::fs::rename(dest, stage.join("half-moved"));
            }
            std::fs::rename(b, dest).map_err(|e2| {
                format!("{e}; and putting the old install back failed too ({e2}): it is at {}", b.display())
            })?;
            return Err(format!("{e}. The old install is back in place; nothing changed."));
        }
        return Err(e);
    }
    // What this version brought, so the next update can tell the app's own files from the user's.
    let names: Vec<&[u8]> = coming.iter().map(|p| std::os::unix::ffi::OsStrExt::as_bytes(p.as_os_str())).collect();
    let _ = std::fs::write(&list, names.join(&0));
    if let Some(b) = bak.clone() {
        for k in &m.install.keep {
            let _ = carry(&b, dest, Path::new(k), true);
        }
        let (moved, left) = carry_over(m, &b, dest, own.as_ref());
        if moved > 0 {
            kept.push_str(&format!(" {moved} file(s) {} had saved in its folder came along.", m.name));
        }
        if left > 0 {
            // Not one of the backups that are removed later: it holds the only copy.
            let safe = PathBuf::from(b.display().to_string().replacen(
                &format!("{}.bak-", dest.display()),
                &format!("{}.data-", dest.display()),
                1,
            ));
            if std::fs::rename(&b, &safe).is_ok() {
                kept = format!(
                    " {left} file(s) in the old folder were changed or added after it was installed and could not come along, so Penjing keeps that folder for good: {}.",
                    safe.display()
                );
                bak = Some(safe);
            }
        }
    }
    let removed = prune_backups(dest, KEEP_BACKUPS, bak.as_deref());
    if !removed.is_empty() {
        kept.push_str(&format!(" Removed older backups: {}.", removed.join(", ")));
    }
    Ok(kept)
}

/// Every file and link under `dir`, relative to it. Links are named, never followed.
fn tree(dir: &Path) -> Vec<PathBuf> {
    let mut out = vec![];
    let mut todo = vec![PathBuf::new()];
    while let Some(d) = todo.pop() {
        for e in std::fs::read_dir(dir.join(&d)).into_iter().flatten().flatten() {
            let rel = d.join(e.file_name());
            match e.file_type() {
                Ok(t) if t.is_dir() => todo.push(rel),
                Ok(_) => out.push(rel),
                Err(_) => {}
            }
        }
    }
    out
}

/// Whether `dest` is free, or this app's own install: an update moves it aside, so it must not be a folder that only
/// has the app's name (`~/.local/share/zoxide` is where zoxide keeps its own data). Review 20.12.2026.
fn ours_or_free(m: &Manifest, dest: &Path) -> bool {
    let i = &m.install;
    let Ok(md) = std::fs::metadata(dest) else { return dest.symlink_metadata().is_err() };
    (md.is_dir() && std::fs::read_dir(dest).is_ok_and(|mut d| d.next().is_none()))
        || i.exec.iter().chain(&i.old_exec).any(|x| dest.join(x).is_file())
        || i.version_asar.as_deref().is_some_and(|a| expand(a).is_file())
        || i.version_file.as_deref().is_some_and(|f| expand(f).is_file())
}

/// Copies one file or link from the old install to the same place in the new one. What is there already stays, or with
/// `replace` makes room. Never through a link the download put there, at that name or as a folder on the way.
fn carry(old: &Path, new: &Path, rel: &Path, replace: bool) -> std::io::Result<()> {
    let no = |why: &str| Err(std::io::Error::other(why.to_string()));
    let (from, to) = (old.join(rel), new.join(rel));
    let md = from.symlink_metadata()?;
    if !md.is_file() && !md.file_type().is_symlink() {
        return no("not a file");
    }
    let dir = to.parent().unwrap_or(new);
    let mut at = new.to_path_buf();
    for c in dir.strip_prefix(new).into_iter().flat_map(|d| d.components()) {
        at.push(c);
        match at.symlink_metadata() {
            Ok(md) if md.is_dir() => {}
            Ok(_) => return no("not a folder"),
            Err(_) => std::fs::create_dir(&at)?,
        }
    }
    if to.symlink_metadata().is_ok() {
        if !replace {
            return no("there already");
        }
        std::fs::remove_file(&to)?;
    }
    if md.file_type().is_symlink() {
        return std::os::unix::fs::symlink(std::fs::read_link(&from)?, &to);
    }
    std::fs::copy(&from, &to).map(|_| ())
}

/// What the app (or the user) wrote into its folder since it was installed goes into the new one: `own` is what that
/// install brought. An install from before Penjing kept that list is judged by time: files changed well after its
/// program was put there. Returns how many came along, and how many did not (the new version has a file of that name,
/// or the copy failed): those are only in the old folder.
fn carry_over(
    m: &Manifest,
    old: &Path,
    new: &Path,
    own: Option<&std::collections::HashSet<Vec<u8>>>,
) -> (usize, usize) {
    use std::os::unix::{ffi::OsStrExt, fs::MetadataExt};
    let i = &m.install;
    let placed =
        i.exec.iter().chain(&i.old_exec).filter_map(|x| old.join(x).metadata().ok()).map(|md| md.ctime()).max();
    let later = |p: &Path| {
        placed.is_some_and(|t| old.join(p).symlink_metadata().is_ok_and(|md| md.is_file() && md.mtime() > t + 300))
    };
    let (mut moved, mut left) = (0, 0);
    for rel in tree(old) {
        // Penjing's own: the links to old program names, and the files `keep` has handled.
        let known = i.old_exec.iter().chain(&i.keep).any(|x| Path::new(x) == rel)
            || rel.components().any(|c| c.as_os_str() == "__pycache__");
        let added = own.is_some_and(|o| !o.contains(rel.as_os_str().as_bytes()));
        if known || !(added || later(&rel)) {
            continue;
        }
        match carry(old, new, &rel, false) {
            Ok(()) => moved += 1,
            Err(_) => left += 1,
        }
    }
    (moved, left)
}

/// Links each of `install.old_exec` to `install.exec` inside `dest`, where the new install has no file of that name.
/// Returns a sentence for the user only when a link could not be made.
fn keep_old_names(install: &Install, dest: &Path) -> String {
    let Some(x) = &install.exec else { return String::new() };
    let mut out = String::new();
    for old in &install.old_exec {
        let plain = !old.is_empty() && !old.contains('/') && old != "." && old != ".." && old != x;
        if !plain || dest.join(old).symlink_metadata().is_ok() {
            continue;
        }
        if let Err(e) = std::os::unix::fs::symlink(x, dest.join(old)) {
            out.push_str(&format!(" Launchers that start {old} may not work: linking it to {x} failed ({e})."));
        }
    }
    out
}

/// How many old installs (`<path>.bak-...`) to keep per app; older ones are removed after an update.
const KEEP_BACKUPS: usize = 2;

/// The time stamp of a backup penjing made of `base`: "<base>.bak-<version>-<YYYYMMDD>-<HHMMSS>".
/// None for any other name, so nothing else beside the install is ever touched.
fn backup_stamp<'a>(name: &'a str, base: &str) -> Option<&'a str> {
    let rest = name.strip_prefix(base)?.strip_prefix(".bak-")?;
    // "-" + 8 digits + "-" + 6 digits at the end, and a version (not empty) before it.
    let cut = rest.len().checked_sub(16)?;
    let (ver, stamp) = (rest.get(..cut)?, rest.get(cut..)?);
    let b = stamp.as_bytes();
    let ok = b[0] == b'-'
        && b[9] == b'-'
        && b[1..9].iter().chain(&b[10..]).all(u8::is_ascii_digit)
        && !ver.is_empty()
        && !ver.contains('/');
    ok.then(|| &stamp[1..])
}

/// Remove all but the newest `keep` penjing backups of `dest`. `just_made` is never removed, even when its
/// local-time stamp sorts older (a clock or time zone change). Returns the names removed.
fn prune_backups(dest: &Path, keep: usize, just_made: Option<&Path>) -> Vec<String> {
    let (Some(dir), Some(base)) = (dest.parent(), dest.file_name().and_then(|f| f.to_str())) else { return vec![] };
    let Ok(rd) = std::fs::read_dir(dir) else { return vec![] };
    let mut baks: Vec<(String, String)> = rd
        .flatten()
        .filter_map(|e| {
            let n = e.file_name().into_string().ok()?;
            let st = backup_stamp(&n, base)?.to_string();
            // The one just made sorts last, whatever its stamp says.
            let st = if just_made.is_some_and(|j| j == dir.join(&n)) { "~".to_string() } else { st };
            Some((st, n))
        })
        .collect();
    baks.sort(); // oldest first: the stamp sorts as text
    let old = baks.len().saturating_sub(keep);
    let mut removed = vec![];
    for (_, n) in baks.into_iter().take(old) {
        let p = dir.join(&n);
        // A backup is a folder penjing moved there; a symlink of that name is only unlinked, never followed.
        let gone = match std::fs::symlink_metadata(&p) {
            Ok(md) if md.is_dir() => std::fs::remove_dir_all(&p),
            Ok(_) => std::fs::remove_file(&p),
            Err(e) => Err(e),
        };
        match gone {
            Ok(()) => removed.push(n),
            Err(e) => eprintln!("github-release: could not remove the old backup {}: {e}", p.display()),
        }
    }
    removed
}

/// Point `<bin>/<name>` (`~/.local/bin`) at `target`. A symlink into `own` (this app's install) is replaced; anything
/// else there (a file, a link to another program) is moved aside to `<name>.old`, never deleted.
/// Returns the sentence for the user, empty when there was nothing to say.
fn place_link(bin: &Path, name: &str, target: &Path, own: &Path) -> Result<String, String> {
    std::fs::create_dir_all(bin).map_err(|e| e.to_string())?;
    let link = bin.join(name);
    let mut note = String::new();
    if let Ok(md) = std::fs::symlink_metadata(&link) {
        let ours = md.file_type().is_symlink()
            && std::fs::read_link(&link).is_ok_and(|t| {
                let t = if t.is_absolute() { t } else { bin.join(t) };
                t.starts_with(own)
            });
        if ours {
            std::fs::remove_file(&link).map_err(|e| format!("{}: {e}", link.display()))?;
        } else {
            let aside = (0..100)
                .map(|i| bin.join(if i == 0 { format!("{name}.old") } else { format!("{name}.old.{i}") }))
                .find(|p| std::fs::symlink_metadata(p).is_err())
                .ok_or_else(|| {
                    format!(
                        "{} is not penjing's link, and there is no free {name}.old name to move it to",
                        link.display()
                    )
                })?;
            std::fs::rename(&link, &aside).map_err(|e| format!("moving {} aside: {e}", link.display()))?;
            note = format!(" {} was not a link into this app, so it is kept as {}.", link.display(), aside.display());
        }
    }
    std::os::unix::fs::symlink(target, &link).map_err(|e| e.to_string())?;
    Ok(note)
}

/// Libraries only a program with a window links to: a tar's program that names one is an app for the menu, one that
/// names none is a command-line tool (ripgrep, uv) and gets no menu entry.
const WINDOW_LIBS: [&[u8]; 10] = [
    b"libX11.so",
    b"libwayland-client.so",
    b"libSDL2",
    b"libSDL3",
    b"libgtk-",
    b"libQt5",
    b"libQt6",
    b"libglfw",
    b"libEGL.so",
    b"libGL.so",
];

fn has_window(program: &Path) -> bool {
    // A program is at most a few hundred MB; reading it once is simpler than parsing its ELF headers.
    let small = std::fs::metadata(program).is_ok_and(|m| m.is_file() && m.len() < 512 << 20);
    let bytes = if small { std::fs::read(program).unwrap_or_default() } else { vec![] };
    WINDOW_LIBS.iter().any(|lib| bytes.windows(lib.len()).any(|w| w == *lib))
}

/// A picture for the menu from the app's own folder: named like the program or the app, or icon/logo (png or svg,
/// at most two folders deep). None: the desktop's generic program icon.
fn own_icon(dir: &Path, names: &[&str]) -> Option<PathBuf> {
    let wanted = |p: &Path| {
        let ext = p.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase);
        let stem = p.file_stem().and_then(|s| s.to_str()).map(str::to_ascii_lowercase).unwrap_or_default();
        matches!(ext.as_deref(), Some("png" | "svg"))
            && (names.iter().any(|n| !n.is_empty() && stem == n.to_ascii_lowercase())
                || matches!(stem.as_str(), "icon" | "logo"))
    };
    let mut level = vec![dir.to_path_buf()];
    for _ in 0..3 {
        let mut next = vec![];
        for d in level {
            let mut entries: Vec<PathBuf> =
                std::fs::read_dir(&d).into_iter().flatten().flatten().map(|e| e.path()).collect();
            entries.sort();
            for p in entries {
                if p.is_symlink() {
                    continue;
                }
                if p.is_dir() {
                    next.push(p);
                } else if wanted(&p) {
                    return Some(p);
                }
            }
        }
        level = next;
    }
    None
}

/// A desktop entry's text for a program penjing unpacked. Each value stays on one line, as the format needs.
fn launcher_text(name: &str, program: &Path, workdir: &Path, icon: Option<&Path>, window: Option<&str>) -> String {
    let one = |s: &str| s.replace(['\n', '\r'], " ");
    // Exec quoting (Desktop Entry spec): the path in double quotes, with \ " ` $ escaped, and % doubled.
    let exec = program
        .display()
        .to_string()
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('`', "\\`")
        .replace('$', "\\$")
        .replace('%', "%%");
    let icon = icon.map(|p| p.display().to_string()).unwrap_or_else(|| "application-x-executable".into());
    format!(
        "[Desktop Entry]\nType=Application\nName={}\nExec=\"{}\"\nPath={}\nIcon={}\nTerminal=false\nComment=Installed and kept updated by Penjing\n{}",
        one(name),
        one(&exec),
        one(&workdir.display().to_string()),
        one(&icon),
        window.map(|w| format!("StartupWMClass={}\n", one(w))).unwrap_or_default()
    )
}

/// Puts an app penjing unpacked (a tar, an AppImage) in the desktop's app menu, as an installed app would be:
/// `~/.local/share/applications/penjing-ID.desktop`. Not when another menu entry already starts it (the user's own,
/// or one the app's own install made). Uninstall finds the entry by its Exec (it points into `own`) and removes it.
/// A menu entry's text starts the app installed at `own` (its folder, or its AppImage itself), or its command `link`:
/// past `env VAR=value`, and through links. Not a neighbour whose name starts the same.
fn entry_starts(text: &str, own: &Path, link: Option<&str>) -> bool {
    let own_s = own.to_string_lossy().to_string();
    let own_real = std::fs::canonicalize(own).ok();
    text.lines().filter_map(|l| l.strip_prefix("Exec=")).any(|e| {
        // 23.11.2026: OpenNOW's own entry sets a variable first (`env LIBVA_DRIVER_NAME=iHD ...`), and Antigravity's
        // starts it through ~/.local/bin/antigravity, a link into its folder; each got a second entry.
        let prog = crate::installed::exec_program(e);
        let real = std::fs::canonicalize(&prog).ok();
        if let (Some(r), Some(o)) = (&real, &own_real)
            && r.starts_with(o)
        {
            return true;
        }
        let e = prog.as_str();
        e.strip_prefix(&own_s).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
            || link.is_some_and(|l| {
                e == l
                    || Path::new(e).file_name().is_some_and(|n| n == l)
                        && Path::new(e).starts_with(home().join(".local/bin"))
            })
    })
}

/// Whether the desktop matches windows named `window` to this menu entry: by its StartupWMClass or its file's name.
/// GNOME also tries the name in lower case, so case does not count here.
fn entry_matches(file: &Path, text: &str, window: &str) -> bool {
    let same = |v: &str| v.trim().to_lowercase() == window.to_lowercase();
    text.lines().filter_map(|l| l.strip_prefix("StartupWMClass=")).any(same)
        || file.file_stem().and_then(|s| s.to_str()).is_some_and(same)
}

/// What to say when none of the entries that start the app matches its windows. Those entries are the user's or the
/// app's own, so penjing changes none of them.
fn window_note(name: &str, entries: &[(PathBuf, String)], window: &str) -> String {
    if entries.iter().any(|(f, t)| entry_matches(f, t, window)) {
        return String::new();
    }
    let Some((file, _)) = entries.first() else { return String::new() };
    format!(
        " The dock may show {name} twice: its windows are named {window}, and its menu entry does not say so. To fix it, set StartupWMClass={window} in {}.",
        file.display()
    )
}

fn place_launcher(m: &Manifest, program: &Path, own: &Path, workdir: &Path, icon: Option<&Path>) -> String {
    let apps = home().join(".local/share/applications");
    let ours = apps.join(format!("penjing-{}.desktop", m.id));
    let window = window_name(program);
    let mut others: Vec<(PathBuf, String)> = std::fs::read_dir(&apps)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path() != ours && e.path().extension().is_some_and(|x| x == "desktop"))
        .filter_map(|e| Some((e.path(), std::fs::read_to_string(e.path()).ok()?)))
        .filter(|(_, t)| entry_starts(t, own, m.install.link.as_deref()))
        .collect();
    others.sort();
    if !others.is_empty() {
        // Another entry starts it: Penjing's own, made before it could tell, goes, so the menu shows it once.
        if ours.is_file() && std::fs::remove_file(&ours).is_ok() {
            let _ = sh_quiet("update-desktop-database", &["-q", &apps.to_string_lossy()]);
        }
        return window.map(|w| window_note(&m.name, &others, &w)).unwrap_or_default();
    }
    let text = launcher_text(&m.name, program, workdir, icon, window.as_deref());
    if std::fs::read_to_string(&ours).is_ok_and(|t| t == text) {
        return String::new();
    }
    if std::fs::create_dir_all(&apps).and_then(|_| std::fs::write(&ours, text)).is_err() {
        return format!(" It could not be added to the app menu ({} is not writable).", apps.display());
    }
    let _ = sh_quiet("update-desktop-database", &["-q", &apps.to_string_lossy()]);
    format!(" It is in the app menu as {}.", m.name)
}

/// A process name as the kernel keeps it (its first 15 bytes), and whether it was cut.
fn comm_name(p: &str) -> (&str, bool) {
    let mut end = p.len().min(15);
    while !p.is_char_boundary(end) {
        end -= 1;
    }
    (&p[..end], end < p.len())
}

fn running(m: &Manifest) -> bool {
    if m.process_match
        .iter()
        .any(|p| Command::new("pgrep").args(["-f", p]).stdout(Stdio::null()).status().is_ok_and(|s| s.success()))
    {
        return true;
    }
    m.process.iter().any(|p| {
        // The kernel keeps only the first 15 characters of a process name, and pgrep -x with a longer one matches
        // nothing (laeticias-corner, 16): look for the short name, then check the program's full name.
        let (short, long) = comm_name(p);
        let pids = run_text("pgrep", &["-x", short]).unwrap_or_default();
        pids.split_whitespace().any(|pid| {
            let cmd = std::fs::read(format!("/proc/{pid}/cmdline")).unwrap_or_default();
            let args: Vec<String> = cmd.split(|b| *b == 0).map(|a| String::from_utf8_lossy(a).into_owned()).collect();
            let named =
                !long || args.first().and_then(|a| a.rsplit('/').next()).is_some_and(|a| a.starts_with(p.as_str()));
            named && !m.process_ignore.iter().any(|i| args.contains(i))
        })
    })
}

/// What this app's updates take care of, for `penjing coverage`: the package, the files, the command.
fn covers(m: &Manifest) -> Vec<String> {
    let i = &m.install;
    let mut v: Vec<String> = [&i.rpm, &i.deb, &i.flatpak, &i.link].into_iter().flatten().cloned().collect();
    if let Some(p) = &i.path {
        let p = expand(p);
        v.extend(p.file_name().map(|f| f.to_string_lossy().into_owned()));
        v.push(p.to_string_lossy().into_owned());
    }
    if i.kind == "binary" || i.kind == "updater" {
        v.extend(m.process.iter().cloned());
    }
    v
}

/// Whether an update asked for by name may run. Nobody's local build is replaced and nobody is put on an older
/// version. The user may also install it for the first time, or take a version whose order is unknown; an agent gets
/// only what `check` lists as a sure update (review 20.12.2026: naming an app got an agent around all of that).
fn may_update(m: &Manifest, agent: bool) -> Result<(), String> {
    if agent {
        return match check_one(m)? {
            Some(r) if installed(m).is_none() && m.install.kind != "updater" => Err(format!(
                "{} is not installed; installing it ({}) is the user's to do",
                m.name,
                r["available"].as_str().unwrap_or("?")
            )),
            Some(r) if sure(&r) => Ok(()),
            Some(_) => Err(format!(
                "{}: Penjing cannot tell whether the version offered is newer, so this update is the user's to choose",
                m.name
            )),
            None => Err(format!("no update is waiting for {}", m.name)),
        };
    }
    let Some(have) = installed(m).filter(|_| m.install.kind != "updater") else { return Ok(()) };
    if have.contains('+') {
        return Err(format!("{} is a local build ({have}); Penjing does not replace it with a release", m.name));
    }
    let r = newest(m)?;
    if order(&r.tag, &have) == Some(std::cmp::Ordering::Less) {
        return Err(format!(
            "{} is on {have}, which is newer than {} from its source; nothing was changed",
            m.name, r.tag
        ));
    }
    Ok(())
}

/// Entry point: prints one JSON object, as every plugin does. Returns the exit code.
pub fn main(args: &[String]) -> i32 {
    let ms = manifests();
    let sub = args.first().map(String::as_str).unwrap_or("");
    let ids: Vec<&str> = args.iter().skip(1).map(String::as_str).collect();
    // Named by the user (a setup restore): also an app penjing knows but that is not on this machine yet. Such an app
    // is in no other list, and an agent never installs one.
    let known: Vec<Manifest> =
        if sub == "update" && !crate::history::agent() && ids.iter().any(|i| !ms.iter().any(|m| m.id == *i)) {
            catalogue().into_iter().filter_map(|(_, t)| toml::from_str(&t).ok()).collect()
        } else {
            vec![]
        };
    let pick = |id: &str| ms.iter().chain(&known).find(|m| m.id == id);
    let out = match sub {
        "list" => json!({"items": ms.iter().map(|m| {
            let v = if m.install.kind == "updater" {
                Some(updater_version(m, m.source.updater.as_deref().and_then(|u| updater_check(u).ok()).and_then(|c| c.0)))
            } else {
                installed(m)
            };
            json!({"id": m.id, "name": m.name, "version": v, "covers": covers(m)})
        }).collect::<Vec<_>>()}),
        "check" => {
            let mut rows = vec![];
            let mut errors = vec![];
            for m in &ms {
                match check_one(m) {
                    Ok(Some(r)) => rows.push(r),
                    Ok(None) => {}
                    Err(e) => {
                        eprintln!("github-release: {}: {e}", m.id);
                        errors.push(json!({"id": m.id, "name": m.name, "error": e}));
                    }
                }
            }
            // A feed that cannot be read is said, never shown as up to date (Claude Desktop, 12.2026).
            json!({"updates": rows, "errors": errors})
        }
        "running" => json!({"running": ids.first().and_then(|i| pick(i)).is_some_and(running)}),
        "update" => {
            let state = state_dir();
            if let Err(e) = std::fs::create_dir_all(&state) {
                eprintln!("github-release: cannot make {}: {e}", state.display());
                return 1;
            }
            let (mut done, mut failed, mut notes) = (vec![], vec![], vec![]);
            let agent = crate::history::agent();
            let todo: Vec<&Manifest> = if ids.is_empty() {
                let mut go = vec![];
                for m in &ms {
                    match check_one(m) {
                        // An app the user added but never installed is in the list of updates (its first install). That
                        // is the user's click: for an agent "everything" is what is installed (review 20.12.2026).
                        Ok(Some(r)) if sure(&r) && agent && r["installed"].is_null() => {
                            notes.push(format!("{} is not installed yet; installing it is the user's to do.", m.name));
                        }
                        Ok(Some(r)) if sure(&r) => go.push(m),
                        _ => {}
                    }
                }
                go
            } else {
                ids.iter().filter_map(|i| pick(i)).collect()
            };
            for m in todo {
                if running(m) {
                    failed.push(json!({"id": m.id, "error": format!("{} is open. Close it first.", m.name)}));
                    continue;
                }
                // Named by someone: what `check` would have left alone is still left alone.
                if !ids.is_empty()
                    && let Err(e) = may_update(m, agent)
                {
                    failed.push(json!({"id": m.id, "error": e}));
                    continue;
                }
                eprintln!("-> {}", m.name);
                match update_one(m, &state) {
                    Ok(n) => {
                        done.push(m.id.clone());
                        notes.push(n);
                    }
                    Err(e) => failed.push(json!({"id": m.id, "error": e})),
                }
            }
            for i in ids.iter().filter(|i| pick(i).is_none()) {
                failed.push(json!({"id": i, "error": "no manifest with this id"}));
            }
            json!({"updated": done, "failed": failed, "notes": notes})
        }
        _ => {
            eprintln!("github-release: unknown subcommand {sub}");
            return 2;
        }
    };
    println!("{out}");
    0
}

/// What `add` found: the manifest to show and save, and what the user should know.
pub struct Draft {
    pub toml: String,
    pub id: String,
    pub notes: Vec<String>,
    /// The app is on this machine already.
    pub installed: bool,
    /// A downloaded file to install on Save (not installed yet).
    pub file: Option<String>,
}

fn apps_dir() -> PathBuf {
    let cfg = crate::paths::config_home().unwrap_or_else(|| home().join(".config"));
    cfg.join("penjing/apps")
}

/// The page to read about an app penjing installs: its manifest's homepage, else its GitHub repository.
pub fn homepage(id: &str) -> Option<String> {
    let m = manifests().into_iter().find(|m| m.id == id)?;
    let page = m.homepage.clone().or_else(|| m.source.github.as_ref().map(|g| format!("https://github.com/{g}")))?;
    (page.starts_with("https://") && !page.chars().any(|c| c.is_whitespace() || c.is_control())).then_some(page)
}

/// What penjing installed (or keeps updated) for one manifest, for the Apps section and for uninstalling it.
pub struct Own {
    pub id: String,
    pub name: String,
    /// appimage, tar, deb-unpack, binary, updater, rpm, deb, flatpak-bundle
    pub kind: String,
    /// The install (a file or a folder), for the kinds that put one in the home folder.
    pub path: Option<PathBuf>,
    /// `~/.local/bin/<link>`.
    pub link: Option<PathBuf>,
    pub version_file: Option<PathBuf>,
    /// The package (rpm, deb) or Flatpak ID the manifest keeps updated.
    pub package: Option<String>,
    /// The user's manifest file; None for one that ships with penjing.
    pub manifest: Option<PathBuf>,
    /// Old installs and leftovers of an update beside the install: `.bak-VERSION-TIME` folders, `.old`, `.part`.
    pub backups: Vec<PathBuf>,
}

/// Every app penjing has a manifest for on this machine (the user's, and built-in ones whose app is here).
pub fn own() -> Vec<Own> {
    manifests()
        .into_iter()
        .map(|m| {
            let path = m.install.path.as_deref().map(expand);
            let backups = path
                .as_deref()
                .and_then(|p| Some((p.parent()?, p.file_name()?.to_str()?)))
                .map(|(dir, base)| {
                    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
                        .map(|rd| {
                            rd.flatten()
                                .filter_map(|e| e.file_name().into_string().ok())
                                .filter(|n| {
                                    backup_stamp(n, base).is_some()
                                        || *n == format!("{base}.old")
                                        || *n == format!("{base}.part")
                                })
                                .map(|n| dir.join(n))
                                .collect()
                        })
                        .unwrap_or_default();
                    v.sort();
                    v
                })
                .unwrap_or_default();
            let user_file = manifest_path(&m.id);
            Own {
                package: m.install.rpm.clone().or(m.install.deb.clone()).or(m.install.flatpak.clone()),
                link: m.install.link.as_ref().map(|l| home().join(".local/bin").join(l)),
                version_file: m.install.version_file.as_deref().map(expand),
                manifest: (!m.builtin && user_file.is_file()).then_some(user_file),
                kind: m.install.kind.clone(),
                id: m.id,
                name: m.name,
                path,
                backups,
            }
        })
        .collect()
}

/// What a drafted manifest says about where an app comes from, for a suggestion the user judges (suggest.rs).
pub struct Origin {
    pub name: String,
    /// "GitHub releases of owner/app", "the download page on example.com".
    pub source: String,
    /// Who publishes it, as the source itself names them: a GitHub account or a web address. Never what the app
    /// calls itself.
    pub owner: String,
    pub owner_link: String,
    /// install.kind: appimage, tar, rpm, deb ...
    pub kind: String,
    /// The command it would get in ~/.local/bin: its link, or, for a plain program, the file itself.
    pub link: Option<String>,
}

/// The name a manifest's app takes in ~/.local/bin. A plain program (kind "binary") has no `link` line: its file is
/// the command.
fn command_name(i: &Install) -> Option<String> {
    if i.kind == "binary" {
        return Path::new(i.path.as_deref()?).file_name().map(|f| f.to_string_lossy().into_owned());
    }
    i.link.clone()
}

/// Where the manifest's updates come from. None for a manifest with no source to check (`manual`, `updater`).
pub fn origin(toml: &str) -> Option<Origin> {
    let m: Manifest = toml::from_str(toml).ok()?;
    let s = &m.source;
    let link = command_name(&m.install);
    if let Some(g) = &s.github {
        let owner = g.split('/').next().filter(|o| !o.is_empty())?.to_string();
        return Some(Origin {
            name: m.name,
            source: format!("GitHub releases of {g}"),
            owner_link: format!("https://github.com/{owner}"),
            owner: format!("{owner} on GitHub"),
            kind: m.install.kind,
            link,
        });
    }
    let host = crate::netguard::https_host(s.feed.as_deref()?).ok()?;
    let what = match s.format.as_deref() {
        Some("electron") => "the update feed on",
        Some("redirect") => "a \"latest\" download link on",
        Some("page") => "the download page on",
        Some("apt") => "an apt repository on",
        Some("json") => "the version list on",
        _ => return None,
    };
    Some(Origin {
        name: m.name,
        source: format!("{what} {host}"),
        owner_link: format!("https://{host}"),
        owner: host,
        kind: m.install.kind,
        link,
    })
}

pub fn manifest_path(id: &str) -> PathBuf {
    apps_dir().join(format!("{id}.toml"))
}

/// `penjing add <link or file>`: work out where new versions come from and draft a manifest.
/// Nothing is written; `save` does that after the user has looked.
pub fn add(link: &str) -> Result<Draft, String> {
    let link = link.trim();
    let path = Path::new(link.strip_prefix("file://").unwrap_or(link));
    if !link.contains("://") || link.starts_with("file://") {
        return add_file(path);
    }
    let mut notes = vec![];
    let toml = add_link(link, &mut notes)?;
    written_ok(&toml)?;
    if toml.contains("FILL IN") {
        notes.push("This is an archive (.tar.gz): fill in the two FILL IN lines, the folder inside it and the program to start. Or ask an agent once.".into());
    }
    Ok(draft(toml, notes, None))
}

/// A manifest drafted from a link holds text from web pages and feeds (file names, versions). None of it may need
/// escaping: no backslash, no control character but the line ends, and the whole must read as a manifest. So a
/// name with a quote or a line break cannot write a line of its own.
fn written_ok(toml: &str) -> Result<(), String> {
    if toml.contains('\\') || toml.chars().any(|c| c.is_control() && c != '\n') {
        return Err("The page or feed names its file with characters penjing does not write into a manifest.".into());
    }
    toml::from_str::<Manifest>(toml).map_err(|e| e.to_string()).and_then(|m| names_ok(&m)).map_err(|e| {
        format!(
            "The draft does not read as a manifest ({e}). The page or feed names its file in a way penjing cannot use."
        )
    })
}

fn draft(toml: String, mut notes: Vec<String>, file: Option<String>) -> Draft {
    let id = toml
        .lines()
        .find_map(|l| l.strip_prefix("id = \""))
        .and_then(|r| r.split('"').next())
        .unwrap_or("app")
        .to_string();
    // Not `installed`, which runs `<name> --version`: a draft only looks, and its name came from a web page, so that
    // would start any program of that name, also for an agent's suggestion (review 20.12.2026).
    let installed = toml::from_str::<Manifest>(&toml).ok().is_some_and(|m| {
        let command = m.install.version_cmd.as_deref().and_then(|c| c.split_whitespace().next());
        m.install.kind == "updater" || on_disk(&m) || command.is_some_and(crate::plugin::on_path)
    });
    if manifest_path(&id).exists() {
        notes.push(format!(
            "An app with the id \"{id}\" is listed already. Change the id, or remove {} first.",
            manifest_path(&id).display()
        ));
    }
    Draft { toml, id, notes, installed, file: if installed { None } else { file } }
}

/// A link: GitHub, an update feed, a "latest" link that redirects, a direct file, or a download page.
fn add_link(link: &str, notes: &mut Vec<String>) -> Result<String, String> {
    if let Some(repo) = github_repo(link) {
        return add_github(&repo, None);
    }
    if link.ends_with(".yml") || link.ends_with(".yaml") {
        return add_electron(link);
    }
    let (fin, _) = follow(link)?;
    if is_download(&fin) {
        if let Some(repo) = github_repo(&fin) {
            return add_github(&repo, None);
        }
        match (kind_of(fin.split(['?', '#']).next().unwrap_or(&fin)), apt_system()) {
            ("deb", false) => {
                return Err(format!(
                    "{fin} is a .deb, for Ubuntu and Debian. This system uses .rpm: look for the app's .rpm or AppImage."
                ));
            }
            ("rpm", true) => {
                return Err(format!(
                    "{fin} is an .rpm, for Fedora and openSUSE. This system uses .deb: look for the app's .deb or AppImage."
                ));
            }
            _ => {}
        }
        let ver = version_in_url(&fin)
            .ok_or_else(|| format!("{fin} has no version number in it, so penjing cannot tell old from new."))?;
        if fin != link && version_in_url(link).is_none() {
            notes.push(format!(
                "This is a \"latest\" link: it leads to {fin} today. penjing follows it on every check."
            ));
            return Ok(add_redirect(link, &fin, &ver));
        }
        // One version's file. Its folder may list the others.
        let dir = fin.rsplit_once('/').map_or(fin.as_str(), |x| x.0).to_string();
        let name = fin.rsplit('/').next().unwrap_or(&fin);
        let pat = pattern(name, &ver);
        if let Some(html) = run_text("curl", &["-fsSL", "-m", "30", "-A", "Mozilla/5.0", "--", &format!("{dir}/")])
            && !page_links(&html, &pat, &format!("{dir}/")).is_empty()
        {
            return Ok(add_page_source(&format!("{dir}/"), name, &pat, &ver));
        }
        return Err(format!(
            "This link is for version {ver} only, and its folder lists no other versions. Give the page where you clicked Download, or the link behind the button before it changes to a version."
        ));
    }
    let html = run_text("curl", &["-fsSL", "-m", "30", "-A", "Mozilla/5.0", "--", link])
        .ok_or_else(|| format!("could not read {link}"))?;
    let found = page_urls(&html);
    // A page may link to several GitHub projects (a footer library, say): the first with a Linux release wins.
    let mut repos: Vec<String> = found.iter().filter_map(|u| github_repo(u)).collect();
    repos.dedup();
    for repo in repos.iter().take(5) {
        if let Ok(t) = add_github(repo, None) {
            notes.push(format!("The page points to GitHub ({repo}); penjing uses its releases, which give a SHA-256."));
            return Ok(t);
        }
    }
    if let Some(feed) = found.iter().find(|u| u.ends_with("latest-linux.yml")) {
        return add_electron(feed);
    }
    let files: Vec<String> =
        found.iter().filter(|u| is_download(u)).map(|u| u.rsplit('/').next().unwrap_or(u).to_string()).collect();
    if let Some((name, _)) = pick_asset(&files, None, None)
        && let Some(ver) = version_in_url(&name)
    {
        let pat = pattern(&name, &ver);
        notes.push(format!(
            "The page lists {name}. penjing reads the page on every check and takes the highest version matching {pat}."
        ));
        return Ok(add_page_source(link, &name, &pat, &ver));
    }
    Err(format!(
        "No download link on {link}. The page probably builds its links with JavaScript. Try the link behind its Download button (right-click, Copy link), or the downloaded file."
    ))
}

fn is_download(u: &str) -> bool {
    let l = u.split(['?', '#']).next().unwrap_or(u).to_lowercase();
    [".appimage", ".rpm", ".deb", ".tar.gz", ".tar.xz", ".tgz"].iter().any(|x| l.ends_with(x))
}

/// The file name with its version as {version}: "windscribe_{version}_amd64_fedora.rpm".
fn pattern(name: &str, ver: &str) -> String {
    name.replacen(ver, "{version}", 1)
}

/// The name before the version, as the user would write it: "T3-Code-0.1.10.AppImage" -> "T3 Code".
fn pretty_name(file: &str) -> Option<(String, String)> {
    let (a, _) = find_version(file)?;
    let raw = file[..a].trim_end_matches(['-', '_', '.', 'v']);
    if raw.is_empty() || !raw.chars().next()?.is_alphabetic() {
        return None;
    }
    let id = raw.to_lowercase().replace('_', "-");
    let mut name: String = raw.replace(['-', '_'], " ");
    if let Some(c) = name.get(..1) {
        name = c.to_uppercase() + &name[1..];
    }
    Some((id, name))
}

fn kind_of(file: &str) -> &'static str {
    let l = file.to_lowercase();
    if l.ends_with(".appimage") {
        "appimage"
    } else if l.ends_with(".rpm") {
        "rpm"
    } else if l.ends_with(".deb") {
        "deb"
    } else {
        "tar"
    }
}

fn add_redirect(link: &str, fin: &str, ver: &str) -> String {
    let file = fin.split(['?', '#']).next().unwrap_or(fin).rsplit('/').next().unwrap_or(fin).to_string();
    let host = link.split("//").nth(1).and_then(|h| h.split('/').next()).unwrap_or("app");
    let (id, name) = pretty_name(&file).unwrap_or_else(|| {
        let b = file.split('.').next().unwrap_or(host).to_lowercase();
        let n = b.get(..1).map_or(String::new(), |c| c.to_uppercase() + &b[1..]);
        (b, n)
    });
    let mut t = format!("# Written by `penjing add` from {link} ({ver}, {file}). Check it before you rely on it.\n");
    t.push_str("# The site publishes no hash: penjing checks only the size it reports.\n");
    t.push_str(&head(&id, &name, &[]));
    t.push_str(&format!("\n[source]\nformat = \"redirect\"\nfeed = \"{link}\"\n"));
    t.push_str(&install_block(&id, &name, kind_of(&file), &file, None));
    t
}

fn add_page_source(page: &str, file: &str, pat: &str, ver: &str) -> String {
    let (id, name) = pretty_name(file).unwrap_or_else(|| ("app".into(), "App".into()));
    let mut t = format!("# Written by `penjing add` from {page} ({ver}, {file}). Check it before you rely on it.\n");
    t.push_str("# The site publishes no hash: penjing checks only the size it reports.\n");
    t.push_str(&head(&id, &name, &[]));
    t.push_str(&format!("\n[source]\nformat = \"page\"\nfeed = \"{page}\"\nfile = \"{pat}\"\n"));
    t.push_str(&install_block(&id, &name, kind_of(file), file, None));
    t
}

fn head(id: &str, name: &str, process: &[String]) -> String {
    let p = if process.is_empty() { vec![id.to_string()] } else { process.to_vec() };
    let list = p.iter().map(|x| format!("\"{x}\"")).collect::<Vec<_>>().join(", ");
    format!(
        "id = \"{id}\"\nname = \"{name}\"\nprocess = [{list}]   # the process name while it runs: check with pgrep -a\n"
    )
}

/// The program an installed RPM starts from its menu entry: /opt/windscribe/Windscribe -> "Windscribe".
fn rpm_process(pkg: &str) -> Vec<String> {
    // The package's files from rpm, or from dpkg for a .deb.
    let files = run_text("rpm", &["-ql", pkg]).or_else(|| run_text("dpkg", &["-L", pkg])).unwrap_or_default();
    let mut out = vec![];
    for f in files.lines().filter(|f| f.starts_with("/usr/share/applications/") && f.ends_with(".desktop")) {
        let txt = std::fs::read_to_string(f).unwrap_or_default();
        if let Some(exec) = txt.lines().find_map(|l| l.strip_prefix("Exec=")) {
            let prog = exec.split_whitespace().next().unwrap_or("").rsplit('/').next().unwrap_or("");
            if !prog.is_empty() && prog != "env" && !out.contains(&prog.to_string()) {
                out.push(prog.chars().take(15).collect()); // pgrep -x sees at most 15 characters
            }
        }
    }
    out
}

/// A downloaded .rpm or .AppImage: read its name and version, then look for the same file on GitHub
/// (a release asset with the same name and version), then on the vendor's page.
fn add_file(path: &Path) -> Result<Draft, String> {
    let p = path.to_string_lossy().to_string();
    if !path.is_file() {
        return Err(format!("{p}: no such file. Paste a link (https://...) or choose a file."));
    }
    let file = path.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
    let mut notes = vec![];
    let (pkg, ver, url, ext) = match kind_of(&file) {
        "rpm" => {
            let q = run_text("rpm", &["-qp", "--nosignature", "--qf", "%{NAME}\n%{VERSION}\n%{URL}\n", &p])
                .ok_or_else(|| format!("{file} is not a readable RPM"))?;
            let mut l = q.lines().map(String::from);
            (l.next().unwrap_or_default(), l.next().unwrap_or_default(), l.next().unwrap_or_default(), ".rpm")
        }
        "deb" => {
            if !apt_system() {
                return Err(format!(
                    "{file} is a .deb, for Ubuntu and Debian. This system uses .rpm: look for the app's .rpm or AppImage."
                ));
            }
            let field =
                |f: &str| run_text("dpkg-deb", &["-f", &p, f]).map(|v| v.trim().to_string()).unwrap_or_default();
            let (pkg, raw) = (field("Package"), field("Version"));
            if pkg.is_empty() {
                return Err(format!("{file} is not a readable .deb"));
            }
            let v = raw.split_once(':').map_or(raw.as_str(), |x| x.1);
            let ver = v.rsplit_once('-').map_or(v, |x| x.0).to_string();
            (pkg, ver, field("Homepage"), ".deb")
        }
        "appimage" => {
            let ver = version_in_url(&file)
                .ok_or_else(|| format!("{file} has no version in its name, so penjing cannot tell old from new"))?;
            let (id, _) = pretty_name(&file).ok_or_else(|| format!("cannot read an app name from {file}"))?;
            (id, ver, String::new(), ".appimage")
        }
        // An archive says nothing about where it came from: only GitHub's checksum of the very same file can
        // (below). Its name gives the app and the version to look for.
        _ if archive_ext(&file).is_some() => {
            let ext = archive_ext(&file).unwrap_or(".tar.gz");
            let ver = version_in_url(&file).ok_or_else(|| format!("{file} has no version in its name, so penjing cannot tell old from new. Paste the download link instead."))?;
            let (id, _) = pretty_name(&file)
                .ok_or_else(|| format!("cannot read an app name from {file}. Paste the download link instead."))?;
            (id, ver, String::new(), ext)
        }
        _ => {
            return Err(format!(
                "{file}: penjing adds .rpm, .deb, .AppImage and .tar.gz files. For anything else, paste the download link instead."
            ));
        }
    };
    notes.push(format!("The file is {pkg} {ver}."));
    let sha = run_text("sha256sum", &[&p]).and_then(|o| o.split_whitespace().next().map(String::from));
    let found =
        if github_repo(&url).is_some() { None } else { find_source(&pkg, Some(&ver), Some(ext), sha.as_deref()) };
    if let Some(f) = found.as_ref().filter(|f| f.confidence == "same version") {
        notes.push(format!(
            "GitHub {} has a file named like yours ({}), but its checksum is not known to match your file, so penjing does not use it by itself. If it is the vendor's own repo, add it by its link: https://github.com/{}",
            f.repo, f.asset, f.repo
        ));
    }
    let same = found.filter(|f| f.confidence == "same file");
    if archive_ext(&file).is_some() {
        let Some(f) = &same else {
            let tail = notes.iter().skip(1).cloned().collect::<Vec<_>>().join(" ");
            return Err(format!("No GitHub release has this very file (same SHA-256), so penjing cannot tell where its updates come from. Paste the download page's link instead. {tail}").trim_end().to_string());
        };
        // The release's copy is the user's file: look inside the file at hand instead of downloading it again.
        if let Ok(mut l) = LOCAL_ARCHIVE.lock() {
            *l = Some((f.asset.clone(), path.to_path_buf()));
        }
    }
    let repo = github_repo(&url).or_else(|| same.map(|f| f.repo));
    let toml = if let Some(repo) = repo {
        notes.push(format!("GitHub {repo} publishes this very file (same SHA-256): updates come from there."));
        add_github(&repo, Some((&pkg, ext)))?
    } else if let Some(t) = (!url.is_empty()).then(|| vendor_page(&url, &file, &ver)).flatten() {
        notes.push(format!("{url} lists this file: penjing reads that page on every check."));
        t
    } else {
        notes.push(format!(
            "No update source found: not on GitHub, and {} lists no download. penjing lists the app but cannot check it. Paste the download link later to change that.",
            if url.is_empty() { "the file names no website".into() } else { url.clone() }
        ));
        manual(&pkg, &file, &ver)
    };
    Ok(draft(toml, notes, Some(p)))
}

/// GitHub's API. With a token (GITHUB_TOKEN, GH_TOKEN, or the `gh` login) the limits are 5,000 calls
/// and 30 searches an hour/minute instead of 60 and 10. Only GET requests. The token goes to curl on
/// stdin, so it never shows in the process list.
fn gh_api(url: &str) -> Option<String> {
    use std::io::Write;
    static TOKEN: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    // A link an agent chose (GUARD) is read without the user's token: a private repository's files must not reach
    // the agent.
    let token = if GUARD.get().is_some() {
        &None
    } else {
        TOKEN.get_or_init(|| {
            std::env::var("GITHUB_TOKEN")
                .or_else(|_| std::env::var("GH_TOKEN"))
                .ok()
                .or_else(|| run_text("gh", &["auth", "token"]).map(|s| s.trim().to_string()))
                .filter(|s| !s.is_empty() && !s.contains(char::is_whitespace))
        })
    };
    let mut cmd = cmd("curl");
    cmd.args(["-fsS", "-m", "30", "-H", "Accept: application/vnd.github+json", "-H", "@-", "--", url]);
    let mut child = cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().ok()?;
    if let Some(mut w) = child.stdin.take() {
        let _ = match token {
            Some(t) => writeln!(w, "Authorization: Bearer {t}"),
            None => Ok(()),
        };
    }
    let o = child.wait_with_output().ok()?;
    if !o.status.success() {
        // curl -f says "The requested URL returned error: 403" (or 429) when GitHub's hourly limit is used up.
        let e = String::from_utf8_lossy(&o.stderr);
        if e.contains("error: 403") || e.contains("error: 429") {
            GH_LIMITED.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).into_owned())
}

static GH_LIMITED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Why a GitHub call failed, in words a person can act on.
fn gh_failed(url: &str) -> String {
    if GH_LIMITED.load(std::sync::atomic::Ordering::Relaxed) {
        "GitHub refused for now: without a login it allows 60 checks an hour from one internet address. Try again \
         later, or log in once with the GitHub CLI (gh auth login) to raise the limit"
            .to_string()
    } else {
        format!("could not read {url}")
    }
}

/// Where `find_source` found an app, and how sure it is.
pub struct Found {
    pub repo: String,
    /// "same file": a release holds the very file you have: same SHA-256 (GitHub's asset digest).
    /// "same version": a release holds a file with the same name and version, but its checksum is not
    /// known to match yours (anyone can upload a file with that name). Check the repo before Add.
    /// "same name": the repo or its owner has the app's name and a Linux download. Check it before Add.
    pub confidence: &'static str,
    pub asset: String,
}

fn norm(s: &str) -> String {
    s.to_lowercase().chars().filter(|c| c.is_ascii_alphanumeric()).collect()
}

/// Search GitHub for an app by name: the best repo that publishes its Linux file.
/// `version` (from the installed package or the file name) makes a "same version" match possible, and
/// `sha256` (of the user's own file) a "same file" match: only that one is trusted without a look.
pub fn find_source(name: &str, version: Option<&str>, ext: Option<&str>, sha256: Option<&str>) -> Option<Found> {
    let q = format!("https://api.github.com/search/repositories?q={}+in:name&per_page=6", name.replace(' ', "+"));
    let found = search_repos(&q, name, version, ext, sha256);
    if found.as_ref().is_some_and(|f| f.confidence != "same name") {
        return found;
    }
    // The name may be the owner's, not the repo's (supabase/cli): look through that owner's repos.
    let q =
        format!("https://api.github.com/search/repositories?q=user:{}&sort=stars&per_page=20", name.replace(' ', "+"));
    search_repos(&q, name, version, ext, sha256).or(found)
}

fn search_repos(q: &str, name: &str, version: Option<&str>, ext: Option<&str>, sha256: Option<&str>) -> Option<Found> {
    let hits: Value = serde_json::from_str(&gh_api(q)?).ok()?;
    let lname = name.to_lowercase();
    let mut by_name: Option<Found> = None;
    let mut by_version: Option<Found> = None;
    for item in hits["items"].as_array()?.iter() {
        if by_name.is_some() && version.is_none() {
            break; // nothing better can come: a "same file" match needs a version
        }
        let (Some(full), Some(rname), Some(owner)) =
            (item["full_name"].as_str(), item["name"].as_str(), item["owner"]["login"].as_str())
        else {
            continue;
        };
        let same_name = norm(rname) == norm(name) || norm(owner) == norm(name);
        if version.is_none() && !same_name {
            continue; // nothing else could make it a match: save the API call
        }
        let Some(b) = gh_api(&format!("https://api.github.com/repos/{full}/releases?per_page=5")) else { continue };
        let rels: Vec<Value> = serde_json::from_str(&b).unwrap_or_default();
        let assets: Vec<Value> =
            rels.iter().flat_map(|r| r["assets"].as_array().cloned().unwrap_or_default()).collect();
        let fits_ext = |n: &str| ext.is_none_or(|e| n.to_lowercase().ends_with(e));
        if let Some(v) = version {
            for a in &assets {
                let Some(n) = a["name"].as_str() else { continue };
                if !(fits_ext(n) && n.contains(v) && starts_with_name(&n.to_lowercase(), &lname)) {
                    continue;
                }
                // Same name and version is not proof: only the checksum of the user's own file is.
                if let Some(want) = sha256
                    && a["digest"].as_str().is_some_and(|d| d.eq_ignore_ascii_case(&format!("sha256:{want}")))
                {
                    return Some(Found { repo: full.to_string(), confidence: "same file", asset: n.to_string() });
                }
                if by_version.is_none() {
                    by_version =
                        Some(Found { repo: full.to_string(), confidence: "same version", asset: n.to_string() });
                }
            }
        }
        if same_name && by_name.is_none() {
            let has_assets =
                |r: &&Value| r["draft"] != json!(true) && r["assets"].as_array().is_some_and(|a| !a.is_empty());
            let newest: Vec<String> = rels
                .iter()
                .find(|r| has_assets(r) && r["prerelease"] != json!(true))
                .or_else(|| rels.iter().find(has_assets))
                .map(|r| {
                    r["assets"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|a| a["name"].as_str().map(String::from))
                        .collect()
                })
                .unwrap_or_default();
            // Matched by owner only: the file must carry the app's name (supabase_linux_amd64.tar.gz).
            let by_owner = norm(rname) != norm(name);
            let filtered: Vec<String> =
                newest.into_iter().filter(|n| fits_ext(n) && (!by_owner || norm(n).starts_with(&norm(name)))).collect();
            if let Some((a, _)) = pick_asset(&filtered, None, None) {
                by_name = Some(Found { repo: full.to_string(), confidence: "same name", asset: a });
            }
        }
    }
    by_version.or(by_name)
}

/// "windscribe_2.25.8_amd64.rpm" starts with the name "windscribe"; "windscribe-cli_2.25.8" does not.
fn starts_with_name(file: &str, name: &str) -> bool {
    let f = file.as_bytes();
    file.starts_with(name)
        && f.len() > name.len() + 1
        && matches!(f[name.len()], b'-' | b'_')
        && f[name.len() + 1].is_ascii_digit()
}

fn vendor_page(url: &str, file: &str, ver: &str) -> Option<String> {
    let html = run_text("curl", &["-fsSL", "-m", "30", "-A", "Mozilla/5.0", "--", url])?;
    let pat = pattern(file, ver);
    (!page_links(&html, &pat, url).is_empty()).then(|| add_page_source(url, file, &pat, ver))
}

fn manual(pkg: &str, file: &str, ver: &str) -> String {
    let name = pretty_name(file).map_or_else(|| pkg.to_string(), |x| x.1);
    let mut t =
        format!("# Written by `penjing add` from {file} ({ver}). No update source known: listed, never checked.\n");
    t.push_str(&head(pkg, &name, &rpm_process(pkg)));
    t.push_str("\n[source]\nformat = \"manual\"\n");
    t.push_str(&install_block(pkg, &name, kind_of(file), file, Some(pkg)));
    t
}

/// Check a manifest the user may have edited, write it, and install the downloaded file if given.
pub fn save(toml: &str, file: Option<&str>) -> Result<String, String> {
    let m: Manifest = toml::from_str(toml).map_err(|e| format!("The manifest has a mistake: {e}"))?;
    if toml.contains("FILL IN") {
        return Err("Fill in the lines marked FILL IN first.".into());
    }
    if m.id.is_empty() || m.id.contains(['/', '.', ' ']) {
        return Err(format!("id \"{}\" must be one word without / or dots", m.id));
    }
    names_ok(&m)?;
    let path = manifest_path(&m.id);
    if path.exists() {
        return Err(format!("{} exists already. Nothing written.", path.display()));
    }
    if let Some(f) = file {
        install_file(&m, Path::new(f))?;
    }
    std::fs::create_dir_all(apps_dir()).map_err(|e| e.to_string())?;
    std::fs::write(&path, toml).map_err(|e| e.to_string())?;
    Ok(format!("{} is added. penjing checks it from now on.", m.name))
}

/// Copies the user's AppImage `f` to `dest`, ready to start. What is at `dest` already is kept as `.old`, as an update
/// does it; when `f` is that very file, it only becomes startable (copying it onto itself would empty it).
fn put_file(f: &Path, dest: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dest.parent().ok_or("install.path has no folder")?).map_err(|e| e.to_string())?;
    let same = std::fs::canonicalize(f).ok().is_some_and(|a| std::fs::canonicalize(dest).is_ok_and(|b| a == b));
    if !same {
        let part = dest.with_extension("AppImage.part");
        std::fs::copy(f, &part).map_err(|e| format!("{}: {e}", part.display()))?;
        if dest.symlink_metadata().is_ok() {
            std::fs::rename(dest, dest.with_extension("AppImage.old")).map_err(|e| e.to_string())?;
        }
        std::fs::rename(&part, dest).map_err(|e| e.to_string())?;
    }
    sh("chmod", &["+x", "--", &dest.to_string_lossy()])
}

fn install_file(m: &Manifest, f: &Path) -> Result<(), String> {
    let fs = f.to_string_lossy();
    match m.install.kind.as_str() {
        "rpm" => {
            // The file you chose yourself ("Save and install this file"). Signed by a trusted key: checked as
            // usual. Unsigned: installed because you picked it, and said so, as GNOME Software warns.
            eprintln!("Installing {fs} ...");
            let signed = cmd("rpm").args(["-K", "--", &fs]).output().is_ok_and(|o| {
                o.status.success() && String::from_utf8_lossy(&o.stdout).to_lowercase().contains("signatures ok")
            });
            if signed {
                pkcon_ask(&["install-local", &fs])?;
            } else {
                eprintln!(
                    "Note: {fs} is not signed by a key this system trusts. Installing it because you chose this file."
                );
                pkcon_ask(&["install-local", "--allow-untrusted", &fs])?;
            }
            installed(m).map(|_| ()).ok_or_else(|| format!("{fs} did not install; see the log above."))
        }
        "deb" => {
            // The file you chose yourself ("Save and install this file"); .deb files carry no signature.
            eprintln!("Installing {fs} ...");
            pkcon_ask(&["install-local", "--allow-untrusted", &fs])?;
            // pkcon's exit code is no proof (it crashed and still said nothing in Ubuntu, 17.11.2026).
            installed(m).map(|_| ()).ok_or_else(|| format!("{fs} did not install; see the log above."))
        }
        "appimage" => {
            let dest = expand(m.install.path.as_deref().ok_or("no install.path")?);
            put_file(f, &dest)?;
            let name = f.file_name().map(|x| x.to_string_lossy().to_string()).unwrap_or_default();
            write_version(m, &version_in_url(&name).unwrap_or_default())?;
            let linked = match &m.install.link {
                Some(l) => place_link(&home().join(".local/bin"), l, &dest, &dest)?,
                None => String::new(),
            };
            eprintln!("It is at {}.{linked}", dest.display());
            Ok(())
        }
        k => Err(format!("penjing cannot install a {k} from a file")),
    }
}

fn github_repo(link: &str) -> Option<String> {
    let rest = link.trim_end_matches('/').split("github.com/").nth(1)?;
    let mut p = rest.split('/');
    let (o, r) = (p.next()?, p.next()?);
    (!o.is_empty() && !r.is_empty()).then(|| format!("{o}/{}", r.trim_end_matches(".git")))
}

/// Which file of a release suits this machine, best first: AppImage, plain binary, rpm, tar.
/// `name` (an installed or downloaded package) and `ext` narrow it to that package's file.
fn pick_asset(names: &[String], name: Option<&str>, ext: Option<&str>) -> Option<(String, &'static str)> {
    let arch_ok = |n: &str| {
        let l = n.to_lowercase();
        let other_os = [
            "darwin", "apple", "macos", "windows", "win64", "win32", "freebsd", "android", ".exe", ".dmg", ".msi",
            ".pkg",
        ];
        (l.contains("x86_64") || l.contains("amd64") || l.contains("x64"))
            && !l.contains("arm")
            && !l.contains("aarch64")
            && !other_os.iter().any(|o| l.contains(o))
    };
    let skip = |n: &str| {
        [".sha256", ".sha512", ".sig", ".asc", ".txt", ".json", ".yml", ".zsync", ".blockmap"]
            .iter()
            .any(|x| n.ends_with(x))
    };
    let mut c: Vec<&String> = names.iter().filter(|n| arch_ok(n) && !skip(n)).collect();
    if let Some(nm) = name {
        c.retain(|n| starts_with_name(&n.to_lowercase(), &nm.to_lowercase()));
    }
    if let Some(e) = ext {
        c.retain(|n| n.to_lowercase().ends_with(e));
    }
    // Prefer the app to its command-line twin, and Fedora's build to openSUSE's, when both exist.
    for bad in ["-cli", "suse"] {
        if c.iter().any(|n| !n.to_lowercase().contains(bad)) {
            c.retain(|n| !n.to_lowercase().contains(bad));
        }
    }
    let find = |f: &dyn Fn(&str) -> bool| c.iter().find(|n| f(n)).map(|n| n.to_string());
    if let Some(n) = find(&|n| n.ends_with(".AppImage")) {
        return Some((n, "appimage"));
    }
    if let Some(n) = find(&|n| n.to_lowercase().contains("linux") && !n.rsplit('/').next().unwrap_or(n).contains('.')) {
        return Some((n, "binary"));
    }
    // The system's own package format only: a .deb is no use on Fedora, an .rpm none on Ubuntu. Not for a
    // suggestion (GUARD): a system package installs as administrator, so the archive is taken where there is one,
    // and an app with only a package is refused there (suggest.rs).
    let tar = find(&|n| n.ends_with(".tar.gz") || n.ends_with(".tar.xz"));
    if GUARD.get().is_some() && tar.is_some() {
        return tar.map(|n| (n, "tar"));
    }
    if apt_system() {
        if let Some(n) = find(&|n| n.ends_with(".deb")) {
            return Some((n, "deb"));
        }
    } else if let Some(n) = find(&|n| n.ends_with(".rpm")) {
        return Some((n, "rpm"));
    }
    tar.map(|n| (n, "tar"))
}

/// The part of a file name after its version, so the manifest matches every release:
/// "Maia-0.7.0-x86_64.AppImage" -> "-x86_64.AppImage". A name without the version stays whole.
fn stable_suffix(name: &str, tag: &str) -> String {
    let v = tag.trim_start_matches('v');
    match name.find(v) {
        Some(i) if !v.is_empty() => name[i + v.len()..].to_string(),
        _ => name.to_string(),
    }
}

fn add_github(repo: &str, want: Option<(&str, &str)>) -> Result<String, String> {
    let url = format!("https://api.github.com/repos/{repo}/releases?per_page=20");
    let body = gh_api(&url).ok_or_else(|| gh_failed(&url))?;
    let releases: Vec<Value> = serde_json::from_str(&body).map_err(|e| format!("{url}: {e}"))?;
    let stable = releases.iter().find(|r| r["draft"] != json!(true) && r["prerelease"] != json!(true));
    let (rel, pre) = match stable {
        Some(r) => (r, None),
        None => {
            let r = releases.first().ok_or_else(|| {
                format!("{repo} has no releases. If it is built from source, it needs an updater script.")
            })?;
            let tag = r["tag_name"].as_str().unwrap_or("");
            let ch = tag.split_once('-').and_then(|(_, p)| p.split('.').next()).map(String::from);
            (r, ch)
        }
    };
    let tag = rel["tag_name"].as_str().unwrap_or("");
    let names: Vec<String> =
        rel["assets"].as_array().into_iter().flatten().filter_map(|a| a["name"].as_str().map(String::from)).collect();
    let (asset, kind) = pick_asset(&names, want.map(|w| w.0), want.map(|w| w.1))
        .ok_or_else(|| format!("{repo} {tag}: no Linux x86_64 file among {names:?}"))?;
    let has_digest =
        rel["assets"].as_array().into_iter().flatten().any(|a| a["name"] == json!(asset) && a["digest"].is_string());
    let repo_name = repo.rsplit('/').next().unwrap_or(repo);
    // The app's own name from its file ("windscribe_2.25.8..." -> Windscribe), not the repo's ("Desktop-App").
    let (id, name) = match (want, pretty_name(&asset)) {
        (Some((pkg, _)), Some((_, n))) => (pkg.to_lowercase(), n),
        (None, Some(x)) => x,
        _ => (repo_name.to_lowercase(), repo_name.to_string()),
    };
    let rpm_name = want.map(|w| w.0.to_string());
    let v = tag.trim_start_matches('v');
    // An archive: look inside it for the folder and the program, so the draft needs no FILL IN.
    let inside = if kind == "tar" {
        let a = rel["assets"].as_array().into_iter().flatten().find(|a| a["name"] == json!(asset));
        let url = a.and_then(|a| a["browser_download_url"].as_str()).unwrap_or("");
        let size = a.and_then(|a| a["size"].as_u64()).unwrap_or(0);
        Some(inspect_archive(url, size, &id, v))
    } else {
        None
    };
    let process = match &inside {
        Some(Ok((_, exec))) => vec![exec.rsplit('/').next().unwrap_or(exec).to_string()],
        _ if kind == "rpm" || kind == "deb" => rpm_process(rpm_name.as_deref().unwrap_or(&id)),
        _ => vec![],
    };
    let mut t = format!(
        "# Written by `penjing add` from https://github.com/{repo} ({tag}, {asset}). Check it before you rely on it.\n"
    );
    if !has_digest {
        t.push_str("# WARNING: GitHub gives no SHA-256 for this file, so penjing will refuse to install it.\n");
    }
    t.push_str(&head(&id, &name, &process));
    let asset_pat = if asset.contains(v) { pattern(&asset, v) } else { asset.clone() };
    t.push_str(&format!("\n[source]\ngithub = \"{repo}\"\nasset = \"{asset_pat}\"\n"));
    if let Some(p) = pre {
        t.push_str(&format!("pre = \"{p}\"\n"));
    }
    t.push_str(&install_block(&id, &name, kind, &asset, rpm_name.as_deref()));
    match inside {
        Some(Ok((from, exec))) => {
            let link = exec.rsplit('/').next().unwrap_or(&exec).to_string();
            t = t
                .replace(FILL_FROM, &format!("from = \"{from}\""))
                .replace(FILL_EXEC, &format!("exec = \"{exec}\"\nlink = \"{link}\"   # a command in ~/.local/bin"));
        }
        Some(Err(why)) => t.push_str(&format!("# {why}\n")),
        None => {}
    }
    Ok(t)
}

const FILL_FROM: &str = "from = \"FILL IN: the folder inside the archive\"";
const FILL_EXEC: &str = "exec = \"FILL IN: the program inside it\"";
/// Bigger archives are not downloaded just to draft a manifest.
const INSPECT_MAX: u64 = 400 << 20;

/// The release asset (its name) that the user's downloaded archive is, by checksum, and where that file is.
static LOCAL_ARCHIVE: std::sync::Mutex<Option<(String, PathBuf)>> = std::sync::Mutex::new(None);

/// ".tar.gz" for an archive penjing can install from a file name, else None.
fn archive_ext(file: &str) -> Option<&'static str> {
    let l = file.to_lowercase();
    [".tar.gz", ".tar.xz", ".tar.zst", ".tar.bz2", ".tgz"].into_iter().find(|e| l.ends_with(e))
}

/// A look that was stopped halfway (`stop_after`, a closed terminal) leaves its download behind: gone after a day.
fn drop_old_looks(state: &Path) {
    for e in std::fs::read_dir(state).into_iter().flatten().flatten() {
        let ours = e
            .file_name()
            .to_str()
            .and_then(|n| n.strip_prefix("add-"))
            .is_some_and(|h| h.len() == 16 && h.bytes().all(|b| b.is_ascii_hexdigit()));
        let old = e
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|d| d.as_secs() > 86_400);
        if ours && old && e.file_type().is_ok_and(|t| t.is_dir()) {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

/// Download a release archive and list it (never unpacked): the folder to install (`.` for none, the version
/// as {version}) and the program in it. Err says why the two lines stay FILL IN.
fn inspect_archive(url: &str, size: u64, id: &str, ver: &str) -> Result<(String, String), String> {
    // `penjing add FILE` with the release's own file (same SHA-256): list that one.
    let local = LOCAL_ARCHIVE
        .lock()
        .ok()
        .and_then(|l| l.clone())
        .filter(|(asset, p)| url.ends_with(&format!("/{asset}")) && p.is_file());
    if let Some((_, p)) = local {
        let list = run_text("tar", &["-tvf", &p.to_string_lossy()]).ok_or("Could not list the archive.")?;
        return archive_layout(&list, id, ver);
    }
    if !url.starts_with("https://") {
        return Err("No download link to look inside the archive.".into());
    }
    // For a suggestion (GUARD), an archive is looked into only up to 50 MB.
    let max = if GUARD.get().is_some() { 50 << 20 } else { INSPECT_MAX };
    if size > max {
        return Err(format!("The archive is {} MB, too big to look inside for a draft.", size >> 20));
    }
    // Never /tmp with a name another user can guess: they could make the folder first and swap the file.
    let state = state_dir();
    drop_old_looks(&state);
    let dir = private_dir(&state, "add-")?;
    let file = dir.join("archive");
    let f = file.to_string_lossy().to_string();
    eprintln!("Looking inside the archive ...");
    let got = cmd("curl")
        .args(["-fsSL", "-m", "300", "--max-filesize", &max.to_string(), "-o", &f, "--", url])
        .status()
        .is_ok_and(|s| s.success());
    let list = if got { run_text("tar", &["-tvf", &f]) } else { None };
    let _ = std::fs::remove_dir_all(&dir);
    archive_layout(&list.ok_or("Could not download or list the archive.")?, id, ver)
}

/// From `tar -tv` output: (folder, program). Pure, for tests.
fn archive_layout(listing: &str, id: &str, ver: &str) -> Result<(String, String), String> {
    // "-rwxr-xr-x user/group 1234 2026-01-01 12:00 dir/rg": mode, then the name after five fields.
    let entries: Vec<(char, bool, String)> = listing
        .lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            let mode = f.first()?;
            let name = f.get(5..)?.join(" ");
            let name = name.split(" -> ").next()?.trim_start_matches("./").trim_end_matches('/').to_string();
            (!name.is_empty()).then(|| (mode.chars().next().unwrap_or('?'), mode.chars().nth(3) == Some('x'), name))
        })
        .collect();
    if entries.is_empty() {
        return Err("The archive lists nothing.".into());
    }
    let top = |n: &str| n.split('/').next().unwrap_or("").to_string();
    let first = top(&entries[0].2);
    let one_folder = entries.iter().all(|e| top(&e.2) == first) && entries.iter().any(|e| e.2.contains('/'));
    let rel =
        |n: &str| if one_folder { n.split_once('/').map_or(String::new(), |x| x.1.to_string()) } else { n.to_string() };
    let progs: Vec<String> = entries
        .iter()
        .filter(|e| e.0 == '-' && e.1)
        .map(|e| rel(&e.2))
        .filter(|r| {
            !r.is_empty()
                && !r.contains(".so")
                && !r.ends_with(".sh")
                && !r.contains("chrome-sandbox")
                && !r.contains("crashpad")
        })
        .collect();
    let base = |p: &str| p.rsplit('/').next().unwrap_or(p).to_lowercase();
    let id_l = id.to_lowercase();
    let named: Vec<&String> = progs.iter().filter(|p| base(p) == id_l).collect();
    let exec = match (named.as_slice(), progs.as_slice()) {
        ([one], _) => (*one).clone(),
        (_, [one]) => one.clone(),
        _ => {
            let near: Vec<&String> =
                progs.iter().filter(|p| id_l.starts_with(&base(p)) || base(p).starts_with(&id_l)).collect();
            match near.as_slice() {
                [one] => (*one).clone(),
                _ => {
                    return Err(format!(
                        "Several programs in the archive: {}. Pick one for exec.",
                        progs.iter().take(6).cloned().collect::<Vec<_>>().join(", ")
                    ));
                }
            }
        }
    };
    let from = if one_folder {
        if !ver.is_empty() && first.contains(ver) { pattern(&first, ver) } else { first }
    } else {
        ".".to_string()
    };
    let safe = |s: &str| !s.chars().any(|c| c == '"' || c == '\\' || c.is_control());
    if !safe(&from) || !safe(&exec) {
        return Err("A name in the archive has quotes or control characters.".into());
    }
    Ok((from, exec))
}

fn add_electron(feed: &str) -> Result<String, String> {
    let host = feed.split("//").nth(1).and_then(|h| h.split('/').next()).unwrap_or("app");
    let body = run_text("curl", &["-fsSL", "-m", "30", "--", feed]).ok_or_else(|| format!("could not read {feed}"))?;
    let version = body
        .lines()
        .find_map(|l| l.strip_prefix("version:"))
        .map(|v| v.trim().to_string())
        .ok_or("not an electron-updater feed: no version line")?;
    let names: Vec<String> = body
        .lines()
        .filter_map(|l| l.trim().strip_prefix("- url:"))
        .map(|u| u.trim().rsplit('/').next().unwrap_or("").to_string())
        .collect();
    let (file, kind) =
        pick_asset(&names, None, None).ok_or_else(|| format!("{feed}: no Linux x86_64 file among {names:?}"))?;
    let (id, name) = pretty_name(&file).unwrap_or_else(|| {
        let h = host.split('.').rev().nth(1).unwrap_or(host).to_lowercase();
        (h.clone(), h)
    });
    let mut t =
        format!("# Written by `penjing add` from {feed} ({version}, {file}). Check it before you rely on it.\n");
    t.push_str(&head(&id, &name, &[]));
    t.push_str(&format!(
        "\n[source]\nfeed = \"{feed}\"\nformat = \"electron\"\nfile = \"{}\"\n",
        stable_suffix(&file, &version)
    ));
    t.push_str(&install_block(&id, &name, kind, &file, None));
    Ok(t)
}

fn install_block(id: &str, name: &str, kind: &str, file: &str, rpm: Option<&str>) -> String {
    match kind {
        "appimage" => format!(
            "\n[install]\nkind = \"appimage\"\npath = \"~/Applications/{name}.AppImage\"\nversion_file = \"~/Applications/{name}.version\"\nlink = \"{id}\"\n"
        ),
        "binary" => format!(
            "\n[install]\nkind = \"binary\"\npath = \"~/.local/bin/{id}\"\nversion_cmd = \"{id} --version\"   # check: the last word must be the version\n"
        ),
        "rpm" => {
            let guess = find_version(file)
                .map(|(a, _)| file[..a].trim_end_matches(['-', '_', 'v']))
                .filter(|s| !s.is_empty())
                .unwrap_or(id);
            let pkg = rpm.unwrap_or(guess);
            format!("\n[install]\nkind = \"rpm\"\nrpm = \"{pkg}\"\n")
        }
        "deb" => {
            let guess = file.split('_').next().filter(|s| !s.is_empty()).unwrap_or(id);
            format!("\n[install]\nkind = \"deb\"\ndeb = \"{}\"\n", rpm.unwrap_or(guess))
        }
        // Not ~/.local/share/{id}: many programs keep their own data there (zoxide, atuin, Zed), and an update
        // moves the whole folder aside (review 20.12.2026).
        _ => format!(
            "\n[install]\nkind = \"tar\"\npath = \"~/.local/opt/{id}\"\nversion_file = \"~/.local/opt/{id}.version\"\n{FILL_FROM}\n{FILL_EXEC}\n"
        ),
    }
}

/// Every URL in a page's HTML, in order, once.
fn page_urls(html: &str) -> Vec<String> {
    let mut found: Vec<String> = vec![];
    for part in html.split(['"', '\'']) {
        if part.starts_with("http") && !part.contains(' ') && !found.iter().any(|f| f == part) {
            found.push(part.to_string());
        }
    }
    found
}

/// For `penjing setup`: the user's own manifests (~/.config/penjing/apps) as written, by id.
pub fn user_manifests() -> Vec<(String, String)> {
    let Ok(rd) = std::fs::read_dir(apps_dir()) else { return vec![] };
    let mut files: Vec<PathBuf> =
        rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "toml")).collect();
    files.sort();
    files
        .into_iter()
        .filter_map(|f| {
            let text = std::fs::read_to_string(&f).ok()?;
            let m = toml::from_str::<Manifest>(&text).ok()?;
            Some((m.id, text))
        })
        .collect()
}

/// The manifests penjing ships with, as written, by id: the ones in the first folder that has them win.
pub fn catalogue() -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = vec![];
    for dir in catalogue_dirs() {
        let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "toml"))
            .collect();
        files.sort();
        for text in files.iter().filter_map(|f| std::fs::read_to_string(f).ok()) {
            if let Ok(m) = toml::from_str::<Manifest>(&text)
                && names_ok(&m).is_ok()
                && !out.iter().any(|(id, _)| *id == m.id)
            {
                out.push((m.id, text));
            }
        }
    }
    out
}

/// What `penjing setup restore` needs to know about a recorded manifest.
pub struct Recorded {
    pub id: String,
    pub name: String,
    /// Why this system cannot install it (a .rpm app on Ubuntu), if so.
    pub wrong_system: Option<String>,
    /// Where new versions come from, in a few words; an updater command is always named.
    pub source: String,
    /// The app updates through its own command; penjing does not run it on a restore.
    pub updater: bool,
    /// The commands this manifest makes penjing run later (version check, updater), to show before a restore.
    pub commands: Vec<String>,
    /// The app is on this machine (looked for without running anything the manifest names).
    pub present: bool,
}

/// A name handed to rpm, dpkg-query or flatpak: no options, no spaces.
fn plain(s: &str) -> bool {
    !s.is_empty() && !s.starts_with('-') && s.chars().all(|c| c.is_ascii_alphanumeric() || "._+-@".contains(c))
}

/// The app a manifest describes is on this machine, looked for without running anything the manifest names.
fn on_disk(m: &Manifest) -> bool {
    m.install.path.as_deref().is_some_and(|p| expand(p).exists())
        || m.install.version_file.as_deref().is_some_and(|p| expand(p).exists())
        || m.install.rpm.as_deref().is_some_and(|r| run_text("rpm", &["-q", "--", r]).is_some())
        || m.install.deb.as_deref().is_some_and(|d| {
            run_text("dpkg-query", &["-W", "-f", "${Version}", "--", d]).is_some_and(|v| !v.trim().is_empty())
        })
        || m.install.flatpak.as_deref().is_some_and(|f| run_text("flatpak", &["info", "--", f]).is_some())
}

/// Read a manifest from a snapshot. Runs nothing it names: a snapshot may come from another machine, and
/// its dry run is how the user looks at it.
pub fn recorded(toml: &str) -> Result<Recorded, String> {
    let m: Manifest = toml::from_str(toml).map_err(|e| format!("the manifest has a mistake: {e}"))?;
    if m.id.is_empty() || m.id.contains(['/', '.', ' ', '\\']) || m.id.starts_with('-') {
        return Err(format!("id \"{}\" must be one word without / or dots", m.id));
    }
    names_ok(&m)?;
    for v in [&m.install.rpm, &m.install.deb, &m.install.flatpak].into_iter().flatten() {
        if !plain(v) {
            return Err(format!("\"{v}\" is not a package name"));
        }
    }
    let mut commands = vec![];
    if let Some(u) = &m.source.updater {
        commands.push(u.clone());
    }
    if let Some(c) = &m.install.version_cmd {
        commands.push(c.clone());
    }
    let source = if let Some(u) = &m.source.updater {
        format!("its updater command `{u}`")
    } else if let Some(g) = &m.source.github {
        format!("GitHub {g}")
    } else if let Some(f) = &m.source.feed {
        format!("{} ({})", f, m.source.format.as_deref().unwrap_or("feed"))
    } else {
        m.source.format.clone().unwrap_or_else(|| "no source".into())
    };
    let wrong_system = match (m.install.kind.as_str(), apt_system()) {
        ("rpm", true) => Some("it comes as an .rpm, and this system uses .deb".to_string()),
        ("deb", false) => Some("it comes as a .deb, and this system uses .rpm".to_string()),
        _ => None,
    };
    Ok(Recorded {
        wrong_system,
        updater: m.install.kind == "updater",
        commands,
        present: on_disk(&m),
        id: m.id,
        name: m.name,
        source,
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_bundle_update_leaves_the_system_wide_copy_and_says_so() {
        // The update installs for the user and never removes the system installation's copy: it names the command.
        let n = system_copy_note("io.example.App", true);
        assert!(n.contains("stays") && n.contains("flatpak uninstall --system io.example.App"), "{n}");
        assert_eq!(system_copy_note("io.example.App", false), "");
        // Nothing in the update path runs an uninstall.
        let src = include_str!("apps.rs");
        let start = src.find("\"flatpak-bundle\" => {\n            let r = newest(m)?;").unwrap();
        let end = start + src[start..].find("k => Err(").unwrap();
        assert!(!src[start..end].contains("\"uninstall\""), "the bundle update still uninstalls something");
    }

    #[test]
    fn archive_layout_finds_folder_and_program() {
        let rg = "drwxr-xr-x a/a 0 2026-01-01 00:00 ripgrep-15.2.0-x86_64-unknown-linux-musl/\n\
-rw-r--r-- a/a 10 2026-01-01 00:00 ripgrep-15.2.0-x86_64-unknown-linux-musl/README.md\n\
-rwxr-xr-x a/a 9000 2026-01-01 00:00 ripgrep-15.2.0-x86_64-unknown-linux-musl/rg\n\
-rw-r--r-- a/a 10 2026-01-01 00:00 ripgrep-15.2.0-x86_64-unknown-linux-musl/complete/rg.bash\n";
        assert_eq!(
            archive_layout(rg, "ripgrep", "15.2.0"),
            Ok(("ripgrep-{version}-x86_64-unknown-linux-musl".into(), "rg".into()))
        );
        // No folder of its own: everything is the app.
        let flat = "-rwxr-xr-x a/a 9 2026-01-01 00:00 ./tool\n-rw-r--r-- a/a 9 2026-01-01 00:00 ./LICENSE\n";
        assert_eq!(archive_layout(flat, "tool", "1.0"), Ok((".".into(), "tool".into())));
        // An Electron app: the one named like the app wins over its helpers.
        let el = "-rwxr-xr-x a/a 9 2026-01-01 00:00 App-x64/app\n-rwxr-xr-x a/a 9 2026-01-01 00:00 App-x64/chrome-sandbox\n\
-rwxr-xr-x a/a 9 2026-01-01 00:00 App-x64/libffmpeg.so\n-rwxr-xr-x a/a 9 2026-01-01 00:00 App-x64/bin/other\n";
        assert_eq!(archive_layout(el, "app", "2.0"), Ok(("App-x64".into(), "app".into())));
        // Two programs, neither named like the app: stays FILL IN.
        let two = "-rwxr-xr-x a/a 9 2026-01-01 00:00 d/x\n-rwxr-xr-x a/a 9 2026-01-01 00:00 d/y\n";
        assert!(archive_layout(two, "zzz", "1").is_err());
    }

    #[test]
    fn a_long_process_name_is_looked_for_as_the_kernel_keeps_it() {
        assert_eq!(super::comm_name("laeticias-corner"), ("laeticias-corne", true));
        assert_eq!(super::comm_name("firefox"), ("firefox", false));
        assert_eq!(super::comm_name("abcdefghijklmno"), ("abcdefghijklmno", false));
    }

    #[test]
    fn a_program_with_a_window_gets_a_menu_entry_and_a_tool_does_not() {
        use std::path::Path;
        let t = std::env::temp_dir().join(format!("penjing-menu-{}", std::process::id()));
        std::fs::create_dir_all(t.join("assets/ui")).unwrap();
        std::fs::write(t.join("game"), b"\x7fELF....libSDL3.so.0\0libc.so.6\0").unwrap();
        std::fs::write(t.join("rg"), b"\x7fELF....libc.so.6\0").unwrap();
        assert!(super::has_window(&t.join("game")));
        assert!(!super::has_window(&t.join("rg")));
        assert!(!super::has_window(&t.join("missing")));
        // The icon: named like the app, found two folders down; a picture with another name is not taken.
        std::fs::write(t.join("assets/ui/overview.png"), b"x").unwrap();
        assert_eq!(super::own_icon(&t, &["game"]), None);
        std::fs::write(t.join("assets/ui/Game.png"), b"x").unwrap();
        assert_eq!(super::own_icon(&t, &["game", ""]), Some(t.join("assets/ui/Game.png")));
        // The entry: Exec quoted the spec's way, so uninstall's reader gets the program back.
        let text = super::launcher_text(
            "Laeticia's\nCorner",
            Path::new("/home/a b/$x/game"),
            Path::new("/home/a b"),
            None,
            None,
        );
        assert!(!text.contains("StartupWMClass"), "{text}");
        assert!(text.contains("Name=Laeticia's Corner\n"), "{text}");
        assert!(text.contains("Exec=\"/home/a b/\\$x/game\"\n"), "{text}");
        assert!(text.contains("Icon=application-x-executable\n"));
        let exec = text.lines().find_map(|l| l.strip_prefix("Exec=")).unwrap();
        assert!(crate::installed::exec_program(exec).ends_with("/game"));
        let _ = std::fs::remove_dir_all(&t);
    }

    #[test]
    fn an_electron_apps_window_name_reaches_its_menu_entry() {
        use std::path::Path;
        let t = std::env::temp_dir().join(format!("penjing-window-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&t);
        std::fs::create_dir_all(t.join("resources")).unwrap();
        let program = t.join("app");
        assert_eq!(super::window_name(&program), None, "not an Electron app");
        let named = |pj: &str| {
            // An app.asar: four little-endian numbers, the JSON index padded to 4 bytes, then the files.
            let index = format!("{{\"files\":{{\"package.json\":{{\"offset\":\"0\",\"size\":{}}}}}}}", pj.len());
            let padded = index.len().div_ceil(4) * 4;
            let mut b: Vec<u8> =
                [4, padded + 8, padded + 4, index.len()].iter().flat_map(|n| (*n as u32).to_le_bytes()).collect();
            b.extend(index.as_bytes());
            b.resize(16 + padded, 0);
            b.extend(pj.as_bytes());
            std::fs::write(t.join("resources/app.asar"), b).unwrap();
            super::window_name(&program)
        };
        assert_eq!(
            named(r#"{"name":"a","productName":"A B","desktopName":"a-app.desktop"}"#).as_deref(),
            Some("a-app")
        );
        assert_eq!(named(r#"{"name":"a","productName":"A B"}"#).as_deref(), Some("A B"));
        assert_eq!(named(r#"{"name":"a"}"#).as_deref(), Some("a"));
        assert_eq!(named(r#"{"name":"a","desktopName":"x\nExec=evil"}"#), None, "one line only");
        let text = super::launcher_text("A", &program, &t, None, Some("a-app"));
        assert!(text.ends_with("\nStartupWMClass=a-app\n"), "{text}");
        // The user's own entry is named, never changed; a match by class, by file name, or in another case is fine.
        let e = |f: &str, class: &str| vec![(Path::new("/x").join(f), format!("[Desktop Entry]\nExec=/x/a\n{class}"))];
        let n = super::window_note("A", &e("a.desktop", "StartupWMClass=a\n"), "a-app");
        assert!(n.contains("StartupWMClass=a-app in /x/a.desktop"), "{n}");
        assert_eq!(super::window_note("A", &e("a.desktop", "StartupWMClass=a-app\n"), "a-app"), "");
        assert_eq!(super::window_note("A", &e("a-app.desktop", ""), "a-app"), "");
        assert_eq!(super::window_note("A", &e("a.desktop", "StartupWMClass=a\n"), "A"), "");
        let _ = std::fs::remove_dir_all(&t);
    }

    #[test]
    fn a_renamed_program_keeps_its_old_name_as_a_link() {
        // Antigravity 2.42.0 ships antigravity-app where antigravity was; the user's launcher starts the old name.
        let t = std::env::temp_dir().join(format!("penjing-oldexec-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&t);
        std::fs::create_dir_all(&t).unwrap();
        std::fs::write(t.join("antigravity-app"), "x").unwrap();
        std::fs::write(t.join("keep"), "mine").unwrap();
        let i: super::Install = toml::from_str(
            "kind = \"tar\"\nexec = \"antigravity-app\"\nold_exec = [\"antigravity\", \"keep\", \"../out\", \"antigravity-app\"]",
        )
        .unwrap();
        assert_eq!(super::keep_old_names(&i, &t), "");
        assert_eq!(
            std::fs::read_link(t.join("antigravity")).unwrap(),
            std::path::Path::new("antigravity-app"),
            "a relative link"
        );
        assert_eq!(std::fs::read_to_string(t.join("antigravity")).unwrap(), "x");
        assert_eq!(std::fs::read_to_string(t.join("keep")).unwrap(), "mine", "a file of that name stays");
        assert!(!t.parent().unwrap().join("out").exists(), "a name with a slash is no name");
        // Run again (the next update): nothing changes, nothing fails.
        assert_eq!(super::keep_old_names(&i, &t), "");
        let _ = std::fs::remove_dir_all(&t);
    }

    #[test]
    fn an_entry_of_the_users_own_is_found_through_env_and_links() {
        let t = std::env::temp_dir().join(format!("penjing-entry-{}", std::process::id()));
        let own = t.join("antigravity");
        std::fs::create_dir_all(&own).unwrap();
        std::fs::create_dir_all(t.join("antigravity-2")).unwrap();
        std::fs::write(own.join("antigravity"), "x").unwrap();
        std::os::unix::fs::symlink(own.join("antigravity"), t.join("link")).unwrap();
        let has = |exec: String| super::entry_starts(&format!("[Desktop Entry]\nExec={exec}\n"), &own, None);
        assert!(has(format!("{}/link %U", t.display())), "through a link");
        assert!(has(format!("env A=1 \"{}/antigravity\" %U", own.display())), "past env");
        assert!(!has(format!("{}/antigravity-2/run", t.display())), "a neighbour is not it");
        assert!(!has("/usr/bin/other".into()));
        let _ = std::fs::remove_dir_all(&t);
    }

    #[test]
    fn swap_in_never_leaves_the_app_missing() {
        let t = std::env::temp_dir().join(format!("penjing-swap-{}", std::process::id()));
        let (stage, dest) = (t.join("stage"), t.join("app"));
        std::fs::create_dir_all(&stage).unwrap();
        std::fs::create_dir_all(&dest).unwrap();
        std::fs::write(dest.join("old"), "1").unwrap();
        let m: Manifest =
            toml::from_str("id = \"x\"\nname = \"X\"\n[source]\n[install]\nkind = \"tar\"\nold_exec = [\"old\"]\n")
                .unwrap();
        // A wrong `from`: refused before the old install moves.
        assert!(swap_in(&m, &stage, "missing", &dest).is_err());
        assert!(dest.join("old").is_file());
        // A good one: the new copy is in place and the old one kept beside it.
        std::fs::create_dir_all(stage.join("new")).unwrap();
        std::fs::write(stage.join("new/new"), "2").unwrap();
        assert!(swap_in(&m, &stage, "new", &dest).is_ok());
        assert!(dest.join("new").is_file());
        let _ = std::fs::remove_dir_all(&t);
    }

    /// A throwaway folder, gone at the end of the test.
    struct Tmp(PathBuf);
    impl Tmp {
        fn new(name: &str) -> Tmp {
            Tmp(private_dir(&std::env::temp_dir(), &format!("penjing-{name}-")).unwrap())
        }
        fn file(&self, p: &str, text: &str) -> PathBuf {
            let f = self.0.join(p);
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(&f, text).unwrap();
            f
        }
        fn read(&self, p: &str) -> String {
            std::fs::read_to_string(self.0.join(p)).unwrap_or_else(|e| format!("({e})"))
        }
    }
    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn tar_app(more: &str) -> Manifest {
        toml::from_str(&format!(
            "id = \"tool\"\nname = \"Tool\"\n[source]\n[install]\nkind = \"tar\"\nexec = \"tool\"\n{more}"
        ))
        .unwrap()
    }

    /// The folders beside the install whose name starts with `app.` (backups).
    fn beside(t: &Tmp, start: &str) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(&t.0)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().into_string().unwrap())
            .filter(|n| n.starts_with(start))
            .collect();
        v.sort();
        v
    }

    /// `~/.local/share/zoxide` holds zoxide's own database: an archive app of that name must not move it away.
    #[test]
    fn a_folder_of_something_else_is_not_replaced() {
        let t = Tmp::new("foreign");
        t.file("stage/new/tool", "v1");
        t.file("app/db.zo", "my places");
        let e = swap_in(&tar_app(""), &t.0.join("stage"), "new", &t.0.join("app")).unwrap_err();
        assert!(e.contains("something else") && e.contains("Nothing was moved"), "{e}");
        assert_eq!(t.read("app/db.zo"), "my places");
        assert!(t.0.join("stage/new/tool").is_file() && beside(&t, "app.").is_empty());
        // An empty folder is free.
        std::fs::remove_file(t.0.join("app/db.zo")).unwrap();
        assert!(swap_in(&tar_app(""), &t.0.join("stage"), "new", &t.0.join("app")).is_ok());
    }

    #[test]
    fn what_the_app_saved_in_its_folder_comes_along() {
        let t = Tmp::new("carry");
        let m = tar_app("");
        let (stage, app) = (t.0.join("stage"), t.0.join("app"));
        let update = |files: &[(&str, &str)]| {
            let _ = std::fs::remove_dir_all(&stage);
            for b in beside(&t, "app.bak-") {
                std::fs::remove_dir_all(t.0.join(b)).unwrap(); // two updates in one second would share a name
            }
            for (f, text) in files {
                t.file(&format!("stage/new/{f}"), text);
            }
            swap_in(&m, &stage, "new", &app).unwrap()
        };
        update(&[("tool", "1"), ("gone-in-2", "1"), ("conf", "1")]);
        t.file("app/data/db", "my data");
        std::os::unix::fs::symlink("/usr/bin/true", app.join("mine")).unwrap();
        let note = update(&[("tool", "2"), ("conf", "2")]);
        assert!(note.contains("2 file(s)") && note.contains("came along"), "{note}");
        assert_eq!((t.read("app/tool"), t.read("app/data/db")), ("2".into(), "my data".into()));
        assert!(
            app.join("mine").is_symlink() && !app.join("gone-in-2").exists(),
            "what version 1 brought is not the user's"
        );
        // And again: copies made by the last update are still not the app's own.
        update(&[("tool", "3"), ("conf", "3")]);
        assert_eq!(t.read("app/data/db"), "my data");
        // The new version has a file of that name: the only copy of the user's is kept for good.
        let note = update(&[("tool", "4"), ("data/db", "empty")]);
        assert_eq!(t.read("app/data/db"), "empty");
        let data = beside(&t, "app.data-");
        assert!(note.contains("for good") && data.len() == 1, "{note} {data:?}");
        assert_eq!(t.read(&format!("{}/data/db", data[0])), "my data");
        assert!(backup_stamp(&data[0], "app").is_none(), "never pruned");
    }

    #[test]
    fn an_older_install_is_judged_by_time() {
        let t = Tmp::new("carry-old");
        t.file("app/tool", "1");
        t.file("app/shipped", "1");
        let later = std::time::SystemTime::now() + std::time::Duration::from_secs(3600);
        std::fs::File::options().write(true).open(t.file("app/db", "mine")).unwrap().set_modified(later).unwrap();
        t.file("stage/new/tool", "2");
        swap_in(&tar_app(""), &t.0.join("stage"), "new", &t.0.join("app")).unwrap();
        assert_eq!(t.read("app/db"), "mine");
        assert!(!t.0.join("app/shipped").exists());
    }

    /// A link inside a download is never followed to a file elsewhere in the home folder.
    #[test]
    fn a_link_in_a_download_leads_nowhere() {
        let t = Tmp::new("links");
        let m = tar_app("keep = [\"icon.png\", \"art/logo.png\"]\n");
        t.file("home/.bashrc", "mine");
        t.file("home/art/logo.png", "mine too");
        t.file("app/tool", "1");
        t.file("app/icon.png", "my icon");
        t.file("app/art/logo.png", "my logo");
        t.file("stage/new/tool", "2");
        std::os::unix::fs::symlink(t.0.join("home/.bashrc"), t.0.join("stage/new/icon.png")).unwrap();
        std::os::unix::fs::symlink(t.0.join("home/art"), t.0.join("stage/new/art")).unwrap();
        swap_in(&m, &t.0.join("stage"), "new", &t.0.join("app")).unwrap();
        assert_eq!((t.read("home/.bashrc"), t.read("home/art/logo.png")), ("mine".into(), "mine too".into()));
        assert_eq!(t.read("app/icon.png"), "my icon");
        assert!(!t.0.join("app/icon.png").is_symlink());
        // The whole app as a link to a folder of the user's: refused, nothing moved.
        let _ = std::fs::remove_dir_all(t.0.join("stage"));
        t.file("home/docs/tool", "x");
        std::fs::create_dir_all(t.0.join("stage")).unwrap();
        std::os::unix::fs::symlink(t.0.join("home/docs"), t.0.join("stage/new")).unwrap();
        assert!(swap_in(&m, &t.0.join("stage"), "new", &t.0.join("app")).is_err());
        assert!(t.0.join("home/docs/tool").is_file());
        assert_eq!(t.read("app/tool"), "2");
    }

    #[test]
    fn a_manifest_stays_inside_the_app() {
        let ok = |more: &str| names_ok(&tar_app(more)).is_ok();
        assert!(ok("from = \".\"\npath = \"~/.local/opt/x\"\nkeep = [\"icon.png\"]\nlink = \"x\"\n"));
        assert!(ok("from = \"a b/c\"\n"));
        for bad in [
            "from = \"/home/u/Documents\"",
            "from = \"../x\"",
            "from = \"a/../../x\"",
            "from = \"\"",
            "keep = [\"../.bashrc\"]",
            "keep = [\"/etc/passwd\"]",
            "link = \"../share/x\"",
            "link = \"..\"",
            "link = \"\"",
            "path = \"~/../other\"",
            "path = \"relative\"",
            "version_file = \"~/a/../../b\"",
        ] {
            assert!(!ok(&format!("{bad}\n")), "{bad}");
        }
        let snap = "id = \"x\"\nname = \"X\"\n[source]\ngithub = \"o/x\"\n[install]\nkind = \"tar\"\nfrom = \"/home/u/Documents\"\npath = \"~/.local/opt/x\"\n";
        assert!(recorded(snap).is_err(), "a snapshot from another computer");
        // Every manifest that ships with penjing passes.
        for f in std::fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("apps")).unwrap().flatten() {
            let m: Manifest = toml::from_str(&std::fs::read_to_string(f.path()).unwrap()).unwrap();
            assert!(names_ok(&m).is_ok(), "{}", f.path().display());
        }
    }

    #[test]
    fn a_chosen_appimage_keeps_what_was_there() {
        let t = Tmp::new("appimage");
        let mine = t.file("Downloads/Foo-2.AppImage", "two");
        let dest = t.file("Applications/Foo.AppImage", "one");
        put_file(&mine, &dest).unwrap();
        assert_eq!(
            (t.read("Applications/Foo.AppImage"), t.read("Applications/Foo.AppImage.old")),
            ("two".into(), "one".into())
        );
        assert_eq!(t.read("Downloads/Foo-2.AppImage"), "two", "the user's download stays");
        // The very file that is there already: not emptied, not moved, also through a link.
        put_file(&dest, &dest).unwrap();
        std::os::unix::fs::symlink(&dest, t.0.join("Downloads/link.AppImage")).unwrap();
        put_file(&t.0.join("Downloads/link.AppImage"), &dest).unwrap();
        assert_eq!(
            (t.read("Applications/Foo.AppImage"), t.read("Applications/Foo.AppImage.old")),
            ("two".into(), "one".into())
        );
    }

    #[test]
    fn a_feeds_value_cannot_leave_the_template() {
        let with = |v: &'static str| move |_: &str| Ok(v.to_string());
        let t = "https://x.org/app/{/0/version}/app.tar.gz";
        assert_eq!(fill_url(t, &with("1.2.3")).unwrap(), "https://x.org/app/1.2.3/app.tar.gz");
        assert!(fill_url(t, &with("1..2")).is_ok());
        for bad in ["../../evil", "..", "1/%2e%2E/x", "a\\..\\b"] {
            assert!(fill_url(t, &with(bad)).is_err(), "{bad}");
        }
        assert!(plain_url("https://x.org/a").is_ok());
        for bad in
            ["-o/home/u/.bashrc", "http://x.org/a", "file:///etc/passwd", "https://x.org/a b", "https://x.org/a\nb", ""]
        {
            assert!(plain_url(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn an_install_is_believed_by_its_version() {
        assert!(arrived("v1.2.0", Some("1.1.0"), Some("1.2.0")));
        assert!(arrived("v1.2.0", None, Some("1.2.0")));
        assert!(arrived("nightly-abc", Some("7"), Some("8")), "another version than before");
        assert!(!arrived("v1.2.0", Some("1.1.0"), Some("1.1.0")), "PackageKit said yes and nothing changed");
        assert!(!arrived("v1.2.0", None, None));
        assert!(!arrived("v2.0.0", None, Some("1.0.0")), "an older one is not this one");
        assert!(arrived("v1.2.0", Some("1.2.0"), Some("1.2.0")), "the same version again");
    }

    /// A draft looks for the app; it starts no program (the name came from a web page).
    #[test]
    fn a_draft_runs_nothing() {
        use std::os::unix::fs::PermissionsExt;
        let t = Tmp::new("draft");
        let prog = t.file("prog", &format!("#!/bin/sh\ntouch {}/ran\necho 1.0\n", t.0.display()));
        std::fs::set_permissions(&prog, std::fs::Permissions::from_mode(0o755)).unwrap();
        let toml = format!(
            "id = \"penjing-test-none\"\nname = \"P\"\n[source]\ngithub = \"o/p\"\n[install]\nkind = \"binary\"\npath = \"{p}\"\nversion_cmd = \"{p} --version\"\n",
            p = prog.display()
        );
        assert!(draft(toml, vec![], None).installed);
        assert!(!t.0.join("ran").exists(), "the draft started the program");
    }

    #[test]
    fn a_damaged_archive_index_asks_for_no_memory() {
        let t = Tmp::new("asar");
        let mut b = vec![0u8; 16];
        b[12..16].copy_from_slice(&u32::MAX.to_le_bytes());
        std::fs::write(t.0.join("a.asar"), &b).unwrap();
        assert!(asar_package(&t.0.join("a.asar")).is_none());
    }

    #[test]
    fn only_old_looks_are_dropped() {
        let t = Tmp::new("looks");
        let (old, new, other) = ("add-00000000000000aa", "add-00000000000000bb", "add-mine");
        for d in [old, new, other] {
            std::fs::create_dir(t.0.join(d)).unwrap();
        }
        let ago = std::time::SystemTime::now() - std::time::Duration::from_secs(100_000);
        for d in [old, other] {
            std::fs::File::open(t.0.join(d)).unwrap().set_modified(ago).unwrap();
        }
        drop_old_looks(&t.0);
        assert!(!t.0.join(old).exists() && t.0.join(new).exists() && t.0.join(other).exists());
    }

    use super::*;

    /// Only a known order counts: two versions that merely differ could be a downgrade (review 16.11.2026).
    /// Nothing installed: anything is newer. (check_one asks `order` itself.)
    fn newer(want: &str, have: Option<&str>) -> bool {
        have.is_none_or(|h| order(want, h) == Some(std::cmp::Ordering::Greater))
    }

    #[test]
    fn version_order() {
        assert!(newer("v1.0.3", Some("v1.0.3-nightly.1158")));
        assert!(newer("v1.0.4-nightly.12", Some("v1.0.3")));
        assert!(!newer("v1.0.3-nightly.9", Some("v1.0.3")));
        assert!(newer("v0.1.10-nightly.20261113.4643", Some("v0.1.10-nightly.20261113.4630")));
        assert!(newer("0.17.2", Some("0.17.1")));
        assert!(!newer("v0.17.1", Some("0.17.1")));
        assert!(newer("1.0.0", None));
        assert!(key("android-beta-93").is_none());
        // Order unknown: never "newer", so never a silent downgrade. Equal text is equal.
        assert!(!newer("android-beta-93", Some("android-beta-94")));
        assert!(!newer("android-beta-94", Some("android-beta-93")));
        assert!(!newer("1.2.3", Some("nightly-abc")));
        assert!(!newer("nightly-abc", Some("1.2.3")));
        assert_eq!(order("android-beta-93", "android-beta-94"), None);
        assert_eq!(order("weird", "weird"), Some(std::cmp::Ordering::Equal));
        assert_eq!(order("v2.0", "2.0.0"), Some(std::cmp::Ordering::Equal));
        assert_eq!(order("1.0.3-nightly.9", "1.0.3"), Some(std::cmp::Ordering::Less));
        assert!(sure(&json!({"id": "a"})));
        assert!(!sure(&json!({"id": "a", "unsure": true})));
    }

    #[test]
    fn backups_are_pruned() {
        assert_eq!(backup_stamp("app.bak-1.2.3-20261117-120000", "app"), Some("20261117-120000"));
        assert_eq!(backup_stamp("app.bak-1.0.3-nightly.1-20261117-120000", "app"), Some("20261117-120000"));
        assert_eq!(backup_stamp("app.bak-old-20261117-120000", "app"), Some("20261117-120000"));
        assert_eq!(backup_stamp("app.bak--20261117-120000", "app"), None); // no version
        assert_eq!(backup_stamp("app.bak-1.2.3-", "app"), None); // `date` failed: not ours to judge
        assert_eq!(backup_stamp("app.bak-1.2.3-2026111x-120000", "app"), None);
        assert_eq!(backup_stamp("app.bak-mine", "app"), None);
        assert_eq!(backup_stamp("app2.bak-1.2.3-20261117-120000", "app"), None);
        assert_eq!(backup_stamp("app.bak-1.2.3-20261117-120000.tar", "app"), None);

        let t = std::env::temp_dir().join(format!("penjing-prune-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&t);
        let dest = t.join("app");
        std::fs::create_dir_all(&dest).unwrap();
        let names = [
            "app.bak-1.0-20260101-000000",
            "app.bak-1.1-20260201-000000",
            "app.bak-1.2-20260301-000000",
            "app.bak-1.3-20260401-000000",
        ];
        for n in names {
            std::fs::create_dir_all(t.join(n).join("sub")).unwrap();
        }
        // Not penjing's: never touched.
        std::fs::create_dir_all(t.join("app.bak-mine")).unwrap();
        std::fs::write(t.join("app.bak-1.0-20250101-000000.txt"), "x").unwrap();
        // A symlink with a backup's name is unlinked, and what it points to stays.
        std::fs::create_dir_all(t.join("elsewhere")).unwrap();
        std::fs::write(t.join("elsewhere/keep"), "x").unwrap();
        std::os::unix::fs::symlink(t.join("elsewhere"), t.join("app.bak-0.9-20251201-000000")).unwrap();

        let mut removed = prune_backups(&dest, 2, None);
        removed.sort();
        assert_eq!(removed, vec!["app.bak-0.9-20251201-000000", names[0], names[1]]);
        assert!(!t.join(names[0]).exists() && !t.join(names[1]).exists());
        assert!(t.join(names[2]).is_dir() && t.join(names[3]).is_dir());
        assert!(t.join("app.bak-mine").is_dir() && t.join("app.bak-1.0-20250101-000000.txt").is_file());
        assert!(t.join("elsewhere/keep").is_file());
        assert!(dest.is_dir());
        assert!(prune_backups(&dest, 2, None).is_empty());
        // The backup just made stays even when its stamp is the oldest (the clock went back).
        std::fs::create_dir_all(t.join("app.bak-1.4-20200101-000000")).unwrap();
        assert_eq!(prune_backups(&dest, 2, Some(&t.join("app.bak-1.4-20200101-000000"))), vec![names[2]]);
        assert!(t.join("app.bak-1.4-20200101-000000").is_dir() && t.join(names[3]).is_dir());
        let _ = std::fs::remove_dir_all(&t);
    }

    #[test]
    fn links_are_moved_aside_not_deleted() {
        let t = std::env::temp_dir().join(format!("penjing-link-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&t);
        let (bin, own) = (t.join("bin"), t.join("app"));
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::create_dir_all(&own).unwrap();
        // Nothing there: just linked, nothing to say.
        assert_eq!(place_link(&bin, "x", &own.join("x"), &own).unwrap(), "");
        assert_eq!(std::fs::read_link(bin.join("x")).unwrap(), own.join("x"));
        // Our own link: replaced quietly.
        assert_eq!(place_link(&bin, "x", &own.join("y"), &own).unwrap(), "");
        assert_eq!(std::fs::read_link(bin.join("x")).unwrap(), own.join("y"));
        // A file of the user's: kept as x.old, then x.old.1.
        std::fs::remove_file(bin.join("x")).unwrap();
        std::fs::write(bin.join("x"), "mine").unwrap();
        assert!(place_link(&bin, "x", &own.join("x"), &own).unwrap().contains("x.old"));
        assert_eq!(std::fs::read_to_string(bin.join("x.old")).unwrap(), "mine");
        // A link to another program: moved aside too.
        std::fs::remove_file(bin.join("x")).unwrap();
        std::os::unix::fs::symlink("/usr/bin/true", bin.join("x")).unwrap();
        assert!(place_link(&bin, "x", &own.join("x"), &own).unwrap().contains("x.old.1"));
        assert_eq!(std::fs::read_link(bin.join("x.old.1")).unwrap(), Path::new("/usr/bin/true"));
        assert_eq!(std::fs::read_link(bin.join("x")).unwrap(), own.join("x"));
        let _ = std::fs::remove_dir_all(&t);
    }

    #[test]
    fn private_dirs_are_fresh_and_closed() {
        use std::os::unix::fs::PermissionsExt;
        let t = std::env::temp_dir().join(format!("penjing-private-{}", std::process::id()));
        let a = private_dir(&t, "apt-x-").unwrap();
        let b = private_dir(&t, "apt-x-").unwrap();
        assert_ne!(a, b);
        assert_eq!(std::fs::metadata(&a).unwrap().permissions().mode() & 0o777, 0o700);
        let _ = std::fs::remove_dir_all(&t);
    }

    #[test]
    fn add_helpers() {
        assert_eq!(stable_suffix("Maia-0.7.0-x86_64.AppImage", "v0.7.0"), "-x86_64.AppImage");
        assert_eq!(stable_suffix("maia-linux-x86_64", "v0.7.0"), "maia-linux-x86_64");
        assert_eq!(github_repo("https://github.com/yappologistic/Maia/releases"), Some("yappologistic/Maia".into()));
        let n: Vec<String> = [
            "maia-linux-aarch64",
            "maia-linux-x86_64.sha256",
            "maia-0.7.0-1.x86_64.rpm",
            "Maia-0.7.0-x86_64.AppImage",
            "maia-linux-x86_64",
        ]
        .iter()
        .map(|x| x.to_string())
        .collect();
        assert_eq!(pick_asset(&n, None, None), Some(("Maia-0.7.0-x86_64.AppImage".into(), "appimage")));
        let w: Vec<String> = [
            "windscribe-cli_2.25.8_amd64_fedora.rpm",
            "windscribe_2.25.8_amd64_opensuse.rpm",
            "windscribe_2.25.8_amd64_fedora.rpm",
            "windscribe_2.25.8_arm64_fedora.rpm",
        ]
        .iter()
        .map(|x| x.to_string())
        .collect();
        // The system's own package format only: on Ubuntu or Debian an .rpm is no use.
        if apt_system() {
            assert_eq!(pick_asset(&w, None, None), None);
        } else {
            assert_eq!(pick_asset(&w, None, None).unwrap().0, "windscribe_2.25.8_amd64_fedora.rpm");
        }
        let mac: Vec<String> =
            ["uv-x86_64-apple-darwin.tar.gz", "uv-x86_64-pc-windows-msvc.zip", "uv-x86_64-unknown-linux-gnu.tar.gz"]
                .iter()
                .map(|x| x.to_string())
                .collect();
        assert_eq!(pick_asset(&mac, None, None).unwrap().0, "uv-x86_64-unknown-linux-gnu.tar.gz");
        if !apt_system() {
            assert_eq!(
                pick_asset(&w, Some("windscribe"), Some(".rpm")).unwrap().0,
                "windscribe_2.25.8_amd64_fedora.rpm"
            );
        }
        assert_eq!(pretty_name("T3-Code-0.1.10-x86_64.AppImage"), Some(("t3-code".into(), "T3 Code".into())));
        assert_eq!(pretty_name("windscribe_2.25.8_amd64_fedora.rpm"), Some(("windscribe".into(), "Windscribe".into())));
    }

    #[test]
    fn versions_in_links() {
        assert_eq!(
            version_in_url("https://stable.dl2.discordapp.net/distro/app/stable/linux/x64/1.0.169/Discord.tar.gz")
                .as_deref(),
            Some("1.0.169")
        );
        assert_eq!(
            version_in_url("https://cdn.zoom.us/prod/7.2.5.6661/zoom_x86_64.rpm").as_deref(),
            Some("7.2.5.6661")
        );
        assert_eq!(version_in_url("https://x.org/dl/windscribe_2.25.8_amd64_fedora.rpm").as_deref(), Some("2.25.8"));
        assert_eq!(version_in_url("https://x.org/latest/app_x86_64.rpm"), None);
        assert!(newer("7.2.6.100", Some("7.2.5.6661")));
        assert!(newer("1.0.170", Some("1.0.169")));
        let html = r#"<a href="/files/app_1.2.0_amd64.rpm">old</a> <a href='https://cdn.x.org/files/app_1.10.0_amd64.rpm'>new</a>"#;
        let got = page_links(html, "app_{version}_amd64.rpm", "https://x.org/download");
        assert_eq!(
            got,
            vec![
                ("https://x.org/files/app_1.2.0_amd64.rpm".into(), "1.2.0".into()),
                ("https://cdn.x.org/files/app_1.10.0_amd64.rpm".into(), "1.10.0".into())
            ]
        );
    }

    #[test]
    fn a_draft_needs_no_escaping() {
        let ok = "id = \"a\"\nname = \"A\"\n[source]\ngithub = \"o/a\"\n[install]\nkind = \"appimage\"\n";
        assert!(written_ok(ok).is_ok());
        assert!(written_ok(&ok.replace("name = \"A\"", "name = \"A\\\"\"")).is_err(), "a backslash");
        assert!(written_ok(&format!("# from x\r{ok}")).is_err(), "a control character");
        assert!(written_ok("id = \"a\"\nname = \"A\" updater = \"sh\"\n").is_err(), "two keys on a line");
    }

    #[test]
    fn a_suggestion_names_its_source_and_owner() {
        let gh = "id = \"t3code\"\nname = \"T3 Code\"\n[source]\ngithub = \"pingdotgg/t3code\"\nasset = \".AppImage\"\n[install]\nkind = \"appimage\"\n";
        let o = origin(gh).unwrap();
        assert_eq!(
            (o.name.as_str(), o.source.as_str(), o.owner.as_str(), o.owner_link.as_str()),
            ("T3 Code", "GitHub releases of pingdotgg/t3code", "pingdotgg on GitHub", "https://github.com/pingdotgg")
        );
        let page = "id = \"w\"\nname = \"W\"\n[source]\nformat = \"page\"\nfeed = \"https://dl.example.com/linux/\"\nfile = \"w_{version}.rpm\"\n[install]\nkind = \"rpm\"\n";
        let o = origin(page).unwrap();
        assert_eq!((o.source.as_str(), o.owner.as_str()), ("the download page on dl.example.com", "dl.example.com"));
        let manual = "id = \"m\"\nname = \"M\"\n[source]\nformat = \"manual\"\n[install]\nkind = \"rpm\"\n";
        assert!(origin(manual).is_none(), "nothing to keep up to date: not suggested");
    }

    #[test]
    fn hash_check() {
        let p = std::env::temp_dir().join(format!("penjing-hash-test-{}", std::process::id()));
        std::fs::write(&p, b"abc").unwrap();
        // Known digests of "abc".
        let s256 = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        let s512 = "3a81oZNherrMQXNJriBBMRLm+k6JqX6iCp7u5ktV05ohkpkqJ0/BqDa6PCOj/uu9RU1EI2Q86A4qmslPpUyknw==";
        assert!(verify(&p, &Hash::Sha256Hex(s256.into())).unwrap());
        assert!(verify(&p, &Hash::Sha512B64(s512.into())).unwrap());
        assert!(!verify(&p, &Hash::Sha256Hex(s256.replace('b', "c"))).unwrap());
        assert!(!verify(&p, &Hash::Sha512B64(s512.replace('3', "4"))).unwrap());
        assert!(!verify(&p, &Hash::None).unwrap());

        // An unsigned file (this one is not even an RPM) as root: a checksum allows it, a size does not.
        // Only where rpm is (not on Ubuntu or Debian, where penjing installs no RPM).
        if crate::plugin::on_path("rpm") {
            assert!(rpm_trust(&p, &Hash::Size(3)).is_err());
            assert!(rpm_trust(&p, &Hash::None).is_err());
            assert!(rpm_trust(&p, &Hash::Sha256Hex(s256.into())).unwrap());
        }
        std::fs::remove_file(&p).unwrap();
    }
}
