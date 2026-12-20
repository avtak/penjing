//! The root helper's jobs that write files: repositories, the Arch upgrade, crash dumps and the charge limit. Each test
//! runs a copy of helper/penjing-root whose system folders (/etc, /var/lib, /run, /sys/class) and PATH lead into a
//! temporary folder, with stand-in package tools. Nothing runs as root and nothing outside that folder changes.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

const PINNED: &str = "B0CF73ECBFF5745D84ADA005C4CD7815F6402CD3"; // packaging/apt/penjing.asc

struct Sys(PathBuf);

impl Drop for Sys {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Sys {
    fn new(name: &str) -> Sys {
        let t = std::fs::canonicalize(std::env::temp_dir())
            .unwrap()
            .join(format!("test-penjing-root-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&t);
        let s = Sys(t);
        for d in ["run", "etc/apt/sources.list.d", "etc/yum.repos.d", "var/lib", "bin", "home"] {
            std::fs::create_dir_all(s.p(d)).unwrap();
        }
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let t = s.0.display().to_string();
        let mut h = std::fs::read_to_string(root.join("helper/penjing-root")).unwrap();
        // This computer's own package managers must never answer: only stand-ins and these plain tools are on PATH.
        for (a, b) in [
            ("PATH=/usr/sbin:/usr/bin:/sbin:/bin\n", format!("PATH={t}/bin\n")),
            ("/etc/", format!("{t}/etc/")),
            ("/var/lib/", format!("{t}/var/lib/")),
            ("-p /run ", format!("-p {t}/run ")),
            ("/sys/class/", format!("{t}/sys/class/")),
            ("/usr/local/share/", format!("{t}/usr/local/share/")),
        ] {
            assert!(h.contains(a), "{a}");
            h = h.replace(a, &b);
        }
        s.write("helper", &h);
        for tool in [
            "bash", "sh", "sed", "awk", "grep", "tr", "sort", "paste", "cut", "head", "cat", "mkdir", "mktemp", "rm",
            "mv", "cp", "ln", "install", "realpath", "readlink", "dirname", "basename", "gpg", "timeout", "find", "wc",
            "uname", "env", "touch",
        ] {
            let real = std::env::split_paths(&std::env::var_os("PATH").unwrap())
                .map(|d| d.join(tool))
                .find(|p| p.is_file())
                .unwrap_or_else(|| panic!("{tool} is not here"));
            std::os::unix::fs::symlink(real, s.p("bin").join(tool)).unwrap();
        }
        // Everything here counts as root's; the caller is "user 0" with a home in the folder.
        s.tool("stat", "case \"$2\" in %u) echo 0 ;; *) exec /usr/bin/stat \"$@\" ;; esac");
        s.tool("getent", &format!("echo \"me:x:0:0::{t}/home:/bin/sh\""));
        s.tool("setpriv", "while [ \"$1\" != -- ]; do shift; done; shift; exec \"$@\"");
        s.tool("systemctl", "");
        s
    }

    fn p(&self, rel: &str) -> PathBuf {
        self.0.join(rel)
    }
    fn write(&self, rel: &str, text: &str) {
        std::fs::create_dir_all(self.p(rel).parent().unwrap()).unwrap();
        std::fs::write(self.p(rel), text).unwrap();
    }
    fn read(&self, rel: &str) -> String {
        std::fs::read_to_string(self.p(rel)).unwrap_or_default()
    }
    /// A stand-in program. Every call goes into log.
    fn tool(&self, name: &str, body: &str) {
        let f = format!("bin/{name}");
        self.write(&f, &format!("#!/bin/bash\nT={}\necho \"{name} $*\" >> \"$T/log\"\n{body}\n", self.0.display()));
        std::fs::set_permissions(self.p(&f), std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    fn run(&self, args: &[&str]) -> (bool, String) {
        let o = Command::new("bash").arg(self.p("helper")).args(args).env_remove("PKEXEC_UID").output().unwrap();
        (o.status.success(), format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
    }
    /// The key file as penjing hands it over. Returns its path.
    fn key(&self, keys: &[&str]) -> String {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let text: String = keys.iter().map(|k| std::fs::read_to_string(root.join(k)).unwrap()).collect();
        let rel = "home/.local/state/penjing/repos/key-0123456789abcdef/key";
        self.write(rel, &text);
        self.p(rel).display().to_string()
    }
    fn catalogue(&self) {
        let repo = |pm: &str, more: &str| {
            format!(
                "\n[[vendor.repo]]\npm = \"{pm}\"\nurl = \"https://pkg.demo.test/{pm}\"\n{more}arch = [\"x86_64\", \"amd64\", \"aarch64\", \"arm64\"]\nkey_url = \"https://pkg.demo.test/key\"\nfingerprints = [\"{PINNED}\"]\n"
            )
        };
        self.write(
            "usr/local/share/penjing/vendors.toml",
            &format!("# a comment\n[[vendor]]\nid = \"demo\"\nname = \"Demo App\"\npackage = \"demo\"\nlinks = [\"demo.test\"]\n{}{}", repo("dnf", ""), repo("apt", "suite = \"{codename}\"\ncomponents = \"main\"\n")),
        );
        self.write("etc/os-release", "ID=demo\nVERSION_CODENAME=tester\n");
    }
    /// What lies in the system folders, without the stand-ins.
    fn written(&self) -> Vec<String> {
        let o = Command::new("find").args(["etc", "var", "run", "-type", "f"]).current_dir(&self.0).output().unwrap();
        let mut v: Vec<String> =
            String::from_utf8_lossy(&o.stdout).lines().map(String::from).filter(|l| l != "etc/os-release").collect();
        v.sort();
        v
    }
}

const OURS: &str = "packaging/apt/penjing.asc";
const OTHER: &str = "tests/data/other-key.asc";

fn debian(name: &str) -> Sys {
    let s = Sys::new(name);
    s.catalogue();
    s.tool("apt-get", "[ -e \"$T/broken\" ] && echo 'E: The repository is not signed.'; exit 0");
    s.tool(
        "apt-cache",
        "[ -e \"$T/empty\" ] || echo 'demo | 1.0 | https://pkg.demo.test/apt tester/main amd64 Packages'",
    );
    s.tool("dpkg", "echo amd64");
    s
}

#[test]
fn a_vendors_repository_is_added_and_removed_with_apt() {
    let s = debian("apt");
    let key = s.key(&[OURS]);
    let (ok, out) = s.run(&["add-repo", "demo", "https://pkg.demo.test/apt", PINNED, &key]);
    assert!(ok, "{out}");
    let t = s.0.display();
    assert_eq!(
        s.read("etc/apt/sources.list.d/penjing-demo.sources"),
        format!(
            "Types: deb\nURIs: https://pkg.demo.test/apt\nSuites: tester\nComponents: main\nArchitectures: amd64\nSigned-By: {t}/etc/apt/keyrings/penjing-demo.gpg\n"
        )
    );
    assert_eq!(
        s.written(),
        ["etc/apt/keyrings/penjing-demo.gpg", "etc/apt/sources.list.d/penjing-demo.sources"],
        "and no temporary folder is left"
    );
    for f in s.written() {
        assert_eq!(std::fs::metadata(s.p(&f)).unwrap().permissions().mode() & 0o777, 0o644, "{f}");
    }
    // A second time: refused, what is there stays.
    let (ok, out) = s.run(&["add-repo", "demo", "https://pkg.demo.test/apt", PINNED, &key]);
    assert!(!ok && out.contains("exists already"), "{out}");
    assert!(s.p("etc/apt/sources.list.d/penjing-demo.sources").exists());
    // Out again, and only penjing's own files.
    s.write("etc/apt/sources.list.d/demo.sources", "the vendor's own");
    let (ok, out) = s.run(&["remove-repo", "demo"]);
    assert!(ok, "{out}");
    assert_eq!(s.written(), ["etc/apt/sources.list.d/demo.sources"]);
    let (ok, out) = s.run(&["remove-repo", "demo"]);
    assert!(ok && out.contains("was not there"), "{out}");
}

#[test]
fn a_repository_that_is_not_exactly_the_pinned_one_is_refused() {
    let s = debian("refuse");
    let url = "https://pkg.demo.test/apt";
    let other = "0".repeat(40);
    let key = s.key(&[OURS]);
    let no = |args: &[&str], why: &str| {
        let (ok, out) = s.run(&[&["add-repo"], args].concat());
        assert!(!ok && out.contains(why), "{args:?}: {out}");
        assert!(s.written().is_empty(), "{args:?} left {:?}", s.written());
    };
    no(&["demo", "https://evil.test/apt", PINNED, &key], "is not demo's repository");
    no(&["demo", "http://pkg.demo.test/apt", PINNED, &key], "not an https address");
    no(&["demo", "https://pkg.demo.test/apt\nURIs: https://evil.test", PINNED, &key], "not an https address");
    no(&["demo", url, &other, &key], "pinned keys");
    no(&["../demo", url, PINNED, &key], "not a repository id");
    no(&["nobody", url, PINNED, &key], "has no apt repository");
    no(&["demo", url, PINNED, "/etc/passwd"], "must be penjing's");
    no(&["demo", url, PINNED], "add-repo takes");
    // The key file: another key, the pinned one with a second beside it, a link, nothing.
    for keys in [&[OTHER][..], &[OURS, OTHER]] {
        s.key(keys);
        no(&["demo", url, PINNED, &key], "does not hold exactly the pinned keys");
    }
    std::fs::remove_file(&key).unwrap();
    no(&["demo", url, PINNED, &key], "no such key file");
    std::os::unix::fs::symlink(s.p("etc/os-release"), &key).unwrap();
    no(&["demo", url, PINNED, &key], "without links");
    std::fs::remove_file(&key).unwrap();
    s.key(&[OURS]);
    // The package manager does not like it, or the package is not in it: everything is taken out again.
    s.write("broken", "");
    no(&["demo", url, PINNED, &key], "apt could not read");
    std::fs::remove_file(s.p("broken")).unwrap();
    s.write("empty", "");
    no(&["demo", url, PINNED, &key], "is not in the new repository");
    // A catalogue others can write to is not root's word.
    std::fs::remove_file(s.p("empty")).unwrap();
    std::fs::set_permissions(s.p("usr/local/share/penjing/vendors.toml"), std::fs::Permissions::from_mode(0o666))
        .unwrap();
    no(&["demo", url, PINNED, &key], "not root's");
}

fn fedora(name: &str) -> Sys {
    let s = Sys::new(name);
    s.catalogue();
    s.tool(
        "dnf5",
        "case \"$*\" in *repoquery*) [ -e \"$T/empty\" ] || echo demo ;; *makecache*) [ ! -e \"$T/broken\" ] ;; esac",
    );
    // rpm 6: a key is named by its full fingerprint.
    s.tool(
        "rpm",
        "case \"$*\" in\n  '--import '*) gpg --no-autostart --show-keys --with-colons \"$2\" 2>/dev/null | awk -F: '/^fpr/ { print tolower($10) \"-1\"; exit }' >> \"$T/keys\" ;;\n  *gpg-pubkey) cat \"$T/keys\" 2>/dev/null ;;\nesac",
    );
    s.tool("rpmkeys", "grep -v \"^$2\" \"$T/keys\" > \"$T/keys.new\"; mv \"$T/keys.new\" \"$T/keys\"");
    s
}

#[test]
fn with_dnf_the_key_goes_with_the_repository_that_brought_it() {
    let s = fedora("dnf");
    let key = s.key(&[OURS]);
    let add = ["add-repo", "demo", "https://pkg.demo.test/dnf", PINNED, &key];
    let (ok, out) = s.run(&add);
    assert!(ok, "{out}");
    let repo = s.read("etc/yum.repos.d/penjing-demo.repo");
    assert!(repo.starts_with("[penjing-demo]\nname=Demo App (official, added by penjing)\nbaseurl=https://pkg.demo.test/dnf\nenabled=1\ngpgcheck=1\nrepo_gpgcheck=1\ngpgkey=file://"), "{repo}");
    assert_eq!(s.read("keys"), format!("{}-1\n", PINNED.to_lowercase()));
    assert!(s.p(&format!("var/lib/penjing/rpm-keys/{PINNED}")).exists());
    let (ok, out) = s.run(&["remove-repo", "demo"]);
    assert!(ok && s.written().is_empty() && s.read("keys").is_empty(), "{out} {:?}", s.written());
    // A repository dnf cannot read: the key it brought goes too.
    s.write("broken", "");
    let (ok, out) = s.run(&add);
    assert!(
        !ok && out.contains("Nothing kept") && s.written().is_empty() && s.read("keys").is_empty(),
        "{out} {:?}",
        s.written()
    );
    std::fs::remove_file(s.p("broken")).unwrap();
    // A key that was trusted before is not penjing's to take away.
    s.write("keys", &format!("{}-1\n", PINNED.to_lowercase()));
    assert!(s.run(&add).0);
    let (ok, out) = s.run(&["remove-repo", "demo"]);
    assert!(ok && s.read("keys").contains(&PINNED.to_lowercase()), "{out}");
    // Nor one that another repository of the same server still uses.
    s.write("keys", "");
    assert!(s.run(&add).0);
    s.write("etc/yum.repos.d/demo.repo", "baseurl=https://pkg.demo.test/dnf\n");
    let (ok, out) = s.run(&["remove-repo", "demo"]);
    assert!(ok && out.contains("kept key") && !s.read("keys").is_empty(), "{out}");
}

/// `plan` answers the dry run (-Sup), `info` the question what a package replaces, `have` which are installed.
fn arch(name: &str, plan: &str, info: &str, have: &str) -> Sys {
    let s = Sys::new(name);
    s.write("var/lib/pacman/sync/core.db", "x");
    std::fs::create_dir_all(s.p("var/lib/pacman/local")).unwrap();
    s.tool("pacman", &format!("case \"$1\" in\n  -Sup) {plan} ;;\n  -Si) {info} ;;\n  -Qq) {have} ;;\nesac"));
    s
}

fn upgraded(s: &Sys) -> bool {
    s.read("log").lines().any(|l| l == "pacman -Syu --noconfirm")
}

#[test]
fn the_arch_upgrade_runs_only_with_a_plan_that_was_read() {
    let info = "printf 'Name      : new\\nReplaces  : old>=1  other\\n'";
    let none = "printf 'Name      : new\\nReplaces  : None\\n'";
    let s = arch("plan", "echo new", none, "exit 1");
    assert!(s.run(&["system-upgrade"]).0 && upgraded(&s));
    let s = arch("nothing", ":", none, "exit 1");
    assert!(s.run(&["system-upgrade"]).0 && upgraded(&s), "nothing waiting is a plan too");
    // An installed package would be replaced: named, and nothing runs.
    let s = arch("replaces", "echo new", info, "[ \"$3\" = old ] && echo old");
    let (ok, out) = s.run(&["system-upgrade"]);
    assert!(!ok && out.contains("old is replaced by new") && !out.contains("other is") && !upgraded(&s), "{out}");
    // `new` is installed already and provides the old name (pacman -Qq old answers "new"): nothing is removed.
    let s = arch("provides", "echo new", info, "echo new");
    let (ok, out) = s.run(&["system-upgrade"]);
    assert!(ok && upgraded(&s), "{out}");
    // The plan, or what a package replaces, could not be read: never taken for "nothing is replaced".
    for (name, plan, info) in
        [("noplan", "exit 1", none), ("noinfo", "echo new", "exit 1"), ("emptyinfo", "echo new", ":")]
    {
        let s = arch(name, plan, info, "exit 1");
        let (ok, out) = s.run(&["system-upgrade"]);
        assert!(!ok && out.contains("could not read pacman's plan") && !upgraded(&s), "{name}: {out}");
    }
    let s = arch("install", ":", none, "exit 1");
    for bad in ["--overwrite", "a b", "../x", ""] {
        assert!(!s.run(&["install", bad]).0, "{bad}");
    }
    assert!(!s.read("log").contains("pacman"));
    assert!(s.run(&["install", "ripgrep"]).0);
    assert_eq!(s.read("log").lines().next_back(), Some("pacman -S --needed --noconfirm -- ripgrep"));
}

#[test]
fn only_old_crash_dumps_go() {
    let s = Sys::new("dumps");
    let id = "0123456789abcdef0123456789abcdef";
    let d = "var/lib/systemd/coredump";
    let old = format!("core.app.1000.{id}.12.1700000000000000.zst");
    let new = format!("core.app.1000.{id}.13.1700000000000000.zst");
    let others = [".#core.app.1", "notes.txt", "core.mine"];
    for f in [&old[..], &new].into_iter().chain(others) {
        s.write(&format!("{d}/{f}"), "x");
    }
    s.write("outside", "x");
    let link = format!("core.app.1000.{id}.14.1700000000000000.zst");
    std::os::unix::fs::symlink(s.p("outside"), s.p(d).join(&link)).unwrap();
    for f in [&old[..]].into_iter().chain(others) {
        std::fs::File::options()
            .write(true)
            .open(s.p(d).join(f))
            .unwrap()
            .set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(9 * 86_400))
            .unwrap();
    }
    let (ok, out) = s.run(&["remove-old", "coredumps"]);
    assert!(ok && out.contains("removed 1 crash dump"), "{out}");
    assert!(!s.p(d).join(&old).exists());
    for f in [&new[..], &link].into_iter().chain(others) {
        assert!(s.p(d).join(f).symlink_metadata().is_ok(), "{f}");
    }
    // A folder others can write to is left alone.
    s.write(&format!("{d}/{old}"), "x");
    std::fs::File::options().write(true).open(s.p(d).join(&old)).unwrap().set_modified(std::time::UNIX_EPOCH).unwrap();
    std::fs::set_permissions(s.p(d), std::fs::Permissions::from_mode(0o777)).unwrap();
    let (_, out) = s.run(&["remove-old", "coredumps"]);
    assert!(out.contains("left alone") && out.contains("failed: coredumps") && s.p(d).join(&old).exists(), "{out}");
}

#[test]
fn the_charge_limit_is_a_number_and_set_at_boot() {
    let s = Sys::new("battery");
    let f = "sys/class/power_supply/BAT0/charge_control_end_threshold";
    s.write(f, "100\n");
    std::fs::create_dir_all(s.p("etc/systemd/system")).unwrap();
    for bad in ["19", "101", "80; reboot", "", "-1"] {
        assert!(!s.run(&["battery-limit", bad]).0, "{bad}");
    }
    assert_eq!(s.read(f), "100\n");
    let (ok, out) = s.run(&["battery-limit", "80"]);
    assert!(ok && s.read(f) == "80\n", "{out}");
    assert!(s.read("etc/systemd/system/penjing-battery-limit.service").contains("echo 80 > "));
    // A unit that does it already is changed, not doubled.
    assert!(s.run(&["battery-limit", "60"]).0);
    let unit = s.read("etc/systemd/system/penjing-battery-limit.service");
    assert!(unit.contains("echo 60 > ") && !unit.contains("echo 80"), "{unit}");
}
