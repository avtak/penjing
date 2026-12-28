//! penjing-cui: Penjing's window in CUI, driven from Rust. A sidebar with seven sections; every section draws what
//! the engine returns and runs the engine for every action, as the GTK window before it did:
//! `penjing <command> --json`, parsed with serde, off the UI thread. PENJING_BIN overrides the binary.
//!
//! For screenshots and tests: PENJING_CUI_PAGE=updates|cleanup|storage|memory|startup|battery|backup opens that
//! section, PENJING_CUI_PREFS=general|sources|about opens Preferences, PENJING_CUI_LOOK=1 starts Look on Storage,
//! PENJING_CUI_LOG=1 opens the log, PENJING_CUI_ADD=LINK opens Add an app with LINK looked up,
//! PENJING_CUI_DISK=PATH measures free space there. CUI_THEME=light|dark wins over the saved style.
//! PENJING_CUI_FRAMES=1 prints the time between frames and to build one (every 30 frames) on stderr.

#![cfg_attr(not(test), warn(clippy::too_many_lines, clippy::unwrap_used))]

mod add;
mod added;
mod answers;
mod apps;
mod ask;
mod bonsai;
mod changes;
mod confirm;
mod cui;
mod desktop;
mod engine;
mod flathub;
mod frame;
mod get;
mod look;
mod model;
mod older;
mod open_in;
mod packages;
mod pages;
mod past;
mod prefs;
mod rows;
mod sidebar;
mod state;
mod status;
mod storage;
mod tray;
mod util;
mod waits;
mod welcome;

use answers::start_read;
use engine::Engine;
use frame::{FRAME_GAP, FRAME_RADIUS, Stats, frame};
pub use prefs::{accent_row, reminder_switch, style_row};
use sidebar::{MIN_HEIGHT, MIN_WIDTH};
use state::Weight;
pub use state::{Act, Action, App, Cmd, Confirm, Data, Page, Question, ReadKind, Slot, View, argv};
pub use status::memory_from_plugin;

fn main() {
    // A window that a restart started waits for the old one to end, so that it does not hand its start to it.
    desktop::wait_for_previous();
    // Ask the desktop for light or dark and look for a Persian font while the window opens.
    let style = look::load_style();
    // The text size is the window's scale factor, on top of the system's own scale: read before the window opens.
    let text_size = look::load_text_size();
    cui::set_scale_factor(look::TEXT_SIZES[text_size].2);
    let theme_from_env = matches!(std::env::var("CUI_THEME").as_deref(), Ok("light" | "dark"));
    let dark_hint = (style == look::SYSTEM && !theme_from_env).then(|| std::thread::spawn(look::system_prefers_dark));
    let font_hint = Some(std::thread::spawn(look::find_system_fonts));
    let motion_hint = Some(std::thread::spawn(look::reduced_motion));

    let eng = Engine::from_env();
    // `penjing-cui LINK-or-FILE` (Files' Open With gives a file:// URI): a window already open takes it.
    let arg = std::env::args().nth(1).or_else(|| std::env::var("PENJING_CUI_ADD").ok()).filter(|l| !l.is_empty());
    let req = desktop::Request::from_arg(arg.as_deref());
    let inbox = match desktop::claim(eng.bin(), &req) {
        desktop::Start::Handed => {
            eprintln!(
                "Penjing is open already: it was brought to the front{}.",
                if matches!(req, desktop::Request::Open(_)) { ", with Add an app" } else { "" }
            );
            return;
        }
        desktop::Start::First(inbox) => Some(inbox),
        desktop::Start::Alone => None,
    };
    let mut d = Data::new(eng);
    let mut v = View::new(style, text_size);
    first_reads(&mut d, &mut v);
    open_at_start(&mut v, &req);

    cui::os::x11_guard_errors();
    // The window draws its own frame (rounded, no GNOME title bar), unless PENJING_CUI_SYSTEM_FRAME=1.
    if std::env::var_os("PENJING_CUI_SYSTEM_FRAME").is_none() {
        // The whole gap around the sidebar and the page resizes: 6 points were hard to hit.
        cui::request_client_frame(FRAME_RADIUS, FRAME_GAP);
    }
    let app = App {
        d,
        v,
        first: true,
        theme_from_env,
        dark_hint,
        font_hint,
        weight: Weight::default(),
        motion_hint,
        inbox,
        stats: Stats { on: std::env::var_os("PENJING_CUI_FRAMES").is_some(), ..Stats::default() },
    };
    let accent_at_start = app.v.accent;
    let desc = cui::AppDesc {
        title: "Penjing",
        width: 1120,
        height: 760,
        min_width: MIN_WIDTH,
        min_height: MIN_HEIGHT,
        accent: accent_at_start,
        app_id: Some("app.penjing.Penjing"),
    };
    match cui::run(&desc, app, frame) {
        Ok((code, mut app)) => {
            if app.v.keep_in_tray && app.v.tray_avail == tray::Avail::Yes {
                tray::start(); // one running already ends at once
            }
            if let Some(i) = &app.inbox {
                i.release(); // a start from now on opens a new window
            }
            app.v.add.close_chooser();
            finish_job(app);
            std::process::exit(code);
        }
        Err(app) => {
            if let Some(i) = &app.inbox {
                i.release();
            }
            std::process::exit(1)
        }
    }
}

