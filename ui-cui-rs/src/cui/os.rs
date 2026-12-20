//! The two system calls the window needs that std does not offer: local time and free disk space. Part of the
//! wrapper so that `unsafe` stays in one module.

use std::ffi::CString;

/// A local date and time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LocalTime {
    pub year: i32,
    pub month: u32, // 1..12
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub yday: u32,
}

/// Seconds since 1970 in the local time zone (as `localtime_r`). None when the time cannot be shown.
pub fn local_time(unix: i64) -> Option<LocalTime> {
    #[allow(clippy::useless_conversion)] // time_t is i64 here, i32 on some targets
    let t: libc::time_t = unix.try_into().ok()?;
    // SAFETY: `tm` is plain data, zero is a valid value; localtime_r writes it and reads only `t`.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    // SAFETY: both pointers are valid for the call; localtime_r is thread safe.
    if unsafe { libc::localtime_r(&t, &mut tm) }.is_null() {
        return None;
    }
    Some(LocalTime {
        year: tm.tm_year + 1900,
        month: (tm.tm_mon + 1).clamp(1, 12) as u32,
        day: tm.tm_mday.max(0) as u32,
        hour: tm.tm_hour.max(0) as u32,
        minute: tm.tm_min.max(0) as u32,
        yday: tm.tm_yday.max(0) as u32,
    })
}

/// Free (for this user) and total bytes of the file system that holds `path`.
pub fn disk_space(path: &str) -> Option<(f64, f64)> {
    let p = CString::new(path).ok()?;
    // SAFETY: plain data, zero is a valid value.
    let mut sv: libc::statvfs = unsafe { std::mem::zeroed() };
    // SAFETY: `p` is a terminated path and `sv` a valid out-pointer for the call.
    if unsafe { libc::statvfs(p.as_ptr(), &mut sv) } != 0 {
        return None;
    }
    let frsize = sv.f_frsize as f64;
    Some((sv.f_bavail as f64 * frsize, sv.f_blocks as f64 * frsize))
}

/// Ends a process group this window started (an engine read that took too long): SIGTERM to every process in it.
/// Processes that became root (pkexec) are not ours to signal and are left alone by the kernel.
pub fn terminate_group(pgid: u32) {
    signal_group(pgid, libc::SIGTERM);
}

/// The same with SIGKILL, for a group that ignored SIGTERM.
pub fn kill_group(pgid: u32) {
    signal_group(pgid, libc::SIGKILL);
}

fn signal_group(pgid: u32, sig: libc::c_int) {
    let Ok(pid) = libc::pid_t::try_from(pgid) else { return };
    if pid > 1 {
        // SAFETY: a plain system call; a negative pid names the group, never "every process" (-1 is excluded).
        unsafe { libc::kill(-pid, sig) };
    }
}

// ---- X11: bringing the window to the front from another thread ------------------------------------------------

