//! A small safe Rust wrapper over CUI, the immediate-mode C library vendored in `third_party/cui`.
//!
//! CUI's friendly API is C99 macros: named arguments (`cui_button(ui, "Save", .variant = ...)`) and blocks
//! (`cui_column(ui, .gap = 8) { ... }`). bindgen cannot translate them, so this module calls what is behind
//! each one, the `_ex` function with its options struct or the `_begin`/`_end` pair, and offers Rust in their
//! place: option structs with `&str` fields and `Default`, and closures for blocks.
//!
//! All of the crate's `unsafe` is in this module (and `os`, its small libc corner). The rules it keeps:
//! - A `Ui` exists only inside the frame callback, so the context pointer is always live when it is used.
//! - Every `&str` handed to CUI becomes a `CString` kept in the frame's arena until the next frame starts, so a
//!   pointer CUI holds for the rest of the frame (layout, tooltips) stays valid. Interior NUL bytes are dropped.
//! - Enums are Rust enums mapped to CUI's values, and indexes (segmented controls, the theme switcher) are
//!   clamped before CUI sees them, so CUI never gets a value it could index out of range with.
//! - Buffers CUI writes into (text fields, the log) are owned here and always NUL terminated.

#[rustfmt::skip] // made by bindgen
#[allow(clippy::all, unsafe_op_in_unsafe_fn, unnecessary_transmutes)]
#[path = "bindings.rs"]
mod ffi;
pub mod os;

use std::cell::RefCell;
use std::ffi::{CString, c_char, c_int, c_void};
use std::ptr::{NonNull, null};
use std::sync::atomic::{AtomicBool, Ordering};

// ------------------------------------------------------------------------------------------------------------
// Plain values
// ------------------------------------------------------------------------------------------------------------

/// A colour, or one of the theme's tokens (see `color`).
pub type Color = ffi::cui_color;
pub type Rect = ffi::cui_rect;

/// 0xRRGGBB, opaque.
pub const fn rgb(hex: u32) -> Color {
    Color { r: ((hex >> 16) & 0xff) as u8, g: ((hex >> 8) & 0xff) as u8, b: (hex & 0xff) as u8, a: 255 }
}

/// 0xRRGGBB with an alpha of 0..1.
pub fn rgba(hex: u32, alpha: f32) -> Color {
    alpha_of(rgb(hex), alpha)
}

/// The colour with its alpha multiplied (tokens stay tokens).
pub fn alpha_of(c: Color, alpha: f32) -> Color {
    // SAFETY: a pure function on plain values.
    unsafe { ffi::cui_alpha(c, alpha) }
}

/// Mixes two colours in OKLab (t = 0 is a, 1 is b).
pub fn mix(a: Color, b: Color, t: f32) -> Color {
    // SAFETY: a pure function on plain values.
    unsafe { ffi::cui_mix(a, b, t) }
}

const fn token(t: ffi::cui_token) -> Color {
    Color { r: t as u8, g: 0xC5, b: 0x1D, a: 0 }
}

/// The theme's semantic colours: they follow light and dark.
pub mod color {
    use super::{Color, ffi, token};
    pub const BACKGROUND: Color = token(ffi::CUI_TOKEN_BACKGROUND);
    pub const SURFACE: Color = token(ffi::CUI_TOKEN_SURFACE);
    pub const SURFACE_MUTED: Color = token(ffi::CUI_TOKEN_SURFACE_MUTED);
    pub const TEXT_SECONDARY: Color = token(ffi::CUI_TOKEN_TEXT_SECONDARY);
    pub const TEXT_MUTED: Color = token(ffi::CUI_TOKEN_TEXT_MUTED);
    pub const ACCENT: Color = token(ffi::CUI_TOKEN_ACCENT);
    pub const ACCENT_STRONG: Color = token(ffi::CUI_TOKEN_ACCENT_STRONG);
    pub const ACCENT_SUBTLE: Color = token(ffi::CUI_TOKEN_ACCENT_SUBTLE);
    pub const WARNING: Color = token(ffi::CUI_TOKEN_WARNING);
    pub const SUCCESS: Color = token(ffi::CUI_TOKEN_SUCCESS);
    pub const DANGER: Color = token(ffi::CUI_TOKEN_DANGER);
}

/// A theme token whose colour can be changed (`Ui::set_token`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Token {
    Background,
    Surface,
    SurfaceMuted,
    SurfaceRaised,
    Border,
    BorderSubtle,
    TextSecondary,
    TextMuted,
    Accent,
    AccentStrong,
    AccentSubtle,
    AccentForeground,
    ControlOn,
    ControlGlyph,
    FocusRing,
}

impl Token {
    fn raw(self) -> usize {
        (match self {
            Token::Background => ffi::CUI_TOKEN_BACKGROUND,
            Token::Surface => ffi::CUI_TOKEN_SURFACE,
            Token::SurfaceMuted => ffi::CUI_TOKEN_SURFACE_MUTED,
            Token::SurfaceRaised => ffi::CUI_TOKEN_SURFACE_RAISED,
            Token::Border => ffi::CUI_TOKEN_BORDER,
            Token::BorderSubtle => ffi::CUI_TOKEN_BORDER_SUBTLE,
            Token::TextSecondary => ffi::CUI_TOKEN_TEXT_SECONDARY,
            Token::TextMuted => ffi::CUI_TOKEN_TEXT_MUTED,
            Token::Accent => ffi::CUI_TOKEN_ACCENT,
            Token::AccentStrong => ffi::CUI_TOKEN_ACCENT_STRONG,
            Token::AccentSubtle => ffi::CUI_TOKEN_ACCENT_SUBTLE,
            Token::AccentForeground => ffi::CUI_TOKEN_ACCENT_FOREGROUND,
            Token::ControlOn => ffi::CUI_TOKEN_CONTROL_ON,
            Token::ControlGlyph => ffi::CUI_TOKEN_CONTROL_GLYPH,
            Token::FocusRing => ffi::CUI_TOKEN_FOCUS_RING,
        }) as usize
    }
}

/// A width or height: fit the content (the default), fill, points, or a percentage of the parent.
#[derive(Clone, Copy)]
pub struct Size(ffi::cui_size);

impl PartialEq for Size {
    fn eq(&self, o: &Self) -> bool {
        self.0.kind == o.0.kind && self.0.value == o.0.value
    }
}

impl std::fmt::Debug for Size {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Size({}, {})", self.0.kind, self.0.value)
    }
}

impl Default for Size {
    fn default() -> Self {
        FIT
    }
}

pub const FIT: Size = Size(ffi::cui_size { kind: ffi::CUI_SIZE_FIT, value: 0.0 });
pub const FILL: Size = Size(ffi::cui_size { kind: ffi::CUI_SIZE_GROW, value: 1.0 });
/// Points; NaN, infinite or negative sizes become 0 (CUI's layout and rasteriser are not written for them).
pub const fn px(v: f32) -> Size {
    Size(ffi::cui_size { kind: ffi::CUI_SIZE_FIXED, value: finite(v) })
}
/// 0..100 of the parent.
pub const fn pct(v: f32) -> Size {
    Size(ffi::cui_size { kind: ffi::CUI_SIZE_PERCENT, value: finite(v) })
}

const fn finite(v: f32) -> f32 {
    if v.is_finite() && v > 0.0 { v } else { 0.0 }
}

