//! Old downloads and screenshots (plugins/files): what is listed, what is left alone, and that "all" moves only what
//! was listed. A throwaway home, a stand-in gio that moves files to a folder there, and a pretended time 40 days on.

use std::path::Path;
use std::process::{Command, Output};

fn sh(home: &Path, script: &str) {
    let o = Command::new("bash").args(["-euc", script]).env("HOME", home).output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
}

fn files(home: &Path, args: &[&str]) -> serde_json::Value {
    let o =
        run(home, "python3", &[&[concat!(env!("CARGO_MANIFEST_DIR"), "/plugins/files/files.py")], args].concat(), &[]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    serde_json::from_slice(&o.stdout).unwrap()
}

fn run(home: &Path, prog: &str, args: &[&str], env: &[(&str, &str)]) -> Output {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() + 40 * 86400;
    Command::new(prog)
        .args(args)
        .env("HOME", home)
        .env("PATH", format!("{}:{}", home.join(".fake").display(), std::env::var("PATH").unwrap()))
        .env("PENJING_FILES_NOW", now.to_string())
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .env_remove("PENJING_FILES_ROOT")
        .env_remove("XDG_STATE_HOME")
        .env_remove("XDG_CONFIG_HOME")
        .envs(env.iter().copied())
        .output()
        .unwrap()
}

#[test]
fn old_downloads_and_screenshots_are_listed_and_only_the_listed_ones_move() {
    let home = std::env::temp_dir().join(format!("penjing-old-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(&home).unwrap();
    let home = std::fs::canonicalize(&home).unwrap();
    sh(
        &home,
        r#"
        mkdir -p ~/.fake ~/trash ~/.local/share/applications ~/.local/bin ~/Downloads ~/Pictures/Screenshots ~/Documents
        printf '#!/bin/sh\n[ "$1" = DOWNLOAD ] && echo "$HOME/Downloads" || echo "$HOME/Pictures"\n' > ~/.fake/xdg-user-dir
        printf '#!/bin/sh\nshift 2\nfor f; do mv -- "$f" "$HOME/trash/" || exit 1; done\n' > ~/.fake/gio
        chmod +x ~/.fake/*
        cd ~/Downloads
        echo a > old.pdf; echo a > 'تست 1.csv'; echo a > .hidden; ln -s ~/Documents link
        mkdir unpacked project used fresh; echo a > unpacked/x; mkdir project/.git; echo a > used/run; echo a > fresh/x
        echo a > wall.png; echo a > tool.AppImage; echo a > new.pdf
        # Still in use: a menu entry, a command, the wallpaper (a link's address).
        printf '[Desktop Entry]\nExec="%s/Downloads/used/run"\n' "$HOME" > ~/.local/share/applications/u.desktop
        ln -s ~/Downloads/tool.AppImage ~/.local/bin/tool
        mkdir -p ~/.config/dconf; printf 'x\0file://%s/Downloads/wall.png\0' "$HOME" > ~/.config/dconf/user
        # Newer than the pretended limit: the file, and one file deep in a folder.
        touch -d '+35 days' new.pdf fresh/x
        cd ~/Pictures; echo a > Screenshots/s1.png; echo a > Screenshots/s2.png; echo a > Screenshots/notes.txt
        echo a > 'Screenshot_1.png'; echo a > family.jpg; echo a > ~/Documents/thesis.pdf
    "#,
    );
    let names = |g: &serde_json::Value| {
        let mut n: Vec<String> = g["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| Path::new(i["path"].as_str().unwrap()).file_name().unwrap().to_str().unwrap().to_string())
            .collect();
        n.sort();
        n
    };
    let v = files(&home, &["scan"]);
    let old = v["old"].as_array().unwrap();
    assert_eq!(old.iter().map(|g| g["id"].as_str().unwrap()).collect::<Vec<_>>(), ["downloads", "screenshots"], "{v}");
    assert_eq!(names(&old[0]), ["old.pdf", "unpacked", "تست 1.csv"], "{v}");
    assert_eq!(names(&old[1]), ["Screenshot_1.png", "s1.png", "s2.png"], "{v}");
    assert_eq!(
        (old[1]["count"].as_u64(), old[0]["items"].as_array().unwrap().iter().filter(|i| i["folder"] == true).count()),
        (Some(3), 1)
    );

    // One by one: the listed folder goes; a project, one in use, a fresh one and a folder elsewhere are refused.
    let p = |n: &str| home.join(n).to_str().unwrap().to_string();
    let r = files(
        &home,
        &[
            "trash",
            &p("Downloads/unpacked"),
            &p("Downloads/project"),
            &p("Downloads/used"),
            &p("Downloads/fresh"),
            &p("Documents"),
        ],
    );
    assert_eq!((r["trashed"].as_array().unwrap().len(), r["failed"].as_array().unwrap().len()), (1, 4), "{r}");
    assert!(home.join("trash/unpacked/x").exists() && home.join("Downloads/project/.git").exists());

    // An agent may not, with the group either.
    let bin = env!("CARGO_BIN_EXE_penjing");
    let until = old[1]["until"].as_u64().unwrap().to_string();
    let o =
        run(&home, bin, &["trash", "--old", "screenshots", "--until", &until, "-y"], &[("PENJING_CALLER", "agent")]);
    assert!(
        !o.status.success() && home.join("Pictures/Screenshots/s1.png").exists(),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    // A screenshot that came after the list stays, though it is old enough by itself now.
    sh(&home, "echo a > ~/Pictures/Screenshots/s3.png; touch -d '+2 days' ~/Pictures/Screenshots/s3.png");
    let o = run(&home, bin, &["trash", "--old", "screenshots", "--until", &until, "-y"], &[]);
    assert!(o.status.success() && String::from_utf8_lossy(&o.stdout).contains("3 files moved to the Trash"), "{o:?}");
    for (f, there) in [
        ("Pictures/Screenshots/s3.png", true),
        ("Pictures/Screenshots/notes.txt", true),
        ("Pictures/family.jpg", true),
        ("Pictures/Screenshots/s1.png", false),
        ("trash/Screenshot_1.png", true),
    ] {
        assert_eq!(home.join(f).exists(), there, "{f}");
    }
    for bad in [
        vec!["trash", "--old", "documents", "-y"],
        vec!["trash", "--old", "screenshots", "--until", "x", "-y"],
        vec!["trash", "--old", "screenshots", "-y", "/etc/passwd"],
    ] {
        assert!(!run(&home, bin, &bad, &[]).status.success(), "{bad:?}");
    }
    let _ = std::fs::remove_dir_all(&home);
}
