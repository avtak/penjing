//! The eight sections. Drawing reads `Data`, keeps its own state in
//! `View`, and queues what it wants done (`View::job`, `View::act`, `View::read`, ...).

use crate::cui::{Align, B, Color, ControlSize, Dir, Elevation, FILL, Font, Icon, Justify, L, SpinnerStyle, T, TextAlign, Tone, Ui,
    Variant, color, icon, pct, px};
use crate::model::{CheckRow, FileEntry, Folder};
use crate::util::{ago, base_name, clip_middle, clip_words, date, dir_name, found, home_dir, human, safe_arg, tilde};
use crate::{Act, Cmd, Confirm, Data, ReadKind, View, add, argv, ask, memory_from_plugin, power_label};

// ---- building blocks ----------------------------------------------------------------------------------------

/// The corner of every card, the sidebar and the log.
pub const CARD_RADIUS: f32 = 18.0;

/// A glass surface without padding, for lists whose rows carry their own (a CUI card treats pad 0 as 24).
pub fn panel<R>(ui: &Ui, edge: Color, f: impl FnOnce(&Ui) -> R) -> R {
    let l = L::new().w(FILL).bg(color::SURFACE).border(1.0).border_color(edge).radius(CARD_RADIUS).elevation(Elevation::Raised);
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

fn muted(ui: &Ui, s: &str, size: f32) {
    ui.text(s, T::new().size(size).color(color::TEXT_MUTED));
}

fn title_block(ui: &Ui, title: &str, sub: &str) {
    ui.column(L::new().w(FILL).gap(6.0), |ui| {
        ui.text(title, T::new().font(Font::DISPLAY).size(28.0));
        if !sub.is_empty() {
            ui.text(sub, T::new().size(14.0).color(color::TEXT_SECONDARY));
        }
    });
}

fn card_title(ui: &Ui, title: &str, desc: &str) {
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

/// "Home folder   138.4 GB of 474.4 GB", then the bar; amber over 75%, red over 90%.
fn usage_bar(ui: &Ui, label: &str, used: f64, total: f64) {
    let f = if total > 0.0 { (used / total) as f32 } else { 0.0 };
    ui.row(L::new().w(FILL).gap(8.0).align(Align::Center), |ui| {
        ui.text(label, T::new().font(Font::MEDIUM));
        ui.spacer();
        ui.text(&format!("{} of {}", human(used), human(total)), T::new().size(12.5).color(color::TEXT_SECONDARY).tabular(true));
    });
    let tone = if f > 0.9 {
        Tone::Danger
    } else if f > 0.75 {
        Tone::Warning
    } else {
        Tone::Neutral
    };
    ui.progress(f, 8.0, tone, false, false);
}

fn size_text(ui: &Ui, s: &str) {
    ui.text(s, T::new().size(13.0).color(color::TEXT_SECONDARY).tabular(true).nowrap(true));
}

fn row_sep(ui: &Ui) {
    ui.column(L::new().w(FILL).pad_x(20.0), |ui| ui.separator());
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
    let (n, failed) = d.check.data.as_ref().map_or((0, false), |c| c.pending());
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
        if ui.icon_button(icon::REFRESH_CW, B::new().tooltip("Check again").shortcut("Ctrl R").loading(d.check.busy()).disabled(d.job_busy())) {
            v.read(ReadKind::Check);
        }
        let all = d.job_label() == Some("Update all");
        let label = if n > 0 { format!("Update all ({n})###all") } else { "Update all###all".into() };
        let b = B::new().variant(Variant::Primary).icon(icon::DOWNLOAD).disabled(n == 0 || (d.job_busy() && !all)).loading(all);
        if ui.button(&label, b)
            && let Some(c) = &d.check.data
        {
            v.ask(Confirm::UpdateAll, ask::update_all(c));
        }
    });

    // A newer Penjing, seen by the daily reminder (local: the window never asks the network): one quiet line.
    if let Some(n) = d.remind.data.as_ref().and_then(crate::model::Remind::newer) {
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
                ui.text("System packages, Flatpak and Snap, your tools and apps, and firmware. This takes a few seconds.",
                    T::new().color(color::TEXT_SECONDARY).align(TextAlign::Center));
            } else if ui.empty_state("The check failed", icon::CIRCLE_ALERT, &d.check.err, Some("Try again")) {
                v.read(ReadKind::Check);
            }
        });
        return;
    };

    // Sources with something to do (or an error) first, one card each.
    for (pi, p) in check.plugins.iter().enumerate() {
        let ups = &p.result.updates;
        let held = &p.result.held;
        let errs = &p.result.errors;
        if ups.is_empty() && held.is_empty() && errs.is_empty() && p.error.is_none() {
            continue;
        }
        ui.id_scope(pi, |ui| {
            panel(ui, edge, |ui| {
                ui.row(L::new().w(FILL).pad_x(20.0).pad_top(16.0).pad_bottom(6.0).gap(10.0).align(Align::Center), |ui| {
                    ui.text(p.title(), T::new().font(Font::MEDIUM).size(15.0));
                    if !ups.is_empty() {
                        ui.badge(&ups.len().to_string(), None, ControlSize::Sm, Tone::Neutral);
                    }
                    ui.spacer();
                    if p.manual {
                        muted(ui, "Update all skips this. Use Update below.", 12.0);
                    }
                });
                if let Some(e) = &p.error {
                    ui.column(L::new().w(FILL).pad_x(20.0).pad_y(8.0), |ui| ui.alert("The check failed", e, Tone::Danger));
                }
                // An item that could not be looked up: said, so it is never taken for up to date.
                // Many at once is one cause, most often no connection: one note, not a wall of them.
                if errs.len() > 3 {
                    let names: Vec<&str> = errs.iter().map(|e| e.name.as_str()).collect();
                    ui.column(L::new().w(FILL).pad_x(20.0).pad_y(6.0), |ui| {
                        ui.alert(&format!("Couldn't check {} apps", errs.len()), &format!("{}. Is this computer online?", names.join(", ")), Tone::Warning);
                    });
                }
                for (k, e) in errs.iter().enumerate().filter(|_| errs.len() <= 3) {
                    ui.id_scope(900 + k, |ui| {
                        ui.column(L::new().w(FILL).pad_x(20.0).pad_y(6.0), |ui| {
                            ui.alert(&format!("Couldn't check {}", e.name), &e.error, Tone::Warning);
                        });
                    });
                }
                for (k, u) in ups.iter().enumerate() {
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
                            crate::apps::icon_or(ui, &mut v.apps, app.and_then(|a| a.icon.as_deref()), 32.0, crate::apps::update_glyph(&p.plugin));
                            ui.column(L::new().w(FILL).gap(3.0), |ui| {
                                ui.text(name, T::new().font(Font::MEDIUM).nowrap(true));
                                ui.row(L::new().gap(6.0).align(Align::Center), |ui| {
                                    let t = T::new().size(12.5).tabular(true).nowrap(true);
                                    ui.text(u.installed.as_deref().unwrap_or("not installed"), t.color(color::TEXT_SECONDARY));
                                    ui.icon(icon::ARROW_RIGHT, 12.0, color::TEXT_MUTED);
                                    ui.text(u.available.as_deref().unwrap_or("?"), t.color(color::ACCENT_STRONG));
                                    if u.unsure {
                                        ui.badge("Order unknown", Some(icon::TRIANGLE_ALERT), ControlSize::Sm, Tone::Neutral);
                                    }
                                });
                            });
                            if (u.appstream.is_some() || u.homepage.is_some())
                                && ui.icon_button(icon::INFO, B::new().sm().variant(Variant::Ghost).tooltip("More info"))
                            {
                                v.q.push(Cmd::MoreInfo { appstream: u.appstream.clone(), homepage: u.homepage.clone() });
                            }
                            if ui.button("Update", B::new().sm().disabled(d.job_busy())) {
                                if safe_arg(&p.plugin) && safe_arg(&u.id) {
                                    let what = Confirm::UpdateOne { plugin: p.plugin.clone(), id: u.id.clone(), name: name.clone() };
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
                                ui.text(&format!("Waiting: {}. It installs once that arrives.", h.reason), T::new().size(12.5).color(color::TEXT_MUTED));
                            });
                        });
                    }
                }
                ui.gap(6.0);
            });
        });
    }

    // Everything else is up to date: one quiet card with a tick per source.
    let quiet: Vec<&str> =
        check.plugins.iter().filter(|p| p.result.updates.is_empty() && p.result.held.is_empty() && p.result.errors.is_empty() && p.error.is_none()).map(|p| p.title()).collect();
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

