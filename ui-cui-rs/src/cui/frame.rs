//! The window's own frame, for its title area and buttons. Only while a frame runs (NULL is the running app).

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
