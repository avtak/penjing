//! plugins/vm-disks on a throwaway home: which disks it lists, which it keeps, and that cleaning moves one to the
//! Trash and refuses a disk another disk is built on.

use std::path::{Path, PathBuf};
use std::process::Command;

/// A qcow2 header (version 3, 10 GiB virtual) with an optional backing file name, then `fill` bytes.
fn qcow2(path: &Path, backing: &str, fill: usize) {
    let mut h = vec![0u8; 4096];
    h[0..4].copy_from_slice(b"QFI\xfb");
    h[4..8].copy_from_slice(&3u32.to_be_bytes());
    if !backing.is_empty() {
        h[8..16].copy_from_slice(&512u64.to_be_bytes());
        h[16..20].copy_from_slice(&(backing.len() as u32).to_be_bytes());
        h[512..512 + backing.len()].copy_from_slice(backing.as_bytes());
    }
    h[24..32].copy_from_slice(&(10u64 << 30).to_be_bytes());
    h.extend(std::iter::repeat_n(1u8, fill));
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, h).unwrap();
}

fn run(home: &Path, args: &[&str]) -> serde_json::Value {
    let exe = Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins/vm-disks/vm_disks.py");
    let o = Command::new(exe)
        .args(args)
        .env("HOME", home)
        .env("XDG_DATA_HOME", home.join(".local/share"))
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    serde_json::from_slice(&o.stdout).unwrap()
}

#[test]
fn vm_disks_lists_keeps_and_trashes() {
    let home: PathBuf = std::env::temp_dir().join(format!("penjing-vm-disks-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    let boxes = home.join(".local/share/gnome-boxes/images");
    qcow2(&boxes.join("fedora"), "", 2 << 20);
    std::fs::write(boxes.join("installer.iso"), vec![0u8; 2 << 20]).unwrap();
    qcow2(&home.join("VMs/base.img"), "", 1000);
    qcow2(&home.join("VMs/top.qcow2"), "base.img", 1000);
    qcow2(&home.join("a/b/c/d/four.qcow2"), "", 10);
    // Bases whose overlay is not listed (too deep, in a cache, another name, a json: or file: backing string) must
    // still be kept (safety review, 18.11.2026). An overlay is at least 64 KiB.
    for n in 1..=4 {
        qcow2(&home.join(format!("VMs/base{n}.qcow2")), "", 1000);
    }
    let base3 = home.join("VMs/base3.qcow2");
    qcow2(&home.join("p/q/r/s/t/u/v/over1.qcow2"), "../../../../../../../VMs/base1.qcow2", 70_000);
    qcow2(&home.join(".cache/vm/over2.qcow2"), "../../VMs/base2.qcow2", 70_000);
    qcow2(
        &home.join("vm/over3.raw"),
        &format!(r#"json:{{"driver":"qcow2","file":{{"driver":"file","filename":"{}"}}}}"#, base3.display()),
        70_000,
    );
    qcow2(&home.join("vm/over4.overlay"), "file:../VMs/base4.qcow2", 70_000);
    qcow2(&home.join("a/b/c/d/e/five.qcow2"), "", 10);
    qcow2(&home.join(".cache/cached.qcow2"), "", 10);
    std::fs::write(home.join("not-a-disk.img"), b"hello").unwrap();
    std::os::unix::fs::symlink(home.join("VMs/top.qcow2"), home.join("link.qcow2")).unwrap();
    let conf = home.join(".config/libvirt/qemu");
    std::fs::create_dir_all(&conf).unwrap();
    std::fs::write(conf.join("f.xml"), format!(
        "<domain><name>f</name><title>My Fedora</title><devices><disk><source file='{}'/></disk></devices></domain>",
        boxes.join("fedora").display())).unwrap();

    let items = run(&home, &["clean", "--dry-run"])["items"].as_array().unwrap().clone();
    let names: Vec<&str> = items.iter().map(|i| i["name"].as_str().unwrap()).collect();
    assert_eq!(
        names,
        ["VM disk ~/.local/share/gnome-boxes/images/fedora", "VM disk ~/VMs/top.qcow2", "VM disk ~/a/b/c/d/four.qcow2"]
    );
    for i in &items {
        assert_eq!(i["default"], false);
        assert_eq!(i["permanent"], false);
    }
    assert!(items[0]["detail"].as_str().unwrap().contains("The VM My Fedora uses it"));
    assert!(items[1]["detail"].as_str().unwrap().contains("Built on base.img"));

    let base = format!("vmdisk-{}", &sha256(&home.join("VMs/base.img"))[..12]);
    let fedora = items[0]["id"].as_str().unwrap();
    let r = run(&home, &["clean", fedora, &base]);
    assert_eq!(r["cleaned"], serde_json::json!([fedora]));
    assert!(r["failed"][0]["error"].as_str().unwrap().contains("built on it"), "{r}");
    assert!(!boxes.join("fedora").exists());
    assert!(home.join(".local/share/Trash/files/fedora").exists());
    assert!(home.join("VMs/base.img").exists());
    // Without names nothing goes: every disk is the user's choice.
    assert_eq!(run(&home, &["clean"])["cleaned"], serde_json::json!([]));
    let _ = std::fs::remove_dir_all(&home);
}

/// The plugin's id for a disk is the SHA-256 of its real path.
fn sha256(p: &Path) -> String {
    use std::io::Write;
    use std::process::Stdio;
    let real = std::fs::canonicalize(p).unwrap();
    let mut c = Command::new("sha256sum").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    c.stdin.take().unwrap().write_all(real.as_os_str().as_encoded_bytes()).unwrap();
    let out = String::from_utf8(c.wait_with_output().unwrap().stdout).unwrap();
    out.split_whitespace().next().unwrap().to_string()
}
