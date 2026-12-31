//! Updates: what is waiting in every source, Penjing itself first, and what nothing updates.

use crate::cui::{
    Align, B, Color, ControlSize, FILL, Font, L, SpinnerStyle, T, TextAlign, Tone, Ui, Variant, color, icon, px,
};
use crate::model::{Check, CheckError, CheckPlugin, Held, Update};
use crate::pages::blocks::{card_title, glass, muted, panel, row_sep, row_text, secondary, title_block};
use crate::util::safe_arg;
use crate::{Act, Cmd, Confirm, Data, ReadKind, View, add, argv, ask};

pub fn updates(ui: &Ui, d: &Data, v: &mut View) {
    // Icons load a few per frame: if the last frame left some, draw another one soon.
    if v.apps.pending_icons() {
        ui.request_wakeup(0.05);
    }
    v.apps.begin_frame();
    header(ui, d, v);
    own_update(ui, d, v);
    newer_line(ui, d, v);
    whats_new_line(ui, v);
    let Some(check) = &d.check.data else {
        no_answer_yet(ui, d, v);
        return;
    };
    for (pi, p) in check.plugins.iter().enumerate() {
        ui.id_scope(pi, |ui| source_card(ui, d, v, p));
    }
    super::dead_sources::card(ui, d, v);
    up_to_date_card(ui, v.edge, check);
    coverage_card(ui, d, v);
}

/// The title, how many updates are waiting, and the buttons for all of them.
fn header(ui: &Ui, d: &Data, v: &mut View) {
    let (n, failed) = d.check.data.as_ref().map_or((0, false), Check::pending);
    let mut sub = match &d.check.data {
        None if d.first_check() => "Checking every source ...".to_string(),
        None => "Penjing could not check.".into(),
        Some(_) if n == 0 && failed => "Up to date, but a source could not be checked.".into(),
        Some(_) if n == 0 => "Everything is up to date.".into(),
        Some(_) if n == 1 => "1 update is waiting.".into(),
        Some(_) => format!("{n} updates are waiting."),
    };
    if d.check.data.is_some()
        && let Some(t) = d.checked_at
    {
        let again = match (d.check.busy(), d.check.err.is_empty()) {
            (true, _) => "  Checking again ...",
            (false, true) => "",
            (false, false) => "  It could not check again.",
        };
        sub = format!("{sub}  Checked {}.{again}", crate::util::since(t as f64));
        ui.request_wakeup(60.0); // the minutes go on
    }

    ui.row(L::new().w(FILL).gap(10.0).align(Align::Center), |ui| {
        title_block(ui, "Updates", &sub);
        if ui.icon_button(icon::PLUS, B::new().tooltip("Add an app").disabled(d.job_busy() || v.add.busy())) {
            add::open(v, None);
        }
        if ui.icon_button(
            icon::REFRESH_CW,
            B::new().tooltip("Check again").shortcut("Ctrl R").loading(d.check.busy()).disabled(d.job_busy()),
        ) {
            v.waits.clear(); // what held them may be over
            v.read(ReadKind::Check);
        }
        let all = d.job_label() == Some(crate::waits::ALL);
        let label = if n > 0 { format!("Update all ({n})###all") } else { "Update all###all".into() };
        let b = B::new()
            .variant(Variant::Primary)
            .icon(icon::DOWNLOAD)
            .disabled(n == 0 || (d.job_busy() && !all))
            .loading(all);
        if ui.button(&label, b)
            && let Some(c) = &d.check.data
        {
            v.ask(Confirm::UpdateAll, ask::update_all(c));
        }
    });
}

/// A newer Penjing, seen by the daily reminder (local: the window never asks the network): one quiet line, for a copy
/// no package source updates.
fn newer_line(ui: &Ui, d: &Data, v: &mut View) {
    let own = d.check.data.as_ref().is_some_and(|c| c.own().is_some()) || d.newer_installed();
    if let Some(n) = d.remind.data.as_ref().and_then(crate::model::Remind::newer).filter(|_| !own) {
        ui.row(L::new().w(FILL).gap(8.0).pad_x(2.0).align(Align::Center), |ui| {
            ui.icon(icon::INFO, 13.0, color::TEXT_MUTED);
            muted(ui, &format!("Penjing {} is out.", n.version), 12.5);
            if ui.button("See what is new", B::new().sm().variant(Variant::Link)) {
                v.q.push(Cmd::MoreInfo { appstream: None, homepage: Some(n.url.clone()) });
            }
        });
    }
}

