//! Cleanup: what can go, sorted by how safe it is.

use crate::cui::{Align, B, ControlSize, FILL, Icon, Justify, L, T, Tone, Ui, Variant, color, icon, px};
use crate::model::{Clean, CleanItem};
use crate::pages::blocks::{command_line, glass, muted, panel, refresh, size_text, skeletons, title_block};
use crate::pages::find::search_bar;
use crate::sidebar::NARROW_BELOW;
use crate::util::{ago, clip_words, human, safe_arg};
use crate::{Confirm, Data, ReadKind, View, ask};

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
pub fn clean_order(items: &[CleanItem], q: &str, sort: usize) -> Vec<usize> {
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
    let total: f64 = d.clean.data.as_ref().map_or(0.0, Clean::bytes);
    let safe: f64 = d.clean.data.as_ref().map_or(0.0, Clean::safe_bytes);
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
    header(ui, d, v, items, &sub);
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
    helper_note(ui, d, v);
    let order = clean_order(items, &v.clean_search.text(), v.clean_sort);
    ui.column(L::new().w(FILL).gap(8.0), |ui| {
        search_bar(ui, v.find, "clean", &mut v.clean_search, "Search what can go", &CLEAN_SORTS, &mut v.clean_sort);
        if order.is_empty() {
            return;
        }
        select_row(ui, v, items, &order);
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

/// The title, and the button that cleans what is ticked.
fn header(ui: &Ui, d: &Data, v: &mut View, items: &[CleanItem], sub: &str) {
    let picked: Vec<&CleanItem> =
        items.iter().zip(&v.clean_tick).filter(|(i, t)| **t && !i.info).map(|(i, _)| i).collect();
    let cleaning = d.job_label() == Some("Cleanup");
    let ids: Vec<String> = picked.iter().map(|i| i.id.clone()).collect();
    let n_picked = picked.len();
    let label = ask::clean_label(&picked);
    let for_good = picked.iter().any(|i| i.permanent);
    // In a narrow window the buttons go under the title: beside it the text had room for three words a line.
    let narrow = ui.viewport().0 < NARROW_BELOW;
    if narrow {
        title_block(ui, "Cleanup", sub);
    }
    ui.row(L::new().w(FILL).gap(10.0).align(Align::Center), |ui| {
        if !narrow {
            title_block(ui, "Cleanup", sub);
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
}

/// An installed root helper older than this Penjing's: the rows it cleans need the new one first.
fn helper_note(ui: &Ui, d: &Data, v: &mut View) {
    let edge = v.edge;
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
}

/// Select all and none act on the rows shown (the search narrows them). Select all ticks only the Safe rows:
/// what cannot be undone and what the plugin leaves for you to look at first are always ticked by hand.
fn select_row(ui: &Ui, v: &mut View, items: &[CleanItem], order: &[usize]) {
    ui.row(L::new().w(FILL).pad_x(4.0).gap(4.0).align(Align::Center), |ui| {
        let tip = "Ticks the Safe rows shown. Look first and Can't undo stay for you to tick.";
        if ui.button("Select all", B::new().variant(Variant::Link).sm().tooltip(tip)) {
            for &k in order {
                if ask::select_all_ticks(&items[k]) {
                    v.clean_tick[k] = true;
                }
            }
        }
        muted(ui, "·", 12.0);
        if ui.button("Select none", B::new().variant(Variant::Link).sm()) {
            for &k in order {
                v.clean_tick[k] = false;
            }
        }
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
pub fn verdict(it: &CleanItem) -> (&'static str, Option<Icon>, Tone) {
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

/// The picture of a thing that can go: the app it belongs to, or a sign for what it is.
fn clean_sign(ui: &Ui, d: &Data, apps: &mut crate::apps::AppsView, it: &CleanItem, size: f32) {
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
            "app-locks" => (icon::LOCK, AMBER),
            "uv" | "tool-caches" | "temp-files" => (icon::CODE, AMBER),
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
fn clean_row(ui: &Ui, d: &Data, v: &mut View, items: &[CleanItem], k: usize) {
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
fn clean_group(ui: &Ui, d: &Data, v: &mut View, items: &[CleanItem], rows: &[usize]) {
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

#[cfg(test)]
mod tests {
    use crate::model::CleanItem;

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
        let ticks: Vec<bool> = c.items.iter().map(CleanItem::ticked_at_first).collect();
        assert_eq!(ticks, [true, true, false]);
        assert_eq!(c.safe_bytes(), 100.0);
    }

    #[test]
    fn each_row_gets_the_colour_of_what_it_is() {
        let it = |info, permanent, default| CleanItem { info, permanent, default, ..CleanItem::default() };
        assert_eq!(super::verdict(&it(true, true, Some(false))).0, "Information only");
        assert_eq!(super::verdict(&it(false, true, Some(false))).0, "Can't undo");
        assert_eq!(super::verdict(&it(false, false, None)).0, "Safe");
        assert_eq!(super::verdict(&it(false, false, Some(false))).0, "Look first");
    }
}
