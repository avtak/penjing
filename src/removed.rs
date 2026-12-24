//! Whether an app is really gone after its removal, from the records of the system, never from what an installer said.

use crate::installed::Manager;
use std::process::{Command, Stdio};

pub fn package_installed(m: Manager, pkg: &str) -> bool {
    let ok = |prog: &str, args: &[&str]| {
        Command::new(prog)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    };
    match m {
        Manager::Rpm => ok("rpm", &["-q", "--", pkg]),
        Manager::Apt => Command::new("dpkg-query")
            .args(["-W", "-f", "${Status}", "--", pkg])
            .output()
            .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains("install ok installed")),
        Manager::Pacman => ok("pacman", &["-Q", "--", pkg]),
    }
}

/// Ok when the tool's own list of what is installed was read and the app is not in it. A tool that cannot answer
/// (snapd is down) is no proof: the app's files would go to the Trash while it is still there (review 24.12.2026).
pub fn not_listed(package: &str, tool: &str, args: &[&str]) -> Result<(), String> {
    let o = Command::new(tool).args(args).env("LC_ALL", "C.UTF-8").stdin(Stdio::null()).output();
    let said = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    let list = match &o {
        Ok(o) if o.status.success() => said(&o.stdout),
        Ok(o) => {
            return Err(format!(
                "{tool} cannot say whether {} is gone, so its files stay where they are: {}",
                package,
                said(&o.stderr).trim()
            ));
        }
        Err(e) => return Err(format!("{tool}: {e}")),
    };
    if list.lines().any(|l| l.split_whitespace().next() == Some(package)) {
        return Err(format!("{package} is still installed; see the log above."));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only a list that was read says an app is gone.
    #[test]
    fn a_tool_that_cannot_answer_is_no_proof_of_removal() {
        use std::os::unix::fs::PermissionsExt;
        let f = std::env::temp_dir().join(format!("penjing-listed-{}", std::process::id()));
        let says = |body: &str| {
            std::fs::write(&f, format!("#!/bin/sh\n{body}\n")).unwrap();
            std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
            not_listed("maps", f.to_str().unwrap(), &["list"])
        };
        assert!(says("echo 'Name  Version'; echo 'maps-extra  1'").is_ok());
        assert!(says("echo 'No snaps are installed yet.' >&2").is_ok());
        assert!(says("echo 'Name  Version'; echo 'maps  1'").unwrap_err().contains("still installed"));
        let e = says("echo 'error: cannot communicate with server' >&2; exit 1").unwrap_err();
        assert!(e.contains("stay where they are") && e.contains("cannot communicate"), "{e}");
        let _ = std::fs::remove_file(&f);
    }
}
