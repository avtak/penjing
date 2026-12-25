//! One frame: the window's own edge and title area, then every part of the window in order.

use crate::Data;
use crate::answers::{exec, poll};
use crate::confirm::{confirmation, log_panel};
use crate::cui::{Align, B, Dir, FILL, Font, Key, L, MOD_PRIMARY, ThemeMode, Ui, Variant, color, icon, px};
use crate::prefs::preferences;
use crate::sidebar::{NARROW_BELOW, page_keys, sidebar};
use crate::state::{App, Page, ReadKind, View};
use crate::status::poll_system;
use crate::{add, apps, cui, desktop, look, pages, storage, tray, welcome};
use std::thread::JoinHandle;

/// Between the window's edge and the sidebar. The two corners share one centre, so the line between them is as wide
/// in the curve as along the sides: the outer radius is the inner one plus the gap.
pub(crate) const FRAME_GAP: f32 = 10.0;

/// Corner radius of the window, in points; the same in CUI's shape and in the edge drawn along it.
pub(crate) const FRAME_RADIUS: f32 = pages::CARD_RADIUS + FRAME_GAP;

/// How far down from the window's top a press on empty space moves the window.
const TITLE_HEIGHT: f32 = 52.0;

/// Minimise, maximise and close, at the top right, as GNOME's own apps show them.
fn window_buttons(ui: &Ui, maximized: bool) {
    ui.row(
        L::new().w(FILL).h(px(34.0)).gap(6.0).pad_right(2.0).align(Align::Center).justify(cui::Justify::End),
        |ui| {
            let b = || B::new().variant(Variant::Ghost).sm();
            if ui.icon_button(icon::MINUS, b().tooltip("Minimise")) {
                cui::frame::minimize();
            }
            let (i, tip) = if maximized { (icon::COPY, "Restore") } else { (icon::SQUARE, "Maximise") };
            if ui.icon_button(i, b().tooltip(tip)) {
                cui::frame::toggle_maximize();
            }
            if ui.icon_button(icon::X, b().tooltip("Close")) {
                cui::frame::close();
            }
        },
    );
}

/// A press on empty space near the top moves the window, a double press maximises it, a right press opens the
/// window manager's menu, as on a title bar. `backdrop` is (hovered, pressed) of the backdrop canvas, which is
/// under every widget: a press on a button or a row is theirs, not the backdrop's.
fn title_area_input(ui: &Ui, v: &mut View, backdrop: (bool, bool)) {
    let (x, y) = ui.mouse_pos();
    let (hovered, pressed) = backdrop;
    if y > TITLE_HEIGHT || !hovered || v.modal_open() {
        return;
    }
    if ui.mouse_pressed(true) {
        cui::frame::window_menu();
    } else if pressed {
        // A double press: soon after the last one, and in the same place (not the end of a short drag).
        let now = ui.time();
        let (px, py) = v.title_pressed_pos;
        if now - v.title_pressed_at < 0.4 && (x - px).abs() < 5.0 && (y - py).abs() < 5.0 {
            v.title_pressed_at = f64::NEG_INFINITY;
            cui::frame::toggle_maximize();
        } else {
            v.title_pressed_at = now;
            v.title_pressed_pos = (x, y);
            cui::frame::begin_move();
        }
    }
}

fn first_frame(ui: &Ui, app: &mut App) {
    if let Some(w) = ui.x11_window() {
        desktop::WINDOW.store(w, std::sync::atomic::Ordering::Release);
    }
    app.v.bonsai = ui.image_create(144, 144, include_bytes!("../assets/bonsai-144.rgba"));
    if !app.theme_from_env {
        let dark = match app.v.style {
            0 => false,
            1 => true,
            _ => app.dark_hint.take().and_then(|h| h.join().ok()).unwrap_or(false),
        };
        ui.set_theme_mode(if dark { ThemeMode::Dark } else { ThemeMode::Light });
    }
    let reduced = app.motion_hint.take().and_then(|h| h.join().ok()).unwrap_or(false);
    app.v.reduced_motion = reduced;
    ui.set_reduced_motion(reduced);
    // Persian: a system font with Arabic-script letters behind CUI's Latin fonts (shaped with CUI_TEXT_SHAPING).
    let fonts = app.font_hint.take().and_then(|h| h.join().ok()).unwrap_or_default();
    if let Some(path) = fonts.persian
        && let Some(fa) = ui.load_font(&path.to_string_lossy())
    {
        for role in [Font::BODY, Font::MEDIUM, Font::DISPLAY] {
            ui.add_font_fallback(role, fa);
        }
        app.weight.persian = Some(fa);
    }
    app.weight.heavy_path = fonts.heavy_inter;
}

