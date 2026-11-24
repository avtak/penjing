//! The root helper's jobs and polkit actions (helper/), and the system-clean plugin that calls them. Nothing here
//! runs as root or changes the system: the helper is only asked to print a rule or to refuse an item.

use std::path::Path;
use std::process::Command;

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

fn helper(args: &[&str]) -> (bool, String) {
    let o = Command::new("bash").arg(root().join("helper/penjing-root")).args(args).output().unwrap();
    (o.status.success(), format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
}

/// The <action> element with this id, as text.
fn action(policy: &str, id: &str) -> Option<String> {
    let start = policy.find(&format!("<action id=\"{id}\">"))?;
    let end = start + policy[start..].find("</action>")?;
    Some(policy[start..end].to_string())
}

#[test]
fn what_cannot_be_undone_always_asks_for_the_password() {
    // Unused packages, old kernels, logs and crash dumps have their own action, which always asks and which the
    // "no password" rule never lists; the clean job, which that rule may cover, refuses them.
    let policy = std::fs::read_to_string(root().join("helper/org.penjing.policy")).unwrap();
    let a = action(&policy, "org.penjing.remove-old").expect("no org.penjing.remove-old action");
    assert!(a.contains(r#"key="org.freedesktop.policykit.exec.argv1">remove-old<"#), "{a}");
    for d in ["allow_any", "allow_inactive", "allow_active"] {
        assert!(a.contains(&format!("<{d}>auth_admin</{d}>")), "{d}: {a}");
    }
    let clean = action(&policy, "org.penjing.clean").unwrap();
    for word in ["kernel", "log", "crash", "unused"] {
        assert!(!clean.to_lowercase().contains(word), "the clean action still speaks of {word}: {clean}");
    }
    let (ok, rule) = helper(&["set-policy", "--print", "battery-limit=yes", "clean=yes"]);
    assert!(ok, "{rule}");
    assert!(rule.contains(r#"var free = ["org.penjing.battery-limit","org.penjing.clean"];"#), "{rule}");
    let (ok, out) = helper(&["set-policy", "--print", "remove-old=yes"]);
    assert!(!ok && out.contains("unknown job"), "{out}");
    // Refused before anything runs: the names are checked first, and these are not the clean job's.
    for item in ["autoremove", "old-kernels", "journal", "coredumps"] {
        let (ok, out) = helper(&["clean", item]);
        assert!(!ok && out.contains("remove-old"), "{item}: {out}");
    }
    let (ok, out) = helper(&["remove-old", "pkg-cache"]);
    assert!(!ok && out.contains("unknown remove-old item"), "{out}");
}