/// Penjing updated itself since the window opened last: what is new in it, once.
fn whats_new_line(ui: &Ui, v: &mut View) {
    if !v.whats_new {
        return;
    }
    ui.row(L::new().w(FILL).gap(8.0).pad_x(2.0).align(Align::Center), |ui| {
        ui.icon(icon::SPARKLES, 13.0, color::ACCENT);
        muted(ui, &format!("Penjing is now {}.", crate::changes::VERSION), 12.5);
        if ui.button("See what is new###whats-new", B::new().sm().variant(Variant::Link)) {
            v.whats_new = false;
            v.prefs_tab = 3;
            v.prefs_open = true;
        }
        ui.spacer();
        if ui.icon_button(icon::X, B::new().sm().variant(Variant::Ghost).tooltip("Hide")) {
            v.whats_new = false;
        }
    });
}

/// The first check is still running, or it failed.
fn no_answer_yet(ui: &Ui, d: &Data, v: &mut View) {
    let edge = v.edge;
    glass(ui, edge, L::new().w(FILL).pad(40.0).gap(14.0).align(Align::Center), |ui| {
        if d.first_check() {
            ui.spinner(40.0, SpinnerStyle::Radar, Some(color::ACCENT));
            ui.text("Checking every source", T::new().font(Font::MEDIUM).size(16.0));
            ui.text(
                "System packages, Flatpak and Snap, your tools and apps, and firmware. This takes a few seconds.",
                T::new().color(color::TEXT_SECONDARY).align(TextAlign::Center),
            );
        } else if ui.empty_state("The check failed", icon::CIRCLE_ALERT, &d.check.err, Some("Try again")) {
            v.read(ReadKind::Check);
        }
    });
}

/// One source with something to do, or an error. A source with neither is in `up_to_date_card`.
fn source_card(ui: &Ui, d: &Data, v: &mut View, p: &CheckPlugin) {
    let ups = p.others(); // Penjing itself has its own card, above
    let held = &p.result.held;
    let errs = &p.result.errors;
    if ups.is_empty() && held.is_empty() && errs.is_empty() && p.error.is_none() {
        return;
    }
    panel(ui, v.edge, |ui| {
        ui.row(L::new().w(FILL).pad_x(20.0).pad_top(16.0).pad_bottom(6.0).gap(10.0).align(Align::Center), |ui| {
            ui.text(p.title(), T::new().font(Font::MEDIUM).size(15.0));
            if !ups.is_empty() {
                ui.badge(&ups.len().to_string(), None, ControlSize::Sm, Tone::Neutral);
            }
            ui.spacer();
            if p.manual {
                let button = if p.plugin == "lpf" { "Build" } else { "Update" };
                muted(ui, &format!("Update all skips this. Use {button} below."), 12.0);
            }
        });
        if let Some(e) = &p.error {
            ui.column(L::new().w(FILL).pad_x(20.0).pad_y(8.0), |ui| ui.alert("The check failed", e, Tone::Danger));
        }
        not_looked_up(ui, errs);
        for (k, u) in ups.iter().copied().enumerate() {
            ui.id_scope(k, |ui| {
                update_row(ui, d, v, &p.plugin, u);
                if k + 1 < ups.len() {
                    row_sep(ui);
                }
            });
        }
        if !held.is_empty() {
            if !ups.is_empty() {
                row_sep(ui);
            }
            held_rows(ui, held);
        }
        ui.gap(6.0);
    });
}

/// Items that could not be looked up: said, so they are never taken for up to date.
fn not_looked_up(ui: &Ui, errs: &[CheckError]) {
    // Many at once is one cause, most often no connection: one note, not a wall of them.
    if errs.len() > 3 {
        let names: Vec<&str> = errs.iter().map(|e| e.name.as_str()).collect();
        ui.column(L::new().w(FILL).pad_x(20.0).pad_y(6.0), |ui| {
            ui.alert(
                &format!("Couldn't check {} apps", errs.len()),
                &format!("{}. Is this computer online?", names.join(", ")),
                Tone::Warning,
            );
        });
    }
    for (k, e) in errs.iter().enumerate().filter(|_| errs.len() <= 3) {
        ui.id_scope(900 + k, |ui| {
            ui.column(L::new().w(FILL).pad_x(20.0).pad_y(6.0), |ui| {
                ui.alert(&format!("Couldn't check {}", e.name), &e.error, Tone::Warning);
            });
        });
    }
}

