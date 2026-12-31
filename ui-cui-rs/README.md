# penjing-cui: Penjing's window in CUI, from Rust

Penjing's window: a sidebar of sections and a glass look, a Rust crate that drives [CUI](https://github.com/yappologistic/CUI),
the immediate-mode C library. CUI is vendored and compiled by `build.rs`; Rust calls it through bindgen bindings
and a small safe wrapper. It is only a face: every action is `penjing <command>`
(`PENJING_BIN` overrides the binary), run on a worker thread, and every answer is the engine's JSON, read with serde.

| Section | What it shows | Engine |
|---|---|---|
| Updates | one card per source with updates, Update per row; Update all and Check again; the sources that are up to date; Not updated by anything (Find sources, Add, Updated by hand); You update these yourself, with Watch it; the + button adds an app | `check --json`, `coverage --json`, `scan --json`, `update ...`, `coverage --known NAME`, `coverage --forget NAME` |
| Apps | the apps with a launcher, each with its own icon (PNG or JPEG: CUI's stb_image cannot draw SVG, so the engine converts one into a PNG), name, source and size; a search field; Go back, for an app whose last update kept the version before it, asks first; Uninstall opens a dialog built from the dry run: the app and what goes with it, the files it leaves behind with boxes (ticked ones are certain), and plain lines about the password dialog and the Trash; then it runs as a job with the live log. A plan the engine refuses is shown as a warning, with no Remove button | `apps --json`, `go-back ID -y`, `uninstall ID --dry-run --json`, `uninstall ID -y --leftovers ...` or `--keep-leftovers` |
| Apps: suggestions | above the list, each app an agent suggested: the link, where updates would come from and who publishes it (as the engine read them), a line that Penjing has not checked who made it, See the publisher, Dismiss, and Install, which asks first and runs as a job with the live log. Looked at again every 20 seconds while Apps is open | `suggestions --json`, `suggestions accept ID -y`, `suggestions dismiss ID` |
| Apps: Get apps | the second tab: apps their own makers publish for Linux, by kind, with a search field; who makes each, and Install, which asks first and runs as a job, or why it cannot be installed here | `get --json`, `get ID -y` |
| Cleanup | checklist; the button names the selection ("Clean 4 items, 1.1 GB", "Nothing selected"); Select all and Select none act on the rows shown, and Select all never ticks a `permanent` row; `default:false` and `permanent` start unticked; the Trash asks first; `info` rows have no checkbox and are not counted | `clean --dry-run --json`, `clean -y ID...` |
| Storage | free space; one Look for big and duplicate files and big app data; old downloads and screenshots (Move all to the Trash for screenshots, asks first); Trash, Show in folder; Clear for caches, asks first | `files --json`, `appdata --json`, `trash PATH -y`, `trash --old screenshots -y`, `appdata clear ID -y` |
| Projects | the git repositories in the home folder and the environments each uses, both ways, with a search field; reads only | `projects --json` |
| Memory | memory in use; apps with a bar and Stop, asks first | `care --json` (memory), `stop ID -y` |
| Startup | a switch per app or job | `care --json` (startup), `set ID on/off` |
| Battery | power mode, charge limit with Apply; another tool that sets the limit too as a warning, and the system's own setting (when on) instead of the slider; hidden without a battery | `care --json` (power, battery), `set ...` |
| Health | read-only checks with a mark each: failed services, disk wear, battery health, the battery on the charger, start-up, filesystem errors | `checks --json` (health) |
| Backup | Save snapshot, when and where it was last saved; What else is backed up (backup tools, repositories with no remote or unpushed commits, big ignored data), where "ok" is a plain tick, never a green one; the restore commands to copy | `setup save`, `checks --json` (backup-check) |
| Add an app | a link or a downloaded .rpm, .deb, .AppImage or .tar.gz, the drafted manifest to read and edit, Save; for a vendor with an official signed repository (repos/vendors.toml), the vendor, repository, signing key and fingerprint, and Add repository and install; for an app on Flathub, its maker, the verified mark, what it may use, and Install (`src/flathub.rs`) | `add LINK --json`, then `save-app` (manifest on stdin) and `update -p github-release -y --no-summary ID`, or `save-app --install-file FILE` as a job; a `repo` draft: `repo add ID -y` as a job, whose success toast says it now updates with System packages; a `flathub` answer: `add PAGE --write -y` as a job |

The first time the window opens (`welcomed=1` in `window.ini` says it did), a welcome shows in three steps (`src/welcome.rs`): what Penjing promises; the choices (the style and the colour, the same as in Preferences, and the reminder switch, the same as Preferences, from `remind status`; the root helper from `helper --json`, with its install command and a Copy button that only copies); and the no-warranty sentence. Start, Esc and the corner x all count as seen. It fits 760x560 without scrolling. About has **Show the welcome again** and **How to use Penjing** (opens `docs/GUIDE.md` on GitHub like More info opens a link).

The gear (Ctrl+,) opens Preferences: style (light, dark, system; kept in `~/.config/penjing/window.ini`), colour (CUI's eight accents as swatches, `accent=` in the same file; green is Penjing's own green, the others are CUI's; the surfaces and the backdrop are tinted to the accent's hue; `PENJING_CUI_ACCENT=violet` tries one without saving), bold text (a switch, `bold=1`; the body uses Inter Medium, the labels a SemiBold or Bold Inter from the system's fonts if there is one; applies at once), text size (Normal 100%, Larger 115%, Largest 130%, `text_size=larger`; it is the window's scale factor on top of the system's, set before the window opens through vendored patch 0003, so a change shows after a restart, and **Restart now** starts a new window the same way: same program, arguments and environment, with `PENJING_CUI_AFTER` set so that it waits for this one to end; `PENJING_CUI_BOLD=1|0` and `PENJING_CUI_TEXT=normal|larger|largest` try one without saving), the reminder switch (`remind on`/`off`), the password switch (`set password ...`), sources on and off (`enable`/`disable`) and About (with the newest Penjing the daily reminder saw). The Log
button (Ctrl+L) shows what the engine prints, live; a running job opens it and shows in the sidebar. Ctrl+R checks
again. Ctrl+F focuses the page's search field (CUI focuses a field only when it is made, so each Ctrl+F gives the
search fields a new id; `pages::Find`), Ctrl+1..9 and Ctrl+0 open a section by its place in the sidebar, Alt+Up and
Alt+Down the one before and after; none of them while a dialog is open or a text field has the keyboard. Esc closes
every dialog (CUI's own) and Tab moves through the controls in the order they are drawn. The window can be 640 px
wide (`MIN_WIDTH`); below 800 px (`NARROW_BELOW`) the sidebar shows only icons, with each section's name, status and
key as a tooltip, and the page's side margins shrink.
Preferences > General > Top bar: "When the window closes", Quit (the default) or Keep in the top bar (`on_close=tray`
in window.ini), which starts `penjing-tray` (`src/tray.rs`; a program of its own in the engine's crate, so closing
the window still ends the window), and "Start in the top bar at login", which writes or removes
`~/.config/autostart/app.penjing.Tray.desktop`. At start the window asks `penjing-tray --probe` on a thread; without
a StatusNotifierWatcher on the session bus the choice is greyed out with the reason. `penjing-cui --page=updates`
(what the icon's "N updates waiting" runs) opens that section, in the window already open too. Show in folder runs `xdg-open` on the folder (no shell; the path is one argument). On start the window
follows the desktop's light or dark: the freedesktop portal's `color-scheme`, else GNOME's gsettings.
`penjing-cui LINK-or-FILE` opens Add an app with it. Closing the window while a job runs
(an update, a cleanup) does not cut the engine off: the window goes, the process waits for the job to finish and
prints its output on stderr. A job counts as finished when the engine exits, even if a helper it started keeps
the pipes open (2 s grace for the last lines).

Every change asks first, in one shape (`src/ask.rs`): a title with the count, then what happens, what it may ask (the
system's password dialog) and whether it can be undone. Reminders and the newest Penjing come from `penjing remind status --json`, which reads
local state only: the window never asks the network.

Every id, path and value a button passes comes from the row it is drawn on, and confirmations keep the ids they
were opened with, so a list that reloads underneath cannot change what a button does. An argument from the engine's
JSON that starts with `-` (the engine would read it as an option) is refused, not passed.

## Persian

CUI's Arabic-script shaping and bidi (`CUI_TEXT_SHAPING`) is on (Cargo feature `text-shaping`, default); it builds
with no warnings under `-Wall -Wextra` and adds about 53 KB. The embedded fonts have no Persian letters, so at start
the window looks in the system's fonts for Vazirmatn, otherwise Noto Sans Arabic, and adds it as a fallback to the
body, medium and display fonts (`look::find_persian_font`). No font is bundled. `screenshots/startup-*.png` and
`storage-*.png` show Persian names from the fake engine. A one-line text field edits Persian and mixed text in reading order, with joined
letters, and starts at the right (since CUI 1.6). What CUI does not do yet: the same in text areas (a drafted manifest),
and right-aligning an RTL line inside a left-to-right layout.

## Build

```sh
cd ui-cui-rs
cargo build --release      # target/release/penjing-cui
cargo test                 # the wrapper, the models, the helpers
cargo clippy --all-targets
```

Needs a Rust toolchain, a C compiler and the X11 headers (`libX11-devel` / `libx11-dev`). No CMake, no clang: the
bindings are committed.

### CUI, vendored

`third_party/cui/` is a pinned copy of CUI 1.6 (`v1.6.0`, 29d34e4) with the small patches in `third_party/patches/`, its license and the
licenses of its embedded fonts; `third_party/cui/VENDORED.md` says what was copied and how to update it. `build.rs`
compiles the same sources as CUI's CMakeLists.txt for the X11 backend (`-ffunction-sections`, no unwind tables in
release, `-O3` whatever the Rust opt-level) and links X11, dl, m and pthread. The Win32 and Cocoa backends are
vendored too but not wired up in `build.rs` yet.

### Bindings

`src/cui/bindings.rs` is generated by bindgen from `src/cui/wrapper.h` (CUI's `cui.h`, `cui_app.h`, `cui_icons.h`).
They are generated in a container that has clang and Rust (no clang needed on the build machine):

```sh
ui-cui-rs/tools/bindgen.sh          # podman; DOCKER=docker for docker, BINDGEN_IMAGE=... for another image
```

It runs `docker.io/library/rust:slim` (Debian; it installs `clang libclang-dev` and `bindgen-cli 0.72.1` inside,
nothing on the machine), mounts the crate, and writes `src/cui/bindings.rs`:

```sh
bindgen src/cui/wrapper.h --rust-target 1.82 --allowlist-function 'cui_.*' --allowlist-type 'cui_.*' \
    --allowlist-var 'CUI_.*' --no-prepend-enum-name --default-enum-style consts --with-derive-default \
    --no-derive-debug -o src/cui/bindings.rs -- -I third_party/cui/include -std=c99
```

Regenerate after updating `third_party/cui`, then build and run `cargo test` (bindgen's layout assertions are
compile-time checks).

### The wrapper (`src/cui/`)

CUI's friendly API is C99 macros: 229 function-like ones, named arguments (`cui_button(ui, "Save", .variant = ...)`)
and blocks (`cui_column(ui, .gap = 8) { ... }`), which bindgen does not translate. The wrapper calls what is behind
each one, the `_ex` function with its options struct or the `_begin`/`_end` pair, and gives Rust in their place:

```rust
ui.column(L::new().w(FILL).gap(8.0), |ui| {
    ui.text("Updates", T::new().font(Font::DISPLAY).size(28.0));
    if ui.button("Update all", B::new().variant(Variant::Primary).icon(icon::DOWNLOAD)) { /* ... */ }
});
```

- All `unsafe` is in `src/cui/` (`mod.rs`, and `os.rs` for `localtime_r` and `statvfs`), each block with a SAFETY note.
- A `Ui` exists only inside the frame callback, so the context pointer is live whenever it is used.
- Strings become `CString`s kept in a per-frame arena until the next frame starts, so a pointer CUI holds for the
  rest of the frame (layout, tooltips) stays valid; interior NUL bytes are dropped.
- C enums are Rust enums; indexes (segmented controls, the theme switcher) are clamped before CUI sees them; the
  slider's printf format is checked to be one float conversion; text buffers (`TextBuf`) and the log storage
  (`LogBuffer`) are owned and boxed on the Rust side and always NUL terminated.
- Blocks are closures; with `panic = "abort"` a panic cannot unwind through C or leave a block half open.

## Run

```sh
ui-cui-rs/target/release/penjing-cui                                        # the real engine, as on the PATH
PENJING_BIN=ui-cui-rs/fake/penjing ui-cui-rs/target/release/penjing-cui     # the fake engine: nothing changes
```

`fake/penjing` (from the prototype, plus `apps` and `uninstall` (with a Persian-named app and a refused one, icons drawn as small PNGs), `add` (an anydesk.com link gives a repository draft), `save-app` and `repo add`, `suggestions` (two: an app from GitHub and a vendor's repository; `PENJING_FAKE_SUGGESTIONS=0` shows none), and a few Persian names) answers every command with
canned JSON in the real shapes and only prints what an action would do. With `PENJING_FAKE_STATE=/some/file.json`
it remembers actions. Use a throwaway `XDG_CONFIG_HOME` if you try Save snapshot or the style.

For screenshots and tests: `PENJING_CUI_WELCOME=1|2|3` (the welcome at that step, not remembered; a screenshot hook such as `PENJING_CUI_PAGE` skips the welcome, so does a link or file argument), `PENJING_CUI_PAGE=updates|apps|cleanup|storage|projects|memory|startup|battery|health|backup`,
`PENJING_CUI_PREFS=general|sources|history|about`, `PENJING_CUI_WHATS_NEW=1` (the line on Updates after Penjing updated itself), the fake engine's `PENJING_FAKE_NEWER=1` (a newer Penjing was seen) and `PENJING_FAKE_OWN=1` (Penjing's own update is waiting), `PENJING_FAKE_HELD=1` (updates that can't be installed yet, as on Ubuntu), `PENJING_FAKE_VERSION=0.3.13` (the version About shows), `PENJING_FAKE_BATTERY=conflict|system` (TLP sets the limit too; GNOME's setting is on), `PENJING_FAKE_ICONS=drawn` (the drawn stand-ins even where this computer has the apps' own icons, which the fake engine otherwise uses for its sample apps), `PENJING_CUI_GET=1` (Apps opens on Get apps), `PENJING_CUI_LOOK=1`, `PENJING_CUI_LOG=1`, `PENJING_CUI_ADD=LINK`, `PENJING_CUI_UNINSTALL=ID` (opens that app's uninstall dialog), `PENJING_CUI_MOTION=reduced|full` (overrides the desktop's reduce-animations setting), `PENJING_CUI_SYSTEM_FRAME=1` (the desktop's own title bar instead of the window's frame), `PENJING_TRAY_BIN=PATH` (where `penjing-tray` is),
`PENJING_CUI_DISK=/`, `PENJING_CUI_FRAMES=1` (frame times on stderr), and CUI's own `CUI_THEME=light|dark`, `CUI_SCALE`, `CUI_RENDERER=software`.

## Screenshots

`tools/shots.sh` starts its own `Xvfb :99`, runs the window with the fake engine, a throwaway home, no session bus
and a stub `xdg-open`, and saves every section in light and dark, Preferences, the log, Add an app, the Apps list and
the uninstall dialogs, clicked flows (the Update all question, then its live log; the Stop question; the
empty-the-Trash question; Uninstall with the live log), and at 760x560 (`SIZE=760x560`) the updates that can't be
installed yet, the questions before a change (Go back too), the uninstall dialog and the reminder switch, and Updates, Apps, Cleanup and Health at
760 and 640 px wide (the smallest), light and dark, into `screenshots/`. `fake/penjing-tray` stands in for the top
bar icon (`PENJING_FAKE_TRAY=2`: no top bar); `PENJING_SHOTS_ONLY=topbar` takes Preferences > General > Top bar.
`PENJING_SHOTS_ONLY=text` takes Updates and Preferences at the largest text size and with bold text on a 1366x768
screen, `PENJING_SHOTS_ONLY=prefs` Preferences after choosing bold text and a larger size (the note and Restart now),
`PENJING_SHOTS_ONLY=history` Preferences > History, and `PENJING_SHOTS_ONLY=welcome` the welcome and the colours.
The rest are to look at: git keeps only the pictures a document shows. For a new one, `git add -f` it.
`PENJING_SHOTS_MATCH='^(apps|history)-'` takes only the pictures whose name matches. The clicks are at fixed places:
look at each picture before you commit it, and commit only the ones the README, the guide or the metainfo file use.

## Measurements

The first version of this window against the C prototype it replaced; the numbers of today's version are in
[docs/DETAILS.md](../docs/DETAILS.md#how-light-it-is). 17.11.2026, a Fedora 45 laptop, Xvfb 1120x760, fake engine, three to six runs each; the C prototype's build measured the
same way, at the same time.

| | Rust (this crate) | C prototype |
|---|---|---|
| Binary, stripped | 1.26 MB (1,259,296 bytes) | 0.64 MB (636,840 bytes) |
| Libraries (`ldd`, with vdso and ld.so) | 8: X11, xcb, Xau, m, gcc_s, c | 8: X11, Xext, xcb, Xau, m, c |
| Window mapped after start | 66 ms (renderer auto), 40 ms (software) | 87 to 115 ms (auto), 55 ms (software) |
| First frame drawn and saved (`CUI_SCREENSHOT_FRAMES=1`) | 150 ms | 152 ms |
| Memory after 25 s, renderer auto (llvmpipe probed) | 76 MB resident, 40 MB private | 75 MB resident, 39 MB private |
| Memory after 25 s, software renderer | 13.5 MB resident, 9.5 MB private | 12.5 MB resident, 8.5 MB private |
| CPU while idle (30 s after 25 s) | 0 to 1 tick (≤ 0.03%) | 0 to 1 tick |

Where the binary's size goes (unstripped symbols): CUI about 437 KB; std's backtrace printer about 169 KB (stable
Rust keeps it even with `panic = "abort"`); serde and the models about 105 KB; the app about 129 KB; the rest of std
about 170 KB. Text shaping is 53 KB of it. `opt-level = "z"` saves only 8 KB more than `"s"`.

## How it fits the desktop

Penjing had a GTK window before this one. This window did everything it did by 17.11.2026, and the GTK window was
removed on 18.11.2026 (it is in git history). What the window does to fit in with the desktop:

- One window per user and engine. A second `penjing-cui` (Files' "Open With", a link) hands its argument to the
  first window over a socket in `$XDG_RUNTIME_DIR` (0600, peer uid checked). The first window raises itself (EWMH
  `_NET_ACTIVE_WINDOW`) and opens Add an app. The root `install.sh` writes the launcher with the .rpm, .deb and
  .AppImage types.
- Care settings in general: a care plugin the window has no page for shows in Preferences > General, drawn by
  shape (switch, choice, number with Apply).
- Show in folder selects the file (`org.freedesktop.FileManager1.ShowItems`), else opens the folder.
- Choosing a file does not block the window: the desktop portal's chooser (the one the user set), else zenity,
  else kdialog, on a thread, starting in Downloads.
- Reads time out (60 s to 10 min by command): the engine and its plugins, in their own process group, get
  SIGTERM. Jobs that change the system never do: stopping a package manager halfway can break it.

Not done yet, because CUI does not offer it yet: screen readers, Persian input and right-to-left editing, native
Wayland (the window runs through XWayland), and following the light or dark setting live (it follows it at start,
and when System is picked). Windows and macOS: CUI has the backends; `build.rs` and the few Linux calls
(`xdg-open`, `/proc/meminfo`, `statvfs`, the socket, X11) need their counterparts.

## Files

- `src/desktop.rs`: one window, the file chooser, show in folder. The launcher: the root `install.sh`.
- `src/main.rs`: state, polling the engine, the sidebar, Preferences, confirmations, the log, the frame.
- `src/ask.rs`: the words of every question before a change.
- `src/pages.rs`: the sections. `src/storage.rs` and `src/rows.rs`: Storage, and the rows and cards the sections share. `src/welcome.rs`: the welcome. `src/tray.rs`: the top bar icon. `src/apps.rs`: Apps and its uninstall dialog. `src/add.rs`: Add an app, `src/added.rs`: what the engine found behind the link. `src/look.rs`: the glass, style, system dark,
  Persian font. `src/model.rs` and `src/model/`: the engine's JSON. `src/engine.rs`: running the engine. `src/util.rs`: helpers.
- `src/cui/`: the wrapper, `bindings.rs` (generated) and `wrapper.h`.
- `assets/bonsai-144.rgba`: the icon as 144x144 RGBA, from the prototype's `bonsai.h`.
