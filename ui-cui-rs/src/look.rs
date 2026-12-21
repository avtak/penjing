//! The glass look, the window's own settings (style, colour, text size, bold text) and the system's fonts.
//!
//! Glass: CUI has no backdrop blur (nothing samples what is behind a box). What it has: alpha on every colour, a
//! vertical gradient, and a real Gaussian blur for shadows. So the window paints its own soft backdrop (a
//! gradient and large blurred colour glows, drawn with CUI's shadow), and every surface is a translucent tint of
//! it with a 1px light edge and a soft shadow. Since the backdrop is already blurred, a translucent panel over it
//! reads as frosted. The same as the C prototype's `apply_glass` and `paint_backdrop`.

use crate::cui::{Accent, Color, Painter, Rect, ThemeMode, Token, Ui, mix, rgb, rgba};
use crate::util::config_dir;
use std::path::{Path, PathBuf};

/// Penjing's own green: the default accent, and the colour every tint below is measured from. Dark enough for white
/// text on a button (4.6:1).
pub const GREEN: u32 = 0x1a8553;

/// The accent as swatches draw it (light and dark): CUI's own accent colours, with Penjing's green for green.
pub fn swatch(a: Accent, dark: bool) -> u32 {
    match (a, dark) {
        (Accent::Neutral, false) => 0x555555,
        (Accent::Neutral, true) => 0xcccccc,
        (Accent::Violet, false) => 0x7747ff,
        (Accent::Violet, true) => 0xa78bff,
        (Accent::Blue, false) => 0x0562ef,
        (Accent::Blue, true) => 0x6ba3ff,
        (Accent::Green, _) => GREEN,
        (Accent::Amber, false) => 0xf3ad20,
        (Accent::Amber, true) => 0xffcb62,
        (Accent::Orange, false) => 0xc25300,
        (Accent::Orange, true) => 0xffad5e,
        (Accent::Coral, false) => 0xd1403a,
        (Accent::Coral, true) => 0xff9386,
        (Accent::Rose, false) => 0xd23286,
        (Accent::Rose, true) => 0xff8bc5,
    }
}

/// The name a person sees: "Green".
pub fn accent_title(a: Accent) -> String {
    let n = a.name();
    let mut c = n.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// A colour of the green-tinted glass look, moved to the accent's hue (and greyed for the neutral accent). With
/// the green accent it is the colour itself, so the default look does not change by a bit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tint {
    /// Degrees from green.
    dh: f32,
    /// Saturation kept, 0 to 1.
    sat: f32,
}

fn to_hsl(hex: u32) -> (f32, f32, f32) {
    let (r, g, b) = (((hex >> 16) & 255) as f32 / 255.0, ((hex >> 8) & 255) as f32 / 255.0, (hex & 255) as f32 / 255.0);
    let (mx, mn) = (r.max(g).max(b), r.min(g).min(b));
    let l = (mx + mn) / 2.0;
    let d = mx - mn;
    if d < 1e-6 {
        return (0.0, 0.0, l);
    }
    let s = d / (1.0 - (2.0 * l - 1.0).abs());
    let h = if mx == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if mx == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (h * 60.0, s, l)
}

fn from_hsl(h: f32, s: f32, l: f32) -> u32 {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let hp = h.rem_euclid(360.0) / 60.0;
    let x = c * (1.0 - (hp.rem_euclid(2.0) - 1.0).abs());
    let (r, g, b) = match hp as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c / 2.0;
    let q = |v: f32| ((v + m) * 255.0).round().clamp(0.0, 255.0) as u32;
    (q(r) << 16) | (q(g) << 8) | q(b)
}

impl Tint {
    pub const GREEN: Tint = Tint { dh: 0.0, sat: 1.0 };