/// One waiting update: what it is, from which version to which, and its buttons.
fn update_row(ui: &Ui, d: &Data, v: &mut View, plugin: &str, u: &Update) {
    // The app it belongs to (from Apps): its own icon, and its name where the source gave only the
    // package's ("code" -> "Visual Studio Code"). Tools and libraries get a plain icon.
    let app = crate::apps::app_for_update(d.apps.data.as_ref(), plugin, &u.id);
    let name = match app {
        Some(a) if (u.name.is_empty() || u.name == u.id) && !a.name.is_empty() => &a.name,
        _ if u.name.is_empty() => &u.id,
        _ => &u.name,
    };
    let why = v.waits.why(name, &u.id).or_else(|| v.waits.why(&u.name, &u.id)).map(str::to_string);
    let why = why.as_deref();
    ui.row(L::new().w(FILL).pad_x(20.0).pad_y(12.0).gap(16.0).align(Align::Center), |ui| {
        crate::apps::icon_or(
            ui,
            &mut v.apps,
            app.and_then(|a| a.icon.as_deref()),
            32.0,
            crate::apps::update_glyph(plugin),
        );
        ui.column(L::new().w(FILL).gap(3.0), |ui| {
            ui.text(name, T::new().font(Font::MEDIUM).nowrap(true));
            ui.row(L::new().gap(6.0).align(Align::Center), |ui| {
                let t = T::new().size(12.5).tabular(true).nowrap(true);
                ui.text(u.installed.as_deref().unwrap_or("not installed"), t.color(color::TEXT_SECONDARY));
                ui.icon(icon::ARROW_RIGHT, 12.0, color::TEXT_MUTED);
                ui.text(u.available.as_deref().unwrap_or("?"), t.color(color::ACCENT_STRONG));
                if u.unsure && !u.left {
                    ui.badge("Order unknown", Some(icon::TRIANGLE_ALERT), ControlSize::Sm, Tone::Neutral);
                }
            });
            if let Some(why) = why {
                let why: String = why.chars().take(1).flat_map(char::to_uppercase).chain(why.chars().skip(1)).collect();
                ui.text(&format!("Not updated yet. {why}"), T::new().size(12.5).color(color::TEXT_MUTED));
            }
        });
        if (u.appstream.is_some() || u.homepage.is_some())
            && ui.icon_button(icon::INFO, B::new().sm().variant(Variant::Ghost).tooltip("More info"))
        {
            v.q.push(Cmd::MoreInfo { appstream: u.appstream.clone(), homepage: u.homepage.clone() });
        }
        let label = match why {
            Some(_) => "Try again",
            None if plugin == "lpf" => "Build",
            None => "Update",
        };
        if ui.button(label, B::new().sm().disabled(d.job_busy())) {
            if safe_arg(plugin) && safe_arg(&u.id) {
                let what = Confirm::UpdateOne { plugin: plugin.to_string(), id: u.id.clone(), name: name.clone() };
                v.ask(what, ask::update_one(plugin, name));
            } else {
                v.toast(format!("{name}: the engine named it oddly; update it from a terminal."));
            }
        }
    });
}

/// Why it waits, and what comes next: what the engine says the user can do, or that it comes by itself.
fn held_line(h: &Held) -> String {
    match &h.next {
        Some(n) => {
            let mut why = h.reason.chars();
            let first: String = why.next().into_iter().flat_map(char::to_uppercase).collect();
            format!("{first}{}. {n}", why.as_str())
        }
        None => format!("Waiting: {}. It installs once that arrives.", h.reason),
    }
}

/// Waiting, but nothing can install them yet (GNOME Software may still show them): no button.
fn held_rows(ui: &Ui, held: &[Held]) {
    ui.row(L::new().w(FILL).pad_x(20.0).pad_top(10.0).gap(8.0).align(Align::Center), |ui| {
        ui.icon(icon::CLOCK, 13.0, color::TEXT_MUTED);
        ui.text("Can't be installed yet", T::new().font(Font::MEDIUM).size(13.0).color(color::TEXT_SECONDARY));
    });
    for (k, h) in held.iter().enumerate() {
        ui.id_scope(500 + k, |ui| {
            ui.column(L::new().w(FILL).pad_x(20.0).pad_y(7.0).gap(2.0), |ui| {
                ui.row(L::new().gap(6.0).align(Align::Center), |ui| {
                    ui.text(&h.name, T::new().nowrap(true).color(color::TEXT_SECONDARY));
                    let t = T::new().size(12.5).tabular(true).nowrap(true).color(color::TEXT_MUTED);
                    ui.text(h.installed.as_deref().unwrap_or(""), t);
                    ui.icon(icon::ARROW_RIGHT, 12.0, color::TEXT_MUTED);
                    ui.text(h.available.as_deref().unwrap_or("?"), t);
                });
                ui.text(&held_line(h), T::new().size(12.5).color(color::TEXT_MUTED));
            });
        });
    }
}