/// Bold text on or off, when it changed (also at the start). On: body text uses Inter Medium, and the labels a
/// heavier Inter (SemiBold or Bold) if the system has one, otherwise they stay Inter Medium. Off: CUI's own
/// roles again. Persian letters follow whichever font is in use.
fn apply_weight(ui: &Ui, app: &mut App) {
    let on = app.v.bold;
    let w = &mut app.weight;
    if w.applied == on {
        return;
    }
    w.applied = on;
    if !on {
        ui.set_font_role(Font::BODY, Font::INTER_REGULAR);
        ui.set_font_role(Font::MEDIUM, Font::INTER_MEDIUM);
        return;
    }
    if w.heavy.is_none()
        && let Some(path) = w.heavy_path.take()
        && let Some(h) = ui.load_font(&path.to_string_lossy())
    {
        if let Some(fa) = w.persian {
            ui.add_font_fallback(h, fa);
        }
        w.heavy = Some(h);
    }
    ui.set_font_role(Font::BODY, Font::INTER_MEDIUM);
    ui.set_font_role(Font::MEDIUM, w.heavy.unwrap_or(Font::INTER_MEDIUM));
}

/// PENJING_CUI_FRAMES=1: every 30 frames, the time between frames and the time spent building one, on stderr.
fn frame_stats(app: &mut App, built: std::time::Duration) {
    let now = std::time::Instant::now();
    let s = &mut app.stats;
    if let Some(last) = s.last {
        s.gaps += (now - last).as_secs_f64();
        s.build += built.as_secs_f64();
        s.n += 1;
        if s.n == 30 {
            eprintln!("frames: {:.1} ms apart, {:.2} ms to build", s.gaps / 30.0 * 1000.0, s.build / 30.0 * 1000.0);
            (s.gaps, s.build, s.n) = (0.0, 0.0, 0);
        }
    }
    s.last = Some(now);
}

#[derive(Default)]
pub(crate) struct Stats {
    pub(crate) on: bool,
    pub(crate) last: Option<std::time::Instant>,
    pub(crate) gaps: f64,
    pub(crate) build: f64,
    pub(crate) n: u32,
}

pub(crate) fn frame(ui: &Ui, app: &mut App) {
    let t0 = std::time::Instant::now();
    frame_inner(ui, app);
    if app.stats.on {
        frame_stats(app, t0.elapsed());
    }
}

/// What was asked of the desktop while the window opened: dark or light, and whether it has a top bar.
fn hints_ended(ui: &Ui, app: &mut App) {
    if app.v.dark_hint.as_ref().is_some_and(JoinHandle::is_finished)
        && let Some(h) = app.v.dark_hint.take()
    {
        ui.set_theme_mode(if h.join().unwrap_or(false) { ThemeMode::Dark } else { ThemeMode::Light });
    }
    if app.v.tray_probe.as_ref().is_some_and(JoinHandle::is_finished)
        && let Some(h) = app.v.tray_probe.take()
    {
        app.v.tray_avail = h.join().unwrap_or(tray::Avail::NoBus);
        // Kept in the top bar: the icon shows while the window is open too, and stays after it.
        if app.v.keep_in_tray && app.v.tray_avail == tray::Avail::Yes {
            tray::start();
        }
    }
}

fn shortcuts(ui: &Ui, d: &Data, v: &mut View) {
    if ui.wants_keyboard() {
        return;
    }
    if ui.shortcut(MOD_PRIMARY, Key::Comma) {
        v.prefs_open = true;
    }
    if !v.modal_open() {
        if ui.shortcut(MOD_PRIMARY, Key::F) {
            v.find.ask();
        }
        page_keys(ui, d, v);
    }
    if ui.shortcut(MOD_PRIMARY, Key::R) && !d.job_busy() {
        v.read(ReadKind::Check);
        v.read(ReadKind::Care);
    }
    if ui.shortcut(MOD_PRIMARY, Key::L) {
        v.log_open = !v.log_open;
    }
}

