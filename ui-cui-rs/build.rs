//! Compiles the vendored CUI (third_party/cui, see VENDORED.md) with the `cc` crate: the same sources and flags as
//! CUI's own CMakeLists.txt for the X11 backend, so nothing on the machine but a C compiler and the X11 headers is
//! needed. The Rust side uses the pre-generated bindings in src/cui/bindings.rs (tools/bindgen.sh).

const CORE: &[&str] = &[
    "cui_core",
    "cui_theme",
    "cui_draw",
    "cui_text",
    "cui_layout",
    "cui_widgets",
    "cui_controls",
    "cui_textedit",
    "cui_overlay",
    "cui_data",
    "cui_charts",
    "cui_extras",
    "cui_actions",
    "cui_pickers",
    "cui_disclosure",
    "cui_loading",
    "cui_grid",
    "cui_treetable",
    "cui_code",
    "cui_markdown",
    "cui_editor",
    "cui_diff",
    "cui_tools",
    "cui_hex",
    "cui_social",
    "cui_media",
    "cui_planning",
    "cui_chrome",
    "cui_dock",
    "cui_viz",
    "cui_motion",
    "cui_ai",
    "cui_voice",
    "cui_image",
    "cui_nodes",
    "cui_flame",
    "cui_curves",
    "cui_timeline",
    "cui_dials",
    "cui_month",
    "cui_strings",
    "cui_devtools",
    "cui_graph",
    "cui_devpanels",
    "cui_regex",
    "cui_devviews",
    "cui_instrument",
    "cui_canvas",
    "cui_tour",
    "cui_photo",
    "cui_creative",
    "cui_files",
    "cui_terminal",
    "cui_emoji",
    "render/cui_render_sw",
    "render/cui_render_gl",
    // CUI_DEFAULT_FONTS (Inter, Geist, Lucide, embedded)
    "cui_font_data",
    "cui_inflate",
    // CUI_WITH_APP with the X11 backend
    "platform/cui_app",
    "platform/cui_dialogs",
    "platform/cui_app_x11",
];
const SHAPING: &[&str] = &["cui_bidi", "cui_shape"];

fn main() {
    let root = std::path::Path::new("third_party/cui");
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os != "linux" && !target_os.ends_with("bsd") {
        // Windows (win32) and macOS (cocoa) backends are vendored too, but not wired up here yet.
        panic!("penjing-cui builds CUI's X11 backend only; {target_os} is not wired up yet");
    }
    let shaping = std::env::var_os("CARGO_FEATURE_TEXT_SHAPING").is_some();
    let release = std::env::var("PROFILE").as_deref() == Ok("release");

    let mut b = cc::Build::new();
    // CUI at -O3 as its CMake Release build, whatever the Rust side's opt-level (the software renderer wants speed).
    if release {
        b.opt_level(3);
    }
    b.include(root.join("include"))
        .std("c99")
        .flag("-ffunction-sections")
        .flag("-fdata-sections")
        .flag_if_supported("-Wall")
        .flag_if_supported("-Wextra")
        .flag_if_supported("-Wno-unused-parameter")
        .flag_if_supported("-Wno-missing-field-initializers");
    if release {
        // CUI's release builds on ELF systems leave out unwind tables: it is C and throws nothing.
        b.flag("-fno-asynchronous-unwind-tables").flag("-fno-unwind-tables");
    }
    let mut files: Vec<&str> = CORE.to_vec();
    if shaping {
        files.extend_from_slice(SHAPING);
        b.define("CUI_TEXT_SHAPING", None);
    }
    for f in &files {
        b.file(root.join("src").join(format!("{f}.c")));
    }
    b.compile("cui");

    for lib in ["X11", "dl", "m", "pthread"] {
        println!("cargo:rustc-link-lib={lib}");
    }
    println!("cargo:rerun-if-changed=third_party/cui");
    println!("cargo:rerun-if-changed=build.rs");
}
