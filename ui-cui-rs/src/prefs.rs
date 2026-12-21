//! Preferences: General, Sources, History and About.

use crate::cui::{Align, B, Color, FILL, Font, L, T, ThemeMode, Tone, Ui, Variant, color, icon, px};
use crate::model::Remind;
use crate::state::{Act, Cmd, Confirm, Data, ReadKind, View, argv};
use crate::util::safe_arg;
use crate::{ask, cui, desktop, look, model, pages, tray, welcome};

/// The switch for update reminders. It runs `penjing remind on|off`, which turns a systemd user timer on or off; it
/// is off until the user turns it on.
pub fn reminder_switch(ui: &Ui, d: &Data, v: &mut View) {
    let r = d.remind.data.as_ref();
    let available = r.is_none_or(|r| r.available);
    let busy = d.act_running(Act::Remind, Some("remind"));
    let note = match r {
        Some(r) if !r.available && !r.why.is_empty() => format!("Not available here: {}.", r.why),
        _ => "Once a day Penjing looks and, if updates are waiting, sends one notification. It installs nothing. It also asks GitHub once a day whether a newer Penjing is out.".to_string(),
    };
    ui.row(L::new().w(FILL).gap(12.0).align(Align::Center), |ui| {
        pages::row_text(ui, "Tell me when updates are waiting", Some(&note));
        if busy {
            ui.spinner(14.0, cui::SpinnerStyle::Arc, None);
        }
        if ui.switch("##remind", &mut v.remind_on, busy || !available || d.remind.data.is_none()) {
            let arg = if v.remind_on { "on" } else { "off" };
            v.act(Act::Remind, "remind", "", argv(&["remind", arg]));
        }
    });
}

/// When the window closes: Quit, or Keep in the top bar (Penjing's icon, its own small program), and then whether
/// the icon starts at login. Greyed out, with the reason, where the desktop shows no such icons.
fn top_bar_rows(ui: &Ui, v: &mut View) {
    let why = v.tray_avail.why_not();
    let note = why.unwrap_or("Keep in the top bar: a small icon shows how many updates are waiting and opens Penjing.");
    ui.row(L::new().w(FILL).gap(12.0).align(Align::Center), |ui| {
        pages::row_text(ui, "When the window closes", Some(note));
        let mut i = usize::from(v.keep_in_tray && why.is_none());
        ui.disabled(why.is_some(), |ui| {
            if ui.segmented("##on-close", &["Quit", "Keep in the top bar"], None, &mut i, false) {
                v.keep_in_tray = i == 1;
                if let Err(e) = look::save_keep_in_tray(v.keep_in_tray) {
                    v.toast(format!("Could not keep the choice: {e}"));
                }
                if v.keep_in_tray {
                    tray::start();
                } else {
                    tray::stop();
                    if v.tray_login {
                        v.tray_login = false;
                        if let Err(e) = tray::set_login(false) {
                            v.toast(format!("Could not remove the login entry: {e}"));
                        }
                    }
                }
            }
        });
    });
    if v.keep_in_tray && why.is_none() {
        ui.column(L::new().w(FILL).pad_left(2.0), |ui| {
            if ui.checkbox(
                "Start in the top bar at login",
                &mut v.tray_login,
                Some("Only the icon starts; the window opens when you click it."),
            ) {
                let on = v.tray_login;
                if let Err(e) = tray::set_login(on) {
                    v.tray_login = !on;
                    v.toast(format!("Could not change the login entry: {e}"));
                }
            }
        });
    }
}

/// The style: light, dark, or as the system says. It applies at once and is kept in window.ini. In Preferences
/// and in the welcome.
pub fn style_row(ui: &Ui, v: &mut View, sub: Option<&str>) {
    ui.row(L::new().w(FILL).gap(12.0).align(Align::Center), |ui| {
        pages::row_text(ui, "Style", sub);
        let mut mode = v.style;
        if ui.theme_switcher(&mut mode, true) {
            v.style = mode;
            if let Err(e) = look::save_style(mode) {
                v.toast(format!("Could not keep the style: {e}"));
            }
            if mode == look::SYSTEM {
                v.dark_hint = Some(std::thread::spawn(look::system_prefers_dark));
            } else {
                ui.set_theme_mode(if mode == 1 { ThemeMode::Dark } else { ThemeMode::Light });
            }
        }
    });
}

