//! What an app says about itself for the menu: the picture and the window name in the menu entry it brings.
//!
//! Most archives with a window keep the folders of a package: `share/applications/ID.desktop`, and its icon under
//! `share/icons/hicolor/SIZE/apps/`. Penjing looked for a picture at most two folders deep, so Sung, Maia and Bloodshed
//! got the desktop's plain one (Daniel, 31.12.2026).

use super::exec::private_dir;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};

pub(super) struct OwnEntry {
    pub(super) icon: Option<PathBuf>,
    /// StartupWMClass: what the app's windows are called, so that the dock knows them.
    pub(super) window: Option<String>,
}

/// An AppImage's own entry. Its picture lies inside it (`.DirIcon`), so the AppImage is asked to unpack that one file and
/// its menu entry, with no display and for 20 seconds at most, and the picture goes to the user's icon folder as
/// `penjing-ID`: `icon` is then that name. Uninstall takes it with the menu entry that names it.
pub(super) fn of_appimage(app: &Path, id: &str, state: &Path, icons: &Path) -> Option<OwnEntry> {
    is_appimage(app).then(|| unpack_entry(app, id, state, icons)).flatten()
}

/// Type 2, by its magic bytes: only that kind has `--appimage-extract`; any other program would just start.
fn is_appimage(p: &Path) -> bool {
    use std::io::Read;
    let mut head = [0u8; 11];
    std::fs::File::open(p).and_then(|mut f| f.read_exact(&mut head)).is_ok()
        && head[..4] == *b"\x7fELF"
        && head[8..] == *b"AI\x02"
}

fn unpack_entry(app: &Path, id: &str, state: &Path, icons: &Path) -> Option<OwnEntry> {
    let stage = Stage(private_dir(state, "entry-").ok()?);
    let root = stage.0.join("squashfs-root");
    // A name inside the AppImage, followed while it is a link: only that file is unpacked each time.
    let file = |first: &str| -> Option<PathBuf> {
        let mut name = first.to_string();
        for _ in 0..4 {
            take_out(app, &stage.0, &name);
            let p = root.join(&name);
            let Ok(to) = std::fs::read_link(&p) else { return p.is_file().then_some(p) };
            let next = Path::new(&name).parent().unwrap_or(Path::new("")).join(to);
            let plain = next.components().all(|c| matches!(c, Component::Normal(_)));
            name = next.to_str().filter(|_| plain)?.to_string();
        }
        None
    };
    take_out(app, &stage.0, "*.desktop");
    let entry = std::fs::read_dir(&root)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .find(|n| n.ends_with(".desktop"))
        .and_then(|n| std::fs::read_to_string(file(&n)?).ok());
    let window = entry.as_deref().and_then(|t| main_value(t, "StartupWMClass")).filter(|w| one_line(w));
    Some(OwnEntry {
        icon: file(".DirIcon").and_then(|p| keep_picture(&p, id, icons)),
        window: window.map(String::from),
    })
}

struct Stage(PathBuf);

