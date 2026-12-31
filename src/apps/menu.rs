//! An app's command in ~/.local/bin and its entry in the app menu.

use super::exec::{home, sh_quiet};
use super::manifest::Manifest;
use super::presence::window_name;
use std::path::{Path, PathBuf};

/// Point `<bin>/<name>` (`~/.local/bin`) at `target`. A symlink into `own` (this app's install) is replaced; anything
/// else there (a file, a link to another program) is moved aside to `<name>.old`, never deleted.
/// Returns the sentence for the user, empty when there was nothing to say.
pub(super) fn place_link(bin: &Path, name: &str, target: &Path, own: &Path) -> Result<String, String> {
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

pub(super) fn has_window(program: &Path) -> bool {
    // A program is at most a few hundred MB; reading it once is simpler than parsing its ELF headers.
    let small = std::fs::metadata(program).is_ok_and(|m| m.is_file() && m.len() < 512 << 20);
    let bytes = if small { std::fs::read(program).unwrap_or_default() } else { vec![] };
    WINDOW_LIBS.iter().any(|lib| bytes.windows(lib.len()).any(|w| w == *lib))
}

/// A picture for the menu from the app's own folder: named like the program or the app, or icon/logo (png or svg,
/// at most two folders deep). None: the desktop's generic program icon.
pub(super) fn own_icon(dir: &Path, names: &[&str]) -> Option<PathBuf> {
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
    let icon = icon.map_or_else(|| PLAIN_PICTURE.into(), |p| p.display().to_string());
    format!(
        "[Desktop Entry]\nType=Application\nName={}\nExec=\"{}\"\nPath={}\nIcon={}\nTerminal=false\nComment=Installed and kept updated by Penjing\n{}",
        one(name),
        one(&exec),
        one(&workdir.display().to_string()),
        one(&icon),
        window.map(|w| format!("StartupWMClass={}\n", one(w))).unwrap_or_default()
    )
}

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

fn entry_file(id: &str) -> PathBuf {
    home().join(".local/share/applications").join(format!("penjing-{id}.desktop"))
}

const PLAIN_PICTURE: &str = "application-x-executable";

/// The app's menu entry is Penjing's, and shows no picture of its own.
pub(super) fn has_plain_picture(id: &str) -> bool {
    std::fs::read_to_string(entry_file(id)).is_ok_and(|t| t.lines().any(|l| l == format!("Icon={PLAIN_PICTURE}")))
}

/// Puts an app penjing unpacked (a tar, an AppImage) in the desktop's app menu, as an installed app would be:
/// `~/.local/share/applications/penjing-ID.desktop`. Not when another menu entry already starts it (the user's own,
/// or one the app's own install made). Uninstall finds the entry by its Exec (it points into `own`) and removes it.
///
/// `window`: what the app's own entry calls its windows; without one, an Electron app's own name for them.
pub(super) fn place_launcher(
    m: &Manifest,
    program: &Path,
    own: &Path,
    workdir: &Path,
    icon: Option<&Path>,
    window: Option<String>,
) -> String {
    let apps = home().join(".local/share/applications");
    let ours = entry_file(&m.id);
    let window = window.or_else(|| window_name(program));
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

#[cfg(test)]
mod tests {
    use super::*;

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
}