/// The accent colour: eight round swatches, the chosen one ringed, each named by its tooltip. Applied at once
/// and kept in window.ini. In Preferences and in the welcome.
pub fn accent_row(ui: &Ui, v: &mut View, sub: Option<&str>) {
    let dark = ui.theme_mode() == ThemeMode::Dark;
    ui.row(L::new().w(FILL).gap(12.0).align(Align::Center), |ui| {
        pages::row_text(ui, "Colour", sub);
        ui.row(L::new().gap(2.0).align(Align::Center), |ui| {
            for (k, a) in cui::Accent::ALL.into_iter().enumerate() {
                ui.id_scope(k, |ui| {
                    let sw = look::Swatch { fill: look::swatch(a, dark), dark, selected: v.accent == a };
                    let (_, _, clicked) = ui.canvas_click("swatch", px(28.0), px(28.0), sw, look::paint_swatch);
                    ui.tooltip(&look::accent_title(a));
                    if clicked && v.accent != a {
                        v.accent = a;
                        if let Err(e) = look::save_accent(a) {
                            v.toast(format!("Could not keep the colour: {e}"));
                        }
                    }
                });
            }
        });
    });
}

/// Bold text: a switch. Applied at once and kept in window.ini.
fn bold_row(ui: &Ui, v: &mut View, sub: Option<&str>) {
    ui.row(L::new().w(FILL).gap(12.0).align(Align::Center), |ui| {
        pages::row_text(ui, "Bold text", sub);
        if ui.switch("##bold", &mut v.bold, false) {
            if let Err(e) = look::save_bold(v.bold) {
                v.toast(format!("Could not keep the choice: {e}"));
            }
            ui.request_wakeup(0.0); // the next frame draws with the new weight
        }
    });
}

/// The text size: Normal, Larger, Largest. CUI fixes its scale when the window opens, so the choice is kept in
/// window.ini and a note with Restart now shows while it differs from what this window has.
fn text_size_row(ui: &Ui, d: &Data, v: &mut View, sub: Option<&str>) {
    ui.row(L::new().w(FILL).gap(12.0).align(Align::Center), |ui| {
        pages::row_text(ui, "Text size", sub);
        let names: Vec<&str> = look::TEXT_SIZES.iter().map(|t| t.1).collect();
        let mut i = v.text_size;
        if ui.segmented("##text-size", &names, None, &mut i, false) {
            v.text_size = i;
            if let Err(e) = look::save_text_size(i) {
                v.toast(format!("Could not keep the text size: {e}"));
            }
        }
    });
    if v.text_size != v.text_size_now {
        ui.row(L::new().w(FILL).gap(12.0).align(Align::Center), |ui| {
            pages::secondary(ui, "Applies the next time the window opens.");
            ui.spacer();
            let busy = d.job_busy();
            if ui.button("Restart now", B::new().sm().variant(Variant::Primary).disabled(busy)) {
                match desktop::restart(true) {
                    Ok(()) => cui::frame::close(),
                    Err(e) => v.toast(format!("Could not start a new window: {e}")),
                }
            }
            if busy {
                ui.tooltip("A job is running. It can finish first.");
            }
        });
    }
}

