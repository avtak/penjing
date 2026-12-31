//! The bash plugins build JSON with their own `s()` helper. A tab, newline or other control character in
//! a name must still make valid JSON, or the whole section goes blank (safety review, 16.11.2026).

use std::path::Path;
use std::process::Command;

/// Each plugin's `s()` definition, from `s() {` to the closing `}` line.
fn helpers() -> Vec<(String, String)> {
    let mut out = vec![];
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins");
    for d in std::fs::read_dir(root).unwrap().flatten() {
        let Ok(files) = std::fs::read_dir(d.path()) else { continue }; // plugins/common_dev.py is a file
        for f in files.flatten() {
            let p = f.path();
            if p.extension().is_none_or(|x| x != "sh") {
                continue;
            }
            let text = std::fs::read_to_string(&p).unwrap();
            let mut lines = text.lines().skip_while(|l| !l.starts_with("s() "));
            let Some(first) = lines.next() else { continue };
            let mut def = vec![first];
            if !first.trim_end().ends_with('}') {
                def.extend(lines.by_ref().take_while(|l| *l != "}"));
                def.push("}");
            }
            out.push((p.display().to_string(), def.join("\n")));
        }
    }
    out
}

#[test]
fn every_plugin_escapes_control_characters() {
    let all = helpers();
    assert!(all.len() >= 10, "found only {} plugins with s()", all.len());
    let input = "tab\there \"quoted\" back\\slash\nnew line \u{1} \u{1f} \u{7f} é … ü";
    for (file, def) in &all {
        assert!(def.contains("cntrl"), "{file}: s() does not escape control characters");
        for locale in ["C", "C.UTF-8"] {
            let o = Command::new("bash")
                .args(["-c", &format!("set -euo pipefail\n{def}\ns \"$1\""), "_", input])
                .env("LC_ALL", locale)
                .output()
                .unwrap();
            assert!(o.status.success(), "{file}: s() failed in {locale}");
            let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap_or_else(|e| {
                panic!("{file} ({locale}): invalid JSON {:?}: {e}", String::from_utf8_lossy(&o.stdout))
            });
            assert_eq!(v.as_str(), Some(input), "{file} ({locale})");
        }
    }
}

/// The engine asks a plugin for what can go only when it names both. Homebrew's named one, and nothing of it was ever
/// offered, though the plugin itself answered (the test machines, 31.12.2026).
#[test]
fn a_plugin_that_cleans_also_says_what_first() {
    for d in std::fs::read_dir(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins")).unwrap().flatten() {
        let Ok(text) = std::fs::read_to_string(d.path().join("plugin.toml")) else { continue };
        let Some(line) = text.lines().find(|l| l.starts_with("subcommands")) else { continue };
        assert_eq!(line.contains("\"clean\""), line.contains("\"clean --dry-run\""), "{}: {line}", d.path().display());
    }
}
