//! Cleaning really runs, on a throwaway home with fake programs (gio, podman, docker, flatpak, uv, xdg-user-dir):
//! a clean removes what the list showed and nothing else, and a changed or unknown item is refused. Nothing here
//! touches the real home, the real Trash, a container engine or a mount.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn plugin(name: &str, file: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins").join(name).join(file)
}

fn temp_home(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("penjing-test-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn fake(bin: &Path, name: &str, text: &str) {
    std::fs::create_dir_all(bin).unwrap();
    std::fs::write(bin.join(name), text).unwrap();
    std::fs::set_permissions(bin.join(name), std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// `gio trash -- PATH` moves the path into $HOME/fake-trash: the real Trash is never reached.
const FAKE_GIO: &str = "#!/bin/sh\n[ \"$1\" = trash ] || exit 1\nshift\n[ \"$1\" = -- ] && shift\n\
mkdir -p \"$HOME/fake-trash\" && mv -- \"$1\" \"$HOME/fake-trash/\"\n";

/// Runs a plugin with HOME and PATH (the fake programs first, then the system's) set; `envs` are added.
fn run(home: &Path, exe: &Path, args: &[&str], envs: &[(&str, String)]) -> Output {
    let mut c = Command::new("python3");
    c.arg(exe)
        .args(args)
        .env("HOME", home)
        .env("PENJING_IN_CONTAINER", "0")
        .env("PATH", format!("{}:/usr/bin:/bin", home.join("fakebin").display()));
    for k in ["DOCKER_HOST", "XDG_DATA_HOME", "XDG_CACHE_HOME", "XDG_CONFIG_HOME", "PENJING_APPS_PATH"] {
        c.env_remove(k);
    }
    for (k, v) in envs {
        c.env(k, v);
    }
    c.output().unwrap()
}

fn json_of(o: &Output) -> serde_json::Value {
    assert!(o.status.success(), "{}\n{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    serde_json::from_slice(&o.stdout)
        .unwrap_or_else(|e| panic!("not JSON ({e}): {}", String::from_utf8_lossy(&o.stdout)))
}

fn dry_run(home: &Path, exe: &Path, envs: &[(&str, String)]) -> Vec<serde_json::Value> {
    let v = json_of(&run(home, exe, &["clean", "--dry-run"], envs));
    v["items"].as_array().unwrap().clone()
}

fn clean(home: &Path, exe: &Path, ids: &[&str], envs: &[(&str, String)]) -> serde_json::Value {
    let mut args = vec!["clean"];
    args.extend_from_slice(ids);
    json_of(&run(home, exe, &args, envs))
}

fn ids_of(v: &serde_json::Value) -> Vec<String> {
    v["cleaned"].as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect()
}

fn failed_ids(v: &serde_json::Value) -> Vec<String> {
    v["failed"].as_array().unwrap().iter().map(|x| x["id"].as_str().unwrap().to_string()).collect()
}

/// A stateful fake podman: its images are the JSON in $FAKE_STATE, and rmi removes them from that file.
const FAKE_PODMAN: &str = r#"#!/usr/bin/env python3
import json, os, sys
P = os.environ["FAKE_STATE"]
I = json.load(open(P))["images"]
a = sys.argv[1:]
def save():
    json.dump({"images": I}, open(P, "w"))
if a[:1] == ["info"]:
    print("false" if "ServiceIsRemote" in a[-1] else "|")
elif a[:1] == ["--version"]:
    print("podman version 5.0.0")
elif a[:2] == ["ps", "-a"]:
    print("[]" if "--external" in a else "")
elif a[:2] == ["system", "df"]:
    sys.exit(1)
elif a[:2] == ["images", "-a"] and "dangling=true" in a:
    print("\n".join(k for k, v in I.items() if not [t for t in v["RepoTags"] if t != "<none>:<none>"]))
elif a[:2] == ["images", "-a"] and "--filter" not in a:
    print("\n".join(I))
elif a[:2] == ["image", "inspect"] and "--format" in a:
    print(next((k for k, v in I.items() if k == a[-1] or a[-1] in v["RepoTags"]), ""))
elif a[:2] == ["image", "inspect"]:
    print(json.dumps([I[i] for i in a[2:] if i in I]))
elif a[:2] == ["image", "exists"]:
    sys.exit(0 if a[2] in I else 1)
elif a[:1] == ["rmi"]:
    for i in a[1:]:
        if i not in I:
            print(f"Error: no such image {i}", file=sys.stderr)
            sys.exit(1)
        del I[i]
    save()
else:
    sys.exit(1)
"#;

fn image(id: &str, tags: &[&str], digests: &[&str], names: &[&str]) -> serde_json::Value {
    serde_json::json!({"Id": id, "Parent": "", "RepoTags": tags, "RepoDigests": digests, "NamesHistory": names,
        "Size": 5000000, "Created": "2026-01-01T00:00:00Z", "GraphDriver": {"Data": {}}})
}

fn write_state(path: &Path, images: serde_json::Value) {
    std::fs::write(path, serde_json::json!({"images": images}).to_string()).unwrap();
}

fn state_ids(path: &Path) -> Vec<String> {
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let mut ids: Vec<String> = v["images"].as_object().unwrap().keys().cloned().collect();
    ids.sort();
    ids
}

#[test]
fn containers_clean_removes_only_the_images_the_list_showed() {
    let home = temp_home("containers-clean");
    let bin = home.join("fakebin");
    fake(&bin, "podman", FAKE_PODMAN);
    fake(&bin, "docker", "#!/bin/sh\nexit 1\n"); // no real Docker daemon is ever asked
    let (ha, hc, he) = ("a".repeat(64), "c".repeat(64), "e".repeat(64));
    let state = home.join("state.json");
    let alpine = image(&ha, &["docker.io/library/alpine:latest"], &["docker.io/library/alpine@sha256:1111"], &[]);
    let old = |h: &str, tag: &str| {
        let (digest, name) =
            (format!("docker.io/library/alpine@sha256:{tag}"), format!("docker.io/library/alpine:{tag}"));
        image(h, &[], &[digest.as_str()], &[name.as_str()])
    };
    write_state(&state, serde_json::json!({ &ha: alpine, &hc: old(&hc, "3.1") }));
    let exe = plugin("containers", "containers.py");
    let envs = [("FAKE_STATE", state.display().to_string())];

    // The list shows one replaced image that nothing uses.
    let listed = dry_run(&home, &exe, &envs);
    let bucket = listed
        .iter()
        .find(|i| i["id"].as_str().unwrap().starts_with("podman-untagged-"))
        .unwrap_or_else(|| panic!("{listed:?}"));
    let shown = bucket["id"].as_str().unwrap().to_string();

    // Another replaced image appears after the list was shown. Cleaning what was shown must not take it.
    write_state(&state, serde_json::json!({ &ha: alpine, &hc: old(&hc, "3.1"), &he: old(&he, "3.2") }));
    let v = clean(&home, &exe, &[&shown], &envs);
    assert_eq!(ids_of(&v), Vec::<String>::new(), "{v}");
    assert_eq!(failed_ids(&v), vec![shown.clone()], "{v}");
    assert!(state_ids(&state).contains(&he), "the image that was not shown was removed: {:?}", state_ids(&state));

    // Listed again, the bucket has both images, and cleaning it removes both.
    let listed = dry_run(&home, &exe, &envs);
    let fresh = listed.iter().find(|i| i["id"].as_str().unwrap().starts_with("podman-untagged-")).unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    assert_ne!(fresh, shown, "a changed set must get a new id");
    let v = clean(&home, &exe, &[&fresh], &envs);
    assert_eq!(ids_of(&v), vec![fresh.clone()], "{v}");
    assert_eq!(state_ids(&state), vec![ha.clone()], "the replaced images should be gone");
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn downloads_clean_moves_only_the_disc_image_that_was_offered() {
    let home = temp_home("downloads-clean");
    let bin = home.join("fakebin");
    fake(&bin, "gio", FAKE_GIO);
    fake(&bin, "xdg-user-dir", &format!("#!/bin/sh\necho {}/Downloads\n", home.display()));
    let dl = home.join("Downloads");
    std::fs::create_dir_all(&dl).unwrap();
    // A disc image: "CD001" at byte 0x8001, the way ISO 9660 marks it.
    let mut iso = vec![0u8; 0x8001];
    iso.extend_from_slice(b"CD001");
    iso.extend_from_slice(&[0u8; 64]);
    std::fs::write(dl.join("distro.iso"), &iso).unwrap();
    let exe = plugin("downloads", "downloads.py");
    let items = dry_run(&home, &exe, &[]);
    let it = items
        .iter()
        .find(|i| i["name"].as_str().unwrap().contains("distro.iso"))
        .unwrap_or_else(|| panic!("{items:?}"));
    let id = it["id"].as_str().unwrap().to_string();
    assert_eq!(it["default"], false, "a disc image is not ticked: {it}");

    // Without names nothing unticked goes.
    let v = clean(&home, &exe, &[], &[]);
    assert!(ids_of(&v).is_empty() && dl.join("distro.iso").exists(), "{v}");
    // An id that was not offered is refused, and the file stays.
    let v = clean(&home, &exe, &["iso-000000000000"], &[]);
    assert!(ids_of(&v).is_empty() && dl.join("distro.iso").exists(), "{v}");
    // The offered one goes to the (fake) Trash.
    let v = clean(&home, &exe, &[&id], &[]);
    assert_eq!(ids_of(&v), vec![id.clone()], "{v}");
    assert!(!dl.join("distro.iso").exists() && home.join("fake-trash/distro.iso").exists());
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn flatpak_leftovers_clean_moves_the_unused_app_folder_and_keeps_the_installed_one() {
    let home = temp_home("flatpak-clean");
    let bin = home.join("fakebin");
    fake(&bin, "gio", FAKE_GIO);
    fake(&bin, "flatpak", "#!/bin/sh\n[ \"$1 $2\" = 'list --app' ] && echo org.kept.App\nexit 0\n");
    for app in ["org.gone.App", "org.kept.App"] {
        std::fs::create_dir_all(home.join(".var/app").join(app).join("data")).unwrap();
        std::fs::write(home.join(".var/app").join(app).join("data/settings"), "x").unwrap();
    }
    let exe = plugin("flatpak-leftovers", "flatpak_leftovers.py");
    let items = dry_run(&home, &exe, &[]);
    let ids: Vec<String> = items.iter().map(|i| i["id"].as_str().unwrap().to_string()).collect();
    assert_eq!(ids, vec!["flatpak-leftover:org.gone.App".to_string()], "{items:?}");
    // The installed app's folder is not an item, so cleaning it by name is refused.
    let v = clean(&home, &exe, &["flatpak-leftover:org.kept.App"], &[]);
    assert!(ids_of(&v).is_empty() && home.join(".var/app/org.kept.App/data/settings").exists(), "{v}");
    let v = clean(&home, &exe, &["flatpak-leftover:org.gone.App"], &[]);
    assert_eq!(ids_of(&v), vec!["flatpak-leftover:org.gone.App".to_string()], "{v}");
    assert!(!home.join(".var/app/org.gone.App").exists() && home.join("fake-trash/org.gone.App").exists());
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn app_data_clear_moves_one_cache_folder_and_refuses_settings() {
    let home = temp_home("appdata-clear");
    let bin = home.join("fakebin");
    fake(&bin, "gio", FAKE_GIO);
    std::fs::create_dir_all(home.join(".cache/somecache")).unwrap();
    std::fs::write(home.join(".cache/somecache/blob"), "x").unwrap();
    std::fs::create_dir_all(home.join(".local/share/someapp")).unwrap();
    std::fs::write(home.join(".local/share/someapp/data"), "keep").unwrap();
    let exe = plugin("app-data", "app_data.py");
    let envs = [("PENJING_APPDATA_ROOT", home.display().to_string())];
    let o = run(&home, &exe, &["clear", ".local/share/someapp"], &envs);
    assert!(
        !o.status.success() && home.join(".local/share/someapp/data").exists(),
        "{}",
        String::from_utf8_lossy(&o.stdout)
    );
    let o = run(&home, &exe, &["clear", ".cache/somecache"], &envs);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert!(!home.join(".cache/somecache").exists() && home.join("fake-trash/somecache/blob").exists());
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn app_data_clear_leaves_a_cache_with_a_disk_mounted_inside() {
    // The mount table is read through care_common.mounts_within; the check is swapped for one that reports a mount.
    let home = temp_home("appdata-mount");
    let bin = home.join("fakebin");
    fake(&bin, "gio", FAKE_GIO);
    std::fs::create_dir_all(home.join(".cache/share/deep")).unwrap();
    std::fs::write(home.join(".cache/share/deep/file"), "x").unwrap();
    let code = "import sys; sys.path.insert(0, sys.argv[1]); import app_data as ad\n\
ad.mounts_within = lambda p: ['/fake/mount']\n\
try:\n    ad.clear('.cache/share')\nexcept SystemExit as e:\n    print('exit', e.code)";
    let o = Command::new("python3")
        .args(["-c", code, plugin("app-data", "").to_str().unwrap()])
        .env("HOME", &home)
        .env("PENJING_IN_CONTAINER", "0")
        .env("PENJING_APPDATA_ROOT", &home)
        .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
        .output()
        .unwrap();
    let out = String::from_utf8_lossy(&o.stdout).to_string();
    let err = String::from_utf8_lossy(&o.stderr).to_string();
    assert!(out.contains("exit 1") && err.contains("mounted"), "{out}\n{err}");
    assert!(home.join(".cache/share/deep/file").exists(), "a folder with a mount inside was moved");
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn old_versions_clean_uninstalls_the_offered_uv_python_and_keeps_a_pinned_one() {
    let home = temp_home("uvpy-clean");
    let base = home.join(".local/share/uv/python");
    for key in ["cpython-3.12.1-linux-x86_64-gnu", "cpython-3.11.9-linux-x86_64-gnu"] {
        std::fs::create_dir_all(base.join(key)).unwrap();
        std::fs::write(base.join(key).join("bin"), "x").unwrap();
    }
    // A project pins 3.11.9 by its full uv key.
    std::fs::create_dir_all(home.join("proj")).unwrap();
    std::fs::write(home.join("proj/.python-version"), "cpython-3.11.9-linux-x86_64-gnu\n").unwrap();
    let bin = home.join("fakebin");
    // A fake uv that lists and uninstalls inside the throwaway home only.
    fake(
        &bin,
        "uv",
        &format!(
            r#"#!/usr/bin/env python3
import json, os, shutil, sys
base = "{base}"
a = sys.argv[1:]
if a[:2] == ["python", "dir"]:
    print(base)
elif a[:2] == ["cache", "dir"]:
    print("{home}/.cache/uv")
elif a[:3] == ["python", "list", "--only-installed"]:
    print(json.dumps([{{"key": k, "version": k.split("-")[1], "path": os.path.join(base, k)}} for k in sorted(os.listdir(base))]))
elif a[:2] == ["python", "uninstall"] and len(a) == 3:
    shutil.rmtree(os.path.join(base, a[2]))
else:
    sys.exit(1)
"#,
            base = base.display(),
            home = home.display()
        ),
    );
    let exe = plugin("old-versions", "old_versions.py");
    let items = dry_run(&home, &exe, &[]);
    let offered: Vec<&serde_json::Value> =
        items.iter().filter(|i| i["id"].as_str().unwrap().starts_with("uv-python-")).collect();
    let name_of = |v: &str| {
        offered.iter().find(|i| i["name"].as_str().unwrap().contains(v)).map(|i| i["id"].as_str().unwrap().to_string())
    };
    assert!(name_of("3.11.9").is_none(), "a pinned Python is offered: {offered:?}");
    let id = name_of("3.12.1").unwrap_or_else(|| panic!("{items:?}"));
    assert_eq!(offered.iter().find(|i| i["id"] == id.as_str()).unwrap()["default"], false, "uv pythons are not ticked");
    // Only the offered one is uninstalled.
    let v = clean(&home, &exe, &["uv-python-000000000000"], &[]);
    assert!(ids_of(&v).is_empty() && base.join("cpython-3.12.1-linux-x86_64-gnu").exists(), "{v}");
    let v = clean(&home, &exe, &[&id], &[]);
    assert_eq!(ids_of(&v), vec![id.clone()], "{v}");
    assert!(
        !base.join("cpython-3.12.1-linux-x86_64-gnu").exists() && base.join("cpython-3.11.9-linux-x86_64-gnu").exists()
    );
    let _ = std::fs::remove_dir_all(&home);
}

/// Runs `code` in python with the plugin's folder as argv[1], the throwaway home as HOME and a fake gio first on PATH.
fn py_with_fake_gio(home: &Path, plugin_dir: &str, code: &str) -> std::process::Output {
    let bin = home.join("fakebin");
    fake(&bin, "gio", FAKE_GIO);
    Command::new("python3")
        .args(["-c", code, plugin_dir])
        .env("HOME", home)
        .env("PENJING_IN_CONTAINER", "0")
        .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
        .output()
        .unwrap()
}

#[test]
fn flatpak_leftovers_clean_leaves_a_folder_with_a_disk_mounted_inside() {
    let home = temp_home("flatpak-mount");
    let folder = home.join(".var/app/org.gone.App");
    std::fs::create_dir_all(folder.join("share")).unwrap();
    std::fs::write(folder.join("share/keep"), "x").unwrap();
    let code = "import sys, os; sys.path.insert(0, sys.argv[1]); import flatpak_leftovers as f\n\
p = os.path.join(os.environ['HOME'], '.var/app/org.gone.App')\n\
f.leftovers = lambda: {'flatpak-leftover:org.gone.App': ('org.gone.App', p, os.lstat(p))}\n\
f.mounts_within = lambda p: ['/fake/mount']\n\
import json; print(json.dumps(f.clean(['flatpak-leftover:org.gone.App'])))";
    let o = py_with_fake_gio(&home, plugin("flatpak-leftovers", "").to_str().unwrap(), code);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(v["cleaned"], serde_json::json!([]), "{v}");
    assert!(folder.join("share/keep").exists(), "a folder with a mount inside was moved to the Trash");
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn agent_leftovers_trash_leaves_a_folder_with_a_disk_mounted_inside() {
    let home = temp_home("agent-mount");
    let folder = home.join("work/session");
    std::fs::create_dir_all(folder.join("deep")).unwrap();
    std::fs::write(folder.join("deep/keep"), "x").unwrap();
    let code = "import sys, os; sys.path.insert(0, sys.argv[1]); import agent_leftovers as a\n\
a.mounts_within = lambda p: ['/fake/mount']\n\
print(repr(a.trash(os.path.join(os.environ['HOME'], 'work/session'))))";
    let o = py_with_fake_gio(&home, plugin("agent-leftovers", "").to_str().unwrap(), code);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert!(String::from_utf8_lossy(&o.stdout).contains("mounted"), "{}", String::from_utf8_lossy(&o.stdout));
    assert!(folder.join("deep/keep").exists(), "a folder with a mount inside was moved to the Trash");
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn files_trash_leaves_a_folder_with_a_disk_mounted_inside() {
    let home = temp_home("files-mount");
    let folder = home.join("Downloads/unpacked");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("keep"), "x").unwrap();
    let code = "import sys, os; sys.path.insert(0, sys.argv[1]); import files as f\n\
p = os.path.join(os.path.realpath(os.environ['HOME']), 'Downloads/unpacked')\n\
f.old_items = lambda group: (None, [(p, 0, 0, True)])\n\
f.mounts_within = lambda p: ['/fake/mount']\n\
f.trash([p])\n\
f.mounts_within = lambda p: []\n\
f.trash([p])";
    let o = py_with_fake_gio(&home, plugin("files", "").to_str().unwrap(), code);
    let out = String::from_utf8_lossy(&o.stdout).into_owned();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let lines: Vec<serde_json::Value> = out.lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert!(
        lines[0]["failed"][0]["error"].as_str().unwrap().contains("mounted")
            && lines[0]["trashed"] == serde_json::json!([]),
        "{out}"
    );
    assert_eq!(lines[1]["trashed"].as_array().unwrap().len(), 1, "without a mount it goes: {out}");
    assert!(!folder.exists());
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn downloads_duplicate_check_takes_an_unreadable_installed_copy_as_no_proof() {
    use std::os::unix::fs::PermissionsExt;
    if Command::new("id").arg("-u").output().map(|o| o.stdout == b"0\n").unwrap_or(true) {
        return; // root reads every file
    }
    let home = temp_home("downloads-unreadable");
    let installer = home.join("Downloads/tool.AppImage");
    std::fs::create_dir_all(home.join("Downloads")).unwrap();
    std::fs::write(&installer, vec![7u8; 4096]).unwrap();
    let installed = home.join("apps/tool.AppImage");
    std::fs::create_dir_all(home.join("apps")).unwrap();
    std::fs::write(&installed, vec![9u8; 4096]).unwrap();
    std::fs::set_permissions(&installed, std::fs::Permissions::from_mode(0o000)).unwrap();
    let code = "import sys, os; sys.path.insert(0, sys.argv[1]); import downloads as d\n\
st = os.stat(sys.argv[2])\n\
m = {'id': 'tool', 'name': 'Tool', 'install': {'kind': 'appimage', 'path': '~/apps/tool.AppImage'}}\n\
print(d.appimage_match(sys.argv[2], st, [m]))";
    let o = Command::new("python3")
        .args(["-c", code, plugin("downloads", "").to_str().unwrap(), installer.to_str().unwrap()])
        .env("HOME", &home)
        .env("PENJING_IN_CONTAINER", "0")
        .output()
        .unwrap();
    std::fs::set_permissions(&installed, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert!(o.status.success(), "a copy that cannot be read ends the check: {}", String::from_utf8_lossy(&o.stderr));
    assert_eq!(String::from_utf8_lossy(&o.stdout).trim(), "None");
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn vm_disks_names_the_domain_to_virsh() {
    // A VM whose name begins with a dash must not be read by virsh as an option: the name follows --domain.
    let home = temp_home("virsh-domain");
    let bin = home.join("fakebin");
    fake(
        &bin,
        "virsh",
        &format!(
            "#!/bin/sh\necho \"$*\" >> {log}\ncase \"$*\" in *' list '*) echo '-odd';; esac\nexit 0\n",
            log = home.join("virsh.log").display()
        ),
    );
    let code = "import sys; sys.path.insert(0, sys.argv[1]); import vm_disks as v\nv.domains()";
    let o = Command::new("python3")
        .args(["-c", code, plugin("vm-disks", "").to_str().unwrap()])
        .env("HOME", &home)
        .env("PENJING_IN_CONTAINER", "0")
        .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let log = std::fs::read_to_string(home.join("virsh.log")).unwrap_or_default();
    assert!(log.lines().any(|l| l.contains("domstate --domain -odd")), "{log}");
    let _ = std::fs::remove_dir_all(&home);
}
