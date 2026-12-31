//! File names of downloads: which one suits this computer, and what its name says.

use super::exec::{GUARD, native_package};
use super::github::starts_with_name;
use super::version::find_version;

pub(super) fn is_download(u: &str) -> bool {
    let l = u.split(['?', '#']).next().unwrap_or(u).to_lowercase();
    [".appimage", ".rpm", ".deb", ".tar.gz", ".tar.xz", ".tgz"].iter().any(|x| l.ends_with(x))
}

/// The file name with its version as {version}: "windscribe_{version}_amd64_fedora.rpm".
pub(super) fn pattern(name: &str, ver: &str) -> String {
    name.replacen(ver, "{version}", 1)
}

/// The name before the version, as the user would write it: "T3-Code-0.1.10.AppImage" -> "T3 Code".
pub(super) fn pretty_name(file: &str) -> Option<(String, String)> {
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

pub(super) fn kind_of(file: &str) -> &'static str {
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

/// The processor names files use: (Rust's name, the words in file names).
const ARCHES: [(&str, &[&str]); 2] =
    [("x86_64", &["x86_64", "amd64", "x64", "x86.64"]), ("aarch64", &["aarch64", "arm64"])];

/// The file says it is for another kind of processor than `arch`.
fn other_arch(file: &str, arch: &str) -> bool {
    let l = file.to_lowercase();
    let named = |words: &[&str]| words.iter().any(|w| l.contains(w));
    let own = ARCHES.iter().any(|(a, words)| *a == arch && named(words));
    !own && ARCHES.iter().any(|(a, words)| *a != arch && named(words))
}

/// The same for the folder a file lies in, when its own name says nothing (Antigravity: `linux-x64/Antigravity.tar.gz`).
/// Only a folder named for the processor counts, not one that has the word in a longer name.
fn other_arch_folder(url: &str, arch: &str) -> bool {
    url.split('/').skip(3).any(|part| {
        let l = part.to_lowercase();
        let on_linux = l.contains("linux");
        let word = l.trim_start_matches("linux").trim_end_matches("linux").trim_matches(['-', '_']);
        // "linux-arm" is what some makers call their ARM folder (Antigravity).
        ARCHES.iter().any(|(a, words)| *a != arch && words.contains(&word))
            || (arch != "aarch64" && on_linux && word == "arm")
    })
}

/// Why a download is not for this computer, when its name says so. A manifest written for another computer (penjing's
/// own name the x86_64 files) must not bring a program that cannot start here.
pub(super) fn wrong_arch(url: &str) -> Option<String> {
    wrong_for(std::env::consts::ARCH, url)
}

fn wrong_for(here: &str, url: &str) -> Option<String> {
    let path = url.split(['?', '#']).next().unwrap_or(url);
    let (folder, file) = path.rsplit_once('/').unwrap_or(("", path));
    let silent = !ARCHES.iter().any(|(_, words)| words.iter().any(|w| file.to_lowercase().contains(w)));
    let wrong = if silent { other_arch_folder(folder, here) } else { other_arch(file, here) };
    wrong.then(|| format!("{file} is for another kind of processor; this computer is {here}"))
}

/// Which file of a release suits this machine, best first: AppImage, plain binary, rpm, tar.
/// `name` (an installed or downloaded package) and `ext` narrow it to that package's file.
pub(super) fn pick_asset(names: &[String], name: Option<&str>, ext: Option<&str>) -> Option<(String, &'static str)> {
    pick_for(std::env::consts::ARCH, names, name, ext)
}

fn pick_for(arch: &str, names: &[String], name: Option<&str>, ext: Option<&str>) -> Option<(String, &'static str)> {
    let words = ARCHES.iter().find(|(a, _)| *a == arch)?.1;
    // "Obsidian-1.16.2.AppImage" beside "Obsidian-1.16.2-arm64.AppImage": a Linux package that names no processor is the
    // PC's (Joplin and others leave it out too).
    let for_pc = |l: &str| {
        let other = ["arm", "aarch", "i386", "i686", "ia32", "riscv", "ppc", "s390"];
        arch == "x86_64"
            && [".appimage", ".deb", ".rpm"].iter().any(|e| l.ends_with(e))
            && !l.split(|c: char| !c.is_ascii_alphanumeric()).any(|w| other.iter().any(|o| w.starts_with(o)))
    };
    let arch_ok = |n: &str| {
        let l = n.to_lowercase();
        let other_os = [
            "darwin", "apple", "macos", "windows", "win64", "win32", "freebsd", "android", ".exe", ".dmg", ".msi",
            ".pkg",
        ];
        (words.iter().any(|w| l.contains(w)) || for_pc(&l))
            && !other_arch(&l, arch)
            && !l.contains("armv7")
            && !other_os.iter().any(|o| l.contains(o))
    };
    let skip = |n: &str| {
        [".sha256", ".sha512", ".sig", ".asc", ".txt", ".json", ".yml", ".zsync", ".blockmap"]
            .iter()
            .any(|x| n.ends_with(x))
    };
    let mut c: Vec<&String> = names.iter().filter(|n| arch_ok(n) && !skip(n)).collect();
    // One that names this processor comes before one that names none.
    c.sort_by_key(|n| !words.iter().any(|w| n.to_lowercase().contains(w)));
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
    let find = |f: &dyn Fn(&str) -> bool| c.iter().find(|n| f(n)).map(|n| (*n).clone());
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
    if let Some(own) = native_package()
        && let Some(n) = find(&|n| n.ends_with(&format!(".{own}")))
    {
        return Some((n, own));
    }
    tar.map(|n| (n, "tar"))
}

/// The part of a file name after its version, so the manifest matches every release:
/// "Maia-0.7.0-x86_64.AppImage" -> "-x86_64.AppImage". A name without the version stays whole.
pub(super) fn stable_suffix(name: &str, tag: &str) -> String {
    let v = tag.trim_start_matches('v');
    match name.find(v) {
        Some(i) if !v.is_empty() => name[i + v.len()..].to_string(),
        _ => name.to_string(),
    }
}

/// ".tar.gz" for an archive penjing can install from a file name, else None.
pub(super) fn archive_ext(file: &str) -> Option<&'static str> {
    let l = file.to_lowercase();
    [".tar.gz", ".tar.xz", ".tar.zst", ".tar.bz2", ".tgz"].into_iter().find(|e| l.ends_with(e))
}

