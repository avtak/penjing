//! Installing a release, and a file the user chose.

use super::back::{forget_if_gone, note_kept, old_file, taken_again};
use super::download::{fetch, rpm_trust};
use super::exec::{cmd, home, pkcon_ask, run_text, sh, sh_last_line, sh_quiet, state_dir};
use super::logo;
use super::manifest::{Manifest, expand};
use super::menu::{has_plain_picture, has_window, place_launcher, place_link};
use super::own_entry::{OwnEntry, of_appimage, own_entry};
use super::presence::{installed, updater_check};
use super::sources::{Hash, Release, newest};
use super::swap::{file_or_free, keep_old_names, swap_in};
use super::version::{order, version_in_url};
use std::path::{Path, PathBuf};
use std::process::Command;

pub(super) fn write_version(m: &Manifest, tag: &str) -> Result<(), String> {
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

/// Installs the newest release of one app, by the way its manifest names. Returns the sentence for the user.
pub(super) fn update_one(m: &Manifest, state: &Path) -> Result<String, Stopped> {
    forget_if_gone(m, state);
    let said = match m.install.kind.as_str() {
        "updater" => return run_updater(m).inspect(|_| taken_again(m, state)),
        "appimage" => install_appimage(m, state),
        "binary" => install_binary(m, state),
        "deb-unpack" => unpack_deb(m, state),
        "tar" => unpack_tar(m, state),
        "deb" => install_deb(m, state),
        "rpm" => install_rpm(m, state),
        "flatpak-bundle" => install_bundle(m, state),
        k => Err(format!("unknown install.kind {k}")),
    }?;
    taken_again(m, state);
    Ok(said)
}

/// The newest release and its file, downloaded and checked. A folder of their own inside the state folder: a server
/// names the file, and Penjing's notes about other apps are in the state folder. `fallback`: the file's name when the
/// address has no usable one.
fn download(m: &Manifest, state: &Path, fallback: &str) -> Result<(Release, PathBuf), String> {
    let r = newest(m)?;
    let dir = state.join("downloads");
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let file = dir.join(file_name(&r.url).unwrap_or(fallback));
    fetch(&r, &file)?;
    Ok((r, file))
}

/// The file an address names, without what follows it ("?Expires=..."). None when there is none, or no disk takes it.
fn file_name(url: &str) -> Option<&str> {
    let name = url.split(['?', '#']).next()?.rsplit('/').next()?;
    (!name.is_empty() && name != "." && name != ".." && name.len() <= 200).then_some(name)
}

fn install_path(m: &Manifest) -> Result<PathBuf, String> {
    Ok(expand(m.install.path.as_deref().ok_or("no install.path")?))
}

/// An empty folder to unpack into.
fn fresh_stage(state: &Path) -> Result<PathBuf, String> {
    let stage = state.join("stage");
    let _ = std::fs::remove_dir_all(&stage);
    std::fs::create_dir_all(&stage).map_err(|e| e.to_string())?;
    eprintln!("Unpacking ...");
    Ok(stage)
}

/// The command for an unpacked app, when its manifest names one. Returns the sentence for the user.
fn link_program(m: &Manifest, dest: &Path) -> Result<String, String> {
    match (&m.install.link, &m.install.exec) {
        (Some(l), Some(x)) => place_link(&home().join(".local/bin"), l, &dest.join(x), dest),
        _ => Ok(String::new()),
    }
}

/// The launcher entry and icons the .deb would put in /usr/share, into ~/.local/share.
fn copy_desktop_files(stage: &Path) -> Result<(), String> {
    let share = home().join(".local/share");
    let apps = stage.join("usr/share/applications");
    if let Ok(rd) = std::fs::read_dir(&apps) {
        std::fs::create_dir_all(share.join("applications")).map_err(|e| e.to_string())?;
        for e in rd.flatten() {
            let _ = std::fs::copy(e.path(), share.join("applications").join(e.file_name()));
        }
    }
    if stage.join("usr/share/icons/hicolor").is_dir() {
        std::fs::create_dir_all(share.join("icons")).map_err(|e| e.to_string())?;
        sh(
            "cp",
            &["-rf", &stage.join("usr/share/icons/hicolor").to_string_lossy(), &share.join("icons").to_string_lossy()],
        )?;
    }
    Ok(())
}

/// Why an app was not updated.
pub(super) enum Stopped {
    /// Not now: its updater changed nothing and says what it waits for (not enough free memory, say).
    Later(String),
    Failed(String),
}

impl From<String> for Stopped {
    fn from(why: String) -> Stopped {
        Stopped::Failed(why)
    }
}

/// sysexits.h's EX_TEMPFAIL, "try again later" (APPS.md). DeepSeek Harness's updater found too little free memory to
/// build, and all of "Update all" was called failed (27.12.2026).
const TRY_LATER: i32 = 75;

/// The app's own updater.
fn run_updater(m: &Manifest) -> Result<String, Stopped> {
    let mut p = m.source.updater.as_deref().unwrap_or("").split_whitespace();
    let prog = p.next().ok_or("no source.updater".to_string())?;
    let args: Vec<&str> = p.collect();
    let (st, last) = sh_last_line(prog, &args)?;
    if st.code() == Some(TRY_LATER) {
        return Err(Stopped::Later(reason(&m.name, &last)));
    }
    if !st.success() {
        return Err(Stopped::Failed(format!("{prog} {} exited with {st}", args.join(" "))));
    }
    // Its own word on whether that worked. One that cannot answer now is not called a failure.
    if let Ok((_, want, true)) = updater_check(m.source.updater.as_deref().unwrap_or("")) {
        return Err(Stopped::Failed(format!(
            "{prog} ran, but still says {} is waiting; see the log above.",
            want.as_deref().unwrap_or("an update")
        )));
    }
    Ok(format!("{}: updated by {prog}.", m.name))
}

/// The updater's last line as a reason: without its marks and the app's name, which the user sees beside it.
fn reason(name: &str, line: &str) -> String {
    let line = line.trim_start_matches(['!', '-', '>', ' ']);
    let line = line.strip_prefix(name).and_then(|l| l.strip_prefix(": ")).unwrap_or(line);
    if line.is_empty() { "its updater says: not now".into() } else { line.chars().take(300).collect() }
}

/// One file, kept beside the old one; it gets its command and its menu entry.
fn install_appimage(m: &Manifest, state: &Path) -> Result<String, String> {
    let dest = install_path(m)?;
    file_or_free(&m.name, &dest)?;
    let r = newest(m)?;
    std::fs::create_dir_all(dest.parent().ok_or("install.path has no folder")?).map_err(|e| e.to_string())?;
    let part = dest.with_extension("AppImage.part");
    fetch(&r, &part)?;
    sh("chmod", &["+x", &part.to_string_lossy()])?;
    let (had, before) = (dest.exists(), installed(m));
    if had {
        std::fs::rename(&dest, dest.with_extension("AppImage.old")).map_err(|e| e.to_string())?;
        note_kept(m, state, before.as_deref());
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
    let menu = menu_entry(m, &dest, state);
    Ok(format!("{}: now on {}.{kept}{linked}{menu}", m.name, r.tag))
}

/// A plain program: the file itself is the command.
fn install_binary(m: &Manifest, state: &Path) -> Result<String, String> {
    let dest = install_path(m)?;
    file_or_free(&m.name, &dest)?;
    let r = newest(m)?;
    // A fresh machine may have no ~/.local/bin yet (setup restore).
    std::fs::create_dir_all(dest.parent().ok_or("install.path has no folder")?).map_err(|e| e.to_string())?;
    let part = state.join(format!("{}.part", m.id));
    fetch(&r, &part)?;
    sh("chmod", &["+x", &part.to_string_lossy()])?;
    // The old binary goes to the state folder, not next to the new one, so ~/.local/bin stays clean.
    let old = old_file(m, state).ok_or("not a plain program")?;
    let had = dest.exists();
    if had {
        let before = installed(m);
        std::fs::copy(&dest, &old).map_err(|e| e.to_string())?;
        note_kept(m, state, before.as_deref());
    }
    // rename over the old file: a running copy keeps its open inode.
    std::fs::copy(&part, dest.with_extension("penjing-new")).map_err(|e| e.to_string())?;
    std::fs::rename(dest.with_extension("penjing-new"), &dest).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&part);
    write_version(m, &r.tag)?;
    let kept = if had { format!(" The previous one is kept as {}.", old.display()) } else { String::new() };
    let menu = menu_entry(m, &dest, state);
    Ok(format!("{}: now on {}.{kept}{menu}", m.name, r.tag))
}

/// A .deb's files without its package: for an app that comes only as a .deb, on Fedora.
fn unpack_deb(m: &Manifest, state: &Path) -> Result<String, String> {
    let (r, deb) = download(m, state, "package.deb")?;
    let dest = install_path(m)?;
    let from = m.install.from.as_deref().ok_or("no install.from")?;
    let stage = fresh_stage(state)?;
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
    copy_desktop_files(&stage)?;
    let linked = link_program(m, &dest)?;
    let apps = home().join(".local/share/applications");
    let _ = sh_quiet("update-desktop-database", &["-q", &apps.to_string_lossy()]);
    let _ = std::fs::remove_dir_all(&stage);
    let _ = std::fs::remove_file(&deb);
    Ok(format!("{}: now on {}.{kept}{linked}", m.name, r.tag))
}

/// The menu entry of an app from an archive, an AppImage or a plain program: one with a window gets it, a command-line
/// tool only its command. A .deb brings its own.
pub(super) fn menu_entry(m: &Manifest, dest: &Path, state: &Path) -> String {
    let (program, folder) = match (m.install.kind.as_str(), &m.install.exec) {
        ("tar", Some(x)) if has_window(&dest.join(x)) => (dest.join(x), dest),
        ("appimage", _) => (dest.to_path_buf(), dest.parent().unwrap_or(dest)),
        ("binary", _) if has_window(dest) => (dest.to_path_buf(), dest.parent().unwrap_or(dest)),
        _ => return String::new(),
    };
    place_launcher(m, &program, dest, folder, || look(m, dest, &program, state))
}

/// The app's picture and the name of its windows: what it says itself, else a picture in its folder (beside an AppImage,
/// the user's own comes first), else its project's logo on GitHub.
fn look(m: &Manifest, dest: &Path, program: &Path, state: &Path) -> OwnEntry {
    let icons = crate::paths::data_home().map(|d| d.join("icons"));
    let icons = icons.as_deref();
    let exec = program.file_stem().and_then(|s| s.to_str()).unwrap_or("");
    let names = [m.id.as_str(), m.name.as_str(), exec];
    let own = match m.install.kind.as_str() {
        "tar" => own_entry(dest, program),
        "appimage" => icons.and_then(|i| of_appimage(dest, &m.id, state, i)),
        _ => None,
    };
    let (theirs, window) = own.map_or((None, None), |o| (o.icon, o.window));
    let in_place = match m.install.kind.as_str() {
        "tar" => theirs.or_else(|| logo::in_folder(dest, &names)),
        "appimage" => ["png", "svg"].iter().map(|e| dest.with_extension(e)).find(|p| p.is_file()).or(theirs),
        _ => None,
    };
    OwnEntry { icon: in_place.or_else(|| of_project(m, &names, state, icons?)), window }
}

/// The project's logo, fetched once. Without one, GitHub is asked again only after a month.
fn of_project(m: &Manifest, names: &[&str], state: &Path, icons: &Path) -> Option<PathBuf> {
    if let Some(name) = logo::kept(&m.id, icons) {
        return Some(name);
    }
    let none = state.join(format!("{}.no-logo", m.id));
    let month = std::time::Duration::from_secs(30 * 86_400);
    if none.metadata().and_then(|x| x.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|d| d < month)) {
        return None;
    }
    let found = logo::of_project(m.source.github.as_deref()?, names, state).and_then(|b| logo::keep(&b, &m.id, icons));
    if found.is_none() {
        let _ = std::fs::write(&none, "");
    }
    found
}