impl Drop for Stage {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn take_out(app: &Path, stage: &Path, what: &str) {
    let _ = Command::new("timeout")
        .args(["-k", "5", "20"])
        .arg(app)
        .args(["--appimage-extract", what])
        .current_dir(stage)
        .env("HOME", stage)
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

/// Puts a PNG or SVG under `icons` (`~/.local/share/icons`) where the desktop looks for the name `penjing-ID`.
fn keep_picture(from: &Path, id: &str, icons: &Path) -> Option<PathBuf> {
    if std::fs::metadata(from).ok()?.len() > 4 << 20 {
        return None;
    }
    let bytes = std::fs::read(from).ok()?;
    let (size, ext) = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        let width = u32::from_be_bytes(bytes.get(16..20)?.try_into().ok()?);
        ([512, 256, 128, 64].iter().find(|s| width >= **s).map_or("48x48".into(), |s| format!("{s}x{s}")), "png")
    } else if String::from_utf8_lossy(&bytes[..bytes.len().min(4096)]).contains("<svg") {
        ("scalable".to_string(), "svg")
    } else {
        return None;
    };
    let name = format!("penjing-{id}");
    let dir = icons.join("hicolor").join(size).join("apps");
    std::fs::create_dir_all(&dir).ok()?;
    std::fs::write(dir.join(format!("{name}.{ext}")), bytes).ok()?;
    Some(PathBuf::from(name))
}

/// PNG sizes, the best for a menu first. The window's own list cannot draw an SVG without a converter.
const SIZES: [&str; 7] = ["256x256", "128x128", "512x512", "192x192", "96x96", "64x64", "48x48"];

/// The entry in the unpacked folder `dir` that starts `program`. None: it brings none.
pub(super) fn own_entry(dir: &Path, program: &Path) -> Option<OwnEntry> {
    let started = program.file_name()?.to_str()?;
    let mut files: Vec<PathBuf> = [dir.join("share/applications"), dir.to_path_buf()]
        .iter()
        .flat_map(|d| std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "desktop") && inside(dir, p))
        .collect();
    files.sort();
    files.iter().find_map(|f| {
        let text = std::fs::read_to_string(f).ok()?;
        let value = |k: &str| main_value(&text, k);
        let prog = crate::installed::exec_program(value("Exec")?);
        (Path::new(&prog).file_name()? == started).then(|| OwnEntry {
            icon: value("Icon").and_then(|n| picture(dir, n)),
            window: value("StartupWMClass").filter(|w| one_line(w)).map(String::from),
        })
    })
}

/// A key of the [Desktop Entry] group: the groups after it are its actions, with an Exec and a Name of their own.
fn main_value<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let mut lines = text.lines().skip_while(|l| l.trim() != "[Desktop Entry]").skip(1);
    lines
        .by_ref()
        .take_while(|l| !l.starts_with('['))
        .find_map(|l| l.split_once('=').filter(|(k, _)| k.trim() == key).map(|(_, v)| v.trim()))
        .filter(|v| !v.is_empty())
}

/// It goes into a menu entry of Penjing's: one plain line, or nothing.
fn one_line(s: &str) -> bool {
    s.len() <= 200 && !s.contains(|c: char| c.is_control() || c == '\\')
}

/// The icon `name` in the archive's own folders: only a plain name, and only a file inside the app's folder.
fn picture(dir: &Path, name: &str) -> Option<PathBuf> {
    if name.contains('/') || name.starts_with('.') || !one_line(name) {
        return None;
    }
    let theme = dir.join("share/icons/hicolor");
    let png = SIZES.iter().map(|s| theme.join(s).join("apps").join(format!("{name}.png")));
    let other = [
        theme.join("scalable/apps").join(format!("{name}.svg")),
        dir.join("share/pixmaps").join(format!("{name}.png")),
        dir.join(format!("{name}.png")),
        dir.join(format!("{name}.svg")),
    ];
    png.chain(other).find(|p| p.is_file() && inside(dir, p))
}

