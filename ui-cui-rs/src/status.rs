//! Short lines about the system: memory, free space, and what each section's row in the sidebar says.

use crate::cui::Ui;
use crate::state::{Data, Page, View};
use crate::util::{config_dir, home_dir, human};
use crate::{cui, util};

/// Figures that come from the system, not the engine: read every few seconds.
pub(crate) fn poll_system(ui: &Ui, d: &mut Data) {
    let now = ui.time();
    if d.polled_at > 0.0 && now - d.polled_at < 5.0 {
        return;
    }
    d.polled_at = now.max(0.001);
    if let Ok(m) = std::fs::read_to_string("/proc/meminfo") {
        let field = |k: &str| {
            m.lines()
                .find_map(|l| l.strip_prefix(k))
                .and_then(|r| r.split_whitespace().next())
                .and_then(|n| n.parse::<f64>().ok())
                .unwrap_or(0.0)
        };
        let (total, avail) = (field("MemTotal:"), field("MemAvailable:"));
        d.mem_total = total * 1024.0;
        d.mem_used = (total - avail).max(0.0) * 1024.0;
    }
    // The screenshots' fake home is on /tmp: PENJING_CUI_DISK measures / instead.
    let disk = std::env::var("PENJING_CUI_DISK").ok().filter(|s| !s.is_empty()).unwrap_or_else(home_dir);
    if let Some((free, total)) = cui::os::disk_space(&disk) {
        d.home_free = free;
        d.home_total = total;
    }
    d.backup_path = format!("{}/penjing/setup.toml", config_dir());
    d.backup_time = std::fs::metadata(&d.backup_path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64);
}

/// The memory plugin says "9.2 GB of 16.0 GB in use."; prefer that, so the line matches the list.
pub fn memory_from_plugin(d: &Data) -> Option<(f64, f64, String)> {
    let desc = d.care.data.as_ref()?.result("memory")?.description.as_deref()?;
    let w: Vec<&str> = desc.split_whitespace().collect();
    if w.len() >= 5 && w[2] == "of" {
        let (a, b) = (w[0].parse().ok()?, w[3].parse().ok()?);
        return Some((a, b, w[4].trim_end_matches('.').to_string()));
    }
    None
}

pub(crate) fn power_label(v: &str) -> &str {
    match v {
        "power-saver" => "Power saver",
        "balanced" => "Balanced",
        "performance" => "Performance",
        _ => v,
    }
}

pub(crate) fn status_line(d: &Data, v: &View, p: Page) -> String {
    match p {
        Page::Updates => match &d.check.data {
            None if !d.check.err.is_empty() => "Check failed".into(),
            None => "Checking ...".into(),
            Some(c) => {
                let (n, failed) = c.pending();
                if n > 0 {
                    format!("{n} waiting")
                } else if failed {
                    "A source failed".into()
                } else {
                    "Up to date".into()
                }
            }
        },
        Page::Apps => {
            let waiting = d.suggestions.data.as_ref().map_or(0, |s| s.suggestions.len());
            match &d.apps.data {
                _ if waiting > 0 => format!("{waiting} suggested to you"),
                None => String::new(),
                Some(a) => format!("{} installed", a.apps.len()),
            }
        }
        Page::Cleanup => match &d.clean.data {
            None if !d.clean.busy() && !d.clean.err.is_empty() => "Could not look".into(),
            None => "Looking ...".into(),
            Some(c) => {
                // Only what is safe to clean, as the page says; rows to look at are no promise of space.
                let t = c.safe_bytes();
                if t >= 1e6 {
                    format!("{} safe to clean", human(t))
                } else if c.bytes() > 0.0 {
                    "Some to look at".into()
                } else {
                    "All clean".into()
                }
            }
        },
        Page::Storage => {
            if d.home_total > 0.0 {
                format!("{} free", human(d.home_free))
            } else {
                String::new()
            }
        }
        Page::Projects => match &d.projects.data {
            Some(p) => format!("{} projects", p.projects.len()),
            None => "Folders and tools".into(),
        },
        Page::Memory => match memory_from_plugin(d) {
            Some((u, t, unit)) => format!("{u:.1} of {t:.0} {unit}"),
            None if d.mem_total > 0.0 => {
                format!("{:.1} of {:.0} GB", d.mem_used / 1073741824.0, d.mem_total / 1073741824.0)
            }
            None => String::new(),
        },
        Page::Startup => {
            if d.care.data.is_some() {
                format!("{} on", v.startup_on.iter().filter(|b| **b).count())
            } else {
                String::new()
            }
        }
        Page::Battery => {
            let care = d.care.data.as_ref();
            let prof = care.and_then(|c| c.setting("power", "profile"));
            let lim = care.and_then(|c| c.setting("battery", "charge-limit"));
            match (prof, lim) {
                (Some(p), Some(l)) => {
                    format!("{}, stops at {:.0}%", power_label(&p.value_str()), l.value_num().unwrap_or(0.0))
                }
                (Some(p), None) => power_label(&p.value_str()).to_string(),
                _ => String::new(),
            }
        }
        Page::Health => match d.checks.data.as_ref().and_then(|c| c.result("health")) {
            None if !d.checks.err.is_empty() => "Could not look".into(),
            None => String::new(),
            Some(h) => {
                let count = |s: &str| h.checks.iter().filter(|c| c.level() == s).count();
                match (count("bad"), count("warn"), count("unknown")) {
                    (0, 0, 0) => "No problems found".into(),
                    (0, 0, u) => format!("{u} not checked"),
                    (0, w, _) => format!("{w} to look at"),
                    (b, _, _) => format!("{b} problem{}", if b == 1 { "" } else { "s" }),
                }
            }
        },
        Page::Backup => match d.backup_time {
            None => "Not saved yet".into(),
            Some(t) if util::is_today(t as f64) => format!("Saved today, {}", util::clock(t as f64)),
            Some(t) => format!("Saved {}", util::date(t as f64)),
        },
    }
}
