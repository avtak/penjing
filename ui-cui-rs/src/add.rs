//! Add an app: a link or a downloaded file in, a manifest preview out, then Save. As the GTK window's
//! `add_dialog`: the engine does the finding (`penjing add LINK --json`) and the saving (`penjing save-app`, the
//! manifest, maybe edited, on stdin); this only shows it.

use crate::added::{Added, RepoDraft, fingerprint_groups};
use crate::cui::{
    Align, B, Color, ControlSize, FILL, Font, InputOpts, L, SpinnerStyle, T, TextBuf, Tone, Ui, Variant, color, icon,
    px,
};
use crate::engine::Task;
use crate::model;
use crate::util::safe_arg;
use crate::{Act, Cmd, Confirm, Data, ReadKind, View, argv, ask};

pub struct AddView {
    pub open: bool,
    link: TextBuf,
    manifest: TextBuf,
    /// The lookup running, and the link it is for.
    lookup: Option<(Task, String)>,
    found: Option<Added>,
    /// The link `found` answers.
    found_link: String,
    notes: String,
    /// A file chooser open beside the window.
    choosing: Option<crate::desktop::Chooser>,
}

/// The longest manifest the dialog shows and saves (one cut short would be saved cut short).
const MAX_MANIFEST: usize = 256 * 1024;

impl AddView {
    pub fn new() -> Self {
        Self {
            open: false,
            link: TextBuf::new(2048),
            manifest: TextBuf::new(MAX_MANIFEST),
            lookup: None,
            found: None,
            found_link: String::new(),
            notes: String::new(),
            choosing: None,
        }
    }
    pub fn busy(&self) -> bool {
        self.lookup.is_some() || self.choosing.is_some()
    }
    /// Closes a file chooser still open (the window is closing).
    pub fn close_chooser(&mut self) {
        if let Some(c) = self.choosing.take() {
            c.cancel();
        }
    }
}

/// Opens the dialog; with a link, looks it up at once (Add on a found source).
pub fn open(v: &mut View, prefill: Option<&str>) {
    let a = &mut v.add;
    a.open = true;
    a.found = None;
    a.notes.clear();
    a.lookup = None; // an answer still on its way is for what the dialog showed before: drop it
    if let Some(link) = prefill {
        a.link.set(link);
        v.q.push(Cmd::AddLookup(link.to_string()));
    }
}

pub fn lookup(d: &Data, v: &mut View, link: &str) {
    let a = &mut v.add;
    let what = link.trim();
    if what.is_empty() || a.lookup.as_ref().is_some_and(|(_, l)| l == what) {
        return;
    }
    if !safe_arg(what) {
        a.notes = "Paste a link (https://...) or the full path of a downloaded file.".into();
        return;
    }
    a.found = None;
    a.notes = "Looking for where new versions come from ...".into();
    // A lookup for another link may still run: it is dropped, and its answer with it.
    a.lookup = Some((d.eng.read(&["add", what, "--json"], std::time::Duration::from_secs(180)), what.to_string()));
}

pub fn poll(_d: &Data, v: &mut View) {
    let a = &mut v.add;
    if !a.open
        && let Some(c) = a.choosing.take()
    {
        c.cancel(); // the dialog it was for is closed
    }
    if a.choosing.as_ref().is_some_and(crate::desktop::Chooser::is_finished)
        && let Some(c) = a.choosing.take()
    {
        match c.join() {
            Ok(Some(path)) => {
                a.link.set(&path);
                v.q.push(Cmd::AddLookup(path));
                return;
            }
            Ok(None) => {}
            Err(why) => a.notes = why,
        }
    }
    if !a.lookup.as_ref().is_some_and(|(t, _)| t.done()) {
        return;
    }
    let Some((t, link)) = a.lookup.take() else { return };
    if a.link.text().trim() != link {
        return; // the field was changed meanwhile: this answer is not for what it shows
    }
    match model::parse::<Added>(&t.stdout()) {
        Some(added) if added.error.is_none() && added.toml.len() > MAX_MANIFEST => {
            a.notes = "The drafted manifest is too long to show here; add it with penjing add in a terminal.".into();
        }
        Some(added) if added.error.is_none() => {
            a.notes = added.notes.iter().map(|n| format!("• {n}")).collect::<Vec<_>>().join("\n");
            a.manifest.set(&added.toml);
            a.found_link = link;
            a.found = Some(added);
        }
        Some(added) => a.notes = added.error.unwrap_or_else(|| "Nothing found.".into()),
        None => {
            let why = t.last();
            a.notes = if why.is_empty() { "penjing add gave no answer.".into() } else { why };
        }
    }
}

/// `penjing save-app` finished (the manifest only, no file to install).
pub fn saved(ui: &Ui, _d: &mut Data, v: &mut View, ok: bool, msg: &str, id: &str, installed: bool) {
    if !ok {
        v.add.notes = msg.to_string();
        return;
    }
    v.add.open = false;
    ui.toast(msg, None, Tone::Success);
    if installed {
        v.read(ReadKind::Check);
    } else if safe_arg(id) {
        v.job(format!("Install {id}"), argv(&["update", "-p", "github-release", "-y", "--no-summary", id]), None);
    }
}