/// Not a link that leads out of the app's folder.
fn inside(dir: &Path, p: &Path) -> bool {
    match (std::fs::canonicalize(dir), std::fs::canonicalize(p)) {
        (Ok(d), Ok(f)) => f.starts_with(d),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Dir(PathBuf);
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn app(tag: &str, entry: &str) -> Dir {
        let d = Dir(std::env::temp_dir().join(format!("penjing-own-entry-{tag}-{}", std::process::id())));
        let _ = std::fs::remove_dir_all(&d.0);
        for f in ["bin", "share/applications", "share/icons/hicolor/256x256/apps", "share/icons/hicolor/48x48/apps"] {
            std::fs::create_dir_all(d.0.join(f)).unwrap();
        }
        std::fs::write(d.0.join("share/applications/io.x.Sung.desktop"), entry).unwrap();
        for s in ["256x256", "48x48"] {
            std::fs::write(d.0.join(format!("share/icons/hicolor/{s}/apps/io.x.Sung.png")), "x").unwrap();
        }
        d
    }

    const SUNG: &str = "[Desktop Entry]\nName=Sung\nIcon=io.x.Sung\nExec=/usr/bin/sung-next %u\nStartupWMClass=io.x.Sung\n\n[Desktop Action next]\nExec=/usr/bin/sung-next --next\nIcon=other\n";

    #[test]
    fn a_package_like_archive_gives_its_picture_and_its_window_name() {
        let d = app("sung", SUNG);
        let e = own_entry(&d.0, &d.0.join("bin/sung-next")).unwrap();
        assert_eq!(e.icon, Some(d.0.join("share/icons/hicolor/256x256/apps/io.x.Sung.png")));
        assert_eq!(e.window.as_deref(), Some("io.x.Sung"));
        assert!(own_entry(&d.0, &d.0.join("bin/helper")).is_none(), "the entry of another program is not its own");
    }

    /// A stand-in for an AppImage: it "unpacks" a file as the real runtime does, links as links.
    #[test]
    fn an_appimages_picture_goes_to_the_icon_folder() {
        use std::os::unix::fs::PermissionsExt;
        let d = app("image", SUNG);
        let run = d.0.join("App.AppImage");
        let script = r#"#!/bin/sh
[ "$1" = --appimage-extract ] && [ -z "$DISPLAY$WAYLAND_DISPLAY" ] || exit 1
mkdir -p squashfs-root/usr/share && cd squashfs-root || exit 1
case "$2" in
  .DirIcon) ln -s usr/share/app.png .DirIcon ;;
  usr/share/app.png) printf '\211PNG\r\n\032\n\0\0\0\015IHDR\0\0\001\0\0\0\001\0' > usr/share/app.png ;;
  "*.desktop") printf '[Desktop Entry]\nExec=AppRun\nStartupWMClass=io.x.App\n' > app.desktop ;;
esac
"#;
        std::fs::write(&run, script).unwrap();
        std::fs::set_permissions(&run, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(of_appimage(&run, "x", &d.0, &d.0).is_none(), "not an AppImage by its first bytes: never started");
        let (state, icons) = (d.0.join("state"), d.0.join("icons"));
        // Another test's fork may hold the fresh script open for a moment ("Text file busy"): then once more.
        let mut e = unpack_entry(&run, "bloodlust", &state, &icons).unwrap();
        for _ in 0..50 {
            if e.icon.is_some() && e.window.is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
            e = unpack_entry(&run, "bloodlust", &state, &icons).unwrap();
        }
        assert_eq!((e.icon, e.window.as_deref()), (Some(PathBuf::from("penjing-bloodlust")), Some("io.x.App")));
        assert!(icons.join("hicolor/256x256/apps/penjing-bloodlust.png").is_file());
        assert_eq!(std::fs::read_dir(&state).unwrap().count(), 0, "nothing is left behind");
        // Something else than a picture is not kept.
        std::fs::write(d.0.join("no"), "#!/bin/sh").unwrap();
        assert!(keep_picture(&d.0.join("no"), "x", &icons).is_none());
    }

    #[test]
    fn a_picture_outside_the_apps_folder_is_not_taken() {
        for icon in ["/etc/passwd", "../../x", ".hidden", "a\\nExec=evil"] {
            let d = app("bad", &SUNG.replacen("Icon=io.x.Sung", &format!("Icon={icon}"), 1));
            assert!(own_entry(&d.0, &d.0.join("bin/sung-next")).unwrap().icon.is_none(), "{icon}");
        }
        let d = app("link", SUNG);
        for s in ["256x256", "48x48"] {
            let p = d.0.join(format!("share/icons/hicolor/{s}/apps/io.x.Sung.png"));
            std::fs::remove_file(&p).unwrap();
            std::os::unix::fs::symlink("/etc/hostname", &p).unwrap();
        }
        assert!(own_entry(&d.0, &d.0.join("bin/sung-next")).unwrap().icon.is_none(), "a link that leads out");
    }
}