    /// The tint for an accent colour as the theme has it now (so it follows the theme while it changes).
    pub fn of(accent: Color) -> Tint {
        let hex = ((accent.r as u32) << 16) | ((accent.g as u32) << 8) | accent.b as u32;
        let (h, s, _) = to_hsl(hex);
        let (gh, _, _) = to_hsl(GREEN);
        let mut dh = (h - gh).rem_euclid(360.0);
        if dh > 180.0 {
            dh -= 360.0;
        }
        let sat = 0.15 + 0.85 * (s / 0.5).clamp(0.0, 1.0);
        if dh.abs() < 0.5 && sat > 0.999 { Tint::GREEN } else { Tint { dh, sat } }
    }

    pub fn c(self, hex: u32) -> u32 {
        if self == Tint::GREEN {
            return hex;
        }
        let (h, s, l) = to_hsl(hex);
        from_hsl(h + self.dh, (s * self.sat).min(1.0), l)
    }
}

/// Overrides the theme's surface tokens for the glass look, tinted to the accent, and (for green) the accent
/// tokens with Penjing's green; the other accents are CUI's own. Returns the light edge colour of a glass panel
/// and the tint, for the backdrop.
pub fn apply(ui: &Ui, accent: Accent) -> (Color, Tint) {
    if ui.accent() != accent {
        ui.set_accent(accent);
    }
    let dark = ui.theme_mode() == ThemeMode::Dark;
    if accent == Accent::Green {
        // Penjing's green as the accent.
        let g = rgb(GREEN);
        ui.set_token(Token::Accent, g);
        ui.set_token(Token::AccentStrong, if dark { rgb(0x2ec27e) } else { rgb(0x126640) });
        ui.set_token(Token::AccentSubtle, crate::cui::alpha_of(g, if dark { 0.22 } else { 0.12 }));
        ui.set_token(Token::AccentForeground, rgb(0xffffff));
        ui.set_token(Token::ControlOn, g);
        ui.set_token(Token::ControlGlyph, rgb(0xffffff));
        let bg = if dark { rgb(0x0e1513) } else { rgb(0xeef4f1) };
        ui.set_token(Token::FocusRing, mix(g, bg, if dark { 0.35 } else { 0.45 }));
    }
    let tint = Tint::of(ui.token_color(Token::Accent));
    let t = |hex: u32| tint.c(hex);
    let edge;
    if !dark {
        ui.set_token(Token::Background, rgb(t(0xeef4f1)));
        ui.set_token(Token::Surface, rgba(0xffffff, 0.60));
        ui.set_token(Token::SurfaceMuted, rgba(0xffffff, 0.42));
        ui.set_token(Token::SurfaceRaised, rgb(t(0xfbfdfc)));
        ui.set_token(Token::Border, rgba(t(0x1d3a2c), 0.10));
        ui.set_token(Token::BorderSubtle, rgba(t(0x1d3a2c), 0.07));
        ui.set_token(Token::TextSecondary, rgb(t(0x4a5650)));
        ui.set_token(Token::TextMuted, rgb(t(0x59655f)));
        edge = rgba(0xffffff, 0.85);
        ui.set_raised_shadow([(10.0, 30.0, 0.0, 0.07), (1.0, 3.0, 0.0, 0.04)]);
    } else {
        ui.set_token(Token::Background, rgb(t(0x0e1513)));
        ui.set_token(Token::Surface, rgba(0xffffff, 0.065));
        ui.set_token(Token::SurfaceMuted, rgba(0xffffff, 0.045));
        ui.set_token(Token::SurfaceRaised, rgb(t(0x1c2422)));
        ui.set_token(Token::Border, rgba(0xffffff, 0.10));
        ui.set_token(Token::BorderSubtle, rgba(0xffffff, 0.07));
        ui.set_token(Token::TextSecondary, rgb(t(0xb4c0ba)));
        ui.set_token(Token::TextMuted, rgb(t(0x8d9993)));
        edge = rgba(0xffffff, 0.14);
        ui.set_raised_shadow([(12.0, 34.0, 0.0, 0.30), (1.0, 3.0, 0.0, 0.20)]);
    }
    (edge, tint)
}

