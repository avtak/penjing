//! The glass look, the window's style (light, dark, system) and the Persian font fallback.
//!
//! Glass: CUI has no backdrop blur (nothing samples what is behind a box). What it has: alpha on every colour, a
//! vertical gradient, and a real Gaussian blur for shadows. So the window paints its own soft backdrop (a
//! gradient and large blurred colour glows, drawn with CUI's shadow), and every surface is a translucent tint of
//! it with a 1px light edge and a soft shadow. Since the backdrop is already blurred, a translucent panel over it
//! reads as frosted. The same as the C prototype's `apply_glass` and `paint_backdrop`.

use crate::cui::{Color, Painter, Rect, ThemeMode, Token, Ui, mix, rgb, rgba};
use crate::util::config_dir;
use std::path::{Path, PathBuf};

pub const GREEN: u32 = 0x26a269;

/// Overrides the theme's surface and accent tokens for the glass look. Returns the light edge colour of a
/// glass panel.
pub fn apply(ui: &Ui) -> Color {
    let dark = ui.theme_mode() == ThemeMode::Dark;
    let edge;
    if !dark {
        ui.set_token(Token::Background, rgb(0xeef4f1));
        ui.set_token(Token::Surface, rgba(0xffffff, 0.60));
        ui.set_token(Token::SurfaceMuted, rgba(0xffffff, 0.42));
        ui.set_token(Token::SurfaceRaised, rgba(0xfbfdfc, 0.97));
        ui.set_token(Token::Border, rgba(0x1d3a2c, 0.10));
        ui.set_token(Token::BorderSubtle, rgba(0x1d3a2c, 0.07));
        ui.set_token(Token::TextSecondary, rgb(0x4a5650));
        ui.set_token(Token::TextMuted, rgb(0x6c7872));
        edge = rgba(0xffffff, 0.85);
        ui.set_raised_shadow([(10.0, 30.0, 0.0, 0.07), (1.0, 3.0, 0.0, 0.04)]);
    } else {
        ui.set_token(Token::Background, rgb(0x0e1513));
        ui.set_token(Token::Surface, rgba(0xffffff, 0.065));
        ui.set_token(Token::SurfaceMuted, rgba(0xffffff, 0.045));
        ui.set_token(Token::SurfaceRaised, rgba(0x1c2422, 0.97));
        ui.set_token(Token::Border, rgba(0xffffff, 0.10));
        ui.set_token(Token::BorderSubtle, rgba(0xffffff, 0.07));
        ui.set_token(Token::TextSecondary, rgb(0xb4c0ba));
        ui.set_token(Token::TextMuted, rgb(0x8d9993));
        edge = rgba(0xffffff, 0.14);
        ui.set_raised_shadow([(12.0, 34.0, 0.0, 0.30), (1.0, 3.0, 0.0, 0.20)]);
    }
    // Penjing's green as the accent.
    let g = rgb(GREEN);
    ui.set_token(Token::Accent, g);
    ui.set_token(Token::AccentStrong, if dark { rgb(0x2ec27e) } else { rgb(0x1a7f4e) });
    ui.set_token(Token::AccentSubtle, crate::cui::alpha_of(g, if dark { 0.22 } else { 0.12 }));
    ui.set_token(Token::AccentForeground, rgb(0xffffff));
    ui.set_token(Token::ControlOn, g);
    ui.set_token(Token::ControlGlyph, rgb(0xffffff));
    let bg = if dark { rgb(0x0e1513) } else { rgb(0xeef4f1) };
    ui.set_token(Token::FocusRing, mix(g, bg, if dark { 0.35 } else { 0.45 }));
    edge
}

/// The backdrop: a calm gradient and four blurred glows, the bonsai green among them.
pub fn paint_backdrop(p: &Painter, r: Rect, dark: &bool) {
    let dark = *dark;
    p.rect_gradient(r, 0.0, if dark { rgb(0x0c1411) } else { rgb(0xe9f5ee) }, if dark { rgb(0x0f1220) } else { rgb(0xf4effa) });
    // x, y, w, h (fractions of the window), colour, alpha in light, alpha in dark
    const GLOWS: [(f32, f32, f32, f32, u32, f32, f32); 5] = [
        (-0.10, -0.15, 0.55, 0.65, GREEN, 0.42, 0.50),   // green, behind the sidebar
        (0.62, -0.20, 0.50, 0.55, 0x2ec2b4, 0.30, 0.26), // teal, top right
        (0.55, 0.60, 0.55, 0.60, 0xffa37a, 0.26, 0.00),  // peach, bottom right (light)
        (0.55, 0.60, 0.55, 0.60, 0x5b46d6, 0.00, 0.34),  // indigo, bottom right (dark)
        (0.10, 0.70, 0.45, 0.50, 0x9d8cff, 0.20, 0.18),  // lavender, bottom left
    ];
    for (x, y, w, h, c, a, da) in GLOWS {
        let a = if dark { da } else { a };
        if a <= 0.0 {
            continue;
        }
        let g = Rect { x: r.x + x * r.w, y: r.y + y * r.h, w: w * r.w, h: h * r.h };
        p.shadow(g, g.h / 2.0, 140.0, rgba(c, a));
    }
}

