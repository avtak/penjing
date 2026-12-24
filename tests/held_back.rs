//! Updates that cannot be installed yet, on apt and zypper: they are not offered, they say why, and they do not stand
//! in the way of the others. Stand-in tools that print what the real ones printed in Ubuntu 24.04, Debian 13 and
//! openSUSE Tumbleweed on 22.12.2026, for a small repository with one package for each case.

use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

struct Lab(PathBuf);

impl Lab {
    fn new(tag: &str) -> Lab {
        let d = std::env::temp_dir().join(format!("penjing-held-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("bin")).unwrap();
        for t in [
            "bash", "sh", "env", "python3", "cat", "grep", "sed", "awk", "head", "tail", "tr", "sort", "dirname",
            "timeout", "touch", "seq",
        ] {
            let p =
                std::env::var("PATH").unwrap().split(':').map(|d| Path::new(d).join(t)).find(|p| p.is_file()).unwrap();
            std::os::unix::fs::symlink(p, d.join("bin").join(t)).unwrap();
        }
        Lab(d)
    }
    fn stub(&self, name: &str, body: &str) {
        use std::os::unix::fs::PermissionsExt;
        let f = self.0.join("bin").join(name);
        std::fs::write(&f, format!("#!/bin/bash\nL={}\n{body}\n", self.0.display())).unwrap();
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    fn run(&self, args: &[&str]) -> Value {
        let o = Command::new("bash")
            .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins/system/system.sh"))
            .args(args)
            .env("HOME", &self.0)
            .env("PATH", self.0.join("bin"))
            .env("PENJING_NO_PROMPT", "1")
            .output()
            .unwrap();
        let both = format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
        serde_json::from_slice(&o.stdout).unwrap_or_else(|e| panic!("{e}: {both}"))
    }
}

impl Drop for Lab {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn ids(v: &Value) -> Vec<&str> {
    v.as_array().into_iter().flatten().map(|u| u["id"].as_str().unwrap()).collect()
}

/// (reason, next) of one held update.
fn why<'a>(v: &'a Value, id: &str) -> (&'a str, Option<&'a str>) {
    let h = v["held"].as_array().unwrap().iter().find(|h| h["id"] == id).unwrap_or_else(|| panic!("no {id} in {v}"));
    (h["reason"].as_str().unwrap(), h["next"].as_str())
}

const APT_LIST: &str = r#"echo 'Listing...'
for p in pj-conf pj-hold pj-miss pj-new pj-nowhere pj-ok pj-phase; do
  [ -e $L/done ] && case $p in pj-new|pj-ok) continue;; esac
  echo "$p/unknown 2 all [upgradable from: 1]"
done"#;

const APT_GET: &str = r#"case "$*" in
"-s upgrade --with-new-pkgs") cat <<'O'
NOTE: This is only a simulation!
      apt-get needs root privileges for real execution.
Reading package lists...
Calculating upgrade...
The following NEW packages will be installed:
  pj-extra
The following upgrades have been deferred due to phasing:
  pj-phase
The following packages have been kept back:
  pj-conf pj-hold pj-miss pj-nowhere
The following packages will be upgraded:
  pj-new pj-ok
2 upgraded, 1 newly installed, 0 to remove and 5 not upgraded.
Inst pj-extra (1 localhost [all])
Inst pj-new [1] (2 localhost [all])
Inst pj-ok [1] (2 localhost [all])
Conf pj-extra (1 localhost [all])
O
;;
*pj-conf) printf 'The following packages will be REMOVED:\n  pj-other\nRemv pj-other [1]\nInst pj-conf [1] (2 localhost [all])\n' ;;
*pj-miss) printf 'The following packages have unmet dependencies:\n pj-miss : Depends: pj-lib (>= 2) but 1 is to be installed\nE: Unable to correct problems, you have held broken packages.\n'; exit 100 ;;
*pj-nowhere) printf 'The following packages have unmet dependencies:\n pj-nowhere : Depends: libnowhere7 (>= 7.1) but it is not installable\nE: Unable to correct problems, you have held broken packages.\n'; exit 100 ;;
esac"#;

fn ubuntu(tag: &str) -> Lab {
    let l = Lab::new(tag);
    l.stub("apt", APT_LIST);
    l.stub("apt-get", APT_GET);
    l.stub("apt-mark", "echo pj-hold");
    l.stub("apt-cache", "exit 0");
    l.stub("dpkg-query", "exit 0");
    l
}