/// A Lucide icon from CUI's embedded set. Only the constants in `icon` exist, all NUL terminated.
#[derive(Clone, Copy)]
pub struct Icon(&'static [u8]);

impl Icon {
    fn ptr(self) -> *const c_char {
        self.0.as_ptr().cast()
    }
}

fn icon_ptr(i: Option<Icon>) -> *const c_char {
    i.map_or(null(), Icon::ptr)
}

pub mod icon {
    use super::{Icon, ffi};
    pub const ACTIVITY: Icon = Icon(ffi::CUI_ICON_ACTIVITY);
    pub const ARCHIVE: Icon = Icon(ffi::CUI_ICON_ARCHIVE);
    pub const ARROW_RIGHT: Icon = Icon(ffi::CUI_ICON_ARROW_RIGHT);
    pub const BATTERY: Icon = Icon(ffi::CUI_ICON_BATTERY);
    pub const CHECK: Icon = Icon(ffi::CUI_ICON_CHECK);
    pub const CIRCLE_ALERT: Icon = Icon(ffi::CUI_ICON_CIRCLE_ALERT);
    pub const CIRCLE_CHECK: Icon = Icon(ffi::CUI_ICON_CIRCLE_CHECK);
    pub const CIRCLE_HELP: Icon = Icon(ffi::CUI_ICON_CIRCLE_HELP);
    pub const HEART: Icon = Icon(ffi::CUI_ICON_HEART);
    pub const DOWNLOAD: Icon = Icon(ffi::CUI_ICON_DOWNLOAD);
    pub const FILE: Icon = Icon(ffi::CUI_ICON_FILE);
    pub const FOLDER: Icon = Icon(ffi::CUI_ICON_FOLDER);
    pub const FOLDER_OPEN: Icon = Icon(ffi::CUI_ICON_FOLDER_OPEN);
    pub const LINK: Icon = Icon(ffi::CUI_ICON_LINK);
    pub const EXTERNAL_LINK: Icon = Icon(ffi::CUI_ICON_EXTERNAL_LINK);
    pub const INFO: Icon = Icon(ffi::CUI_ICON_INFO);
    pub const LOCK: Icon = Icon(ffi::CUI_ICON_LOCK);
    pub const PLUS: Icon = Icon(ffi::CUI_ICON_PLUS);
    pub const REFRESH_CW: Icon = Icon(ffi::CUI_ICON_REFRESH_CW);
    pub const ROCKET: Icon = Icon(ffi::CUI_ICON_ROCKET);
    pub const SAVE: Icon = Icon(ffi::CUI_ICON_SAVE);
    pub const SEARCH: Icon = Icon(ffi::CUI_ICON_SEARCH);
    pub const SETTINGS: Icon = Icon(ffi::CUI_ICON_SETTINGS);
    pub const SPARKLES: Icon = Icon(ffi::CUI_ICON_SPARKLES);
    pub const SQUARE_TERMINAL: Icon = Icon(ffi::CUI_ICON_SQUARE_TERMINAL);
    pub const TRASH_2: Icon = Icon(ffi::CUI_ICON_TRASH_2);
    pub const TRIANGLE_ALERT: Icon = Icon(ffi::CUI_ICON_TRIANGLE_ALERT);
    pub const X: Icon = Icon(ffi::CUI_ICON_X);
    pub const IMAGE: Icon = Icon(ffi::CUI_ICON_IMAGE);
    pub const VIDEO: Icon = Icon(ffi::CUI_ICON_VIDEO);
    pub const MUSIC: Icon = Icon(ffi::CUI_ICON_MUSIC);
    pub const FILE_TEXT: Icon = Icon(ffi::CUI_ICON_FILE_TEXT);
    pub const CODE: Icon = Icon(ffi::CUI_ICON_CODE);
    pub const DATABASE: Icon = Icon(ffi::CUI_ICON_DATABASE);
    pub const BOX: Icon = Icon(ffi::CUI_ICON_BOX);
    pub const LAYERS: Icon = Icon(ffi::CUI_ICON_LAYERS);
    pub const GLOBE: Icon = Icon(ffi::CUI_ICON_GLOBE);
    pub const EYE: Icon = Icon(ffi::CUI_ICON_EYE);
    pub const CHEVRON_DOWN: Icon = Icon(ffi::CUI_ICON_CHEVRON_DOWN);
    pub const CHEVRON_UP: Icon = Icon(ffi::CUI_ICON_CHEVRON_UP);
    pub const MONITOR: Icon = Icon(ffi::CUI_ICON_MONITOR);
    pub const GRID_3X3: Icon = Icon(ffi::CUI_ICON_GRID_3X3);
    pub const CPU: Icon = Icon(ffi::CUI_ICON_CPU);
    pub const SERVER: Icon = Icon(ffi::CUI_ICON_SERVER);
    pub const CLOCK: Icon = Icon(ffi::CUI_ICON_CLOCK);
    pub const MINUS: Icon = Icon(ffi::CUI_ICON_MINUS);
    pub const SQUARE: Icon = Icon(ffi::CUI_ICON_SQUARE);
    pub const COPY: Icon = Icon(ffi::CUI_ICON_COPY);
    pub const ZAP: Icon = Icon(ffi::CUI_ICON_ZAP);
    pub const PACKAGE: Icon = Icon(ffi::CUI_ICON_PACKAGE);
}

/// Rust enums for CUI's C enums: the first variant is CUI's default (0).
macro_rules! c_enum {
    ($(#[$m:meta])* $name:ident: $raw:ty { $($v:ident = $c:path),+ $(,)? }) => {
        $(#[$m])*
        #[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
        pub enum $name { #[default] $($v),+ }
        impl $name {
            fn raw(self) -> $raw { match self { $($name::$v => $c),+ } }
        }
    };
}

c_enum!(Variant: ffi::cui_button_variant { Default = ffi::CUI_BUTTON_DEFAULT,
    Primary = ffi::CUI_BUTTON_PRIMARY, Ghost = ffi::CUI_BUTTON_GHOST, Danger = ffi::CUI_BUTTON_DANGER, Link = ffi::CUI_BUTTON_LINK });
c_enum!(ControlSize: ffi::cui_control_size { Md = ffi::CUI_SIZE_MD, Sm = ffi::CUI_SIZE_SM });
c_enum!(Tone: ffi::cui_tone { Neutral = ffi::CUI_TONE_NEUTRAL, Info = ffi::CUI_TONE_INFO, Success = ffi::CUI_TONE_SUCCESS,
    Warning = ffi::CUI_TONE_WARNING, Danger = ffi::CUI_TONE_DANGER, Accent = ffi::CUI_TONE_ACCENT });
c_enum!(SpinnerStyle: ffi::cui_spinner_style { Arc = ffi::CUI_SPINNER_ARC, Comet = ffi::CUI_SPINNER_COMET, Radar = ffi::CUI_SPINNER_RADAR });
c_enum!(TextAlign: ffi::cui_text_align { Start = ffi::CUI_TEXT_START, Center = ffi::CUI_TEXT_CENTER });
c_enum!(Align: ffi::cui_align { Default = ffi::CUI_ALIGN_DEFAULT, Start = ffi::CUI_ALIGN_START, Center = ffi::CUI_ALIGN_CENTER,
    End = ffi::CUI_ALIGN_END, Stretch = ffi::CUI_ALIGN_STRETCH });
c_enum!(Justify: ffi::cui_justify { Start = ffi::CUI_JUSTIFY_START, Center = ffi::CUI_JUSTIFY_CENTER, End = ffi::CUI_JUSTIFY_END });
c_enum!(Dir: ffi::cui_dir { Column = ffi::CUI_COLUMN, Stack = ffi::CUI_STACK });
c_enum!(Elevation: ffi::cui_elevation { None = ffi::CUI_ELEVATION_NONE, Raised = ffi::CUI_ELEVATION_RAISED });
c_enum!(LogLevel: ffi::cui_log_level { Info = ffi::CUI_LOG_INFO, Trace = ffi::CUI_LOG_TRACE, Debug = ffi::CUI_LOG_DEBUG,
    Warn = ffi::CUI_LOG_WARN, Error = ffi::CUI_LOG_ERROR });
c_enum!(ThemeMode: ffi::cui_theme_mode { Light = ffi::CUI_THEME_LIGHT, Dark = ffi::CUI_THEME_DARK });
c_enum!(Accent: ffi::cui_accent { Neutral = ffi::CUI_ACCENT_NEUTRAL, Violet = ffi::CUI_ACCENT_VIOLET, Blue = ffi::CUI_ACCENT_BLUE,
    Green = ffi::CUI_ACCENT_GREEN, Amber = ffi::CUI_ACCENT_AMBER, Orange = ffi::CUI_ACCENT_ORANGE, Coral = ffi::CUI_ACCENT_CORAL,
    Rose = ffi::CUI_ACCENT_ROSE });

impl Accent {
    /// CUI's eight accents, in its order.
    pub const ALL: [Accent; 8] = [
        Accent::Neutral,
        Accent::Violet,
        Accent::Blue,
        Accent::Green,
        Accent::Amber,
        Accent::Orange,
        Accent::Coral,
        Accent::Rose,
    ];

    /// CUI's name for it (`cui_accent_name`): "green", "rose", ...
    pub fn name(self) -> &'static str {
        // SAFETY: a pure lookup returning a static, NUL-terminated string.
        unsafe { std::ffi::CStr::from_ptr(ffi::cui_accent_name(self.raw())) }.to_str().unwrap_or("neutral")
    }

    /// The accent with this name, as `name` gives it.
    pub fn from_name(s: &str) -> Option<Accent> {
        Accent::ALL.into_iter().find(|a| a.name() == s)
    }
}
c_enum!(Key: ffi::cui_key { Comma = ffi::CUI_KEY_COMMA, R = ffi::CUI_KEY_R, L = ffi::CUI_KEY_L, F = ffi::CUI_KEY_F,
    Up = ffi::CUI_KEY_UP, Down = ffi::CUI_KEY_DOWN, N0 = ffi::CUI_KEY_0, N1 = ffi::CUI_KEY_1, N2 = ffi::CUI_KEY_2,
    N3 = ffi::CUI_KEY_3, N4 = ffi::CUI_KEY_4, N5 = ffi::CUI_KEY_5, N6 = ffi::CUI_KEY_6, N7 = ffi::CUI_KEY_7,
    N8 = ffi::CUI_KEY_8, N9 = ffi::CUI_KEY_9 });

impl Key {
    /// Ctrl+1 to Ctrl+9, then Ctrl+0 for the tenth: the digit keys in the order they sit on the keyboard.
    pub const DIGITS: [Key; 10] =
        [Key::N1, Key::N2, Key::N3, Key::N4, Key::N5, Key::N6, Key::N7, Key::N8, Key::N9, Key::N0];
}

/// A font: one of CUI's roles, or one loaded with `Ui::load_font`.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Font(c_int);

impl Font {
    pub const BODY: Font = Font(ffi::CUI_FONT_BODY as c_int);
    pub const MEDIUM: Font = Font(ffi::CUI_FONT_MEDIUM as c_int);
    pub const DISPLAY: Font = Font(ffi::CUI_FONT_DISPLAY as c_int);
    pub const MONO: Font = Font(ffi::CUI_FONT_MONO as c_int);
    /// The embedded Inter Regular and Inter Medium themselves, not the roles that point at them. CUI loads its
    /// five embedded fonts first, in role order (`cui__fonts_init`), and loaded fonts count from 16.
    pub const INTER_REGULAR: Font = Font(16);
    pub const INTER_MEDIUM: Font = Font(17);
}

/// Alt, for moving between sections.
pub const MOD_ALT: c_int = ffi::CUI_MOD_ALT as c_int;
/// The shortcut modifier: Ctrl here (Command on macOS).
pub const MOD_PRIMARY: c_int =
    if cfg!(target_os = "macos") { ffi::CUI_MOD_SUPER as c_int } else { ffi::CUI_MOD_CTRL as c_int };

// ------------------------------------------------------------------------------------------------------------
// Options
// ------------------------------------------------------------------------------------------------------------

/// Box options for `Ui::column`, `Ui::row` and `Ui::stack`, as a builder: `L::new().w(FILL).gap(8.)`.
#[derive(Clone, Copy, Default)]
pub struct L<'a> {
    id: Option<&'a str>,
    width: Size,
    height: Size,
    max_width: f32,
    pad: f32,
    pad_x: f32,
    pad_y: f32,
    pad_top: f32,
    pad_right: f32,
    pad_bottom: f32,
    pad_left: f32,
    gap: f32,
    wrap: bool,
    align: Align,
    justify: Justify,
    bg: Option<Color>,
    border: f32,
    border_color: Option<Color>,
    radius: f32,
    elevation: Elevation,
}

macro_rules! setters {
    ($t:ident { $($f:ident: $ty:ty),* $(,)? }) => {
        impl<'a> $t<'a> { $(pub fn $f(mut self, v: $ty) -> Self { self.$f = v; self })* }
    };
}

setters!(L {
    width: Size,
    height: Size,
    max_width: f32,
    pad: f32,
    pad_x: f32,
    pad_y: f32,
    pad_top: f32,
    pad_right: f32,
    pad_bottom: f32,
    pad_left: f32,
    gap: f32,
    wrap: bool,
    align: Align,
    justify: Justify,
    border: f32,
    radius: f32,
    elevation: Elevation
});

impl<'a> L<'a> {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn w(self, v: Size) -> Self {
        self.width(v)
    }
    pub fn h(self, v: Size) -> Self {
        self.height(v)
    }
    pub fn bg(mut self, c: Color) -> Self {
        self.bg = Some(c);
        self
    }
    pub fn border_color(mut self, c: Color) -> Self {
        self.border_color = Some(c);
        self
    }
}

/// Text options: `T::new().size(13.).color(color::TEXT_MUTED)`.
#[derive(Clone, Copy, Default)]
pub struct T<'a> {
    font: Font,
    size: f32,
    color: Option<Color>,
    align: TextAlign,
    nowrap: bool,
    tabular: bool,
    width: Size,
    _p: std::marker::PhantomData<&'a ()>,
}

setters!(T { font: Font, size: f32, align: TextAlign, nowrap: bool, tabular: bool, width: Size });

impl T<'_> {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn color(mut self, c: Color) -> Self {
        self.color = Some(c);
        self
    }
}