/// Penjing's own menu entries with the desktop's plain picture, made before it found the app's (until 0.4.6): made again.
/// An entry the user removed or replaced stays as it is.
pub(super) fn mend_menu_entries<'a>(ms: impl IntoIterator<Item = &'a Manifest>, state: &Path) {
    for m in ms {
        if let Some(dest) = m.install.path.as_deref().map(expand).filter(|d| d.exists() && has_plain_picture(&m.id)) {
            menu_entry(m, &dest, state);
        }
    }
}

/// An archive, into the app's own folder.
fn unpack_tar(m: &Manifest, state: &Path) -> Result<String, String> {
    let (r, file) = download(m, state, "app.tar")?;
    let dest = install_path(m)?;
    // "ripgrep-{version}-x86_64-unknown-linux-musl": the folder carries the version.
    let from = m.install.from.as_deref().ok_or("no install.from")?.replace("{version}", r.tag.trim_start_matches('v'));
    let stage = fresh_stage(state)?;
    sh("tar", &["-xf", &file.to_string_lossy(), "-C", &stage.to_string_lossy()])?;
    let kept = swap_in(m, &stage, &from, &dest)?;
    write_version(m, &r.tag)?; // the new install is in place: a failing link below must not hide that
    let kept = kept + &keep_old_names(&m.install, &dest);
    let linked = link_program(m, &dest)?;
    let menu = menu_entry(m, &dest, state);
    let _ = std::fs::remove_dir_all(&stage);
    let _ = std::fs::remove_file(&file);
    Ok(format!("{}: now on {}.{kept}{linked}{menu}", m.name, r.tag))
}

