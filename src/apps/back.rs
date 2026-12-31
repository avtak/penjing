//! Going back to the version an app had before its last update, from the copy the update kept (`penjing go-back`).
//! Nothing is downloaded. Only for the kinds that keep one: an unpacked app (its folder), an AppImage and a plain
//! program (one file). A package, a Flatpak bundle and an app with its own updater keep none.

use super::exec::state_dir;
use super::install::{menu_entry, write_version};
use super::manifest::{Manifest, expand, manifests};
use super::presence::{installed, running};
use super::swap::{backup_stamp, exchange, file_or_free, keep_old_names, list_of_kept};
use super::version::order;
use serde_json::json;
use std::cmp::Ordering::{Equal, Less};
use std::path::{Path, PathBuf};

/// A copy an update kept, and the version it holds.
#[derive(Debug)]
pub(super) struct Kept {
    path: PathBuf,
    pub(super) version: String,
}

/// Where an update of an AppImage or a plain program keeps the file it replaces. None for the other kinds.
pub(super) fn old_file(m: &Manifest, state: &Path) -> Option<PathBuf> {
    match m.install.kind.as_str() {
        "appimage" => Some(expand(m.install.path.as_deref()?).with_extension("AppImage.old")),
        "binary" => Some(state.join(format!("{}.old", m.id))),
        _ => None,
    }
}

fn note_file(m: &Manifest, state: &Path) -> PathBuf {
    state.join(format!("{}.kept", m.id))
}

/// Notes which version the kept file is: one file's name does not say. Its size goes with it, so a note is never read
/// for another file. No version known: no note, and no way back is offered.
pub(super) fn note_kept(m: &Manifest, state: &Path, version: Option<&str>) {
    let note = note_file(m, state);
    let _ = std::fs::remove_file(&note);
    let size = old_file(m, state).and_then(|f| f.metadata().ok()).map(|md| md.len());
    if let (Some(v), Some(size)) = (version, size) {
        let _ = std::fs::create_dir_all(state).and_then(|()| std::fs::write(&note, format!("{v}\n{size}\n")));
    }
}

/// Forgets the notes about an install that is gone, when the app is installed anew: they are not about the new one.
pub(super) fn forget_if_gone(m: &Manifest, state: &Path) {
    if m.install.path.as_deref().is_some_and(|p| expand(p).symlink_metadata().is_err()) {
        let _ = std::fs::remove_file(note_file(m, state));
        let _ = std::fs::remove_file(left_file(m, state));
    }
}

/// After an update: the user took the version they had left again, so it is one like any other, also to go back to.
pub(super) fn taken_again(m: &Manifest, state: &Path) {
    let was = left(m, state);
    if let Some(now) = installed(m)
        && is_one_of(&now, &was)
    {
        let rest: Vec<String> = was.into_iter().filter(|l| order(l, &now) != Some(Equal)).collect();
        note_left(m, state, &rest);
    }
}

pub(super) fn is_one_of(version: &str, left: &[String]) -> bool {
    left.iter().any(|l| order(version, l) == Some(Equal))
}

fn note_left(m: &Manifest, state: &Path, versions: &[String]) {
    let f = left_file(m, state);
    let _ = if versions.is_empty() {
        std::fs::remove_file(f)
    } else {
        std::fs::write(f, versions.iter().map(|v| format!("{v}\n")).collect::<String>())
    };
}

fn left_file(m: &Manifest, state: &Path) -> PathBuf {
    state.join(format!("{}.left", m.id))
}

/// The versions the user went back from, one a line: someone who goes back twice left both (review 24.12.2026).
/// "Update all" leaves them alone until a newer one is out.
pub(super) fn left(m: &Manifest, state: &Path) -> Vec<String> {
    let v = std::fs::read_to_string(left_file(m, state)).unwrap_or_default();
    v.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect()
}

/// The copy to go back to: the newest one kept that is not newer than what is installed, nor what the user left.
pub(super) fn kept(m: &Manifest, state: &Path) -> Option<Kept> {
    let all = match m.install.kind.as_str() {
        "tar" | "deb-unpack" => kept_folders(m),
        _ => kept_file(m, state).into_iter().collect(),
    };
    if all.is_empty() {
        return None;
    }
    let (have, left) = (installed(m), left(m, state));
    all.into_iter().find(|k| {
        !is_one_of(&k.version, &left)
            && !have.as_deref().is_some_and(|h| order(&k.version, h) == Some(Equal))
            // Not readable: the app may be broken, which is when going back is wanted.
            && have.as_deref().is_none_or(|h| matches!(order(&k.version, h), Some(Less) | None))
    })
}