/// Button options: `B::new().variant(Variant::Primary).icon(icon::SAVE)`.
#[derive(Clone, Copy, Default)]
pub struct B<'a> {
    variant: Variant,
    size: ControlSize,
    icon: Option<Icon>,
    disabled: bool,
    loading: bool,
    tooltip: Option<&'a str>,
    shortcut: Option<&'a str>,
}

setters!(B { variant: Variant, size: ControlSize, disabled: bool, loading: bool });

impl<'a> B<'a> {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn icon(mut self, i: Icon) -> Self {
        self.icon = Some(i);
        self
    }
    pub fn tooltip(mut self, t: &'a str) -> Self {
        self.tooltip = Some(t);
        self
    }
    pub fn shortcut(mut self, s: &'a str) -> Self {
        self.shortcut = Some(s);
        self
    }
    pub fn sm(self) -> Self {
        self.size(ControlSize::Sm)
    }
}

/// Text field options (`Ui::input`, `Ui::textarea`).
#[derive(Clone, Copy, Default)]
pub struct InputOpts<'a> {
    pub label: Option<&'a str>,
    pub placeholder: Option<&'a str>,
    pub icon: Option<Icon>,
    pub hint: Option<&'a str>,
    pub error: Option<&'a str>,
    pub disabled: bool,
    pub autofocus: bool,
    pub height: f32,
}

/// What a text field did this frame.
#[derive(Clone, Copy, Default, Debug)]
pub struct InputResult {
    pub submitted: bool,
}

/// The text of a text field: a fixed buffer CUI edits in place, always NUL terminated.
pub struct TextBuf {
    buf: Vec<u8>,
}

impl TextBuf {
    /// Room for `cap` bytes of text (UTF-8), plus the terminator.
    pub fn new(cap: usize) -> Self {
        Self { buf: vec![0; cap.max(1) + 1] }
    }
    /// The text up to the terminator (invalid UTF-8, which CUI does not write, is replaced).
    pub fn text(&self) -> String {
        let end = self.buf.iter().position(|&b| b == 0).unwrap_or(self.buf.len());
        String::from_utf8_lossy(&self.buf[..end]).into_owned()
    }
    /// Replaces the text, cut at a character boundary to fit; NUL bytes are dropped.
    pub fn set(&mut self, s: &str) {
        let room = self.buf.len() - 1;
        let mut out: Vec<u8> = Vec::with_capacity(s.len().min(room));
        for ch in s.chars().filter(|&c| c != '\0') {
            let mut tmp = [0u8; 4];
            let enc = ch.encode_utf8(&mut tmp).as_bytes();
            if out.len() + enc.len() > room {
                break;
            }
            out.extend_from_slice(enc);
        }
        self.buf.fill(0);
        self.buf[..out.len()].copy_from_slice(&out);
    }
    fn terminate(&mut self) {
        let last = self.buf.len() - 1;
        self.buf[last] = 0;
    }
}

/// A log console's lines. The storage is allocated here and CUI keeps pointers into it, so it is held as raw
/// pointers (not `Box`es, whose moves would assert uniqueness over memory CUI aliases) and freed in `Drop`.
pub struct LogBuffer {
    buf: NonNull<ffi::cui_log_buffer>,
    lines: NonNull<[ffi::cui_log_line]>,
    text: NonNull<[u8]>,
}

impl Drop for LogBuffer {
    fn drop(&mut self) {
        // SAFETY: the three came from Box::into_raw in `new` and are freed once, here; nothing else frees them,
        // and CUI only uses them through this LogBuffer (a log view's state holds no pointer past the frame).
        unsafe {
            drop(Box::from_raw(self.buf.as_ptr()));
            drop(Box::from_raw(self.lines.as_ptr()));
            drop(Box::from_raw(self.text.as_ptr()));
        }
    }
}

impl LogBuffer {
    pub fn new(lines: usize, text_bytes: usize) -> Self {
        let n_lines = lines.clamp(1, i32::MAX as usize);
        let n_text = text_bytes.clamp(16, u32::MAX as usize);
        let lines = NonNull::from(Box::leak(vec![ffi::cui_log_line::default(); n_lines].into_boxed_slice()));
        let text = NonNull::from(Box::leak(vec![0u8; n_text].into_boxed_slice()));
        let buf = NonNull::from(Box::leak(Box::new(ffi::cui_log_buffer::default())));
        // SAFETY: three live allocations owned by the returned value until Drop; the counts are their real lengths.
        unsafe {
            ffi::cui_log_init(buf.as_ptr(), lines.as_ptr().cast(), n_lines as c_int, text.as_ptr().cast(), n_text);
        };
        Self { buf, lines, text }
    }

    /// Appends one line (CUI drops a trailing newline and shows other control characters as spaces).
    pub fn append(&mut self, level: LogLevel, text: &str, time: f64) {
        let len = text.len().min(i32::MAX as usize) as c_int;
        // SAFETY: `text` is valid for `len` bytes; CUI copies them into the storage `buf` points to (owned by self,
        // borrowed mutably here).
        unsafe { ffi::cui_log_append_text(self.buf.as_ptr(), level.raw(), time, text.as_ptr().cast(), len) };
    }

    pub fn len(&self) -> usize {
        // SAFETY: `buf` is live while self is; a plain read.
        unsafe { (*self.buf.as_ptr()).count }.max(0) as usize
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Line `i` (0 is the oldest).
    pub fn line(&self, i: usize) -> Option<String> {
        let mut text: *const c_char = null();
        let i = c_int::try_from(i).ok()?;
        // SAFETY: CUI checks `i` against the ring and sets `text` to a terminated string inside the buffer.
        let rec = unsafe { ffi::cui_log_get(self.buf.as_ptr(), i, &mut text) };
        if rec.is_null() || text.is_null() {
            return None;
        }
        // SAFETY: as above, `text` is a terminated string in the buffer, valid while `self` is borrowed.
        Some(unsafe { std::ffi::CStr::from_ptr(text) }.to_string_lossy().into_owned())
    }
}

/// An image uploaded to CUI.
#[derive(Clone, Copy)]
pub struct Texture(ffi::cui_texture);

// ------------------------------------------------------------------------------------------------------------
// The frame
// ------------------------------------------------------------------------------------------------------------

/// The UI for one frame. Only the frame callback of `run` gets one.
pub struct Ui<'f> {
    ctx: *mut ffi::cui_ctx,
    arena: &'f RefCell<Vec<CString>>,
}

