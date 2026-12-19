//! Storage: what fills the disk. Files (big, old, copies) and what each app keeps, every row with a picture that says
//! what it is: the app's own icon, a small picture of an image, or a coloured sign for the kind of file. A row opens to
//! show its parts. Nothing is removed here but to the Trash.

use crate::cui::{Align, B, Color, Dir, FILL, Font, Icon, Justify, L, Painter, Rect, SpinnerStyle, T, Texture, Token, Tone, Ui, Variant,
    alpha_of, color, icon, px, rgb};
use crate::model::{AppEntry, Apps, Dup, FileEntry, Folder, OldGroup};
use crate::pages::{card_title, glass, muted, panel, search_bar, secondary, size_text, title_block};
use crate::util::{ago, base_name, clip_middle, clip_words, date, dir_name, found, home_dir, human, safe_arg, tilde};
use crate::{Act, Cmd, Confirm, Data, ReadKind, View, argv, ask};
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{Receiver, Sender, channel};

/// The files' orders (copies stay biggest saving first; app data biggest first).
pub const FILE_SORTS: [&str; 4] = ["Biggest first", "Oldest first", "Newest first", "Name"];

const TEAL: Color = rgb(0x2fb58c);
const BLUE: Color = rgb(0x5b9df5);
const VIOLET: Color = rgb(0xa78bfa);
const AMBER: Color = rgb(0xe9a23b);
const ROSE: Color = rgb(0xef6f86);
const SLATE: Color = rgb(0x8b97a8);

#[derive(Default)]
pub struct StorageView {
    /// The rows opened, by key.
    open: HashSet<String>,
    /// The row the mouse was on in the last frame.
    hover: String,
    thumbs: Thumbs,
}

// ---- small pictures -----------------------------------------------------------------------------------------

const THUMB: (usize, usize) = (320, 200);

type Pixels = Option<Vec<u8>>;
type Worker = (Sender<String>, Receiver<(String, Pixels)>);

/// Small pictures of image files, read and shrunk off the UI thread, one at a time.
#[derive(Default)]
struct Thumbs {
    seen: HashMap<String, Option<Texture>>,
    work: Option<Worker>,
    waiting: usize,
}

impl Thumbs {
    /// The picture, or None while it is being made or when the file is no picture.
    fn get(&mut self, path: &str) -> Option<Texture> {
        if let Some(t) = self.seen.get(path) {
            return *t;
        }
        self.seen.insert(path.to_string(), None);
        if !is_picture(path) || !path.starts_with('/') {
            return None;
        }
        let (tx, _) = self.work.get_or_insert_with(|| {
            let (tx, jobs) = channel::<String>();
            let (done, rx) = channel();
            std::thread::spawn(move || {
                for p in jobs {
                    let px = shrink(&p);
                    if done.send((p, px)).is_err() {
                        return;
                    }
                }
            });
            (tx, rx)
        });
        if tx.send(path.to_string()).is_ok() {
            self.waiting += 1;
        }
        None
    }

    /// Once per frame: takes what is ready.
    fn poll(&mut self, ui: &Ui) {
        while let Some((path, px)) = self.work.as_ref().and_then(|(_, rx)| rx.try_recv().ok()) {
            self.waiting = self.waiting.saturating_sub(1);
            let t = px.and_then(|p| ui.image_create(THUMB.0, THUMB.1, &p));
            self.seen.insert(path, t);
        }
        if self.waiting > 0 {
            ui.request_wakeup(0.08);
        }
    }
}

fn ext(path: &str) -> String {
    base_name(path).rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default()
}

/// What `shrink` can read.
fn is_picture(path: &str) -> bool {
    matches!(ext(path).as_str(), "png" | "jpg" | "jpeg")
}

/// A PNG's or JPEG's width and height, from its header alone.
fn dims(b: &[u8]) -> Option<(usize, usize)> {
    let be = |i: usize, n: usize| b.get(i..i + n).map(|s| s.iter().fold(0usize, |a, x| a << 8 | *x as usize));
    if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some((be(16, 4)?, be(20, 4)?));
    }
    if !b.starts_with(&[0xff, 0xd8]) {
        return None;
    }
    let mut i = 2;
    while *b.get(i)? == 0xff {
        let m = *b.get(i + 1)?;
        if (0xc0..=0xcf).contains(&m) && !matches!(m, 0xc4 | 0xc8 | 0xcc) {
            return Some((be(i + 7, 2)?, be(i + 5, 2)?));
        }
        i += 2 + be(i + 2, 2)?.max(2);
    }
    None
}