fn prefs_general(ui: &Ui, d: &Data, v: &mut View) {
    ui.column(L::new().w(FILL).gap(10.0), |ui| {
        ui.text("Appearance", T::new().font(Font::MEDIUM).size(15.0));
        style_row(ui, v, Some("Light, dark, or as the system says."));
        accent_row(ui, v, Some("Buttons, switches and the background."));
        bold_row(ui, v, Some("Heavier letters, easier to read."));
        text_size_row(ui, d, v, Some("Makes everything in the window larger."));
    });
    ui.gap(8.0);
    ui.separator();
    ui.gap(8.0);
    ui.column(L::new().w(FILL).gap(10.0), |ui| {
        ui.text("Reminders", T::new().font(Font::MEDIUM).size(15.0));
        reminder_switch(ui, d, v);
    });
    ui.gap(8.0);
    ui.separator();
    ui.gap(8.0);
    ui.column(L::new().w(FILL).gap(10.0), |ui| {
        ui.text("Top bar", T::new().font(Font::MEDIUM).size(15.0));
        top_bar_rows(ui, v);
    });
    ui.gap(8.0);
    ui.separator();
    ui.gap(8.0);
    ui.column(L::new().w(FILL).gap(10.0), |ui| {
        ui.text("Security", T::new().font(Font::MEDIUM).size(15.0));
        let care = d.care.data.as_ref();
        match care.and_then(|c| c.setting("passwords", "password")) {
            None => {
                let p = care.and_then(|c| c.plugin("passwords"));
                let why = p
                    .and_then(|p| p.result.as_ref().and_then(|r| r.note.clone()).or_else(|| p.error.clone()))
                    .unwrap_or_else(|| {
                        "Not available here: it needs polkit's pkexec and pkcheck (package pkexec or polkit).".into()
                    });
                pages::row_text(ui, "Password for root jobs", Some(&why));
            }
            Some(pw) => {
                let busy = d.act_running(Act::Set, Some("password"));
                let ask = pw.options.first().cloned().unwrap_or_else(|| "Ask every time".into());
                let none = pw.options.get(1).cloned().unwrap_or_else(|| "No password".into());
                ui.row(L::new().w(FILL).gap(12.0).align(Align::Center), |ui| {
                    pages::row_text(ui, "Ask for the password", Some(&pw.note));
                    if busy {
                        ui.spinner(14.0, cui::SpinnerStyle::Arc, None);
                    }
                    if ui.switch("##pw", &mut v.ask_password, busy) {
                        let val = if v.ask_password { ask } else { none };
                        v.set_value("password", &val);
                    }
                });
            }
        }
    });
    prefs_more(ui, d, v);
}

/// Care plugins this window has a place for. Any other care plugin's settings are drawn in Preferences by their
/// shape, as the GTK window draws them: on or off, a choice, a number.
const KNOWN_CARE: [&str; 8] =
    ["power", "battery", "passwords", "startup", "memory", "files", "app-data", "system-clean"];

fn prefs_more(ui: &Ui, d: &Data, v: &mut View) {
    let Some(care) = &d.care.data else { return };
    let others: Vec<&model::CarePlugin> =
        care.plugins.iter().filter(|p| !KNOWN_CARE.contains(&p.plugin.as_str())).collect();
    for (k, p) in others.into_iter().enumerate() {
        ui.gap(8.0);
        ui.separator();
        ui.gap(8.0);
        ui.id_scope(1000 + k, |ui| {
            ui.column(L::new().w(FILL).gap(10.0), |ui| {
                let r = p.result.as_ref();
                let fallback = if p.name.is_empty() { p.plugin.as_str() } else { p.name.as_str() };
                let title = r.and_then(|r| r.group.as_deref()).filter(|g| !g.is_empty()).unwrap_or(fallback);
                ui.text(title, T::new().font(Font::MEDIUM).size(15.0));
                if let Some(desc) = r.and_then(|r| r.description.as_deref()) {
                    ui.text(desc, T::new().size(13.0).color(color::TEXT_SECONDARY));
                }
                let settings = r.map_or(&[][..], |r| r.settings.as_slice());
                if settings.is_empty() {
                    let why = r
                        .and_then(|r| r.note.clone())
                        .or_else(|| p.error.clone())
                        .unwrap_or_else(|| "Nothing to set here.".into());
                    ui.text(&why, T::new().size(13.0).color(color::TEXT_MUTED));
                }
                for (j, s) in settings.iter().enumerate() {
                    ui.id_scope(j, |ui| setting_row(ui, d, v, s));
                }
            });
        });
    }
}