impl Ui<'_> {
    /// A C string that lives until the next frame starts. Every text the window draws passes here, file and app names
    /// included, so this is where characters that make text read as something else are left out (`util::honest`).
    fn s(&self, text: &str) -> *const c_char {
        let text = &*crate::util::honest(text);
        let c = CString::new(text).unwrap_or_else(|_| CString::new(text.replace('\0', "")).unwrap_or_default());
        let p = c.as_ptr();
        self.arena.borrow_mut().push(c); // the heap bytes do not move when the Vec grows
        p
    }

    fn opt_s(&self, t: Option<&str>) -> *const c_char {
        t.map_or(null(), |t| self.s(t))
    }

    fn box_opts(&self, l: &L) -> ffi::cui_box {
        ffi::cui_box {
            id: self.opt_s(l.id),
            width: l.width.0,
            height: l.height.0,
            max_width: l.max_width,
            pad: l.pad,
            pad_x: l.pad_x,
            pad_y: l.pad_y,
            pad_top: l.pad_top,
            pad_right: l.pad_right,
            pad_bottom: l.pad_bottom,
            pad_left: l.pad_left,
            gap: l.gap,
            wrap: l.wrap,
            align: l.align.raw(),
            justify: l.justify.raw(),
            bg: l.bg.unwrap_or_default(),
            border: l.border,
            border_color: l.border_color.unwrap_or_default(),
            radius: l.radius,
            elevation: l.elevation.raw(),
            ..Default::default()
        }
    }

    // ---- containers ----------------------------------------------------------------------------------------

    /// `cui_column(ui, ...) { f }`
    pub fn column<R>(&self, l: L, f: impl FnOnce(&Self) -> R) -> R {
        let o = self.box_opts(&l);
        // SAFETY: live context, options valid for the call (strings in the arena); closed by cui_box_end below.
        unsafe { ffi::cui_column_begin(self.ctx, &o) };
        let r = f(self);
        // SAFETY: closes the box opened above (a panic aborts the process, so begin and end always pair).
        unsafe { ffi::cui_box_end(self.ctx) };
        r
    }

    /// `cui_row(ui, ...) { f }`
    pub fn row<R>(&self, l: L, f: impl FnOnce(&Self) -> R) -> R {
        let o = self.box_opts(&l);
        // SAFETY: as in `column`.
        unsafe { ffi::cui_row_begin(self.ctx, &o) };
        let r = f(self);
        // SAFETY: as in `column`.
        unsafe { ffi::cui_box_end(self.ctx) };
        r
    }

    /// `cui_box(ui, .dir = ...) { f }`: a column by default; `dir` picks a row or a stack (children on top of
    /// each other).
    pub fn boxed<R>(&self, dir: Dir, l: L, f: impl FnOnce(&Self) -> R) -> R {
        let mut o = self.box_opts(&l);
        o.dir = dir.raw();
        // SAFETY: as in `column`.
        unsafe { ffi::cui_box_begin(self.ctx, &o) };
        let r = f(self);
        // SAFETY: as in `column`.
        unsafe { ffi::cui_box_end(self.ctx) };
        r
    }

    /// `cui_scroll(ui, .id = id, ...) { f }`
    pub fn scroll<R>(&self, id: &str, height: Size, gap: f32, f: impl FnOnce(&Self) -> R) -> R {
        self.scroll_fade(id, height, gap, None, f)
    }

    /// As `scroll`; with a colour, the content fades into it at an edge with more to scroll.
    pub fn scroll_fade<R>(
        &self,
        id: &str,
        height: Size,
        gap: f32,
        fade: Option<Color>,
        f: impl FnOnce(&Self) -> R,
    ) -> R {
        let o = ffi::cui_scroll_opts {
            fade_edges: fade.is_some(),
            fade_color: fade.unwrap_or_default(),
            id: self.s(id),
            height: height.0,
            gap,
            ..Default::default()
        };
        // SAFETY: as in `column`; closed by cui_scroll_end.
        unsafe { ffi::cui_scroll_begin(self.ctx, &o) };
        let r = f(self);
        // SAFETY: closes the scroll area opened above.
        unsafe { ffi::cui_scroll_end(self.ctx) };
        r
    }

    /// Everything inside is greyed out and takes no input while `disabled`.
    pub fn disabled<R>(&self, disabled: bool, f: impl FnOnce(&Self) -> R) -> R {
        // SAFETY: live context; popped below.
        unsafe { ffi::cui_push_disabled(self.ctx, disabled) };
        let r = f(self);
        // SAFETY: pops the state pushed above.
        unsafe { ffi::cui_pop_disabled(self.ctx) };
        r
    }

    /// Everything inside gets ids under `i`, for repeated rows.
    pub fn id_scope<R>(&self, i: usize, f: impl FnOnce(&Self) -> R) -> R {
        // SAFETY: live context; popped below.
        unsafe { ffi::cui_push_id_int(self.ctx, i.min(c_int::MAX as usize) as c_int) };
        let r = f(self);
        // SAFETY: pops the id pushed above.
        unsafe { ffi::cui_pop_id(self.ctx) };
        r
    }

    /// Everything inside gets ids under `key`, for rows known by a name.
    pub fn key_scope<R>(&self, key: &str, f: impl FnOnce(&Self) -> R) -> R {
        let k = self.s(key);
        // SAFETY: live context; the string lives in the frame arena; popped below.
        unsafe { ffi::cui_push_id(self.ctx, k) };
        let r = f(self);
        // SAFETY: pops the id pushed above.
        unsafe { ffi::cui_pop_id(self.ctx) };
        r
    }

    /// `cui_accordion(ui, title, open) { f }`: the body runs only while it is open.
    pub fn accordion(&self, title: &str, open: &mut bool, f: impl FnOnce(&Self)) {
        let t = self.s(title);
        // SAFETY: live context; `open` is a valid bool for the call (CUI reads and flips it, keeps no pointer).
        if unsafe { ffi::cui_accordion_begin(self.ctx, t, open) } {
            f(self);
            // SAFETY: closes what a true cui_accordion_begin opened.
            unsafe { ffi::cui_accordion_end(self.ctx) };
        }
    }

    /// `cui_dialog(ui, title, open, ...) { f }`: a modal; the body runs while it is shown (also while it fades
    /// out after `open` turns false). Esc, a click outside and the corner x set `open` to false.
    pub fn dialog(&self, title: &str, open: &mut bool, description: Option<&str>, width: f32, f: impl FnOnce(&Self)) {
        let o = ffi::cui_dialog_opts { description: self.opt_s(description), width, ..Default::default() };
        let t = self.s(title);
        // SAFETY: live context; `open` valid for the call (no pointer kept); strings in the arena.
        if unsafe { ffi::cui_dialog_begin(self.ctx, t, open, &o) } {
            f(self);
            // SAFETY: closes what a true cui_dialog_begin opened.
            unsafe { ffi::cui_dialog_end(self.ctx) };
        }
    }

    /// `cui_dialog_footer(ui) { f }`: the buttons row at the bottom of a dialog.
    pub fn dialog_footer(&self, f: impl FnOnce(&Self)) {
        // SAFETY: live context; closed below.
        unsafe { ffi::cui_dialog_footer_begin(self.ctx) };
        f(self);
        // SAFETY: closes the footer opened above.
        unsafe { ffi::cui_dialog_footer_end(self.ctx) };
    }

    /// `cui_skeleton_group(ui) { f }`: placeholders that share one shine.
    pub fn skeleton_group(&self, f: impl FnOnce(&Self)) {
        let o = ffi::cui_skeleton_group_opts::default();
        // SAFETY: live context; closed below.
        unsafe { ffi::cui_skeleton_group_begin_ex(self.ctx, &o) };
        f(self);
        // SAFETY: closes the group opened above.
        unsafe { ffi::cui_skeleton_group_end(self.ctx) };
    }

    // ---- leaves ----------------------------------------------------------------------------------------------

    pub fn text(&self, s: &str, t: T) {
        let o = ffi::cui_text_opts {
            font: t.font.0,
            size: t.size,
            color: t.color.unwrap_or_default(),
            align: t.align.raw(),
            nowrap: t.nowrap,
            tabular: t.tabular,
            width: t.width.0,
            ..Default::default()
        };
        let p = self.s(s);
        // SAFETY: live context; the text is copied by CUI (and kept in the arena besides).
        unsafe { ffi::cui_text_ex(self.ctx, p, &o) };
    }

    fn button_opts(&self, b: &B) -> ffi::cui_button_opts {
        ffi::cui_button_opts {
            variant: b.variant.raw(),
            size: b.size.raw(),
            icon: icon_ptr(b.icon),
            disabled: b.disabled,
            loading: b.loading,
            tooltip: self.opt_s(b.tooltip),
            shortcut: self.opt_s(b.shortcut),
            ..Default::default()
        }
    }

    /// True when clicked this frame.
    pub fn button(&self, label: &str, b: B) -> bool {
        let o = self.button_opts(&b);
        let l = self.s(label);
        // SAFETY: live context; options and label valid until the next frame.
        unsafe { ffi::cui_button_ex(self.ctx, l, &o) }
    }

    pub fn icon_button(&self, i: Icon, b: B) -> bool {
        let o = self.button_opts(&b);
        // SAFETY: live context; the icon is a static terminated string.
        unsafe { ffi::cui_icon_button_ex(self.ctx, i.ptr(), &o) }
    }

    /// A button that copies `text` to the clipboard and shows a tick.
    pub fn copy_button(&self, id: &str, text: &str) -> bool {
        let (i, t) = (self.s(id), self.s(text));
        // SAFETY: live context; strings valid until the next frame.
        unsafe { ffi::cui_copy_button(self.ctx, i, t) }
    }

    pub fn icon(&self, i: Icon, size: f32, c: Color) {
        // SAFETY: live context; static icon string.
        unsafe { ffi::cui_icon(self.ctx, i.ptr(), size, c) };
    }

    pub fn spacer(&self) {
        // SAFETY: live context.
        unsafe { ffi::cui_spacer(self.ctx) };
    }

    pub fn gap(&self, size: f32) {
        // SAFETY: live context.
        unsafe { ffi::cui_gap(self.ctx, size) };
    }

    pub fn separator(&self) {
        // SAFETY: live context.
        unsafe { ffi::cui_separator(self.ctx) };
    }

    /// A sidebar row: icon, title, a quieter line under it. True when clicked.
    pub fn list_item(&self, title: &str, icon: Option<Icon>, subtitle: Option<&str>, selected: bool) -> bool {
        let o = ffi::cui_list_item_opts {
            icon: icon_ptr(icon),
            subtitle: self.opt_s(subtitle),
            selected,
            ..Default::default()
        };
        let t = self.s(title);
        // SAFETY: live context; strings valid until the next frame.
        unsafe { ffi::cui_list_item_ex(self.ctx, t, &o) }
    }

    pub fn badge(&self, text: &str, icon: Option<Icon>, size: ControlSize, tone: Tone) {
        // CUI's own tint disappears on Penjing's see-through dark surfaces, and a filled badge is the loudest thing on
        // the page. So in dark mode: the tone as a thin veil, and light words in the same tone.
        if self.theme_mode() == ThemeMode::Dark
            && let Some(hex) = match tone {
                Tone::Success => Some(0x55d69f),
                Tone::Danger => Some(0xf2716c),
                Tone::Warning => Some(0xf2bd68),
                Tone::Info => Some(0x7cc4f5),
                _ => None,
            }
        {
            let c = rgb(hex);
            let ink = mix(c, rgb(0xffffff), 0.35);
            let (h, pad) = if size == ControlSize::Sm { (20.0, 7.0) } else { (24.0, 9.0) };
            self.row(
                L::new().h(px(h)).pad_x(pad).gap(4.0).radius(6.0).bg(alpha_of(c, 0.20)).align(Align::Center),
                |ui| {
                    if let Some(i) = icon {
                        ui.icon(i, 12.0, ink);
                    }
                    ui.text(text, T::new().size(12.0).font(Font::MEDIUM).color(ink).nowrap(true));
                },
            );
            return;
        }
        let o = ffi::cui_badge_opts { icon: icon_ptr(icon), size: size.raw(), tone: tone.raw(), ..Default::default() };
        let t = self.s(text);
        // SAFETY: live context; strings valid until the next frame.
        unsafe { ffi::cui_badge_ex(self.ctx, t, &o) };
    }

    /// A progress bar; `value` is 0..1 (ignored when indeterminate).
    pub fn progress(&self, value: f32, height: f32, tone: Tone, indeterminate: bool, dither: bool) {
        let o = ffi::cui_progress_opts { height, tone: tone.raw(), indeterminate, dither, ..Default::default() };
        let v = if value.is_finite() { value.clamp(0.0, 1.0) } else { 0.0 };
        // SAFETY: live context.
        unsafe { ffi::cui_progress_ex(self.ctx, v, &o) };
    }

    /// The window's drawing area in logical pixels: (width, height).
    pub fn viewport(&self) -> (f32, f32) {
        // SAFETY: live context.
        let s = unsafe { ffi::cui_viewport_size(self.ctx) };
        (s.x, s.y)
    }

    pub fn spinner(&self, size: f32, style: SpinnerStyle, c: Option<Color>) {
        let o = ffi::cui_spinner_opts { style: style.raw(), color: c.unwrap_or_default(), ..Default::default() };
        // SAFETY: live context.
        unsafe { ffi::cui_spinner_ex(self.ctx, size, &o) };
    }

    pub fn skeleton(&self, w: Size, h: f32) {
        // SAFETY: live context.
        unsafe { ffi::cui_skeleton(self.ctx, w.0, h) };
    }

    /// An empty state with a title, a description and maybe a button. True when the button is clicked.
    pub fn empty_state(&self, title: &str, icon: Icon, description: &str, action: Option<&str>) -> bool {
        let o = ffi::cui_empty_opts {
            icon: icon.ptr(),
            description: self.s(description),
            action: self.opt_s(action),
            ..Default::default()
        };
        let t = self.s(title);
        // SAFETY: live context; strings valid until the next frame.
        unsafe { ffi::cui_empty_state_ex(self.ctx, t, &o) }
    }

    pub fn alert(&self, title: &str, description: &str, tone: Tone) {
        let o = ffi::cui_alert_opts { description: self.s(description), tone: tone.raw(), ..Default::default() };
        let t = self.s(title);
        // SAFETY: live context; strings valid until the next frame.
        unsafe { ffi::cui_alert_ex(self.ctx, t, &o) };
    }

    /// A checkbox; true when it changed this frame.
    pub fn checkbox(&self, label: &str, value: &mut bool, description: Option<&str>) -> bool {
        let o = ffi::cui_check_opts { description: self.opt_s(description), ..Default::default() };
        let l = self.s(label);
        // SAFETY: live context; `value` is a valid bool for the call, CUI keeps no pointer to it.
        unsafe { ffi::cui_checkbox_ex(self.ctx, l, value, &o) }
    }

    /// A switch; true when it changed this frame. A label starting with "##" is an id only.
    pub fn switch(&self, label: &str, value: &mut bool, disabled: bool) -> bool {
        let o = ffi::cui_check_opts { disabled, ..Default::default() };
        let l = self.s(label);
        // SAFETY: as in `checkbox`.
        unsafe { ffi::cui_switch_ex(self.ctx, l, value, &o) }
    }

    /// A slider; true when it changed this frame.
    pub fn slider(&self, label: &str, value: &mut f32, min: f32, max: f32, step: f32, format: &str) -> bool {
        let mut o = ffi::cui_slider_opts { step, ..Default::default() };
        // CUI formats the value with this printf format and one double: only a single float conversion is safe.
        o.format = self.s(if format_is_one_float(format) { format } else { "%.0f" });
        let l = self.s(label);
        // Finite, ordered bounds and a value between them, whatever the engine said.
        let min = if min.is_finite() { min } else { 0.0 };
        let max = if max.is_finite() && max > min { max } else { min + 1.0 };
        o.step = if o.step.is_finite() && o.step > 0.0 { o.step } else { 0.0 };
        *value = if value.is_finite() { value.clamp(min, max) } else { min };
        // SAFETY: live context; `value` valid for the call; the format takes exactly one double.
        unsafe { ffi::cui_slider_ex(self.ctx, l, value, min, max, &o) }
    }

    /// Segmented control; `index` is clamped into range first. True when the choice changed.
    pub fn segmented(
        &self,
        id: &str,
        items: &[&str],
        icons: Option<&[Icon]>,
        index: &mut usize,
        full_width: bool,
    ) -> bool {
        if items.is_empty() || items.len() > c_int::MAX as usize {
            return false;
        }
        let ptrs: Vec<*const c_char> = items.iter().map(|s| self.s(s)).collect();
        let icon_ptrs: Option<Vec<*const c_char>> =
            icons.filter(|i| i.len() == items.len()).map(|i| i.iter().map(|x| x.ptr()).collect());
        let o = ffi::cui_segmented_opts {
            full_width,
            icons: icon_ptrs.as_ref().map_or(null(), std::vec::Vec::as_ptr),
            ..Default::default()
        };
        let mut idx = (*index).min(items.len() - 1) as c_int;
        let i = self.s(id);
        // SAFETY: live context; `ptrs` (and `icon_ptrs`, same length) hold `items.len()` valid strings for the
        // call; `idx` is in range, and CUI only writes in-range values back.
        let changed = unsafe { ffi::cui_segmented_ex(self.ctx, i, ptrs.as_ptr(), ptrs.len() as c_int, &mut idx, &o) };
        *index = (idx.max(0) as usize).min(items.len() - 1);
        changed
    }

    /// A drop-down list of `items`; `index` is clamped into range first. `width` None: as wide as its longest item.
    /// True when the choice changed.
    pub fn select(&self, id: &str, items: &[&str], index: &mut usize, width: Option<f32>) -> bool {
        if items.is_empty() || items.len() > c_int::MAX as usize {
            return false;
        }
        let ptrs: Vec<*const c_char> = items.iter().map(|s| self.s(s)).collect();
        let mut o = ffi::cui_select_opts::default();
        if let Some(w) = width {
            o.width = px(w).0;
        }
        let mut idx = (*index).min(items.len() - 1) as c_int;
        let i = self.s(id);
        // SAFETY: live context; `ptrs` holds `items.len()` valid strings for the call; `idx` is in range, and CUI
        // only writes in-range values back.
        let changed = unsafe { ffi::cui_select_ex(self.ctx, i, ptrs.as_ptr(), ptrs.len() as c_int, &mut idx, &o) };
        *index = (idx.max(0) as usize).min(items.len() - 1);
        changed
    }

    /// Light, Dark (and System): 0, 1, 2. True when changed.
    pub fn theme_switcher(&self, mode: &mut usize, with_system: bool) -> bool {
        let max = if with_system { 2 } else { 1 };
        let mut m = (*mode).min(max) as c_int;
        // SAFETY: live context; `m` is a valid mode for the call.
        let changed = unsafe { ffi::cui_theme_switcher(self.ctx, &mut m, with_system) };
        *mode = (m.max(0) as usize).min(max);
        changed
    }

    fn input_opts(&self, o: &InputOpts) -> ffi::cui_input_opts {
        ffi::cui_input_opts {
            label: self.opt_s(o.label),
            placeholder: self.opt_s(o.placeholder),
            icon: icon_ptr(o.icon),
            hint: self.opt_s(o.hint),
            error: self.opt_s(o.error),
            disabled: o.disabled,
            autofocus: o.autofocus,
            height: o.height,
            width: FILL.0,
            ..Default::default()
        }
    }

    fn flags(r: c_int) -> InputResult {
        InputResult { submitted: r & ffi::CUI_SUBMITTED as c_int != 0 }
    }

    /// A single line text field editing `buf` in place.
    pub fn input(&self, id: &str, buf: &mut TextBuf, o: InputOpts) -> InputResult {
        buf.terminate();
        let c = self.input_opts(&o);
        let i = self.s(id);
        // SAFETY: live context; `buf` is a terminated buffer of exactly `buf.len()` bytes, which CUI writes
        // within (it keeps the terminator in range); no pointer to it is kept after the call.
        let r = unsafe { ffi::cui_input_ex(self.ctx, i, buf.buf.as_mut_ptr().cast(), buf.buf.len(), &c) };
        buf.terminate();
        Self::flags(r)
    }

    /// A multi-line text area editing `buf` in place.
    pub fn textarea(&self, id: &str, buf: &mut TextBuf, o: InputOpts) -> InputResult {
        buf.terminate();
        let c = self.input_opts(&o);
        let i = self.s(id);
        // SAFETY: as in `input`.
        let r = unsafe { ffi::cui_textarea_ex(self.ctx, i, buf.buf.as_mut_ptr().cast(), buf.buf.len(), &c) };
        buf.terminate();
        Self::flags(r)
    }

    /// The log console (toolbar with filters, search, follow, copy and clear).
    pub fn log_view(&self, id: &str, log: &mut LogBuffer, height: f32) {
        let o = ffi::cui_log_view_opts { height, ..Default::default() };
        let i = self.s(id);
        // SAFETY: live context; `log` was set up by cui_log_init and its storage is owned by `log`.
        unsafe { ffi::cui_log_view_ex(self.ctx, i, log.buf.as_ptr(), &o) };
    }

    pub fn image(&self, t: Texture, w: Size, h: Size) {
        self.image_round(t, w, h, 0.0);
    }

    /// `image` with rounded corners.
    pub fn image_round(&self, t: Texture, w: Size, h: Size, radius: f32) {
        let o = ffi::cui_image_opts { width: w.0, height: h.0, radius, ..Default::default() };
        // SAFETY: live context; the texture came from cui_image_create on this context.
        unsafe { ffi::cui_image_ex(self.ctx, t.0, &o) };
    }

    /// Loads a PNG or JPEG file (CUI decodes it with stb_image; an SVG cannot be drawn). None when it cannot be read.
    pub fn image_load(&self, path: &str) -> Option<Texture> {
        if path.contains('\0') || path.is_empty() {
            return None;
        }
        let p = self.s(path);
        let (mut w, mut h): (c_int, c_int) = (0, 0);
        // SAFETY: live context; `p` is a terminated string valid for the call; `w` and `h` are valid to write.
        let t = unsafe { ffi::cui_image_load(self.ctx, p, &mut w, &mut h) };
        (t != 0).then_some(Texture(t))
    }

    /// Uploads `w` x `h` RGBA pixels. None when the size does not match the data.
    pub fn image_create(&self, w: usize, h: usize, rgba: &[u8]) -> Option<Texture> {
        if w == 0 || h == 0 || w > 16384 || h > 16384 || rgba.len() != w * h * 4 {
            return None;
        }
        // SAFETY: live context; `rgba` holds exactly w * h * 4 bytes, read during the call.
        let t = unsafe { ffi::cui_image_create(self.ctx, w as c_int, h as c_int, rgba.as_ptr().cast()) };
        (t != 0).then_some(Texture(t))
    }

    /// A canvas the size of `w` x `h` that `paint` draws into when the frame is drawn. `data` is copied.
    /// A painted area. It takes the mouse: returns (hovered, pressed this frame) for it.
    pub fn canvas<D: Copy + 'static>(
        &self,
        id: &str,
        w: Size,
        h: Size,
        data: D,
        paint: fn(&Painter, Rect, &D),
    ) -> (bool, bool) {
        let (h, p, _) = self.canvas_click(id, w, h, data, paint);
        (h, p)
    }

    /// Like `canvas`, and also whether it was clicked this frame: (hovered, pressed, clicked).
    pub fn canvas_click<D: Copy + 'static>(
        &self,
        id: &str,
        w: Size,
        h: Size,
        data: D,
        paint: fn(&Painter, Rect, &D),
    ) -> (bool, bool, bool) {
        #[repr(C)]
        struct Payload<D> {
            paint: fn(&Painter, Rect, &D),
            data: D,
        }
        extern "C" fn trampoline<D: Copy>(ctx: *mut ffi::cui_ctx, r: ffi::cui_rect, user: *mut c_void) {
            if user.is_null() {
                return;
            }
            // SAFETY: `user` is CUI's copy of a Payload<D> made by `canvas` below, 16-byte aligned (its frame
            // arena), alive until the frame is drawn; `ctx` is the live context drawing it.
            let p = unsafe { &*(user as *const Payload<D>) };
            (p.paint)(&Painter { ctx }, r, &p.data);
        }
        const { assert!(std::mem::align_of::<Payload<D>>() <= 16, "CUI copies canvas data 16-byte aligned") };
        let payload = Payload { paint, data };
        let i = self.s(id);
        // SAFETY: live context; CUI copies `size_of` bytes of the payload into its frame arena (D is Copy, so a
        // bitwise copy is a valid value) and calls the trampoline with that copy.
        let r = unsafe {
            ffi::cui_canvas(
                self.ctx,
                i,
                w.0,
                h.0,
                Some(trampoline::<D>),
                (&payload as *const Payload<D>).cast(),
                std::mem::size_of::<Payload<D>>(),
            )
        };
        (r.hovered, r.pressed, r.clicked)
    }

    pub fn toast(&self, title: &str, description: Option<&str>, tone: Tone) {
        let o = ffi::cui_toast_opts { description: self.opt_s(description), tone: tone.raw(), ..Default::default() };
        let t = self.s(title);
        // SAFETY: live context; CUI copies title and description.
        unsafe { ffi::cui_toast_ex(self.ctx, t, &o) };
    }

    // ---- the rest ----------------------------------------------------------------------------------------------

    pub fn time(&self) -> f64 {
        // SAFETY: live context.
        unsafe { ffi::cui_time(self.ctx) }
    }

    /// Asks for a frame within `seconds` even with no input.
    pub fn request_wakeup(&self, seconds: f32) {
        // SAFETY: live context.
        unsafe { ffi::cui_request_wakeup(self.ctx, seconds) };
    }

    pub fn shortcut(&self, mods: c_int, key: Key) -> bool {
        // SAFETY: live context; `key` is a valid cui_key.
        unsafe { ffi::cui_shortcut(self.ctx, mods, key.raw()) }
    }

    /// A text field has the keyboard.
    pub fn wants_keyboard(&self) -> bool {
        // SAFETY: live context.
        unsafe { ffi::cui_wants_keyboard(self.ctx) }
    }

    pub fn theme_mode(&self) -> ThemeMode {
        // SAFETY: live context.
        if unsafe { ffi::cui_get_theme_mode(self.ctx) } == ffi::CUI_THEME_DARK {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        }
    }

    pub fn accent(&self) -> Accent {
        // SAFETY: live context.
        let a = unsafe { ffi::cui_get_accent(self.ctx) };
        Accent::ALL.into_iter().find(|x| x.raw() == a).unwrap_or_default()
    }

    /// Changes the accent: the theme moves to it over a third of a second.
    pub fn set_accent(&self, a: Accent) {
        // SAFETY: live context; a valid accent.
        unsafe { ffi::cui_set_accent(self.ctx, a.raw()) };
    }

    /// A theme colour as it is now (a token is only a name until it is drawn).
    pub fn token_color(&self, t: Token) -> Color {
        // SAFETY: live context; a valid token.
        unsafe { ffi::cui_token_color(self.ctx, t.raw() as ffi::cui_token) }
    }

    /// Reduced motion: every CUI animation jumps to its end.
    pub fn set_reduced_motion(&self, reduced: bool) {
        // SAFETY: live context.
        unsafe { ffi::cui_set_reduced_motion(self.ctx, reduced) };
    }

    /// A value that eases towards `target` (0.4 s), remembered under `id`; frames are asked for while it moves.
    pub fn animate(&self, id: &str, target: f32) -> f32 {
        let i = self.s(id);
        // SAFETY: live context; the string lives in the frame arena.
        unsafe {
            let id = ffi::cui_make_id(self.ctx, i);
            ffi::cui_animate(self.ctx, id, target)
        }
    }

    /// Tooltip for the previous component.
    pub fn tooltip(&self, text: &str) {
        let t = self.s(text);
        // SAFETY: live context; the string lives in the frame arena.
        unsafe { ffi::cui_tooltip(self.ctx, t) };
    }

    pub fn set_theme_mode(&self, m: ThemeMode) {
        // SAFETY: live context; a valid mode.
        unsafe { ffi::cui_set_theme(self.ctx, m.raw()) };
    }

    /// Changes one of the theme's colours (applies from the next frame).
    pub fn set_token(&self, t: Token, c: Color) {
        // SAFETY: live context; cui_theme_get returns the context's theme; the index is below CUI_TOKEN_COUNT.
        unsafe {
            let th = ffi::cui_theme_get(self.ctx);
            if let Some(slot) = (*th).colors.get_mut(t.raw()) {
                *slot = c;
            }
        }
    }

    /// The theme's raised shadow (two layers): y offset, blur, spread, alpha.
    pub fn set_raised_shadow(&self, layers: [(f32, f32, f32, f32); 2]) {
        // SAFETY: live context; plain values written into the context's theme.
        unsafe {
            let th = ffi::cui_theme_get(self.ctx);
            for (i, (y, blur, spread, alpha)) in layers.into_iter().enumerate() {
                (*th).shadow_raised[i] = ffi::cui_shadow { y, blur, spread, alpha };
            }
        }
    }

    /// Loads a TrueType/OpenType font file. None when it cannot be read.
    pub fn load_font(&self, path: &str) -> Option<Font> {
        let p = self.s(path);
        // SAFETY: live context; CUI reads the file during the call and keeps its own copy.
        let f = unsafe { ffi::cui_font_load_file(self.ctx, p) };
        (f >= 0).then_some(Font(f))
    }

    /// Makes `role` (BODY, MEDIUM, ...) use `font`: one of the embedded fonts or one from `load_font`. Takes
    /// effect at once for every text drawn from now on.
    pub fn set_font_role(&self, role: Font, font: Font) {
        // SAFETY: live context; CUI ignores a role or font it does not know.
        unsafe { ffi::cui_font_set_role(self.ctx, role.0, font.0) };
    }

    /// Glyphs missing from `font` come from `fallback`.
    pub fn add_font_fallback(&self, font: Font, fallback: Font) {
        // SAFETY: live context; both are fonts of this context.
        unsafe { ffi::cui_font_add_fallback(self.ctx, font.0, fallback.0) };
    }

    /// The mouse, in points: where it is, and whether a button went down this frame.
    pub fn mouse_pos(&self) -> (f32, f32) {
        // SAFETY: live context.
        let v = unsafe { ffi::cui_mouse_pos(self.ctx) };
        (v.x, v.y)
    }
    pub fn mouse_pressed(&self, right: bool) -> bool {
        let b = if right { ffi::CUI_MOUSE_RIGHT } else { ffi::CUI_MOUSE_LEFT };
        // SAFETY: live context; a valid button.
        unsafe { ffi::cui_mouse_clicked(self.ctx, b) }
    }

    /// The window's X11 id, when CUI's X11 backend draws it (on Wayland that is XWayland). None otherwise.
    pub fn x11_window(&self) -> Option<u64> {
        // SAFETY: NULL is the running app (a frame is running); the backend name is a static string CUI owns.
        unsafe {
            let b = ffi::cui_app_backend(std::ptr::null_mut());
            if b.is_null() || std::ffi::CStr::from_ptr(b).to_bytes() != b"x11" {
                return None;
            }
            let w = ffi::cui_app_native_window(std::ptr::null_mut()) as usize as u64;
            (w != 0).then_some(w)
        }
    }
}