/// The middle of the picture, `THUMB` in size, as RGBA. Big files and pictures with absurd sizes are left alone.
fn shrink(path: &str) -> Pixels {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > 40 << 20 {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    let (w, h) = dims(&bytes)?;
    if w == 0 || h == 0 || w.checked_mul(h)? > 50_000_000 {
        return None;
    }
    let (w, h, src) = crate::cui::decode_image(&bytes)?;
    let (tw, th) = THUMB;
    // Cover: the larger scale wins, the rest is cut off evenly; a tall page keeps its top.
    let scale = (w as f32 / tw as f32).min(h as f32 / th as f32);
    let x0 = (w as f32 - tw as f32 * scale) / 2.0;
    let y0 = if h > w { 0.0 } else { (h as f32 - th as f32 * scale) / 2.0 };
    let mut out = Vec::with_capacity(tw * th * 4);
    let steps = (scale.ceil() as usize).clamp(1, 4); // up to 4 x 4 samples for each pixel
    for y in 0..th {
        for x in 0..tw {
            let mut sum = [0u32; 4];
            for sy in 0..steps {
                for sx in 0..steps {
                    let at = |v: usize, s: usize, o: f32, max: usize| ((o + (v as f32 + (s as f32 + 0.5) / steps as f32) * scale) as usize).min(max - 1);
                    let i = (at(y, sy, y0, h) * w + at(x, sx, x0, w)) * 4;
                    for (k, t) in sum.iter_mut().enumerate() {
                        *t += src[i + k] as u32;
                    }
                }
            }
            out.extend(sum.map(|t| (t / (steps * steps) as u32) as u8));
        }
    }
    Some(out)
}

// ---- signs --------------------------------------------------------------------------------------------------

/// A sign on a tile of its own colour.
fn tile(ui: &Ui, i: Icon, c: Color, size: f32) {
    let l = L::new().w(px(size)).h(px(size)).bg(alpha_of(c, 0.18)).radius(size * 0.28).align(Align::Center).justify(Justify::Center);
    ui.column(l, |ui| ui.icon(i, size * 0.5, c));
}

/// The sign for a file, by its name; and whether a double click on it would only show it, so Open is offered. Never
/// for something that could run (a script, an AppImage, a .desktop file).
fn file_look(path: &str, folder: bool) -> (Icon, Color, bool) {
    if folder {
        return (icon::FOLDER, BLUE, false);
    }
    match ext(path).as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "tif" | "tiff" | "heic" | "avif" => (icon::IMAGE, TEAL, true),
        "svg" | "xcf" | "psd" | "raw" | "cr2" | "nef" | "dng" => (icon::IMAGE, TEAL, false),
        "mp4" | "mkv" | "mov" | "webm" | "avi" | "m4v" => (icon::VIDEO, VIOLET, true),
        "mp3" | "flac" | "wav" | "ogg" | "m4a" | "opus" => (icon::MUSIC, ROSE, true),
        "pdf" => (icon::FILE_TEXT, ROSE, true),
        "odt" | "doc" | "docx" | "rtf" | "txt" | "md" | "epub" => (icon::FILE_TEXT, BLUE, true),
        "csv" | "tsv" | "xls" | "xlsx" | "ods" => (icon::GRID_3X3, TEAL, true),
        "ppt" | "pptx" | "odp" => (icon::MONITOR, AMBER, true),
        "zip" | "gz" | "xz" | "zst" | "bz2" | "7z" | "rar" | "tar" | "tgz" => (icon::ARCHIVE, AMBER, false),
        "iso" | "img" | "qcow2" | "vdi" | "vmdk" | "raw.xz" => (icon::SERVER, SLATE, false),
        "rpm" | "deb" | "appimage" | "flatpak" | "apk" | "exe" | "msi" | "dmg" => (icon::PACKAGE, AMBER, false),
        "pt" | "pth" | "safetensors" | "gguf" | "onnx" | "ckpt" | "h5" | "bin" => (icon::SPARKLES, VIOLET, false),
        "parquet" | "db" | "sqlite" | "sqlite3" | "arrow" | "npy" | "npz" | "pkl" | "jsonl" => (icon::DATABASE, BLUE, false),
        "ipynb" | "py" | "js" | "ts" | "rs" | "go" | "c" | "cpp" | "java" | "sh" | "json" | "toml" | "yaml" | "yml" | "html" | "css" => (icon::CODE, BLUE, false),
        _ => (icon::FILE, SLATE, false),
    }
}

