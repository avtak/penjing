//! The removal plugin when pkcon stays waiting after PackageKit has finished (Ubuntu VM, 23.11.2026): once the package
//! is gone by the system's own records and pkcon is quiet, pkcon is stopped and the removal counts as done. A fake
//! pkcon on PATH; nothing is removed for real.

use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

/// pkcon asks which package a name means, and asks again after a "0": only the end of input ends it.
#[test]
fn a_pkcon_that_asks_which_package_is_not_waited_for() {
    use std::os::unix::fs::PermissionsExt;
    let t = std::env::temp_dir().join(format!("penjing-pkcon-choose-{}", std::process::id()));
    let bin = t.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let stub = |name: &str, body: &str| {
        std::fs::write(bin.join(name), format!("#!/bin/bash\n{body}\n")).unwrap();
        std::fs::set_permissions(bin.join(name), std::fs::Permissions::from_mode(0o755)).unwrap();
    };
    stub(
        "pkcon",
        "[ \"$2\" = resolve ] && { echo 'Installed   zzpenjingfake-1.0.x86_64'; exit 0; }\n\
         printf 'Please choose the correct package: '\n\
         while read -r a; do printf 'Please enter a number from 1 to 2: '; done; exit 5",
    );
    stub("rpm", "case \"$1\" in -qa) echo zzpenjingfake;; *) exit 0;; esac");
    let start = Instant::now();
    let out = Command::new("python3")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins/system/pkcon_remove.py"))
        .args(["--allow", "zzpenjingfake", "--", "zzpenjingfake"])
        .env("PATH", format!("{}:{}", bin.display(), std::env::var("PATH").unwrap_or_default()))
        .env("PENJING_PKCON_HANG", "10")
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(!out.status.success() && text.contains("more than one package"), "{text}");
    assert!(start.elapsed() < Duration::from_secs(9) && !text.contains("no sign of life"), "{text}");
    let _ = std::fs::remove_dir_all(&t);
}

#[test]
fn a_pkcon_that_never_finishes_is_stopped_once_the_package_is_gone() {
    let t = std::env::temp_dir().join(format!("penjing-pkcon-hang-{}", std::process::id()));
    let bin = t.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let fake = bin.join("pkcon");
    std::fs::write(
        &fake,
        "#!/bin/bash\n\
         if [ \"$2\" = resolve ]; then echo 'Installed   zzpenjingfake-1.0.x86_64'; exit 0; fi\n\
         echo 'The following packages have to be removed:'\n\
         printf ' zzpenjingfake-1.0-1.x86_64\\tA fake\\n'\n\
         printf 'Proceed with changes? [N/y] '\n\
         read a\n\
         exec sleep 600\n",
    )
    .unwrap();
    std::process::Command::new("chmod").args(["+x", &fake.to_string_lossy()]).status().unwrap();
    // The system's records (a stand-in rpm): installed while the plan is read, gone once asked afterwards.
    let rpm = bin.join("rpm");
    std::fs::write(&rpm, "#!/bin/sh\ncase \"$1\" in -qa) echo zzpenjingfake;; *) exit 1;; esac\n").unwrap();
    std::process::Command::new("chmod").args(["+x", &rpm.to_string_lossy()]).status().unwrap();
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins/system/pkcon_remove.py");
    let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap_or_default());
    let start = Instant::now();
    let out = Command::new("python3")
        .args([script.to_str().unwrap(), "--allow", "zzpenjingfake", "--", "zzpenjingfake"])
        .env("PATH", path)
        .env("PENJING_PKCON_QUIET", "2")
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{text}");
    assert!(text.contains("stopped pkcon"), "{text}");
    assert!(start.elapsed() < Duration::from_secs(60), "took {:?}", start.elapsed());
    let _ = std::fs::remove_dir_all(&t);
}