#[test]
fn apt_offers_what_it_installs_and_says_why_the_rest_waits() {
    let v = ubuntu("apt").run(&["check"]);
    assert_eq!(ids(&v["updates"]), ["pj-new", "pj-ok"], "one that needs a new package installs too");
    assert_eq!(ids(&v["held"]), ["pj-conf", "pj-hold", "pj-miss", "pj-nowhere", "pj-phase"]);
    let (r, next) = why(&v, "pj-conf");
    assert!(r == "installing it would remove pj-other" && next.unwrap().contains("sudo apt full-upgrade"), "{r}");
    let (r, next) = why(&v, "pj-hold");
    assert!(r == "you put it on hold" && next.unwrap().ends_with("sudo apt-mark unhold pj-hold"), "{r}");
    assert_eq!(why(&v, "pj-miss"), ("it needs pj-lib 2 or newer, and only 1 can be installed now", None));
    assert_eq!(why(&v, "pj-nowhere"), ("it needs libnowhere7 7.1 or newer, which no repository has yet", None));
    assert!(why(&v, "pj-phase").0.contains("step by step"));
}

/// An apt that cannot simulate (a half-installed package, say) hides nothing: every row stays an update.
#[test]
fn apt_without_an_answer_hides_no_update() {
    let l = ubuntu("apt-mute");
    for broken in ["echo 'E: Unmet dependencies. Try apt --fix-broken install'; exit 100", "exit 0"] {
        l.stub("apt-get", broken);
        let v = l.run(&["check"]);
        assert_eq!((ids(&v["updates"]).len(), ids(&v["held"]).len()), (7, 0), "{v}");
    }
}

/// One update that would remove a package stood in the way of all the others: "everything" was one refused plan.
#[test]
fn on_apt_update_all_names_what_can_be_installed() {
    let l = ubuntu("apt-all");
    l.stub(
        "pkcon",
        r#"echo "$*" >> $L/calls
case "$*" in
"-p get-updates") printf 'Results:\nNormal       pj-conf-2.all (local)\nNormal       pj-new-2.all (local)\nNormal       pj-ok-2.all (local)\n' ;;
"-p update") echo 'The following packages have to be removed:'; exit 1 ;;
"-p update "*) touch $L/done; echo 'Updated pj-ok' ;;
esac"#,
    );
    let v = l.run(&["update"]);
    assert_eq!(v["updated"], serde_json::json!(["pj-new", "pj-ok"]), "{v}");
    assert_eq!(v["failed"], serde_json::json!([]), "{v}");
    let calls = std::fs::read_to_string(l.0.join("calls")).unwrap();
    assert!(calls.contains("-p update pj-new;2;all;local pj-ok;2;all;local\n"), "{calls}");
    // Asked for by name, a held one says so.
    let v = l.run(&["update", "pj-hold"]);
    assert!(v["failed"][0]["error"].as_str().unwrap().contains("can't be installed yet"), "{v}");
}

/// `foo` and `foo-2` both wait, and a version with a "-" of its own; a package for two architectures, one of them on
/// hold (review 24.12.2026).
#[test]
fn apt_names_each_package_exactly() {
    let l = Lab::new("apt-names");
    l.stub("dpkg", "[ \"$1\" = --print-architecture ] && echo amd64");
    l.stub("dpkg-query", "exit 0");
    l.stub("apt-cache", "exit 0");
    l.stub("apt-mark", "echo libfoo:i386");
    l.stub(
        "apt",
        r#"[ -e $L/done ] && exit 0
echo 'foo/x 1.0-rc1-1ubuntu1 amd64 [upgradable from: 0.9]
foo-2/x 1.0 amd64 [upgradable from: 0.9]
libfoo/x 2:3 amd64 [upgradable from: 2:2]
libfoo/x 2:3 i386 [upgradable from: 2:2]'"#,
    );
    l.stub(
        "apt-get",
        r#"[ "$*" = "-s upgrade --with-new-pkgs" ] && printf 'Inst foo [0.9] (1.0-rc1-1ubuntu1 x [amd64])\nInst foo-2 [0.9] (1.0 x [amd64])\nInst libfoo [2:2] (2:3 x [amd64])\n3 upgraded, 0 newly installed, 0 to remove and 1 not upgraded.\n'"#,
    );
    l.stub(
        "pkcon",
        r#"echo "$*" >> $L/calls
case "$*" in
"-p get-updates") printf 'Results:\nNormal foo-1.0-rc1-1ubuntu1.amd64 (x)\nNormal foo-2-1.0.amd64 (x)\nNormal libfoo-2:3.amd64 (x)\nNormal libfoo-2:3.i386 (x)\n' ;;
"-p update "*) touch $L/done ;;
esac"#,
    );
    let v = l.run(&["check"]);
    assert_eq!((ids(&v["updates"]), ids(&v["held"])), (vec!["foo", "foo-2", "libfoo"], vec!["libfoo:i386"]), "{v}");
    assert_eq!(why(&v, "libfoo:i386").0, "you put it on hold");
    l.run(&["update"]);
    let calls = std::fs::read_to_string(l.0.join("calls")).unwrap();
    assert!(calls.contains("-p update foo;1.0-rc1-1ubuntu1;amd64;x foo-2;1.0;amd64;x libfoo;2:3;amd64;x\n"), "{calls}");
}