/// The file's small picture, or its sign.
fn file_sign(ui: &Ui, t: &mut Thumbs, f: &FileEntry) {
    if let Some(p) = if f.folder { None } else { t.get(&f.path) } {
        ui.image_round(p, px(48.0), px(34.0), 6.0);
    } else {
        let (i, c, _) = file_look(&f.path, f.folder);
        ui.column(L::new().w(px(48.0)).align(Align::Center), |ui| tile(ui, i, c, 34.0));
    }
}

/// The installed app a row of app data belongs to, for its icon.
fn app_of<'a>(apps: Option<&'a Apps>, name: &str, id: &str) -> Option<&'a crate::model::AppRow> {
    let n = name.split_once(", the version before").map_or(name, |(n, _)| n.rsplit_once(' ').map_or(n, |(a, _)| a)).to_lowercase();
    // The same maker's app where a tool has no menu entry of its own.
    let n = if n == "claude code" { "claude".to_string() } else { n };
    let list = &apps?.apps;
    let is = |a: &&crate::model::AppRow| a.name.to_lowercase().strip_prefix(n.as_str()).is_some_and(|r| r.is_empty() || r == " desktop");
    list.iter().find(is).or_else(|| list.iter().find(|a| a.package.eq_ignore_ascii_case(id)))
}

/// The sign for app data no installed app has an icon for.
fn app_look(name: &str) -> (Icon, Color) {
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
    } else if n == "pip" || has(&["python", "npm", "yarn", "bun", "deno", "rust", "go build", "gradle", "maven", "java", "dart", "flutter", "android", "electron", "jetbrains", ".net"]) {
        (icon::CODE, AMBER)
    } else {
        (icon::PACKAGE, SLATE)
    }
}

/// A folder's part in an app: its name, sign and colour.
fn part_look(kind: &str) -> (&'static str, Icon, Color) {
    match kind {
        "cache" => ("Cache", icon::REFRESH_CW, TEAL),
        "settings" | "config" => ("Settings and saved data", icon::SETTINGS, BLUE),
        _ => ("The app's own data", icon::DATABASE, VIOLET),
    }
}

// ---- bars ---------------------------------------------------------------------------------------------------

const PARTS: usize = 4;

/// A bar split into parts, each as long as its share of `total`; what is left stays empty.
fn split_bar(ui: &Ui, id: &str, parts: &[(f64, Color)], total: f64, height: f32) {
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
fn legend(ui: &Ui, items: &[(&str, f64, Color)]) {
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
fn fold(ui: &Ui, st: &mut StorageView, key: &str, title: &str, sub: &str, sign: impl FnOnce(&Ui), end: impl FnOnce(&Ui)) -> bool {
    let mut open = st.open.contains(key);
    let glow = ui.animate(&format!("{key}-glow"), if st.hover == key { 1.0 } else { 0.0 });
    let wash = alpha_of(ui.token_color(Token::TextMuted), 0.10 * glow);
    let mut flip = false;
    ui.boxed(Dir::Stack, L::new().w(FILL), |ui| {
        let (over, _, clicked) = ui.canvas_click(&format!("{key}-hit"), FILL, FILL, wash, |p, r, c| p.rect(r, 12.0, *c));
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
            let (arrow, tip) = if open { (icon::CHEVRON_UP, "Show less") } else { (icon::CHEVRON_DOWN, "Show what is in it") };
            flip |= ui.icon_button(arrow, B::new().tooltip(tip).sm());
        });
    });
    if flip {
        open = !open;
        if open {
            st.open.insert(key.to_string());
        } else {
            st.open.remove(key);
        }
    }
    open
}

/// The inside of an open row, a little to the right of its head.
fn inside(ui: &Ui, f: impl FnOnce(&Ui)) {
    ui.column(L::new().w(FILL).pad_left(12.0).pad_right(8.0).pad_top(2.0).pad_bottom(12.0).gap(4.0), f);
}

fn tool(ui: &Ui, i: Icon, tip: &str, loading: bool) -> bool {
    ui.icon_button(i, B::new().tooltip(tip).sm().loading(loading))
}

/// Show, show in its folder, and to the Trash.
fn file_tools(ui: &Ui, d: &Data, q: &mut Vec<Cmd>, f: &FileEntry, folder_too: bool) {
    if file_look(&f.path, f.folder).2 && tool(ui, icon::EYE, "Open it to look", false) {
        q.push(Cmd::OpenFile(f.path.clone()));
    }
    if folder_too && tool(ui, icon::FOLDER_OPEN, "Show in its folder", false) {
        q.push(Cmd::OpenFolder(f.path.clone()));
    }
    let busy = d.act_running(Act::Trash, Some(&f.path));
    if tool(ui, icon::TRASH_2, "Move to the Trash", busy) && !busy {
        if f.path.starts_with('/') && safe_arg(&f.path) {
            q.push(Cmd::Act { kind: Act::Trash, arg: f.path.clone(), label: String::new(), args: argv(&["trash", &f.path, "-y"]), input: None, flag: false });
        } else {
            q.push(Cmd::Toast("Not a full path; move it from Files.".into(), Tone::Neutral));
        }
    }
}

