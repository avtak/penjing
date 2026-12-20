//! A vendor feed that cannot be read is reported as "couldn't check", never as up to date (Claude Desktop's apt
//! repository dropped InRelease in 12.2026, and Penjing said "Up to date" for two weeks). The feed is a closed local
//! port: no network is used.

use std::process::Command;

#[test]
fn an_unreadable_feed_is_an_error_not_up_to_date() {
    let dir = std::env::temp_dir().join(format!("penjing-feed-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("apps")).unwrap();
    // Installed here (only an installed app is checked): version 1.0.0.
    std::fs::create_dir_all(dir.join("home/.local/share/deadfeed")).unwrap();
    std::fs::write(dir.join("home/.local/share/deadfeed/VERSION"), "1.0.0\n").unwrap();
    std::fs::write(
        dir.join("apps/deadfeed.toml"),
        "id = \"deadfeed\"\nname = \"Dead Feed\"\n\n[source]\nformat = \"apt\"\nfeed = \"https://127.0.0.1:9/apt\"\npackage = \"deadfeed\"\n\
         key_url = \"https://127.0.0.1:9/key.asc\"\nkey_fingerprint = \"31DDDE24DDFAB679F42D7BD2BAA929FF1A7ECACE\"\n\n\
         [install]\nkind = \"deb-unpack\"\nfrom = \"usr/lib/deadfeed\"\npath = \"~/.local/share/deadfeed\"\nexec = \"deadfeed\"\n\
         version_file = \"~/.local/share/deadfeed/VERSION\"\n",
    )
    .unwrap();
    let run = |json: bool| {
        let mut c = Command::new(env!("CARGO_BIN_EXE_penjing"));
        c.args(["check", "-p", "github-release"])
            .env("HOME", dir.join("home"))
            .env("PENJING_APPS_PATH", dir.join("apps"));
        c.env_remove("XDG_STATE_HOME").env_remove("XDG_CONFIG_HOME").env_remove("XDG_DATA_HOME");
        if json {
            c.arg("--json");
        }
        String::from_utf8_lossy(&c.output().unwrap().stdout).to_string()
    };
    let v: serde_json::Value = serde_json::from_str(&run(true)).unwrap();
    let r = &v["plugins"][0]["result"];
    let errs = r["errors"].as_array().unwrap_or_else(|| panic!("no errors: {v}"));
    let e = errs.iter().find(|e| e["id"] == "deadfeed").unwrap_or_else(|| panic!("{v}"));
    assert_eq!(e["name"], "Dead Feed");
    assert!(e["error"].as_str().unwrap().contains("could not download https://127.0.0.1:9/key.asc"), "{e}");
    let text = run(false);
    assert!(text.contains("couldn't check") && !text.contains("Up to date."), "{text}");
    let _ = std::fs::remove_dir_all(&dir);
}