/// One care setting by its shape: a switch for on or off, a segmented choice, a slider and Apply for a number
/// (Apply, because a number such as a charge limit may ask for the password).
fn setting_row(ui: &Ui, d: &Data, v: &mut View, s: &model::Setting) {
    let busy = d.act_running(Act::Set, Some(&s.id));
    let name = if s.name.is_empty() { s.id.as_str() } else { s.name.as_str() };
    let note = (!s.note.is_empty()).then_some(s.note.as_str());
    let ok_id = safe_arg(&s.id);
    if matches!(s.value, serde_json::Value::Bool(_)) {
        ui.row(L::new().w(FILL).gap(12.0).align(Align::Center), |ui| {
            pages::row_text(ui, name, note);
            if busy {
                ui.spinner(14.0, cui::SpinnerStyle::Arc, None);
            }
            let mut on = s.value_bool();
            if ui.switch("##set", &mut on, busy || !ok_id) {
                v.set_value(&s.id, if on { "on" } else { "off" });
            }
        });
    } else if !s.options.is_empty() {
        ui.column(L::new().w(FILL).gap(8.0), |ui| {
            pages::row_text(ui, name, note);
            let cur = s.value_str();
            let mut idx = s.options.iter().position(|o| *o == cur).unwrap_or(0);
            let items: Vec<&str> = s.options.iter().map(String::as_str).collect();
            if ui.segmented("##choice", &items, None, &mut idx, false)
                && !busy
                && ok_id
                && let Some(val) = s.options.get(idx)
                && safe_arg(val)
            {
                v.set_value(&s.id, val);
            }
        });
    } else if let Some(cur) = s.value_num() {
        let (min, max) = (s.min.unwrap_or(0.0) as f32, s.max.unwrap_or(100.0) as f32);
        let step = s.step.filter(|x| *x > 0.0).unwrap_or(1.0) as f32;
        let fmt = format!("{}{}", if step < 1.0 { "%.1f" } else { "%.0f" }, s.unit.replace('%', "%%"));
        ui.column(L::new().w(FILL).gap(8.0), |ui| {
            pages::row_text(ui, name, note);
            ui.row(L::new().w(FILL).gap(16.0).align(Align::Center), |ui| {
                let val = v.extra_num.entry(s.id.clone()).or_insert(cur as f32);
                ui.column(L::new().w(FILL), |ui| {
                    ui.slider("##num", val, min, max, step, &fmt);
                });
                let same = (*val as f64 - cur).abs() < (step as f64) / 2.0;
                let text = if step < 1.0 { format!("{:.1}", *val) } else { format!("{:.0}", *val) };
                ui.text(&format!("{text}{}", s.unit), T::new().font(Font::MEDIUM).tabular(true).nowrap(true));
                let label = if busy { "Waiting" } else { "Apply" };
                if ui.button(
                    label,
                    B::new().variant(Variant::Primary).sm().disabled(busy || same || !ok_id).loading(busy),
                ) {
                    v.set_value(&s.id, &text);
                }
            });
        });
    } else {
        pages::row_text(ui, name, Some(&format!("{} (set it with penjing set {} VALUE)", s.value_str(), s.id)));
    }
}