fn file_row(ui: &Ui, d: &Data, v: &mut View, f: &FileEntry, root: &str, copy: Option<bool>) {
    // A path has no spaces to wrap at: its middle gives way, so the size and buttons stay on the page.
    let place = clip_middle(&tilde(dir_name(&f.path), root), 48);
    let when = format!("{} ({})", ago(f.modified), date(f.modified));
    // Copies share a name: where each one lies is what tells them apart.
    let (title, mut sub) = if copy.is_some() { (place, when) } else { (clip_words(base_name(&f.path), 44), format!("{place}  ·  {when}")) };
    if let Some(p) = &f.project {
        sub = format!("{sub}  ·  in the project ~/{p}");
    }
    ui.row(L::new().w(FILL).pad_y(6.0).gap(10.0).align(Align::Center), |ui| {
        file_sign(ui, &mut v.storage.thumbs, f);
        ui.column(L::new().w(FILL).gap(3.0), |ui| {
            ui.row(L::new().w(FILL).gap(8.0).align(Align::Center), |ui| {
                ui.text(&title, T::new().font(Font::MEDIUM).nowrap(true));
                if copy == Some(true) {
                    ui.badge("Oldest", None, crate::cui::ControlSize::Sm, Tone::Neutral);
                }
            });
            secondary(ui, &sub);
        });
        if f.bytes > 0.0 {
            size_text(ui, &human(f.bytes));
        }
        ui.row(L::new().gap(2.0).align(Align::Center), |ui| file_tools(ui, d, &mut v.q, f, true));
    });
}

// ---- files --------------------------------------------------------------------------------------------------

fn sort_files(list: &mut [&FileEntry], by: usize) {
    match by {
        1 => list.sort_by(|a, b| a.modified.total_cmp(&b.modified)),
        2 => list.sort_by(|a, b| b.modified.total_cmp(&a.modified)),
        3 => list.sort_by_key(|f| base_name(&f.path).to_lowercase()),
        _ => list.sort_by(|a, b| b.bytes.total_cmp(&a.bytes)),
    }
}

fn big_files(ui: &Ui, d: &Data, v: &mut View, big: &[FileEntry], root: &str, q: &str) -> bool {
    let mut list: Vec<&FileEntry> = big.iter().filter(|b| !v.trashed.contains(&b.path) && found(q, &[&b.path])).collect();
    if list.is_empty() {
        return false;
    }
    sort_files(&mut list, v.files_sort);
    let sum: f64 = list.iter().map(|b| b.bytes).sum();
    let sub = format!("{} over 100 MB each", crate::ask::plural(list.len(), "file", "files"));
    if fold(ui, &mut v.storage, "big", "Big files", &sub, |ui| tile(ui, icon::DATABASE, AMBER, 38.0), |ui| size_text(ui, &human(sum))) {
        inside(ui, |ui| {
            for (i, b) in list.iter().enumerate() {
                ui.id_scope(i, |ui| file_row(ui, d, v, b, root, None));
            }
        });
    }
    true
}