/// What the window asks the engine as it opens.
fn first_reads(d: &mut Data, v: &mut View) {
    for k in [
        ReadKind::LastCheck, // and the check itself when that is old
        ReadKind::Care,
        ReadKind::Plugins,
        ReadKind::Checks,
        ReadKind::Remind,
        ReadKind::Apps,
        ReadKind::Suggestions,
    ] {
        start_read(d, v, k);
    }
    if std::env::var_os("PENJING_CUI_LOOK").is_some() {
        start_read(d, v, ReadKind::Look);
    }
}

/// Where the window opens: the section, dialog or link it was started with, or the welcome the first time.
fn open_at_start(v: &mut View, req: &desktop::Request) {
    if let Ok(p) = std::env::var("PENJING_CUI_PAGE") {
        v.page = Page::ALL.into_iter().find(|x| x.name() == p).unwrap_or(Page::Updates);
    }
    if let Ok(p) = std::env::var("PENJING_CUI_PREFS") {
        v.prefs_open = true;
        v.prefs_tab = match p.as_str() {
            "sources" => 1,
            "history" => 2,
            "about" => 3,
            _ => 0,
        };
    }
    // The welcome, once: the first time the window opens (not when a link, a file or a screenshot hook sends it
    // somewhere else). PENJING_CUI_WELCOME=1|2|3 shows that step without remembering, for screenshots.
    let hooked = *req != desktop::Request::Show
        || [
            "PENJING_CUI_PAGE",
            "PENJING_CUI_PREFS",
            "PENJING_CUI_LOOK",
            "PENJING_CUI_LOG",
            "PENJING_CUI_ADD",
            "PENJING_CUI_UNINSTALL",
        ]
        .iter()
        .any(|k| std::env::var_os(k).is_some());
    let forced = std::env::var("PENJING_CUI_WELCOME").ok().filter(|s| !s.is_empty());
    if let Some(f) = &forced {
        v.welcome_remember = false;
        welcome::open(v, f.parse::<usize>().unwrap_or(1).saturating_sub(1));
    } else if !hooked && !look::welcomed() {
        welcome::open(v, 0);
    }
    // After Penjing updated itself: one line on the Updates page. PENJING_CUI_WHATS_NEW=1 shows it, for screenshots.
    v.whats_new = std::env::var_os("PENJING_CUI_WHATS_NEW").is_some() || (!hooked && changes::new_since_last_start());
    // `penjing-cui LINK-or-FILE`: straight to Add an app; `--page=updates`: that section.
    match req {
        desktop::Request::Open(link) => add::open(v, Some(link)),
        desktop::Request::Page(p) => v.open_page(p),
        desktop::Request::Show => {}
    }
}

/// The window closed while a job runs (an update, a cleanup): let the engine finish rather than leave it with
/// closed pipes, which would kill it at its next line, maybe in the middle of a package operation. What it prints
/// goes to stderr meanwhile.
fn finish_job(app: App) {
    let App { d, .. } = app;
    let Some((task, label)) = d.job else { return };
    eprintln!("penjing-cui: the window closed while \"{label}\" runs; waiting for it to finish.");
    while !task.done() {
        for (_, line) in d.eng.drain_log() {
            eprintln!("{line}");
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    for (_, line) in d.eng.drain_log() {
        eprintln!("{line}");
    }
    eprintln!("penjing-cui: {label}: {}", if task.ok() { "done" } else { "failed" });
}
