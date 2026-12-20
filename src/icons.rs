//! An app's own icon, found on this computer: no network, nothing downloaded.
//!
//! The window draws PNG and JPEG (CUI decodes them with stb_image) and cannot draw SVG, so a PNG is preferred
//! and an SVG is used only where a converter already on the system can make a PNG of it into penjing's cache
//! (`~/.cache/penjing/icons/`): `rsvg-convert`, else GdkPixbuf through `python3` (GNOME has both). With neither,
//! the icon is none and the window draws its generic one.
//!
//! Where it looks, best first:
//! 1. the desktop entry's `Icon=` in the icon theme: the current theme, then hicolor, in the user's, the
//!    system's and Flatpak's exported icon folders (a PNG of 48 to 128 px first, then larger, then smaller);
//! 2. `/usr/share/pixmaps`;
//! 3. Snap: the absolute path its desktop entry gives (`${SNAP}` read as `/snap/<name>/current`) and
//!    `/snap/<name>/current/meta/gui/`;
//! 4. the AppStream caches dnf, apt and Flatpak keep (`/usr/share/swcatalog/icons`, `/var/cache/swcatalog/icons`,
//!    `/usr/share/app-info/icons`, Flatpak's `appstream/*/*/active/icons`).
//!
//! Resolved paths are remembered in `~/.cache/penjing/icons/paths.json`; an entry whose file is gone is looked up
//! again.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Where to look. `Roots::system()` is this computer; tests build their own over a fake tree.
pub struct Roots {
    /// Theme names, best first (the current theme, then hicolor).
    pub themes: Vec<String>,
    /// Folders that hold `<theme>/<size>/<context>/<name>.png`.
    pub theme_dirs: Vec<PathBuf>,
    pub pixmaps: Vec<PathBuf>,
    /// Folders that hold `<WxH>/<name>.png` (an AppStream cache, one per origin).
    pub appstream: Vec<PathBuf>,
    /// `/snap`.
    pub snap_root: PathBuf,
    /// Converted SVGs and the path cache.
    pub cache: PathBuf,
    /// Make a PNG of an SVG with these (tried in order); empty: SVGs are not used.
    pub converters: Vec<Converter>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Converter {
    RsvgConvert,
    GdkPixbuf,
}

impl Roots {
    pub fn system() -> Roots {
        let home = crate::apps::home();
        let data_home = std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| home.join(".local/share"));
        let mut theme_dirs = vec![data_home.join("icons"), home.join(".icons")];
        for d in data_dirs() {
            theme_dirs.push(d.join("icons"));
        }
        theme_dirs.push("/var/lib/flatpak/exports/share/icons".into());
        theme_dirs.push(data_home.join("flatpak/exports/share/icons"));
        let mut appstream = vec![];
        for base in [
            "/usr/share/swcatalog/icons",
            "/var/cache/swcatalog/icons",
            "/usr/share/app-info/icons",
            "/var/lib/app-info/icons",
        ] {
            appstream.extend(children(Path::new(base)));
        }
        for fp in ["/var/lib/flatpak/appstream".into(), data_home.join("flatpak/appstream")] {
            for remote in children(&fp) {
                for arch in children(&remote) {
                    appstream.push(arch.join("active/icons"));
                }
            }
        }
        let mut themes = vec![];
        if let Some(t) = current_theme() {
            themes.push(t);
        }
        themes.push("hicolor".into());
        themes.dedup();
        let cache = std::env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| home.join(".cache"))
            .join("penjing/icons");
        let mut converters = vec![];
        if crate::plugin::on_path("rsvg-convert") {
            converters.push(Converter::RsvgConvert);
        }
        if crate::plugin::on_path("python3") {
            converters.push(Converter::GdkPixbuf);
        }
        Roots {
            themes,
            theme_dirs,
            pixmaps: vec!["/usr/share/pixmaps".into(), "/usr/local/share/pixmaps".into()],
            appstream,
            snap_root: "/snap".into(),
            cache,
            converters,
        }
    }
}

