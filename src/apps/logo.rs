//! An app's logo where no menu entry names one: the best picture among the files of its folder, or of its project on
//! GitHub.
//!
//! An archive may hold only the program (Telegram, Neovide, Lapce), and then the logo is in the project alone. The rule
//! below was tried on 70 projects (31.12.2026): what went wrong there is what it now refuses. A wide picture is a word
//! mark or a screenshot (PCSX2, DB Browser), and `web/icons/Icon-192.png` is Flutter's own logo in every Flutter app.

use super::exec::{cmd, private_dir};
use super::github::gh_api;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Stdio;

/// The largest picture taken.
const MAX_BYTES: u64 = 2 << 20;

/// Folders with pictures of something else.
const NOT_IN: [&str; 32] = [
    "test",
    "tests",
    "testdata",
    "fixture",
    "fixtures",
    "screenshot",
    "screenshots",
    "example",
    "examples",
    "sample",
    "samples",
    "template",
    "templates",
    "badges",
    "flags",
    "doc",
    "docs",
    "website",
    "site",
    "blog",
    "emoji",
    "i18n",
    "vendor",
    "deps",
    "external",
    "extern",
    "theme",
    "themes",
    "plugin",
    "plugins",
    "extension",
    "extensions",
];

/// Folders where a project keeps its logo.
const LOGO_DIRS: [&str; 24] = [
    "icon",
    "icons",
    "asset",
    "assets",
    "resource",
    "resources",
    "res",
    "image",
    "images",
    "img",
    "packaging",
    "build",
    "art",
    "logo",
    "logos",
    "linux",
    "branding",
    "data",
    "extra",
    "media",
    "dist",
    "pkg",
    "public",
    "pixmaps",
];

/// A logo's plain names; the first two say it best.
const PLAIN: [&str; 9] = ["appicon", "iconapp", "icon", "logo", "applogo", "logoapp", "app", "application", "logomark"];

/// Words in a file's name, or its folder's, that make it another version of the logo.
const VARIANTS: [&str; 34] = [
    "white",
    "black",
    "mono",
    "symbolic",
    "dark",
    "light",
    "dev",
    "nightly",
    "canary",
    "beta",
    "preview",
    "insider",
    "insiders",
    "tray",
    "foreground",
    "background",
    "disabled",
    "small",
    "banner",
    "wordmark",
    "text",
    "horizontal",
    "full",
    "outline",
    "round",
    "maskable",
    "unread",
    "badge",
    "error",
    "old",
    "alt",
    "gray",
    "grey",
    "debug",
];

fn plain(s: &str) -> String {
    s.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_ascii_lowercase()
}

fn words(s: &str) -> impl Iterator<Item = String> + '_ {
    s.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_ascii_lowercase)
}

/// "logo-128x128@2x" is "logo" and 128; "kitty" is "kitty" and 0; "128x128" is "" and 128.
fn stem_and_size(stem: &str) -> (&str, u32) {
    let s = ["@2x", "@3x"].iter().find_map(|x| stem.strip_suffix(x)).unwrap_or(stem);
    let start = |t: &str| t.len() - t.bytes().rev().take_while(u8::is_ascii_digit).count();
    let mut cut = start(s);
    if cut > 0 && s.as_bytes()[cut - 1] == b'x' && start(&s[..cut - 1]) < cut - 1 {
        cut = start(&s[..cut - 1]);
    }
    let digits: String = s[cut..].chars().take_while(char::is_ascii_digit).collect();
    if !(2..=4).contains(&digits.len()) {
        return (s, 0);
    }
    (s[..cut].trim_end_matches(['-', '_', '.', ' ', '@']), digits.parse().unwrap_or(0))
}