fn coverage_card(ui: &Ui, d: &Data, v: &mut View) {
    let Some(cov) = &d.coverage.data else { return };
    if cov.uncovered.is_empty() && cov.stale_python.is_empty() {
        return;
    }
    let edge = v.edge;
    let scan = d.scan.data.as_ref();
    let found = scan.map_or(0, |s| s.items.iter().filter(|i| i.link.is_some()).count());
    panel(ui, edge, |ui| {
        ui.row(L::new().w(FILL).pad_x(20.0).pad_top(18.0).pad_bottom(10.0).gap(12.0).align(Align::Start), |ui| {
            let desc = if scan.is_some() {
                format!("No source updates these. Find sources found a source for {found} of them: check it, then Add.")
            } else {
                "No source updates these. Find sources looks for each one on GitHub. Or mark one as updated by hand.".into()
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
                    format!("{}. On GitHub: {} ({}){}", r.why, s.repo, s.confidence,
                        if check_it { ". Check it is the right project before you add it." } else { "" })
                }
                Some(s) => format!("{}. {}", r.why, s.note),
                None => r.why.clone(),
            };
            ui.id_scope(i, |ui| {
                row_sep(ui);
                ui.row(L::new().w(FILL).pad_x(20.0).pad_y(12.0).gap(8.0).align(Align::Center), |ui| {
                    row_text(ui, &r.name, Some(&sub));
                    if let Some(link) = src.and_then(|s| s.link.as_deref())
                        && ui.button("Add", B::new().sm().variant(Variant::Primary).disabled(d.job_busy() || v.add.busy()))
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
                row_text(ui, &s.path, Some(&format!("{}: packages do not load on Python {py}. Rebuild it with uv.", s.why)));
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
    t.match_indices(". ").map(|(i, _)| i).find(|&i| i >= 20 && b.get(i + 2).is_some_and(u8::is_ascii_uppercase)).map_or(t, |i| &t[..=i])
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
        2 => idx.sort_by(|a, b| items[*a].modified.unwrap_or(f64::MAX).total_cmp(&items[*b].modified.unwrap_or(f64::MAX))),
        3 => idx.sort_by(|a, b| items[*b].modified.unwrap_or(-1.0).total_cmp(&items[*a].modified.unwrap_or(-1.0))),
        4 => idx.sort_by_key(name),
        // As they come, but what is safe first, then what to look at, what cannot be undone, and information.
        _ => idx.sort_by_key(|&k| {
            let i = &items[k];
            if i.info { 3 } else if i.permanent { 2 } else { u8::from(i.default == Some(false)) }
        }),
    }
    idx
}

pub fn cleanup(ui: &Ui, d: &Data, v: &mut View) {
    let edge = v.edge;
    let items = d.clean.data.as_ref().map(|c| c.items.as_slice()).unwrap_or(&[]);
    v.clean_tick.resize(items.len(), false);
    let total: f64 = d.clean.data.as_ref().map_or(0.0, crate::model::Clean::bytes);
    let safe: f64 = d.clean.data.as_ref().map_or(0.0, crate::model::Clean::safe_bytes);
    let picked: Vec<&crate::model::CleanItem> = items.iter().zip(&v.clean_tick).filter(|(i, t)| **t && !i.info).map(|(i, _)| i).collect();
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
    let narrow = ui.viewport().0 < crate::NARROW_BELOW;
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
        let b = B::new().variant(if for_good { Variant::Danger } else { Variant::Primary }).icon(icon::TRASH_2).disabled(n_picked == 0 || (d.job_busy() && !cleaning)).loading(cleaning);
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
            ui.empty_state("All clean", icon::SPARKLES, "Nothing to remove right now. Look again after the next updates.", None);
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
            ui.text(&format!("Nothing matches \"{}\".", v.clean_search.text().trim()), T::new().color(color::TEXT_SECONDARY));
        });
    } else {
        panel(ui, edge, |ui| {
            for (n, &k) in order.iter().enumerate() {
                ui.id_scope(k, |ui| {
                    if n > 0 {
                        row_sep(ui);
                    }
                    clean_row(ui, v, items, k);
                });
            }
        });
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
    let lead = if safe >= 1e6 { format!("About {} is safe to clean.", human(safe)) } else { "Nothing safe to clean right now.".into() };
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
    let o = crate::cui::InputOpts { placeholder: Some(hint), icon: Some(icon::SEARCH), autofocus: find.now, ..Default::default() };
    ui.input(&format!("{id}-search-{}", find.generation), buf, o);
}

/// A search field that fills the row, and the list's order beside it.
fn search_bar(ui: &Ui, find: Find, id: &str, buf: &mut crate::cui::TextBuf, hint: &str, sorts: &[&str], sort: &mut usize) {
    ui.row(L::new().w(FILL).gap(10.0).align(Align::Center), |ui| {
        ui.column(L::new().w(FILL), |ui| search_field(ui, find, id, buf, hint));
        if ui.select(&format!("{id}-sort"), sorts, sort, Some(150.0)) {
            crate::look::save_sort(&format!("{id}_sort"), *sort);
        }
    });
}

/// One thing that can go: its box and name, one short line, when it last changed and its state, and the whole
/// explanation under More.
fn clean_row(ui: &Ui, v: &mut View, items: &[crate::model::CleanItem], k: usize) {
    let it = &items[k];
    // Paths in names and explanations give up their middle, so no row is wider than the window.
    let name = clip_words(if it.name.is_empty() { &it.id } else { &it.name }, 30);
    let short_full = if it.summary.is_empty() { first_sentence(&it.detail) } else { it.summary.as_str() };
    let plain = [("Advice", &it.advice), ("From", &it.origin), ("You lose", &it.lose), ("Get it back", &it.back)];
    let has_plain = plain.iter().any(|(_, t)| !t.is_empty());
    let more = has_plain || (short_full.trim() != it.detail.trim() && !it.detail.is_empty());
    let short = clip_words(short_full, 34);
    let (name, short) = (name.as_str(), short.as_str());
    let open = v.clean_more.contains(&it.id);
    ui.row(L::new().w(FILL).pad_x(20.0).pad_y(12.0).gap(14.0).align(Align::Start), |ui| {
        ui.column(L::new().w(FILL).gap(4.0), |ui| {
            if it.info {
                // Big, but not safe to offer: no checkbox, and Clean selected never sends it.
                v.clean_tick[k] = false;
                ui.row(L::new().w(FILL).gap(10.0).align(Align::Start), |ui| {
                    ui.column(L::new().pad_top(2.0), |ui| ui.icon(icon::INFO, 15.0, color::TEXT_MUTED));
                    row_text_wrapped(ui, name, short);
                });
            } else {
                ui.checkbox(name, &mut v.clean_tick[k], Some(short));
            }
            // When it last changed, its state, and More: lined up under the text, past the box.
            ui.row(L::new().w(FILL).pad_left(28.0).gap(10.0).align(Align::Center), |ui| {
                if let Some(m) = it.modified {
                    muted(ui, &format!("Changed {}", crate::util::ago(m)), 12.0);
                }
                if !it.status.is_empty() {
                    let tone = match it.status_tone.as_str() {
                        "ok" => Tone::Success,
                        "warn" => Tone::Warning,
                        "info" => Tone::Info,
                        _ => Tone::Neutral,
                    };
                    ui.badge(&it.status, None, ControlSize::Sm, tone);
                }
                if more && ui.button(if open { "Less" } else { "More" }, B::new().variant(Variant::Link).sm()) {
                    if open {
                        v.clean_more.remove(&it.id);
                    } else {
                        v.clean_more.insert(it.id.clone());
                    }
                }
            });
            // Plain words first. How it works (paths, commands) is one more click, and all there is for a plugin
            // that gives no plain lines.
            if open {
                ui.column(L::new().w(FILL).pad_left(28.0).pad_top(2.0).gap(5.0), |ui| {
                    for (label, text) in plain.iter().filter(|(_, t)| !t.is_empty()) {
                        ui.row(L::new().w(FILL).gap(10.0).align(Align::Start), |ui| {
                            ui.column(L::new().w(px(84.0)), |ui| ui.text(label, T::new().size(12.5).color(color::TEXT_MUTED)));
                            ui.column(L::new().w(FILL), |ui| ui.text(&clip_words(text, 44), T::new().size(12.5).color(color::TEXT_SECONDARY)));
                        });
                    }
                    let tech = format!("{}#tech", it.id);
                    let shown = v.clean_more.contains(&tech);
                    if has_plain && !it.detail.is_empty() && ui.button(if shown { "Hide technical details" } else { "Technical details" }, B::new().variant(Variant::Link).sm()) {
                        if shown {
                            v.clean_more.remove(&tech);
                        } else {
                            v.clean_more.insert(tech);
                        }
                    }
                    if shown || !has_plain {
                        muted(ui, &clip_words(&it.detail, 48), 12.5);
                    }
                });
            }
        });
        ui.row(L::new().gap(10.0).align(Align::Center).pad_top(1.0), |ui| {
            let (word, glyph, tone) = verdict(it);
            ui.badge(word, glyph, ControlSize::Sm, tone);
            // The lock and the size keep their place, so the badges end on one line down the page.
            ui.column(L::new().w(px(13.0)), |ui| {
                if it.root {
                    ui.icon(icon::LOCK, 13.0, color::TEXT_MUTED);
                }
            });
            let size = match (it.bytes, it.holds) {
                (Some(b), _) => human(b),
                (None, Some(h)) => format!("up to {}", human(h)),
                _ => "size unknown".into(),
            };
            ui.row(L::new().w(px(88.0)).justify(crate::cui::Justify::End), |ui| size_text(ui, &size));
        });
    });
}

// ---- Storage ------------------------------------------------------------------------------------------------

fn icon_tool(ui: &Ui, i: Icon, tip: &str, loading: bool) -> bool {
    ui.icon_button(i, B::new().tooltip(tip).sm().loading(loading))
}

fn file_row(ui: &Ui, d: &Data, v: &mut View, f: &FileEntry, root: &str, size: f64) {
    if v.trashed.contains(&f.path) {
        return;
    }
    // A path has no spaces to wrap at: its middle gives way, so the size and buttons stay on the page.
    let mut sub = format!("{}  ·  {} ({})", clip_middle(&tilde(dir_name(&f.path), root), 48), date(f.modified), ago(f.modified));
    if let Some(p) = &f.project {
        sub = format!("{sub}  ·  in the project ~/{p}");
    }
    let busy = d.act_running(Act::Trash, Some(&f.path));
    ui.row(L::new().w(FILL).pad_x(16.0).pad_y(8.0).gap(6.0).align(Align::Center), |ui| {
        ui.icon(if f.folder { icon::FOLDER } else { icon::FILE }, 15.0, color::TEXT_MUTED);
        ui.gap(4.0);
        row_text(ui, &clip_words(base_name(&f.path), 44), Some(&sub));
        if size > 0.0 {
            size_text(ui, &human(size));
        }
        ui.gap(6.0);
        if icon_tool(ui, icon::FOLDER_OPEN, "Show in its folder", false) {
            v.q.push(Cmd::OpenFolder(f.path.clone()));
        }
        if icon_tool(ui, icon::TRASH_2, "Move to the Trash", busy) && !busy {
            if f.path.starts_with('/') && safe_arg(&f.path) {
                v.act(Act::Trash, &f.path, "", argv(&["trash", &f.path, "-y"]));
            } else {
                v.toast("Not a full path; move it from Files.");
            }
        }
    });
}

fn sort_files(list: &mut [&FileEntry], by: usize) {
    match by {
        1 => list.sort_by(|a, b| a.modified.total_cmp(&b.modified)),
        2 => list.sort_by(|a, b| b.modified.total_cmp(&a.modified)),
        3 => list.sort_by_key(|f| base_name(&f.path).to_lowercase()),
        _ => list.sort_by(|a, b| b.bytes.total_cmp(&a.bytes)),
    }
}

/// Old downloads: each one is looked at by itself. Old screenshots: hundreds of small ones, so there is one button for
/// all of them too, which asks first.
fn old_group(ui: &Ui, d: &Data, v: &mut View, gi: usize, g: &crate::model::OldGroup, root: &str, q: &str) {
    let key = format!("old:{}", g.id);
    let gone: Vec<&FileEntry> = g.items.iter().filter(|f| v.trashed.contains(&f.path)).collect();
    let (count, bytes) = (g.count - gone.len() as f64, g.bytes - gone.iter().map(|f| f.bytes).sum::<f64>());
    let mut list: Vec<&FileEntry> = g.items.iter().filter(|f| !v.trashed.contains(&f.path) && found(q, &[&f.path])).collect();
    if v.trashed.contains(&key) || count < 1.0 || list.is_empty() {
        return;
    }
    sort_files(&mut list, v.files_sort);
    let name = if g.id == "screenshots" { "screenshots" } else { "downloads" };
    let mut open = v.old_open[gi];
    ui.accordion(&format!("Old {name}: {count:.0} older than {:.0} days, {}###old", g.days, human(bytes)), &mut open, |ui| {
        ui.column(L::new().pad_x(16.0).pad_bottom(6.0).gap(8.0), |ui| {
            muted(ui, "By the day each one came or last changed. Penjing can't tell whether you still need it, so look first.", 12.0);
            if name == "screenshots" {
                let busy = d.act_running(Act::Trash, Some(&key));
                ui.row(L::new().gap(10.0).align(Align::Center), |ui| {
                    if ui.button("Move all to the Trash", B::new().sm().icon(icon::TRASH_2).loading(busy)) && !busy {
                        v.ask(Confirm::TrashOld { group: g.id.clone(), until: g.until }, ask::trash_old(name, count, bytes, g.days));
                    }
                });
            }
        });
        for (i, f) in list.iter().enumerate() {
            ui.id_scope(i, |ui| file_row(ui, d, v, f, root, f.bytes));
        }
        if g.count > g.items.len() as f64 {
            ui.column(L::new().pad_x(16.0).pad_y(6.0), |ui| {
                muted(ui, &format!("The {} oldest are shown here, of {count:.0}.", g.items.len()), 12.0);
            });
        }
    });
    v.old_open[gi] = open;
}

fn files_card(ui: &Ui, d: &Data, v: &mut View) {
    let edge = v.edge;
    panel(ui, edge, |ui| {
        ui.column(L::new().w(FILL).pad_x(20.0).pad_top(18.0).pad_bottom(12.0), |ui| {
            card_title(ui, "Big, duplicate and old files",
                "In your home folder; hidden folders (app data) are left out. Files go only to the Trash, from where Files can restore them.");
        });
        let Some(files) = &d.files.data else {
            ui.column(L::new().w(FILL).pad_x(20.0).pad_bottom(18.0), |ui| {
                if d.files.busy() {
                    ui.skeleton_group(|ui| {
                        ui.skeleton(pct(70.0), 12.0);
                        ui.skeleton(pct(45.0), 12.0);
                    });
                } else if !d.files.err.is_empty() {
                    ui.alert("The search failed", &d.files.err, Tone::Danger);
                } else {
                    ui.text("Press Look to find files over 100 MB, copies of the same file, and old downloads and screenshots.", T::new().color(color::TEXT_MUTED));
                }
            });
            return;
        };
        let home = home_dir();
        let root = files.root.as_deref().unwrap_or(&home);
        let q = v.files_search.text();
        let mut big: Vec<&FileEntry> = files.big.iter().filter(|b| !v.trashed.contains(&b.path) && found(&q, &[&b.path])).collect();
        sort_files(&mut big, v.files_sort);
        let sum: f64 = big.iter().map(|b| b.bytes).sum();
        v.files_open.resize(files.dups.len() + 1, false);
        ui.column(L::new().w(FILL).pad_x(20.0).pad_bottom(4.0), |ui| {
            if big.is_empty() && files.dups.is_empty() && files.old.is_empty() && q.trim().is_empty() {
                ui.text("No file over 100 MB, no duplicates, and nothing old in Downloads or Screenshots.", T::new().color(color::TEXT_SECONDARY));
            }
            if !big.is_empty() {
                let mut open = v.files_open[0];
                ui.accordion(&format!("Big files: {} over 100 MB, {} in all###big", big.len(), human(sum)), &mut open, |ui| {
                    for (i, b) in big.iter().enumerate() {
                        ui.id_scope(i, |ui| file_row(ui, d, v, b, root, b.bytes));
                    }
                });
                v.files_open[0] = open;
            }
            v.old_open.resize(files.old.len(), false);
            for (gi, g) in files.old.iter().enumerate() {
                ui.id_scope(10_000 + gi, |ui| old_group(ui, d, v, gi, g, root, &q));
            }
            for (gi, g) in files.dups.iter().enumerate() {
                let left: Vec<&FileEntry> = g.paths.iter().filter(|p| !v.trashed.contains(&p.path)).collect();
                if left.len() < 2 || !g.paths.iter().any(|p| found(&q, &[&p.path])) {
                    continue;
                }
                let first = clip_middle(base_name(&g.paths[0].path), 48);
                ui.id_scope(gi + 1, |ui| {
                    let mut open = v.files_open[gi + 1];
                    let title = format!("{first}: {} copies, {} could go###dup", left.len(), human(g.bytes * (left.len() - 1) as f64));
                    ui.accordion(&title, &mut open, |ui| {
                        ui.column(L::new().pad_x(16.0).pad_bottom(4.0), |ui| {
                            muted(ui, &format!("{} each. Oldest first; keep at least one.", human(g.bytes)), 12.0);
                        });
                        for (i, p) in g.paths.iter().enumerate() {
                            ui.id_scope(i, |ui| file_row(ui, d, v, p, root, 0.0));
                        }
                    });
                    v.files_open[gi + 1] = open;
                });
            }
        });
        ui.column(L::new().w(FILL).pad_x(20.0).pad_y(12.0), |ui| {
            muted(ui, &format!("Looked at {:.0} files in {:.1} s.", files.files, files.seconds), 12.0);
        });
    });
}

fn folder_row(ui: &Ui, d: &Data, v: &mut View, app: &str, f: &Folder, alone: bool) {
    let cleared = v.cleared.contains(&f.id);
    let hint = if cleared { "Moved to the Trash: empty the Trash under Cleanup to free the space." } else { &f.hint };
    ui.row(L::new().w(FILL).pad_x(16.0).pad_y(9.0).gap(6.0).align(Align::Center), |ui| {
        ui.icon(icon::FOLDER, 15.0, color::TEXT_MUTED);
        ui.gap(4.0);
        if alone {
            row_text(ui, app, Some(&format!("{}  ·  {hint}", clip_middle(&format!("~/{}", f.id), 48))));
        } else {
            row_text(ui, &clip_middle(&format!("~/{}", f.id), 60), Some(hint));
        }
        size_text(ui, &human(f.bytes));
        ui.gap(6.0);
        if icon_tool(ui, icon::FOLDER_OPEN, "Show in Files", false) {
            v.q.push(Cmd::OpenFolder(f.path.clone()));
        }
        if f.clear && !cleared {
            let busy = d.act_running(Act::Clear, Some(&f.id));
            if ui.button("Clear", B::new().sm().loading(busy).disabled(d.appdata.busy())) && !busy && safe_arg(&f.id) {
                v.ask(Confirm::Clear { id: f.id.clone(), app: app.to_string() }, ask::clear(app, &f.id, f.bytes));
            }
        }
    });
}

fn appdata_card(ui: &Ui, d: &Data, v: &mut View) {
    let edge = v.edge;
    panel(ui, edge, |ui| {
        let desc = match &d.appdata.data {
            Some(a) => format!("{} in {:.0} hidden folders; {} of it in caches. Apps over 100 MB, biggest first. Only caches can be cleared; they go to the Trash.",
                human(a.total), a.folders, human(a.apps.iter().map(|x| x.clearable).sum())),
            None => "Hidden folders in your home folder: caches, settings and data of your apps. Only caches can be cleared; they go to the Trash. Settings and data go when you remove the app.".into(),
        };
        ui.column(L::new().w(FILL).pad_x(20.0).pad_top(18.0).pad_bottom(12.0), |ui| card_title(ui, "Big app data", &desc));
        let Some(ad) = &d.appdata.data else {
            ui.column(L::new().w(FILL).pad_x(20.0).pad_bottom(18.0), |ui| {
                if d.appdata.busy() {
                    ui.skeleton_group(|ui| {
                        ui.skeleton(pct(65.0), 12.0);
                        ui.skeleton(pct(40.0), 12.0);
                    });
                } else if !d.appdata.err.is_empty() {
                    ui.alert("Could not size the hidden folders", &d.appdata.err, Tone::Danger);
                } else {
                    ui.text("Press Look to size the hidden folders per app. It takes a little while.", T::new().color(color::TEXT_MUTED));
                }
            });
            return;
        };
        v.app_open.resize(ad.apps.len(), false);
        ui.column(L::new().w(FILL).pad_x(20.0).pad_bottom(4.0), |ui| {
            let q = v.files_search.text();
            let mut order: Vec<(usize, &crate::model::AppEntry)> = ad.apps.iter().enumerate().collect();
            if v.files_sort == 3 {
                order.sort_by_key(|(_, a)| a.name.to_lowercase());
            }
            for (i, a) in order {
                if !found(&q, &[&a.name, &a.id]) && !a.folders.iter().any(|f| found(&q, &[&f.id])) {
                    continue;
                }
                ui.id_scope(i, |ui| {
                    if a.folders.len() == 1 {
                        folder_row(ui, d, v, &a.name, &a.folders[0], true);
                    } else {
                        let t = if a.clearable > 0.0 {
                            format!("{}: {}, {} of it cache###app", a.name, human(a.bytes), human(a.clearable))
                        } else {
                            format!("{}: {}###app", a.name, human(a.bytes))
                        };
                        let mut open = v.app_open[i];
                        ui.accordion(&t, &mut open, |ui| {
                            for (k, f) in a.folders.iter().enumerate() {
                                ui.id_scope(k, |ui| folder_row(ui, d, v, &a.name, f, false));
                            }
                        });
                        v.app_open[i] = open;
                    }
                });
            }
            if ad.apps.is_empty() {
                ui.text("No app keeps more than 100 MB here.", T::new().color(color::TEXT_SECONDARY));
            }
        });
        ui.column(L::new().w(FILL).pad_x(20.0).pad_y(12.0), |ui| muted(ui, &format!("Sized in {:.1} s.", ad.seconds), 12.0));
    });
}

pub fn storage(ui: &Ui, d: &Data, v: &mut View) {
    let edge = v.edge;
    let looking = d.files.busy() || d.appdata.busy();
    ui.row(L::new().w(FILL).gap(10.0).align(Align::Center), |ui| {
        let sub = if d.home_total > 0.0 { format!("{} free of {} in your home folder.", human(d.home_free), human(d.home_total)) } else { String::new() };
        title_block(ui, "Storage", &sub);
        let label = if looking {
            "Looking"
        } else if d.files.data.is_some() || d.appdata.data.is_some() {
            "Look again"
        } else {
            "Look"
        };
        if ui.button(label, B::new().variant(Variant::Primary).icon(icon::SEARCH).loading(looking)) {
            v.read(ReadKind::Look);
        }
    });
    if d.home_total > 0.0 {
        glass(ui, edge, L::new().w(FILL).pad(20.0).gap(8.0), |ui| usage_bar(ui, "Home folder", d.home_total - d.home_free, d.home_total));
    }
    if looking {
        glass(ui, edge, L::new().w(FILL).pad(20.0).gap(10.0), |ui| {
            ui.row(L::new().gap(10.0).align(Align::Center), |ui| {
                ui.spinner(16.0, SpinnerStyle::Radar, Some(color::ACCENT));
                let t = if d.appdata_progress.is_empty() {
                    "Looking through your home folder ...".to_string()
                } else {
                    format!("Sizing ... {}", d.appdata_progress)
                };
                ui.text(&t, T::new().tabular(true));
            });
            ui.progress(0.0, 0.0, Tone::Neutral, true, true);
        });
    }
    if d.files.data.is_some() || d.appdata.data.is_some() {
        search_bar(ui, v.find, "files", &mut v.files_search, "Search files and app data", &FILE_SORTS, &mut v.files_sort);
    }
    files_card(ui, d, v);
    appdata_card(ui, d, v);
}

/// The big files' orders (duplicates stay biggest saving first; app data biggest first).
pub const FILE_SORTS: [&str; 4] = ["Biggest first", "Oldest first", "Newest first", "Name"];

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
        title_block(ui, "Projects", "Your projects and the environments they use, both ways. Penjing only reads files here.");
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
    // Shared environments first: what the cleanup will one day lean on.
    let envs: Vec<&crate::model::EnvRow> = pm.environments.iter().filter(|e| found(&q, &[&e.label, &e.path, &e.used_by.join(" "), &e.users.join(" ")])).collect();
    if !envs.is_empty() {
        panel(ui, edge, |ui| {
            ui.column(L::new().w(FILL).pad_x(20.0).pad_top(18.0).pad_bottom(8.0), |ui| {
                card_title(ui, "Shared environments", "Pythons, Node versions, Rust toolchains and Conda environments, and what was found that uses each. \"No link found\" is not the same as unused: a script may still pick it when it runs.");
            });
            for (k, e) in envs.iter().enumerate() {
                ui.id_scope(k, |ui| {
                    row_sep(ui);
                    ui.row(L::new().w(FILL).pad_x(20.0).pad_y(11.0).gap(12.0).align(Align::Start), |ui| {
                        ui.column(L::new().w(FILL).gap(4.0), |ui| {
                            ui.text(&clip_words(&e.label, 40), T::new().font(Font::MEDIUM));
                            secondary(ui, &clip_words(&users_text(e), 40));
                            if let Some(c) = &e.comes_back {
                                muted(ui, &format!("Comes back with: {c}"), 12.0);
                            }
                        });
                        ui.row(L::new().gap(8.0).align(Align::Center).pad_top(1.0), |ui| {
                            let n = e.used_by.len() + e.users.len();
                            if e.default {
                                ui.badge("Default", None, ControlSize::Sm, Tone::Info);
                            } else if n == 0 {
                                ui.badge("No link found", None, ControlSize::Sm, Tone::Warning);
                            } else {
                                ui.badge("In use", None, ControlSize::Sm, Tone::Success);
                            }
                            if let Some(b) = e.bytes {
                                size_text(ui, &human(b));
                            }
                        });
                    });
                });
            }
            ui.gap(6.0);
        });
    }
    let mut projs: Vec<&crate::model::Project> = pm
        .projects
        .iter()
        .filter(|p| found(&q, &[&p.name, &p.path, &p.envs.iter().map(|e| e.label.as_str()).collect::<Vec<_>>().join(" ")]))
        .collect();
    projs.sort_by(|a, b| b.modified.unwrap_or(0.0).total_cmp(&a.modified.unwrap_or(0.0)));
    panel(ui, edge, |ui| {
        ui.column(L::new().w(FILL).pad_x(20.0).pad_top(18.0).pad_bottom(8.0), |ui| {
            card_title(ui, "Projects", &format!("{} git repositories in your home folder, newest change first. Looked through in {:.1} s.", pm.projects.len(), pm.seconds));
        });
        if projs.is_empty() {
            ui.column(L::new().pad(20.0), |ui| ui.text("Nothing matches.", T::new().color(color::TEXT_SECONDARY)));
        }
        for (k, p) in projs.iter().enumerate() {
            ui.id_scope(k, |ui| {
                row_sep(ui);
                ui.column(L::new().w(FILL).pad_x(20.0).pad_y(11.0).gap(4.0), |ui| {
                    ui.row(L::new().w(FILL).gap(10.0).align(Align::Center), |ui| {
                        ui.text(&clip_words(&p.name, 36), T::new().font(Font::MEDIUM));
                        ui.spacer();
                        if p.remote {
                            ui.badge("Has a remote", None, ControlSize::Sm, Tone::Success);
                        } else {
                            ui.badge("Only here", None, ControlSize::Sm, Tone::Warning);
                        }
                    });
                    let when = p.modified.map(|m| format!("  ·  changed {}", ago(m))).unwrap_or_default();
                    muted(ui, &format!("{}{when}", clip_middle(&tilde(&p.path, &home_dir()), 48)), 12.0);
                    if p.envs.is_empty() {
                        muted(ui, "No environment found in its files.", 12.0);
                    }
                    for e in &p.envs {
                        let mut line = format!("• {}", e.label);
                        if let Some(n) = e.packages {
                            line += &format!(", {n:.0} packages");
                        }
                        if let Some(b) = e.bytes {
                            line += &format!(", {}", human(b));
                        }
                        secondary(ui, &clip_words(&line, 40));
                    }
                });
            });
        }
        ui.gap(6.0);
    });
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
    glass(ui, edge, L::new().w(FILL).pad(20.0).gap(8.0), |ui| match memory_from_plugin(d) {
        Some((u, t, unit)) => {
            let m = match unit.as_str() {
                "GB" => 1073741824.0,
                "MB" => 1048576.0,
                "KB" => 1024.0,
                _ => 1.0,
            };
            usage_bar(ui, "In use", u * m, t * m);
        }
        None => usage_bar(ui, "In use", d.mem_used, d.mem_total),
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
            card_title(ui, res.group.as_deref().unwrap_or("Running"), res.description.as_deref().unwrap_or(""));
        });
        if res.items.is_empty() {
            ui.column(L::new().pad(20.0), |ui| ui.text("No app uses more than 20 MB.", T::new().color(color::TEXT_SECONDARY)));
        }
        for (k, it) in res.items.iter().enumerate() {
            let name = if it.name.is_empty() { &it.id } else { &it.name };
            ui.id_scope(k, |ui| {
                row_sep(ui);
                ui.row(L::new().w(FILL).pad_x(20.0).pad_y(12.0).gap(16.0).align(Align::Center), |ui| {
                    ui.column(L::new().w(FILL).gap(6.0), |ui| {
                        ui.row(L::new().w(FILL).gap(8.0).align(Align::Center), |ui| {
                            ui.text(name, T::new().font(Font::MEDIUM).nowrap(true));
                            ui.text(&it.detail, T::new().size(12.0).color(color::TEXT_MUTED).nowrap(true));
                            ui.spacer();
                            size_text(ui, &human(it.bytes));
                        });
                        ui.progress((it.bytes / max) as f32, 4.0, Tone::Neutral, false, false);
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
        ui.gap(6.0);
    });
}

// ---- Startup ------------------------------------------------------------------------------------------------

pub fn startup(ui: &Ui, d: &Data, v: &mut View) {
    let edge = v.edge;
    let res = d.care.data.as_ref().and_then(|c| c.result("startup"));
    let settings = res.map(|r| r.settings.as_slice()).unwrap_or(&[]);
    v.startup_on.resize(settings.len(), false);
    ui.row(L::new().w(FILL).gap(10.0).align(Align::Center), |ui| {
        let on = v.startup_on.iter().filter(|b| **b).count();
        let sub = if d.care.data.is_some() { format!("{on} of {} start when you log in.", settings.len()) } else { "What starts when you log in.".into() };
        title_block(ui, "Startup", &sub);
        if refresh(ui, "Look again", d.care.busy(), false) {
            v.read(ReadKind::Care);
        }
    });
    if d.care.data.is_none() {
        skeletons(ui, edge, 5, |_| 75.0);
        return;
    }
    if let Some(desc) = res.and_then(|r| r.description.as_deref()) {
        ui.column(L::new().w(FILL).pad_x(4.0), |ui| ui.text(desc, T::new().color(color::TEXT_SECONDARY)));
    }
    panel(ui, edge, |ui| {
        if settings.is_empty() {
            let note = res.and_then(|r| r.note.as_deref()).unwrap_or("Nothing starts at login.");
            ui.column(L::new().pad(20.0), |ui| ui.text(note, T::new().color(color::TEXT_SECONDARY)));
        }
        for (k, s) in settings.iter().enumerate() {
            ui.id_scope(k, |ui| {
                if k > 0 {
                    row_sep(ui);
                }
                ui.row(L::new().w(FILL).pad_x(20.0).pad_y(13.0).gap(16.0).align(Align::Center), |ui| {
                    row_text(ui, if s.name.is_empty() { &s.id } else { &s.name }, Some(&s.note));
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
    });
}

// ---- Battery ------------------------------------------------------------------------------------------------

pub fn battery(ui: &Ui, d: &Data, v: &mut View) {
    let edge = v.edge;
    let care = d.care.data.as_ref();
    let prof = care.and_then(|c| c.setting("power", "profile"));
    let lim = care.and_then(|c| c.setting("battery", "charge-limit"));
    ui.row(L::new().w(FILL).gap(10.0).align(Align::Center), |ui| title_block(ui, "Battery", "How this laptop uses power, and where charging stops."));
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
        let (min, max, step) = (l.min.unwrap_or(0.0) as f32, l.max.unwrap_or(100.0) as f32, l.step.unwrap_or(1.0) as f32);
        let busy = d.act_running(Act::Set, Some("charge-limit"));
        let warnings = care.and_then(|c| c.result("battery")).map(|r| r.warnings.as_slice()).unwrap_or(&[]);
        glass(ui, edge, L::new().w(FILL).pad(20.0).gap(16.0), |ui| {
            ui.row(L::new().w(FILL).gap(16.0).align(Align::Start), |ui| {
                card_title(ui, "Charge limit", &l.note);
                let shown = if l.locked.is_empty() { v.charge } else { l.value_num().unwrap_or(0.0) as f32 };
                ui.text(&format!("{:.0}{}", shown, l.unit), T::new().font(Font::DISPLAY).size(34.0).tabular(true).color(color::ACCENT));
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
                if ui.button(label, B::new().variant(Variant::Primary).sm().disabled(!busy && same).loading(busy)) && !busy {
                    let value = format!("{:.0}", v.charge);
                    v.ask(Confirm::ChargeLimit { value: value.clone() }, ask::charge_limit(&value, &l.unit, max));
                }
            });
        });
    }
    if prof.is_none() && lim.is_none() {
        glass(ui, edge, L::new().w(FILL).pad(32.0), |ui| {
            let note = care.and_then(|c| c.result("battery")).and_then(|r| r.note.as_deref()).unwrap_or("This laptop offers no power mode or charge limit.");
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
        _ if d.checks.busy() || data.is_none() && d.checks.err.is_empty() => skeletons(ui, edge, 4, |k| if k % 2 == 1 { 55.0 } else { 80.0 }),
        _ if !d.checks.err.is_empty() => ui.alert("Could not look", &d.checks.err, Tone::Danger),
        _ => muted(ui, "This check is not installed or is switched off (Preferences > Sources).", 12.5),
    }
}

pub fn health(ui: &Ui, d: &Data, v: &mut View) {
    let edge = v.edge;
    let desc = d.checks.data.as_ref().and_then(|c| c.result("health")).and_then(|r| r.description.clone());
    ui.row(L::new().w(FILL).gap(10.0).align(Align::Center), |ui| {
        title_block(ui, "Health", desc.as_deref().unwrap_or("A few read-only checks. Nothing here changes the system."));
        if refresh(ui, "Look again", d.checks.busy(), false) {
            v.read(ReadKind::Checks);
        }
    });
    checks_card(ui, d, edge, "health", true);
}

pub fn command_line(ui: &Ui, id: &str, cmd: &str) {
    let l = L::new().w(FILL).gap(8.0).pad_left(14.0).pad_right(6.0).pad_y(6.0).radius(10.0).bg(color::SURFACE_MUTED).align(Align::Center);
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
                secondary(ui, "System packages, Flatpaks, Snaps, developer tools, your apps, GNOME extensions and extra repositories (their addresses only).");
            });
            if ui.button(if busy { "Saving" } else { "Save snapshot" }, B::new().variant(Variant::Primary).icon(icon::SAVE).loading(busy)) && !busy {
                v.act(Act::Save, "", "", argv(&["setup", "save"]));
            }
        });
        ui.separator();
        ui.row(L::new().w(FILL).gap(24.0), |ui| {
            ui.column(L::new().gap(3.0), |ui| {
                muted(ui, "Last saved", 12.0);
                let when = d.backup_time.map_or_else(|| "Never".to_string(), |t| format!("{} at {}", date(t as f64), crate::util::clock(t as f64)));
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
            res.and_then(|r| r.description.as_deref()).unwrap_or("Backup tools, and what in your home folder exists nowhere else."),
        );
        if refresh(ui, "Look again", d.checks.busy(), false) {
            v.read(ReadKind::Checks);
        }
    });
    checks_card(ui, d, edge, "backup-check", false);
    glass(ui, edge, L::new().w(FILL).pad(20.0).gap(12.0), |ui| {
        card_title(ui, "Restore on a new laptop", "Restoring stays on the command line. Look at what it would do first, then run it without --dry-run.");
        ui.gap(2.0);
        let quoted = shell_quote(&shown);
        command_line(ui, "copy-dry", &format!("penjing setup restore {quoted} --dry-run"));
        command_line(ui, "copy-real", &format!("penjing setup restore {quoted}"));
        muted(ui, "A snapshot can name any package and app: restore your own snapshots, not one from someone else.", 12.0);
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
        assert_eq!(super::clean_sub(0.0, 0.0), "Nothing safe to clean right now. Nothing is removed until you press Clean.");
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
