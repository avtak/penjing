//! Putting a new install in an old one's place, without losing what the app or the user saved there.

use super::exec::{run_text, sh};
use super::manifest::{Install, Manifest, expand, manifest_path};
use super::presence::installed;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// Move `stage/from` to `dest`. The old install goes to `<dest>.bak-<version>-<time>` first, and
/// `install.keep` files are copied back from it. Returns the sentence for the user about the backup.
pub(super) fn swap_in(m: &Manifest, stage: &Path, from: &str, dest: &Path) -> Result<String, String> {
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
    let coming = tree(&src).iter().map(|p| std::os::unix::ffi::OsStrExt::as_bytes(p.as_os_str()).to_vec()).collect();
    exchange(m, &src, dest, stage, Some(coming), ("The old install", "the new one"))
}

/// The files an install brought, as noted when it was put there: by the app's id for the one in use, by the kept
/// folder's name for one that was moved aside.
fn list_of(state: &Path, name: &str) -> PathBuf {
    state.join(format!("{name}.files"))
}

fn read_list(f: &Path) -> Option<HashSet<Vec<u8>>> {
    std::fs::read(f).ok().map(|b| b.split(|c| *c == 0).map(<[u8]>::to_vec).collect())
}

/// The note of what the kept install `bak` brought, for going back to it (back.rs).
pub(super) fn list_of_kept(state: &Path, bak: &Path) -> Option<HashSet<Vec<u8>>> {
    read_list(&list_of(state, bak.file_name()?.to_str()?))
}