/// Drawing inside a canvas.
pub struct Painter {
    ctx: *mut ffi::cui_ctx,
}

impl Painter {
    pub fn rect_gradient(&self, r: Rect, radius: f32, top: Color, bottom: Color) {
        let c = ffi::cui_corners { tl: radius, tr: radius, br: radius, bl: radius };
        // SAFETY: called by CUI while it draws the canvas, with the live context.
        unsafe { ffi::cui_draw_rect_gradient(self.ctx, r, c, top, bottom) };
    }

    /// A filled rounded rectangle.
    pub fn rect(&self, r: Rect, radius: f32, c: Color) {
        self.rect_gradient(r, radius, c, c);
    }

    pub fn circle(&self, x: f32, y: f32, radius: f32, c: Color) {
        // SAFETY: called by CUI while it draws the canvas, with the live context.
        unsafe { ffi::cui_draw_circle(self.ctx, ffi::cui_vec2 { x, y }, radius, c) };
    }

    /// A circle's outline: an arc over the whole turn.
    pub fn ring(&self, x: f32, y: f32, radius: f32, thickness: f32, c: Color) {
        // SAFETY: as in `circle`.
        unsafe {
            ffi::cui_draw_arc(self.ctx, ffi::cui_vec2 { x, y }, radius, 0.0, std::f32::consts::TAU, thickness, c);
        };
    }