#[cfg(test)]
mod tests {
    use super::super::github::github_repo;
    use super::*;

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
        .map(std::string::ToString::to_string)
        .collect();
        assert_eq!(pick_for("x86_64", &n, None, None), Some(("Maia-0.7.0-x86_64.AppImage".into(), "appimage")));
        let w: Vec<String> = [
            "windscribe-cli_2.25.8_amd64_fedora.rpm",
            "windscribe_2.25.8_amd64_opensuse.rpm",
            "windscribe_2.25.8_amd64_fedora.rpm",
            "windscribe_2.25.8_arm64_fedora.rpm",
        ]
        .iter()
        .map(std::string::ToString::to_string)
        .collect();
        // The system's own package format only: on Ubuntu, Debian or Arch an .rpm is no use.
        let rpm = native_package() == Some("rpm");
        if !rpm {
            assert_eq!(pick_for("x86_64", &w, None, None), None);
        } else {
            assert_eq!(pick_for("x86_64", &w, None, None).unwrap().0, "windscribe_2.25.8_amd64_fedora.rpm");
        }
        // Obsidian, Joplin and DB Browser on a PC (31.12.2026); on ARM only the file that says so.
        let list = |n: &[&str]| n.iter().map(std::string::ToString::to_string).collect::<Vec<_>>();
        let o = list(&[
            "Obsidian-1.16.2-arm64.AppImage",
            "Obsidian-1.16.2.apk",
            "Obsidian-1.16.2.AppImage",
            "obsidian_1.16.2_amd64.deb",
        ]);
        assert_eq!(pick_for("x86_64", &o, None, None).unwrap().0, "Obsidian-1.16.2.AppImage");
        assert_eq!(pick_for("aarch64", &o, None, None).unwrap().0, "Obsidian-1.16.2-arm64.AppImage");
        let j = list(&["Joplin-3.7.27-arm64.DMG", "Joplin-3.7.27.AppImage", "Joplin-3.7.27.AppImage.sha512"]);
        assert_eq!(pick_for("x86_64", &j, None, None).unwrap().0, "Joplin-3.7.27.AppImage");
        assert_eq!(pick_for("aarch64", &j, None, None), None, "it does not say it is for ARM");
        let d = list(&["DB.Browser-v3.13.1-win64.msi", "DB.Browser-v3.13.1-x86.64-v2.AppImage", "x-armhf.AppImage"]);
        assert_eq!(pick_for("x86_64", &d, None, None).unwrap().0, "DB.Browser-v3.13.1-x86.64-v2.AppImage");
        let mac: Vec<String> =
            ["uv-x86_64-apple-darwin.tar.gz", "uv-x86_64-pc-windows-msvc.zip", "uv-x86_64-unknown-linux-gnu.tar.gz"]
                .iter()
                .map(std::string::ToString::to_string)
                .collect();
        assert_eq!(pick_for("x86_64", &mac, None, None).unwrap().0, "uv-x86_64-unknown-linux-gnu.tar.gz");
        if rpm {
            assert_eq!(
                pick_for("x86_64", &w, Some("windscribe"), Some(".rpm")).unwrap().0,
                "windscribe_2.25.8_amd64_fedora.rpm"
            );
        }
        assert_eq!(pretty_name("T3-Code-0.1.10-x86_64.AppImage"), Some(("t3-code".into(), "T3 Code".into())));
        assert_eq!(pretty_name("windscribe_2.25.8_amd64_fedora.rpm"), Some(("windscribe".into(), "Windscribe".into())));
    }

    #[test]
    fn each_processor_gets_its_own_file() {
        let n: Vec<String> =
            ["app-linux-x86_64", "app-linux-aarch64", "app-linux-armv7"].iter().map(ToString::to_string).collect();
        assert_eq!(pick_for("x86_64", &n, None, None).unwrap().0, "app-linux-x86_64");
        assert_eq!(pick_for("aarch64", &n, None, None).unwrap().0, "app-linux-aarch64");
        assert_eq!(pick_for("riscv64", &n, None, None), None);
        assert!(other_arch("maia-linux-x86_64", "aarch64") && !other_arch("maia-linux-x86_64", "x86_64"));
        assert!(!other_arch("app.tar.gz", "aarch64"), "a name that says nothing is no proof");
        // The folder counts when the file's name says nothing, and only a folder named for the processor.
        let wrong = |arch: &str, url: &str| wrong_for(arch, &format!("https://dl.example.com/{url}")).is_some();
        assert!(wrong("aarch64", "hub/2.4/linux-x64/App.tar.gz") && !wrong("x86_64", "hub/2.4/linux-x64/App.tar.gz"));
        assert!(wrong("x86_64", "arm64/App.tar.gz") && !wrong("x86_64", "arm64/App-x86_64.tar.gz"));
        assert!(wrong("x86_64", "hub/2.4/linux-arm/App.tar.gz") && !wrong("aarch64", "hub/2.4/linux-arm/App.tar.gz"));
        assert!(!wrong("x86_64", "me/arm64-tools/releases/download/v1/App.tar.gz"));
    }
}
