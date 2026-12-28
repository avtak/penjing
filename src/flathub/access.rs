//! What an app from Flathub may use outside its sandbox, in words: from the permissions in its Flatpak metadata.

use serde_json::Value;

/// One line for each kind of access a person would want to know of, the widest first. What every app with a window
/// has (its window, the graphics card, a sound server's socket in the run folder) is left out.
pub(super) fn words(permissions: &Value) -> Vec<String> {
    let list =
        |k: &str| -> Vec<&str> { permissions[k].as_array().into_iter().flatten().filter_map(Value::as_str).collect() };
    let talks = |bus: &str| -> Vec<&str> {
        let p = &permissions[bus];
        ["talk", "own"].iter().flat_map(|k| p[*k].as_array().into_iter().flatten()).filter_map(Value::as_str).collect()
    };
    let (sockets, session) = (list("sockets"), talks("session-bus"));
    let mut out: Vec<String> = vec![];
    // Flatpak's own service starts programs outside the sandbox, so with it there is none.
    if session.contains(&"org.freedesktop.Flatpak") || sockets.contains(&"session-bus") {
        out.push("Your whole system: it can start programs outside its sandbox".into());
    }
    if sockets.contains(&"system-bus") {
        out.push("The system's own services".into());
    }
    out.extend(files(&list("filesystems")));
    if session.contains(&"org.freedesktop.secrets") {
        out.push("Your keyring, where apps save passwords".into());
    }
    if list("devices").contains(&"all") {
        out.push("All devices, such as the camera and USB".into());
    }
    if list("shared").contains(&"network") {
        out.push("The internet and your local network".into());
    }
    if sockets.contains(&"pulseaudio") {
        out.push("Sound and the microphone".into());
    }
    // "fallback-x11" is only for a system without Wayland.
    if sockets.contains(&"x11") && !sockets.contains(&"fallback-x11") {
        out.push("The older window system (X11), where an app can see what you type in others".into());
    }
    out
}

fn files(paths: &[&str]) -> Vec<String> {
    let (mut wide, mut folders) = (vec![], vec![]);
    for p in paths {
        let (path, read_only) = match p.rsplit_once(':') {
            Some((path, "ro")) => (path, true),
            Some((path, "rw" | "create")) => (path, false),
            _ => (*p, false),
        };
        // "!host" takes a permission away; the run folder holds sockets, not files of the user's.
        if path.starts_with('!') || path.starts_with("xdg-run") {
            continue;
        }
        let only = if read_only { " (only reading)" } else { "" };
        match path {
            "host" => wide.push(format!("All your files, and most of the system's{only}")),
            "home" | "~" => wide.push(format!("All your files{only}")),
            "host-os" | "host-etc" => wide.push(format!("The system's own files{only}")),
            _ => folders.push(format!("{}{only}", folder(path))),
        }
    }
    if !folders.is_empty() {
        wide.push(format!("These folders: {}", folders.join(", ")));
    }
    wide
}

fn folder(path: &str) -> String {
    let (first, rest) = path.split_once('/').map_or((path, String::new()), |(a, b)| (a, format!("/{b}")));
    let known = match first {
        "xdg-documents" => "Documents",
        "xdg-download" => "Downloads",
        "xdg-music" => "Music",
        "xdg-pictures" => "Pictures",
        "xdg-videos" => "Videos",
        "xdg-desktop" => "Desktop",
        "xdg-public-share" => "Public",
        "xdg-templates" => "Templates",
        "xdg-config" => "~/.config",
        "xdg-data" => "~/.local/share",
        "xdg-cache" => "~/.cache",
        "xdg-state" => "~/.local/state",
        _ => return path.to_string(),
    };
    format!("{known}{rest}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_music_app_says_the_internet_and_sound() {
        // Riff, 28.12.2026.
        let p = json!({"shared": ["ipc", "network"], "sockets": ["fallback-x11", "pulseaudio", "wayland"], "devices": ["dri"],
                       "filesystems": ["xdg-run/pipewire-0:ro"]});
        assert_eq!(words(&p), ["The internet and your local network", "Sound and the microphone"]);
        assert!(words(&Value::Null).is_empty());
    }

    #[test]
    fn wide_access_is_named_first() {
        let p = json!({"shared": ["network"], "devices": ["all"], "sockets": ["x11"], "filesystems": ["xdg-config/kdeglobals:ro", "host"],
                       "session-bus": {"talk": ["org.freedesktop.Flatpak", "org.freedesktop.secrets"]}});
        let w = words(&p);
        assert!(w[0].starts_with("Your whole system") && w[1].starts_with("All your files"), "{w:?}");
        assert_eq!(w[2], "These folders: ~/.config/kdeglobals (only reading)");
        assert!(w.iter().any(|x| x.contains("keyring")) && w.iter().any(|x| x.contains("X11")), "{w:?}");
    }

    #[test]
    fn folders_have_their_names_and_a_permission_taken_away_is_none() {
        let p = json!({"filesystems": ["xdg-pictures:ro", "xdg-music", "!home", "~/Games:create", "home:ro"]});
        assert_eq!(
            words(&p),
            ["All your files (only reading)", "These folders: Pictures (only reading), Music, ~/Games"]
        );
    }
}