    pub fn line(&self, a: (f32, f32), b: (f32, f32), thickness: f32, c: Color) {
        // SAFETY: as in `circle`.
        unsafe {
            ffi::cui_draw_line(
                self.ctx,
                ffi::cui_vec2 { x: a.0, y: a.1 },
                ffi::cui_vec2 { x: b.0, y: b.1 },
                thickness,
                c,
            );
        };
    }

    /// A line through the points.
    pub fn polyline(&self, pts: &[(f32, f32)], thickness: f32, c: Color) {
        let v: Vec<ffi::cui_vec2> = pts.iter().map(|&(x, y)| ffi::cui_vec2 { x, y }).collect();
        // SAFETY: as in `circle`; the points live for the call.
        unsafe { ffi::cui_draw_polyline(self.ctx, v.as_ptr(), v.len() as c_int, thickness, c, false) };
    }

    /// Draws only inside `r` until `unclip`.
    pub fn clip(&self, r: Rect) {
        // SAFETY: as in `circle`.
        unsafe { ffi::cui_push_clip(self.ctx, r) };
    }

    pub fn unclip(&self) {
        // SAFETY: pops what `clip` pushed.
        unsafe { ffi::cui_pop_clip(self.ctx) };
    }

    /// A blurred rounded rectangle (CUI's Gaussian shadow), used for soft glows.
    pub fn shadow(&self, r: Rect, radius: f32, blur: f32, c: Color) {
        let k = ffi::cui_corners { tl: radius, tr: radius, br: radius, bl: radius };
        // SAFETY: as in `rect_gradient`.
        unsafe { ffi::cui_draw_shadow(self.ctx, r, k, blur, 0.0, ffi::cui_vec2 { x: 0.0, y: 0.0 }, c) };
    }
}