/// Puts the folder `src` at `dest`, for an update and for going back alike: what is there moves aside to
/// `<dest>.bak-<version>-<time>`, and what the user or the app saved in it comes along. `stage` is a folder inside
/// Penjing's state folder. `coming`: the files `src` brings of its own, None when nobody noted them. `names`: what the
/// sentence calls the install that moves aside, and the one that comes.
pub(super) fn exchange(
    m: &Manifest,
    src: &Path,
    dest: &Path,
    stage: &Path,
    coming: Option<HashSet<Vec<u8>>>,
    names: (&str, &str),
) -> Result<String, String> {
    let state = stage.parent().ok_or("the state folder has no parent")?;
    let list = list_of(state, &m.id);
    let own = read_list(&list);
    if dest.is_symlink() {
        return Err(format!(
            "{} is a link, not {}'s own folder. Nothing was moved. Put a folder there, or change `path` in {}.",
            dest.display(),
            m.name,
            manifest_path(&m.id).display()
        ));
    }
    if !ours_or_free(m, dest, own.as_ref()) {
        return Err(format!(
            "{} is there already and holds something else than {}. Nothing was moved. Change `path` in {} to a folder of its own.",
            dest.display(),
            m.name,
            manifest_path(&m.id).display()
        ));
    }
    let have = installed(m);
    let mut kept = String::new();
    let mut bak = None;
    if dest.exists() {
        let stamp = run_text("date", &["+%Y%m%d-%H%M%S"]).unwrap_or_default();
        let b = PathBuf::from(format!("{}.bak-{}-{}", dest.display(), have.as_deref().unwrap_or("old"), stamp.trim()));
        std::fs::rename(dest, &b).map_err(|e| e.to_string())?;
        kept = format!(" {} is kept at {}; delete it once {} works.", names.0, b.display(), names.1);
        bak = Some(b);
    }
    // rename, or mv when the state folder is on another disk. On any failure the old install goes back.
    let moved = std::fs::create_dir_all(dest.parent().ok_or("install.path has no parent")?)
        .map_err(|e| e.to_string())
        .and_then(|_| {
            if std::fs::rename(src, dest).is_ok() {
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
    // The list of the one that moved aside goes with it, for the way back.
    if let Some(n) = bak.as_deref().and_then(Path::file_name).and_then(|n| n.to_str()) {
        let _ = std::fs::rename(&list, list_of(state, n));
    }
    let _ = match &coming {
        Some(c) => std::fs::write(&list, c.iter().map(Vec::as_slice).collect::<Vec<_>>().join(&0)),
        None => std::fs::remove_file(&list), // judged by time, as before Penjing kept lists
    };
    if let Some(b) = bak.clone() {
        for k in &m.install.keep {
            let _ = carry(&b, dest, Path::new(k), true);
        }
        let (moved, left) = carry_over(m, &b, dest, own.as_ref(), coming.as_ref());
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
    drop_lists(state, dest);
    if !removed.is_empty() {
        kept.push_str(&format!(" Removed older backups: {}.", removed.join(", ")));
    }
    Ok(kept)
}

/// Forgets the lists of kept installs of `dest` that are gone (removed here, in Cleanup or by hand).
fn drop_lists(state: &Path, dest: &Path) {
    let (Some(dir), Some(base)) = (dest.parent(), dest.file_name().and_then(|f| f.to_str())) else { return };
    for e in std::fs::read_dir(state).into_iter().flatten().flatten() {
        let Ok(n) = e.file_name().into_string() else { continue };
        let Some(bak) = n.strip_suffix(".files") else { continue };
        if backup_stamp(bak, base).is_some() && !dir.join(bak).exists() {
            let _ = std::fs::remove_file(e.path());
        }
    }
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
/// What proves it is in the folder itself: a version file beside it stays when the user puts something else there
/// (review 24.12.2026). `own`: the files Penjing noted when it put the app there; most of them are still there.
fn ours_or_free(m: &Manifest, dest: &Path, own: Option<&HashSet<Vec<u8>>>) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let i = &m.install;
    let Ok(md) = std::fs::symlink_metadata(dest) else { return true };
    if !md.is_dir() {
        return false;
    }
    let inside = |p: &String| Some(expand(p)).is_some_and(|p| p.starts_with(dest) && p.is_file());
    std::fs::read_dir(dest).is_ok_and(|mut d| d.next().is_none())
        || i.exec.iter().chain(&i.old_exec).any(|x| dest.join(x).is_file())
        || i.version_asar.iter().chain(&i.version_file).any(inside)
        || own.is_some_and(|o| {
            let there = |f: &&Vec<u8>| dest.join(std::ffi::OsStr::from_bytes(f)).symlink_metadata().is_ok();
            o.iter().filter(there).count() * 2 > o.len()
        })
}

/// The same for an app that is one file (an AppImage, a plain program): a link or a folder at its place is not it.
pub(super) fn file_or_free(name: &str, dest: &Path) -> Result<(), String> {
    match std::fs::symlink_metadata(dest) {
        Ok(md) if !md.is_file() => Err(format!(
            "{} is a {}, not {name}'s file. Nothing was moved.",
            dest.display(),
            if md.is_dir() { "folder" } else { "link or a special file" }
        )),
        _ => Ok(()),
    }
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
/// or the copy failed): those are only in the old folder. A file of that name that is not one of `coming`, the new
/// one's own, is the user's too, in an older state (going back): the newer one takes its place.
fn carry_over(
    m: &Manifest,
    old: &Path,
    new: &Path,
    own: Option<&HashSet<Vec<u8>>>,
    coming: Option<&HashSet<Vec<u8>>>,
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
        // Penjing's own: the links to old program names, the one going back made for the name of now, and the files
        // `keep` has handled.
        let known = i.old_exec.iter().chain(&i.keep).any(|x| Path::new(x) == rel)
            || (i.exec.as_deref().is_some_and(|x| Path::new(x) == rel)
                && std::fs::read_link(old.join(&rel)).is_ok_and(|to| i.old_exec.iter().any(|x| Path::new(x) == to)))
            || rel.components().any(|c| c.as_os_str() == "__pycache__");
        let added = own.is_some_and(|o| !o.contains(rel.as_os_str().as_bytes()));
        if known || !(added || later(&rel)) {
            continue;
        }
        let theirs = coming.is_some_and(|c| !c.contains(rel.as_os_str().as_bytes()));
        match carry(old, new, &rel, theirs) {
            Ok(()) => moved += 1,
            Err(_) if same_file(&old.join(&rel), &new.join(&rel)) => {} // there already, word for word
            Err(_) => left += 1,
        }
    }
    (moved, left)
}

fn same_file(a: &Path, b: &Path) -> bool {
    let plain = |p: &Path| p.symlink_metadata().ok().filter(std::fs::Metadata::is_file).map(|md| md.len());
    plain(a).is_some() && plain(a) == plain(b) && std::fs::read(a).ok() == std::fs::read(b).ok()
}

/// Links each of `install.old_exec` to `install.exec` inside `dest`, where the new install has no file of that name.
/// Returns a sentence for the user only when a link could not be made.
pub(super) fn keep_old_names(install: &Install, dest: &Path) -> String {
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
pub(super) fn backup_stamp<'a>(name: &'a str, base: &str) -> Option<&'a str> {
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

#[cfg(test)]
mod tests {
    use super::super::manifest::Manifest;
    use super::super::testing::Tmp;
    use super::super::testing::tar_app;
    use super::*;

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

    /// The folders beside the install whose name starts with `app.` (backups).
    fn beside(t: &Tmp, start: &str) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(&t.0)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().into_string().unwrap())
            // The lists of files are in the same folder here; for real they are in Penjing's state folder.
            .filter(|n| n.starts_with(start) && !n.ends_with(".files"))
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
}