/// The pictures among `files` (path, size) that look like the logo of an app with one of these names, best first.
pub(super) fn rank(files: &[(String, u64)], names: &[&str]) -> Vec<String> {
    let want: Vec<String> = names.iter().map(|n| plain(n)).filter(|n| n.len() > 1).collect();
    let last = |s: &str| plain(s.rsplit('.').next().unwrap_or(s));
    // "io.github.x.Sung" where the project has io.github.x.Sung.desktop: the very name its menu entry uses.
    let ids: Vec<&str> = files
        .iter()
        .filter_map(|(p, _)| p.rsplit('/').next()?.strip_suffix(".desktop"))
        .filter(|s| want.contains(&last(s)))
        .collect();
    let score = |path: &str, size: u64| -> Option<i32> {
        let (dir, file) = path.rsplit_once('/').unwrap_or(("", path));
        let (stem, ext) = file.rsplit_once('.')?;
        let png = ext.eq_ignore_ascii_case("png");
        if !(png || ext.eq_ignore_ascii_case("svg")) || !(100..MAX_BYTES).contains(&size) {
            return None;
        }
        let folders: Vec<String> = words(dir).collect();
        if folders.iter().any(|w| NOT_IN.contains(&w.as_str()) || w.starts_with("mipmap") || w.starts_with("drawable"))
        {
            return None;
        }
        let (name, mut px) = stem_and_size(stem);
        if px == 0 {
            // .../256x256/apps/name.png
            px = dir.split('/').find_map(|d| d.split_once('x').filter(|(a, b)| a == b)?.0.parse().ok()).unwrap_or(0);
        }
        let (own, n) = (ids.contains(&name), plain(name));
        let mut s = match n.as_str() {
            _ if own => 60,
            _ if want.contains(&n) || want.contains(&last(name)) => 40,
            _ if want
                .iter()
                .any(|w| ["icon", "logo", "app"].iter().any(|x| n == format!("{w}{x}") || n == format!("{x}{w}"))) =>
            {
                38
            }
            // Firefox and what is made from it: browser/chrome/icons/default/default128.png.
            "default" if dir.ends_with("icons/default") => 30,
            "" if px > 0 => 25,
            x if PLAIN[..2].contains(&x) => 38,
            x if PLAIN.contains(&x) => 25,
            _ => return None,
        };
        if !own && words(name).any(|w| VARIANTS.contains(&w.as_str())) {
            s -= 30;
        }
        if folders.last().is_some_and(|w| VARIANTS.contains(&w.as_str())) {
            s -= 12;
        }
        if folders.iter().any(|w| w == "web") && want.iter().all(|w| *w != n) {
            s -= 30;
        }
        if folders.iter().any(|w| w == "hicolor") {
            s += 15;
        }
        if folders.iter().any(|w| LOGO_DIRS.contains(&w.as_str())) {
            s += 6;
        }
        s += match px {
            128..=512 => 6,
            513.. => 2,
            1..64 => -8,
            _ => 0,
        };
        Some(s + if png { 12 } else { 0 } - i32::try_from(path.matches('/').count()).unwrap_or(0))
    };
    let mut found: Vec<(i32, &str)> =
        files.iter().filter_map(|(p, n)| Some((score(p, *n)?, p.as_str()))).filter(|(s, _)| *s >= 20).collect();
    found.sort_by_key(|(s, p)| (-s, p.len(), *p));
    found.into_iter().map(|(_, p)| p.to_string()).collect()
}

/// "png" or "svg" when these bytes are a picture about as wide as high.
pub(crate) fn square_kind(bytes: &[u8]) -> Option<&'static str> {
    let about_square = |w: f64, h: f64| w > 0.0 && h > 0.0 && (0.8..=1.25).contains(&(w / h));
    if let Some((w, h)) = png_size(bytes) {
        return about_square(f64::from(w), f64::from(h)).then_some("png");
    }
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(8192)]).into_owned();
    let tag = &head[head.find("<svg")?..];
    let tag = &tag[..tag.find('>').unwrap_or(tag.len())];
    let value = |k: &str| {
        let v = tag.split_once(&format!(" {k}="))?.1;
        v.get(1..)?.split(v.chars().next()?).next().map(str::to_string)
    };
    let number = |v: String| v.trim_end_matches(|c: char| !c.is_ascii_digit()).parse::<f64>().ok();
    let size = match value("viewBox") {
        Some(b) => {
            let n: Vec<f64> = b.split([' ', ',']).filter(|x| !x.is_empty()).filter_map(|x| x.parse().ok()).collect();
            (n.len() == 4).then(|| (n[2], n[3]))
        }
        None => value("width").and_then(number).zip(value("height").and_then(number)),
    };
    size.is_none_or(|(w, h)| about_square(w, h)).then_some("svg")
}

fn png_size(bytes: &[u8]) -> Option<(u32, u32)> {
    let at = |i: usize| Some(u32::from_be_bytes(bytes.get(i..i + 4)?.try_into().ok()?));
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") { at(16).zip(at(20)) } else { None }
}

