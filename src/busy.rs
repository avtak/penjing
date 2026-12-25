//! One change at a time: two updates at once would share the staging folder, and two package jobs would wait on each
//! other's lock.

/// Whether this command changes what is installed, by its first argument where it can also only look.
fn changes(cmd: &str, first: &str, dry_run: bool) -> bool {
    match cmd {
        "update" | "clean" | "uninstall" => !dry_run,
        "suggestions" => first == "accept",
        "get" | "go-back" | "setup-source" => !first.is_empty(),
        "setup" => first == "restore" && !dry_run,
        "packages" => matches!(first, "install" | "go-back"),
        "repo" => matches!(first, "add" | "remove" | "off" | "on"),
        _ => false,
    }
}

/// The lock for a command that changes something, until it is dropped (or this process ends); None for the others.
pub fn hold(cmd: &str, first: &str, dry_run: bool) -> Result<Option<std::fs::File>, String> {
    if changes(cmd, first, dry_run) { one_at_a_time() } else { Ok(None) }
}

/// Holds `penjing/busy.lock` in the state folder while a change runs. None when the lock cannot be made at all (a
/// read-only home): the change then runs as it did before the lock existed.
fn one_at_a_time() -> Result<Option<std::fs::File>, String> {
    let Some(dir) = crate::paths::state_home().map(|s| s.join("penjing")) else { return Ok(None) };
    if std::fs::create_dir_all(&dir).is_err() {
        return Ok(None);
    }
    let Ok(f) = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(dir.join("busy.lock")) else {
        return Ok(None);
    };
    match f.try_lock() {
        Ok(()) => Ok(Some(f)),
        Err(std::fs::TryLockError::WouldBlock) => {
            Err("Penjing is already updating, cleaning or removing an app (in its window, the top bar or another terminal). Try again when it has finished.".into())
        }
        Err(_) => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_change_waits_its_turn() {
        for (cmd, first) in [
            ("update", ""),
            ("setup", "restore"),
            ("repo", "add"),
            ("repo", "remove"),
            ("repo", "off"),
            ("packages", "install"),
            ("packages", "go-back"),
            ("get", "gimp"),
        ] {
            assert!(changes(cmd, first, false), "{cmd} {first}");
        }
        for (cmd, first) in
            [("check", ""), ("setup", "save"), ("repo", "list"), ("packages", "older"), ("get", ""), ("go-back", "")]
        {
            assert!(!changes(cmd, first, false), "{cmd} {first}");
        }
        assert!(!changes("update", "", true) && !changes("setup", "restore", true), "a look");
    }
}