/// Everything else: one quiet card with a tick per source.
fn up_to_date_card(ui: &Ui, edge: Color, check: &Check) {
    let quiet: Vec<&str> = check
        .plugins
        .iter()
        .filter(|p| {
            p.others().is_empty() && p.result.held.is_empty() && p.result.errors.is_empty() && p.error.is_none()
        })
        .map(CheckPlugin::title)
        .collect();
    if !quiet.is_empty() {
        glass(ui, edge, L::new().pad(20.0).gap(12.0).w(FILL), |ui| {
            ui.row(L::new().gap(8.0).align(Align::Center), |ui| {
                // Green whatever the accent: with coral or rose an accent tick would read as a problem.
                ui.icon(icon::CIRCLE_CHECK, 16.0, color::SUCCESS);
                ui.text("Up to date", T::new().font(Font::MEDIUM).size(15.0));
            });
            ui.row(L::new().w(FILL).gap(8.0).wrap(true), |ui| {
                for name in &quiet {
                    ui.badge(name, Some(icon::CHECK), ControlSize::Md, Tone::Neutral);
                }
            });
        });
    }
}

/// Penjing's own update, before all others: the new version then does the rest. And after an update that brought it in
/// another way (Update all, a terminal), the offer to open the new version.
fn own_update(ui: &Ui, d: &Data, v: &mut View) {
    let (title, sub, button, busy) = if d.newer_installed() {
        ("Penjing was updated".to_string(), "This window is still the old version.", "Open the new one", false)
    } else if let Some(u) = d.check.data.as_ref().and_then(Check::own) {
        let sub = "Update Penjing first: it closes and opens again. Then update the rest.";
        (format!("Penjing {} is here", u.plain_version()), sub, "Update Penjing", d.own_update)
    } else {
        return;
    };
    let bonsai = v.bonsai;
    glass(ui, v.edge, L::new().w(FILL).pad(18.0), |ui| {
        ui.row(L::new().w(FILL).gap(16.0).align(Align::Center), |ui| {
            match bonsai {
                Some(b) => ui.image(b, px(40.0), px(40.0)),
                None => ui.icon(icon::DOWNLOAD, 24.0, color::ACCENT),
            }
            ui.column(L::new().w(FILL).gap(3.0), |ui| {
                ui.text(&title, T::new().font(Font::MEDIUM).size(15.0));
                secondary(ui, sub);
            });
            let b = B::new().variant(Variant::Primary).loading(busy).disabled(d.job_busy() && !busy);
            if ui.button(button, b) && !busy {
                if d.newer_installed() {
                    v.reopen = true;
                } else if let Some(u) = d.check.data.as_ref().and_then(Check::own) {
                    v.ask(Confirm::UpdateOwn, ask::update_own(u.plain_version()));
                }
            }
        });
    });
}

/// What the user said they update by hand: shown, so a tool that fell behind is not forgotten (Hermes, 19.12.2026).
fn by_hand_card(ui: &Ui, d: &Data, v: &mut View, names: &[String]) {
    if names.is_empty() {
        return;
    }
    let edge = v.edge;
    panel(ui, edge, |ui| {
        ui.column(L::new().w(FILL).pad(8.0), |ui| {
            let sub = format!("{} Penjing leaves alone, because you said so", ask::plural(names.len(), "thing", "things"));
            let sign = |ui: &Ui| crate::rows::tile(ui, icon::SQUARE_TERMINAL, crate::rows::SLATE, 38.0);
            if !crate::rows::fold(ui, &mut v.folds, "by-hand", "You update these yourself", &sub, sign, |_| {}) {
                return;
            }
            crate::rows::inside(ui, "by-hand", |ui| {
                muted(ui, "Your own scripts are fine here. For a tool from the internet, Watch it lets Penjing look for its updates again.", 12.5);
                for (i, n) in names.iter().enumerate() {
                    ui.id_scope(i, |ui| {
                        ui.row(L::new().w(FILL).pad_y(4.0).gap(10.0).align(Align::Center), |ui| {
                            ui.column(L::new().w(FILL), |ui| ui.text(n, T::new().font(Font::MEDIUM)));
                            let busy = d.act_running(Act::Known, Some(n));
                            if ui.button("Watch it", B::new().sm().loading(busy)) && !busy && safe_arg(n) {
                                v.act(Act::Known, n, "forget", argv(&["coverage", "--forget", n]));
                            }
                        });
                    });
                }
            });
        });
    });
}