// ---- style ----------------------------------------------------------------------------------------------------

/// Light, dark, or as the system says: CUI's theme switcher order.
pub const STYLES: [&str; 3] = ["light", "dark", "system"];
pub const SYSTEM: usize = 2;

fn window_ini() -> PathBuf {
    Path::new(&config_dir()).join("penjing/window.ini")
}

/// The style kept in `$XDG_CONFIG_HOME/penjing/window.ini` (the file the GTK window used too): `[window] style=...`.
pub fn load_style() -> usize {
    std::fs::read_to_string(window_ini()).map_or(SYSTEM, |t| style_from_ini(&t))
}

pub fn style_from_ini(text: &str) -> usize {
    let mut in_window = false;
    let mut style = SYSTEM;
    for line in text.lines() {
        let l = line.trim();
        if l.starts_with('[') {
            in_window = l == "[window]";
        } else if in_window
            && let Some((k, v)) = l.split_once('=')
            && k.trim() == "style"
            && let Some(i) = STYLES.iter().position(|s| *s == v.trim())
        {
            style = i;
        }
    }
    style
}

/// The value of `key` under `[window]`.
pub fn ini_value(text: &str, key: &str) -> Option<String> {
    let mut in_window = false;
    let mut found = None;
    for line in text.lines() {
        let l = line.trim();
        if l.starts_with('[') {
            in_window = l == "[window]";
        } else if in_window
            && let Some((k, v)) = l.split_once('=')
            && k.trim() == key
        {
            found = Some(v.trim().to_string());
        }
    }
    found
}

/// The file with `key=value` set under `[window]` (added if missing), every other line kept.
pub fn ini_with(old: &str, key: &str, value: &str) -> String {
    let line = format!("{key}={value}");
    let mut out = String::new();
    let (mut in_window, mut done) = (false, false);
    for l in old.lines() {
        let t = l.trim();
        if t.starts_with('[') {
            in_window = t == "[window]";
        } else if in_window && t.split_once('=').is_some_and(|(k, _)| k.trim() == key) {
            continue; // replaced
        }
        out.push_str(l);
        out.push('\n');
        if in_window && t.starts_with('[') && !done {
            out.push_str(&line);
            out.push('\n');
            done = true;
        }
    }
    if !done {
        out.push_str("[window]\n");
        out.push_str(&line);
        out.push('\n');
    }
    out
}

/// Writes `key=value` under `[window]` in window.ini, keeping the rest.
fn save_key(key: &str, value: &str) -> std::io::Result<()> {
    let path = window_ini();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let old = std::fs::read_to_string(&path).unwrap_or_default();
    let tmp = path.with_extension("ini.tmp");
    std::fs::write(&tmp, ini_with(&old, key, value))?;
    std::fs::rename(&tmp, &path)
}

/// Whether the welcome was shown once already (`welcomed=1` in window.ini).
pub fn welcomed() -> bool {
    std::fs::read_to_string(window_ini()).ok().and_then(|t| ini_value(&t, "welcomed")).is_some_and(|v| v == "1")
}

pub fn set_welcomed() -> std::io::Result<()> {
    save_key("welcomed", "1")
}

pub fn save_style(style: usize) -> std::io::Result<()> {
    save_key("style", STYLES[style.min(SYSTEM)])
}

/// Whether the desktop prefers dark: the freedesktop portal's `color-scheme` (1 dark, 2 light), else GNOME's
/// gsettings. Runs two small commands, so call it off the UI thread.
pub fn system_prefers_dark() -> bool {
    let portal = std::process::Command::new("gdbus")
        .args(["call", "--session", "--timeout", "1", "--dest", "org.freedesktop.portal.Desktop", "--object-path",
            "/org/freedesktop/portal/desktop", "--method", "org.freedesktop.portal.Settings.ReadOne",
            "org.freedesktop.appearance", "color-scheme"])
        .stderr(std::process::Stdio::null())
        .output();
    if let Ok(o) = portal
        && o.status.success()
        && let Some(v) = portal_scheme(&String::from_utf8_lossy(&o.stdout))
    {
        match v {
            1 => return true,
            2 => return false,
            _ => {} // no preference: ask GNOME
        }
    }
    std::process::Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", "color-scheme"])
        .stderr(std::process::Stdio::null())
        .output()
        .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains("dark"))
}

/// `(<<uint32 1>>,)` or `(<uint32 1>,)` -> 1
pub fn portal_scheme(out: &str) -> Option<u32> {
    let i = out.find("uint32")?;
    out[i + 6..].trim_start().chars().take_while(char::is_ascii_digit).collect::<String>().parse().ok()
}

// ---- the Persian font ---------------------------------------------------------------------------------------

