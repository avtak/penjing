//! The eight sections. Drawing reads `Data`, keeps its own state in
//! `View`, and queues what it wants done (`View::job`, `View::act`, `View::read`, ...).

use crate::cui::{
    Align, B, Color, ControlSize, Dir, Elevation, FILL, Font, Icon, Justify, L, SpinnerStyle, T, TextAlign, Tone, Ui,
    Variant, color, icon, pct, px,
};
use crate::model::{Check, CheckRow};
use crate::sidebar::NARROW_BELOW;
use crate::status::power_label;
use crate::util::{ago, base_name, clip_middle, clip_words, date, found, home_dir, human, safe_arg, tilde};
use crate::{Act, Cmd, Confirm, Data, ReadKind, View, add, argv, ask, memory_from_plugin};

// ---- building blocks ----------------------------------------------------------------------------------------

/// The corner of every card, the sidebar and the log.
pub const CARD_RADIUS: f32 = 18.0;

/// A glass surface without padding, for lists whose rows carry their own (a CUI card treats pad 0 as 24).
pub fn panel<R>(ui: &Ui, edge: Color, f: impl FnOnce(&Ui) -> R) -> R {
    let l = L::new()
        .w(FILL)
        .bg(color::SURFACE)
        .border(1.0)
        .border_color(edge)
        .radius(CARD_RADIUS)
        .elevation(Elevation::Raised);
    ui.column(l, f)
}

/// A glass surface with padding, in place of a CUI card (which rests on a plain hairline).
pub fn glass<R>(ui: &Ui, edge: Color, l: L, f: impl FnOnce(&Ui) -> R) -> R {
    ui.column(l.bg(color::SURFACE).border(1.0).border_color(edge).radius(CARD_RADIUS).elevation(Elevation::Raised), f)
}

pub fn secondary(ui: &Ui, s: &str) {
    ui.text(s, T::new().size(12.5).color(color::TEXT_SECONDARY));
}

/// A panel inside a dialog: a smaller corner than the dialog's own, so the two curves do not fight.
pub fn inset<R>(ui: &Ui, edge: Color, l: L, f: impl FnOnce(&Ui) -> R) -> R {
    ui.column(l.bg(color::SURFACE_MUTED).border(1.0).border_color(edge).radius(12.0), f)
}

pub fn muted(ui: &Ui, s: &str, size: f32) {
    ui.text(s, T::new().size(size).color(color::TEXT_MUTED));
}

pub fn title_block(ui: &Ui, title: &str, sub: &str) {
    ui.column(L::new().w(FILL).gap(6.0), |ui| {
        ui.text(title, T::new().font(Font::DISPLAY).size(28.0));
        if !sub.is_empty() {
            ui.text(sub, T::new().size(14.0).color(color::TEXT_SECONDARY));
        }
    });
}

pub fn card_title(ui: &Ui, title: &str, desc: &str) {
    ui.column(L::new().w(FILL).gap(4.0), |ui| {
        ui.text(title, T::new().font(Font::MEDIUM).size(15.0));
        if !desc.is_empty() {
            secondary(ui, desc);
        }
    });
}

/// A list row: a title and a quieter line under it. The caller adds what goes at the end.
pub fn row_text(ui: &Ui, title: &str, sub: Option<&str>) {
    ui.column(L::new().w(FILL).gap(3.0), |ui| {
        ui.text(title, T::new().font(Font::MEDIUM).nowrap(true));
        if let Some(s) = sub.filter(|s| !s.is_empty()) {
            secondary(ui, s);
        }
    });
}

/// "In use   9.2 GB of 16.0 GB": the line over a bar.
fn usage_bar_head(ui: &Ui, label: &str, used: f64, total: f64) {
    ui.row(L::new().w(FILL).gap(8.0).align(Align::Center), |ui| {
        ui.text(label, T::new().font(Font::MEDIUM));
        ui.spacer();
        ui.text(
            &format!("{} of {}", human(used), human(total)),
            T::new().size(12.5).color(color::TEXT_SECONDARY).tabular(true),
        );
    });
}

pub fn size_text(ui: &Ui, s: &str) {
    ui.text(s, T::new().size(13.0).color(color::TEXT_SECONDARY).tabular(true).nowrap(true));
}

pub fn row_sep(ui: &Ui) {
    ui.column(L::new().w(FILL).pad_x(20.0), super::cui::Ui::separator);
}

fn refresh(ui: &Ui, tip: &str, loading: bool, disabled: bool) -> bool {
    ui.icon_button(icon::REFRESH_CW, B::new().tooltip(tip).loading(loading).disabled(disabled))
}

fn skeletons(ui: &Ui, edge: Color, n: usize, w: impl Fn(usize) -> f32) {
    glass(ui, edge, L::new().w(FILL).pad(24.0).gap(14.0), |ui| {
        for k in 0..n {
            ui.skeleton(pct(w(k)), 14.0);
        }
    });
}

// ---- Updates ------------------------------------------------------------------------------------------------