pub fn dialog(ui: &Ui, d: &Data, v: &mut View) {
    let mut open = v.add.open;
    let edge = v.edge;
    let saving = d.act_running(Act::SaveApp, None);
    ui.dialog("Add an app", &mut open, None, 640.0, |ui| {
        let a = &mut v.add;
        let mut look = false;
        // The card of an app on Flathub needs the room: what it answers is not explained or looked up again.
        let answered =
            a.found.as_ref().is_some_and(|f| f.flathub.is_some()) && a.link.text().trim() == a.found_link;
        if !answered {
        ui.text("Paste a link: the app's GitHub page, its page on Flathub, its download page, the link behind its Download button, or its update feed. Or choose a downloaded .rpm, .deb, .AppImage or .tar.gz file.",
            T::new().color(color::TEXT_SECONDARY));
        }
        ui.row(L::new().w(FILL).gap(8.0).align(Align::End), |ui| {
            ui.column(L::new().w(FILL), |ui| {
                let o = InputOpts { label: Some("Link or file"), placeholder: Some("https://github.com/owner/app"), icon: Some(icon::LINK),
                    autofocus: true, disabled: a.busy(), ..Default::default() };
                if ui.input("add-link", &mut a.link, o).submitted {
                    look = true;
                }
            });
            if ui.icon_button(icon::FOLDER_OPEN, B::new().tooltip("Choose a downloaded file").disabled(a.busy()).loading(a.choosing.is_some())) {
                let parent = crate::desktop::WINDOW.load(std::sync::atomic::Ordering::Acquire);
                let globs = ["*.rpm", "*.deb", "*.AppImage", "*.appimage", "*.tar.gz", "*.tar.xz", "*.tar.zst", "*.tgz"];
                a.choosing = Some(crate::desktop::choose_file("Choose the downloaded file", "Apps (.rpm, .deb, .AppImage, .tar.gz)", &globs, parent));
            }
        });
        if !answered {
            ui.row(L::new().w(FILL).gap(12.0).align(Align::Center).justify(crate::cui::Justify::End), |ui| {
                if a.busy() {
                    ui.spinner(16.0, SpinnerStyle::Arc, Some(color::ACCENT));
                }
                if ui.button("Look it up", B::new().variant(Variant::Primary).disabled(a.busy() || a.link.text().trim().is_empty())) {
                    look = true;
                }
            });
        }
        if !a.notes.is_empty() {
            ui.text(&a.notes, T::new().size(13.0));
        }
        let mut save = false;
        let mut add_repo = false;
        let mut install = None;
        if let Some((r, f)) = a.found.as_ref().and_then(|f| f.repo.as_ref().map(|r| (r, f))) {
            repo_card(ui, r, edge);
            let busy = d.job_busy();
            // A downloaded file of the vendor's: installing just it stays possible, as the second choice.
            let file_too = f.file.is_some() && !f.toml.is_empty();
            let can_add = r.blocked.is_none() && !(r.installed && (r.added || r.existing.is_some()));
            if can_add || file_too {
                ui.dialog_footer(|ui| {
                    if file_too && ui.button("Install this file only", B::new().disabled(busy || saving).tooltip("No updates: Penjing cannot check for new versions of a file")) {
                        save = true;
                    }
                    if can_add {
                        let label = if r.added || r.existing.is_some() { "Install from it" } else { "Add repository and install" };
                        if ui.button(label, B::new().variant(Variant::Primary).icon(icon::DOWNLOAD).disabled(busy)) {
                            add_repo = true;
                        }
                    }
                });
            }
        } else if let Some(app) = a.found.as_ref().and_then(|f| f.flathub.as_ref()) {
            let logo = a.found.as_ref().and_then(|f| f.icon.as_deref());
            let picture = |ui: &Ui| crate::apps::icon_or(ui, &mut v.apps, logo, 34.0, icon::PACKAGE);
            crate::flathub::card(ui, app, edge, !a.notes.is_empty(), picture, &mut v.q);
            if crate::flathub::buttons(ui, app, d.job_busy()) {
                install = Some(app.clone());
            }
        } else if let Some(f) = &a.found {
            will_save(ui, &mut v.apps, f);
            ui.textarea("add-toml", &mut a.manifest, InputOpts { height: 230.0, disabled: saving, ..Default::default() });
            let label = if f.file.is_some() {
                "Save and install this file"
            } else if f.installed {
                "Save"
            } else {
                "Save and install"
            };
            ui.dialog_footer(|ui| {
                if ui.button(label, B::new().variant(Variant::Primary).loading(saving).disabled(d.job_busy())) && !saving {
                    save = true;
                }
            });
        }
        if look {
            let link = a.link.text();
            v.q.push(Cmd::AddLookup(link));
        }
        if save {
            save_it(v);
        }
        if add_repo {
            add_repo_job(v);
        }
        if let Some(app) = install {
            crate::flathub::ask_install(v, &app);
        }
    });
    v.add.open = open && v.add.open; // Save may have closed it
}