pub(crate) fn data_dirs() -> Vec<PathBuf> {
    let v = std::env::var("XDG_DATA_DIRS").unwrap_or_default();
    let mut out: Vec<PathBuf> = v.split(':').filter(|d| d.starts_with('/')).map(PathBuf::from).collect();
    for d in ["/usr/local/share", "/usr/share"] {
        if !out.iter().any(|o| o == Path::new(d)) {
            out.push(d.into());
        }
    }
    out
}

fn children(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect())
        .unwrap_or_default();
    v.sort();
    v
}

/// The desktop's icon theme (GNOME's setting); None when it cannot be read.
fn current_theme() -> Option<String> {
    let o = Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", "icon-theme"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    let t = String::from_utf8_lossy(&o.stdout).trim().trim_matches('\'').to_string();
    (o.status.success() && !t.is_empty() && !t.contains('/')).then_some(t)
}

/// What `size_dir` is, in pixels: "48x48" and "48x48@2" are 48 (and 96); "64" is 64. None for "scalable" and others.
fn pixels(size_dir: &str) -> Option<u32> {
    let (base, scale) = size_dir.split_once('@').map_or((size_dir, "1"), |(b, s)| (b, s));
    let w = base.split('x').next()?.parse::<u32>().ok()?;
    if w == 0 || base.split('x').nth(1).is_some_and(|h| h.parse::<u32>().ok() != Some(w)) {
        return None;
    }
    Some(w * scale.parse::<u32>().ok().filter(|s| (1..=4).contains(s))?)
}

/// Lower is better: 48 to 128 px, the nearest to 64 first; then bigger (it is scaled down well); then smaller.
fn score(px: u32) -> u32 {
    match px {
        48..=128 => px.abs_diff(64),
        129.. => 1000 + px,
        _ => 2000 - px,
    }
}

const PICTURE: [&str; 3] = ["png", "jpg", "jpeg"];

fn is_picture(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| PICTURE.contains(&e.to_ascii_lowercase().as_str()))
}

fn is_svg(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("svg"))
}

/// The file `name.EXT` for a picture extension in `dir`.
fn picture_in(dir: &Path, name: &str) -> Option<PathBuf> {
    PICTURE.iter().map(|e| dir.join(format!("{name}.{e}"))).find(|p| p.is_file())
}

/// Best (score, path) for `name` in one theme folder, in either layout: `<size>/<context>/` (hicolor, Adwaita)
/// or `<context>/<size>/` (Breeze).
fn in_theme(theme: &Path, name: &str) -> (Option<(u32, PathBuf)>, Option<PathBuf>) {
    let mut best: Option<(u32, PathBuf)> = None;
    let mut svg: Option<PathBuf> = None;
    let mut consider = |px: u32, p: PathBuf| {
        let s = score(px);
        if best.as_ref().is_none_or(|(b, _)| s < *b) {
            best = Some((s, p));
        }
    };
    for first in children(theme) {
        let fname = first.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string();
        if fname == "scalable" {
            for ctx in children(&first) {
                if ctx.file_name().is_some_and(|c| c == "apps") {
                    let p = ctx.join(format!("{name}.svg"));
                    if p.is_file() {
                        svg.get_or_insert(p);
                    }
                }
            }
        } else if let Some(px) = pixels(&fname) {
            if let Some(p) = picture_in(&first.join("apps"), name) {
                consider(px, p);
            }
        } else if fname == "apps" {
            for size in children(&first) {
                let sname = size.file_name().and_then(|n| n.to_str()).unwrap_or("");
                if let Some(px) = pixels(sname) {
                    if let Some(p) = picture_in(&size, name) {
                        consider(px, p);
                    }
                    let p = size.join(format!("{name}.svg"));
                    if p.is_file() {
                        svg.get_or_insert(p);
                    }
                }
            }
        }
    }
    (best, svg)
}