/// Old downloads: each one is looked at by itself. Old screenshots: hundreds of small ones, shown as pictures, with one
/// button for all of them too, which asks first.
fn old_group(ui: &Ui, d: &Data, v: &mut View, g: &OldGroup, root: &str, q: &str) -> bool {
    let key = format!("old:{}", g.id);
    let gone: Vec<&FileEntry> = g.items.iter().filter(|f| v.trashed.contains(&f.path)).collect();
    let (count, bytes) = (g.count - gone.len() as f64, g.bytes - gone.iter().map(|f| f.bytes).sum::<f64>());
    let mut list: Vec<&FileEntry> = g.items.iter().filter(|f| !v.trashed.contains(&f.path) && found(q, &[&f.path])).collect();
    if v.trashed.contains(&key) || count < 1.0 || list.is_empty() {
        return false;
    }
    sort_files(&mut list, v.files_sort);
    let shots = g.id == "screenshots";
    let (title, i, c) = if shots { ("Old screenshots", icon::IMAGE, TEAL) } else { ("Old downloads", icon::DOWNLOAD, BLUE) };
    let sub = format!("{count:.0} from more than {:.0} days ago", g.days);
    if !fold(ui, &mut v.storage, &key, title, &sub, |ui| tile(ui, i, c, 38.0), |ui| size_text(ui, &human(bytes))) {
        return true;
    }
    inside(ui, |ui| {
        ui.row(L::new().w(FILL).pad_bottom(6.0).gap(12.0).align(Align::Center), |ui| {
            ui.column(L::new().w(FILL), |ui| {
                let more = if g.count > g.items.len() as f64 { format!(" The {} oldest are shown.", g.items.len()) } else { String::new() };
                muted(ui, &format!("By the day each one came or last changed. Penjing can't tell whether you still need it, so look first.{more}"), 12.0);
            });
            if shots {
                let busy = d.act_running(Act::Trash, Some(&key));
                if ui.button(&format!("Move all {count:.0} to the Trash"), B::new().sm().icon(icon::TRASH_2).loading(busy)) && !busy {
                    v.ask(Confirm::TrashOld { group: g.id.clone(), until: g.until }, ask::trash_old("screenshots", count, bytes, g.days));
                }
            }
        });
        if shots {
            ui.row(L::new().w(FILL).gap(12.0).wrap(true).align(Align::Start), |ui| {
                for (i, f) in list.iter().enumerate() {
                    ui.id_scope(i, |ui| shot_tile(ui, d, v, f));
                }
            });
        } else {
            for (i, f) in list.iter().enumerate() {
                ui.id_scope(i, |ui| file_row(ui, d, v, f, root, None));
            }
        }
    });
    true
}

/// One screenshot: its picture (a click opens it), its day and the Trash.
fn shot_tile(ui: &Ui, d: &Data, v: &mut View, f: &FileEntry) {
    const W: f32 = 166.0;
    ui.column(L::new().w(px(W)).gap(4.0).pad_bottom(4.0), |ui| {
        let hit = ui.boxed(Dir::Stack, L::new().w(px(W)).h(px(100.0)), |ui| {
            match v.storage.thumbs.get(&f.path) {
                Some(t) => ui.image_round(t, px(W), px(100.0), 10.0),
                None => {
                    let l = L::new().w(px(W)).h(px(100.0)).radius(10.0).bg(alpha_of(TEAL, 0.12)).align(Align::Center).justify(Justify::Center);
                    ui.column(l, |ui| ui.icon(icon::IMAGE, 22.0, TEAL));
                }
            }
            let edge = alpha_of(ui.token_color(Token::TextMuted), 0.0);
            ui.canvas_click("shot", px(W), px(100.0), edge, |p, r, c| p.rect(r, 10.0, *c)).2
        });
        if hit {
            v.q.push(Cmd::OpenFile(f.path.clone()));
        }
        ui.tooltip("Open it to look");
        ui.row(L::new().w(FILL).pad_left(2.0).align(Align::Center), |ui| {
            ui.column(L::new().w(FILL).gap(1.0), |ui| {
                ui.text(&date(f.modified), T::new().size(12.5).font(Font::MEDIUM));
                muted(ui, &human(f.bytes), 11.5);
            });
            let busy = d.act_running(Act::Trash, Some(&f.path));
            if tool(ui, icon::TRASH_2, "Move to the Trash", busy) && !busy && f.path.starts_with('/') && safe_arg(&f.path) {
                v.act(Act::Trash, &f.path, "", argv(&["trash", &f.path, "-y"]));
            }
        });
    });
}

fn copies(ui: &Ui, d: &Data, v: &mut View, dups: &[Dup], root: &str, q: &str) -> bool {
    let groups: Vec<(&Dup, Vec<&FileEntry>)> = dups
        .iter()
        .map(|g| (g, g.paths.iter().filter(|p| !v.trashed.contains(&p.path)).collect::<Vec<_>>()))
        .filter(|(g, left)| left.len() > 1 && g.paths.iter().any(|p| found(q, &[&p.path])))
        .collect();
    if groups.is_empty() {
        return false;
    }
    let could: f64 = groups.iter().map(|(g, left)| g.bytes * (left.len() - 1) as f64).sum();
    let sub = format!("{} you have more than once", crate::ask::plural(groups.len(), "file", "files"));
    if !fold(ui, &mut v.storage, "copies", "Copies of the same file", &sub, |ui| tile(ui, icon::COPY, VIOLET, 38.0), |ui| size_text(ui, &format!("{} could go", human(could)))) {
        return true;
    }
    inside(ui, |ui| {
        for (g, left) in &groups {
            let first = left[0];
            let key = format!("copy:{}", first.path);
            let sub = format!("{} copies, {} each", left.len(), human(g.bytes));
            let (i, c, _) = file_look(&first.path, false);
            let title = clip_middle(base_name(&first.path), 48);
            let thumb = v.storage.thumbs.get(&first.path);
            let open = fold(ui, &mut v.storage, &key, &title, &sub, |ui| match thumb {
                Some(t) => ui.image_round(t, px(48.0), px(34.0), 6.0),
                None => tile(ui, i, c, 34.0),
            }, |ui| size_text(ui, &format!("{} could go", human(g.bytes * (left.len() - 1) as f64))));
            if open {
                inside(ui, |ui| {
                    muted(ui, "The same file, byte for byte. Keep one; the others can go to the Trash.", 12.0);
                    for (i, p) in left.iter().enumerate() {
                        ui.id_scope(i, |ui| file_row(ui, d, v, p, root, Some(i == 0)));
                    }
                });
            }
        }
    });
    true
}