/// What the backdrop needs: light or dark, the tint, and the accent colour for the big glow.
#[derive(Clone, Copy)]
pub struct Backdrop {
    pub dark: bool,
    pub tint: Tint,
    pub accent: Color,
}

/// The backdrop: a calm gradient and four blurred glows, the accent among them (the bonsai green, by default).
pub fn paint_backdrop(p: &Painter, r: Rect, b: &Backdrop) {
    let dark = b.dark;
    let t = |hex: u32| rgb(b.tint.c(hex));
    p.rect_gradient(
        r,
        0.0,
        if dark { t(0x0c1411) } else { t(0xe9f5ee) },
        if dark { rgb(0x0f1220) } else { rgb(0xf4effa) },
    );
    let accent = ((b.accent.r as u32) << 16) | ((b.accent.g as u32) << 8) | b.accent.b as u32;
    // x, y, w, h (fractions of the window), colour, alpha in light, alpha in dark
    let glows: [(f32, f32, f32, f32, u32, f32, f32); 5] = [
        (-0.10, -0.15, 0.55, 0.65, accent, 0.34, 0.40), // the accent, behind the sidebar
        (0.62, -0.20, 0.50, 0.55, b.tint.c(0x2ec2b4), 0.30, 0.26), // its neighbour, top right
        (0.55, 0.60, 0.55, 0.60, 0xffa37a, 0.26, 0.00), // peach, bottom right (light)
        (0.55, 0.60, 0.55, 0.60, 0x5b46d6, 0.00, 0.34), // indigo, bottom right (dark)
        (0.10, 0.70, 0.45, 0.50, 0x9d8cff, 0.20, 0.18), // lavender, bottom left
    ];
    for (x, y, w, h, c, a, da) in glows {
        let a = if dark { da } else { a };
        if a <= 0.0 {
            continue;
        }
        let g = Rect { x: r.x + x * r.w, y: r.y + y * r.h, w: w * r.w, h: h * r.h };
        p.shadow(g, g.h / 2.0, 140.0, rgba(c, a));
    }
}

/// One accent swatch: its colour, whether the window is dark, and whether it is the chosen one.
#[derive(Clone, Copy)]
pub struct Swatch {
    pub fill: u32,
    pub dark: bool,
    pub selected: bool,
}