/// True when `f` is a printf format with exactly one float conversion (`%f`, `%.0f`, `%g`, ...) and maybe `%%`.
/// A PNG or JPEG in memory as (width, height, RGBA), with CUI's own decoder; it touches no window, so it may run off the
/// UI thread. The caller checks the size the header promises first.
pub fn decode_image(bytes: &[u8]) -> Option<(usize, usize, Vec<u8>)> {
    unsafe extern "C" {
        fn cui__png_decode(data: *const u8, len: c_int, w: *mut c_int, h: *mut c_int) -> *mut u8;
        fn cui__png_free(px: *mut u8);
    }
    let len = c_int::try_from(bytes.len()).ok()?;
    let (mut w, mut h): (c_int, c_int) = (0, 0);
    // SAFETY: `bytes` is valid for `len` bytes during the call; `w` and `h` are valid to write; the decoder keeps nothing.
    let px = unsafe { cui__png_decode(bytes.as_ptr(), len, &mut w, &mut h) };
    if px.is_null() {
        return None;
    }
    let (w, h) = (w.max(0) as usize, h.max(0) as usize);
    // SAFETY: a non-null answer is w * h RGBA pixels, owned by the caller until freed below.
    let out = unsafe { std::slice::from_raw_parts(px, w * h * 4) }.to_vec();
    // SAFETY: `px` came from the decoder and is freed once.
    unsafe { cui__png_free(px) };
    (w > 0 && h > 0).then_some((w, h, out))
}

pub fn format_is_one_float(f: &str) -> bool {
    let b = f.as_bytes();
    let mut convs = 0;
    let mut i = 0;
    while i < b.len() {
        if b[i] != b'%' {
            i += 1;
            continue;
        }
        i += 1;
        if i < b.len() && b[i] == b'%' {
            i += 1;
            continue;
        }
        while i < b.len() && (b[i] == b'.' || b[i].is_ascii_digit() || matches!(b[i], b'-' | b'+' | b' ' | b'#')) {
            i += 1;
        }
        match b.get(i) {
            Some(b'f' | b'F' | b'g' | b'G' | b'e' | b'E') => convs += 1,
            _ => return false,
        }
        i += 1;
    }
    convs == 1
}

