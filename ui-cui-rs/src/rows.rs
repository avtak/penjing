//! What the lists of every page are made of: a row with a picture that says what it is (the app's own icon, a sign on a
//! coloured tile, or a language's letters), bars that show shares, and a row that opens to show its parts.

use crate::cui::{
    Align, B, Color, Dir, FILL, Font, Icon, Justify, L, Painter, Rect, T, Token, Ui, alpha_of, color, icon, px, rgb,
};
use crate::model::Apps;
use crate::pages::secondary;
use crate::util::human;
use std::collections::HashSet;

/// The rows that are open, by key, and the row the mouse was on in the last frame.
#[derive(Default)]
pub struct Folds {
    open: HashSet<String>,
    hover: String,
}

impl Folds {
    pub fn is_open(&self, key: &str) -> bool {
        self.open.contains(key)
    }
    pub fn flip(&mut self, key: &str) {
        if !self.open.remove(key) {
            self.open.insert(key.to_string());
        }
    }
}

pub const TEAL: Color = rgb(0x2fb58c);
pub const BLUE: Color = rgb(0x5b9df5);
pub const VIOLET: Color = rgb(0xa78bfa);
pub const AMBER: Color = rgb(0xe9a23b);
pub const ROSE: Color = rgb(0xef6f86);
pub const SLATE: Color = rgb(0x8b97a8);

// ---- signs --------------------------------------------------------------------------------------------------

/// A sign on a tile of its own colour.
pub fn tile(ui: &Ui, i: Icon, c: Color, size: f32) {
    let l = L::new()
        .w(px(size))
        .h(px(size))
        .bg(alpha_of(c, 0.18))
        .radius(size * 0.28)
        .align(Align::Center)
        .justify(Justify::Center);
    ui.column(l, |ui| ui.icon(i, size * 0.5, c));
}

/// Two letters on a tile: a language or tool with no icon of its own here.
pub fn letters(ui: &Ui, s: &str, c: Color, size: f32) {
    let l = L::new()
        .w(px(size))
        .h(px(size))
        .bg(alpha_of(c, 0.18))
        .radius(size * 0.28)
        .align(Align::Center)
        .justify(Justify::Center);
    ui.column(l, |ui| ui.text(s, T::new().font(Font::MEDIUM).size(size * 0.38).color(c).nowrap(true)));
}

/// The icon file, or the sign.
pub fn icon_or_tile(ui: &Ui, view: &mut crate::apps::AppsView, path: Option<&str>, sign: (Icon, Color), size: f32) {
    match path {
        Some(p) => crate::apps::icon_or(ui, view, Some(p), size, sign.0),
        None => tile(ui, sign.0, sign.1, size),
    }
}

/// The installed app a row of app data belongs to, for its icon.
pub fn app_of<'a>(apps: Option<&'a Apps>, name: &str, id: &str) -> Option<&'a crate::model::AppRow> {
    let n = name
        .split_once(", the version before")
        .map_or(name, |(n, _)| n.rsplit_once(' ').map_or(n, |(a, _)| a))
        .to_lowercase();
    // The same maker's app where a tool has no menu entry of its own.
    let n = if n == "claude code" { "claude".to_string() } else { n };
    let list = &apps?.apps;
    let is = |a: &&crate::model::AppRow| {
        a.name.to_lowercase().strip_prefix(n.as_str()).is_some_and(|r| r.is_empty() || r == " desktop")
    };
    list.iter().find(is).or_else(|| list.iter().find(|a| a.package.eq_ignore_ascii_case(id)))
}

/// The sign for app data no installed app has an icon for.
pub fn app_look(name: &str) -> (Icon, Color) {
    let n = name.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| n.contains(w));
    if has(&["model", "ollama", "gemini", "codex", "copilot"]) {
        (icon::SPARKLES, VIOLET)
    } else if has(&["container", "docker", "virtual machine", "boxes"]) {
        (icon::BOX, BLUE)
    } else if has(&["flatpak", "snap"]) {
        (icon::LAYERS, BLUE)
    } else if has(&["browser", "chrom"]) {
        (icon::GLOBE, BLUE)
    } else if has(&["thumbnail"]) {
        (icon::IMAGE, TEAL)
    } else if has(&["search index"]) {
        (icon::SEARCH, SLATE)
    } else if has(&["trash"]) {
        (icon::TRASH_2, SLATE)
    } else if has(&["key"]) {
        (icon::LOCK, SLATE)
    } else if has(&["commands"]) {
        (icon::SQUARE_TERMINAL, SLATE)
    } else if has(&["shader", "font"]) {
        (icon::ZAP, AMBER)
    } else if n == "pip"
        || has(&[
            "python",
            "npm",
            "yarn",
            "bun",
            "homebrew",
            "deno",
            "rust",
            "go build",
            "gradle",
            "maven",
            "java",
            "dart",
            "flutter",
            "android",
            "electron",
            "jetbrains",
            ".net",
        ])
    {
        (icon::CODE, AMBER)
    } else {
        (icon::PACKAGE, SLATE)
    }
}

// ---- bars ---------------------------------------------------------------------------------------------------

const PARTS: usize = 6;