fn coverage_card(ui: &Ui, d: &Data, v: &mut View) {
    let Some(cov) = &d.coverage.data else { return };
    uncovered_card(ui, d, v, cov);
    by_hand_card(ui, d, v, &cov.by_hand);
}

fn uncovered_card(ui: &Ui, d: &Data, v: &mut View, cov: &crate::model::Coverage) {
    let edge = v.edge;
    if cov.uncovered.is_empty() && cov.stale_python.is_empty() {
        return;
    }
    let scan = d.scan.data.as_ref();
    let found = scan.map_or(0, |s| s.items.iter().filter(|i| i.link.is_some()).count());
    panel(ui, edge, |ui| {
        ui.row(L::new().w(FILL).pad_x(20.0).pad_top(18.0).pad_bottom(10.0).gap(12.0).align(Align::Start), |ui| {
            let desc = if scan.is_some() {
                format!("No source updates these. Find sources found a source for {found} of them: check it, then Add.")
            } else {
                "Penjing found these, but not where they come from. Find sources looks for their names on GitHub. If one is your own script, press Updated by hand.".into()
            };
            card_title(ui, "Not updated by anything", &desc);
            let label = if d.scan.busy() { "Searching" } else { "Find sources" };
            if ui.button(label, B::new().sm().icon(icon::SEARCH).loading(d.scan.busy())) {
                v.read(ReadKind::Scan);
            }
        });
        for (i, r) in cov.uncovered.iter().enumerate() {
            let src = scan.and_then(|s| s.items.iter().rev().find(|x| x.name == r.name));
            let sub = match src {
                Some(s) if s.link.is_some() => {
                    let check_it = s.confidence == "same name" || s.confidence == "same version";
                    format!(
                        "{}. On GitHub: {} ({}){}",
                        r.why,
                        s.repo,
                        s.confidence,
                        if check_it { ". Check it is the right project before you add it." } else { "" }
                    )
                }
                Some(s) => format!("{}. {}", r.why, s.note),
                None => r.why.clone(),
            };
            ui.id_scope(i, |ui| {
                row_sep(ui);
                ui.row(L::new().w(FILL).pad_x(20.0).pad_y(12.0).gap(12.0).align(Align::Center), |ui| {
                    let sign = if r.why.contains("command") {
                        (icon::SQUARE_TERMINAL, crate::rows::SLATE)
                    } else {
                        (icon::PACKAGE, crate::rows::AMBER)
                    };
                    let app =
                        crate::rows::app_of(d.apps.data.as_ref(), &r.name, &r.name).and_then(|a| a.icon.as_deref());
                    crate::rows::icon_or_tile(ui, &mut v.apps, app, sign, 34.0);
                    row_text(ui, &r.name, Some(&sub));
                    if let Some(link) = src.and_then(|s| s.link.as_deref())
                        && ui.button(
                            "Add",
                            B::new().sm().variant(Variant::Primary).disabled(d.job_busy() || v.add.busy()),
                        )
                    {
                        add::open(v, Some(link));
                    }
                    if ui.button("Updated by hand", B::new().sm().variant(Variant::Ghost)) && safe_arg(&r.name) {
                        v.act(Act::Known, &r.name, "", argv(&["coverage", "--known", &r.name]));
                    }
                });
            });
        }
        for s in &cov.stale_python {
            row_sep(ui);
            ui.row(L::new().w(FILL).pad_x(20.0).pad_y(12.0).gap(12.0).align(Align::Center), |ui| {
                ui.icon(icon::TRIANGLE_ALERT, 16.0, color::WARNING);
                let py = cov.system_python.as_deref().unwrap_or("?");
                row_text(
                    ui,
                    &s.path,
                    Some(&format!("{}: packages do not load on Python {py}. Rebuild it with uv.", s.why)),
                );
            });
        }
        ui.gap(8.0);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_held_update_says_what_comes_next() {
        let mut h = Held { reason: "it needs libfoo, which no repository has yet".into(), ..Held::default() };
        assert!(held_line(&h).starts_with("Waiting: it needs libfoo") && held_line(&h).ends_with("once that arrives."));
        h.reason = "you put it on hold".into();
        h.next = Some("To let it update: sudo apt-mark unhold code".into());
        assert_eq!(held_line(&h), "You put it on hold. To let it update: sudo apt-mark unhold code");
    }
}