/// The app's logo above its manifest.
fn will_save(ui: &Ui, apps: &mut crate::apps::AppsView, f: &Added) {
    ui.row(L::new().w(FILL).gap(12.0).align(Align::Center), |ui| {
        crate::apps::icon_or(ui, apps, f.icon.as_deref(), 34.0, icon::PACKAGE);
        ui.text(
            "This is what Penjing will save. You can change any line before you save.",
            T::new().size(12.5).color(color::TEXT_SECONDARY),
        );
    });
}

fn save_it(v: &mut View) {
    let a = &mut v.add;
    let Some(f) = a.found.clone() else { return };
    if a.link.text().trim() != a.found_link {
        a.notes = "The link changed since it was looked up: press Look it up first.".into();
        return;
    }
    let toml = a.manifest.text();
    let Some(id) = model::manifest_id(&toml) else {
        a.notes = "The manifest needs an id line, such as id = \"app\".".into();
        return;
    };
    if let Some(file) = &f.file {
        // Installing a file asks for the password: a job with the live log.
        if !file.starts_with('/') {
            a.notes = "The engine named a file that is not a full path; save it from a terminal.".into();
            return;
        }
        a.open = false;
        v.job(format!("Add {id}"), argv(&["save-app", "--install-file", file]), Some(toml));
        return;
    }
    v.q.push(Cmd::Act {
        kind: Act::SaveApp,
        arg: id,
        label: String::new(),
        args: argv(&["save-app"]),
        input: Some(toml),
        flag: f.installed,
    });
}

/// A vendor's official repository: who, where, which key, what gets installed.
fn repo_card(ui: &Ui, r: &RepoDraft, edge: Color) {
    crate::pages::inset(ui, edge, L::new().w(FILL).pad(18.0).gap(10.0), |ui| {
        ui.row(L::new().w(FILL).gap(10.0).align(Align::Center), |ui| {
            ui.icon(icon::LOCK, 18.0, color::ACCENT);
            ui.text(&r.name, T::new().font(Font::MEDIUM).size(17.0));
            ui.spacer();
            ui.badge("Official signed repository", Some(icon::CIRCLE_CHECK), ControlSize::Sm, Tone::Neutral);
        });
        let mut addr = r.url.clone();
        for x in [&r.suite, &r.components] {
            if !x.is_empty() {
                addr.push(' ');
                addr.push_str(x);
            }
        }
        field(ui, "Repository", &addr, false);
        field(ui, "Signing key", &r.key_url, false);
        let fprs: Vec<String> = r.fingerprints.iter().map(|f| fingerprint_groups(f)).collect();
        field(ui, if fprs.len() > 1 { "Fingerprints" } else { "Fingerprint" }, &fprs.join("\n"), true);
        let pkg = match &r.version {
            Some(v) => format!("{} (installed: {v})", r.package),
            None => r.package.clone(),
        };
        field(ui, "Package", &pkg, false);
        match &r.existing {
            Some(f) if !r.added => field(ui, "Set up in", f, false),
            _ => field(ui, if r.added { "Added as" } else { "Will be added as" }, &r.file, false),
        }
    });
    let say = if r.blocked.is_some() {
        "Nothing to do here until that file checks signatures again.".to_string()
    } else if r.installed && (r.added || r.existing.is_some()) {
        format!("{} updates with System packages already. Nothing to do.", r.name)
    } else {
        "Penjing checks the key against the pinned fingerprint before anything changes. The password dialog asks for the repository, and may ask again for the install.".to_string()
    };
    ui.text(&say, T::new().size(12.5).color(color::TEXT_SECONDARY));
}

pub fn field(ui: &Ui, label: &str, value: &str, mono: bool) {
    ui.row(L::new().w(FILL).gap(12.0), |ui| {
        ui.text(label, T::new().size(12.5).color(color::TEXT_SECONDARY).width(px(110.0)));
        let t = T::new().size(13.0).width(FILL);
        ui.text(value, if mono { t.font(Font::MONO) } else { t });
    });
}

/// Add repository and install: `penjing repo add ID -y` as a job with the live log (it asks for the password).
fn add_repo_job(v: &mut View) {
    let a = &mut v.add;
    let Some(r) = a.found.as_ref().and_then(|f| f.repo.clone()) else { return };
    if a.link.text().trim() != a.found_link {
        a.notes = "The link changed since it was looked up: press Look it up first.".into();
        return;
    }
    // The id goes to the engine as an argument: only a catalogue id, never something it could read as an option.
    if r.id.is_empty()
        || !r.id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        || r.id.starts_with('-')
    {
        a.notes = "The engine named a repository id Penjing does not accept.".into();
        return;
    }
    // The question comes on top of this dialog; Add repository and install closes it, Cancel leaves it open.
    let existing = r.added || r.existing.is_some();
    v.ask(
        Confirm::AddRepo { id: r.id.clone(), name: r.name.clone() },
        ask::add_repo(&r.id, &r.name, &r.package, existing),
    );
}
