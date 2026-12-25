//! Projects: what git says of each. The labels on its row, the lines inside it, and its buttons: Fetch, which only asks the
//! server, and the ways to open it elsewhere. Penjing itself never pulls, pushes or commits.

use crate::cui::{Align, B, ControlSize, FILL, L, Tone, Ui, icon};
use crate::model::GitState;
use crate::pages::blocks::muted;
use crate::util::{ago, safe_arg};
use crate::{Act, Cmd, Data, View, argv, ask};

/// What the list can be narrowed to.
pub const FILTERS: [&str; 5] = ["All projects", "To push", "Behind", "Not committed", "Only here"];

pub fn fits(filter: usize, g: Option<&GitState>) -> bool {
    match filter {
        1 => g.is_some_and(|g| g.to_push() > 0.0),
        2 => g.is_some_and(|g| g.behind > 0.0),
        3 => g.is_some_and(|g| g.not_committed() > 0.0),
        4 => g.is_some_and(|g| g.remote.is_none() && g.error.is_none()),
        _ => true,
    }
}

pub fn state<'a>(d: &'a Data, path: &str) -> Option<&'a GitState> {
    d.git.data.as_ref()?.repos.iter().find(|r| r.path == path)
}

/// The labels at the end of a project's row: the two that matter most.
pub fn labels(g: &GitState) -> Vec<(String, Tone)> {
    if g.error.is_some() {
        return vec![("Not readable".into(), Tone::Warning)];
    }
    let mut v = vec![];
    if g.conflicts > 0.0 {
        v.push(("Conflict".into(), Tone::Danger));
    }
    if g.remote.is_none() {
        v.push(("Only here".into(), Tone::Warning));
    }
    for (n, what, tone) in [
        (g.to_push(), "to push", Tone::Info),
        (g.not_committed(), "not committed", Tone::Neutral),
        (g.behind, "behind", Tone::Neutral),
    ] {
        if n > 0.0 {
            v.push((format!("{n:.0} {what}"), tone));
        }
    }
    v.truncate(2);
    v
}

pub fn badges(ui: &Ui, g: &GitState) {
    for (text, tone) in labels(g) {
        ui.badge(&text, None, ControlSize::Sm, tone);
    }
}

/// "On main, which follows origin/main. 2 commits to push and 1 behind. 3 changed files are not committed."
pub fn sentence(g: &GitState) -> String {
    if let Some(e) = &g.error {
        return format!("Git could not read it: {e}.");
    }
    let count = |n: f64, one: &str, more: &str| ask::plural(n as usize, one, more);
    let mut out = match (&g.branch, &g.upstream) {
        (None, _) => "On no branch.".to_string(),
        (Some(b), Some(u)) => format!("On {b}, which follows {u}."),
        (Some(b), None) if g.remote.is_some() => format!("On {b}, which no server has as a branch to follow."),
        (Some(b), None) => format!("On {b}. It is only on this computer: no copy on a server such as GitHub."),
    };
    match (g.to_push(), g.behind) {
        (0.0, 0.0) if g.upstream.is_some() => out.push_str(" Even with it."),
        (0.0, 0.0) => {}
        (p, 0.0) => out.push_str(&format!(" {} to push.", count(p, "commit", "commits"))),
        (0.0, b) => out.push_str(&format!(" {} behind.", count(b, "commit", "commits"))),
        (p, b) => out.push_str(&format!(" {} to push and {b:.0} behind.", count(p, "commit", "commits"))),
    }
    match (g.changed, g.new) {
        (0.0, 0.0) => {}
        (c, 0.0) => out.push_str(&format!(" {} not committed.", count(c, "changed file", "changed files"))),
        (0.0, n) => {
            out.push_str(&format!(
                " {} git does not know yet.",
                count(n, "new file or folder", "new files or folders")
            ));
        }
        (c, n) => {
            out.push_str(&format!(" {} and {n:.0} new not committed.", count(c, "changed file", "changed files")));
        }
    }
    out
}