#[repr(C)]
#[derive(Clone, Copy)]
struct XClientMessage {
    kind: libc::c_int,
    serial: libc::c_ulong,
    send_event: libc::c_int,
    display: *mut libc::c_void,
    window: libc::c_ulong,
    message_type: libc::c_ulong,
    format: libc::c_int,
    data: [libc::c_long; 5],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct XExpose {
    kind: libc::c_int,
    serial: libc::c_ulong,
    send_event: libc::c_int,
    display: *mut libc::c_void,
    window: libc::c_ulong,
    x: libc::c_int,
    y: libc::c_int,
    width: libc::c_int,
    height: libc::c_int,
    count: libc::c_int,
}

/// Xlib's XEvent: a union padded to 24 longs.
#[repr(C)]
union XEvent {
    client: XClientMessage,
    expose: XExpose,
    pad: [libc::c_long; 24],
}

unsafe extern "C" {
    fn XOpenDisplay(name: *const libc::c_char) -> *mut libc::c_void;
    fn XCloseDisplay(d: *mut libc::c_void) -> libc::c_int;
    fn XDefaultRootWindow(d: *mut libc::c_void) -> libc::c_ulong;
    fn XInternAtom(d: *mut libc::c_void, name: *const libc::c_char, only_if_exists: libc::c_int) -> libc::c_ulong;
    fn XSendEvent(
        d: *mut libc::c_void,
        w: libc::c_ulong,
        propagate: libc::c_int,
        mask: libc::c_long,
        ev: *mut XEvent,
    ) -> libc::c_int;
    fn XMapRaised(d: *mut libc::c_void, w: libc::c_ulong) -> libc::c_int;
    fn XSync(d: *mut libc::c_void, discard: libc::c_int) -> libc::c_int;
    fn XSetErrorHandler(h: Option<XErrorHandler>) -> Option<XErrorHandler>;
}

type XErrorHandler = unsafe extern "C" fn(*mut libc::c_void, *mut libc::c_void) -> libc::c_int;

/// The display `x11_raise` is using, and the handler that was in place before ours (Xlib's: print and exit).
static RAISE_DPY: std::sync::atomic::AtomicPtr<libc::c_void> = std::sync::atomic::AtomicPtr::new(std::ptr::null_mut());
static PREV_HANDLER: std::sync::OnceLock<Option<XErrorHandler>> = std::sync::OnceLock::new();

unsafe extern "C" fn on_x_error(d: *mut libc::c_void, ev: *mut libc::c_void) -> libc::c_int {
    if !d.is_null() && d == RAISE_DPY.load(std::sync::atomic::Ordering::Acquire) {
        return 0; // a window that closed meanwhile (BadWindow): nothing to raise, nothing to end the process for
    }
    match PREV_HANDLER.get().copied().flatten() {
        // SAFETY: the handler Xlib had before, called with the arguments Xlib gave this one.
        Some(h) => unsafe { h(d, ev) },
        None => 0,
    }
}

/// Lets errors on `x11_raise`'s own connection pass instead of ending the process, as Xlib's default handler
/// does; errors on every other connection still go to the handler that was there. Call once, before the window
/// opens (CUI swaps handlers only briefly while it sets up OpenGL, and puts this one back).
pub fn x11_guard_errors() {
    PREV_HANDLER.get_or_init(|| {
        // SAFETY: called on the main thread before any other X call; the handler is a plain extern fn.
        unsafe { XSetErrorHandler(Some(on_x_error)) }
    });
}

const CLIENT_MESSAGE: libc::c_int = 33;
const EXPOSE: libc::c_int = 12;
const EXPOSURE_MASK: libc::c_long = 1 << 15;
const SUBSTRUCTURE_NOTIFY_MASK: libc::c_long = 1 << 19;
const SUBSTRUCTURE_REDIRECT_MASK: libc::c_long = 1 << 20;

/// Asks the window manager to show and focus `win` (EWMH `_NET_ACTIVE_WINDOW`, as a pager would, which focus
/// stealing prevention lets through) and sends the window an Expose, which wakes CUI's event loop for a frame.
/// Uses its own display connection, so it is safe from any thread. False when there is no X display.
pub fn x11_raise(win: u64) -> bool {
    // SAFETY: Xlib calls on a connection this function opens and closes; every event is fully initialised plain
    // data; the window id may be stale: X answers with an error on this connection, which `x11_guard_errors`
    // lets pass (without it, Xlib's default handler would end the process).
    unsafe {
        let d = XOpenDisplay(std::ptr::null());
        if d.is_null() {
            return false;
        }
        RAISE_DPY.store(d, std::sync::atomic::Ordering::Release);
        let root = XDefaultRootWindow(d);
        let w = win as libc::c_ulong;
        XMapRaised(d, w);
        let mut ev = XEvent { pad: [0; 24] };
        ev.client = XClientMessage {
            kind: CLIENT_MESSAGE,
            serial: 0,
            send_event: 1,
            display: d,
            window: w,
            message_type: XInternAtom(d, c"_NET_ACTIVE_WINDOW".as_ptr(), 0),
            format: 32,
            data: [2, 0, 0, 0, 0], // source 2: a pager; time 0: now
        };
        XSendEvent(d, root, 0, SUBSTRUCTURE_REDIRECT_MASK | SUBSTRUCTURE_NOTIFY_MASK, &mut ev);
        let mut ex = XEvent { pad: [0; 24] };
        ex.expose = XExpose {
            kind: EXPOSE,
            serial: 0,
            send_event: 1,
            display: d,
            window: w,
            x: 0,
            y: 0,
            width: 1,
            height: 1,
            count: 0,
        };
        XSendEvent(d, w, 0, EXPOSURE_MASK, &mut ex);
        XSync(d, 0); // errors for a closed window arrive here, while this display is still the one let through
        RAISE_DPY.store(std::ptr::null_mut(), std::sync::atomic::Ordering::Release);
        XCloseDisplay(d);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_time_is_sane() {
        let t = local_time(1_763_380_000).unwrap(); // mid-November 2025
        assert_eq!(t.year, 2025);
        assert_eq!(t.month, 11);
        assert!((16..=18).contains(&t.day));
    }

    #[test]
    fn disk_space_of_root() {
        let (free, total) = disk_space("/").unwrap();
        assert!(total > 0.0 && free <= total);
        assert!(disk_space("/no/such/place").is_none());
        assert!(disk_space("a\0b").is_none());
    }
}

#[cfg(test)]
mod x11_tests {
    /// Needs an X server: PENJING_TEST_X11=1 DISPLAY=:99 cargo test x11. A window id that does not exist (a window
    /// closed meanwhile) must not end the process.
    #[test]
    fn raising_a_closed_window_does_not_end_the_process() {
        if std::env::var_os("PENJING_TEST_X11").is_none() {
            return;
        }
        super::x11_guard_errors();
        assert!(super::x11_raise(0x7fff_fff0));
        assert!(super::x11_raise(0x7fff_fff1));
    }
}