fn frame_inner(ui: &Ui, app: &mut App) {
    if app.first {
        app.first = false;
        first_frame(ui, app);
    }
    let (edge, tint) = look::apply(ui, app.v.accent);
    app.v.edge = edge;
    apply_weight(ui, app);
    poll(ui, app);
    poll_system(ui, &mut app.d);
    // A later start: Files' Open With, a link, or the top bar icon asking for a section. Showing the window is
    // already done by the inbox.
    for req in app.inbox.as_ref().map(desktop::Inbox::take).unwrap_or_default() {
        match req {
            desktop::Request::Open(link) => add::open(&mut app.v, Some(&link)),
            desktop::Request::Page(p) => app.v.open_page(&p),
            desktop::Request::Show => {}
        }
    }
    hints_ended(ui, app);
    if !app.d.has_battery && app.v.page == Page::Battery {
        app.v.page = Page::Updates;
    }

    let (d, v) = (&app.d, &mut app.v);
    shortcuts(ui, d, v);

    let dark = ui.theme_mode() == ThemeMode::Dark;
    let own_frame = cui::frame::active();
    let mut backdrop = (false, false);
    let maximized = own_frame && cui::frame::maximized();
    ui.boxed(Dir::Stack, L::new().w(FILL).h(FILL).bg(color::BACKGROUND), |ui| {
        // The backdrop is under everything else: the mouse is on it exactly when it is on empty space.
        let b = look::Backdrop { dark, tint, accent: ui.token_color(cui::Token::Accent) };
        backdrop = ui.canvas("backdrop", FILL, FILL, b, look::paint_backdrop);
        ui.row(L::new().w(FILL).h(FILL).align(Align::Stretch).pad(FRAME_GAP), |ui| {
            sidebar(ui, d, v);
            ui.column(L::new().w(FILL).h(FILL).gap(if own_frame { 0.0 } else { 10.0 }), |ui| {
                if own_frame {
                    window_buttons(ui, maximized);
                }
                ui.scroll("page", cui::FIT, 0.0, |ui| {
                    ui.row(L::new().w(FILL).justify(cui::Justify::Center), |ui| {
                        let top = if own_frame { 6.0 } else { 40.0 };
                        let side = if ui.viewport().0 < NARROW_BELOW { 20.0 } else { 44.0 };
                        let l = L::new().w(FILL).max_width(840.0).pad_x(side).pad_top(top).pad_bottom(48.0).gap(20.0);
                        ui.column(l, |ui| match v.page {
                            Page::Updates => pages::updates(ui, d, v),
                            Page::Apps => apps::page(ui, d, v),
                            Page::Cleanup => pages::cleanup(ui, d, v),
                            Page::Storage => storage::page(ui, d, v),
                            Page::Projects => pages::projects(ui, d, v),
                            Page::Memory => pages::memory(ui, d, v),
                            Page::Startup => pages::startup(ui, d, v),
                            Page::Battery => pages::battery(ui, d, v),
                            Page::Health => pages::health(ui, d, v),
                            Page::Backup => pages::backup(ui, d, v),
                        });
                    });
                });
                if v.log_open {
                    ui.column(L::new().w(FILL).pad_left(10.0).pad_top(if own_frame { 10.0 } else { 0.0 }), |ui| {
                        log_panel(ui, d, v);
                    });
                }
            });
        });
        // The window's own edge, along its rounded shape (the window manager draws none).
        if own_frame && !maximized {
            // Tiled to a side, the window has square corners.
            let radius = if cui::frame::square_corners() { 0.0 } else { FRAME_RADIUS };
            ui.column(L::new().w(FILL).h(FILL).radius(radius).border(1.0).border_color(v.edge), |_| {});
        }
    });
    preferences(ui, d, v);
    add::dialog(ui, d, v);
    apps::dialog(ui, d, v);
    crate::older::dialog(ui, d, v);
    welcome::dialog(ui, d, v);
    confirmation(ui, v); // last, so it is on top of Preferences and Add an app
    v.find.done();
    if own_frame {
        title_area_input(ui, &mut app.v, backdrop);
    }

    exec(ui, app);
    // While the engine works, look often; otherwise only for memory and free space, which change by themselves.
    ui.request_wakeup(if app.d.waiting() || app.v.add.busy() || app.v.dark_hint.is_some() { 0.1 } else { 5.0 });
}