/// The logo in an app's own folder.
pub(super) fn in_folder(dir: &Path, names: &[&str]) -> Option<PathBuf> {
    let mut files: Vec<(String, u64)> = vec![];
    let (mut todo, mut seen) = (vec![(dir.to_path_buf(), 0)], 0);
    while let Some((d, depth)) = todo.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            seen += 1;
            // Never through a link: it can lead out of the folder.
            let Ok(kind) = e.file_type() else { continue };
            if kind.is_dir() && depth < 7 && seen < 50_000 {
                todo.push((e.path(), depth + 1));
            } else if kind.is_file()
                && let Ok(rel) = e.path().strip_prefix(dir)
                && let Some(rel) = rel.to_str()
            {
                files.push((rel.to_string(), e.metadata().map_or(0, |m| m.len())));
            }
        }
    }
    let best = rank(&files, names);
    best.iter().take(6).map(|p| dir.join(p)).find(|p| std::fs::read(p).is_ok_and(|b| square_kind(&b).is_some()))
}

/// The logo of a GitHub project: the best picture among its files, else its organisation's. Never a person's: that is
/// often a photo of them.
pub(super) fn of_project(repo: &str, names: &[&str], state: &Path) -> Option<Vec<u8>> {
    let json = |path: &str| -> Option<Value> {
        serde_json::from_str(&gh_api(&format!("https://api.github.com/repos/{repo}{path}"))?).ok()
    };
    let (owner, name) = repo.split_once('/')?;
    let short = name.trim_end_matches("-desktop").trim_end_matches("-app");
    let names = [names, &[name, short, owner]].concat();
    let tree = json("/git/trees/HEAD?recursive=1")?;
    let files: Vec<(String, u64)> = tree["tree"]
        .as_array()?
        .iter()
        .filter(|f| f["type"] == "blob")
        .filter_map(|f| Some((f["path"].as_str()?.to_string(), f["size"].as_u64()?)))
        .collect();
    for path in rank(&files, &names).iter().take(4) {
        let link = format!("https://raw.githubusercontent.com/{repo}/HEAD/{}", escaped(path));
        if let Some(b) = fetch_picture(&link, state) {
            return Some(b);
        }
    }
    let o = json("")?;
    let face = o["owner"]["avatar_url"].as_str().filter(|_| o["owner"]["type"] == "Organization")?;
    face.starts_with("https://avatars.githubusercontent.com/")
        .then(|| fetch_picture(&format!("{face}{}s=256", if face.contains('?') { '&' } else { '?' }), state))?
}

/// The same for an app that is only looked at.
pub(crate) fn project_logo(repo: &str, app: &str, state: &Path) -> Option<Vec<u8>> {
    of_project(repo, &[app], state)
}

