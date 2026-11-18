//! Small text helpers, as the GTK window and the C prototype format things.

use crate::cui::os::{LocalTime, local_time};

/// Like the GTK window: 1000 and up moves to the next unit (of 1024), one decimal.
pub fn human(b: f64) -> String {
    const U: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    if !b.is_finite() || b < 0.0 {
        return "?".into();
    }
    let (mut v, mut i) = (b, 0);
    while v >= 1000.0 && i < 4 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 { format!("{b:.0} B") } else { format!("{v:.1} {}", U[i]) }
}

/// `/home/user/x` -> `~/x` (only under `root` itself, not `/home/username2`).
pub fn tilde(path: &str, root: &str) -> String {
    let root = root.trim_end_matches('/');
    if root.len() > 1
        && let Some(rest) = path.strip_prefix(root)
        && (rest.is_empty() || rest.starts_with('/'))
    {
        return format!("~{rest}");
    }
    path.to_string()
}

pub fn base_name(p: &str) -> &str {
    p.rsplit_once('/').map_or(p, |(_, b)| b)
}

pub fn dir_name(p: &str) -> &str {
    match p.rsplit_once('/') {
        Some(("", _)) => "/",
        Some((d, _)) => d,
        None => "",
    }
}

pub fn home_dir() -> String {
    std::env::var("HOME").ok().filter(|h| !h.is_empty()).unwrap_or_else(|| "/".into())
}

pub fn config_dir() -> String {
    std::env::var("XDG_CONFIG_HOME").ok().filter(|c| !c.is_empty()).unwrap_or_else(|| format!("{}/.config", home_dir()))
}

pub fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

fn lt(unix: f64) -> Option<LocalTime> {
    if unix.is_finite() { local_time(unix as i64) } else { None }
}

/// 14.11.2026
pub fn date(unix: f64) -> String {
    lt(unix).map_or_else(|| "?".into(), |t| format!("{:02}.{:02}.{}", t.day, t.month, t.year))
}

/// 18:42
pub fn clock(unix: f64) -> String {
    lt(unix).map_or_else(|| "?".into(), |t| format!("{:02}:{:02}", t.hour, t.minute))
}

/// Same calendar day as now.
pub fn is_today(unix: f64) -> bool {
    match (lt(unix), lt(now() as f64)) {
        (Some(a), Some(b)) => a.year == b.year && a.yday == b.yday,
        _ => false,
    }
}

/// An argument for the engine that came from its own JSON (an id, a path, a name): it must not look like an
/// option, or the engine would read it as one and do something other than what the row shows.
pub fn safe_arg(s: &str) -> bool {
    !s.is_empty() && !s.starts_with('-') && !s.contains('\0')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn human_units() {
        assert_eq!(human(999.0), "999 B");
        assert_eq!(human(1000.0), "1.0 KB");
        assert_eq!(human(1.21 * 1024.0 * 1024.0 * 1024.0), "1.2 GB");
        assert_eq!(human(f64::NAN), "?");
    }

    #[test]
    fn tilde_only_under_root() {
        assert_eq!(tilde("/home/user/x", "/home/user"), "~/x");
        assert_eq!(tilde("/home/user", "/home/user/"), "~");
        assert_eq!(tilde("/home/user2/x", "/home/user"), "/home/user2/x");
        assert_eq!(tilde("/x", "/"), "/x");
    }

    #[test]
    fn names() {
        assert_eq!(base_name("/a/b.txt"), "b.txt");
        assert_eq!(dir_name("/a/b.txt"), "/a");
        assert_eq!(dir_name("/b.txt"), "/");
        assert_eq!(dir_name("b.txt"), "");
    }

    #[test]
    fn args_that_look_like_options_are_refused() {
        assert!(safe_arg("app:firefox.desktop"));
        assert!(safe_arg("/home/u/-x"));
        assert!(!safe_arg("-y"));
        assert!(!safe_arg("--plugin"));
        assert!(!safe_arg(""));
    }
}
