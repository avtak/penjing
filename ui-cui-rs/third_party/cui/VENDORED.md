# Vendored CUI

A pinned copy of [CUI](https://github.com/yappologistic/CUI), MIT (see `LICENSE`; the embedded fonts and data
are listed in `THIRD_PARTY.md`, their license texts are in `assets/fonts/` and `third_party/`).

- Commit: `29d34e4ba6194511325eec8626993536b2118cc8` (tag `v1.6.0`, 24.12.2026), taken on 31.12.2026. Before: `a8f71c0`, 13.11.2026.
- Copied: `include/`, `src/` (all backends), `third_party/`, `LICENSE`, `THIRD_PARTY.md`, and the font license
  texts from `assets/fonts/` (the `.ttf` files are not needed: `src/cui_font_data.c` embeds them).
- Changed: one file, `src/platform/cui_app_x11.c`, with `../patches/0001-x11-net-wm-sync-request.patch` (17.11.2026):
  the X11 backend answers `_NET_WM_SYNC_REQUEST`, so GNOME (and other compositors) wait for a frame at each new
  size and a resize looks smooth instead of stretched and late; libXext is loaded at runtime, and without it
  nothing changes. Meant for upstream.
- Changed with `../patches/0002-x11-client-side-frame.patch` (17.11.2026, on top of 0001): `include/cui/cui_app.h`
  and the same X11 file. `cui_app_request_client_frame(radius, edge)` before the app starts: the window manager
  draws no frame (`_MOTIF_WM_HINTS`), the window is shaped with rounded corners (SHAPE, square while maximized),
  resize edges are handled by the backend (`_NET_WM_MOVERESIZE`, with edge cursors), and the app calls
  `cui_app_begin_move`, `cui_app_show_window_menu`, `cui_app_toggle_maximize` and `cui_app_is_maximized` from its own
  title area (`cui_app_minimize` is CUI's own since 1.5). X11 only; the other backends need stubs before upstream takes
  it. Not in `src/cui/bindings.rs` (generated from upstream): `src/cui/mod.rs` declares them.
- Changed with `../patches/0003-x11-scale-factor.patch` (18.11.2026, on top of 0002): `include/cui/cui_app.h` and the
  same X11 file. `cui_app_set_scale_factor(factor)` before the app starts: the window's scale is the system's
  (`CUI_SCALE`, else `Xft.dpi`, to quarters) times `factor`, so a person's text size is added to a HiDPI scale
  instead of replacing it. With a factor above 1 the first window size is cut to the screen. X11 only, like 0002.
  Not in `src/cui/bindings.rs`: `src/cui/mod.rs` declares it.
- Changed with `../patches/0004-x11-round-corner-resize.patch` (19.12.2026, on top of 0003): the same X11 file. A rounded
  corner is grabbed along its curve; before, its first visible pixel lay inside the resize strip and did nothing.
- Changed with `../patches/0005-scroll-fade-solid-edge.patch` (21.12.2026, on its own): `src/cui_widgets.c`. A scroll
  area's fade is taller and ends in a solid strip about a line of text tall, fully there once a few pixels are cut, so
  a line of text cut by the edge is hidden instead of shown in half. Meant for upstream.
- Changed with `../patches/0006-x11-first-size-fits.patch` (22.12.2026, after 0004): `include/cui/cui_app.h` and the
  same X11 file. The first window size fits the part of the screen that panels leave free, on a scaled display too, and
  `cui_app_has_square_corners` says when the window is maximized or tiled. Meant for upstream.
- Changed with `../patches/0007-x11-first-size-always.patch` (24.12.2026, after 0006): the same X11 file. The first size
  fits at 100% too, and a work area too small to be one is not believed. Meant for upstream.
- Every other file is byte for byte the one at that commit. `build.rs`
  compiles them with the `cc` crate.

To update: copy the same paths from a newer CUI checkout (`git archive <commit> include src third_party LICENSE
THIRD_PARTY.md | tar -x -C ui-cui-rs/third_party/cui`), update the commit above, regenerate `src/cui/bindings.rs`
(see `ui-cui-rs/README.md`), apply `../patches/*.patch` that upstream has not taken (`patch -p1 -d
ui-cui-rs/third_party/cui < ...`), and check that the build and `cargo test` pass. Where they no longer fit: in a CUI
checkout, make each patch a commit on the old commit, `git rebase --onto NEW OLD`, and write them out again. Then compare
`tools/shots.sh` of the old and the new window, and try move, corners, maximize, tiling and minimize under a window
manager: CUI's X11 file changes often, and its event mask was set again after ours in 1.6.
