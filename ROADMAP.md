# Roadmap

Where Penjing is going. Open an issue if something here matters to you, or if something is missing.

## 0.3 (now): Linux only

Everything in the [README](README.md): updates from every source, cleanup, storage, memory, startup, battery,
health, backup check, history, the window, the command line and the MCP server, and apps your AI agent suggests for
you to install. 0.2 was the first public version; the 0.1 versions before it were test versions.

## Next

- Penjing updates itself: through the package repositories below, and for the tarball from its own signed release.
- Smooth window corners on every wallpaper (today the window's outline is cut pixel by pixel).
- ARM64 (aarch64) builds: Raspberry Pi 5, Snapdragon laptops, Asahi Linux. Adding an app from GitHub then picks
  the aarch64 file. Marked untested until someone runs it on ARM hardware.
- Packages: a signed Fedora COPR repository, the AUR (the PKGBUILD is ready in `packaging/aur/`, new accounts are
  paused there), then openSUSE's Build Service for more distributions. COPR publishes no AppStream data at the moment,
  so GNOME Software and Discover cannot list Penjing from there yet.
- Updates held back by a missing dependency, with the reason, on apt and zypper too (dnf has it).
- No update check each time the window opens. The first start checks; after that the window shows the last result
  with "Last checked 2 hours ago" and a Check button, and checks by itself only when the last check (by the window,
  the top bar icon or the daily reminder) is older than about a day.
- A longer welcome (`ui-cui-rs/src/welcome.rs`), about five steps: what Penjing promises; how to read it (the
  cleanup tags in their colours: Safe, Look first, Can't undo, Information only; session states; "up to" sizes);
  a short tour, one line per section; your choices (style, reminders, root helper, the top bar on close); before
  you start. Each section in the tour gets a Watch button for a short clip (20 to 40 s, no sound), opened in the
  desktop's video player and shown only when the file exists.

## Later

- Interface languages.
- Screen reader support and native Wayland for the window (with the CUI library).
- macOS: the engine with a Homebrew source. Windows is further away.
- Backing up your files, not only the list of what is installed.

## Not planned

- A Flatpak or Flathub version. Penjing drives the host's package managers (PackageKit, pacman, Flatpak, Snap and
  the developer tools in your home folder) and installs an optional root helper. A Flatpak would have to give up its
  sandbox to do either.
- A Snap version. The Snap Store lists package installers and tools that manage packages as unsupported for classic
  confinement, which Penjing would need.

## Not verified yet

Known gaps in testing, so you know what is less sure: the root helper's password dialog on desktops other than GNOME (system updates on KDE work), a real
firmware update, a real setup restore, the docker and libvirt paths of the cleanup, the window on HiDPI and under
a non-admin user.