/// The `<path>.bak-<version>-<time>` folders that hold the app's program, newest first.
fn kept_folders(m: &Manifest) -> Vec<Kept> {
    let Some(dest) = m.install.path.as_deref().map(expand) else { return vec![] };
    let (Some(dir), Some(base)) = (dest.parent(), dest.file_name().and_then(|f| f.to_str())) else { return vec![] };
    let mut all: Vec<(String, Kept)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir())) // a link of that name is not one
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let stamp = backup_stamp(&name, base)?.to_string();
            let version = name.strip_prefix(base)?.strip_prefix(".bak-")?.strip_suffix(&stamp)?.strip_suffix('-')?;
            let kept = Kept { version: version.to_string(), path: e.path() };
            (version != "old" && program(m, &kept.path).is_some()).then_some((stamp, kept))
        })
        .collect();
    all.sort_by(|a, b| b.0.cmp(&a.0));
    all.into_iter().map(|(_, k)| k).collect()
}

/// The app's program in an install, by the name it has now or had before.
fn program<'a>(m: &'a Manifest, dir: &Path) -> Option<&'a str> {
    m.install.exec.iter().chain(&m.install.old_exec).map(String::as_str).find(|x| dir.join(x).is_file())
}

fn kept_file(m: &Manifest, state: &Path) -> Option<Kept> {
    let path = old_file(m, state)?;
    let size = path.symlink_metadata().ok().filter(std::fs::Metadata::is_file)?.len();
    let note = std::fs::read_to_string(note_file(m, state)).ok()?;
    let (version, noted) = note.trim_end().rsplit_once('\n')?;
    (noted.parse() == Ok(size) && !version.is_empty()).then(|| Kept { path, version: version.to_string() })
}

/// Puts the kept copy in the app's place, and what is there now in the copy's. Returns the sentence for the user.
fn put_back(m: &Manifest, k: &Kept, state: &Path) -> Result<String, String> {
    let have = installed(m);
    let dest = expand(m.install.path.as_deref().ok_or("no install.path")?);
    // One file's place, and something else is there now: it stays.
    if old_file(m, state).is_some() {
        file_or_free(&m.name, &dest)?;
    }
    let mut said = match m.install.kind.as_str() {
        "appimage" => trade(&k.path, &dest)?,
        "binary" => trade_copies(&k.path, &dest)?,
        _ => folder_back(m, k, &dest, state)?,
    };
    // The file kept now is the newer one.
    if old_file(m, state).is_some() {
        note_kept(m, state, have.as_deref());
    }
    write_version(m, &k.version)?;
    if let Some(h) = &have {
        let mut all = left(m, state);
        if !is_one_of(h, &all) {
            all.push(h.clone());
        }
        note_left(m, state, &all);
        said.push_str(&format!(" \"Update all\" leaves {h} alone; a newer version is offered as always."));
    }
    // Looked at afterwards, as after an update.
    let now = installed(m);
    if now.as_deref().is_none_or(|n| order(n, &k.version) != Some(Equal)) {
        return Err(format!(
            "the older copy of {} is in place, but it says it is {}, not {}.{said}",
            m.name,
            now.as_deref().unwrap_or("no version at all"),
            k.version
        ));
    }
    Ok(format!("{}: back on {}.{said}", m.name, k.version))
}

fn folder_back(m: &Manifest, k: &Kept, dest: &Path, state: &Path) -> Result<String, String> {
    // Launchers start the name the program has now: the older copy answers to it too.
    if let (Some(x), Some(there)) = (&m.install.exec, program(m, &k.path))
        && x != there
    {
        std::os::unix::fs::symlink(there, k.path.join(x)).map_err(|e| format!("{x}: {e}"))?;
    }
    let stage = state.join("stage");
    let _ = std::fs::remove_dir_all(&stage);
    std::fs::create_dir_all(&stage).map_err(|e| e.to_string())?;
    let brought = list_of_kept(state, &k.path);
    let said = exchange(m, &k.path, dest, &stage, brought, ("The newer install", "the older one"));
    let _ = std::fs::remove_dir_all(&stage);
    Ok(said? + &keep_old_names(&m.install, dest) + &menu_entry(m, dest, state))
}