/// One source: its tool and version and where updates come from, or why it is not usable here and a Set up
/// button when penjing can install what it needs.
fn source_row(ui: &Ui, d: &Data, v: &mut View, k: usize, p: &model::PluginRow) {
    let skipped = p.state == "skipped";
    let name = if p.name.is_empty() { p.id.as_str() } else { p.name.as_str() };
    let tool = match (&p.tool, &p.version) {
        (Some(t), Some(ver)) => Some(format!("{t} {ver}")),
        (Some(t), None) if !skipped => Some(t.clone()),
        _ => None,
    };
    let sub = if skipped && !p.setup.is_empty() {
        format!("Not installed. Set up installs {} (the password dialog asks).", p.setup.join(", "))
    } else if skipped {
        format!("Not usable here: {}.", p.why)
    } else {
        let mut parts = vec![];
        parts.extend(tool);
        if let Some(f) = &p.from {
            parts.push(format!("from {f}"));
        }
        if p.state == "off" {
            parts.push("off: never checked or updated".into());
        }
        parts.join(" · ")
    };
    ui.id_scope(k, |ui| {
        ui.row(L::new().w(FILL).gap(12.0).pad_y(6.0).align(Align::Center), |ui| {
            pages::row_text(ui, name, Some(&sub));
            if skipped && !p.setup.is_empty() {
                let label = format!("Set up {name}");
                let running = d.job_label() == Some(label.as_str());
                if ui.button("Set up", B::new().sm().variant(Variant::Primary).loading(running).disabled(d.job_busy()))
                    && safe_arg(&p.id)
                {
                    let note = p
                        .setup_note
                        .clone()
                        .unwrap_or_else(|| format!("{name} is set up: penjing checks it from now on."));
                    v.ask(
                        Confirm::SetupSource { id: p.id.clone(), name: name.to_string(), note },
                        ask::setup_source(p),
                    );
                }
                return;
            }
            if skipped {
                return;
            }
            let busy = d.act_running(Act::Enable, Some(&p.id));
            if ui.switch("##src", &mut v.plugin_on[k], busy) {
                if !safe_arg(&p.id) {
                    v.plugin_on[k] = !v.plugin_on[k];
                    return;
                }
                let on = v.plugin_on[k];
                let label = if on { "enabled" } else { "disabled" };
                v.act(Act::Enable, &p.id, label, argv(&[if on { "enable" } else { "disable" }, &p.id]));
            }
        });
    });
}

fn prefs_sources(ui: &Ui, d: &Data, v: &mut View) {
    ui.text(
        "Where updates come from. A source that is off is never checked or updated.",
        T::new().color(color::TEXT_SECONDARY),
    );
    ui.gap(4.0);
    let Some(pl) = &d.plugins.data else {
        let s = if d.plugins.busy() { "Asking the engine ..." } else { "Could not list the plugins." };
        ui.text(s, T::new().color(color::TEXT_MUTED));
        return;
    };
    v.plugin_on.resize(pl.plugins.len(), false);
    let on = |id: &str| pl.plugins.iter().any(|p| p.id == id && p.state != "skipped");
    for (k, p) in pl.plugins.iter().enumerate() {
        // Care plugins are part of the app, not sources; and one system package manager is enough to show.
        let other_system = (p.id == "pacman" && on("system")) || (p.id == "system" && on("pacman"));
        if p.kind == "care" || (p.state == "skipped" && other_system) {
            continue;
        }
        source_row(ui, d, v, k, p);
    }

    ui.gap(10.0);
    ui.separator();
    ui.gap(8.0);
    ui.text("Official repositories", T::new().font(Font::MEDIUM).size(15.0));
    ui.text(
        "Vendors' own signed repositories: their apps update with System packages.",
        T::new().size(13.0).color(color::TEXT_SECONDARY),
    );
    let Some(r) = &d.repos.data else {
        let s = if d.repos.busy() {
            "Looking ..."
        } else if d.repos.err.is_empty() {
            ""
        } else {
            d.repos.err.as_str()
        };
        ui.text(s, T::new().size(13.0).color(color::TEXT_MUTED));
        return;
    };
    let here: Vec<&model::Vendor> = r.vendors.iter().filter(|x| x.added || x.existing.is_some()).collect();
    if here.is_empty() {
        ui.text("None set up here yet.", T::new().size(13.0).color(color::TEXT_MUTED));
    }
    for (k, x) in here.iter().enumerate() {
        let what = match (&x.version, x.installed) {
            (Some(ver), true) => format!("{} {ver}", x.package),
            _ => format!("{} not installed", x.package),
        };
        let place = if x.added {
            format!("added by penjing, {}", x.file)
        } else {
            format!("set up in {}", x.existing.as_deref().unwrap_or(""))
        };
        ui.id_scope(2000 + k, |ui| {
            ui.row(L::new().w(FILL).gap(12.0).pad_y(6.0).align(Align::Center), |ui| {
                pages::row_text(ui, &x.name, Some(&format!("{what} · {place}")));
                ui.icon(icon::LOCK, 16.0, color::ACCENT);
            });
        });
    }
    ui.gap(4.0);
    if ui.button("Get apps from their makers", B::new().sm().icon(icon::DOWNLOAD)) {
        v.prefs_open = false;
        v.page = crate::state::Page::Apps;
        v.apps.tab = 1;
    }
}