/// Best (score, path) for `name` in an AppStream icon folder (`<WxH>/<name>.png`, or apt's `<pkg>_<name>.png`).
fn in_appstream(dir: &Path, name: &str) -> Option<(u32, PathBuf)> {
    let mut best: Option<(u32, PathBuf)> = None;
    for size in children(dir) {
        let Some(px) = size.file_name().and_then(|n| n.to_str()).and_then(pixels) else { continue };
        let mut found = picture_in(&size, name);
        if found.is_none()
            && let Ok(rd) = std::fs::read_dir(&size)
        {
            // apt names them "<package>_<icon>.png": the part after the first underscore must be the icon, exactly.
            found = rd.flatten().map(|e| e.path()).find(|p| {
                is_picture(p)
                    && p.file_stem()
                        .and_then(|s| s.to_str())
                        .is_some_and(|s| s.split_once('_').is_some_and(|(_, rest)| rest == name))
            });
        }
        if let Some(p) = found {
            let s = score(px);
            if best.as_ref().is_none_or(|(b, _)| s < *b) {
                best = Some((s, p));
            }
        }
    }
    best
}

/// A snap's own icon folder, `/snap/<name>/current/meta/gui/`: the first of `stems` that is a picture; an SVG is noted.
fn snap_gui(r: &Roots, snap: &str, stems: &[&str], svg: &mut Option<PathBuf>) -> Option<PathBuf> {
    let gui = r.snap_root.join(snap).join("current/meta/gui");
    for stem in stems {
        if let Some(p) = picture_in(&gui, stem) {
            return Some(p);
        }
        let sv = gui.join(format!("{stem}.svg"));
        if sv.is_file() {
            svg.get_or_insert(sv);
        }
    }
    None
}

/// Makes a PNG of `svg` in the cache and returns it. The file name carries the source's path, size and time, so
/// a changed icon is converted again and an unchanged one never is.
fn convert(r: &Roots, svg: &Path) -> Option<PathBuf> {
    if r.converters.is_empty() {
        return None;
    }
    let md = std::fs::metadata(svg).ok()?;
    let mtime =
        md.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
    let key = fnv(&format!("{}|{}|{}", svg.display(), md.len(), mtime));
    let stem = svg.file_stem().and_then(|s| s.to_str()).unwrap_or("icon");
    let stem: String = stem.chars().filter(|c| c.is_ascii_alphanumeric() || "._-".contains(*c)).take(60).collect();
    let out = r.cache.join(format!("{stem}-{key:016x}-64.png"));
    if out.is_file() {
        return Some(out);
    }
    std::fs::create_dir_all(&r.cache).ok()?;
    let tmp = out.with_extension("part");
    for c in &r.converters {
        let ok = match c {
            Converter::RsvgConvert => Command::new("rsvg-convert")
                .args(["-w", "64", "-h", "64", "-o"])
                .arg(&tmp)
                .arg(svg)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|s| s.success()),
            Converter::GdkPixbuf => Command::new("python3")
                .args(["-I", "-c", PIXBUF, "64"])
                .arg(svg)
                .arg(&tmp)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|s| s.success()),
        };
        if ok && tmp.metadata().is_ok_and(|m| m.len() > 0) && std::fs::rename(&tmp, &out).is_ok() {
            return Some(out);
        }
        let _ = std::fs::remove_file(&tmp);
    }
    None
}

/// GdkPixbuf reads SVG through librsvg; python3-gobject is on every GNOME desktop.
const PIXBUF: &str = "import sys, gi\ngi.require_version('GdkPixbuf', '2.0')\nfrom gi.repository import GdkPixbuf\nn = int(sys.argv[1])\nGdkPixbuf.Pixbuf.new_from_file_at_size(sys.argv[2], n, n).savev(sys.argv[3], 'png', [], [])\n";

fn fnv(s: &str) -> u64 {
    s.bytes().fold(0xcbf29ce484222325, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3))
}

