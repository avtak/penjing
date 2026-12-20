//! Installing a release, and a file the user chose.

use super::download::{fetch, rpm_trust};
use super::exec::{cmd, home, pkcon_ask, run_text, sh, sh_quiet};
use super::manifest::{Manifest, expand};
use super::menu::{has_window, own_icon, place_launcher, place_link};
use super::presence::{installed, updater_check};
use super::sources::{Hash, newest};
use super::swap::{keep_old_names, swap_in};
use super::version::{order, version_in_url};
use std::path::Path;
use std::process::Command;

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

pub(super) fn update_one(m: &Manifest, state: &Path) -> Result<String, String> {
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

pub(super) fn install_file(m: &Manifest, f: &Path) -> Result<(), String> {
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

#[cfg(test)]
mod tests {
    use super::super::testing::Tmp;
    use super::*;

    #[test]
    fn a_bundle_update_leaves_the_system_wide_copy_and_says_so() {
        // The update installs for the user and never removes the system installation's copy: it names the command.
        let n = system_copy_note("io.example.App", true);
        assert!(n.contains("stays") && n.contains("flatpak uninstall --system io.example.App"), "{n}");
        assert_eq!(system_copy_note("io.example.App", false), "");
        // Nothing in the update path runs an uninstall.
        let src = include_str!("install.rs");
        let start = src.find("\"flatpak-bundle\" => {\n            let r = newest(m)?;").unwrap();
        let end = start + src[start..].find("k => Err(").unwrap();
        assert!(!src[start..end].contains("\"uninstall\""), "the bundle update still uninstalls something");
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
    fn an_install_is_believed_by_its_version() {
        assert!(arrived("v1.2.0", Some("1.1.0"), Some("1.2.0")));
        assert!(arrived("v1.2.0", None, Some("1.2.0")));
        assert!(arrived("nightly-abc", Some("7"), Some("8")), "another version than before");
        assert!(!arrived("v1.2.0", Some("1.1.0"), Some("1.1.0")), "PackageKit said yes and nothing changed");
        assert!(!arrived("v1.2.0", None, None));
        assert!(!arrived("v2.0.0", None, Some("1.0.0")), "an older one is not this one");
        assert!(arrived("v1.2.0", Some("1.2.0"), Some("1.2.0")), "the same version again");
    }
}