/// Inside a project: the sentence, when the server was asked last, and the buttons.
pub fn inside(ui: &Ui, d: &Data, v: &mut View, path: &str) {
    let Some(g) = state(d, path) else { return };
    muted(ui, &sentence(g), 13.0);
    if g.remote.is_some() {
        let when = g.fetched.map_or_else(|| "never".into(), ago);
        muted(ui, &format!("What the server has is as git last heard: {when}."), 12.0);
    }
    ui.row(L::new().w(FILL).pad_top(4.0).pad_bottom(4.0).gap(8.0).wrap(true).align(Align::Center), |ui| {
        if g.remote.is_some() && g.error.is_none() {
            let busy = d.act_running(Act::Fetch, Some(path));
            let tip = "Asks its server what is new. Your files and branches stay as they are.";
            let b = B::new().sm().icon(icon::REFRESH_CW).tooltip(tip).loading(busy);
            if ui.button("Fetch", b.disabled(d.act_running(Act::Fetch, None) && !busy)) && !busy && safe_arg(path) {
                v.act(Act::Fetch, path, "", argv(&["projects", "fetch", path]));
            }
        }
        for a in crate::open_in::apps().iter().take(3) {
            if ui.button(&format!("Open in {}", a.name), B::new().sm().icon(icon::CODE)) {
                v.q.push(Cmd::OpenIn { app: a.name, folder: path.to_string() });
            }
        }
        if let (Some(host), Some(web)) = (&g.host, &g.web)
            && ui.button(&format!("On {host}"), B::new().sm().icon(icon::EXTERNAL_LINK))
        {
            v.q.push(Cmd::MoreInfo { appstream: None, homepage: Some(web.clone()) });
        }
    });
}

/// Every project that has a server, at once.
pub fn fetch_all(ui: &Ui, d: &Data, v: &mut View) {
    let busy = d.act_running(Act::Fetch, Some("*"));
    let tip = "Asks every project's server what is new. Your files and branches stay as they are.";
    let b = B::new().sm().icon(icon::REFRESH_CW).tooltip(tip).loading(busy);
    if ui.button("Fetch all", b.disabled(d.git.data.is_none() || (d.act_running(Act::Fetch, None) && !busy))) && !busy {
        v.act(Act::Fetch, "*", "", argv(&["projects", "fetch"]));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn g(ahead: f64, behind: f64, changed: f64, new: f64) -> GitState {
        GitState {
            branch: Some("main".into()),
            upstream: Some("origin/main".into()),
            remote: Some("origin".into()),
            ahead,
            behind,
            changed,
            new,
            ..GitState::default()
        }
    }

    #[test]
    fn a_project_says_where_it_stands() {
        assert_eq!(sentence(&g(0.0, 0.0, 0.0, 0.0)), "On main, which follows origin/main. Even with it.");
        assert_eq!(
            sentence(&g(2.0, 1.0, 3.0, 1.0)),
            "On main, which follows origin/main. 2 commits to push and 1 behind. 3 changed files and 1 new not committed."
        );
        assert_eq!(sentence(&g(1.0, 0.0, 0.0, 0.0)), "On main, which follows origin/main. 1 commit to push.");
        let alone = GitState { remote: None, upstream: None, ..g(5.0, 0.0, 0.0, 2.0) };
        assert!(sentence(&alone).contains("only on this computer") && !sentence(&alone).contains("to push"));
        assert!(sentence(&alone).ends_with("2 new files or folders git does not know yet."));
    }

    #[test]
    fn its_labels_are_the_two_that_matter_most() {
        let names = |s: &GitState| labels(s).into_iter().map(|l| l.0).collect::<Vec<_>>();
        assert!(names(&g(0.0, 0.0, 0.0, 0.0)).is_empty());
        assert_eq!(names(&g(2.0, 4.0, 3.0, 1.0)), ["2 to push", "4 not committed"]);
        assert_eq!(names(&GitState { conflicts: 1.0, ..g(0.0, 0.0, 1.0, 0.0) }), ["Conflict", "1 not committed"]);
        let alone = GitState { remote: None, ..g(5.0, 0.0, 0.0, 0.0) };
        assert_eq!(names(&alone), ["Only here"]);
        assert!(fits(4, Some(&alone)) && !fits(1, Some(&alone)) && fits(1, Some(&g(1.0, 0.0, 0.0, 0.0))));
        assert!(fits(0, None) && !fits(3, None));
    }
}