/// The icon for a desktop entry's `Icon=` value. `snap`: the snap's name, when the entry belongs to one.
pub fn resolve(r: &Roots, icon: &str, snap: Option<&str>) -> Option<PathBuf> {
    let icon = icon.trim();
    if icon.is_empty() || icon.contains('\0') {
        return None;
    }
    let mut svg: Option<PathBuf> = None;
    // A path: used as it is (a snap's `${SNAP}` is its mounted folder).
    let path = match (icon.strip_prefix("${SNAP}"), snap) {
        (Some(rest), Some(s)) => Some(r.snap_root.join(s).join("current").join(rest.trim_start_matches('/'))),
        _ if icon.starts_with('/') => Some(PathBuf::from(icon)),
        _ => None,
    };
    if let Some(p) = &path
        && p.is_file()
    {
        if is_picture(p) {
            return Some(p.clone());
        }
        if is_svg(p) {
            svg = Some(p.clone());
        }
    }
    if path.is_some() {
        // A path is not a theme name. Its file is gone or an SVG: a snap's own folder may still have it.
        let stem = path.as_deref().and_then(Path::file_stem).and_then(|s| s.to_str()).unwrap_or("icon").to_string();
        if let Some(s) = snap
            && let Some(p) = snap_gui(r, s, &[&stem, "icon", s], &mut svg)
        {
            return Some(p);
        }
        return svg.or_else(|| path.filter(|p| is_svg(p) && p.is_file())).and_then(|s| convert(r, &s));
    }
    let name = Path::new(icon)
        .extension()
        .and_then(|e| e.to_str())
        .filter(|e| PICTURE.contains(e) || *e == "svg" || *e == "xpm")
        .map_or(icon, |_| icon.rsplit_once('.').map_or(icon, |x| x.0));
    if name.is_empty() || name.contains('/') || name == "." || name == ".." {
        return None;
    }
    // 1. the theme: current, then hicolor, across every icon folder; the best size wins per theme
    for theme in &r.themes {
        let mut best: Option<(u32, PathBuf)> = None;
        for d in &r.theme_dirs {
            let (b, s) = in_theme(&d.join(theme), name);
            if let Some((sc, p)) = b
                && best.as_ref().is_none_or(|(x, _)| sc < *x)
            {
                best = Some((sc, p));
            }
            if let Some(s) = s {
                svg.get_or_insert(s);
            }
        }
        if let Some((_, p)) = best {
            return Some(p);
        }
    }
    // 2. pixmaps
    for d in &r.pixmaps {
        if let Some(p) = picture_in(d, name) {
            return Some(p);
        }
        let s = d.join(format!("{name}.svg"));
        if s.is_file() {
            svg.get_or_insert(s);
        }
    }
    // 3. snap
    if let Some(s) = snap
        && let Some(p) = snap_gui(r, s, &[name, "icon", s], &mut svg)
    {
        return Some(p);
    }
    // 4. AppStream caches
    let mut best: Option<(u32, PathBuf)> = None;
    for d in &r.appstream {
        if let Some((sc, p)) = in_appstream(d, name)
            && best.as_ref().is_none_or(|(x, _)| sc < *x)
        {
            best = Some((sc, p));
        }
    }
    if let Some((_, p)) = best {
        return Some(p);
    }
    // No PNG anywhere: the SVG found first, made a PNG.
    svg.and_then(|s| convert(r, &s))
}

/// Resolved paths, remembered between runs.
pub struct PathCache {
    file: PathBuf,
    map: BTreeMap<String, String>,
    dirty: bool,
}

impl PathCache {
    pub fn load(r: &Roots) -> PathCache {
        let file = r.cache.join("paths.json");
        let map = std::fs::read_to_string(&file).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        PathCache { file, map, dirty: false }
    }