/// A font with Persian letters from the system's fonts: Vazirmatn if installed, otherwise Noto Sans Arabic.
/// None when neither is there. Nothing is bundled.
pub fn find_persian_font() -> Option<PathBuf> {
    let mut dirs: Vec<PathBuf> = vec!["/usr/share/fonts".into(), "/usr/local/share/fonts".into()];
    if let Ok(d) = std::env::var("XDG_DATA_HOME")
        && !d.is_empty()
    {
        dirs.push(Path::new(&d).join("fonts"));
    }
    let home = crate::util::home_dir();
    dirs.push(Path::new(&home).join(".local/share/fonts"));
    dirs.push(Path::new(&home).join(".fonts"));
    let mut files = vec![];
    for d in &dirs {
        walk(d, 4, &mut files);
    }
    pick_font(&files, "vazirmatn").or_else(|| pick_font(&files, "notosansarabic"))
}

fn walk(dir: &Path, depth: u32, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        match e.file_type() {
            Ok(t) if t.is_dir() && depth > 0 => walk(&p, depth - 1, out),
            Ok(t) if t.is_file() => out.push(p),
            _ => {}
        }
    }
}

/// The best file of a family: TrueType/OpenType, not a UI or display cut, the regular or variable one first.
pub fn pick_font(files: &[PathBuf], family: &str) -> Option<PathBuf> {
    let score = |p: &PathBuf| -> Option<u32> {
        let name = p.file_name()?.to_str()?.to_ascii_lowercase();
        let ext_ok = name.ends_with(".ttf") || name.ends_with(".otf");
        let flat: String = name.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '[').collect();
        if !ext_ok || !flat.starts_with(family) {
            return None;
        }
        let rest = &flat[family.len()..];
        Some(if rest.starts_with("[wght") || rest.starts_with("regular") {
            0
        } else if rest.starts_with("ui") {
            3
        } else if rest.starts_with("ttf") || rest.starts_with("otf") {
            1 // the family's only file
        } else {
            2 // bold, light, ...
        })
    };
    files.iter().filter_map(|p| score(p).map(|s| (s, p))).min_by_key(|(s, p)| (*s, p.as_os_str().len())).map(|(_, p)| p.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn style_ini_round_trip() {
        assert_eq!(style_from_ini(""), SYSTEM);
        assert_eq!(style_from_ini("[window]\nstyle=dark\n"), 1);
        assert_eq!(style_from_ini("[other]\nstyle=dark\n[window]\nwidth=3\n style = light \n"), 0);
        let t = ini_with("[window]\nwidth=900\nstyle=dark\n[x]\nstyle=keep\n", "style", "light");
        assert_eq!(t, "[window]\nstyle=light\nwidth=900\n[x]\nstyle=keep\n");
        assert_eq!(ini_with("", "style", "system"), "[window]\nstyle=system\n");
        assert_eq!(style_from_ini(&ini_with("[a]\nb=1\n", "style", "dark")), 1);
    }

    #[test]
    fn the_welcome_is_remembered_next_to_the_style() {
        assert_eq!(ini_value("", "welcomed"), None);
        let t = ini_with("[window]\nstyle=dark\n", "welcomed", "1");
        assert_eq!(ini_value(&t, "welcomed").as_deref(), Some("1"));
        assert_eq!(style_from_ini(&t), 1);
        assert_eq!(ini_value(&ini_with(&t, "welcomed", "0"), "welcomed").as_deref(), Some("0"));
        assert_eq!(ini_value("[other]\nwelcomed=1\n", "welcomed"), None);
    }

    #[test]
    fn portal_answer() {
        assert_eq!(portal_scheme("(<<uint32 1>>,)\n"), Some(1));
        assert_eq!(portal_scheme("(<uint32 2>,)"), Some(2));
        assert_eq!(portal_scheme("Error"), None);
    }

    #[test]
    fn font_choice() {
        let f = |v: &[&str]| v.iter().map(PathBuf::from).collect::<Vec<_>>();
        let files = f(&["/f/Vazirmatn-Bold.ttf", "/f/Vazirmatn-UI-Regular.ttf", "/f/vazirmatn-vf/Vazirmatn[wght].ttf", "/f/NotoSansArabic[wght].ttf"]);
        assert_eq!(pick_font(&files, "vazirmatn").unwrap(), PathBuf::from("/f/vazirmatn-vf/Vazirmatn[wght].ttf"));
        assert_eq!(pick_font(&files, "notosansarabic").unwrap(), PathBuf::from("/f/NotoSansArabic[wght].ttf"));
        assert!(pick_font(&f(&["/f/NotoSansArabicUI-Regular.ttf", "/f/NotoSansArabic-Regular.ttf"]), "notosansarabic")
            .unwrap()
            .ends_with("NotoSansArabic-Regular.ttf"));
        assert!(pick_font(&f(&["/f/Vazirmatn.woff2"]), "vazirmatn").is_none());
    }
}