fn files_card(ui: &Ui, d: &Data, v: &mut View) {
    let edge = v.edge;
    panel(ui, edge, |ui| {
        ui.column(L::new().w(FILL).pad_x(20.0).pad_top(18.0).pad_bottom(10.0), |ui| {
            card_title(ui, "Your files", "What takes space in your home folder. Files go only to the Trash, from where you can restore them.");
        });
        let Some(files) = &d.files.data else {
            waiting(ui, d.files.busy(), &d.files.err, "The search failed", "Press Look to find big files, copies of the same file, and old downloads and screenshots.");
            return;
        };
        let home = home_dir();
        let root = files.root.as_deref().unwrap_or(&home);
        let q = v.files_search.text();
        ui.column(L::new().w(FILL).pad_x(8.0).pad_bottom(4.0).gap(2.0), |ui| {
            let mut any = big_files(ui, d, v, &files.big, root, &q);
            for g in &files.old {
                any |= old_group(ui, d, v, g, root, &q);
            }
            any |= copies(ui, d, v, &files.dups, root, &q);
            if !any {
                let t = if q.trim().is_empty() { "No file over 100 MB, no copies, and nothing old in Downloads or Screenshots." } else { "No file of yours matches." };
                ui.column(L::new().pad_x(12.0).pad_y(8.0), |ui| ui.text(t, T::new().color(color::TEXT_SECONDARY)));
            }
        });
        ui.column(L::new().w(FILL).pad_x(20.0).pad_y(12.0), |ui| {
            muted(ui, &format!("Looked at {:.0} files in {:.1} s.", files.files, files.seconds), 12.0);
        });
    });
}

fn waiting(ui: &Ui, busy: bool, err: &str, failed: &str, hint: &str) {
    ui.column(L::new().w(FILL).pad_x(20.0).pad_bottom(18.0), |ui| {
        if busy {
            ui.skeleton_group(|ui| {
                ui.skeleton(crate::cui::pct(70.0), 12.0);
                ui.skeleton(crate::cui::pct(45.0), 12.0);
            });
        } else if !err.is_empty() {
            ui.alert(failed, err, Tone::Danger);
        } else {
            ui.text(hint, T::new().color(color::TEXT_MUTED));
        }
    });
}

// ---- apps ---------------------------------------------------------------------------------------------------

fn part_row(ui: &Ui, d: &Data, v: &mut View, app: &str, f: &Folder) {
    let (name, i, c) = part_look(&f.kind);
    let cleared = v.cleared.contains(&f.id);
    let hint = if cleared { "Moved to the Trash: empty the Trash under Cleanup to free the space." } else { &f.hint };
    ui.row(L::new().w(FILL).pad_y(7.0).gap(12.0).align(Align::Center), |ui| {
        tile(ui, i, c, 30.0);
        ui.column(L::new().w(FILL).gap(3.0), |ui| {
            ui.row(L::new().w(FILL).gap(8.0).align(Align::Center), |ui| {
                ui.text(name, T::new().font(Font::MEDIUM).nowrap(true));
                muted(ui, &clip_middle(&format!("~/{}", f.id), 44), 12.0);
            });
            secondary(ui, hint);
        });
        size_text(ui, &human(f.bytes));
        ui.row(L::new().gap(6.0).align(Align::Center), |ui| {
            if tool(ui, icon::FOLDER_OPEN, "Show in Files", false) {
                v.q.push(Cmd::OpenFolder(f.path.clone()));
            }
            if f.clear && !cleared {
                let busy = d.act_running(Act::Clear, Some(&f.id));
                if ui.button("Clear", B::new().sm().loading(busy).disabled(d.appdata.busy())) && !busy && safe_arg(&f.id) {
                    v.ask(Confirm::Clear { id: f.id.clone(), app: app.to_string() }, ask::clear(app, &f.id, f.bytes));
                }
            }
        });
    });
}