    /// `resolve`, through the cache: a remembered path is used while its file is there.
    pub fn resolve(&mut self, r: &Roots, icon: &str, snap: Option<&str>) -> Option<PathBuf> {
        let key = format!("{icon}|{}", snap.unwrap_or(""));
        if let Some(p) = self.map.get(&key).map(PathBuf::from).filter(|p| p.is_file()) {
            return Some(p);
        }
        let found = resolve(r, icon, snap);
        match &found {
            Some(p) => {
                self.map.insert(key, p.to_string_lossy().into_owned());
                self.dirty = true;
            }
            None => {
                self.dirty |= self.map.remove(&key).is_some();
            }
        }
        found
    }

    pub fn save(&self) {
        if !self.dirty {
            return;
        }
        if let Some(dir) = self.file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let tmp = self.file.with_extension("part");
        if serde_json::to_string(&self.map).ok().is_some_and(|t| std::fs::write(&tmp, t).is_ok()) {
            let _ = std::fs::rename(&tmp, &self.file);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("penjing-icons-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn touch(root: &Path, rel: &str) -> PathBuf {
        let p = root.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, b"x").unwrap();
        p
    }

    fn roots(root: &Path) -> Roots {
        Roots {
            themes: vec!["Adwaita".into(), "hicolor".into()],
            theme_dirs: vec![root.join("home/icons"), root.join("usr/icons"), root.join("flatpak/icons")],
            pixmaps: vec![root.join("usr/pixmaps")],
            appstream: vec![
                root.join("swcatalog/icons/fedora"),
                root.join("flatpak/appstream/flathub/x86_64/active/icons"),
            ],
            snap_root: root.join("snap"),
            cache: root.join("cache"),
            converters: vec![],
        }
    }

    #[test]
    fn sizes_prefer_48_to_128_then_bigger_then_smaller() {
        assert!(score(64) < score(48) && score(48) < score(128));
        assert!(score(128) < score(256) && score(256) < score(512));
        assert!(score(512) < score(32) && score(32) < score(16));
        assert_eq!(pixels("48x48"), Some(48));
        assert_eq!(pixels("48x48@2"), Some(96));
        assert_eq!(pixels("64"), Some(64));
        assert_eq!(pixels("scalable"), None);
        assert_eq!(pixels("48x64"), None);
    }

    #[test]
    fn the_theme_gives_the_best_png() {
        let d = tree("theme");
        for s in ["16x16", "48x48", "256x256"] {
            touch(&d, &format!("usr/icons/hicolor/{s}/apps/foo.png"));
        }
        touch(&d, "usr/icons/hicolor/scalable/apps/foo.svg");
        let r = roots(&d);
        assert_eq!(resolve(&r, "foo", None).unwrap(), d.join("usr/icons/hicolor/48x48/apps/foo.png"));
        // The current theme beats hicolor, even at a worse size.
        touch(&d, "usr/icons/Adwaita/32x32/apps/foo.png");
        assert_eq!(resolve(&r, "foo", None).unwrap(), d.join("usr/icons/Adwaita/32x32/apps/foo.png"));
        // The user's folder is looked in too, and a bigger PNG there still loses to a PNG of 64 elsewhere.
        touch(&d, "home/icons/hicolor/64x64/apps/bar.png");
        touch(&d, "usr/icons/hicolor/256x256/apps/bar.png");
        assert_eq!(resolve(&r, "bar", None).unwrap(), d.join("home/icons/hicolor/64x64/apps/bar.png"));
        // Breeze's layout: apps/<size>/
        touch(&d, "usr/icons/Adwaita/apps/48/baz.png");
        assert_eq!(resolve(&r, "baz", None).unwrap(), d.join("usr/icons/Adwaita/apps/48/baz.png"));
        assert!(resolve(&r, "nothing-here", None).is_none());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn flatpak_exports_and_pixmaps() {
        let d = tree("flatpak");
        touch(&d, "flatpak/icons/hicolor/128x128/apps/org.x.App.png");
        touch(&d, "usr/pixmaps/old.png");
        touch(&d, "usr/pixmaps/odd.xpm");
        let r = roots(&d);
        assert_eq!(resolve(&r, "org.x.App", None).unwrap(), d.join("flatpak/icons/hicolor/128x128/apps/org.x.App.png"));
        assert_eq!(resolve(&r, "old", None).unwrap(), d.join("usr/pixmaps/old.png"));
        assert!(resolve(&r, "odd", None).is_none(), "an XPM cannot be drawn");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn snap_paths_and_gui_folder() {
        let d = tree("snap");
        let icon = touch(&d, "snap/hello/current/meta/gui/icon.png");
        let r = roots(&d);
        assert_eq!(resolve(&r, "${SNAP}/meta/gui/icon.png", Some("hello")).unwrap(), icon);
        // The entry names a revision that is gone: the folder of the current one is used.
        assert_eq!(resolve(&r, "/snap/hello/42/meta/gui/icon.png", Some("hello")).unwrap(), icon);
        // An absolute path that exists is used as it is, whatever the theme has.
        let own = touch(&d, "home/own/mine.png");
        assert_eq!(resolve(&r, own.to_str().unwrap(), None).unwrap(), own);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn appstream_caches() {
        let d = tree("appstream");
        touch(&d, "swcatalog/icons/fedora/64x64/gnome-foo.png");
        touch(&d, "swcatalog/icons/fedora/128x128/gnome-foo.png");
        touch(&d, "flatpak/appstream/flathub/x86_64/active/icons/64x64/org.y.App.png");
        touch(&d, "swcatalog/icons/fedora/64x64/pkg_aptic.png"); // apt: <package>_<icon>
        let r = roots(&d);
        assert_eq!(resolve(&r, "gnome-foo", None).unwrap(), d.join("swcatalog/icons/fedora/64x64/gnome-foo.png"));
        assert_eq!(
            resolve(&r, "org.y.App", None).unwrap(),
            d.join("flatpak/appstream/flathub/x86_64/active/icons/64x64/org.y.App.png")
        );
        assert_eq!(resolve(&r, "aptic", None).unwrap(), d.join("swcatalog/icons/fedora/64x64/pkg_aptic.png"));
        assert!(resolve(&r, "ptic", None).is_none(), "a part of a name is not the name");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn an_svg_is_used_only_when_it_can_become_a_png() {
        let d = tree("svg");
        touch(&d, "usr/icons/hicolor/scalable/apps/vec.svg");
        let mut r = roots(&d);
        assert!(resolve(&r, "vec", None).is_none(), "no converter, no icon");
        // A PNG anywhere beats an SVG.
        touch(&d, "usr/pixmaps/vec.png");
        assert_eq!(resolve(&r, "vec", None).unwrap(), d.join("usr/pixmaps/vec.png"));
        // A converter that exists: one that is not installed leaves the icon out, not a broken path.
        std::fs::remove_file(d.join("usr/pixmaps/vec.png")).unwrap();
        r.converters = vec![Converter::RsvgConvert];
        if !crate::plugin::on_path("rsvg-convert") {
            assert!(resolve(&r, "vec", None).is_none());
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn remembered_paths_are_used_until_the_file_goes() {
        let d = tree("cache");
        let p = touch(&d, "usr/pixmaps/c.png");
        let r = roots(&d);
        let mut c = PathCache::load(&r);
        assert_eq!(c.resolve(&r, "c", None).unwrap(), p);
        c.save();
        let mut again = PathCache::load(&r);
        assert_eq!(again.map.get("c|").map(String::as_str), Some(p.to_str().unwrap()));
        // The file moves: the cache looks again, and the stale entry is replaced.
        let q = touch(&d, "usr/icons/hicolor/48x48/apps/c.png");
        std::fs::remove_file(&p).unwrap();
        assert_eq!(again.resolve(&r, "c", None).unwrap(), q);
        let _ = std::fs::remove_dir_all(&d);
    }
}
