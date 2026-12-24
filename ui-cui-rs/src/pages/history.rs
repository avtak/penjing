//! Preferences > History: what Penjing changed, by day, newest first. The sentences come from `past.rs`.

use crate::cui::os::local_time;
use crate::cui::{self, Align, B, FILL, Font, L, T, Tone, Ui, Variant, color, icon};
use crate::model::HistoryRow;
use crate::past::{self, End};
use crate::rows::{fold, inside};
use crate::state::{Data, ReadKind, View};
use crate::util;

/// So many entries at first; the button under them shows the rest.
const FIRST: usize = 30;
const ALL: &str = "history:all";

/// What the page needs: the history, and the names of the installed apps and of the makers with a repository.
pub fn history_reads(d: &Data, v: &mut View) {
    if d.history.data.is_none() && !d.history.busy() && d.history.err.is_empty() {
        v.read(ReadKind::History);
    }
    if d.apps.data.is_none() && !d.apps.busy() && d.apps.err.is_empty() {
        v.read(ReadKind::Apps);
    }
    // Asks the package manager about every maker, so only for an entry that names one.
    let named = |r: &HistoryRow| r.command.first().is_some_and(|c| c == "repo" || c == "get");
    let wanted = d.history.data.as_ref().is_some_and(|h| h.history.iter().any(named));
    if wanted && d.repos.data.is_none() && !d.repos.busy() && d.repos.err.is_empty() {
        v.read(ReadKind::Repos);
    }
}

/// The name of `id` as the window knows it (`past::Names`).
fn name_of(d: &Data, plugin: &str, id: &str) -> Option<String> {
    if plugin == "set" {
        let care = d.care.data.as_ref()?;
        let mut all = care.plugins.iter().filter_map(|p| p.result.as_ref()).flat_map(|r| &r.settings);
        return all.find(|s| s.id == id).map(|s| s.name.clone()).filter(|n| !n.is_empty());
    }
    if plugin.is_empty() {
        return d.plugins.data.as_ref()?.plugins.iter().find(|p| p.id == id).map(|p| p.name.clone());
    }
    if plugin == "repo" {
        return d.repos.data.as_ref()?.vendors.iter().find(|x| x.id == id).map(|x| x.name.clone());
    }
    // An npm or uv tool may share its name with an app of the menu, so only the sources with apps are looked up.
    let kind = match plugin {
        "github-release" | "penjing" => "penjing",
        "flatpak" | "system" | "snap" => plugin,
        p if p.starts_with("flatpak") => "flatpak",
        _ => return None,
    };
    let apps = &d.apps.data.as_ref()?.apps;
    let is = |a: &&crate::model::AppRow| {
        a.id.split_once(':').is_some_and(|(k, rest)| k.starts_with(kind) && rest.eq_ignore_ascii_case(id))
    };
    apps.iter().find(is).map(|a| a.name.clone())
}

pub fn history(ui: &Ui, d: &Data, v: &mut View) {
    ui.row(L::new().w(FILL).gap(10.0).align(Align::Center), |ui| {
        ui.column(L::new().w(FILL), |ui| {
            ui.text(
                "Every change Penjing made, whoever asked for it. Open one to see all of it.",
                T::new().color(color::TEXT_SECONDARY),
            );
        });
        if ui.icon_button(
            icon::REFRESH_CW,
            B::new().sm().variant(Variant::Ghost).tooltip("Look again").loading(d.history.busy()),
        ) {
            v.read(ReadKind::History);
        }
    });
    let Some(h) = &d.history.data else {
        let s = if d.history.busy() { "Reading ..." } else { d.history.err.as_str() };
        ui.text(s, T::new().color(color::TEXT_MUTED));
        return;
    };
    if h.history.is_empty() {
        ui.text("Penjing has not changed anything yet.", T::new().color(color::TEXT_MUTED));
        return;
    }
    let today =
        local_time(util::now()).map_or((0, 0, 0), |t| (i64::from(t.year), i64::from(t.month), i64::from(t.day)));
    let shown = if v.folds.is_open(ALL) { h.history.len() } else { h.history.len().min(FIRST) };
    let mut day = String::new();
    for (k, r) in h.history[..shown].iter().enumerate() {
        let this = past::day(&r.time, today);
        if this != day {
            ui.gap(if day.is_empty() { 2.0 } else { 10.0 });
            ui.text(&this, T::new().font(Font::MEDIUM).size(13.0).color(color::TEXT_SECONDARY));
            day = this;
        }
        // Two changes can share a second: the count from the oldest stays the same when newer ones arrive.
        entry(ui, d, v, r, &format!("history:{}:{}", r.time, h.history.len() - k));
    }
    if shown < h.history.len() {
        ui.gap(6.0);
        let label = format!("Show {} older", h.history.len() - shown);
        if ui.button(&label, B::new().sm().icon(icon::CHEVRON_DOWN)) {
            v.folds.flip(ALL);
        }
    }
}

fn entry(ui: &Ui, d: &Data, v: &mut View, r: &HistoryRow, key: &str) {
    let told = past::tell(r, &|plugin, id| name_of(d, plugin, id));
    let (mark, tone) = match told.end {
        End::Done => (icon::CHECK, color::ACCENT),
        End::Partly => (icon::TRIANGLE_ALERT, color::WARNING),
        End::Failed => (icon::X, color::DANGER),
    };
    let time = past::clock(&r.time);
    let brief = util::clip_words(&told.brief, 40);
    let sub = if brief.is_empty() { time.to_string() } else { format!("{time} · {brief}") };
    let who = match r.who.as_str() {
        "window" => "",
        "agent" => "AI agent",
        _ => "Command line",
    };
    let open = fold(
        ui,
        &mut v.folds,
        key,
        &util::clip_words(&told.title, 40),
        &sub,
        |ui| ui.icon(mark, 16.0, tone),
        |ui| {
            if !who.is_empty() {
                ui.badge(who, None, cui::ControlSize::Sm, Tone::Neutral);
            }
        },
    );
    if !open {
        return;
    }
    inside(ui, key, |ui| {
        ui.column(L::new().w(FILL).pad_left(30.0).gap(8.0), |ui| {
            for (head, text) in &told.lines {
                part(ui, head, text);
            }
            part(ui, "The command", &format!("penjing {}", r.command.join(" ")));
        });
    });
}

fn part(ui: &Ui, head: &str, text: &str) {
    ui.column(L::new().w(FILL).gap(1.0), |ui| {
        if !head.is_empty() {
            ui.text(head, T::new().size(12.0).color(color::TEXT_MUTED));
        }
        ui.text(&util::clip_words(text, 56), T::new().size(13.0).color(color::TEXT_SECONDARY));
    });
}