// ------------------------------------------------------------------------------------------------------------
// The app
// ------------------------------------------------------------------------------------------------------------

/// The window.
pub struct AppDesc<'a> {
    pub title: &'a str,
    pub width: i32,
    pub height: i32,
    pub min_width: i32,
    pub min_height: i32,
    pub accent: Accent,
    pub app_id: Option<&'a str>,
}

/// One app at a time: CUI keeps the running app in a process global.
static RUNNING: AtomicBool = AtomicBool::new(false);

// The client-side frame and the scale factor (vendored patches 0002, 0003 and 0006, cui_app.h): not in bindings.rs,
// which is generated from upstream.
unsafe extern "C" {
    fn cui_app_request_client_frame(radius: f32, edge: f32);
    fn cui_app_has_client_frame(app: *mut ffi::cui_app) -> bool;
    fn cui_app_begin_move(app: *mut ffi::cui_app);
    fn cui_app_show_window_menu(app: *mut ffi::cui_app);
    fn cui_app_minimize(app: *mut ffi::cui_app);
    fn cui_app_toggle_maximize(app: *mut ffi::cui_app);
    fn cui_app_is_maximized(app: *mut ffi::cui_app) -> bool;
    fn cui_app_has_square_corners(app: *mut ffi::cui_app) -> bool;
    fn cui_app_set_scale_factor(factor: f32);
}

/// The person's own text size (vendored patch 0003): the window's scale is the system's times `factor`, so 1.15
/// makes everything 15% larger on top of a HiDPI scale. Call before `run`; it is read when the window opens.
pub fn set_scale_factor(factor: f32) {
    // SAFETY: sets one number CUI reads when it creates the window.
    unsafe { cui_app_set_scale_factor(factor) }
}

/// The window draws its own frame: no title bar from the window manager, rounded corners of `radius` points,
/// resize edges `edge` points wide. Call before `run`.
pub fn request_client_frame(radius: f32, edge: f32) {
    // SAFETY: sets two numbers CUI reads when it creates the window.
    unsafe { cui_app_request_client_frame(radius, edge) }
}

/// The window's own frame, for its title area and buttons. Only while a frame runs (NULL is the running app).
pub mod frame {
    use std::ptr::null_mut;
    pub fn active() -> bool {
        // SAFETY: NULL is the running app; the call reads its state.
        unsafe { super::cui_app_has_client_frame(null_mut()) }
    }
    pub fn begin_move() {
        // SAFETY: as above; the window manager takes the pointer.
        unsafe { super::cui_app_begin_move(null_mut()) }
    }
    pub fn window_menu() {
        // SAFETY: as above.
        unsafe { super::cui_app_show_window_menu(null_mut()) }
    }
    pub fn minimize() {
        // SAFETY: as above.
        unsafe { super::cui_app_minimize(null_mut()) }
    }
    pub fn toggle_maximize() {
        // SAFETY: as above.
        unsafe { super::cui_app_toggle_maximize(null_mut()) }
    }
    pub fn maximized() -> bool {
        // SAFETY: as above.
        unsafe { super::cui_app_is_maximized(null_mut()) }
    }
    /// Maximized, fullscreen or tiled to a side.
    pub fn square_corners() -> bool {
        // SAFETY: as above.
        unsafe { super::cui_app_has_square_corners(null_mut()) }
    }
    /// Closes the window: the frame loop ends after this frame.
    pub fn close() {
        // SAFETY: as above.
        unsafe { super::ffi::cui_app_quit(null_mut()) }
    }
}

/// Opens the window and calls `frame` for every frame until it closes. Returns CUI's exit code and the state.
/// Err(state) when an app is already running in this process (CUI has one current app).
pub fn run<S, F: FnMut(&Ui, &mut S)>(desc: &AppDesc, state: S, frame: F) -> Result<(i32, S), S> {
    if RUNNING.swap(true, Ordering::AcqRel) {
        return Err(state);
    }
    struct Runner<S, F> {
        state: S,
        frame: F,
        arena: RefCell<Vec<CString>>,
    }
    extern "C" fn trampoline<S, F: FnMut(&Ui, &mut S)>(ctx: *mut ffi::cui_ctx, user: *mut c_void) {
        if ctx.is_null() || user.is_null() {
            return;
        }
        // SAFETY: `user` is the Runner that `run` passed to cui_app_run and that outlives it; CUI calls this from
        // the one UI thread and never re-enters it, so this is the only reference while it runs.
        let r = unsafe { &mut *(user as *mut Runner<S, F>) };
        r.arena.get_mut().clear(); // the previous frame is drawn: its strings can go
        let ui = Ui { ctx, arena: &r.arena };
        (r.frame)(&ui, &mut r.state);
    }
    let cstr = |s: &str| CString::new(s.replace('\0', "")).unwrap_or_default();
    let title = cstr(desc.title);
    let app_id = desc.app_id.map(cstr);
    let d = ffi::cui_app_desc {
        title: title.as_ptr(),
        width: desc.width,
        height: desc.height,
        min_width: desc.min_width,
        min_height: desc.min_height,
        accent: desc.accent.raw(),
        app_id: app_id.as_ref().map_or(null(), |c| c.as_ptr()),
        ..Default::default()
    };
    let mut runner = Runner { state, frame, arena: RefCell::new(Vec::new()) };
    // SAFETY: `d` and the strings it points to live until cui_app_run returns (CUI keeps a copy of the struct and
    // reads its strings while the app runs); `runner` too, and only the trampoline touches it meanwhile.
    let code = unsafe { ffi::cui_app_run(&d, Some(trampoline::<S, F>), (&mut runner as *mut Runner<S, F>).cast()) };
    RUNNING.store(false, Ordering::Release);
    Ok((code, runner.state))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rgb_splits_channels() {
        let c = rgb(0x26a269);
        assert_eq!((c.r, c.g, c.b, c.a), (0x26, 0xa2, 0x69, 255));
    }

    #[test]
    fn tokens_match_cui_macro() {
        // CUI_TOKEN_COLOR(t) is { t, 0xC5, 0x1D, 0 }
        let c = color::SURFACE;
        assert_eq!((c.r as u32, c.g, c.b, c.a), (ffi::CUI_TOKEN_SURFACE, 0xC5, 0x1D, 0));
    }

    #[test]
    fn alpha_and_mix_call_into_cui() {
        let c = rgba(0xffffff, 0.5);
        assert_eq!((c.r, c.g, c.b), (255, 255, 255));
        assert!((126..=129).contains(&c.a), "alpha {}", c.a);
        let m = mix(rgb(0x000000), rgb(0xffffff), 0.0);
        assert_eq!((m.r, m.g, m.b), (0, 0, 0));
        // tokens are not colours: their alpha stays 0, so they stay tokens
        assert_eq!(alpha_of(color::ACCENT, 0.5).a, 0);
    }

    #[test]
    fn sizes() {
        assert_eq!(FILL.0.kind, ffi::CUI_SIZE_GROW);
        assert_eq!(px(12.0).0.value, 12.0);
        assert_eq!(px(f32::NAN).0.value, 0.0);
        assert_eq!(pct(f32::INFINITY).0.value, 0.0);
        assert_eq!(px(-3.0).0.value, 0.0);
        assert_eq!(Size::default(), FIT);
    }

    #[test]
    fn icons_are_terminated() {
        for i in [icon::DOWNLOAD, icon::SETTINGS, icon::TRASH_2, icon::X] {
            assert_eq!(i.0.last(), Some(&0));
            assert!(std::str::from_utf8(&i.0[..i.0.len() - 1]).is_ok());
        }
    }

    #[test]
    fn text_buf_cuts_at_char_boundary_and_terminates() {
        let mut b = TextBuf::new(5);
        b.set("abcdé€"); // 'é' is 2 bytes and fits (a b c d = 4, é would make 6): cut before it
        assert_eq!(b.text(), "abcd");
        b.set("a\0b");
        assert_eq!(b.text(), "ab");
        assert_eq!(*b.buf.last().unwrap(), 0);
        b.buf.fill(b'x'); // as if C wrote past where it should
        b.terminate();
        assert_eq!(b.text().len(), 5);
    }

    #[test]
    fn log_buffer_appends_and_rings() {
        let log = LogBuffer::new(4, 4096);
        let mut log = Box::new(log); // moving it is fine: CUI points into the heap storage, not into the struct
        assert!(log.is_empty());
        for i in 0..6 {
            log.append(LogLevel::Info, &format!("line {i}\n"), 0.0);
        }
        assert_eq!(log.len(), 4);
        assert_eq!(log.line(0).as_deref(), Some("line 2"));
        assert_eq!(log.line(3).as_deref(), Some("line 5"));
        assert_eq!(log.line(4), None);
        log.append(LogLevel::Error, "tab\there", 0.0);
        assert_eq!(log.line(3).as_deref(), Some("tab here"));
    }

    #[test]
    fn printf_format_check() {
        assert!(format_is_one_float("%.0f%%"));
        assert!(format_is_one_float("%5.1f GB"));
        assert!(!format_is_one_float("%s"));
        assert!(!format_is_one_float("%.0f %.0f"));
        assert!(!format_is_one_float("%n"));
        assert!(!format_is_one_float("no value"));
        assert!(!format_is_one_float("%"));
    }
}