fn app_row(ui: &Ui, d: &Data, v: &mut View, a: &AppEntry, biggest: f64) {
    let app = app_of(d.apps.data.as_ref(), &a.name, &a.id);
    let (i, c) = app_look(&a.name);
    let sub = if a.clearable > 0.0 { format!("{} can be cleared", human(a.clearable)) } else { String::new() };
    let about = clip_words(&a.about, 40);
    let line = match (about.is_empty(), sub.is_empty()) {
        (true, _) => sub,
        (false, true) => about,
        (false, false) => format!("{sub}  ·  {about}"),
    };
    let key = format!("app:{}", a.id);
    let icons = &mut v.apps;
    let open = fold(ui, &mut v.storage, &key, &clip_words(&a.name, 44), &line,
        |ui| match a.icon.as_deref().or_else(|| app.and_then(|r| r.icon.as_deref())) {
            Some(p) => crate::apps::icon_or(ui, icons, Some(p), 38.0, i),
            None => tile(ui, i, c, 38.0),
        },
        |ui| {
            ui.column(L::new().w(px(96.0)).gap(6.0).align(Align::End), |ui| {
                size_text(ui, &human(a.bytes));
                split_bar(ui, "meter", &[(a.clearable, TEAL), (a.bytes - a.clearable, BLUE)], biggest, 5.0);
            });
        });
    if !open {
        return;
    }
    inside(ui, |ui| {
        let sum = |k: &str| a.folders.iter().filter(|f| part_look(&f.kind).0 == k).map(|f| f.bytes).sum::<f64>();
        let kinds: Vec<(&str, f64, Color)> = ["cache", "settings", "data"]
            .iter()
            .map(|k| part_look(k))
            .map(|(n, _, c)| (n, sum(n), c))
            .filter(|(_, b, _)| *b > 0.0)
            .collect();
        if kinds.len() > 1 {
            ui.column(L::new().w(FILL).pad_y(6.0).gap(10.0), |ui| {
                split_bar(ui, "kinds", &kinds.iter().map(|(_, b, c)| (*b, *c)).collect::<Vec<_>>(), a.bytes, 8.0);
                legend(ui, &kinds);
            });
        }
        for (k, f) in a.folders.iter().enumerate() {
            ui.id_scope(k, |ui| part_row(ui, d, v, &a.name, f));
        }
        if let Some(r) = app {
            ui.row(L::new().pad_top(4.0), |ui| {
                if ui.button(&format!("See {} in Apps", clip_words(&r.name, 30)), B::new().sm().icon(icon::PACKAGE)) {
                    v.apps.search.set(&r.name);
                    v.page = crate::Page::Apps;
                }
            });
        }
    });
}

fn apps_card(ui: &Ui, d: &Data, v: &mut View) {
    let edge = v.edge;
    panel(ui, edge, |ui| {
        ui.column(L::new().w(FILL).pad_x(20.0).pad_top(18.0).pad_bottom(10.0), |ui| {
            card_title(ui, "What your apps keep", "Apps over 100 MB, biggest first. Only a cache can be cleared: the app makes it again. Settings and data go when you remove the app.");
        });
        let Some(ad) = &d.appdata.data else {
            waiting(ui, d.appdata.busy(), &d.appdata.err, "Could not size the hidden folders", "Press Look to see what each app keeps. It takes a little while.");
            return;
        };
        let q = v.files_search.text();
        let mut list: Vec<&AppEntry> = ad.apps.iter().filter(|a| found(&q, &[&a.name, &a.id, &a.about]) || a.folders.iter().any(|f| found(&q, &[&f.id]))).collect();
        if v.files_sort == 3 {
            list.sort_by_key(|a| a.name.to_lowercase());
        }
        let biggest = ad.apps.iter().map(|a| a.bytes).fold(0.0, f64::max);
        ui.column(L::new().w(FILL).pad_x(8.0).pad_bottom(4.0).gap(2.0), |ui| {
            for a in &list {
                app_row(ui, d, v, a, biggest);
            }
            if list.is_empty() {
                let t = if ad.apps.is_empty() { "No app keeps more than 100 MB here." } else { "No app matches." };
                ui.column(L::new().pad_x(12.0).pad_y(8.0), |ui| ui.text(t, T::new().color(color::TEXT_SECONDARY)));
            }
        });
        ui.column(L::new().w(FILL).pad_x(20.0).pad_y(12.0), |ui| muted(ui, &format!("Sized {:.0} hidden folders in {:.1} s.", ad.folders, ad.seconds), 12.0));
    });
}

