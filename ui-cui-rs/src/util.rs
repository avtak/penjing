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

/// How long ago, in the words a person uses: "today", "yesterday", "5 days ago", "3 weeks ago", "4 months ago",
/// "2 years ago". A time in the future (a clock set wrong) is "today".
pub fn ago(unix: f64) -> String {
    if !unix.is_finite() || unix <= 0.0 {
        return "?".into();
    }
    if is_today(unix) {
        return "today".into();
    }
    if is_today(unix + 86400.0) {
        return "yesterday".into();
    }
    let days = ((now() as f64 - unix) / 86400.0).max(0.0).ceil() as i64;
    match days {
        ..=1 => "yesterday".into(),
        2..=13 => format!("{days} days ago"),
        14..=60 => format!("{} weeks ago", days / 7),
        61..=729 => format!("{} months ago", days / 30),
        _ => format!("{} years ago", days / 365),
    }
}

/// `ago` to the minute, for something of today: "just now", "12 minutes ago", "3 hours ago", then as `ago`.
pub fn since(unix: f64) -> String {
    since_at(unix, now() as f64)
}

fn since_at(unix: f64, now: f64) -> String {
    let s = now - unix;
    let some = |n: f64, what: &str| format!("{n} {what}{} ago", if n == 1.0 { "" } else { "s" });
    match s {
        _ if (0.0..90.0).contains(&s) => "just now".into(),
        _ if (90.0..3600.0).contains(&s) => some((s / 60.0).floor(), "minute"),
        _ if (3600.0..20.0 * 3600.0).contains(&s) => some((s / 3600.0).floor(), "hour"),
        _ => ago(unix),
    }
}

/// At most `max` characters, the middle given up for "…" (a path keeps its start and its file name).
pub fn clip_middle(s: &str, max: usize) -> String {
    let n = s.chars().count();
    if n <= max || max < 5 {
        return s.to_string();
    }
    let tail = (max - 1) / 2;
    let head = max - 1 - tail;
    let start: String = s.chars().take(head).collect();
    let end: String = s.chars().skip(n - tail).collect();
    format!("{start}…{end}")
}

/// Every word longer than `max` characters shortened in its middle: a path or file name has no space to wrap at,
/// and one word wider than the window pushes the whole page past its edge.
pub fn clip_words(s: &str, max: usize) -> String {
    s.split(' ').map(|w| clip_middle(w, max)).collect::<Vec<_>>().join(" ")
}

/// The search text matches: every word of it is somewhere in one of `fields`, ignoring case.
pub fn found(q: &str, fields: &[&str]) -> bool {
    let hay: Vec<String> = fields.iter().map(|f| f.to_lowercase()).collect();
    q.to_lowercase().split_whitespace().all(|w| hay.iter().any(|h| h.contains(w)))
}

/// An argument for the engine that came from its own JSON (an id, a path, a name): it must not look like an
/// option, or the engine would read it as one and do something other than what the row shows.
pub fn safe_arg(s: &str) -> bool {
    !s.is_empty() && !s.starts_with('-') && !s.contains('\0')
}

/// Text as it is drawn, without the characters that change its direction or hide in it: a file named
/// "gpj.<U+202E>exe" must not read as "exe.jpg". The joiners stay (U+200C, U+200D): Persian words and some emoji
/// need them.
pub fn honest(s: &str) -> std::borrow::Cow<'_, str> {
    let lies = |c: char| matches!(c as u32, 0x061C | 0x180E | 0x200B | 0x200E | 0x200F | 0x202A..=0x202E | 0x2060..=0x2064 | 0x2066..=0x206F | 0xFEFF | 0xFFF9..=0xFFFB | 0xE0001 | 0xE0020..=0xE007F);
    if s.is_ascii() || !s.contains(lies) {
        s.into()
    } else {
        s.chars().filter(|c| !lies(*c)).collect::<String>().into()
    }
}

