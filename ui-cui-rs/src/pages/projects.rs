//! Projects: each one's language, parts and environments.

use crate::cui::{Align, B, Color, ControlSize, FILL, L, T, Tone, Ui, color, icon, px};
use crate::model::{EnvRow, Project};
use crate::pages::blocks::{
    card_title, command_line, muted, panel, refresh, row_text, size_text, skeletons, title_block,
};
use crate::pages::find::search_field;
use crate::pages::git;
use crate::rows::{fold, inside, legend, letters, split_bar, tile};
use crate::util::{ago, base_name, clip_middle, clip_words, found, home_dir, human, tilde};
use crate::{Cmd, Data, ReadKind, View};

/// Who uses an environment, in words: "Used by web, ml and a Jupyter kernel".
pub fn users_text(e: &EnvRow) -> String {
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
            "Your projects, their git state and the environments they use. Penjing never commits, pulls or pushes.",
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
    ui.row(L::new().w(FILL).gap(10.0).align(Align::Center), |ui| {
        ui.column(L::new().w(FILL), |ui| {
            search_field(ui, v.find, "projects", &mut v.projects_search, "Search projects and environments");
        });
        ui.select("projects-filter", &git::FILTERS, &mut v.projects_filter, Some(170.0));
    });
    let q = v.projects_search.text();
    let mut projs: Vec<&Project> = pm
        .projects
        .iter()
        .filter(|p| {
            found(&q, &[&p.name, &p.path, &p.envs.iter().map(|e| e.label.as_str()).collect::<Vec<_>>().join(" ")])
                && git::fits(v.projects_filter, git::state(d, &p.path))
        })
        .collect();
    let biggest = projs.iter().map(|p| bytes_of(p)).fold(1.0, f64::max);
    projs.sort_by(|a, b| b.modified.unwrap_or(0.0).total_cmp(&a.modified.unwrap_or(0.0)));
    let all = v.folds.is_open("projects:all") || !q.trim().is_empty();
    let shown = if all { projs.len() } else { projs.len().min(PROJECTS_SHOWN) };
    panel(ui, edge, |ui| {
        ui.row(L::new().w(FILL).pad_x(20.0).pad_top(18.0).pad_bottom(8.0).gap(12.0).align(Align::Start), |ui| {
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
            git::fetch_all(ui, d, v);
        });
        if projs.is_empty() {
            let none =
                if d.git.data.is_none() && v.projects_filter > 0 { "Asking git ..." } else { "Nothing matches." };
            ui.column(L::new().pad(20.0), |ui| ui.text(none, T::new().color(color::TEXT_SECONDARY)));
        }
        ui.column(L::new().w(FILL).pad_x(8.0).gap(2.0), |ui| {
            for p in &projs[..shown] {
                project(ui, d, v, p, biggest);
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

    let envs: Vec<&EnvRow> = pm
        .environments
        .iter()
        .filter(|e| found(&q, &[&e.label, &e.path, &e.used_by.join(" "), &e.users.join(" ")]))
        .collect();
    if envs.is_empty() {
        return;
    }
    shared_card(ui, v, &envs);
}

fn bytes_of(p: &Project) -> f64 {
    p.envs.iter().filter_map(|e| e.bytes).sum()
}

/// One project: its name and languages, and opened, its parts.
fn project(ui: &Ui, d: &Data, v: &mut View, p: &Project, biggest: f64) {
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
    let state = git::state(d, &p.path);
    if let Some(b) = state.and_then(|g| g.branch.as_ref()) {
        sub = format!("{}  ·  {sub}", clip_middle(b, 24));
    }
    let bytes = bytes_of(p);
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
            match state {
                Some(g) => git::badges(ui, g),
                None if !p.remote => ui.badge("Only here", None, ControlSize::Sm, Tone::Warning),
                None => {}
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
    if open {
        inside(ui, &key, |ui| project_parts(ui, d, v, p, &key, bytes));
    }
}

fn project_parts(ui: &Ui, d: &Data, v: &mut View, p: &Project, key: &str, bytes: f64) {
    git::inside(ui, d, v, &p.path);
    let sized: Vec<(&str, f64, Color)> = p
        .envs
        .iter()
        .filter_map(|e| Some((e.label.as_str(), e.bytes.filter(|b| *b > 0.0)?, lang(&e.kind, &e.label).2)))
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
    if !p.remote && d.git.data.is_none() {
        muted(ui, "Only on this computer: it has no copy on a server such as GitHub.", 12.5);
    }
    if p.envs.is_empty() {
        muted(ui, "No environment found in its files: nothing was installed for it, or it needs nothing.", 12.5);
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
}

/// The languages and tools many projects use.
fn shared_card(ui: &Ui, v: &mut View, envs: &[&EnvRow]) {
    let edge = v.edge;
    let biggest = envs.iter().filter_map(|e| e.bytes).fold(1.0, f64::max);
    panel(ui, edge, |ui| {
        ui.column(L::new().w(FILL).pad_x(20.0).pad_top(18.0).pad_bottom(8.0), |ui| {
            card_title(ui, "Shared by your projects", "Languages and tools installed once and used by many. \"No link found\" is not the same as unused: a script may still pick it when it runs.");
        });
        ui.column(L::new().w(FILL).pad_x(8.0).pad_bottom(8.0).gap(2.0), |ui| {
            for e in envs {
                shared(ui, v, e, biggest);
            }
        });
    });
}

fn shared(ui: &Ui, v: &mut View, e: &EnvRow, biggest: f64) {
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
    if open {
        inside(ui, &key, |ui| shared_users(ui, e, &key));
    }
}

/// Who uses it, and what brings it back when it is removed.
fn shared_users(ui: &Ui, e: &EnvRow, key: &str) {
    let n = e.used_by.len() + e.users.len();
    for (path, project) in e.used_by.iter().map(|p| (p, true)).chain(e.users.iter().map(|p| (p, false))) {
        ui.row(L::new().w(FILL).pad_y(4.0).gap(10.0).align(Align::Center), |ui| {
            ui.icon(if project { icon::FOLDER } else { icon::SQUARE_TERMINAL }, 15.0, color::TEXT_MUTED);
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