pub fn updates(ui: &Ui, d: &Data, v: &mut View) {
    // Icons load a few per frame: if the last frame left some, draw another one soon.
    if v.apps.pending_icons() {
        ui.request_wakeup(0.05);
    }
    v.apps.begin_frame();
    let edge = v.edge;
    let (n, failed) = d.check.data.as_ref().map_or((0, false), super::model::Check::pending);
    let mut sub = match &d.check.data {
        None if d.check.busy() => "Checking every source ...".to_string(),
        None => "Penjing could not check.".into(),
        Some(_) if n == 0 && failed => "Up to date, but a source could not be checked.".into(),
        Some(_) if n == 0 => "Everything is up to date.".into(),
        Some(_) if n == 1 => "1 update is waiting.".into(),
        Some(_) => format!("{n} updates are waiting."),
    };
    if d.check.data.is_some()
        && let Some(t) = d.checked_at
    {
        sub = format!("{sub}  Checked at {}.", crate::util::clock(t as f64));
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
            v.read(ReadKind::Check);
        }
        let all = d.job_label() == Some("Update all");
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

    own_update(ui, d, v);

    // A newer Penjing, seen by the daily reminder (local: the window never asks the network): one quiet line, for a
    // copy no package source updates.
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

    let Some(check) = &d.check.data else {
        glass(ui, edge, L::new().w(FILL).pad(40.0).gap(14.0).align(Align::Center), |ui| {
            if d.check.busy() {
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
        return;
    };

    // Sources with something to do (or an error) first, one card each.
    for (pi, p) in check.plugins.iter().enumerate() {
        let ups = p.others(); // Penjing itself has its own card, above
        let held = &p.result.held;
        let errs = &p.result.errors;
        if ups.is_empty() && held.is_empty() && errs.is_empty() && p.error.is_none() {
            continue;
        }
        ui.id_scope(pi, |ui| {
            panel(ui, edge, |ui| {
                ui.row(
                    L::new().w(FILL).pad_x(20.0).pad_top(16.0).pad_bottom(6.0).gap(10.0).align(Align::Center),
                    |ui| {
                        ui.text(p.title(), T::new().font(Font::MEDIUM).size(15.0));
                        if !ups.is_empty() {
                            ui.badge(&ups.len().to_string(), None, ControlSize::Sm, Tone::Neutral);
                        }
                        ui.spacer();
                        if p.manual {
                            muted(ui, "Update all skips this. Use Update below.", 12.0);
                        }
                    },
                );
                if let Some(e) = &p.error {
                    ui.column(L::new().w(FILL).pad_x(20.0).pad_y(8.0), |ui| {
                        ui.alert("The check failed", e, Tone::Danger);
                    });
                }
                // An item that could not be looked up: said, so it is never taken for up to date.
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
                for (k, u) in ups.iter().copied().enumerate() {
                    ui.id_scope(k, |ui| {
                        // The app it belongs to (from Apps): its own icon, and its name where the source gave only the
                        // package's ("code" -> "Visual Studio Code"). Tools and libraries get a plain icon.
                        let app = crate::apps::app_for_update(d.apps.data.as_ref(), &p.plugin, &u.id);
                        let name = match app {
                            Some(a) if (u.name.is_empty() || u.name == u.id) && !a.name.is_empty() => &a.name,
                            _ if u.name.is_empty() => &u.id,
                            _ => &u.name,
                        };
                        ui.row(L::new().w(FILL).pad_x(20.0).pad_y(12.0).gap(16.0).align(Align::Center), |ui| {
                            crate::apps::icon_or(
                                ui,
                                &mut v.apps,
                                app.and_then(|a| a.icon.as_deref()),
                                32.0,
                                crate::apps::update_glyph(&p.plugin),
                            );
                            ui.column(L::new().w(FILL).gap(3.0), |ui| {
                                ui.text(name, T::new().font(Font::MEDIUM).nowrap(true));
                                ui.row(L::new().gap(6.0).align(Align::Center), |ui| {
                                    let t = T::new().size(12.5).tabular(true).nowrap(true);
                                    ui.text(
                                        u.installed.as_deref().unwrap_or("not installed"),
                                        t.color(color::TEXT_SECONDARY),
                                    );
                                    ui.icon(icon::ARROW_RIGHT, 12.0, color::TEXT_MUTED);
                                    ui.text(u.available.as_deref().unwrap_or("?"), t.color(color::ACCENT_STRONG));
                                    if u.unsure {
                                        ui.badge(
                                            "Order unknown",
                                            Some(icon::TRIANGLE_ALERT),
                                            ControlSize::Sm,
                                            Tone::Neutral,
                                        );
                                    }
                                });
                            });
                            if (u.appstream.is_some() || u.homepage.is_some())
                                && ui
                                    .icon_button(icon::INFO, B::new().sm().variant(Variant::Ghost).tooltip("More info"))
                            {
                                v.q.push(Cmd::MoreInfo {
                                    appstream: u.appstream.clone(),
                                    homepage: u.homepage.clone(),
                                });
                            }
                            if ui.button("Update", B::new().sm().disabled(d.job_busy())) {
                                if safe_arg(&p.plugin) && safe_arg(&u.id) {
                                    let what = Confirm::UpdateOne {
                                        plugin: p.plugin.clone(),
                                        id: u.id.clone(),
                                        name: name.clone(),
                                    };
                                    v.ask(what, ask::update_one(&p.plugin, name));
                                } else {
                                    v.toast(format!("{name}: the engine named it oddly; update it from a terminal."));
                                }
                            }
                        });
                        if k + 1 < ups.len() {
                            row_sep(ui);
                        }
                    });
                }
                // Waiting, but nothing can install them yet (GNOME Software may still show them): no button.
                if !held.is_empty() {
                    if !ups.is_empty() {
                        row_sep(ui);
                    }
                    ui.row(L::new().w(FILL).pad_x(20.0).pad_top(10.0).gap(8.0).align(Align::Center), |ui| {
                        ui.icon(icon::CLOCK, 13.0, color::TEXT_MUTED);
                        ui.text(
                            "Can't be installed yet",
                            T::new().font(Font::MEDIUM).size(13.0).color(color::TEXT_SECONDARY),
                        );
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
                                ui.text(
                                    &format!("Waiting: {}. It installs once that arrives.", h.reason),
                                    T::new().size(12.5).color(color::TEXT_MUTED),
                                );
                            });
                        });
                    }
                }
                ui.gap(6.0);
            });
        });
    }

    // Everything else is up to date: one quiet card with a tick per source.
    let quiet: Vec<&str> = check
        .plugins
        .iter()
        .filter(|p| {
            p.others().is_empty() && p.result.held.is_empty() && p.result.errors.is_empty() && p.error.is_none()
        })
        .map(super::model::CheckPlugin::title)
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
    coverage_card(ui, d, v);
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

// ---- Cleanup ------------------------------------------------------------------------------------------------

pub const CLEAN_SORTS: [&str; 5] = ["Suggested", "Biggest first", "Oldest first", "Newest first", "Name"];

/// The first sentence of a long text, for a list (the whole text is under More).
pub fn first_sentence(t: &str) -> &str {
    let b = t.as_bytes();
    // "~/.claude", "e.g. x" are not ends: a sentence ends before a capital letter.
    t.match_indices(". ")
        .map(|(i, _)| i)
        .find(|&i| i >= 20 && b.get(i + 2).is_some_and(u8::is_ascii_uppercase))
        .map_or(t, |i| &t[..=i])
}

/// The order Cleanup's rows are drawn in: indices into `items`, matching the search.
pub fn clean_order(items: &[crate::model::CleanItem], q: &str, sort: usize) -> Vec<usize> {
    let mut idx: Vec<usize> = (0..items.len())
        .filter(|&k| {
            let i = &items[k];
            crate::util::found(q, &[&i.name, &i.id, &i.summary, &i.detail, &i.status])
        })
        .collect();
    let name = |k: &usize| items[*k].name.to_lowercase();
    match sort {
        1 => idx.sort_by(|a, b| items[*b].bytes.unwrap_or(-1.0).total_cmp(&items[*a].bytes.unwrap_or(-1.0))),
        // Rows with no date go last either way.
        2 => idx
            .sort_by(|a, b| items[*a].modified.unwrap_or(f64::MAX).total_cmp(&items[*b].modified.unwrap_or(f64::MAX))),
        3 => idx.sort_by(|a, b| items[*b].modified.unwrap_or(-1.0).total_cmp(&items[*a].modified.unwrap_or(-1.0))),
        4 => idx.sort_by_key(name),
        // As they come, but what is safe first, then what to look at, what cannot be undone, and information.
        _ => idx.sort_by_key(|&k| {
            let i = &items[k];
            if i.info {
                3
            } else if i.permanent {
                2
            } else {
                u8::from(i.default == Some(false))
            }
        }),
    }
    idx
}

pub fn cleanup(ui: &Ui, d: &Data, v: &mut View) {
    let edge = v.edge;
    let items = d.clean.data.as_ref().map_or(&[][..], |c| c.items.as_slice());
    v.clean_tick.resize(items.len(), false);
    let total: f64 = d.clean.data.as_ref().map_or(0.0, crate::model::Clean::bytes);
    let safe: f64 = d.clean.data.as_ref().map_or(0.0, crate::model::Clean::safe_bytes);
    let picked: Vec<&crate::model::CleanItem> =
        items.iter().zip(&v.clean_tick).filter(|(i, t)| **t && !i.info).map(|(i, _)| i).collect();
    let failed = d.clean.data.is_none() && !d.clean.busy() && !d.clean.err.is_empty();
    let sub = if failed {
        "Penjing could not look. Try again with the round arrow.".to_string()
    } else if d.clean.data.is_none() {
        "Looking for what can go ...".to_string()
    } else if items.iter().all(|i| i.info) {
        "All clean: nothing to remove right now.".into()
    } else {
        clean_sub(safe, total)
    };
    let cleaning = d.job_label() == Some("Cleanup");
    let ids: Vec<String> = picked.iter().map(|i| i.id.clone()).collect();
    let n_picked = picked.len();
    let label = ask::clean_label(&picked);
    let for_good = picked.iter().any(|i| i.permanent);
    // In a narrow window the buttons go under the title: beside it the text had room for three words a line.
    let narrow = ui.viewport().0 < NARROW_BELOW;
    if narrow {
        title_block(ui, "Cleanup", &sub);
    }
    ui.row(L::new().w(FILL).gap(10.0).align(Align::Center), |ui| {
        if !narrow {
            title_block(ui, "Cleanup", &sub);
        }
        if refresh(ui, "Look again", d.clean.busy(), false) {
            v.read(ReadKind::Care);
        }
        let b = B::new()
            .variant(if for_good { Variant::Danger } else { Variant::Primary })
            .icon(icon::TRASH_2)
            .disabled(n_picked == 0 || (d.job_busy() && !cleaning))
            .loading(cleaning);
        if ui.button(&label, b) {
            if ids.iter().any(|i| !safe_arg(i)) {
                v.toast("An item has an odd id; clean it from a terminal.");
            } else {
                // Always asked first; what goes for good (the Trash, a worktree folder) is named in the question.
                v.ask(Confirm::Clean { ids }, ask::clean(&picked));
            }
        }
    });
    if failed {
        ui.alert("Could not look", &d.clean.err, Tone::Danger);
        return;
    }
    if d.clean.data.is_none() {
        skeletons(ui, edge, 4, |k| if k % 2 == 1 { 60.0 } else { 85.0 });
        return;
    }
    if items.is_empty() {
        glass(ui, edge, L::new().w(FILL).pad(32.0), |ui| {
            ui.empty_state(
                "All clean",
                icon::SPARKLES,
                "Nothing to remove right now. Look again after the next updates.",
                None,
            );
        });
        return;
    }
    // An installed root helper older than this Penjing's: the rows it cleans need the new one first.
    if d.helper.data.is_none() && !d.helper.busy() && d.helper.err.is_empty() {
        v.read(ReadKind::Helper);
    }
    if let Some(cmd) = d.clean.data.as_ref().and_then(|c| c.helper_update(d.helper.data.as_ref())) {
        glass(ui, edge, L::new().w(FILL).pad(16.0).gap(10.0), |ui| {
            ui.row(L::new().w(FILL).gap(10.0).align(Align::Start), |ui| {
                ui.column(L::new().pad_top(2.0), |ui| ui.icon(icon::TRIANGLE_ALERT, 15.0, color::WARNING));
                ui.column(L::new().w(FILL), |ui| {
                    ui.text(
                        "Update the root helper first: unused packages, old kernels, logs and crash dumps need this version's. Run this once in a terminal; it asks before it changes anything:",
                        T::new().size(13.0),
                    );
                });
            });
            command_line(ui, "copy-helper-clean", &cmd);
        });
    }
    let order = clean_order(items, &v.clean_search.text(), v.clean_sort);
    ui.column(L::new().w(FILL).gap(8.0), |ui| {
        search_bar(ui, v.find, "clean", &mut v.clean_search, "Search what can go", &CLEAN_SORTS, &mut v.clean_sort);
        if order.is_empty() {
            return;
        }
        // Select all and none act on the rows shown (the search narrows them). Select all ticks only the Safe rows:
        // what cannot be undone and what the plugin leaves for you to look at first are always ticked by hand.
        ui.row(L::new().w(FILL).pad_x(4.0).gap(4.0).align(Align::Center), |ui| {
            let tip = "Ticks the Safe rows shown. Look first and Can't undo stay for you to tick.";
            if ui.button("Select all", B::new().variant(Variant::Link).sm().tooltip(tip)) {
                for &k in &order {
                    if ask::select_all_ticks(&items[k]) {
                        v.clean_tick[k] = true;
                    }
                }
            }
            muted(ui, "·", 12.0);
            if ui.button("Select none", B::new().variant(Variant::Link).sm()) {
                for &k in &order {
                    v.clean_tick[k] = false;
                }
            }
        });
    });
    if order.is_empty() {
        ui.column(L::new().w(FILL).pad_x(4.0), |ui| {
            ui.text(
                &format!("Nothing matches \"{}\".", v.clean_search.text().trim()),
                T::new().color(color::TEXT_SECONDARY),
            );
        });
    } else {
        // One card for each kind, the safe one first; the chosen order holds within each.
        for word in ["Safe", "Look first", "Can't undo", "Information only"] {
            let rows: Vec<usize> = order.iter().copied().filter(|&k| verdict(&items[k]).0 == word).collect();
            clean_group(ui, d, v, items, &rows);
        }
    }
    ui.row(L::new().w(FILL).pad_x(4.0).gap(8.0).align(Align::Center), |ui| {
        ui.icon(icon::LOCK, 12.0, color::TEXT_MUTED);
        muted(ui, "Needs the password: one for all, or none if Preferences says so.", 12.0);
    });
}

/// The line under the title: what the Safe rows free, and how much more waits for a look, never one sum of both.
pub fn clean_sub(safe: f64, total: f64) -> String {
    let rest = (total - safe).max(0.0);
    let more = if rest >= 1e6 { format!(" {} more is yours to look at first.", human(rest)) } else { String::new() };
    let lead = if safe >= 1e6 {
        format!("About {} is safe to clean.", human(safe))
    } else {
        "Nothing safe to clean right now.".into()
    };
    format!("{lead}{more} Nothing is removed until you press Clean.")
}

/// What a row is, in one coloured word: blue shown only, red cannot be undone, green ticked and comes back by itself
/// (a cache, a download), yellow left unticked so you look first.
pub fn verdict(it: &crate::model::CleanItem) -> (&'static str, Option<Icon>, Tone) {
    if it.info {
        ("Information only", Some(icon::INFO), Tone::Info)
    } else if it.permanent {
        ("Can't undo", Some(icon::TRIANGLE_ALERT), Tone::Danger)
    } else if it.default != Some(false) {
        ("Safe", Some(icon::CIRCLE_CHECK), Tone::Success)
    } else {
        ("Look first", Some(icon::SEARCH), Tone::Warning)
    }
}

/// Ctrl+F: the page's search field takes the keyboard. CUI focuses a field only when the field is made
/// (`autofocus`), so each Ctrl+F gives the fields a new id; the text is kept on our side and stays.
#[derive(Default, Clone, Copy, Debug)]
pub struct Find {
    generation: u32,
    now: bool,
}

impl Find {
    /// Ctrl+F was pressed: the search field drawn this frame takes the keyboard.
    pub fn ask(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.now = true;
    }
    /// The end of the frame: a page without a search field does not hand the request to the next page.
    pub fn done(&mut self) {
        self.now = false;
    }
}

/// A page's search field (Ctrl+F focuses it).
pub fn search_field(ui: &Ui, find: Find, id: &str, buf: &mut crate::cui::TextBuf, hint: &str) {
    let o = crate::cui::InputOpts {
        placeholder: Some(hint),
        icon: Some(icon::SEARCH),
        autofocus: find.now,
        ..Default::default()
    };
    ui.input(&format!("{id}-search-{}", find.generation), buf, o);
}

/// A search field that fills the row, and the list's order beside it.
pub fn search_bar(
    ui: &Ui,
    find: Find,
    id: &str,
    buf: &mut crate::cui::TextBuf,
    hint: &str,
    sorts: &[&str],
    sort: &mut usize,
) {
    ui.row(L::new().w(FILL).gap(10.0).align(Align::Center), |ui| {
        ui.column(L::new().w(FILL), |ui| search_field(ui, find, id, buf, hint));
        if ui.select(&format!("{id}-sort"), sorts, sort, Some(150.0)) {
            crate::look::save_sort(&format!("{id}_sort"), *sort);
        }
    });
}

/// The picture of a thing that can go: the app it belongs to, or a sign for what it is.
fn clean_sign(ui: &Ui, d: &Data, apps: &mut crate::apps::AppsView, it: &crate::model::CleanItem, size: f32) {
    use crate::rows::{AMBER, BLUE, SLATE, TEAL, VIOLET, app_look, icon_or_tile};
    let list = d.apps.data.as_ref();
    // "Old antigravity 2.41.1 (...)", "Claude Code 2.1.349, an older version": the app is in the name.
    let words: Vec<&str> = it.name.split([' ', '(', ',']).filter(|w| !w.is_empty()).collect();
    let app = match it.plugin.as_str() {
        "agent-leftovers" => crate::rows::app_of(
            list,
            if it.name.starts_with("Claude") { "Claude" } else { words.first().copied().unwrap_or("") },
            "",
        ),
        "old-versions" | "app-leftovers" | "flatpak-leftovers" | "downloads" => {
            words.iter().find_map(|w| crate::rows::app_of(list, w, w))
        }
        _ => None,
    };
    let has = |w: &str| it.id.contains(w);
    let sign = if has("kernel") {
        (icon::CPU, AMBER)
    } else if has("journal") {
        (icon::FILE_TEXT, SLATE)
    } else if has("coredump") {
        (icon::TRIANGLE_ALERT, AMBER)
    } else if has("thumbnail") {
        (icon::IMAGE, TEAL)
    } else if has("trash") {
        (icon::TRASH_2, SLATE)
    } else {
        match it.plugin.as_str() {
            "worktrees" | "build-output" => (icon::FOLDER, BLUE),
            "containers" => (icon::BOX, BLUE),
            "vm-disks" => (icon::SERVER, SLATE),
            "agent-leftovers" => (icon::SPARKLES, VIOLET),
            "menu-entries" => (icon::LINK, SLATE),
            "uv" | "tool-caches" => (icon::CODE, AMBER),
            "flatpak" | "flatpak-leftovers" => (icon::LAYERS, BLUE),
            "downloads" => (icon::DOWNLOAD, BLUE),
            "system-clean" => (icon::PACKAGE, TEAL),
            _ => app_look(&it.name),
        }
    };
    icon_or_tile(ui, apps, app.and_then(|a| a.icon.as_deref()), sign, size);
}

/// One thing that can go: its box, its picture and name, one short line, when it last changed and its state. It opens to
/// say what it is in plain words, and how it works on one more click.
fn clean_row(ui: &Ui, d: &Data, v: &mut View, items: &[crate::model::CleanItem], k: usize) {
    let it = &items[k];
    // Paths in names and explanations give up their middle, so no row is wider than the window.
    let name = clip_words(if it.name.is_empty() { &it.id } else { &it.name }, 30);
    let short_full = if it.summary.is_empty() { first_sentence(&it.detail) } else { it.summary.as_str() };
    let short = clip_words(short_full, 34);
    let key = format!("clean:{}", it.id);
    let narrow = ui.viewport().0 < NARROW_BELOW;
    let mut open = false;
    ui.row(L::new().w(FILL).pad_left(12.0).gap(2.0).align(Align::Center), |ui| {
        if it.info {
            // Big, but not safe to offer: no box, and Clean selected never sends it.
            v.clean_tick[k] = false;
            ui.gap(22.0);
        } else {
            ui.column(L::new().w(px(22.0)), |ui| {
                ui.checkbox("##tick", &mut v.clean_tick[k], None);
                ui.tooltip("Tick it to clean it");
            });
        }
        ui.column(L::new().w(FILL), |ui| {
            let (apps, folds) = (&mut v.apps, &mut v.folds);
            let size = match (it.bytes, it.holds) {
                (Some(b), _) => human(b),
                (None, Some(h)) => format!("up to {}", human(h)),
                _ => "size unknown".into(),
            };
            let when = it.modified.map(|m| format!("  ·  changed {}", ago(m))).unwrap_or_default();
            open = crate::rows::fold(
                ui,
                folds,
                &key,
                &name,
                &format!("{short}{when}"),
                |ui| clean_sign(ui, d, apps, it, 36.0),
                |ui| {
                    if !it.status.is_empty() && !narrow {
                        ui.badge(&it.status, None, ControlSize::Sm, status_tone(&it.status_tone));
                    }
                    if it.root {
                        ui.icon(icon::LOCK, 13.0, color::TEXT_MUTED);
                    }
                    ui.row(L::new().w(px(112.0)).justify(Justify::End), |ui| size_text(ui, &size));
                },
            );
        });
    });
    if !open {
        return;
    }
    let plain = [
        ("Advice", &it.advice, icon::CIRCLE_CHECK),
        ("From", &it.origin, icon::INFO),
        ("You lose", &it.lose, icon::TRIANGLE_ALERT),
        ("Get it back", &it.back, icon::REFRESH_CW),
    ];
    let has_plain = plain.iter().any(|(_, t, _)| !t.is_empty());
    ui.column(L::new().w(FILL).pad_left(98.0).pad_right(20.0).pad_top(2.0).pad_bottom(14.0).gap(8.0), |ui| {
        if narrow && !it.status.is_empty() {
            ui.badge(&it.status, None, ControlSize::Sm, status_tone(&it.status_tone));
        }
        for (label, text, glyph) in plain.iter().filter(|(_, t, _)| !t.is_empty()) {
            ui.row(L::new().w(FILL).gap(10.0).align(Align::Start), |ui| {
                ui.column(L::new().pad_top(2.0), |ui| ui.icon(*glyph, 13.0, color::TEXT_MUTED));
                ui.column(L::new().w(px(84.0)), |ui| ui.text(label, T::new().size(12.5).color(color::TEXT_MUTED)));
                ui.column(L::new().w(FILL), |ui| ui.text(&clip_words(text, 44), T::new().size(12.5)));
            });
        }
        let tech = format!("{key}#tech");
        let shown = v.folds.is_open(&tech);
        if has_plain
            && !it.detail.is_empty()
            && ui.button(
                if shown { "Hide technical details" } else { "Technical details" },
                B::new().variant(Variant::Link).sm(),
            )
        {
            v.folds.flip(&tech);
        }
        if shown || !has_plain {
            muted(ui, &clip_words(&it.detail, 48), 12.5);
        }
    });
}

fn status_tone(t: &str) -> Tone {
    match t {
        "ok" => Tone::Success,
        "warn" => Tone::Warning,
        "info" => Tone::Info,
        _ => Tone::Neutral,
    }
}

/// The rows of one kind (Safe, Look first, ...) under a line that names it, says what it means and sums it.
fn clean_group(ui: &Ui, d: &Data, v: &mut View, items: &[crate::model::CleanItem], rows: &[usize]) {
    let Some(&first) = rows.first() else { return };
    let (word, glyph, tone) = verdict(&items[first]);
    let means = match word {
        "Safe" => "Comes back by itself, or an old version you no longer need.",
        "Look first" => "It may hold something you want. Open a row to read about it.",
        "Can't undo" => "Gone for good once cleaned.",
        _ => "Big, but Penjing does not clean it.",
    };
    let edge = v.edge;
    panel(ui, edge, |ui| {
        ui.row(L::new().w(FILL).pad_x(20.0).pad_top(14.0).pad_bottom(6.0).gap(10.0).align(Align::Center), |ui| {
            ui.badge(word, glyph, ControlSize::Md, tone);
            ui.column(L::new().w(FILL), |ui| muted(ui, means, 12.5));
            size_text(ui, &human(rows.iter().filter_map(|&k| items[k].bytes).sum()));
        });
        ui.column(L::new().w(FILL).pad_right(8.0).pad_bottom(8.0), |ui| {
            for &k in rows {
                ui.id_scope(k, |ui| clean_row(ui, d, v, items, k));
            }
        });
    });
}

// ---- Projects -----------------------------------------------------------------------------------------------

/// Who uses an environment, in words: "Used by vogi, sprachvogel-ml and a Jupyter kernel".
pub fn users_text(e: &crate::model::EnvRow) -> String {
    let mut who: Vec<String> = e.used_by.iter().map(|p| base_name(p).to_string()).collect();
    who.extend(e.users.iter().cloned());
    match who.len() {
        0 => "No link found: no project file, script, kernel or service names it.".into(),
        1 => format!("Used by {}", who[0]),
        n if n <= 4 => format!("Used by {} and {}", who[..n - 1].join(", "), who[n - 1]),
        n => format!("Used by {}, {} and {} more", who[0], who[1], n - 2),
    }
}

pub fn projects(ui: &Ui, d: &Data, v: &mut View) {
    let edge = v.edge;
    if d.projects.data.is_none() && !d.projects.busy() && d.projects.err.is_empty() {
        v.read(ReadKind::Projects);
    }
    ui.row(L::new().w(FILL).gap(10.0).align(Align::Center), |ui| {
        title_block(
            ui,
            "Projects",
            "Your projects and the environments they use, both ways. Penjing only reads files here.",
        );
        if refresh(ui, "Look again", d.projects.busy(), false) {
            v.read(ReadKind::Projects);
        }
    });
    let Some(pm) = &d.projects.data else {
        if !d.projects.err.is_empty() {
            ui.alert("Could not map the projects", &d.projects.err, Tone::Danger);
        } else {
            skeletons(ui, edge, 5, |k| if k % 2 == 1 { 55.0 } else { 80.0 });
        }
        return;
    };
    search_field(ui, v.find, "projects", &mut v.projects_search, "Search projects and environments");
    let q = v.projects_search.text();
    use crate::rows::{fold, inside, legend, letters, split_bar, tile};
    let mut projs: Vec<&crate::model::Project> = pm
        .projects
        .iter()
        .filter(|p| {
            found(&q, &[&p.name, &p.path, &p.envs.iter().map(|e| e.label.as_str()).collect::<Vec<_>>().join(" ")])
        })
        .collect();
    let weight = |p: &crate::model::Project| p.envs.iter().filter_map(|e| e.bytes).sum::<f64>();
    let biggest = projs.iter().map(|p| weight(p)).fold(1.0, f64::max);
    projs.sort_by(|a, b| b.modified.unwrap_or(0.0).total_cmp(&a.modified.unwrap_or(0.0)));
    let all = v.folds.is_open("projects:all") || !q.trim().is_empty();
    let shown = if all { projs.len() } else { projs.len().min(PROJECTS_SHOWN) };
    panel(ui, edge, |ui| {
        ui.column(L::new().w(FILL).pad_x(20.0).pad_top(18.0).pad_bottom(8.0), |ui| {
            let local = pm.projects.iter().filter(|p| !p.remote).count();
            let only = if local > 0 {
                format!(" {local} {} only on this computer.", if local == 1 { "exists" } else { "exist" })
            } else {
                String::new()
            };
            card_title(
                ui,
                "Projects",
                &format!("{} git repositories in your home folder, newest change first.{only}", pm.projects.len()),
            );
        });
        if projs.is_empty() {
            ui.column(L::new().pad(20.0), |ui| ui.text("Nothing matches.", T::new().color(color::TEXT_SECONDARY)));
        }
        ui.column(L::new().w(FILL).pad_x(8.0).gap(2.0), |ui| {
            for p in &projs[..shown] {
                // Its languages, each once: "Python, Node".
                let mut langs: Vec<(&str, &str, Color)> = vec![];
                for e in &p.envs {
                    let l = lang(&e.kind, &e.label);
                    if !langs.iter().any(|x| x.1 == l.1) {
                        langs.push(l);
                    }
                }
                let mut sub = p.modified.map(|m| format!("Changed {}", ago(m))).unwrap_or_default();
                if !langs.is_empty() {
                    sub = format!("{sub}  ·  {}", langs.iter().map(|l| l.1).collect::<Vec<_>>().join(", "));
                }
                let bytes = weight(p);
                let key = format!("project:{}", p.path);
                let open = fold(
                    ui,
                    &mut v.folds,
                    &key,
                    &clip_words(&p.name, 36),
                    &sub,
                    |ui| match langs.first() {
                        Some((ab, _, c)) => letters(ui, ab, *c, 38.0),
                        None => tile(ui, icon::FOLDER, crate::rows::SLATE, 38.0),
                    },
                    |ui| {
                        if !p.remote {
                            ui.badge("Only here", None, ControlSize::Sm, Tone::Warning);
                        }
                        ui.column(L::new().w(px(96.0)).gap(6.0).align(Align::End), |ui| {
                            if bytes > 0.0 {
                                size_text(ui, &human(bytes));
                                split_bar(
                                    ui,
                                    &format!("{key}-meter"),
                                    &[(bytes, langs.first().map_or(crate::rows::BLUE, |l| l.2))],
                                    biggest,
                                    5.0,
                                );
                            }
                        });
                    },
                );
                if !open {
                    continue;
                }
                inside(ui, &key, |ui| {
                    let sized: Vec<(&str, f64, Color)> = p
                        .envs
                        .iter()
                        .filter_map(|e| {
                            Some((e.label.as_str(), e.bytes.filter(|b| *b > 0.0)?, lang(&e.kind, &e.label).2))
                        })
                        .take(5)
                        .collect();
                    if sized.len() > 1 {
                        ui.column(L::new().w(FILL).pad_y(6.0).gap(10.0), |ui| {
                            split_bar(
                                ui,
                                &format!("{key}-parts"),
                                &sized.iter().map(|(_, b, c)| (*b, *c)).collect::<Vec<_>>(),
                                bytes,
                                8.0,
                            );
                            legend(ui, &sized);
                        });
                    }
                    if !p.remote {
                        muted(ui, "Only on this computer: it has no copy on a server such as GitHub.", 12.5);
                    }
                    if p.envs.is_empty() {
                        muted(
                            ui,
                            "No environment found in its files: nothing was installed for it, or it needs nothing.",
                            12.5,
                        );
                    }
                    for e in &p.envs {
                        let (ab, _, c) = lang(&e.kind, &e.label);
                        ui.row(L::new().w(FILL).pad_y(6.0).gap(12.0).align(Align::Center), |ui| {
                            letters(ui, ab, c, 30.0);
                            let n = e.packages.map(|n| format!("{n:.0} packages")).unwrap_or_default();
                            row_text(ui, &clip_words(&e.label, 40), Some(&n));
                            if let Some(b) = e.bytes {
                                size_text(ui, &human(b));
                            }
                        });
                    }
                    ui.row(L::new().w(FILL).pad_top(4.0).gap(10.0).align(Align::Center), |ui| {
                        if ui.button("Open folder", B::new().sm().icon(icon::FOLDER_OPEN)) {
                            v.q.push(Cmd::OpenFolder(p.path.clone()));
                        }
                        muted(ui, &clip_middle(&tilde(&p.path, &home_dir()), 48), 12.0);
                    });
                });
            }
        });
        if shown < projs.len() {
            ui.row(L::new().w(FILL).pad_x(20.0).pad_y(10.0), |ui| {
                if ui.button(&format!("Show all {}", projs.len()), B::new().sm()) {
                    v.folds.flip("projects:all");
                }
            });
        }
        ui.gap(8.0);
    });

    let envs: Vec<&crate::model::EnvRow> = pm
        .environments
        .iter()
        .filter(|e| found(&q, &[&e.label, &e.path, &e.used_by.join(" "), &e.users.join(" ")]))
        .collect();
    if envs.is_empty() {
        return;
    }
    let biggest = envs.iter().filter_map(|e| e.bytes).fold(1.0, f64::max);
    panel(ui, edge, |ui| {
        ui.column(L::new().w(FILL).pad_x(20.0).pad_top(18.0).pad_bottom(8.0), |ui| {
            card_title(ui, "Shared by your projects", "Languages and tools installed once and used by many. \"No link found\" is not the same as unused: a script may still pick it when it runs.");
        });
        ui.column(L::new().w(FILL).pad_x(8.0).pad_bottom(8.0).gap(2.0), |ui| {
            for e in &envs {
                let (ab, _, c) = lang(&e.kind, &e.label);
                let n = e.used_by.len() + e.users.len();
                let key = format!("env:{}", e.id);
                let open = fold(
                    ui,
                    &mut v.folds,
                    &key,
                    &clip_words(&e.label, 40),
                    &clip_words(&users_text(e), 40),
                    |ui| letters(ui, ab, c, 38.0),
                    |ui| {
                        if e.default {
                            ui.badge("Default", None, ControlSize::Sm, Tone::Info);
                        } else if n == 0 {
                            ui.badge("No link found", None, ControlSize::Sm, Tone::Warning);
                        } else {
                            ui.badge("In use", None, ControlSize::Sm, Tone::Success);
                        }
                        ui.column(L::new().w(px(84.0)).gap(6.0).align(Align::End), |ui| {
                            if let Some(b) = e.bytes {
                                size_text(ui, &human(b));
                                split_bar(ui, &format!("{key}-meter"), &[(b, c)], biggest, 5.0);
                            }
                        });
                    },
                );
                if !open {
                    continue;
                }
                inside(ui, &key, |ui| {
                    for (path, project) in e.used_by.iter().map(|p| (p, true)).chain(e.users.iter().map(|p| (p, false)))
                    {
                        ui.row(L::new().w(FILL).pad_y(4.0).gap(10.0).align(Align::Center), |ui| {
                            ui.icon(
                                if project { icon::FOLDER } else { icon::SQUARE_TERMINAL },
                                15.0,
                                color::TEXT_MUTED,
                            );
                            ui.text(&clip_middle(&tilde(path, &home_dir()), 60), T::new().size(13.0));
                        });
                    }
                    if n == 0 {
                        muted(ui, "No project file, script, kernel or service names it.", 12.5);
                    }
                    if let Some(c) = &e.comes_back {
                        muted(ui, "If you remove it, this brings it back:", 12.5);
                        command_line(ui, &format!("{key}-back"), c);
                    }
                    muted(ui, &clip_middle(&tilde(&e.path, &home_dir()), 60), 12.0);
                });
            }
        });
    });
}

/// Projects shown before "Show all": a home folder can hold hundreds.
const PROJECTS_SHOWN: usize = 20;

/// A language or tool by its kind: two letters, its name, its colour.
pub fn lang(kind: &str, label: &str) -> (&'static str, &'static str, Color) {
    use crate::cui::rgb;
    let l = label.to_lowercase();
    match kind {
        "python" | "venv" | "uv" | "pyenv" => ("Py", "Python", rgb(0x4b8bd0)),
        "conda" => ("Co", "Conda", rgb(0x43b02a)),
        "node" => ("JS", "Node", rgb(0x5fa04e)),
        "rust" => ("Rs", "Rust", rgb(0xd9794a)),
        "compose" | "image" | "container" | "devcontainer" => ("Im", "Containers", crate::rows::BLUE),
        _ if l.contains("python") => ("Py", "Python", rgb(0x4b8bd0)),
        _ if l.contains("node") => ("JS", "Node", rgb(0x5fa04e)),
        _ if l.contains("rust") => ("Rs", "Rust", rgb(0xd9794a)),
        _ => ("..", "Other tools", crate::rows::SLATE),
    }
}

// ---- Memory -------------------------------------------------------------------------------------------------

pub fn memory(ui: &Ui, d: &Data, v: &mut View) {
    let edge = v.edge;
    let res = d.care.data.as_ref().and_then(|c| c.result("memory"));
    ui.row(L::new().w(FILL).gap(10.0).align(Align::Center), |ui| {
        title_block(ui, "Memory", "What your apps hold in memory right now. Stopping one frees it at once.");
        if refresh(ui, "Look again", d.care.busy(), false) {
            v.read(ReadKind::Care);
        }
    });
    let (used, total) = match memory_from_plugin(d) {
        Some((u, t, unit)) => {
            let m = match unit.as_str() {
                "GB" => 1073741824.0,
                "MB" => 1048576.0,
                "KB" => 1024.0,
                _ => 1.0,
            };
            (u * m, t * m)
        }
        None => (d.mem_used, d.mem_total),
    };
    glass(ui, edge, L::new().w(FILL).pad(20.0).gap(14.0), |ui| {
        use crate::rows::{BLUE, TEAL, VIOLET, legend, split_bar};
        let apps: f64 = res.map_or(0.0, |r| r.items.iter().map(|i| i.bytes).sum::<f64>()).min(used);
        let free = crate::cui::alpha_of(ui.token_color(crate::cui::Token::TextMuted), 0.45);
        usage_bar_head(ui, "In use", used, total);
        let full = total > 0.0 && used / total > 0.9;
        let parts = [
            ("Your apps", apps, if full { crate::rows::ROSE } else { TEAL }),
            ("The system and small apps", used - apps, if full { VIOLET } else { BLUE }),
        ];
        split_bar(ui, "memory", &parts.map(|(_, b, c)| (b, c)), total, 12.0);
        legend(ui, &[parts[0], parts[1], ("Free", (total - used).max(0.0), free)]);
    });
    if d.care.data.is_none() {
        skeletons(ui, edge, 4, |_| 80.0);
        return;
    }
    let Some(res) = res else {
        glass(ui, edge, L::new().w(FILL).pad(32.0), |ui| {
            ui.empty_state("Not available here", icon::ACTIVITY, "The memory plugin did not answer.", None);
        });
        return;
    };
    let max = res.items.iter().map(|i| i.bytes).fold(1.0, f64::max);
    panel(ui, edge, |ui| {
        ui.column(L::new().w(FILL).pad_x(20.0).pad_top(18.0).pad_bottom(8.0), |ui| {
            card_title(ui, "Your apps", "Biggest first, over 20 MB. Stop closes an app at once, without saving.");
        });
        if res.items.is_empty() {
            ui.column(L::new().pad(20.0), |ui| {
                ui.text("No app uses more than 20 MB.", T::new().color(color::TEXT_SECONDARY));
            });
        }
        for (k, it) in res.items.iter().enumerate() {
            let name = if it.name.is_empty() { &it.id } else { &it.name };
            let sign = match it.id.split(':').next() {
                Some("tab") => (icon::SQUARE_TERMINAL, crate::rows::SLATE),
                Some("svc") => (icon::SETTINGS, crate::rows::BLUE),
                _ => (icon::PACKAGE, crate::rows::SLATE),
            };
            ui.id_scope(k, |ui| {
                ui.row(L::new().w(FILL).pad_x(20.0).pad_y(10.0).gap(14.0).align(Align::Center), |ui| {
                    crate::rows::icon_or_tile(ui, &mut v.apps, it.icon.as_deref(), sign, 38.0);
                    row_text(ui, &clip_words(name, 36), Some(&it.detail));
                    ui.column(L::new().w(px(120.0)).gap(6.0).align(Align::End), |ui| {
                        size_text(ui, &human(it.bytes));
                        crate::rows::split_bar(ui, "meter", &[(it.bytes, crate::rows::TEAL)], max, 5.0);
                    });
                    if it.stop {
                        let busy = d.act_running(Act::Stop, Some(&it.id));
                        if ui.button("Stop", B::new().sm().loading(busy)) && !busy && safe_arg(&it.id) {
                            v.ask(Confirm::Stop { id: it.id.clone(), name: name.clone() }, ask::stop(name));
                        }
                    }
                });
            });
        }
        ui.gap(8.0);
    });
}

// ---- Startup ------------------------------------------------------------------------------------------------

pub fn startup(ui: &Ui, d: &Data, v: &mut View) {
    let edge = v.edge;
    let res = d.care.data.as_ref().and_then(|c| c.result("startup"));
    let settings = res.map_or(&[][..], |r| r.settings.as_slice());
    v.startup_on.resize(settings.len(), false);
    ui.row(L::new().w(FILL).gap(10.0).align(Align::Center), |ui| {
        let on = v.startup_on.iter().filter(|b| **b).count();
        let sub = if d.care.data.is_some() {
            format!("{on} of {} start when you log in.", settings.len())
        } else {
            "What starts when you log in.".into()
        };
        title_block(ui, "Startup", &sub);
        if refresh(ui, "Look again", d.care.busy(), false) {
            v.read(ReadKind::Care);
        }
    });
    if d.care.data.is_none() {
        skeletons(ui, edge, 5, |_| 75.0);
        return;
    }
    if settings.is_empty() {
        panel(ui, edge, |ui| {
            let note = res.and_then(|r| r.note.as_deref()).unwrap_or("Nothing starts at login.");
            ui.column(L::new().pad(20.0), |ui| ui.text(note, T::new().color(color::TEXT_SECONDARY)));
        });
        return;
    }
    let job = |s: &crate::model::Setting| s.id.starts_with("job:");
    for (title, desc, jobs) in [
        ("Apps that open", "Off keeps the app installed: it just no longer opens when you log in.", false),
        ("Work in the background", "Off stops it now, and it stays off until you turn it on again.", true),
    ] {
        let rows: Vec<usize> = (0..settings.len()).filter(|&k| job(&settings[k]) == jobs).collect();
        if rows.is_empty() {
            continue;
        }
        panel(ui, edge, |ui| {
            ui.column(L::new().w(FILL).pad_x(20.0).pad_top(18.0).pad_bottom(8.0), |ui| card_title(ui, title, desc));
            for k in rows {
                let s = &settings[k];
                let (sub, sign) = startup_sub(s);
                ui.id_scope(k, |ui| {
                    ui.row(L::new().w(FILL).pad_x(20.0).pad_y(10.0).gap(14.0).align(Align::Center), |ui| {
                        crate::rows::icon_or_tile(ui, &mut v.apps, s.icon.as_deref(), sign, 38.0);
                        row_text_wrapped(
                            ui,
                            &clip_words(if s.name.is_empty() { &s.id } else { &s.name }, 40),
                            &clip_words(&sub, 44),
                        );
                        let busy = d.act_running(Act::Set, Some(&s.id));
                        if ui.switch("##on", &mut v.startup_on[k], busy) {
                            if safe_arg(&s.id) {
                                let val = if v.startup_on[k] { "on" } else { "off" };
                                v.set_value(&s.id, val);
                            } else {
                                v.startup_on[k] = !v.startup_on[k];
                            }
                        }
                    });
                });
            }
            ui.gap(8.0);
        });
    }
}

/// What a startup row does, in plain words, and its sign. The plugin's note names the command or the unit.
pub fn startup_sub(s: &crate::model::Setting) -> (String, (Icon, Color)) {
    use crate::rows::{AMBER, BLUE, SLATE};
    let Some(unit) = s.id.strip_prefix("job:") else {
        // "Command: /usr/bin/slack --startup": the program is enough.
        let t = match s.note.split_once("Command: ") {
            Some((before, c)) => {
                let prog = base_name(c.split_whitespace().next().unwrap_or("").trim_end_matches(')')).to_string();
                let before = before.trim().trim_end_matches('(').trim();
                if before.is_empty() { format!("Starts {prog}") } else { format!("{before}  ·  starts {prog}") }
            }
            None => s.note.clone(),
        };
        return (t, (icon::ROCKET, SLATE));
    };
    if unit.ends_with(".timer") {
        (format!("Runs at set times  ·  {unit}"), (icon::CLOCK, AMBER))
    } else {
        (format!("Runs all the time  ·  {unit}"), (icon::SETTINGS, BLUE))
    }
}

// ---- Battery ------------------------------------------------------------------------------------------------

pub fn battery(ui: &Ui, d: &Data, v: &mut View) {
    let edge = v.edge;
    let care = d.care.data.as_ref();
    let prof = care.and_then(|c| c.setting("power", "profile"));
    let lim = care.and_then(|c| c.setting("battery", "charge-limit"));
    ui.row(L::new().w(FILL).gap(10.0).align(Align::Center), |ui| {
        title_block(ui, "Battery", "How this laptop uses power, and where charging stops.");
    });
    if care.is_none() {
        skeletons(ui, edge, 3, |_| 70.0);
        return;
    }
    if let Some(p) = prof
        && !p.options.is_empty()
    {
        glass(ui, edge, L::new().w(FILL).pad(20.0).gap(16.0), |ui| {
            card_title(ui, "Power mode", &p.note);
            let names: Vec<&str> = p.options.iter().map(|o| power_label(o)).collect();
            let icons: Vec<Icon> = p
                .options
                .iter()
                .map(|o| match o.as_str() {
                    "power-saver" => icon::BATTERY,
                    "performance" => icon::ZAP,
                    _ => icon::ACTIVITY,
                })
                .collect();
            let id = if p.id.is_empty() { "profile" } else { p.id.as_str() };
            let busy = d.act_running(Act::Set, Some(id));
            let before = v.power_idx;
            if ui.segmented("power", &names, Some(&icons), &mut v.power_idx, true) {
                match p.options.get(v.power_idx) {
                    // While a change is on its way, the control stays where it was: it shows what is being set.
                    _ if busy => v.power_idx = before,
                    Some(val) if safe_arg(id) && safe_arg(val) => v.set_value(id, val),
                    _ => v.power_idx = before,
                }
            }
        });
    }
    if let Some(l) = lim {
        let (min, max, step) =
            (l.min.unwrap_or(0.0) as f32, l.max.unwrap_or(100.0) as f32, l.step.unwrap_or(1.0) as f32);
        let busy = d.act_running(Act::Set, Some("charge-limit"));
        let warnings = care.and_then(|c| c.result("battery")).map_or(&[][..], |r| r.warnings.as_slice());
        glass(ui, edge, L::new().w(FILL).pad(20.0).gap(16.0), |ui| {
            ui.row(L::new().w(FILL).gap(16.0).align(Align::Start), |ui| {
                card_title(ui, "Charge limit", &l.note);
                let shown = if l.locked.is_empty() { v.charge } else { l.value_num().unwrap_or(0.0) as f32 };
                ui.text(
                    &format!("{:.0}{}", shown, l.unit),
                    T::new().font(Font::DISPLAY).size(34.0).tabular(true).color(color::ACCENT),
                );
            });
            // Two tools that both set the limit take turns: whichever wrote last wins. Say so, never fight them.
            for (i, w) in warnings.iter().enumerate() {
                ui.id_scope(i, |ui| ui.alert(&w.title, &w.detail, Tone::Warning));
            }
            // The system's own setting is on: it sets the limit, so Penjing shows it and offers no slider.
            if !l.locked.is_empty() {
                ui.alert("Set by your system", &l.locked, Tone::Info);
                return;
            }
            ui.row(L::new().w(FILL).gap(16.0).align(Align::Center), |ui| {
                ui.column(L::new().w(FILL), |ui| {
                    ui.slider("Stop charging at", &mut v.charge, min, max, step, "%.0f%%");
                });
                let same = (v.charge - v.charge_now).abs() < 0.5;
                let label = if busy { "Waiting for the password" } else { "Apply" };
                if ui.button(label, B::new().variant(Variant::Primary).sm().disabled(!busy && same).loading(busy))
                    && !busy
                {
                    let value = format!("{:.0}", v.charge);
                    v.ask(Confirm::ChargeLimit { value: value.clone() }, ask::charge_limit(&value, &l.unit, max));
                }
            });
        });
    }
    if prof.is_none() && lim.is_none() {
        glass(ui, edge, L::new().w(FILL).pad(32.0), |ui| {
            let note = care
                .and_then(|c| c.result("battery"))
                .and_then(|r| r.note.as_deref())
                .unwrap_or("This laptop offers no power mode or charge limit.");
            ui.empty_state("Nothing to set here", icon::BATTERY, note, None);
        });
    }
}

// ---- Backup -------------------------------------------------------------------------------------------------

// ---- Health -------------------------------------------------------------------------------------------------

/// A title and a quieter text under it that wraps (a detail of a few sentences).
fn row_text_wrapped(ui: &Ui, title: &str, detail: &str) {
    ui.column(L::new().w(FILL).gap(3.0), |ui| {
        ui.text(title, T::new().font(Font::MEDIUM));
        if !detail.is_empty() {
            secondary(ui, detail);
        }
    });
}

/// One check: its mark, name and what was found. `green`: whether "ok" may be drawn as a green tick (Health); the
/// backup check draws it plainly, as "nothing found where it looked" is not "safe".
fn check_rows(ui: &Ui, edge: Color, rows: &[CheckRow], green: bool) {
    panel(ui, edge, |ui| {
        for (k, c) in rows.iter().enumerate() {
            ui.id_scope(k, |ui| {
                if k > 0 {
                    row_sep(ui);
                }
                ui.row(L::new().w(FILL).pad_x(20.0).pad_y(14.0).gap(12.0).align(Align::Start), |ui| {
                    let (i, col) = match c.level() {
                        "ok" if green => (icon::CIRCLE_CHECK, color::SUCCESS),
                        "ok" => (icon::CHECK, color::TEXT_MUTED),
                        "warn" => (icon::TRIANGLE_ALERT, color::WARNING),
                        "bad" => (icon::CIRCLE_ALERT, color::DANGER),
                        _ => (icon::CIRCLE_HELP, color::TEXT_MUTED),
                    };
                    ui.column(L::new().pad_top(2.0), |ui| ui.icon(i, 16.0, col));
                    row_text_wrapped(ui, if c.name.is_empty() { &c.id } else { &c.name }, &clip_words(&c.detail, 48));
                });
            });
        }
    });
}

/// A checks plugin's answer, its error, or skeletons while it runs.
fn checks_card(ui: &Ui, d: &Data, edge: Color, plugin: &str, green: bool) {
    let data = d.checks.data.as_ref();
    match (data.and_then(|c| c.result(plugin)), data.and_then(|c| c.plugin(plugin))) {
        (Some(r), _) if !r.checks.is_empty() => check_rows(ui, edge, &r.checks, green),
        (_, Some(p)) if p.error.is_some() => {
            ui.alert("Could not look", p.error.as_deref().unwrap_or(""), Tone::Danger);
        }
        _ if d.checks.busy() || data.is_none() && d.checks.err.is_empty() => {
            skeletons(ui, edge, 4, |k| if k % 2 == 1 { 55.0 } else { 80.0 });
        }
        _ if !d.checks.err.is_empty() => ui.alert("Could not look", &d.checks.err, Tone::Danger),
        _ => muted(ui, "This check is not installed or is switched off (Preferences > Sources).", 12.5),
    }
}

pub fn health(ui: &Ui, d: &Data, v: &mut View) {
    let edge = v.edge;
    let desc = d.checks.data.as_ref().and_then(|c| c.result("health")).and_then(|r| r.description.clone());
    ui.row(L::new().w(FILL).gap(10.0).align(Align::Center), |ui| {
        title_block(
            ui,
            "Health",
            desc.as_deref().unwrap_or("A few read-only checks. Nothing here changes the system."),
        );
        if refresh(ui, "Look again", d.checks.busy(), false) {
            v.read(ReadKind::Checks);
        }
    });
    checks_card(ui, d, edge, "health", true);
}

pub fn command_line(ui: &Ui, id: &str, cmd: &str) {
    let l = L::new()
        .w(FILL)
        .gap(8.0)
        .pad_left(14.0)
        .pad_right(6.0)
        .pad_y(6.0)
        .radius(10.0)
        .bg(color::SURFACE_MUTED)
        .align(Align::Center);
    ui.row(l, |ui| {
        ui.text("$", T::new().font(Font::MONO).size(12.5).color(color::TEXT_MUTED));
        ui.text(cmd, T::new().font(Font::MONO).size(12.5).width(FILL));
        ui.copy_button(id, cmd);
    });
}

pub fn backup(ui: &Ui, d: &Data, v: &mut View) {
    let edge = v.edge;
    let busy = d.act_running(Act::Save, None);
    ui.row(L::new().w(FILL).gap(10.0).align(Align::Center), |ui| {
        title_block(ui, "Backup", "Record what is installed in one file, to set up a new laptop the same way.");
    });
    let shown = tilde(&d.backup_path, &home_dir());
    glass(ui, edge, L::new().w(FILL).pad(20.0).gap(18.0), |ui| {
        ui.row(L::new().w(FILL).gap(16.0).align(Align::Center), |ui| {
            let l = L::new().w(px(44.0)).h(px(44.0)).radius(12.0).bg(color::ACCENT_SUBTLE).align(Align::Center).justify(Justify::Center);
            ui.boxed(Dir::Stack, l, |ui| ui.icon(icon::ARCHIVE, 20.0, color::ACCENT));
            ui.column(L::new().w(FILL).gap(3.0), |ui| {
                ui.text("Setup snapshot", T::new().font(Font::MEDIUM).size(15.0));
                secondary(ui, "System packages, Flatpaks, Snaps, developer tools, every app Penjing updates, GNOME extensions and extra repositories (their addresses only). Not your files, logins or settings.");
            });
            if ui.button(if busy { "Saving" } else { "Save snapshot" }, B::new().variant(Variant::Primary).icon(icon::SAVE).loading(busy)) && !busy {
                v.act(Act::Save, "", "", argv(&["setup", "save"]));
            }
        });
        ui.separator();
        ui.row(L::new().w(FILL).gap(24.0), |ui| {
            ui.column(L::new().gap(3.0), |ui| {
                muted(ui, "Last saved", 12.0);
                let when = d.backup_time.map_or_else(
                    || "Never".to_string(),
                    |t| format!("{} at {}", date(t as f64), crate::util::clock(t as f64)),
                );
                ui.text(&when, T::new().font(Font::MEDIUM));
            });
            ui.column(L::new().w(FILL).gap(3.0), |ui| {
                muted(ui, "Where", 12.0);
                ui.text(&shown, T::new().font(Font::MONO).size(12.5));
            });
        });
        if !d.backup_msg.is_empty() {
            ui.text(&d.backup_msg, T::new().size(12.0).color(color::TEXT_SECONDARY));
        }
    });
    let res = d.checks.data.as_ref().and_then(|c| c.result("backup-check"));
    ui.row(L::new().w(FILL).gap(10.0).pad_top(6.0).align(Align::Center), |ui| {
        card_title(
            ui,
            res.and_then(|r| r.group.as_deref()).unwrap_or("What else is backed up"),
            res.and_then(|r| r.description.as_deref())
                .unwrap_or("Backup tools, and what in your home folder exists nowhere else."),
        );
        if refresh(ui, "Look again", d.checks.busy(), false) {
            v.read(ReadKind::Checks);
        }
    });
    checks_card(ui, d, edge, "backup-check", false);
    glass(ui, edge, L::new().w(FILL).pad(20.0).gap(12.0), |ui| {
        card_title(
            ui,
            "Restore on a new laptop",
            "Restoring stays on the command line. Look at what it would do first, then run it without --dry-run.",
        );
        ui.gap(2.0);
        let quoted = shell_quote(&shown);
        command_line(ui, "copy-dry", &format!("penjing setup restore {quoted} --dry-run"));
        command_line(ui, "copy-real", &format!("penjing setup restore {quoted}"));
        muted(
            ui,
            "A snapshot can name any package and app: restore your own snapshots, not one from someone else.",
            12.0,
        );
    });
}

/// A path for a command line to copy: as it is when it is plain, otherwise in single quotes, so that pasting it
/// runs exactly the command shown (`~/` stays outside the quotes, so the shell still expands it).
pub fn shell_quote(p: &str) -> String {
    let plain = |s: &str| s.chars().all(|c| c.is_ascii_alphanumeric() || "/._-+,:@%".contains(c));
    let (head, rest) = if let Some(r) = p.strip_prefix("~/") { ("~/", r) } else { ("", p) };
    if plain(rest) && !rest.starts_with('-') {
        return p.to_string();
    }
    format!("{head}'{}'", rest.replace('\'', "'\\''"))
}

#[cfg(test)]
mod tests {
    use super::shell_quote;

    #[test]
    fn the_cleanup_line_never_adds_safe_and_look_first_together() {
        let gb = 1024.0 * 1024.0 * 1024.0;
        let s = super::clean_sub(0.84 * gb, 38.4 * gb);
        assert!(s.starts_with("About ") && s.contains("is safe to clean."), "{s}");
        assert!(s.contains("37.6 GB more is yours to look at first"), "{s}");
        assert!(!s.contains("38.4"), "{s}");
        assert_eq!(
            super::clean_sub(0.0, 0.0),
            "Nothing safe to clean right now. Nothing is removed until you press Clean."
        );
    }

    #[test]
    fn a_recent_prune_is_not_ticked_and_not_counted_as_safe() {
        let c: crate::model::Clean = serde_json::from_str(
            r#"{"items":[{"id":"uv-cache","bytes":null,"holds":300},{"id":"pkg","bytes":100},{"id":"pnpm","bytes":50,"cleaned_at":5}]}"#,
        )
        .unwrap();
        let ticks: Vec<bool> = c.items.iter().map(crate::model::CleanItem::ticked_at_first).collect();
        assert_eq!(ticks, [true, true, false]);
        assert_eq!(c.safe_bytes(), 100.0);
    }

    #[test]
    fn each_row_gets_the_colour_of_what_it_is() {
        use crate::model::CleanItem;
        let it = |info, permanent, default| CleanItem { info, permanent, default, ..CleanItem::default() };
        assert_eq!(super::verdict(&it(true, true, Some(false))).0, "Information only");
        assert_eq!(super::verdict(&it(false, true, Some(false))).0, "Can't undo");
        assert_eq!(super::verdict(&it(false, false, None)).0, "Safe");
        assert_eq!(super::verdict(&it(false, false, Some(false))).0, "Look first");
    }

    #[test]
    fn quoting() {
        assert_eq!(shell_quote("~/.config/penjing/setup.toml"), "~/.config/penjing/setup.toml");
        assert_eq!(shell_quote("~/my files/setup.toml"), "~/'my files/setup.toml'");
        assert_eq!(shell_quote("/tmp/a'b;rm x"), "'/tmp/a'\\''b;rm x'");
        assert_eq!(shell_quote("/x/$(id)"), "'/x/$(id)'");
    }
}