/// A name inside a control's label. CUI ends the visible part of a label at "##" (what follows is only its id), so a
/// folder called "a##b" would have shown as "a": a thin space goes between the two.
pub fn label(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if c == '#' && out.ends_with('#') {
            out.push('\u{200a}');
        }
        out.push(c);
    }
    out
}

/// Text from outside (an agent's link, a page's names) as it is drawn: no control characters, and none of the
/// invisible or direction-changing ones (Unicode's Cf) that make text read as something else.
pub fn visible(s: &str) -> String {
    s.chars()
        .filter(|c| {
            !matches!(*c as u32,
                0xAD | 0x600..=0x605 | 0x61C | 0x6DD | 0x70F | 0x890..=0x891 | 0x8E2 | 0x180E | 0x200B..=0x200F | 0x202A..=0x202E
                | 0x2060..=0x2064 | 0x2066..=0x206F | 0xFEFF | 0xFFF9..=0xFFFB | 0x110BD | 0x110CD | 0x13430..=0x1343F
                | 0x1BCA0..=0x1BCA3 | 0x1D173..=0x1D17A | 0xE0001 | 0xE0020..=0xE007F)
        })
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_check_of_today_is_told_to_the_minute() {
        let at = |s: f64| since_at(1e9 - s, 1e9);
        assert_eq!(
            (at(5.0), at(119.0), at(600.0)),
            ("just now".into(), "1 minute ago".into(), "10 minutes ago".into())
        );
        assert_eq!((at(3700.0), at(3.0 * 3600.0)), ("1 hour ago".into(), "3 hours ago".into()));
        assert_eq!(since_at(f64::NAN, 1e9), "?");
    }

    #[test]
    fn outside_text_is_drawn_as_it_reads() {
        assert_eq!(visible("Fire\u{202e}xof\u{200b}\n"), "Firexof ");
        assert_eq!(visible("یادداشت"), "یادداشت", "Persian letters stay");
    }

    #[test]
    fn names_are_drawn_as_they_are() {
        assert_eq!(honest("gpj.\u{202e}exe\u{200b}"), "gpj.exe");
        assert_eq!(honest("می\u{200c}خواهم"), "می\u{200c}خواهم", "the Persian joiner stays");
        assert!(matches!(honest("naïve.txt"), std::borrow::Cow::Borrowed(_)), "nothing to copy");
        assert_eq!(label("a##b/###c"), "a#\u{200a}#b/#\u{200a}#\u{200a}#c");
        assert!(!label("####").contains("##"));
        assert_eq!(label("C#/notes"), "C#/notes");
    }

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
    fn long_text_gives_up_its_middle() {
        assert_eq!(clip_middle("short", 10), "short");
        assert_eq!(clip_middle("~/dev/penjing/.claude/worktrees/apps-uninstall", 20), "~/dev/penj…uninstall");
        assert_eq!(clip_middle("~/dev/penjing/.claude/worktrees/apps-uninstall", 20).chars().count(), 20);
    }

    #[test]
    fn only_long_words_are_shortened() {
        let s = "Worktree ~/dev/penjing/.claude/worktrees/apps-uninstall-ac7159 stays";
        assert_eq!(clip_words(s, 20), "Worktree ~/dev/penj…ll-ac7159 stays");
        assert_eq!(clip_words("short words stay", 20), "short words stay");
    }

    #[test]
    fn ages_in_words() {
        let day = 86400.0;
        let t = now() as f64;
        assert_eq!(ago(t), "today");
        assert_eq!(ago(t - 5.0 * day), "5 days ago");
        assert_eq!(ago(t - 21.0 * day), "3 weeks ago");
        assert_eq!(ago(t - 100.0 * day), "3 months ago");
        assert_eq!(ago(0.0), "?");
    }

    #[test]
    fn search_words_may_be_anywhere() {
        assert!(found("claude job", &["Claude Code job \"x\"", "working files"]));
        assert!(found("", &["anything"]));
        assert!(!found("firefox", &["Chrome"]));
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