/// What penjing changed (penjing history): newest first, who asked, the command, how it ended, and what the
/// plugins reported.
fn prefs_history(ui: &Ui, d: &Data, v: &mut View) {
    ui.row(L::new().w(FILL).gap(10.0).align(Align::Center), |ui| {
        ui.column(L::new().w(FILL), |ui| {
            ui.text(
                "Every change penjing made: from this window, the command line, or an agent.",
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
    ui.gap(4.0);
    let Some(h) = &d.history.data else {
        let s = if d.history.busy() {
            "Reading ..."
        } else if d.history.err.is_empty() {
            ""
        } else {
            d.history.err.as_str()
        };
        ui.text(s, T::new().color(color::TEXT_MUTED));
        return;
    };
    if h.history.is_empty() {
        ui.text("Nothing changed through penjing yet.", T::new().color(color::TEXT_MUTED));
        return;
    }
    for (k, r) in h.history.iter().enumerate() {
        ui.id_scope(3000 + k, |ui| {
            ui.column(L::new().w(FILL).gap(3.0).pad_y(6.0), |ui| {
                ui.row(L::new().w(FILL).gap(8.0).align(Align::Center), |ui| {
                    let (mark, c) =
                        if r.result == "done" { (icon::CHECK, color::ACCENT) } else { (icon::X, color::DANGER) };
                    ui.icon(mark, 14.0, c);
                    let who = match r.who.as_str() {
                        "window" => "window",
                        "agent" => "agent",
                        _ => "command line",
                    };
                    ui.badge(who, None, cui::ControlSize::Sm, Tone::Neutral);
                    ui.text(&format!("penjing {}", r.command.join(" ")), T::new().font(Font::MEDIUM).nowrap(true));
                });
                let time = r.time.rsplit_once(' ').map_or(r.time.as_str(), |(t, _)| t);
                ui.text(time, T::new().size(12.0).color(color::TEXT_MUTED));
                for n in r.notes.iter().take(6) {
                    ui.text(n, T::new().size(12.5).color(color::TEXT_SECONDARY));
                }
                if r.notes.len() > 6 {
                    ui.text(&format!("and {} more", r.notes.len() - 6), T::new().size(12.5).color(color::TEXT_MUTED));
                }
                if let Some(e) = &r.error {
                    ui.text(e, T::new().size(12.5).color(color::DANGER));
                }
            });
        });
    }
}

fn prefs_about(ui: &Ui, d: &Data, v: &mut View) {
    ui.column(L::new().w(FILL).gap(12.0).align(Align::Center).pad_y(8.0), |ui| {
        if let Some(b) = v.bonsai {
            ui.image(b, px(88.0), px(88.0));
        }
        ui.text("Penjing", T::new().font(Font::DISPLAY).size(24.0));
        if !d.version.is_empty() {
            ui.badge(&d.version, None, cui::ControlSize::Md, Tone::Neutral);
        }
        if let Some(n) = d.remind.data.as_ref().and_then(Remind::newer) {
            ui.row(L::new().gap(6.0).align(Align::Center), |ui| {
                ui.text(&format!("Penjing {} is out.", n.version), T::new().size(13.0).color(color::ACCENT_STRONG));
                if ui.button("See what is new", B::new().sm().variant(Variant::Link)) {
                    v.q.push(Cmd::MoreInfo { appstream: None, homepage: Some(n.url.clone()) });
                }
            });
        }
        whats_new(ui, v);
        ui.row(L::new().gap(8.0).pad_top(6.0), |ui| {
            if ui.button("How to use Penjing", B::new().icon(icon::CIRCLE_HELP)) {
                welcome::open_guide(v);
            }
            if ui.button("Show the welcome again", B::new().variant(Variant::Ghost)) {
                v.prefs_open = false;
                v.welcome_remember = true;
                welcome::open(v, 0);
            }
        });
        let center = |s: &str, size: f32, c: Color| ui.text(s, T::new().align(cui::TextAlign::Center).size(size).color(c));
        center("Updates everything on your Linux laptop, from any source, and looks after it: power, battery, memory, startup apps, cleanup and big files.", 0.0, color::TEXT_SECONDARY);
        center("Penjing is the Chinese art of shaping miniature trees, the art bonsai came from: small, patient care that keeps something healthy for years.", 12.0, color::TEXT_MUTED);
        center("This window: CUI, driven from Rust.", 12.0, color::TEXT_MUTED);
    });
}

/// What is new in this Penjing, from the changelog built into the window.
fn whats_new(ui: &Ui, v: &mut View) {
    let items = crate::changes::of(crate::changes::VERSION);
    if items.is_empty() {
        return;
    }
    ui.column(L::new().w(FILL).gap(8.0).pad_top(6.0).align(Align::Start), |ui| {
        ui.separator();
        ui.text(&format!("What is new in {}", crate::changes::VERSION), T::new().font(Font::MEDIUM).size(15.0));
        for (i, it) in items.iter().enumerate() {
            ui.id_scope(i, |ui| {
                ui.column(L::new().w(FILL).gap(2.0), |ui| {
                    if !it.title.is_empty() {
                        ui.text(&it.title, T::new().font(Font::MEDIUM).size(13.5));
                    }
                    ui.text(&it.text, T::new().size(13.0).color(color::TEXT_SECONDARY));
                });
            });
        }
        if ui.button("All changes", B::new().sm().variant(Variant::Link)) {
            v.q.push(Cmd::MoreInfo { appstream: None, homepage: Some(crate::changes::ALL.into()) });
        }
        ui.separator();
    });
}

pub(crate) fn preferences(ui: &Ui, d: &Data, v: &mut View) {
    let mut open = v.prefs_open;
    if v.prefs_open && v.prefs_tab == 1 && d.repos.data.is_none() && !d.repos.busy() && d.repos.err.is_empty() {
        v.read(ReadKind::Repos);
    }
    if v.prefs_open && v.prefs_tab == 2 && d.history.data.is_none() && !d.history.busy() && d.history.err.is_empty() {
        v.read(ReadKind::History);
    }
    ui.dialog("Preferences", &mut open, None, 560.0, |ui| {
        ui.segmented("prefs-tab", &["General", "Sources", "History", "About"], None, &mut v.prefs_tab, true);
        ui.gap(6.0);
        // 420 px tall, less in a short window (at 760x560 a 420 px list ran past the dialog's bottom edge).
        let h = (ui.viewport().1 - 230.0).clamp(280.0, 420.0);
        let fade = Some(ui.token_color(cui::Token::SurfaceRaised));
        ui.scroll_fade("prefs-scroll", px(h), 4.0, fade, |ui| match v.prefs_tab {
            0 => prefs_general(ui, d, v),
            1 => prefs_sources(ui, d, v),
            2 => prefs_history(ui, d, v),
            _ => prefs_about(ui, d, v),
        });
    });
    v.prefs_open = open;
}