/// A path as it goes into a link.
fn escaped(path: &str) -> String {
    path.bytes()
        .map(|b| match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'/' | b'.' | b'-' | b'_' | b'~' => char::from(b).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// A square PNG or SVG of at most 2 MB from a link, or nothing.
pub(crate) fn fetch_picture(link: &str, state: &Path) -> Option<Vec<u8>> {
    let dir = private_dir(state, "logo-").ok()?;
    let file = dir.join("picture");
    let ok = cmd("curl")
        .args(["-fsSL", "-m", "20", "--max-filesize", "2M", "-o"])
        .arg(&file)
        .args(["--", link])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    let bytes = ok.then(|| std::fs::read(&file).ok()).flatten();
    let _ = std::fs::remove_dir_all(&dir);
    bytes.filter(|b| b.len() as u64 <= MAX_BYTES && square_kind(b).is_some())
}

/// Puts a picture under `icons` (`~/.local/share/icons`) where the desktop looks for the name `penjing-ID`, and gives
/// that name. Uninstall takes it with the menu entry that names it.
pub(super) fn keep(bytes: &[u8], id: &str, icons: &Path) -> Option<PathBuf> {
    let kind = square_kind(bytes)?;
    let size = match png_size(bytes) {
        Some((w, _)) => {
            [512, 256, 128, 64].iter().find(|s| w >= **s).map_or("48x48".to_string(), |s| format!("{s}x{s}"))
        }
        None => "scalable".into(),
    };
    let name = format!("penjing-{id}");
    let dir = icons.join("hicolor").join(size).join("apps");
    std::fs::create_dir_all(&dir).ok()?;
    std::fs::write(dir.join(format!("{name}.{kind}")), bytes).ok()?;
    Some(PathBuf::from(name))
}

/// The name `keep` gave before, when its picture is still there.
pub(super) fn kept(id: &str, icons: &Path) -> Option<PathBuf> {
    let name = format!("penjing-{id}");
    let sizes = std::fs::read_dir(icons.join("hicolor")).ok()?;
    let there = |d: &Path| ["png", "svg"].iter().any(|e| d.join(format!("apps/{name}.{e}")).is_file());
    sizes.flatten().any(|d| there(&d.path())).then(|| PathBuf::from(&name))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn best(files: &[&str], names: &[&str]) -> Option<String> {
        rank(&files.iter().map(|f| ((*f).to_string(), 5000)).collect::<Vec<_>>(), names).into_iter().next()
    }

    #[test]
    fn a_name_and_its_size_are_told_apart() {
        assert_eq!(stem_and_size("logo-128x128@2x"), ("logo", 128));
        assert_eq!(stem_and_size("neovide-256x256"), ("neovide", 256));
        assert_eq!(stem_and_size("128x128"), ("", 128));
        assert_eq!(stem_and_size("icon128"), ("icon", 128));
        assert_eq!(stem_and_size("kitty"), ("kitty", 0));
        assert_eq!(stem_and_size("shadPS4"), ("shadPS4", 0), "one digit belongs to the name");
        assert_eq!(stem_and_size(""), ("", 0));
    }

    /// Real paths of real projects (31.12.2026).
    #[test]
    fn the_logo_is_found_in_real_projects() {
        for (files, name, want) in [
            (
                &["Telegram/Resources/art/icon128.png", "Telegram/Resources/icons/menu/logo_small.png"][..],
                "tdesktop",
                0,
            ),
            (&["assets/images/zed_logo.svg", "crates/zed/resources/app-icon.png"], "zed", 1),
            (
                &["app/web/icons/Icon-192.png", "app/assets/img/logo-128.png", "app/assets/img/logo-512-white.png"],
                "localsend",
                1,
            ),
            (
                &["crates/gitbutler-tauri/icons/dev/128x128.png", "crates/gitbutler-tauri/icons/release/128x128.png"],
                "gitbutler",
                1,
            ),
            (&["docs/logo.png", "test/fixtures/icon.png", "packaging/icon/bloodshed.png"], "Bloodshed", 2),
            (&["browser/chrome/icons/default/default16.png", "browser/chrome/icons/default/default128.png"], "zen", 1),
            (
                &["share/applications/dev.zed.Zed.desktop", "share/icons/hicolor/512x512/apps/zed.png", "icon.png"],
                "zed",
                1,
            ),
            (
                &[
                    "data/img/hicolor/48x48/apps/org.flameshot.Flameshot.png",
                    "data/img/hicolor/128x128/apps/org.flameshot.Flameshot.png",
                    "x/org.flameshot.Flameshot.desktop",
                ],
                "flameshot",
                1,
            ),
        ] {
            assert_eq!(best(files, &[name]).as_deref(), Some(files[want]), "{name}");
        }
        for files in [
            &["crates/sung-assets/icons/back_40.svg", "docs/images/home-corner.png", "src/overview.png"][..],
            &["crates/cli/templates/app/icons/128x128.png", "logo.ico", "assets/icon-dark.svg"],
        ] {
            assert_eq!(best(files, &["sung"]), None, "{files:?}");
        }
    }

    fn png(w: u32, h: u32) -> Vec<u8> {
        [&b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR"[..], &w.to_be_bytes(), &h.to_be_bytes(), &[0; 100]].concat()
    }

    #[test]
    fn only_a_square_picture_is_a_logo() {
        assert_eq!(square_kind(&png(256, 256)), Some("png"));
        assert_eq!(square_kind(&png(1200, 300)), None, "a word mark");
        assert_eq!(square_kind(b"<?xml?><svg width=\"64px\" height=\"64px\">"), Some("svg"));
        assert_eq!(square_kind(b"<svg xmlns='x' viewBox='0 0 400 90'>"), None);
        assert_eq!(square_kind(b"<html>404</html>"), None);
        assert_eq!(escaped("a b/#1.png"), "a%20b/%231.png");
    }

    #[test]
    fn a_folder_gives_its_best_picture_and_no_link_is_followed() {
        let d = std::env::temp_dir().join(format!("penjing-logo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("data/img")).unwrap();
        std::fs::write(d.join("data/img/logo-256.png"), png(256, 256)).unwrap();
        std::fs::write(d.join("tool.png"), png(900, 200)).unwrap();
        assert_eq!(in_folder(&d, &["tool"]), Some(d.join("data/img/logo-256.png")), "the wide one is a word mark");
        assert_eq!(keep(&png(300, 300), "tool", &d), Some(PathBuf::from("penjing-tool")));
        assert!(d.join("hicolor/256x256/apps/penjing-tool.png").is_file());
        std::fs::remove_dir_all(d.join("data")).unwrap();
        std::fs::remove_dir_all(d.join("hicolor")).unwrap();
        std::os::unix::fs::symlink("/usr/share/pixmaps", d.join("icons")).unwrap();
        assert_eq!(in_folder(&d, &["tool"]), None);
        let _ = std::fs::remove_dir_all(&d);
    }
}