/// Two files change places. When a step fails, the app is where it was.
fn trade(kept: &Path, dest: &Path) -> Result<String, String> {
    let aside = dest.with_extension("AppImage.part");
    let had = dest.symlink_metadata().is_ok();
    if had {
        std::fs::rename(dest, &aside).map_err(|e| e.to_string())?;
    }
    if let Err(e) = std::fs::rename(kept, dest) {
        if had {
            std::fs::rename(&aside, dest).map_err(|e2| {
                format!("{e}; and putting the app back failed too ({e2}): it is at {}", aside.display())
            })?;
        }
        return Err(format!("{e}. Nothing changed."));
    }
    if had {
        std::fs::rename(&aside, kept).map_err(|e| format!("the newer file is left at {} ({e})", aside.display()))?;
        return Ok(format!(" The newer one is kept as {}.", kept.display()));
    }
    Ok(String::new())
}

/// The same for a plain program: its kept copy may be on another disk, so the files are copied. A running copy keeps
/// its open file.
fn trade_copies(kept: &Path, dest: &Path) -> Result<String, String> {
    let copy = |a: &Path, b: &Path| std::fs::copy(a, b).map_err(|e| format!("{}: {e}. Nothing changed.", b.display()));
    let (coming, going) = (dest.with_extension("penjing-new"), kept.with_extension("old-new"));
    let had = dest.exists();
    copy(kept, &coming)?;
    if had && let Err(e) = copy(dest, &going) {
        let _ = std::fs::remove_file(&coming);
        return Err(e);
    }
    std::fs::rename(&coming, dest).map_err(|e| format!("{e}. Nothing changed."))?;
    if had {
        std::fs::rename(&going, kept).map_err(|e| format!("the newer file is left at {} ({e})", going.display()))?;
        return Ok(format!(" The newer one is kept as {}.", kept.display()));
    }
    Ok(String::new())
}