/// A .deb, through PackageKit.
fn install_deb(m: &Manifest, state: &Path) -> Result<String, String> {
    let (r, file) = download(m, state, "package.deb")?;
    // A .deb carries no signature of its own (apt checks repositories, not files), so as root only
    // with a real published checksum that matched; a size alone is no proof.
    if !matches!(r.hash, Hash::Sha256Hex(_) | Hash::Sha512B64(_)) {
        return Err(format!(
            "{} publishes no checksum for {}; Penjing will not install it as root. Kept the file.",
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

/// An RPM, through PackageKit.
fn install_rpm(m: &Manifest, state: &Path) -> Result<String, String> {
    let (r, file) = download(m, state, "package.rpm")?;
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

/// A .flatpak file, for this user.
fn install_bundle(m: &Manifest, state: &Path) -> Result<String, String> {
    let (r, file) = download(m, state, "bundle.flatpak")?;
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
        return Err(format!("the install did not take: {} is the version it was. Kept {}.", m.name, file.display()));
    }
    let _ = std::fs::remove_file(&file);
    let mut note = format!("{}: now on {}, installed for your user.", m.name, r.tag);
    note.push_str(&system_copy_note(id, run_text("flatpak", &["info", "--system", id]).is_some()));
    Ok(note)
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
/// Whether one was kept.
fn put_file(name: &str, f: &Path, dest: &Path) -> Result<bool, String> {
    std::fs::create_dir_all(dest.parent().ok_or("install.path has no folder")?).map_err(|e| e.to_string())?;
    let same = std::fs::canonicalize(f).ok().is_some_and(|a| std::fs::canonicalize(dest).is_ok_and(|b| a == b));
    let had = !same && dest.symlink_metadata().is_ok();
    if !same {
        file_or_free(name, dest)?;
        let part = dest.with_extension("AppImage.part");
        std::fs::copy(f, &part).map_err(|e| format!("{}: {e}", part.display()))?;
        if had {
            std::fs::rename(dest, dest.with_extension("AppImage.old")).map_err(|e| e.to_string())?;
        }
        std::fs::rename(&part, dest).map_err(|e| e.to_string())?;
    }
    sh("chmod", &["+x", "--", &dest.to_string_lossy()]).map(|()| had)
}

pub(super) fn install_file(m: &Manifest, f: &Path) -> Result<(), String> {
    let fs = f.to_string_lossy();
    forget_if_gone(m, &state_dir());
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
            let before = installed(m);
            if put_file(&m.name, f, &dest)? {
                note_kept(m, &state_dir(), before.as_deref());
            }
            let name = f.file_name().map(|x| x.to_string_lossy().to_string()).unwrap_or_default();
            write_version(m, &version_in_url(&name).unwrap_or_default())?;
            let linked = match &m.install.link {
                Some(l) => place_link(&home().join(".local/bin"), l, &dest, &dest)?,
                None => String::new(),
            };
            let menu = menu_entry(m, &dest, &state_dir());
            eprintln!("It is at {}.{linked}{menu}", dest.display());
            Ok(())
        }
        k => Err(format!("Penjing cannot install a {k} from a file")),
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
        let start = src.find("fn install_bundle(").unwrap();
        let end = start + src[start..].find("\n}\n").unwrap();
        assert!(!src[start..end].contains("\"uninstall\""), "the bundle update still uninstalls something");
    }

    #[test]
    fn a_chosen_appimage_keeps_what_was_there() {
        let t = Tmp::new("appimage");
        let mine = t.file("Downloads/Foo-2.AppImage", "two");
        let dest = t.file("Applications/Foo.AppImage", "one");
        put_file("Foo", &mine, &dest).unwrap();
        assert_eq!(
            (t.read("Applications/Foo.AppImage"), t.read("Applications/Foo.AppImage.old")),
            ("two".into(), "one".into())
        );
        assert_eq!(t.read("Downloads/Foo-2.AppImage"), "two", "the user's download stays");
        // The very file that is there already: not emptied, not moved, also through a link.
        put_file("Foo", &dest, &dest).unwrap();
        std::os::unix::fs::symlink(&dest, t.0.join("Downloads/link.AppImage")).unwrap();
        put_file("Foo", &t.0.join("Downloads/link.AppImage"), &dest).unwrap();
        assert_eq!(
            (t.read("Applications/Foo.AppImage"), t.read("Applications/Foo.AppImage.old")),
            ("two".into(), "one".into())
        );
        // A folder at that place is something else.
        t.file("Applications/Bar.AppImage/mine", "mine");
        assert!(put_file("Bar", &mine, &t.0.join("Applications/Bar.AppImage")).is_err());
        assert_eq!(t.read("Applications/Bar.AppImage/mine"), "mine");
    }

    #[test]
    fn a_download_gets_a_plain_file_name() {
        assert_eq!(file_name("https://x.io/a/app_1.2.deb?Expires=1&Signature=a/b"), Some("app_1.2.deb"));
        assert_eq!(file_name("https://x.io/a/app.rpm#top"), Some("app.rpm"));
        for none in ["https://x.io/a/", "https://x.io/a/..", "https://x.io/?f=app.deb"] {
            assert_eq!(file_name(none), None, "{none}");
        }
        assert_eq!(file_name(&format!("https://x.io/{}", "a".repeat(300))), None);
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