/// A bar split into parts, each as long as its share of `total`; what is left stays empty.
pub fn split_bar(ui: &Ui, id: &str, parts: &[(f64, Color)], total: f64, height: f32) {
    #[derive(Clone, Copy)]
    struct Bar {
        parts: [(f32, Color); PARTS],
        rest: Color,
    }
    fn paint(p: &Painter, r: Rect, b: &Bar) {
        p.rect(r, r.h / 2.0, b.rest);
        let mut x = r.x;
        for (share, c) in b.parts {
            let w = r.w * share;
            if w >= 1.0 {
                p.rect(Rect { x, y: r.y, w: (w - 2.0).max(2.0), h: r.h }, (r.h / 2.0).min(w / 2.0), c);
                x += w;
            }
        }
    }
    let mut b = Bar { parts: [(0.0, SLATE); PARTS], rest: alpha_of(ui.token_color(Token::TextMuted), 0.18) };
    for (slot, (v, c)) in b.parts.iter_mut().zip(parts) {
        *slot = (if total > 0.0 { (v / total).clamp(0.0, 1.0) as f32 } else { 0.0 }, *c);
    }
    ui.canvas(id, FILL, px(height), b, paint);
}

/// What the colours of a bar mean: a dot, a name and a size for each.
pub fn legend(ui: &Ui, items: &[(&str, f64, Color)]) {
    ui.row(L::new().w(FILL).gap(18.0).wrap(true).align(Align::Center), |ui| {
        for (name, bytes, c) in items {
            ui.row(L::new().gap(7.0).align(Align::Center), |ui| {
                ui.column(L::new().w(px(9.0)).h(px(9.0)).radius(4.5).bg(*c), |_| {});
                ui.text(name, T::new().size(12.5).nowrap(true));
                ui.text(&human(*bytes), T::new().size(12.5).color(color::TEXT_SECONDARY).tabular(true).nowrap(true));
            });
        }
    });
}

// ---- a row that opens ---------------------------------------------------------------------------------------

/// The head of a row that opens: a picture, a name, a line under it and something at the end. A click anywhere on it
/// opens or closes it (the arrow takes the keyboard too). Returns whether it is open.
pub fn fold(
    ui: &Ui,
    st: &mut Folds,
    key: &str,
    title: &str,
    sub: &str,
    sign: impl FnOnce(&Ui),
    end: impl FnOnce(&Ui),
) -> bool {
    let mut open = st.open.contains(key);
    let glow = ui.animate(&format!("{key}-glow"), if st.hover == key { 1.0 } else { 0.0 });
    let wash = alpha_of(ui.token_color(Token::TextMuted), 0.10 * glow);
    let mut flip = false;
    // Its own ids: a button is known by its icon and tooltip, so without them every arrow on the page was one button, and
    // one click opened all rows (19.12.2026).
    ui.key_scope(key, |ui| {
        ui.boxed(Dir::Stack, L::new().w(FILL), |ui| {
            let (over, _, clicked) =
                ui.canvas_click(&format!("{key}-hit"), FILL, FILL, wash, |p, r, c| p.rect(r, 12.0, *c));
            if over {
                st.hover = key.to_string();
            } else if st.hover == key {
                st.hover.clear();
            }
            flip = clicked;
            ui.row(L::new().w(FILL).pad_x(12.0).pad_y(10.0).gap(14.0).align(Align::Center), |ui| {
                sign(ui);
                ui.column(L::new().w(FILL).gap(3.0), |ui| {
                    ui.text(title, T::new().font(Font::MEDIUM).size(14.5));
                    if !sub.is_empty() {
                        secondary(ui, sub);
                    }
                });
                end(ui);
                let (arrow, tip) =
                    if open { (icon::CHEVRON_UP, "Show less") } else { (icon::CHEVRON_DOWN, "Show what is in it") };
                flip |= ui.icon_button(arrow, B::new().tooltip(tip).sm());
            });
        });
    });
    if flip {
        open = !open;
        st.flip(key);
    }
    open
}

/// The inside of the open row `key`, a little to the right of its head. It has ids of its own too: a button in one open
/// row must never answer for the same button in another (the Trash, Clear).
pub fn inside(ui: &Ui, key: &str, f: impl FnOnce(&Ui)) {
    ui.key_scope(&format!("{key}/in"), |ui| {
        ui.column(L::new().w(FILL).pad_left(12.0).pad_right(8.0).pad_top(2.0).pad_bottom(12.0).gap(4.0), f);
    });
}

pub fn tool(ui: &Ui, i: Icon, tip: &str, loading: bool) -> bool {
    ui.icon_button(i, B::new().tooltip(tip).sm().loading(loading))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_data_finds_the_app_it_belongs_to() {
        let apps: Apps = crate::model::parse(br#"{"apps":[{"id":"1","name":"Claude Desktop","source":"penjing","package":"claude-desktop"},{"id":"2","name":"Antigravity","source":"penjing","package":"antigravity"},{"id":"3","name":"Music","source":"flatpak","package":"com.spotify.Client"}]}"#).unwrap();
        let name = |n: &str, id: &str| app_of(Some(&apps), n, id).map(|a| a.name.as_str());
        assert_eq!(name("Claude Code", "claude code"), Some("Claude Desktop"));
        assert_eq!(name("Antigravity 2.41.2, the version before", "x"), Some("Antigravity"));
        assert_eq!(name("Spotify", "com.spotify.client"), Some("Music"));
        assert_eq!(name("Gradle", "gradle"), None);
    }
}