// ---- the page -----------------------------------------------------------------------------------------------

/// Where the space goes, as one bar. Before Look only used and free are known.
fn overview(ui: &Ui, d: &Data) {
    let used = (d.home_total - d.home_free).max(0.0);
    let free = alpha_of(ui.token_color(Token::TextMuted), 0.45);
    let mut parts: Vec<(&str, f64, Color)> = match &d.appdata.data {
        Some(a) if a.total > 0.0 && a.total <= used => {
            let caches: f64 = a.apps.iter().map(|x| x.clearable).sum();
            vec![("App caches", caches, TEAL), ("App data", a.total - caches, BLUE), ("Files and system", used - a.total, VIOLET)]
        }
        _ => vec![("Used", used, BLUE)],
    };
    split_bar(ui, "overview", &parts.iter().map(|(_, b, c)| (*b, *c)).collect::<Vec<_>>(), d.home_total, 12.0);
    parts.push(("Free", d.home_free, free));
    legend(ui, &parts);
}

pub fn page(ui: &Ui, d: &Data, v: &mut View) {
    v.storage.thumbs.poll(ui);
    if v.apps.pending_icons() {
        ui.request_wakeup(0.05);
    }
    v.apps.begin_frame();
    let edge = v.edge;
    let looking = d.files.busy() || d.appdata.busy();
    ui.row(L::new().w(FILL).gap(10.0).align(Align::Center), |ui| {
        let sub = if d.home_total > 0.0 { format!("{} free of {} in your home folder.", human(d.home_free), human(d.home_total)) } else { String::new() };
        title_block(ui, "Storage", &sub);
        let label = if looking {
            "Looking"
        } else if d.files.data.is_some() || d.appdata.data.is_some() {
            "Look again"
        } else {
            "Look"
        };
        if ui.button(label, B::new().variant(Variant::Primary).icon(icon::SEARCH).loading(looking)) {
            v.read(ReadKind::Look);
        }
    });
    if d.home_total > 0.0 {
        glass(ui, edge, L::new().w(FILL).pad(20.0).gap(14.0), |ui| overview(ui, d));
    }
    if looking {
        glass(ui, edge, L::new().w(FILL).pad(20.0).gap(10.0), |ui| {
            ui.row(L::new().gap(10.0).align(Align::Center), |ui| {
                ui.spinner(16.0, SpinnerStyle::Radar, Some(color::ACCENT));
                let t = if d.appdata_progress.is_empty() {
                    "Looking through your home folder ...".to_string()
                } else {
                    format!("Sizing ... {}", d.appdata_progress)
                };
                ui.text(&t, T::new().tabular(true));
            });
            ui.progress(0.0, 0.0, Tone::Neutral, true, true);
        });
    }
    if d.files.data.is_some() || d.appdata.data.is_some() {
        search_bar(ui, v.find, "files", &mut v.files_search, "Search files and apps", &FILE_SORTS, &mut v.files_sort);
    }
    files_card(ui, d, v);
    apps_card(ui, d, v);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_sized_from_its_header_and_a_bomb_is_left_alone() {
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        png.extend([0, 0, 0x0b, 0x40, 0, 0, 0x07, 0x08, 8, 6]);
        assert_eq!(dims(&png), Some((2880, 1800)));
        // A JPEG: an APP0 part to skip, then the frame with height before width.
        let jpg = [0xff, 0xd8, 0xff, 0xe0, 0, 4, 1, 2, 0xff, 0xc0, 0, 11, 8, 0, 100, 0, 200, 3];
        assert_eq!(dims(&jpg), Some((200, 100)));
        assert_eq!(dims(b"GIF89a"), None);
        assert_eq!(dims(&[0xff, 0xd8, 0xff]), None);
        // 60000 x 60000, as a header promises it: never decoded.
        let p = std::env::temp_dir().join(format!("penjing-bomb-{}.png", std::process::id()));
        png[16..24].copy_from_slice(&[0, 0, 0xea, 0x60, 0, 0, 0xea, 0x60]);
        std::fs::write(&p, &png).unwrap();
        assert!(shrink(p.to_str().unwrap()).is_none());
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn open_is_offered_for_what_can_only_be_shown() {
        for f in ["a.png", "b.PDF", "c.mp4", "d.csv"] {
            assert!(file_look(f, false).2, "{f}");
        }
        for f in ["a.AppImage", "b.desktop", "c.sh", "d.html", "e.svg", "f", "g.exe", "h.py"] {
            assert!(!file_look(f, false).2, "{f}");
        }
        assert!(!file_look("x.png", true).2, "a folder named like a picture");
    }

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