const ZYPPER: &str = r#"shift 2
table() { echo 'S  | Repository | Name | Current Version | Available Version | Arch'; echo '---+---+---+---+---+---'; }
row() { echo "$1 | pj         | $2 | 1-1             | 2-1               | noarch"; }
info() { printf 'Information for package %s:\n---\nRepository     : pj\nName           : %s\nVersion        : 2-1\nVendor         : %s\nDescription    : \n    Reads: a file\n' "$1" "$1" "${4:-openSUSE}"; printf 'Requires       : %b\nConflicts      : %b\n' "$2" "$3"; }
case "$*" in
"list-updates") table; row 'v ' pj-ok ;;
"list-updates --all") table; row 'v ' pj-conf; row vl pj-hold; row 'v ' pj-miss; row 'v ' pj-lib7; row 'v ' pj-maker; row 'v ' pj-ok
  if [ -e $L/many ]; then for i in $(seq 30); do row 'v ' "many-$i"; done; fi ;;
info*) shift 4; for n in "$@"; do case $n in
  pj-conf) info $n '---' pj-other ;;
  pj-miss) info $n '[3]\n    libc.so.6(GLIBC_2.38)(64bit)\n    /bin/sh\n    pj-lib >= 2' '---' ;;
  pj-lib7) info $n 'libnowhere.so.7()(64bit)' '---' ;;
  pj-maker) info $n 'pj-lib >= 2' '---' 'http://packman.links2linux.de' ;;
  *) info $n 'pj-lib >= 2' '---' ;;
  esac; done ;;
"search --match-exact --provides -- pj-lib >= 2"|"search --match-exact --provides -- libnowhere.so.7()(64bit)") echo 'No matching items found.'; exit 104 ;;
"search --installed-only --match-exact --provides -- pj-other") echo 'i+ | pj-other | t | package' ;;
search*) echo "asked needlessly: $*" >> $L/calls ;;
esac"#;

#[test]
fn zypper_says_why_an_update_waits() {
    let l = Lab::new("zypper");
    l.stub("zypper", ZYPPER);
    l.stub("rpm", "case \"$*\" in *VENDOR*) shift 4; for n in \"$@\"; do printf '%s\\topenSUSE\\n' $n; done ;; *--requires*) echo 'libc.so.6(GLIBC_2.38)(64bit)' ;; *) echo 1-1 ;; esac");
    l.stub("pkcon", "printf 'Results:\\nNormal       pj-ok-2-1.noarch (pj)\\n'");
    let v = l.run(&["check"]);
    assert_eq!(ids(&v["updates"]), ["pj-ok"]);
    assert_eq!(ids(&v["held"]), ["pj-conf", "pj-hold", "pj-lib7", "pj-miss"], "another maker's version is no update");
    let (r, next) = why(&v, "pj-conf");
    assert!(r == "it conflicts with pj-other, which is installed" && next.is_some(), "{r}");
    let (r, next) = why(&v, "pj-hold");
    assert!(r == "you locked it" && next.unwrap().ends_with("sudo zypper removelock pj-hold"), "{r}");
    assert_eq!(why(&v, "pj-miss"), ("it needs pj-lib 2 or newer, which no repository has yet", None));
    assert_eq!(why(&v, "pj-lib7"), ("it needs libnowhere.so.7, which no repository has yet", None));
    assert!(!l.0.join("calls").exists(), "what the installed version needs is not asked about");
    // Many of them: only the first are looked into, and none is left out.
    std::fs::write(l.0.join("many"), "").unwrap();
    let v = l.run(&["check"]);
    assert_eq!(ids(&v["held"]).len(), 34, "{v}");
    assert_eq!(why(&v, "many-1").0, "it needs pj-lib 2 or newer, which no repository has yet");
    assert_eq!(why(&v, "many-9").0, "its dependencies cannot be installed yet");
    assert_eq!((v["held"][0]["installed"].as_str(), v["held"][0]["available"].as_str()), (Some("1-1"), Some("2-1")));
}