/// A round swatch; the chosen one has a ring around it.
pub fn paint_swatch(p: &Painter, r: Rect, s: &Swatch) {
    let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    let ink = if s.dark { rgb(0xf2f2f2) } else { rgb(0x1d1d1f) };
    if s.selected {
        p.ring(cx, cy, 12.0, 2.0, ink);
        p.circle(cx, cy, 8.5, rgb(s.fill));
    } else {
        p.circle(cx, cy, 10.0, rgb(s.fill));
        // A thin edge, so a pale swatch is seen on a pale window.
        p.ring(cx, cy, 10.0, 1.0, rgba(if s.dark { 0xffffff } else { 0x000000 }, 0.18));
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

/// A list's chosen order (`apps_sort=2`), 0 when none was chosen. Kept so the list opens as it was left.
pub fn load_sort(key: &str) -> usize {
    std::fs::read_to_string(window_ini())
        .ok()
        .and_then(|t| ini_value(&t, key))
        .and_then(|v| v.parse().ok())
        .unwrap_or(0)
}

pub fn save_sort(key: &str, index: usize) {
    let _ = save_key(key, &index.to_string());
}

/// Whether the welcome was shown once already (`welcomed=1` in window.ini).
pub fn welcomed() -> bool {
    std::fs::read_to_string(window_ini()).ok().and_then(|t| ini_value(&t, "welcomed")).is_some_and(|v| v == "1")
}

pub fn set_welcomed() -> std::io::Result<()> {
    save_key("welcomed", "1")
}

/// The Penjing that opened the window last time (`seen_version=0.3.11`), none before the first start.
pub fn seen_version() -> Option<String> {
    std::fs::read_to_string(window_ini()).ok().and_then(|t| ini_value(&t, "seen_version"))
}

pub fn save_seen_version(version: &str) -> std::io::Result<()> {
    save_key("seen_version", version)
}

pub fn save_style(style: usize) -> std::io::Result<()> {
    save_key("style", STYLES[style.min(SYSTEM)])
}

/// The accent kept next to the style (`accent=violet`), green when there is none. PENJING_CUI_ACCENT=name
/// overrides it for a run (screenshots); it is never written.
pub fn load_accent() -> Accent {
    if let Some(a) = std::env::var("PENJING_CUI_ACCENT").ok().and_then(|s| Accent::from_name(s.trim())) {
        return a;
    }
    std::fs::read_to_string(window_ini()).ok().and_then(|t| accent_from_ini(&t)).unwrap_or(Accent::Green)
}

pub fn accent_from_ini(text: &str) -> Option<Accent> {
    ini_value(text, "accent").and_then(|v| Accent::from_name(&v))
}

pub fn save_accent(a: Accent) -> std::io::Result<()> {
    save_key("accent", a.name())
}

// ---- text size and bold text -------------------------------------------------------------------------------

/// The window's text sizes: what the ini file calls them, what a person reads, and the factor on top of the
/// system's own scale (a HiDPI scale of 2 stays 2 at Normal and becomes 2.3 at Larger).
pub const TEXT_SIZES: [(&str, &str, f32); 3] =
    [("normal", "Normal", 1.0), ("larger", "Larger", 1.15), ("largest", "Largest", 1.30)];

fn text_size_from_name(name: &str) -> Option<usize> {
    TEXT_SIZES.iter().position(|(n, _, _)| *n == name.trim())
}

/// The text size kept next to the style (`text_size=larger`), Normal when there is none. PENJING_CUI_TEXT=name
/// overrides it for a run (screenshots); it is never written. A size takes effect when the window opens.
pub fn load_text_size() -> usize {
    if let Some(i) = std::env::var("PENJING_CUI_TEXT").ok().and_then(|s| text_size_from_name(&s)) {
        return i;
    }
    std::fs::read_to_string(window_ini()).ok().and_then(|t| text_size_from_ini(&t)).unwrap_or(0)
}

pub fn text_size_from_ini(text: &str) -> Option<usize> {
    ini_value(text, "text_size").and_then(|v| text_size_from_name(&v))
}

pub fn save_text_size(i: usize) -> std::io::Result<()> {
    save_key("text_size", TEXT_SIZES[i.min(TEXT_SIZES.len() - 1)].0)
}

/// Bold text (`bold=1`), off when there is none. PENJING_CUI_BOLD=1|0 overrides it for a run; it is never written.
pub fn load_bold() -> bool {
    match std::env::var("PENJING_CUI_BOLD").as_deref() {
        Ok("1") => return true,
        Ok("0") => return false,
        _ => {}
    }
    std::fs::read_to_string(window_ini()).ok().is_some_and(|t| bold_from_ini(&t))
}

pub fn bold_from_ini(text: &str) -> bool {
    ini_value(text, "bold").is_some_and(|v| v == "1")
}

pub fn save_bold(on: bool) -> std::io::Result<()> {
    save_key("bold", if on { "1" } else { "0" })
}

/// When the window closes: keep Penjing's icon in the top bar (`on_close=tray`), or quit (the default).
pub fn load_keep_in_tray() -> bool {
    std::fs::read_to_string(window_ini()).ok().and_then(|t| ini_value(&t, "on_close")).is_some_and(|v| v == "tray")
}

pub fn save_keep_in_tray(keep: bool) -> std::io::Result<()> {
    save_key("on_close", if keep { "tray" } else { "quit" })
}

/// Whether the desktop asks for fewer animations: GNOME's `enable-animations` is off (the portal has no such
/// setting in the versions in use). Runs one small command, so call it off the UI thread. PENJING_CUI_MOTION=
/// reduced|full overrides it (screenshots, tests).
pub fn reduced_motion() -> bool {
    match std::env::var("PENJING_CUI_MOTION").as_deref() {
        Ok("reduced") => return true,
        Ok("full") => return false,
        _ => {}
    }
    let out = std::process::Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", "enable-animations"])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output();
    out.is_ok_and(|o| o.status.success() && String::from_utf8_lossy(&o.stdout).trim() == "false")
}

/// Whether the desktop prefers dark: the freedesktop portal's `color-scheme` (1 dark, 2 light), else GNOME's
/// gsettings. Runs two small commands, so call it off the UI thread.
pub fn system_prefers_dark() -> bool {
    let portal = std::process::Command::new("gdbus")
        .args([
            "call",
            "--session",
            "--timeout",
            "1",
            "--dest",
            "org.freedesktop.portal.Desktop",
            "--object-path",
            "/org/freedesktop/portal/desktop",
            "--method",
            "org.freedesktop.portal.Settings.ReadOne",
            "org.freedesktop.appearance",
            "color-scheme",
        ])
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

// ---- the system's fonts -------------------------------------------------------------------------------------

/// What the window takes from the system's fonts. Nothing is bundled.
#[derive(Default)]
pub struct SystemFonts {
    /// A font with Persian letters: Vazirmatn if installed, otherwise Noto Sans Arabic.
    pub persian: Option<PathBuf>,
    /// A heavier Inter (SemiBold, else Bold), for the labels when Bold text is on.
    pub heavy_inter: Option<PathBuf>,
}

/// Looks through the font folders once (a few hundred files, so call it off the UI thread).
pub fn find_system_fonts() -> SystemFonts {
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
    SystemFonts {
        persian: pick_font(&files, "vazirmatn").or_else(|| pick_font(&files, "notosansarabic")),
        heavy_inter: pick_heavy_inter(&files),
    }
}

/// Inter's static SemiBold file, else Bold. Not an italic, not the Display cut, not a variable font (the text
/// engine cannot pick a weight from one).
pub fn pick_heavy_inter(files: &[PathBuf]) -> Option<PathBuf> {
    let flat = |p: &PathBuf| -> Option<String> {
        let name = p.file_name()?.to_str()?.to_ascii_lowercase();
        Some(name.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '.').collect())
    };
    for weight in ["intersemibold", "interbold"] {
        let best = files
            .iter()
            .filter(|p| flat(p).is_some_and(|n| n == format!("{weight}.ttf") || n == format!("{weight}.otf")))
            .min_by_key(|p| p.as_os_str().len());
        if let Some(p) = best {
            return Some(p.clone());
        }
    }
    None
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
    files
        .iter()
        .filter_map(|p| score(p).map(|s| (s, p)))
        .min_by_key(|(s, p)| (*s, p.as_os_str().len()))
        .map(|(_, p)| p.clone())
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
    fn the_accent_is_remembered_next_to_the_style() {
        assert_eq!(accent_from_ini(""), None);
        let t = ini_with("[window]\nstyle=dark\n", "accent", "rose");
        assert_eq!(accent_from_ini(&t), Some(Accent::Rose));
        assert_eq!(style_from_ini(&t), 1);
        assert_eq!(accent_from_ini("[window]\naccent=purple-ish\n"), None);
        for a in Accent::ALL {
            assert_eq!(Accent::from_name(a.name()), Some(a));
        }
        assert_eq!(accent_title(Accent::Green), "Green");
    }

    #[test]
    fn green_is_not_tinted_and_the_others_move_the_hue() {
        assert_eq!(Tint::of(rgb(GREEN)), Tint::GREEN);
        assert_eq!(Tint::GREEN.c(0xeef4f1), 0xeef4f1);
        let rose = Tint::of(rgb(swatch(Accent::Rose, false)));
        let bg = rose.c(0xeef4f1);
        // Still a pale background, now pinkish: red leads green.
        assert!(((bg >> 16) & 255) > ((bg >> 8) & 255), "{bg:06x}");
        // Neutral is nearly grey.
        let n = Tint::of(rgb(swatch(Accent::Neutral, false))).c(0xeef4f1);
        let spread = |c: u32| ((c >> 16) & 255).abs_diff(c & 255);
        assert!(spread(n) < spread(0xeef4f1), "{n:06x}");
        assert_eq!(from_hsl(to_hsl(0x336699).0, to_hsl(0x336699).1, to_hsl(0x336699).2), 0x336699);
    }

    #[test]
    fn text_size_and_bold_are_remembered_next_to_the_style() {
        assert_eq!(text_size_from_ini(""), None);
        assert!(!bold_from_ini(""));
        let t = ini_with("[window]\nstyle=dark\n", "text_size", "largest");
        let t = ini_with(&t, "bold", "1");
        assert_eq!(text_size_from_ini(&t), Some(2));
        assert!(bold_from_ini(&t));
        assert_eq!(style_from_ini(&t), 1);
        assert_eq!(text_size_from_ini("[window]\ntext_size=huge\n"), None);
        assert!(!bold_from_ini(&ini_with(&t, "bold", "0")));
        assert_eq!(TEXT_SIZES[0].2, 1.0);
        assert!(TEXT_SIZES.windows(2).all(|w| w[0].2 < w[1].2));
    }

    #[test]
    fn heavy_inter_is_the_static_semibold_or_bold() {
        let f = |v: &[&str]| v.iter().map(PathBuf::from).collect::<Vec<_>>();
        let all = f(&[
            "/f/rsms-inter-fonts/Inter-Bold.otf",
            "/f/rsms-inter-fonts/Inter-SemiBold.otf",
            "/f/Inter-SemiBoldItalic.otf",
            "/f/InterDisplay-SemiBold.otf",
            "/f/Inter[opsz,wght].ttf",
        ]);
        assert_eq!(pick_heavy_inter(&all).unwrap(), PathBuf::from("/f/rsms-inter-fonts/Inter-SemiBold.otf"));
        assert_eq!(
            pick_heavy_inter(&f(&["/f/Inter-Bold.ttf", "/f/Inter-BoldItalic.ttf"])).unwrap(),
            PathBuf::from("/f/Inter-Bold.ttf")
        );
        assert!(
            pick_heavy_inter(&f(&["/f/Inter[opsz,wght].ttf", "/f/InterDisplay-Bold.ttf", "/f/Inter-Regular.ttf"]))
                .is_none()
        );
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
        let files = f(&[
            "/f/Vazirmatn-Bold.ttf",
            "/f/Vazirmatn-UI-Regular.ttf",
            "/f/vazirmatn-vf/Vazirmatn[wght].ttf",
            "/f/NotoSansArabic[wght].ttf",
        ]);
        assert_eq!(pick_font(&files, "vazirmatn").unwrap(), PathBuf::from("/f/vazirmatn-vf/Vazirmatn[wght].ttf"));
        assert_eq!(pick_font(&files, "notosansarabic").unwrap(), PathBuf::from("/f/NotoSansArabic[wght].ttf"));
        assert!(
            pick_font(&f(&["/f/NotoSansArabicUI-Regular.ttf", "/f/NotoSansArabic-Regular.ttf"]), "notosansarabic")
                .unwrap()
                .ends_with("NotoSansArabic-Regular.ttf")
        );
        assert!(pick_font(&f(&["/f/Vazirmatn.woff2"]), "vazirmatn").is_none());
    }
}