/// `penjing go-back [ID] [-y]`: without an app, the apps that can go back and to which version.
pub fn go_back(rest: &[String], yes: bool, as_json: bool) -> Result<bool, String> {
    let state = state_dir();
    let mut ms = manifests();
    let id = match rest {
        [] => {
            let can: Vec<(&Manifest, Kept)> = ms.iter().filter_map(|m| Some((m, kept(m, &state)?))).collect();
            if as_json {
                let rows = can.iter().map(|(m, k)| json!({"id": m.id, "name": m.name, "back": k.version}));
                println!("{}", json!({"apps": rows.collect::<Vec<_>>()}));
            } else if can.is_empty() {
                println!(
                    "No app has an older copy to go back to. An update keeps one for apps Penjing unpacks itself."
                );
            }
            for (m, k) in can.iter().filter(|_| !as_json) {
                println!("{:<30} back to {:<20} penjing go-back {}", m.name, k.version, m.id);
            }
            return Ok(true);
        }
        [id] => id.strip_prefix("penjing:").unwrap_or(id),
        _ => return Err("go-back takes one app: penjing go-back ID. Without one it lists the apps that can".into()),
    };
    let at = ms.iter().position(|m| m.id == id).ok_or_else(|| format!("Penjing keeps no app called {id} updated"))?;
    let m = ms.swap_remove(at);
    let k = kept(&m, &state).ok_or_else(|| format!("there is no older copy of {} to go back to", m.name))?;
    if running(&m) {
        return Err(format!("{} is open. Close it first.", m.name));
    }
    let have = installed(&m).unwrap_or_else(|| "a version it does not say".into());
    let ask = format!(
        "Put {} back to {} (it is on {have})? Its settings stay as they are; an older version may not read them all.",
        m.name, k.version
    );
    if !crate::care::confirm(&ask, yes, false)? {
        println!("-> Not changed.");
        return Ok(true);
    }
    std::fs::create_dir_all(&state).map_err(|e| format!("{}: {e}", state.display()))?;
    let said = put_back(&m, &k, &state)?;
    crate::history::note(format!("{}: from {have} back to {}", m.id, k.version));
    println!("-> {said}");
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::super::testing::Tmp;
    use super::*;

    fn app(t: &Tmp, kind: &str, path: &str, more: &str) -> Manifest {
        toml::from_str(&format!(
            "id = \"tool\"\nname = \"Tool\"\n[source]\n[install]\nkind = \"{kind}\"\npath = \"{0}/{path}\"\nversion_file = \"{0}/tool.version\"\n{more}",
            t.0.display()
        ))
        .unwrap()
    }

    /// An update to `v` as install.rs does it: the files, then the version.
    fn update(t: &Tmp, m: &Manifest, v: &str, files: &[(&str, &str)]) {
        let stage = t.0.join("state/stage");
        let _ = std::fs::remove_dir_all(&stage);
        for (f, text) in files {
            t.file(&format!("state/stage/new/{f}"), text);
        }
        super::super::swap::swap_in(m, &stage, "new", &t.0.join("app")).unwrap();
        write_version(m, v).unwrap();
    }

    #[test]
    fn an_unpacked_app_goes_back_with_what_the_user_saved() {
        let t = Tmp::new("back");
        let (m, state) = (app(&t, "tar", "app", "exec = \"tool\"\n"), t.0.join("state"));
        update(&t, &m, "1.0", &[("tool", "one"), ("gone", "1")]);
        assert!(kept(&m, &state).is_none(), "a first install has nothing to go back to");
        t.file("app/db", "saved in 1");
        update(&t, &m, "2.0", &[("tool", "two"), ("only-in-2", "2")]);
        t.file("app/db", "saved in 2");
        t.file("app/new-db", "also mine");
        let k = kept(&m, &state).unwrap();
        assert_eq!(k.version, "1.0");
        let said = put_back(&m, &k, &state).unwrap();
        assert!(said.contains("back on 1.0") && said.contains("newer install is kept at"), "{said}");
        assert_eq!((t.read("app/tool"), t.read("app/gone")), ("one".into(), "1".into()));
        assert_eq!((t.read("app/db"), t.read("app/new-db")), ("saved in 2".into(), "also mine".into()));
        assert!(!t.0.join("app/only-in-2").exists(), "what version 2 brought stays with it");
        assert_eq!((installed(&m).as_deref(), left(&m, &state)), (Some("1.0"), vec!["2.0".to_string()]));
        // The newer copy is there, but it is no way back.
        assert!(kept(&m, &state).is_none());
        // Forward again, and back again: the user's files are still told from the app's own.
        std::thread::sleep(std::time::Duration::from_millis(1100)); // the kept folders are named by the second
        update(&t, &m, "3.0", &[("tool", "three")]);
        assert_eq!((t.read("app/db"), t.0.join("app/gone").exists()), ("saved in 2".into(), false));
        assert_eq!(kept(&m, &state).unwrap().version, "1.0", "never the version the user left");
    }

    /// A copy an older Penjing kept has no list of its files: nothing of the user's may be lost all the same.
    #[test]
    fn a_kept_copy_without_a_list_loses_nothing() {
        let t = Tmp::new("back-old");
        let (m, state) = (app(&t, "tar", "app", "exec = \"tool\"\nold_exec = [\"was\"]\n"), t.0.join("state"));
        update(&t, &m, "2.0", &[("tool", "two")]);
        t.file("app/db", "new");
        t.file("app/same", "same");
        t.file("app.bak-1.0-20260101-000000/was", "one");
        t.file("app.bak-1.0-20260101-000000/db", "old");
        t.file("app.bak-1.0-20260101-000000/same", "same");
        let said = put_back(&m, &kept(&m, &state).unwrap(), &state).unwrap();
        assert_eq!(t.read("app/tool"), "one", "the program's name of now starts the older one");
        assert_eq!(t.read("app/db"), "old");
        assert!(said.contains("1 file(s)") && said.contains("for good"), "{said}");
        let data = std::fs::read_dir(&t.0)
            .unwrap()
            .flatten()
            .find(|e| e.file_name().to_string_lossy().starts_with("app.data-2.0-"));
        assert_eq!(std::fs::read_to_string(data.unwrap().path().join("db")).unwrap(), "new");
    }

    #[test]
    fn a_file_goes_back_only_when_its_version_is_known() {
        for (kind, old) in [("appimage", "Tool.AppImage.old"), ("binary", "state/tool.old")] {
            let t = Tmp::new("back-file");
            let (m, state) = (app(&t, kind, "Tool.AppImage", ""), t.0.join("state"));
            t.file("Tool.AppImage", "two");
            t.file(old, "one!");
            write_version(&m, "2.0").unwrap();
            assert!(kept(&m, &state).is_none(), "{kind}: kept by an older Penjing, without a note");
            note_kept(&m, &state, Some("1.0"));
            t.file(old, "another");
            assert!(kept(&m, &state).is_none(), "{kind}: the note is about another file");
            t.file(old, "one!");
            let k = kept(&m, &state).unwrap();
            assert_eq!(k.version, "1.0");
            let said = put_back(&m, &k, &state).unwrap();
            assert!(said.contains("back on 1.0"), "{said}");
            assert_eq!((t.read("Tool.AppImage"), t.read(old)), ("one!".into(), "two".into()), "{kind}");
            assert_eq!(installed(&m).as_deref(), Some("1.0"));
            assert!(kept(&m, &state).is_none(), "{kind}: the newer one is no way back");
            assert!(!t.0.join("Tool.AppImage.part").exists() && !t.0.join("Tool.penjing-new").exists());
        }
    }

    /// The app is gone and its place holds something of the user's: going back moves nothing.
    #[test]
    fn something_else_in_its_place_stays() {
        let t = Tmp::new("back-foreign");
        let state = t.0.join("state");
        let m: Manifest = toml::from_str(&format!(
            "id = \"tool\"\nname = \"Tool\"\n[source]\n[install]\nkind = \"tar\"\npath = \"{}/app\"\nexec = \"tool\"",
            t.0.display()
        ))
        .unwrap();
        t.file("app/letters.txt", "mine");
        t.file("app.bak-1.0-20260101-000000/tool", "one");
        let e = put_back(&m, &kept(&m, &state).unwrap(), &state).unwrap_err();
        assert!(e.contains("something else") && e.contains("Nothing was moved"), "{e}");
        assert_eq!(t.read("app/letters.txt"), "mine");
        assert!(t.0.join("app.bak-1.0-20260101-000000/tool").is_file());
        // The version file `penjing add` puts beside the folder says nothing about what is in the folder now.
        let m = app(&t, "tar", "app", "exec = \"tool\"\n");
        write_version(&m, "2.0").unwrap();
        let e = put_back(&m, &kept(&m, &state).unwrap(), &state).unwrap_err();
        assert!(e.contains("something else") && t.read("app/letters.txt") == "mine", "{e}");
        // One file's place: a folder, a link and a link to nowhere stay too.
        let m = app(&t, "appimage", "app", "");
        t.file("app.AppImage.old", "one");
        note_kept(&m, &state, Some("1.0"));
        let refused = |what: &str| {
            let e = put_back(&m, &kept(&m, &state).unwrap(), &state).unwrap_err();
            assert!(e.contains("Nothing was moved"), "{what}: {e}");
        };
        refused("a folder");
        assert_eq!(t.read("app/letters.txt"), "mine");
        std::fs::rename(t.0.join("app"), t.0.join("elsewhere")).unwrap();
        for to in ["elsewhere/letters.txt", "nowhere", "elsewhere"] {
            std::os::unix::fs::symlink(t.0.join(to), t.0.join("app")).unwrap();
            refused(to);
            assert!(t.0.join("app").is_symlink());
            // An unpacked app's folder as well: a link there is not followed.
            let tar = app(&t, "tar", "app", "exec = \"letters.txt\"\n");
            t.file("app.bak-1.0-20260101-000000/letters.txt", "one");
            let e = put_back(&tar, &kept(&tar, &state).unwrap(), &state).unwrap_err();
            assert!(e.contains("is a link"), "{e}");
            std::fs::remove_file(t.0.join("app")).unwrap();
        }
        assert_eq!(t.read("elsewhere/letters.txt"), "mine");
    }

    /// 3.0, back to 2.0, back to 1.0: neither comes back by itself (review 24.12.2026).
    #[test]
    fn going_back_twice_leaves_both_versions() {
        let t = Tmp::new("back-twice");
        let (m, state) = (app(&t, "tar", "app", "exec = \"tool\"\n"), t.0.join("state"));
        t.file("app/tool", "three");
        write_version(&m, "3.0").unwrap();
        t.file("app.bak-1.0-20260101-000000/tool", "one");
        t.file("app.bak-2.0-20260102-000000/tool", "two");
        put_back(&m, &kept(&m, &state).unwrap(), &state).unwrap();
        assert_eq!(kept(&m, &state).unwrap().version, "1.0");
        put_back(&m, &kept(&m, &state).unwrap(), &state).unwrap();
        assert_eq!((t.read("app/tool"), left(&m, &state)), ("one".into(), vec!["3.0".into(), "2.0".into()]));
        assert!(kept(&m, &state).is_none(), "nothing older is left");
        // One of them taken again: only that one is a version like any other.
        write_version(&m, "2.0").unwrap();
        taken_again(&m, &state);
        assert_eq!(left(&m, &state), ["3.0"]);
    }

    /// Back from 2.0, then 2.0 again after all, then 3.0: the way back is 2.0, not the older 1.0 (review 22.12.2026).
    #[test]
    fn a_version_taken_again_is_a_way_back_like_any_other() {
        let t = Tmp::new("back-again");
        let (m, state) = (app(&t, "tar", "app", "exec = \"tool\"\n"), t.0.join("state"));
        t.file("app/tool", "two");
        write_version(&m, "2.0").unwrap();
        t.file("app.bak-1.0-20260101-000000/tool", "one");
        put_back(&m, &kept(&m, &state).unwrap(), &state).unwrap();
        taken_again(&m, &state);
        assert_eq!(left(&m, &state), ["2.0"], "still on 1.0: it stays left");
        std::thread::sleep(std::time::Duration::from_millis(1100)); // the kept folders are named by the second
        update(&t, &m, "2.0", &[("tool", "two")]);
        taken_again(&m, &state);
        assert!(left(&m, &state).is_empty());
        std::thread::sleep(std::time::Duration::from_millis(1100));
        update(&t, &m, "3.0", &[("tool", "three")]);
        assert_eq!(kept(&m, &state).unwrap().version, "2.0");
    }

    /// Going back gives the older copy a link with the program's name of now. The next update knows it for Penjing's own:
    /// no "changed file", and no old folder kept for good because of it (review 22.12.2026).
    #[test]
    fn the_link_made_for_going_back_is_no_file_of_the_users() {
        let t = Tmp::new("back-link");
        let old = app(&t, "tar", "app", "exec = \"tool\"\n");
        let (m, state) = (app(&t, "tar", "app", "exec = \"tool-app\"\nold_exec = [\"tool\"]\n"), t.0.join("state"));
        update(&t, &old, "1.0", &[("tool", "one")]);
        update(&t, &m, "2.0", &[("tool-app", "two")]);
        put_back(&m, &kept(&m, &state).unwrap(), &state).unwrap();
        assert!(t.0.join("app/tool-app").is_symlink());
        std::thread::sleep(std::time::Duration::from_millis(1100));
        update(&t, &m, "3.0", &[("tool-app", "three")]);
        assert_eq!(t.read("app/tool-app"), "three");
        let names: Vec<String> =
            std::fs::read_dir(&t.0).unwrap().flatten().map(|e| e.file_name().into_string().unwrap()).collect();
        assert!(!names.iter().any(|n| n.starts_with("app.data-")), "{names:?}");
    }

    #[test]
    fn a_new_install_knows_nothing_of_the_one_before() {
        let t = Tmp::new("back-fresh");
        let (m, state) = (app(&t, "binary", "tool", ""), t.0.join("state"));
        t.file("tool", "two");
        t.file("state/tool.old", "one");
        t.file("state/tool.left", "3.0\n");
        write_version(&m, "2.0").unwrap();
        note_kept(&m, &state, Some("1.0"));
        forget_if_gone(&m, &state);
        assert!(kept(&m, &state).is_some() && !left(&m, &state).is_empty(), "an update keeps them");
        std::fs::remove_file(t.0.join("tool")).unwrap();
        forget_if_gone(&m, &state);
        assert!(kept(&m, &state).is_none() && left(&m, &state).is_empty());
    }

    #[test]
    fn a_failed_trade_leaves_the_app_where_it_was() {
        let t = Tmp::new("back-fail");
        let dest = t.file("Tool.AppImage", "two");
        assert!(trade(&t.0.join("missing"), &dest).unwrap_err().contains("Nothing changed"));
        assert!(trade_copies(&t.0.join("missing"), &dest).unwrap_err().contains("Nothing changed"));
        assert_eq!(t.read("Tool.AppImage"), "two");
    }
}
